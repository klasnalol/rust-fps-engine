use std::f32::consts::TAU;

use glam::Vec3;

use super::{
    Vertex,
    launcher::{LauncherView, Muzzle, SMOKE_LIFETIME},
    vertex_rgba,
};

pub(super) fn draw(vertices: &mut Vec<Vertex>, view: LauncherView, muzzle: Muzzle) {
    draw_flash(vertices, view.flash, muzzle);
    draw_smoke(vertices, view, muzzle);
}

fn draw_flash(vertices: &mut Vec<Vertex>, flash: f32, muzzle: Muzzle) {
    if flash <= 0.0 {
        return;
    }
    let center = muzzle.position + muzzle.forward * (0.012 + flash * 0.012);
    let rays = 16;
    for ray in 0..rays {
        let angle = TAU * ray as f32 / rays as f32;
        let next_angle = TAU * (ray + 1) as f32 / rays as f32;
        let radius = if ray % 2 == 0 { 0.095 } else { 0.026 } * flash;
        let next_radius = if (ray + 1) % 2 == 0 { 0.095 } else { 0.026 } * flash;
        let point = |angle: f32, radius: f32| {
            center
                + muzzle.right * (angle.cos() * radius)
                + muzzle.up * (angle.sin() * radius)
                + muzzle.forward * (radius * 0.25)
        };
        let color = if ray % 2 == 0 {
            [1.0, 0.58, 0.10, flash * 0.82]
        } else {
            [1.0, 0.91, 0.55, flash * 0.94]
        };
        vertices.push(vertex_rgba(center, color));
        vertices.push(vertex_rgba(point(angle, radius), color));
        vertices.push(vertex_rgba(point(next_angle, next_radius), color));
    }
}

fn draw_smoke(vertices: &mut Vec<Vertex>, view: LauncherView, muzzle: Muzzle) {
    for puff in view.smoke {
        if !puff.age.is_finite() || puff.age < 0.0 || puff.age > SMOKE_LIFETIME {
            continue;
        }
        let progress = puff.age / SMOKE_LIFETIME;
        let drift_x = random(puff.seed, 1) - 0.5;
        let drift_z = random(puff.seed, 2) - 0.5;
        let center = muzzle.position
            + muzzle.forward * (0.018 + puff.age * 0.055)
            + muzzle.right * (drift_x * puff.age * 0.055)
            + muzzle.forward * (drift_z * puff.age * 0.025)
            + Vec3::Y * (puff.age * 0.075);
        let radius = 0.009 + puff.age * 0.024;
        let shade = 0.31 + random(puff.seed, 3) * 0.12;
        let alpha = (1.0 - progress) * (1.0 - progress) * 0.34;
        let color = [shade, shade * 1.02, shade * 1.04, alpha];
        let segments = 8;
        for segment in 0..segments {
            let angle = TAU * segment as f32 / segments as f32;
            let next = TAU * (segment + 1) as f32 / segments as f32;
            let edge = |angle: f32| {
                center + muzzle.right * (angle.cos() * radius) + muzzle.up * (angle.sin() * radius)
            };
            vertices.push(vertex_rgba(center, color));
            vertices.push(vertex_rgba(edge(angle), color));
            vertices.push(vertex_rgba(edge(next), color));
        }
    }
}

fn random(seed: u32, stream: u32) -> f32 {
    let mut value = seed ^ stream.wrapping_mul(0x9e37_79b9);
    value ^= value >> 16;
    value = value.wrapping_mul(0x7feb_352d);
    value ^= value >> 15;
    value = value.wrapping_mul(0x846c_a68b);
    value ^= value >> 16;
    value as f32 / u32::MAX as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_random_is_deterministic_and_bounded() {
        for seed in [0, 1, 42, u32::MAX] {
            let value = random(seed, 7);
            assert_eq!(value, random(seed, 7));
            assert!((0.0..=1.0).contains(&value));
        }
    }

    #[test]
    fn flash_and_active_smoke_emit_transparent_geometry() {
        let mut view = LauncherView::default();
        view.flash = 0.8;
        view.smoke[0] = super::super::launcher::SmokePuff { age: 0.4, seed: 42 };
        let muzzle = Muzzle {
            position: Vec3::ZERO,
            forward: Vec3::Z,
            right: Vec3::X,
            up: Vec3::Y,
        };
        let mut vertices = Vec::new();
        draw(&mut vertices, view, muzzle);
        assert_eq!(vertices.len(), 16 * 3 + 8 * 3);
        assert!(vertices.iter().all(|vertex| vertex.color[3] > 0.0));
        assert!(vertices.iter().any(|vertex| vertex.color[3] < 1.0));
    }
}
