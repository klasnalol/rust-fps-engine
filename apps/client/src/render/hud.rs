use engine_core::ActionPhase;
use glam::Vec3;
use winit::dpi::PhysicalSize;

use super::{Vertex, launcher::LauncherView, vertex};

pub(super) fn draw(out: &mut Vec<Vertex>, size: PhysicalSize<u32>, view: LauncherView) {
    let mut hud = Hud {
        out,
        width: size.width as f32,
        height: size.height as f32,
    };
    let screen_scale = (hud.height / 600.0).clamp(0.7, 1.8);
    if view.inspect < 0.5 {
        let x = hud.width * 0.5;
        let y = hud.height * 0.5;
        let offset = 3.0 * screen_scale;
        let arm = 5.0 * screen_scale;
        let thickness = screen_scale;
        let white = [0.90, 0.98, 0.98];
        hud.rect(x - offset - arm, y - thickness, arm, 2.0 * thickness, white);
        hud.rect(x + offset, y - thickness, arm, 2.0 * thickness, white);
        hud.rect(x - thickness, y - offset - arm, 2.0 * thickness, arm, white);
        hud.rect(x - thickness, y + offset, 2.0 * thickness, arm, white);
    }

    let Some(state) = view.state else { return };
    let (label, accent) = match state.phase {
        ActionPhase::Ready => ("READY", [0.27, 0.90, 0.70]),
        ActionPhase::Cycling => ("CYCLE", [0.27, 0.90, 0.70]),
        ActionPhase::Reloading => ("RELOAD", [0.38, 0.70, 0.98]),
        ActionPhase::Empty => ("EMPTY", [0.99, 0.67, 0.20]),
        ActionPhase::Stalled => ("STALLED", [0.98, 0.42, 0.24]),
    };
    let x = hud.width - (182.0 + 14.0) * screen_scale;
    let y = hud.height - (76.0 + 14.0) * screen_scale;
    if x < 0.0 || y < 0.0 {
        return;
    }
    let light = [0.84, 0.93, 0.95];
    let muted = [0.51, 0.67, 0.73];
    hud.rect(
        x,
        y,
        182.0 * screen_scale,
        76.0 * screen_scale,
        [0.027, 0.053, 0.069],
    );
    hud.rect(x, y, 182.0 * screen_scale, 2.0 * screen_scale, accent);
    hud.text(
        x + 10.0 * screen_scale,
        y + 10.0 * screen_scale,
        1.5 * screen_scale,
        "AMMO",
        muted,
    );
    hud.text(
        x + 109.0 * screen_scale,
        y + 10.0 * screen_scale,
        1.4 * screen_scale,
        label,
        accent,
    );
    hud.text(
        x + 10.0 * screen_scale,
        y + 25.0 * screen_scale,
        4.0 * screen_scale,
        &format!("{}/{}", state.ammo, state.capacity),
        light,
    );
    // Heat is visible without relying on the window title during a full-screen session.
    hud.rect(
        x + 10.0 * screen_scale,
        y + 51.0 * screen_scale,
        162.0 * screen_scale,
        3.0 * screen_scale,
        [0.12, 0.17, 0.20],
    );
    hud.rect(
        x + 10.0 * screen_scale,
        y + 51.0 * screen_scale,
        162.0 * screen_scale * f32::from(view.heat) / 255.0,
        3.0 * screen_scale,
        [0.98, 0.49, 0.22],
    );
    hud.text(
        x + 10.0 * screen_scale,
        y + 61.0 * screen_scale,
        1.4 * screen_scale,
        "R RELOAD   I INSPECT",
        muted,
    );
}

struct Hud<'a> {
    out: &'a mut Vec<Vertex>,
    width: f32,
    height: f32,
}

impl Hud<'_> {
    fn rect(&mut self, x: f32, y: f32, width: f32, height: f32, color: [f32; 3]) {
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        let clip = |x, y| Vec3::new(2.0 * x / self.width - 1.0, 1.0 - 2.0 * y / self.height, 0.0);
        let tl = clip(x, y);
        let tr = clip(x + width, y);
        let bl = clip(x, y + height);
        let br = clip(x + width, y + height);
        for position in [tl, bl, tr, tr, bl, br] {
            self.out.push(vertex(position, color));
        }
    }

    fn text(&mut self, x: f32, y: f32, scale: f32, text: &str, color: [f32; 3]) {
        for (column, letter) in text.chars().enumerate() {
            for (row, mask) in glyph(letter).into_iter().enumerate() {
                for pixel in 0..5 {
                    if mask & (16 >> pixel) != 0 {
                        self.rect(
                            x + (column * 6 + pixel) as f32 * scale,
                            y + row as f32 * scale,
                            scale,
                            scale,
                            color,
                        );
                    }
                }
            }
        }
    }
}

// Five pixel-wide display glyphs for the small in-game readout.
fn glyph(letter: char) -> [u8; 5] {
    match letter {
        '0' => [14, 17, 17, 17, 14],
        '1' => [4, 12, 4, 4, 14],
        '2' => [14, 17, 6, 8, 31],
        '3' => [30, 1, 6, 1, 30],
        '4' => [18, 18, 31, 2, 2],
        '5' => [31, 16, 30, 1, 30],
        '6' => [14, 16, 30, 17, 14],
        '7' => [31, 1, 2, 4, 4],
        '8' => [14, 17, 14, 17, 14],
        '9' => [14, 17, 15, 1, 14],
        '/' => [1, 2, 4, 8, 16],
        'A' => [14, 17, 31, 17, 17],
        'C' => [15, 16, 16, 16, 15],
        'D' => [30, 17, 17, 17, 30],
        'E' => [31, 16, 30, 16, 31],
        'I' => [14, 4, 4, 4, 14],
        'L' => [16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 17, 17],
        'N' => [17, 25, 21, 19, 17],
        'O' => [14, 17, 17, 17, 14],
        'P' => [30, 17, 30, 16, 16],
        'R' => [30, 17, 30, 18, 17],
        'S' => [15, 16, 14, 1, 30],
        'T' => [31, 4, 4, 4, 4],
        'Y' => [17, 10, 4, 4, 4],
        _ => [0; 5],
    }
}
