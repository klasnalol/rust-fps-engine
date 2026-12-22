use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, pos2};
use engine_core::ModelPart;
use glam::Vec3;
use scene_assets::{WeaponPose, WeaponVertex, weapon_geometry};

pub struct WeaponPreview {
    yaw: f32,
    pitch: f32,
    distance: f32,
    target: Vec3,
    wireframe: bool,
}

impl Default for WeaponPreview {
    fn default() -> Self {
        Self {
            yaw: -0.85,
            pitch: 0.30,
            distance: 7.0,
            target: Vec3::new(0.0, -0.20, 0.35),
            wireframe: false,
        }
    }
}

impl WeaponPreview {
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        parts: &[ModelPart],
        pose: WeaponPose,
        selected: &mut Option<usize>,
    ) {
        ui.horizontal(|ui| {
            ui.strong("3D assembly");
            ui.label("Drag to orbit · wheel to zoom · click a part to select");
            if ui.button("Reset view").clicked() {
                *self = Self::default();
            }
            ui.checkbox(&mut self.wireframe, "Wireframe");
        });

        let height = ui.available_width().mul_add(0.43, 0.0).clamp(250.0, 390.0);
        let (canvas, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), height),
            Sense::click_and_drag(),
        );
        if response.hovered() {
            let scroll = ui.input(|input| input.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.distance = (self.distance * (-scroll * 0.0018).exp()).clamp(3.0, 18.0);
            }
        }
        if response.dragged_by(egui::PointerButton::Primary) {
            let delta = response.drag_delta();
            self.yaw -= delta.x * 0.008;
            self.pitch = (self.pitch + delta.y * 0.008).clamp(-1.35, 1.35);
        } else if response.dragged_by(egui::PointerButton::Middle) {
            let delta = response.drag_delta();
            let camera = OrbitCamera::new(self, canvas);
            self.target += camera.right * (-delta.x * self.distance * 0.0015)
                + camera.up * (delta.y * self.distance * 0.0015);
        }

        let camera = OrbitCamera::new(self, canvas);
        let painter = ui.painter_at(canvas);
        painter.rect_filled(canvas, 5.0, Color32::from_rgb(15, 22, 30));
        draw_grid(&painter, camera);

        let geometry = weapon_geometry(parts, pose);
        let light = Vec3::new(-0.45, 0.80, 0.55).normalize();
        let mut triangles = Vec::with_capacity(geometry.len() / 3);
        for triangle in geometry.as_chunks::<3>().0 {
            let Some(projected) = project_triangle(camera, triangle) else {
                continue;
            };
            let center = (Vec3::from_array(triangle[0].position)
                + Vec3::from_array(triangle[1].position)
                + Vec3::from_array(triangle[2].position))
                / 3.0;
            let mut normal = Vec3::from_array(triangle[0].normal).normalize_or_zero();
            if normal == Vec3::ZERO {
                normal = (Vec3::from_array(triangle[1].position)
                    - Vec3::from_array(triangle[0].position))
                .cross(
                    Vec3::from_array(triangle[2].position) - Vec3::from_array(triangle[0].position),
                )
                .normalize_or_zero();
            }
            if normal.dot(camera.position - center) < 0.0 {
                normal = -normal;
            }
            let diffuse = normal.dot(light).max(0.0);
            let shade = 0.38 + diffuse * 0.62;
            let is_selected = *selected == Some(triangle[0].part);
            let mut color = triangle[0].color.map(|channel| channel * shade);
            if is_selected {
                for channel in &mut color {
                    *channel = *channel * 0.80 + 0.20;
                }
            }
            triangles.push(ProjectedTriangle {
                points: projected.map(|point| point.0),
                depth: projected.iter().map(|point| point.1).sum::<f32>() / 3.0,
                part: triangle[0].part,
                color: color32(color),
            });
        }
        triangles.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        for triangle in &triangles {
            let stroke = if self.wireframe || *selected == Some(triangle.part) {
                Stroke::new(
                    if *selected == Some(triangle.part) {
                        1.2
                    } else {
                        0.45
                    },
                    if *selected == Some(triangle.part) {
                        Color32::from_rgb(255, 196, 77)
                    } else {
                        Color32::from_gray(105)
                    },
                )
            } else {
                Stroke::NONE
            };
            painter.add(egui::Shape::convex_polygon(
                triangle.points.to_vec(),
                if self.wireframe {
                    triangle.color.gamma_multiply(0.30)
                } else {
                    triangle.color
                },
                stroke,
            ));
        }

        if response.clicked()
            && let Some(pointer) = response.interact_pointer_pos()
            && let Some(hit) = triangles.iter().rev().find(|triangle| {
                point_in_triangle(pointer, triangle.points) && canvas.contains(pointer)
            })
        {
            *selected = Some(hit.part);
        }

        if let Some(index) = *selected
            && let Some(part) = parts.get(index)
        {
            let label = format!(
                "{} · {} · {}",
                part.name,
                part.role.label(),
                part.material.material
            );
            let label_pos = pos2(canvas.left() + 12.0, canvas.bottom() - 27.0);
            painter.rect_filled(
                Rect::from_min_size(
                    label_pos - egui::vec2(5.0, 3.0),
                    egui::vec2(canvas.width() - 14.0, 25.0),
                ),
                3.0,
                Color32::from_black_alpha(160),
            );
            painter.text(
                label_pos,
                egui::Align2::LEFT_TOP,
                label,
                egui::FontId::proportional(13.0),
                Color32::from_rgb(236, 241, 245),
            );
        }
        painter.text(
            pos2(canvas.left() + 10.0, canvas.top() + 8.0),
            egui::Align2::LEFT_TOP,
            format!("{} parts · {} triangles", parts.len(), geometry.len() / 3),
            egui::FontId::monospace(12.0),
            Color32::from_gray(150),
        );
    }
}

struct ProjectedTriangle {
    points: [Pos2; 3],
    depth: f32,
    part: usize,
    color: Color32,
}

#[derive(Clone, Copy)]
struct OrbitCamera {
    position: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    center: Pos2,
    focal: f32,
}

impl OrbitCamera {
    fn new(preview: &WeaponPreview, canvas: Rect) -> Self {
        let offset = Vec3::new(
            preview.yaw.sin() * preview.pitch.cos(),
            preview.pitch.sin(),
            preview.yaw.cos() * preview.pitch.cos(),
        ) * preview.distance;
        let position = preview.target + offset;
        let forward = (preview.target - position).normalize();
        let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(forward).normalize();
        Self {
            position,
            right,
            up,
            forward,
            center: canvas.center(),
            focal: canvas.height() * 1.18,
        }
    }

    fn project(self, point: Vec3) -> Option<(Pos2, f32)> {
        let relative = point - self.position;
        let depth = relative.dot(self.forward);
        if depth <= 0.08 || !depth.is_finite() {
            return None;
        }
        Some((
            pos2(
                self.center.x + relative.dot(self.right) * self.focal / depth,
                self.center.y - relative.dot(self.up) * self.focal / depth,
            ),
            depth,
        ))
    }
}

fn project_triangle(camera: OrbitCamera, vertices: &[WeaponVertex]) -> Option<[(Pos2, f32); 3]> {
    Some([
        camera.project(Vec3::from_array(vertices[0].position))?,
        camera.project(Vec3::from_array(vertices[1].position))?,
        camera.project(Vec3::from_array(vertices[2].position))?,
    ])
}

fn draw_grid(painter: &egui::Painter, camera: OrbitCamera) {
    let stroke = Stroke::new(0.6, Color32::from_rgb(38, 51, 62));
    for index in -5..=5 {
        let value = index as f32;
        for (start, end) in [
            (Vec3::new(value, -1.43, -5.0), Vec3::new(value, -1.43, 5.0)),
            (Vec3::new(-5.0, -1.43, value), Vec3::new(5.0, -1.43, value)),
        ] {
            if let (Some((start, _)), Some((end, _))) = (camera.project(start), camera.project(end))
            {
                painter.line_segment([start, end], stroke);
            }
        }
    }
}

fn color32(color: [f32; 3]) -> Color32 {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(channel(color[0]), channel(color[1]), channel(color[2]))
}

fn point_in_triangle(point: Pos2, triangle: [Pos2; 3]) -> bool {
    fn edge(a: Pos2, b: Pos2, point: Pos2) -> f32 {
        (point.x - a.x) * (b.y - a.y) - (point.y - a.y) * (b.x - a.x)
    }
    let a = edge(triangle[0], triangle[1], point);
    let b = edge(triangle[1], triangle[2], point);
    let c = edge(triangle[2], triangle[0], point);
    (a >= 0.0 && b >= 0.0 && c >= 0.0) || (a <= 0.0 && b <= 0.0 && c <= 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangle_hit_test_includes_inside_and_excludes_outside() {
        let triangle = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(0.0, 10.0)];
        assert!(point_in_triangle(pos2(2.0, 2.0), triangle));
        assert!(!point_in_triangle(pos2(9.0, 9.0), triangle));
    }
}
