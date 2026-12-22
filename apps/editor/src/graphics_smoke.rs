use eframe::egui;
use std::{
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

pub type SmokeResult = Arc<OnceLock<Result<String, String>>>;

pub struct GraphicsSmoke {
    result: SmokeResult,
    requested_at: Option<Instant>,
}

impl GraphicsSmoke {
    pub fn new(result: SmokeResult) -> Self {
        Self {
            result,
            requested_at: None,
        }
    }

    pub fn observe(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.result.get().is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if let Some(start) = self.requested_at {
            if start.elapsed() >= Duration::from_secs(12) {
                let _ = self
                    .result
                    .set(Err("Timed out reading an editor frame from the GPU.".into()));
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            return;
        }

        let Some(state) = frame.wgpu_render_state() else {
            let _ = self
                .result
                .set(Err("The editor has no WGPU renderer.".into()));
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };
        let adapter = state.adapter.get_info();
        let result = Arc::clone(&self.result);
        let repaint = ctx.clone();
        self.requested_at = Some(Instant::now());
        ctx.request_screenshot(move |image| {
            let [width, height] = image.resolution();
            let outcome = if width > 0 && height > 0 && has_visible_content(&image) {
                Ok(format!(
                    "Read a rendered {width}x{height} editor frame using {:?} on {}",
                    adapter.backend, adapter.name
                ))
            } else {
                Err("The editor returned an empty or uniform GPU frame.".into())
            };
            let _ = result.set(outcome);
            repaint.request_repaint();
        });
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

fn has_visible_content(image: &egui::ColorImage) -> bool {
    let Some(first) = image.pixels().first() else {
        return false;
    };
    image.pixels().iter().any(|pixel| {
        first.r().abs_diff(pixel.r()) >= 12
            || first.g().abs_diff(pixel.g()) >= 12
            || first.b().abs_diff(pixel.b()) >= 12
    })
}
