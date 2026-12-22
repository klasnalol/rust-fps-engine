use eframe::egui::{self, Color32, Pos2, Rect, Sense, TextureHandle, pos2};
use engine_core::ModelPart;
use glam::Vec3;
use scene_assets::{WeaponPose, WeaponVertex, weapon_geometry};

const NEAR_PLANE: f32 = 0.08;
const NO_PART: usize = usize::MAX;

pub struct WeaponPreview {
    yaw: f32,
    pitch: f32,
    distance: f32,
    target: Vec3,
    wireframe: bool,
    texture: Option<TextureHandle>,
}

impl Default for WeaponPreview {
    fn default() -> Self {
        Self {
            yaw: -0.85,
            pitch: 0.30,
            distance: 7.0,
            target: Vec3::new(0.0, -0.20, 0.35),
            wireframe: false,
            texture: None,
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
            let camera = OrbitCamera::new(self);
            self.target += camera.right * (-delta.x * self.distance * 0.0015)
                + camera.up * (delta.y * self.distance * 0.0015);
        }

        let scale = ui.ctx().pixels_per_point().clamp(1.0, 1.5);
        let size = [
            ((canvas.width() * scale) as usize).clamp(1, 1_200),
            ((canvas.height() * scale) as usize).clamp(1, 700),
        ];
        let camera = OrbitCamera::new(self);
        let geometry = weapon_geometry(parts, pose);
        let frame = rasterize_model(&geometry, camera, size, *selected, self.wireframe);
        match &mut self.texture {
            Some(texture) => texture.set(frame.image, egui::TextureOptions::NEAREST),
            None => {
                self.texture = Some(ui.ctx().load_texture(
                    "weapon-assembly-depth-preview",
                    frame.image,
                    egui::TextureOptions::NEAREST,
                ));
            }
        }
        let painter = ui.painter_at(canvas);
        painter.image(
            self.texture.as_ref().expect("preview texture").id(),
            canvas,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );

        if response.clicked()
            && let Some(pointer) = response.interact_pointer_pos()
            && let Some(index) = image_index(pointer, canvas, size)
            && frame.parts[index] != NO_PART
        {
            *selected = Some(frame.parts[index]);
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
            format!("{} parts · {} triangles", parts.len(), frame.triangle_count),
            egui::FontId::monospace(12.0),
            Color32::from_gray(170),
        );
    }
}

fn image_index(point: Pos2, canvas: Rect, size: [usize; 2]) -> Option<usize> {
    if !canvas.contains(point) {
        return None;
    }
    let x = ((point.x - canvas.left()) / canvas.width() * size[0] as f32) as usize;
    let y = ((point.y - canvas.top()) / canvas.height() * size[1] as f32) as usize;
    (x < size[0] && y < size[1]).then_some(y * size[0] + x)
}

#[derive(Clone, Copy)]
struct OrbitCamera {
    position: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
}

impl OrbitCamera {
    fn new(preview: &WeaponPreview) -> Self {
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
        }
    }

    fn clip_vertex(self, position: Vec3) -> ClipVertex {
        ClipVertex {
            position,
            depth: (position - self.position).dot(self.forward),
        }
    }

    fn screen_vertex(self, vertex: ClipVertex, size: [usize; 2]) -> RasterVertex {
        let relative = vertex.position - self.position;
        let focal = size[1] as f32 * 1.18;
        RasterVertex {
            x: size[0] as f32 * 0.5 + relative.dot(self.right) * focal / vertex.depth,
            y: size[1] as f32 * 0.5 - relative.dot(self.up) * focal / vertex.depth,
            inverse_depth: vertex.depth.recip(),
        }
    }
}

#[derive(Clone, Copy)]
struct ClipVertex {
    position: Vec3,
    depth: f32,
}

fn clip_near(camera: OrbitCamera, positions: [Vec3; 3]) -> Vec<ClipVertex> {
    let input = positions.map(|position| camera.clip_vertex(position));
    let mut output = Vec::with_capacity(4);
    for index in 0..input.len() {
        let previous = input[(index + input.len() - 1) % input.len()];
        let current = input[index];
        let previous_inside = previous.depth >= NEAR_PLANE;
        let current_inside = current.depth >= NEAR_PLANE;
        if previous_inside != current_inside {
            let amount = (NEAR_PLANE - previous.depth) / (current.depth - previous.depth);
            output.push(ClipVertex {
                position: previous.position.lerp(current.position, amount),
                depth: NEAR_PLANE,
            });
        }
        if current_inside {
            output.push(current);
        }
    }
    output
}

#[derive(Clone, Copy)]
struct RasterVertex {
    x: f32,
    y: f32,
    inverse_depth: f32,
}

#[derive(Clone, Copy)]
struct RasterTriangle {
    vertices: [RasterVertex; 3],
    color: Color32,
    part: usize,
    highlight: bool,
}

struct RasterFrame {
    image: egui::ColorImage,
    parts: Vec<usize>,
    triangle_count: usize,
}

fn rasterize_model(
    geometry: &[WeaponVertex],
    camera: OrbitCamera,
    size: [usize; 2],
    selected: Option<usize>,
    wireframe: bool,
) -> RasterFrame {
    let light = Vec3::new(-0.45, 0.80, 0.55).normalize();
    let mut triangles = Vec::with_capacity(geometry.len() / 3);
    for triangle in geometry.as_chunks::<3>().0 {
        let center = (Vec3::from_array(triangle[0].position)
            + Vec3::from_array(triangle[1].position)
            + Vec3::from_array(triangle[2].position))
            / 3.0;
        let normal = Vec3::from_array(triangle[0].normal).normalize_or_zero();
        if normal == Vec3::ZERO || normal.dot(camera.position - center) <= 0.0 {
            continue;
        }
        let diffuse = normal.dot(light).max(0.0);
        let shade = 0.38 + diffuse * 0.62;
        let highlight = selected == Some(triangle[0].part);
        let mut color = triangle[0].color.map(|channel| channel * shade);
        if highlight {
            for channel in &mut color {
                *channel = *channel * 0.80 + 0.20;
            }
        }
        let clipped = clip_near(
            camera,
            triangle.map(|vertex| Vec3::from_array(vertex.position)),
        );
        for index in 1..clipped.len().saturating_sub(1) {
            triangles.push(RasterTriangle {
                vertices: [
                    camera.screen_vertex(clipped[0], size),
                    camera.screen_vertex(clipped[index], size),
                    camera.screen_vertex(clipped[index + 1], size),
                ],
                color: color32(color),
                part: triangle[0].part,
                highlight,
            });
        }
    }
    let triangle_count = triangles.len();
    let (image, parts) = rasterize_triangles(size, &triangles, wireframe);
    RasterFrame {
        image,
        parts,
        triangle_count,
    }
}

fn rasterize_triangles(
    size: [usize; 2],
    triangles: &[RasterTriangle],
    wireframe: bool,
) -> (egui::ColorImage, Vec<usize>) {
    let [width, height] = size;
    let mut pixels = vec![Color32::BLACK; width * height];
    for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
        let amount = y as f32 / height.max(1) as f32;
        let top = Vec3::new(17.0, 26.0, 36.0);
        let bottom = Vec3::new(8.0, 13.0, 19.0);
        let color = top.lerp(bottom, amount);
        row.fill(Color32::from_rgb(
            color.x as u8,
            color.y as u8,
            color.z as u8,
        ));
    }
    let mut depths = vec![0.0_f32; width * height];
    let mut parts = vec![NO_PART; width * height];

    for triangle in triangles {
        let [a, b, c] = triangle.vertices;
        let area = edge(a, b, c.x, c.y);
        if area.abs() < 1.0e-6 {
            continue;
        }
        let min_x = a.x.min(b.x).min(c.x).floor().max(0.0) as isize;
        let max_x = a.x.max(b.x).max(c.x).ceil().min(width as f32) as isize;
        let min_y = a.y.min(b.y).min(c.y).floor().max(0.0) as isize;
        let max_y = a.y.max(b.y).max(c.y).ceil().min(height as f32) as isize;
        for y in min_y..max_y {
            for x in min_x..max_x {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let w0 = edge(b, c, px, py);
                let w1 = edge(c, a, px, py);
                let w2 = edge(a, b, px, py);
                let inside = if area > 0.0 {
                    w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0
                } else {
                    w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0
                };
                if !inside {
                    continue;
                }
                let inverse_depth =
                    (w0 * a.inverse_depth + w1 * b.inverse_depth + w2 * c.inverse_depth) / area;
                let index = y as usize * width + x as usize;
                if inverse_depth > depths[index] {
                    depths[index] = inverse_depth;
                    parts[index] = triangle.part;
                    pixels[index] = if wireframe {
                        triangle.color.gamma_multiply(0.28)
                    } else {
                        triangle.color
                    };
                }
            }
        }
    }

    if wireframe || triangles.iter().any(|triangle| triangle.highlight) {
        for triangle in triangles {
            if !wireframe && !triangle.highlight {
                continue;
            }
            let color = if triangle.highlight {
                Color32::from_rgb(255, 196, 77)
            } else {
                Color32::from_gray(105)
            };
            for edge_index in 0..3 {
                raster_edge(
                    triangle.vertices[edge_index],
                    triangle.vertices[(edge_index + 1) % 3],
                    color,
                    size,
                    &mut depths,
                    &mut pixels,
                );
            }
        }
    }
    (egui::ColorImage::new(size, pixels), parts)
}

fn raster_edge(
    start: RasterVertex,
    end: RasterVertex,
    color: Color32,
    size: [usize; 2],
    depths: &mut [f32],
    pixels: &mut [Color32],
) {
    let steps = (end.x - start.x)
        .abs()
        .max((end.y - start.y).abs())
        .ceil()
        .clamp(1.0, 2_400.0) as usize;
    for step in 0..=steps {
        let amount = step as f32 / steps as f32;
        let x = start.x + (end.x - start.x) * amount;
        let y = start.y + (end.y - start.y) * amount;
        if x < 0.0 || y < 0.0 || x >= size[0] as f32 || y >= size[1] as f32 {
            continue;
        }
        let inverse_depth =
            start.inverse_depth + (end.inverse_depth - start.inverse_depth) * amount;
        let index = y as usize * size[0] + x as usize;
        if inverse_depth + 1.0e-5 >= depths[index] {
            pixels[index] = color;
        }
    }
}

fn edge(a: RasterVertex, b: RasterVertex, x: f32, y: f32) -> f32 {
    (x - a.x) * (b.y - a.y) - (y - a.y) * (b.x - a.x)
}

fn color32(color: [f32; 3]) -> Color32 {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(channel(color[0]), channel(color[1]), channel(color[2]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertex(x: f32, y: f32, depth: f32) -> RasterVertex {
        RasterVertex {
            x,
            y,
            inverse_depth: depth.recip(),
        }
    }

    #[test]
    fn overlapping_parts_need_per_pixel_depth_testing() {
        let varying_depth = RasterTriangle {
            vertices: [
                vertex(0.0, 0.0, 3.0),
                vertex(32.0, 0.0, 5.0),
                vertex(0.0, 32.0, 5.0),
            ],
            color: Color32::RED,
            part: 1,
            highlight: false,
        };
        let constant_depth = RasterTriangle {
            vertices: [
                vertex(0.0, 0.0, 4.0),
                vertex(32.0, 0.0, 4.0),
                vertex(0.0, 32.0, 4.0),
            ],
            color: Color32::BLUE,
            part: 2,
            highlight: false,
        };
        let (image, parts) = rasterize_triangles([32, 32], &[constant_depth, varying_depth], false);
        let index = 2 * 32 + 2;
        assert_eq!(parts[index], 1);
        assert_eq!(image.pixels()[index], Color32::RED);
        let index = 20 * 32 + 2;
        assert_eq!(parts[index], 2);
        assert_eq!(image.pixels()[index], Color32::BLUE);
    }

    #[test]
    fn near_plane_clipping_produces_only_visible_depths() {
        let preview = WeaponPreview {
            distance: 0.01,
            ..WeaponPreview::default()
        };
        let camera = OrbitCamera::new(&preview);
        let center = preview.target;
        let clipped = clip_near(
            camera,
            [
                center + camera.forward * 0.01,
                center + camera.forward,
                center + camera.right,
            ],
        );
        assert!(!clipped.is_empty());
        assert!(clipped.iter().all(|vertex| vertex.depth >= NEAR_PLANE));
    }
}
