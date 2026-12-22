use engine_core::{ActionPhase, ModelPart, PartRole};
use glam::Vec3;
use net_protocol::{LauncherState, PlayerState};
use scene_assets::{WeaponPose, weapon_geometry};

use super::{Camera, Vertex, vertex};

const SMOKE_PUFFS: usize = 12;
pub(super) const SMOKE_LIFETIME: f32 = 2.2;

#[derive(Clone, Copy)]
pub(super) struct SmokePuff {
    pub age: f32,
    pub seed: u32,
}

impl Default for SmokePuff {
    fn default() -> Self {
        Self {
            age: f32::INFINITY,
            seed: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct LauncherView {
    pub(super) state: Option<LauncherState>,
    pub(super) inspect: f32,
    pub(super) heat: u8,
    pub(super) flash: f32,
    pub(super) smoke: [SmokePuff; SMOKE_PUFFS],
    carrier: f32,
    magazine: f32,
    last_ammo: Option<u8>,
    next_smoke: usize,
    noise_state: u32,
}

impl Default for LauncherView {
    fn default() -> Self {
        Self {
            state: None,
            inspect: 0.0,
            heat: 0,
            flash: 0.0,
            smoke: [SmokePuff::default(); SMOKE_PUFFS],
            carrier: 0.0,
            magazine: 0.0,
            last_ammo: None,
            next_smoke: 0,
            noise_state: 0x4d59_5df4,
        }
    }
}

impl LauncherView {
    pub fn update(&mut self, actor: Option<&PlayerState>, inspecting: bool, dt: f32) {
        self.state = actor.map(|actor| actor.action);
        self.heat = actor.map_or(0, |actor| actor.heat);
        self.flash = (self.flash - dt * 14.0).max(0.0);
        for puff in &mut self.smoke {
            if puff.age.is_finite() {
                puff.age += dt;
                if puff.age > SMOKE_LIFETIME {
                    puff.age = f32::INFINITY;
                }
            }
        }
        let alpha = 1.0 - (-45.0 * dt).exp();
        if let Some(state) = self.state {
            self.carrier += (state.carrier_travel() - self.carrier) * alpha;
            self.magazine += (state.magazine_travel() - self.magazine) * alpha;
            self.note_ammo(state.ammo);
        } else {
            self.carrier = 0.0;
            self.magazine = 0.0;
            self.last_ammo = None;
            self.flash = 0.0;
            self.smoke.fill(SmokePuff::default());
        }
        let inspect = if inspecting { 1.0 } else { 0.0 };
        self.inspect += (inspect - self.inspect) * (1.0 - (-12.0 * dt).exp());
    }

    fn note_ammo(&mut self, ammo: u8) {
        let previous = self.last_ammo.replace(ammo);
        if previous.is_none_or(|previous| ammo >= previous) {
            return;
        }
        self.flash = 1.0;
        for delay in 0..4 {
            self.noise_state = self
                .noise_state
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            self.smoke[self.next_smoke] = SmokePuff {
                age: -(delay as f32) * 0.035,
                seed: self.noise_state,
            };
            self.next_smoke = (self.next_smoke + 1) % SMOKE_PUFFS;
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Muzzle {
    pub position: Vec3,
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
}

pub(super) fn draw(
    vertices: &mut Vec<Vertex>,
    camera: Camera,
    view: LauncherView,
    parts: &[ModelPart],
) -> Option<Muzzle> {
    let state = view.state?;
    // Authoring geometry uses model units. Display scale and pose are only for screen composition.
    let look = camera.direction();
    let camera_right = look.cross(Vec3::Y).normalize();
    let up = camera_right.cross(look);
    let (sin, cos) = (-1.03 * view.inspect).sin_cos();
    let right = camera_right * cos - look * sin;
    let forward = look * cos + camera_right * sin;
    let origin = camera.position
        + look * (0.39 + view.inspect * 0.16)
        + camera_right * (0.125 - view.inspect * 0.12)
        - up * (0.115 - view.inspect * 0.075);
    let light = (up * 0.80 - right * 0.35 + look * 0.45).normalize();
    let heat = f32::from(view.heat) / 255.0;
    let warning = matches!(state.phase, ActionPhase::Empty | ActionPhase::Stalled);
    let geometry = weapon_geometry(
        parts,
        WeaponPose {
            carrier_travel: view.carrier,
            magazine_travel: view.magazine,
        },
    );
    let tip = parts
        .iter()
        .filter(|part| part.role == PartRole::Barrel)
        .max_by(|a, b| {
            (a.position[2] + a.size[2] * 0.5).total_cmp(&(b.position[2] + b.size[2] * 0.5))
        });
    let muzzle = tip.map_or_else(
        || origin + forward * 0.24,
        |part| {
            origin
                + right * (part.position[0] * 0.1)
                + up * (part.position[1] * 0.1)
                + forward * ((part.position[2] + part.size[2] * 0.5) * 0.1 + 0.012)
        },
    );
    vertices.reserve(geometry.len());
    for source in geometry {
        let model_position = Vec3::from_array(source.position) * 0.1;
        let position =
            origin + right * model_position.x + up * model_position.y + forward * model_position.z;
        let model_normal = Vec3::from_array(source.normal);
        let normal = (right * model_normal.x + up * model_normal.y + forward * model_normal.z)
            .normalize_or_zero();
        let shade = 0.42 + normal.dot(light).max(0.0) * 0.58;
        let mut color = source.color.map(|channel| channel * shade);
        if parts
            .get(source.part)
            .is_some_and(|part| part.role == PartRole::Barrel)
        {
            color[0] += heat * 0.22 + view.flash * 0.16;
            color[1] += view.flash * 0.07;
            color[1] *= 1.0 - heat * 0.18;
            color[2] *= 1.0 - heat * 0.30;
        }
        if warning
            && parts
                .get(source.part)
                .is_some_and(|part| matches!(part.role, PartRole::Carrier | PartRole::Magazine))
        {
            color[0] = color[0] * 0.65 + 0.35;
            color[1] = color[1] * 0.80 + 0.10;
        }
        vertices.push(vertex(position, color));
    }
    Some(Muzzle {
        position: muzzle,
        forward,
        right,
        up,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ammo_decrease_creates_flash_and_smoke() {
        let mut view = LauncherView::default();
        view.note_ammo(20);
        assert_eq!(view.flash, 0.0);
        assert!(view.smoke.iter().all(|puff| !puff.age.is_finite()));
        view.note_ammo(19);
        assert_eq!(view.flash, 1.0);
        assert_eq!(
            view.smoke
                .iter()
                .filter(|puff| puff.age.is_finite())
                .count(),
            4
        );
        view.note_ammo(20);
        assert_eq!(view.flash, 1.0);
        assert_eq!(
            view.smoke
                .iter()
                .filter(|puff| puff.age.is_finite())
                .count(),
            4
        );
    }

    #[test]
    fn smoke_ages_out_and_flash_decays() {
        let mut view = LauncherView::default();
        view.note_ammo(1);
        view.note_ammo(0);
        let actor = PlayerState {
            player_id: 1,
            position: [0.0; 3],
            velocity: [0.0; 3],
            yaw: 0.0,
            health: 100,
            heat: 0,
            wear: 0,
            action: LauncherState::new(0, 1, ActionPhase::Empty, 1.0, 0.0),
        };
        view.update(Some(&actor), false, 2.4);
        assert_eq!(view.flash, 0.0);
        assert!(view.smoke.iter().all(|puff| !puff.age.is_finite()));
    }
}
