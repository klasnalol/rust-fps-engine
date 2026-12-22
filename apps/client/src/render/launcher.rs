use engine_core::{ActionPhase, ModelPart, PartRole};
use glam::Vec3;
use net_protocol::{LauncherState, PlayerState};
use scene_assets::{WeaponPose, weapon_geometry};

use super::{Camera, Vertex, vertex};

#[derive(Default, Clone, Copy)]
pub struct LauncherView {
    pub(super) state: Option<LauncherState>,
    pub(super) inspect: f32,
    pub(super) heat: u8,
    carrier: f32,
    magazine: f32,
}

impl LauncherView {
    pub fn update(&mut self, actor: Option<&PlayerState>, inspecting: bool, dt: f32) {
        self.state = actor.map(|actor| actor.action);
        self.heat = actor.map_or(0, |actor| actor.heat);
        let alpha = 1.0 - (-45.0 * dt).exp();
        if let Some(state) = self.state {
            self.carrier += (state.carrier_travel() - self.carrier) * alpha;
            self.magazine += (state.magazine_travel() - self.magazine) * alpha;
        } else {
            self.carrier = 0.0;
            self.magazine = 0.0;
        }
        let inspect = if inspecting { 1.0 } else { 0.0 };
        self.inspect += (inspect - self.inspect) * (1.0 - (-12.0 * dt).exp());
    }
}

pub(super) fn draw(
    vertices: &mut Vec<Vertex>,
    camera: Camera,
    view: LauncherView,
    parts: &[ModelPart],
) {
    let Some(state) = view.state else { return };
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
            color[0] += heat * 0.22;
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
}
