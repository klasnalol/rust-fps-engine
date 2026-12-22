//! Procedural, flat-shaded geometry for editable fictional weapon models.

use engine_core::{PartRole, PartShape};
use glam::{EulerRot, Mat3, Vec3};
use std::f32::consts::TAU;

const CYLINDER_SEGMENTS: usize = 24;
const COIL_TURNS: usize = 4;
const COIL_SEGMENTS_PER_TURN: usize = 16;
const COIL_SIDES: usize = 8;
const COIL_PATH_RADIUS: f32 = 0.38;
const COIL_WIRE_RADIUS: f32 = 0.07;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WeaponPose {
    pub carrier_travel: f32,
    pub magazine_travel: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    pub part: usize,
}

/// Build a flat-shaded triangle list in model space.
///
/// Primitive coordinates are scaled by each part's size, rotated in XYZ order,
/// and then translated. Imported meshes use the same transform and retain their
/// triangle winding. Incomplete triangles at the end of an imported mesh are
/// ignored.
pub fn weapon_geometry(parts: &[engine_core::ModelPart], pose: WeaponPose) -> Vec<WeaponVertex> {
    let pose = WeaponPose {
        carrier_travel: sanitize_travel(pose.carrier_travel),
        magazine_travel: sanitize_travel(pose.magazine_travel),
    };
    let mut vertices = Vec::new();

    for (part_index, part) in parts.iter().enumerate() {
        let mut builder = TriangleBuilder::default();
        match &part.shape {
            PartShape::Block => block(&mut builder),
            PartShape::Bevel => bevel(&mut builder),
            PartShape::Cylinder => cylinder(&mut builder),
            PartShape::Wedge => wedge(&mut builder),
            PartShape::Coil => coil(&mut builder),
            PartShape::Mesh(points) => {
                for triangle in points.as_chunks::<3>().0 {
                    builder.triangle([
                        Vec3::from(triangle[0]),
                        Vec3::from(triangle[1]),
                        Vec3::from(triangle[2]),
                    ]);
                }
            }
        }
        append_part(&mut vertices, builder.triangles, part, part_index, pose);
    }

    vertices
}

fn sanitize_travel(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn append_part(
    output: &mut Vec<WeaponVertex>,
    triangles: Vec<Triangle>,
    part: &engine_core::ModelPart,
    part_index: usize,
    pose: WeaponPose,
) {
    let mut position = Vec3::from(part.position);
    let original_size = Vec3::from(part.size);
    let mut size = original_size;
    match part.role {
        PartRole::Carrier => position.z -= 0.55 * pose.carrier_travel,
        PartRole::Magazine => position.y -= 1.10 * pose.magazine_travel,
        PartRole::Spring => {
            let compression = 0.55 * pose.carrier_travel;
            size.z *= 1.0 - compression;
            // Keep the rear end fixed for the default unrotated coil.
            position.z -= original_size.z * compression * 0.5;
        }
        _ => {}
    }

    let rotation = Mat3::from_euler(
        EulerRot::XYZ,
        part.rotation[0].to_radians(),
        part.rotation[1].to_radians(),
        part.rotation[2].to_radians(),
    );
    let color = part.tint.map(|channel| f32::from(channel) / 255.0);

    output.reserve(triangles.len() * 3);
    for triangle in triangles {
        let positions = triangle.map(|point| rotation * (point * size) + position);
        // Deriving the normal after transforming the triangle gives exact flat
        // shading even when the part has non-uniform scale.
        let normal = (positions[1] - positions[0])
            .cross(positions[2] - positions[0])
            .normalize_or_zero();
        for position in positions {
            output.push(WeaponVertex {
                position: position.to_array(),
                normal: normal.to_array(),
                color,
                part: part_index,
            });
        }
    }
}

type Triangle = [Vec3; 3];

#[derive(Default)]
struct TriangleBuilder {
    triangles: Vec<Triangle>,
}

impl TriangleBuilder {
    fn triangle(&mut self, triangle: Triangle) {
        self.triangles.push(triangle);
    }

    /// Triangulate a convex face and orient it away from the solid's interior.
    fn face(&mut self, vertices: &[Vec3], interior: Vec3) {
        debug_assert!(vertices.len() >= 3);
        let center = vertices.iter().sum::<Vec3>() / vertices.len() as f32;
        let normal = (vertices[1] - vertices[0]).cross(vertices[2] - vertices[0]);
        let reverse = normal.dot(center - interior) < 0.0;
        for index in 1..vertices.len() - 1 {
            let triangle = if reverse {
                [vertices[0], vertices[index + 1], vertices[index]]
            } else {
                [vertices[0], vertices[index], vertices[index + 1]]
            };
            self.triangle(triangle);
        }
    }
}

fn block(builder: &mut TriangleBuilder) {
    const H: f32 = 0.5;
    let vertices = [
        Vec3::new(-H, -H, -H),
        Vec3::new(H, -H, -H),
        Vec3::new(H, H, -H),
        Vec3::new(-H, H, -H),
        Vec3::new(-H, -H, H),
        Vec3::new(H, -H, H),
        Vec3::new(H, H, H),
        Vec3::new(-H, H, H),
    ];
    for face in [
        [0, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 4, 7, 3],
        [1, 2, 6, 5],
        [0, 1, 5, 4],
        [3, 7, 6, 2],
    ] {
        builder.face(&face.map(|index| vertices[index]), Vec3::ZERO);
    }
}

fn bevel(builder: &mut TriangleBuilder) {
    const OUTER: f32 = 0.5;
    const INNER: f32 = 0.42;

    // Six inset square faces.
    for axis in 0..3 {
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        for sign in [-1.0, 1.0] {
            let mut points = [Vec3::ZERO; 4];
            for (point, (a, b)) in
                points
                    .iter_mut()
                    .zip([(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)])
            {
                point[axis] = sign * OUTER;
                point[u] = a * INNER;
                point[v] = b * INNER;
            }
            builder.face(&points, Vec3::ZERO);
        }
    }

    // Twelve planar chamfers, one for each original box edge.
    for a in 0..3 {
        for b in a + 1..3 {
            let free = 3 - a - b;
            for sign_a in [-1.0, 1.0] {
                for sign_b in [-1.0, 1.0] {
                    let coordinates = [
                        (OUTER * sign_a, INNER * sign_b, -INNER),
                        (OUTER * sign_a, INNER * sign_b, INNER),
                        (INNER * sign_a, OUTER * sign_b, INNER),
                        (INNER * sign_a, OUTER * sign_b, -INNER),
                    ];
                    let mut points = [Vec3::ZERO; 4];
                    for (point, (a_value, b_value, free_value)) in
                        points.iter_mut().zip(coordinates)
                    {
                        point[a] = a_value;
                        point[b] = b_value;
                        point[free] = free_value;
                    }
                    builder.face(&points, Vec3::ZERO);
                }
            }
        }
    }

    // Eight triangles close the gaps at the original box corners.
    for x in [-1.0, 1.0] {
        for y in [-1.0, 1.0] {
            for z in [-1.0, 1.0] {
                builder.face(
                    &[
                        Vec3::new(x * OUTER, y * INNER, z * INNER),
                        Vec3::new(x * INNER, y * OUTER, z * INNER),
                        Vec3::new(x * INNER, y * INNER, z * OUTER),
                    ],
                    Vec3::ZERO,
                );
            }
        }
    }
}

fn cylinder(builder: &mut TriangleBuilder) {
    const RADIUS: f32 = 0.5;
    const HALF_LENGTH: f32 = 0.5;
    let ring = |z: f32| {
        (0..CYLINDER_SEGMENTS)
            .map(|index| {
                let angle = TAU * index as f32 / CYLINDER_SEGMENTS as f32;
                Vec3::new(RADIUS * angle.cos(), RADIUS * angle.sin(), z)
            })
            .collect::<Vec<_>>()
    };
    let back = ring(-HALF_LENGTH);
    let front = ring(HALF_LENGTH);

    builder.face(&back, Vec3::ZERO);
    builder.face(&front, Vec3::ZERO);
    for index in 0..CYLINDER_SEGMENTS {
        let next = (index + 1) % CYLINDER_SEGMENTS;
        builder.face(
            &[back[index], back[next], front[next], front[index]],
            Vec3::ZERO,
        );
    }
}

fn wedge(builder: &mut TriangleBuilder) {
    const H: f32 = 0.5;
    let vertices = [
        Vec3::new(-H, -H, -H),
        Vec3::new(H, -H, -H),
        Vec3::new(-H, H, -H),
        Vec3::new(H, H, -H),
        Vec3::new(-H, -H, H),
        Vec3::new(H, -H, H),
    ];
    let interior = vertices.iter().sum::<Vec3>() / vertices.len() as f32;
    for face in [[0, 1, 3, 2], [0, 4, 5, 1], [2, 3, 5, 4]] {
        builder.face(&face.map(|index| vertices[index]), interior);
    }
    for face in [[0, 2, 4], [1, 5, 3]] {
        builder.face(&face.map(|index| vertices[index]), interior);
    }
}

fn coil(builder: &mut TriangleBuilder) {
    let segment_count = COIL_TURNS * COIL_SEGMENTS_PER_TURN;
    let samples = (0..=segment_count)
        .map(|index| coil_sample(index as f32 / segment_count as f32))
        .collect::<Vec<_>>();

    for pair in samples.windows(2) {
        let (_, current) = &pair[0];
        let (_, next) = &pair[1];
        for side in 0..COIL_SIDES {
            let following = (side + 1) % COIL_SIDES;
            // The cross-section basis and this winding point away from the
            // centerline, including on the inside of the helix.
            builder.triangle([current[side], current[following], next[following]]);
            builder.triangle([current[side], next[following], next[side]]);
        }
    }

    let (first_center, first_ring) = &samples[0];
    let (last_center, last_ring) = &samples[samples.len() - 1];
    for side in 0..COIL_SIDES {
        let next = (side + 1) % COIL_SIDES;
        builder.triangle([*first_center, first_ring[next], first_ring[side]]);
        builder.triangle([*last_center, last_ring[side], last_ring[next]]);
    }
}

fn coil_sample(t: f32) -> (Vec3, Vec<Vec3>) {
    let angle = t * COIL_TURNS as f32 * TAU;
    let (sine, cosine) = angle.sin_cos();
    let radial = Vec3::new(cosine, sine, 0.0);
    let angular_rate = COIL_TURNS as f32 * TAU;
    let tangent = Vec3::new(
        -COIL_PATH_RADIUS * sine * angular_rate,
        COIL_PATH_RADIUS * cosine * angular_rate,
        1.0 - 2.0 * COIL_WIRE_RADIUS,
    )
    .normalize();
    let binormal = tangent.cross(radial).normalize();
    let center = Vec3::new(
        COIL_PATH_RADIUS * cosine,
        COIL_PATH_RADIUS * sine,
        (t - 0.5) * (1.0 - 2.0 * COIL_WIRE_RADIUS),
    );
    let ring = (0..COIL_SIDES)
        .map(|side| {
            let angle = TAU * side as f32 / COIL_SIDES as f32;
            let (sine, cosine) = angle.sin_cos();
            center + COIL_WIRE_RADIUS * (cosine * radial + sine * binormal)
        })
        .collect();
    (center, ring)
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine_core::{Finish, ModelPart};

    fn part(shape: PartShape, role: PartRole) -> ModelPart {
        ModelPart::new("Test part", role, shape, [0.0; 3], [1.0; 3], Finish::Alloy)
    }

    fn close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1.0e-5,
            "expected {expected}, got {actual}"
        );
    }

    fn close_vec(actual: [f32; 3], expected: [f32; 3]) {
        for channel in 0..3 {
            close(actual[channel], expected[channel]);
        }
    }

    fn centroid(vertices: &[WeaponVertex], part: usize) -> Vec3 {
        let vertices = vertices
            .iter()
            .filter(|vertex| vertex.part == part)
            .collect::<Vec<_>>();
        assert!(!vertices.is_empty());
        vertices
            .iter()
            .map(|vertex| Vec3::from(vertex.position))
            .sum::<Vec3>()
            / vertices.len() as f32
    }

    #[test]
    fn every_shape_is_finite_nonempty_and_attributed() {
        let shapes = vec![
            PartShape::Block,
            PartShape::Bevel,
            PartShape::Cylinder,
            PartShape::Wedge,
            PartShape::Coil,
            PartShape::Mesh(vec![[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.0, 0.5, 0.0]]),
        ];
        let parts = shapes
            .into_iter()
            .enumerate()
            .map(|(index, shape)| {
                let mut part = part(shape, PartRole::Receiver);
                part.tint = [index as u8, 128, 255];
                part
            })
            .collect::<Vec<_>>();

        let vertices = weapon_geometry(&parts, WeaponPose::default());
        assert!(!vertices.is_empty());
        assert_eq!(vertices.len() % 3, 0);
        for (index, part) in parts.iter().enumerate() {
            assert!(vertices.iter().any(|vertex| vertex.part == index));
            let expected_color = part.tint.map(|channel| f32::from(channel) / 255.0);
            for vertex in vertices.iter().filter(|vertex| vertex.part == index) {
                assert_eq!(vertex.color, expected_color);
            }
        }
        for vertex in &vertices {
            assert!(vertex.part < parts.len());
            assert!(vertex.position.into_iter().all(f32::is_finite));
            assert!(vertex.normal.into_iter().all(f32::is_finite));
            assert!(vertex.color.into_iter().all(f32::is_finite));
        }
        for triangle in vertices.as_chunks::<3>().0 {
            let a = Vec3::from(triangle[0].position);
            let b = Vec3::from(triangle[1].position);
            let c = Vec3::from(triangle[2].position);
            let normal = (b - a).cross(c - a).normalize();
            for vertex in triangle {
                close_vec(vertex.normal, normal.to_array());
            }
        }
    }

    #[test]
    fn roles_animate_and_other_parts_stay_static() {
        let mut carrier = part(PartShape::Block, PartRole::Carrier);
        carrier.position = [0.2, 0.3, 0.4];
        let mut magazine = part(PartShape::Block, PartRole::Magazine);
        magazine.position = [-0.2, -0.4, 0.1];
        let parts = vec![
            part(PartShape::Block, PartRole::Receiver),
            carrier,
            magazine,
            part(PartShape::Block, PartRole::Spring),
        ];
        let rest = weapon_geometry(&parts, WeaponPose::default());
        let pose = WeaponPose {
            carrier_travel: 0.4,
            magazine_travel: 0.25,
        };
        let moved = weapon_geometry(&parts, pose);

        let carrier_rest = centroid(&rest, 1);
        let carrier_moved = centroid(&moved, 1);
        close_vec(
            carrier_moved.to_array(),
            (carrier_rest - Vec3::new(0.0, 0.0, 0.55 * 0.4)).to_array(),
        );
        let magazine_rest = centroid(&rest, 2);
        let magazine_moved = centroid(&moved, 2);
        close_vec(
            magazine_moved.to_array(),
            (magazine_rest - Vec3::new(0.0, 1.10 * 0.25, 0.0)).to_array(),
        );

        let static_vertices = |vertices: &[WeaponVertex]| {
            vertices
                .iter()
                .filter(|vertex| vertex.part == 0)
                .copied()
                .collect::<Vec<_>>()
        };
        assert_eq!(static_vertices(&rest), static_vertices(&moved));

        let spring_extent = |vertices: &[WeaponVertex]| {
            let mut values = vertices
                .iter()
                .filter(|vertex| vertex.part == 3)
                .map(|vertex| vertex.position[2]);
            let first = values.next().unwrap();
            let (minimum, maximum) = values.fold((first, first), |(minimum, maximum), value| {
                (minimum.min(value), maximum.max(value))
            });
            maximum - minimum
        };
        close(spring_extent(&rest), 1.0);
        close(spring_extent(&moved), 1.0 - 0.55 * 0.4);
        close_vec(
            centroid(&moved, 3).to_array(),
            (centroid(&rest, 3) - Vec3::new(0.0, 0.0, 0.55 * 0.4 * 0.5)).to_array(),
        );

        let full = weapon_geometry(
            &parts,
            WeaponPose {
                carrier_travel: 1.0,
                magazine_travel: 0.0,
            },
        );
        close(spring_extent(&full), 0.45 * spring_extent(&rest));
        assert!(spring_extent(&full) > 0.0);
    }

    #[test]
    fn pose_is_clamped_and_nonfinite_values_are_zero() {
        let parts = vec![
            part(PartShape::Block, PartRole::Carrier),
            part(PartShape::Coil, PartRole::Spring),
            part(PartShape::Block, PartRole::Magazine),
        ];
        let rest = weapon_geometry(&parts, WeaponPose::default());
        for travel in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
            let posed = weapon_geometry(
                &parts,
                WeaponPose {
                    carrier_travel: travel,
                    magazine_travel: travel,
                },
            );
            assert_eq!(posed, rest);
        }

        let full = weapon_geometry(
            &parts,
            WeaponPose {
                carrier_travel: 1.0,
                magazine_travel: 1.0,
            },
        );
        let beyond = weapon_geometry(
            &parts,
            WeaponPose {
                carrier_travel: 10.0,
                magazine_travel: 10.0,
            },
        );
        assert_eq!(beyond, full);
    }

    #[test]
    fn imported_mesh_receives_size_xyz_rotation_translation_and_tint() {
        let mut mesh = part(
            PartShape::Mesh(vec![[0.0; 3], [0.5, 0.0, 0.0], [0.0, 0.5, 0.0]]),
            PartRole::Attachment,
        );
        mesh.position = [1.0, 2.0, 3.0];
        mesh.size = [2.0, 4.0, 6.0];
        mesh.rotation = [90.0, 90.0, 90.0];
        mesh.tint = [255, 128, 0];

        let vertices = weapon_geometry(&[mesh], WeaponPose::default());
        assert_eq!(vertices.len(), 3);
        close_vec(vertices[0].position, [1.0, 2.0, 3.0]);
        close_vec(vertices[1].position, [1.0, 2.0, 4.0]);
        close_vec(vertices[2].position, [1.0, 0.0, 3.0]);
        for vertex in &vertices {
            close_vec(vertex.normal, [1.0, 0.0, 0.0]);
            close_vec(vertex.color, [1.0, 128.0 / 255.0, 0.0]);
            assert_eq!(vertex.part, 0);
        }
    }
}
