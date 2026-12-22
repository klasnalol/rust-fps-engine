use std::time::Duration;

use eframe::egui;
use engine_core::{
    ActionDesign, ActionPhase, FeedPattern, Finish, MAX_PARTS, MagazineDesign, MaterialPart,
    ModelPart, PartRole, PartShape, WeaponBake, WeaponDesign,
};
use game_audio::AudioSystem;
use game_runtime::{RuntimeWeapon, STEP_SECONDS};
use scene_assets::WeaponPose;

use crate::weapon_preview::WeaponPreview;

pub struct WeaponWorkbench {
    selected: Option<usize>,
    bench: Option<Bench>,
    preview: WeaponPreview,
    audio: AudioSystem,
}

impl Default for WeaponWorkbench {
    fn default() -> Self {
        Self {
            selected: Some(0),
            bench: None,
            preview: WeaponPreview::default(),
            audio: AudioSystem::new(),
        }
    }
}

impl WeaponWorkbench {
    pub fn inspector(&mut self, ui: &mut egui::Ui, design: &mut WeaponDesign) -> bool {
        ui.heading("Launcher settings");
        let mut changed = ui
            .add(egui::TextEdit::singleline(&mut design.name).hint_text("Weapon name"))
            .changed();
        changed |= ui
            .add(
                egui::Slider::new(&mut design.rounds_per_second, 0.5..=20.0)
                    .text("Fire rate limit"),
            )
            .on_hover_text("Requested shots per second. The assembly can impose a lower limit.")
            .changed();
        ui.separator();
        changed |= self.part_inspector(ui, design);
        ui.separator();
        changed |= action_fields(ui, &mut design.action);
        ui.separator();
        changed |= ammunition_fields(ui, design);
        changed
    }

    fn part_inspector(&mut self, ui: &mut egui::Ui, design: &mut WeaponDesign) -> bool {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.heading("Part inspector");
            if ui
                .add_enabled(
                    design.parts.len() < MAX_PARTS,
                    egui::Button::new("Add part"),
                )
                .clicked()
            {
                let part = ModelPart::new(
                    "New part",
                    PartRole::Attachment,
                    PartShape::Block,
                    [0.0, 0.0, 0.0],
                    [0.40, 0.40, 0.40],
                    Finish::Alloy,
                );
                design.parts.push(part);
                self.selected = Some(design.parts.len() - 1);
                changed = true;
            }
        });
        if self
            .selected
            .is_some_and(|index| index >= design.parts.len())
        {
            self.selected = None;
        }
        let Some(index) = self.selected else {
            ui.label("Select a part in the 3D view or assembly list.");
            return changed;
        };

        let mut duplicate = false;
        let mut remove = false;
        ui.horizontal_wrapped(|ui| {
            duplicate = ui
                .add_enabled(
                    design.parts.len() < MAX_PARTS,
                    egui::Button::new("Duplicate"),
                )
                .clicked();
            remove = ui.button("Remove").clicked();
        });
        if duplicate {
            let mut copy = design.parts[index].clone();
            copy.name.push_str(" copy");
            design.parts.insert(index + 1, copy);
            self.selected = Some(index + 1);
            return true;
        }
        if remove {
            design.parts.remove(index);
            self.selected = if design.parts.is_empty() {
                None
            } else {
                Some(index.min(design.parts.len() - 1))
            };
            return true;
        }

        let part = &mut design.parts[index];
        changed |= ui
            .add(egui::TextEdit::singleline(&mut part.name).hint_text("Part name"))
            .changed();
        changed |= role_selector(ui, index, &mut part.role);
        changed |= shape_selector(ui, index, &mut part.shape);
        ui.separator();
        ui.strong("Transform · model units / degrees");
        changed |= vector_field(ui, "Position", &mut part.position, -10.0..=10.0, 0.01);
        changed |= vector_field(ui, "Rotation", &mut part.rotation, -360.0..=360.0, 1.0);
        changed |= vector_field(ui, "Size", &mut part.size, 0.01..=10.0, 0.01);
        ui.separator();
        ui.strong("Fictional material");
        changed |= finish_selector(ui, index, part);
        ui.horizontal(|ui| {
            ui.label("Tint");
            let mut tint = part.tint.map(|channel| f32::from(channel) / 255.0);
            if ui.color_edit_button_rgb(&mut tint).changed() {
                part.tint = tint.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8);
                changed = true;
            }
        });
        changed |= material_fields(ui, &mut part.material);
        changed
    }

    pub fn canvas(
        &mut self,
        ui: &mut egui::Ui,
        design: &mut WeaponDesign,
        baked: Option<&WeaponBake>,
    ) -> bool {
        let mut changed = false;
        egui::ScrollArea::vertical()
            .id_salt("weapon-workbench")
            .show(ui, |ui| {
                let pose = baked
                    .and_then(|bake| {
                        self.bench
                            .as_ref()
                            .filter(|bench| bench.weapon.bake == *bake)
                    })
                    .map(|bench| {
                        let view = bench.weapon.cycle_view();
                        WeaponPose {
                            carrier_travel: view.carrier_travel,
                            magazine_travel: view.magazine_travel,
                        }
                    })
                    .unwrap_or_default();
                self.preview
                    .ui(ui, &design.parts, pose, &mut self.selected);
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Platform presets");
                    for (label, platform) in [
                        ("Arc Carbine", weapon_sim::training_design()),
                        ("AR-15 Northstar", weapon_sim::ar15_platform()),
                        ("AK Emberline", weapon_sim::ak_platform()),
                    ] {
                        if ui.button(label).clicked() {
                            *design = platform;
                            self.selected = Some(0);
                            changed = true;
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Action presets");
                    for (label, action) in [
                        ("Balanced", ActionDesign::default()),
                        ("Quick cycle", preset(0.90, 0.82, FeedPattern::Arc, 10, 0.56)),
                        ("Steady feed", preset(0.45, 0.48, FeedPattern::Flux, 24, 0.90)),
                    ] {
                        if ui.button(label).clicked() && design.action != action {
                            design.action = action;
                            changed = true;
                        }
                    }
                });
                ui.add_space(8.0);
                self.parts(ui, design);
                ui.add_space(8.0);

                let action = &design.action;
                if action.magwell != action.magazine.pattern {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        format!(
                            "{} magazine won't fit the {} magwell. Match them in Action simulation.",
                            action.magazine.pattern, action.magwell
                        ),
                    );
                }
                ui.separator();
                egui::CollapsingHeader::new("Simulation cycle test")
                    .default_open(true)
                    .show(ui, |ui| self.bench_panel(ui, if changed { None } else { baked }));
            });
        changed
    }

    fn parts(&mut self, ui: &mut egui::Ui, design: &WeaponDesign) {
        ui.horizontal_wrapped(|ui| {
            ui.heading("Assembly parts");
            ui.label(format!("{} / {}", design.parts.len(), MAX_PARTS));
        });
        if design.parts.is_empty() {
            ui.label("Add a part to begin building the model.");
            return;
        }
        let columns =
            ((ui.available_width() / 180.0).floor() as usize).clamp(1, design.parts.len());
        for row in design.parts.chunks(columns).enumerate() {
            let (row_index, row) = row;
            ui.columns(columns, |cells| {
                for (column, (part, cell)) in row.iter().zip(cells).enumerate() {
                    let index = row_index * columns + column;
                    let title = format!(
                        "{}\n{} · {}",
                        part.name,
                        part.role.label(),
                        part.material.material
                    );
                    let button = egui::Button::new(title)
                        .selected(self.selected == Some(index))
                        .min_size(egui::vec2(cell.available_width(), 53.0))
                        .wrap();
                    if cell.add(button).clicked() {
                        self.selected = Some(index);
                    }
                }
            });
        }
    }

    fn bench_panel(&mut self, ui: &mut egui::Ui, baked: Option<&WeaponBake>) {
        let Some(bake) = baked else {
            self.bench = None;
            self.audio.reset();
            ui.label("Bake the assembly to fire and reload the 3D model here, or choose Play 3D.");
            return;
        };
        let now = ui.input(|input| input.time);
        if self
            .bench
            .as_ref()
            .is_none_or(|bench| bench.weapon.bake != *bake)
        {
            self.audio.reset();
            self.bench = Some(Bench::new(bake, now));
        }
        let bench = self.bench.as_mut().expect("bench exists for this bake");
        let mut hold_fire = false;
        ui.horizontal_wrapped(|ui| {
            let fire = ui.button("Hold to fire");
            hold_fire = fire.is_pointer_button_down_on();
            if !bench.fire_was_held && (hold_fire || fire.clicked()) {
                bench.pending_fire = true;
            }
            bench.fire_was_held = hold_fire;
            bench.pending_reload |= ui.button("Reload").clicked();
            if ui.button("Reset bench").clicked() {
                *bench = Bench::new(bake, now);
            }
        });
        bench.advance(now, hold_fire);
        let view = bench.weapon.cycle_view();
        self.audio.update(
            view.ammo,
            view.phase,
            view.carrier_travel,
            view.magazine_travel,
        );
        let phase = match view.phase {
            ActionPhase::Ready => "Ready",
            ActionPhase::Cycling => "Cycling",
            ActionPhase::Reloading => "Reloading",
            ActionPhase::Empty => "Empty",
            ActionPhase::Stalled => "Feed stalled · reload to clear",
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("{:02} / {:02} cells", view.ammo, view.capacity));
            ui.separator();
            ui.label(phase);
            ui.separator();
            ui.label(format!(
                "Heat {} · Wear {:.2}%",
                percent(bench.weapon.heat),
                bench.weapon.wear * 100.0
            ));
        });
        ui.label("The 3D carrier, return spring, and magazine above follow this deterministic simulation.");
        if hold_fire
            || bench.pending_fire
            || bench.pending_reload
            || matches!(view.phase, ActionPhase::Cycling | ActionPhase::Reloading)
            || bench.weapon.heat > 0.0
        {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        ui.separator();
        let cycle_ticks =
            u16::from(bake.action.retreat_ticks) + u16::from(bake.action.return_ticks);
        let cycle_rate = (1.0 / STEP_SECONDS) / f32::from(cycle_ticks.max(1));
        let allowed_rate = bake.rounds_per_second.min(cycle_rate);
        egui::Grid::new("baked-assembly")
            .striped(true)
            .show(ui, |ui| {
                for (label, value) in [
                    (
                        "Full cycle",
                        format!("{:.2} s", f32::from(cycle_ticks) * STEP_SECONDS),
                    ),
                    (
                        "Reload",
                        format!(
                            "{:.2} s",
                            f32::from(bake.action.reload_ticks) * STEP_SECONDS
                        ),
                    ),
                    ("Fire rate ceiling", format!("{allowed_rate:.1} shots / s")),
                    ("Feed tolerance", percent(bake.action.feed_tolerance)),
                    ("Damage", bake.damage.to_string()),
                    (
                        "Projectile speed",
                        format!("{:.1} game units / s", bake.projectile_speed),
                    ),
                    (
                        "Heat per shot",
                        format!("{:.2}%", bake.heat_per_shot * 100.0),
                    ),
                    (
                        "Cooling per second",
                        format!("{:.2}%", bake.cooling_per_second * 100.0),
                    ),
                    (
                        "Wear per shot",
                        format!("{:.3}%", bake.wear_per_shot * 100.0),
                    ),
                    ("Heat limit", percent(bake.heat_limit)),
                ] {
                    ui.label(label);
                    ui.monospace(value);
                    ui.end_row();
                }
            });
    }
}

fn action_fields(ui: &mut egui::Ui, action: &mut ActionDesign) -> bool {
    egui::CollapsingHeader::new("Action simulation")
        .default_open(false)
        .show(ui, |ui| {
            let mut changed = ratio(ui, &mut action.carrier_response, "Carrier response")
                .on_hover_text("Higher response shortens the game's carrier travel stage.")
                .changed();
            changed |= ratio(ui, &mut action.spring_return, "Spring return")
                .on_hover_text("Higher return strength closes the fictional action sooner.")
                .changed();
            changed |= feed_selector(ui, "magwell", &mut action.magwell);
            ui.separator();
            ui.strong("Magazine");
            changed |= feed_selector(ui, "magazine", &mut action.magazine.pattern);
            changed |= ui
                .add(egui::Slider::new(&mut action.magazine.capacity, 1..=40).text("Cells"))
                .changed();
            changed |= ratio(ui, &mut action.magazine.feed_stability, "Feed stability").changed();
            changed
        })
        .body_returned
        .unwrap_or(false)
}

fn ammunition_fields(ui: &mut egui::Ui, design: &mut WeaponDesign) -> bool {
    egui::CollapsingHeader::new("Ammunition simulation")
        .default_open(false)
        .show(ui, |ui| {
            let ammo = &mut design.ammunition;
            let mut changed = ui.text_edit_singleline(&mut ammo.name).changed();
            changed |= ratio(ui, &mut ammo.impulse, "Impulse").changed();
            changed |= ratio(ui, &mut ammo.heat, "Heat").changed();
            changed |= ratio(ui, &mut ammo.abrasion, "Abrasion").changed();
            changed
        })
        .body_returned
        .unwrap_or(false)
}

fn role_selector(ui: &mut egui::Ui, index: usize, role: &mut PartRole) -> bool {
    let previous = *role;
    egui::ComboBox::from_id_salt(("part-role", index))
        .selected_text(format!("Role · {}", role.label()))
        .show_ui(ui, |ui| {
            for option in [
                PartRole::Receiver,
                PartRole::Barrel,
                PartRole::Carrier,
                PartRole::Spring,
                PartRole::Magwell,
                PartRole::Magazine,
                PartRole::Attachment,
            ] {
                ui.selectable_value(role, option, option.label());
            }
        });
    *role != previous
}

fn shape_selector(ui: &mut egui::Ui, index: usize, shape: &mut PartShape) -> bool {
    let previous = shape.label();
    let mut selected = None;
    egui::ComboBox::from_id_salt(("part-shape", index))
        .selected_text(format!("Shape · {previous}"))
        .show_ui(ui, |ui| {
            for option in PartShape::BUILT_INS {
                if ui
                    .selectable_label(previous == option.label(), option.label())
                    .clicked()
                {
                    selected = Some(option);
                }
            }
        });
    if let Some(option) = selected {
        *shape = option;
        true
    } else {
        false
    }
}

fn finish_selector(ui: &mut egui::Ui, index: usize, part: &mut ModelPart) -> bool {
    let current = part.material.material.clone();
    let mut selected = None;
    egui::ComboBox::from_id_salt(("part-finish", index))
        .selected_text(format!("Type · {current}"))
        .show_ui(ui, |ui| {
            for finish in Finish::ALL {
                let (material, _) = finish.properties();
                if ui
                    .selectable_label(current == material.material, finish_label(finish))
                    .clicked()
                {
                    selected = Some(finish);
                }
            }
        });
    if let Some(finish) = selected {
        let (material, tint) = finish.properties();
        if part.material != material || part.tint != tint {
            part.material = material;
            part.tint = tint;
            return true;
        }
    }
    false
}

fn finish_label(finish: Finish) -> &'static str {
    match finish {
        Finish::Alloy => "Foam alloy",
        Finish::Ceramic => "Ceramite",
        Finish::Polymer => "Flex polymer",
        Finish::Composite => "Carbon weave",
        Finish::Copper => "Sun alloy",
        Finish::Flux => "Flux glass",
    }
}

fn preset(
    carrier_response: f32,
    spring_return: f32,
    magwell: FeedPattern,
    capacity: u8,
    feed_stability: f32,
) -> ActionDesign {
    ActionDesign {
        carrier_response,
        spring_return,
        magwell,
        magazine: MagazineDesign {
            pattern: magwell,
            capacity,
            feed_stability,
        },
    }
}

fn feed_selector(ui: &mut egui::Ui, slot: &str, pattern: &mut FeedPattern) -> bool {
    let previous = *pattern;
    egui::ComboBox::from_id_salt(slot)
        .selected_text(format!("{} · {}", slot, pattern))
        .show_ui(ui, |ui| {
            for option in [FeedPattern::Arc, FeedPattern::Flux] {
                ui.selectable_value(pattern, option, option.to_string());
            }
        });
    *pattern != previous
}

fn material_fields(ui: &mut egui::Ui, part: &mut MaterialPart) -> bool {
    let mut changed = ui
        .add(egui::TextEdit::singleline(&mut part.material).hint_text("Custom material name"))
        .changed();
    changed |= ratio(ui, &mut part.thermal_mass, "Thermal mass").changed();
    changed |= ratio(ui, &mut part.cooling, "Cooling").changed();
    changed |= ratio(ui, &mut part.wear_resistance, "Wear resistance").changed();
    changed |= ratio(ui, &mut part.heat_tolerance, "Heat tolerance").changed();
    changed
}

fn vector_field(
    ui: &mut egui::Ui,
    label: &str,
    values: &mut [f32; 3],
    range: std::ops::RangeInclusive<f32>,
    speed: f64,
) -> bool {
    ui.label(label);
    ui.horizontal(|ui| {
        let mut changed = false;
        for (value, axis) in values.iter_mut().zip(["X", "Y", "Z"]) {
            ui.label(axis);
            changed |= ui
                .add(
                    egui::DragValue::new(value)
                        .range(range.clone())
                        .speed(speed),
                )
                .changed();
        }
        changed
    })
    .inner
}

fn ratio(ui: &mut egui::Ui, value: &mut f32, name: &str) -> egui::Response {
    ui.add(egui::Slider::new(value, 0.0..=1.0).text(name))
}

fn percent(factor: f32) -> String {
    format!("{:.0}%", factor * 100.0)
}

struct Bench {
    weapon: RuntimeWeapon,
    last_frame: f64,
    pending_time: f64,
    pending_fire: bool,
    fire_was_held: bool,
    pending_reload: bool,
    fire_cooldown: f32,
}

impl Bench {
    fn new(bake: &WeaponBake, now: f64) -> Self {
        Self {
            weapon: RuntimeWeapon::new(bake.clone()),
            last_frame: now,
            pending_time: 0.0,
            pending_fire: false,
            fire_was_held: false,
            pending_reload: false,
            fire_cooldown: 0.0,
        }
    }

    fn advance(&mut self, now: f64, hold_fire: bool) {
        self.pending_time += (now - self.last_frame).clamp(0.0, 0.10);
        self.last_frame = now;
        while self.pending_time >= f64::from(STEP_SECONDS) {
            self.pending_time -= f64::from(STEP_SECONDS);
            self.weapon.tick(std::mem::take(&mut self.pending_reload));
            self.fire_cooldown = (self.fire_cooldown - STEP_SECONDS).max(0.0);
            let request_fire = std::mem::take(&mut self.pending_fire) || hold_fire;
            if request_fire && self.fire_cooldown == 0.0 && self.weapon.fire() {
                self.fire_cooldown = 1.0 / self.weapon.bake.rounds_per_second;
            }
        }
    }
}
