use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use engine_core::{EntityKind, MapDocument, MapEntity};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selection {
    Entity(usize),
    Model(usize),
}

pub struct MapEditor {
    selected: Option<Selection>,
    zoom: f32,
    pan: Vec2,
}

impl Default for MapEditor {
    fn default() -> Self {
        Self {
            selected: None,
            zoom: 22.0,
            pan: Vec2::ZERO,
        }
    }
}

pub fn sync_spawns(map: &mut MapDocument) {
    map.spawn_points = map
        .entities
        .iter()
        .filter(|entity| matches!(entity.kind, EntityKind::Spawn))
        .map(|entity| entity.position)
        .collect();
}

pub fn migrate_spawns(map: &mut MapDocument) {
    if map
        .entities
        .iter()
        .all(|entity| !matches!(entity.kind, EntityKind::Spawn))
    {
        map.entities.extend(
            map.spawn_points
                .iter()
                .enumerate()
                .map(|(i, position)| MapEntity {
                    name: format!("Player spawn {}", i + 1),
                    kind: EntityKind::Spawn,
                    position: *position,
                    size: None,
                    color: None,
                }),
        );
    }
}

impl MapEditor {
    pub fn select_model(&mut self, index: usize) {
        self.selected = Some(Selection::Model(index));
    }

    pub fn inspector(&mut self, ui: &mut egui::Ui, map: &mut MapDocument) {
        ui.label("Map name");
        ui.text_edit_singleline(&mut map.name);
        ui.horizontal_wrapped(|ui| {
            for (label, kind) in [
                ("Add block", EntityKind::Static),
                ("Add spawn", EntityKind::Spawn),
                ("Add bot", EntityKind::AiStart),
            ] {
                if ui.button(label).clicked() {
                    self.add(map, kind);
                }
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("entity-list")
            .max_height(190.0)
            .show(ui, |ui| {
                for (index, entity) in map.entities.iter().enumerate() {
                    let entry = Selection::Entity(index);
                    if ui
                        .selectable_label(self.selected == Some(entry), &entity.name)
                        .clicked()
                    {
                        self.selected = Some(entry);
                    }
                }
                for (index, model) in map.imported_models.iter().enumerate() {
                    let entry = Selection::Model(index);
                    let name = std::path::Path::new(&model.source)
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or(&model.source);
                    if ui
                        .selectable_label(self.selected == Some(entry), format!("Mesh: {name}"))
                        .clicked()
                    {
                        self.selected = Some(entry);
                    }
                }
            });

        let Some(selected) = self.selected else {
            return;
        };
        ui.separator();
        match selected {
            Selection::Entity(index) => {
                let Some(entity) = map.entities.get_mut(index) else {
                    return;
                };
                ui.label("Entity name");
                ui.text_edit_singleline(&mut entity.name);
                ui.label(kind_name(&entity.kind));
                vector_field(ui, "Position", &mut entity.position, -500.0..=500.0);
                if matches!(entity.kind, EntityKind::Static) {
                    let mut size = entity.block_size();
                    let mut color = entity.color.unwrap_or([0.43, 0.39, 0.30]);
                    if vector_field(ui, "Size", &mut size, 0.1..=500.0) {
                        entity.size = Some(size);
                    }
                    ui.horizontal(|ui| {
                        ui.label("Color");
                        if ui.color_edit_button_rgb(&mut color).changed() {
                            entity.color = Some(color);
                        }
                    });
                }
            }
            Selection::Model(index) => {
                let Some(model) = map.imported_models.get_mut(index) else {
                    return;
                };
                ui.label(&model.source);
                vector_field(ui, "Position", &mut model.position, -500.0..=500.0);
                vector_field(ui, "Scale", &mut model.scale, 0.01..=100.0);
            }
        }
        if ui.button("Remove selected").clicked() {
            match selected {
                Selection::Entity(index) => {
                    map.entities.remove(index);
                }
                Selection::Model(index) => {
                    map.imported_models.remove(index);
                }
            }
            self.selected = None;
        }
        sync_spawns(map);
    }

    fn add(&mut self, map: &mut MapDocument, kind: EntityKind) {
        let index = map.entities.len();
        let (y, size, color) = if matches!(kind, EntityKind::Static) {
            (0.75, Some([1.5; 3]), Some([0.43, 0.39, 0.30]))
        } else {
            (0.0, None, None)
        };
        map.entities.push(MapEntity {
            name: format!("{} {}", kind_name(&kind), index + 1),
            kind,
            position: [-self.pan.x / self.zoom, y, -self.pan.y / self.zoom],
            size,
            color,
        });
        sync_spawns(map);
        self.selected = Some(Selection::Entity(index));
    }

    pub fn canvas(&mut self, ui: &mut egui::Ui, map: &mut MapDocument) {
        ui.horizontal(|ui| {
            ui.strong("Map layout · X / Z");
            ui.add(egui::Slider::new(&mut self.zoom, 4.0..=65.0).text("Zoom"));
            if ui.button("Center").clicked() {
                self.pan = Vec2::ZERO;
            }
        });
        ui.label("Drag an object to move it. Middle drag to pan.");
        let size = ui.available_size().max(vec2(1.0, 1.0));
        let (canvas, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(canvas);
        painter.rect_filled(canvas, 4.0, Color32::from_rgb(20, 27, 34));
        let origin = canvas.center() + self.pan;
        grid(&painter, canvas, origin, self.zoom);

        let entity_rect = |entity: &MapEntity| {
            let center = project(origin, self.zoom, entity.position);
            let extent = if matches!(entity.kind, EntityKind::Static) {
                let [x, _, z] = entity.block_size();
                vec2(x, z).abs() * self.zoom
            } else {
                Vec2::splat(17.0)
            };
            Rect::from_center_size(center, extent)
        };
        let model_rect = |position| {
            Rect::from_center_size(project(origin, self.zoom, position), Vec2::splat(18.0))
        };

        let mut hitboxes = Vec::new();
        for (index, entity) in map.entities.iter().enumerate() {
            let selection = Selection::Entity(index);
            let rect = entity_rect(entity);
            hitboxes.push((selection, rect));
            let color = match entity.kind {
                EntityKind::Static => {
                    let [r, g, b] = entity.color.unwrap_or([0.43, 0.39, 0.30]);
                    Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
                }
                EntityKind::Spawn => Color32::from_rgb(49, 203, 168),
                EntityKind::AiStart => Color32::from_rgb(239, 126, 119),
            };
            if matches!(entity.kind, EntityKind::Static) {
                painter.rect_filled(rect, 2.0, color.gamma_multiply(0.42));
            } else {
                painter.circle_filled(rect.center(), 6.0, color);
            }
            if self.selected == Some(selection) || matches!(entity.kind, EntityKind::Static) {
                let stroke = if self.selected == Some(selection) {
                    Stroke::new(2.0, Color32::WHITE)
                } else {
                    Stroke::new(1.0, color)
                };
                painter.rect_stroke(rect, 2.0, stroke, StrokeKind::Inside);
            }
        }
        for (index, model) in map.imported_models.iter().enumerate() {
            let selection = Selection::Model(index);
            let rect = model_rect(model.position);
            hitboxes.push((selection, rect));
            let color = Color32::from_rgb(125, 162, 255);
            painter.rect_filled(rect.shrink(3.5), 3.0, color);
            if self.selected == Some(selection) {
                painter.rect_stroke(
                    rect,
                    2.0,
                    Stroke::new(2.0, Color32::WHITE),
                    StrokeKind::Inside,
                );
            }
        }

        if response.clicked() || response.drag_started_by(egui::PointerButton::Primary) {
            let pointer = if response.drag_started() {
                ui.input(|input| input.pointer.press_origin())
            } else {
                response.interact_pointer_pos()
            };
            self.selected = pointer.and_then(|point| {
                hitboxes
                    .into_iter()
                    .filter(|(_, rect)| rect.contains(point))
                    .min_by(|(_, a), (_, b)| a.area().total_cmp(&b.area()))
                    .map(|(selected, _)| selected)
            });
        }
        if response.dragged_by(egui::PointerButton::Middle) {
            self.pan += response.drag_delta();
        } else if response.dragged_by(egui::PointerButton::Primary) {
            let delta = response.drag_delta();
            let target = match self.selected {
                Some(Selection::Entity(index)) => map
                    .entities
                    .get_mut(index)
                    .map(|entity| &mut entity.position),
                Some(Selection::Model(index)) => map
                    .imported_models
                    .get_mut(index)
                    .map(|model| &mut model.position),
                None => None,
            };
            if let Some(position) = target {
                position[0] += delta.x / self.zoom;
                position[2] += delta.y / self.zoom;
                sync_spawns(map);
            } else {
                self.pan += delta;
            }
        }
    }
}

fn kind_name(kind: &EntityKind) -> &'static str {
    match kind {
        EntityKind::Static => "Block",
        EntityKind::Spawn => "Player spawn",
        EntityKind::AiStart => "Bot spawn",
    }
}

fn vector_field(
    ui: &mut egui::Ui,
    label: &str,
    values: &mut [f32; 3],
    range: std::ops::RangeInclusive<f32>,
) -> bool {
    ui.label(label);
    ui.horizontal(|ui| {
        let mut changed = false;
        for (value, axis) in values.iter_mut().zip(["X", "Y", "Z"]) {
            ui.label(axis);
            changed |= ui
                .add(egui::DragValue::new(value).range(range.clone()).speed(0.08))
                .changed();
        }
        changed
    })
    .inner
}

fn project(origin: Pos2, zoom: f32, point: [f32; 3]) -> Pos2 {
    origin + vec2(point[0], point[2]) * zoom
}

fn grid(painter: &egui::Painter, canvas: Rect, origin: Pos2, step: f32) {
    let grid = Stroke::new(1.0, Color32::from_rgb(37, 48, 58));
    let axis = Stroke::new(1.5, Color32::from_rgb(70, 89, 104));
    let mut x = canvas.left() + (origin.x - canvas.left()).rem_euclid(step);
    while x < canvas.right() {
        let stroke = if (x - origin.x).abs() < 0.1 {
            axis
        } else {
            grid
        };
        painter.line_segment([pos2(x, canvas.top()), pos2(x, canvas.bottom())], stroke);
        x += step;
    }
    let mut z = canvas.top() + (origin.y - canvas.top()).rem_euclid(step);
    while z < canvas.bottom() {
        let stroke = if (z - origin.y).abs() < 0.1 {
            axis
        } else {
            grid
        };
        painter.line_segment([pos2(canvas.left(), z), pos2(canvas.right(), z)], stroke);
        z += step;
    }
}
