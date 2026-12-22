use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2,
};
use engine_core::{GraphEdge, GraphNode, NodeGraph, NodeKind};
use std::collections::{HashMap, HashSet};

const NODE_SIZE: Vec2 = vec2(158.0, 58.0);
const FRAME: Color32 = Color32::from_rgb(55, 72, 88);
const ACCENT: Color32 = Color32::from_rgb(80, 207, 179);

#[derive(Default)]
pub struct GraphEditor {
    selected: Option<u32>,
    from: Option<u32>,
    pan: Vec2,
}

impl GraphEditor {
    pub fn inspector(&mut self, ui: &mut egui::Ui, graph: &mut NodeGraph, status: &mut String) {
        ui.label("Graph name");
        ui.text_edit_singleline(&mut graph.name);
        ui.horizontal_wrapped(|ui| {
            if graph
                .nodes
                .iter()
                .all(|node| !matches!(node.kind, NodeKind::Start))
                && ui.button("Add Start").clicked()
            {
                self.add(graph, NodeKind::Start);
            }
            if ui.button("Add aggression").clicked() {
                self.add(graph, NodeKind::SetAiAggression { value: 0.5 });
            }
            if ui.button("Add heat").clicked() {
                self.add(graph, NodeKind::SetWeaponHeat { value: 0.2 });
            }
        });
        let Some(id) = self.selected else { return };
        let Some(node) = graph.nodes.iter_mut().find(|node| node.id == id) else {
            return;
        };
        ui.separator();
        ui.strong(node_name(&node.kind));
        match &mut node.kind {
            NodeKind::Start => {
                ui.label("Runs when the match starts.");
            }
            NodeKind::SetAiAggression { value } => {
                ui.add(egui::Slider::new(value, 0.0..=1.0).text("Aggression"));
            }
            NodeKind::SetWeaponHeat { value } => {
                ui.add(egui::Slider::new(value, 0.0..=1.0).text("Heat"));
            }
        }

        let mut unlink = None;
        for edge in graph
            .edges
            .iter()
            .filter(|edge| edge.from == id || edge.to == id)
        {
            ui.horizontal(|ui| {
                ui.label(format!("#{} → #{}", edge.from, edge.to));
                if ui.button("Disconnect").clicked() {
                    unlink = Some((edge.from, edge.to));
                }
            });
        }
        if let Some((from, to)) = unlink {
            graph
                .edges
                .retain(|edge| edge.from != from || edge.to != to);
            *status = format!("Disconnected nodes #{from} and #{to}.");
        }
        if ui.button("Remove node").clicked() {
            graph.nodes.retain(|node| node.id != id);
            graph.edges.retain(|edge| edge.from != id && edge.to != id);
            self.selected = None;
            if self.from == Some(id) {
                self.from = None;
            }
        }
    }

    fn add(&mut self, graph: &mut NodeGraph, kind: NodeKind) {
        let id = (1..=u32::MAX).find(|id| graph.nodes.iter().all(|node| node.id != *id));
        if let Some(id) = id {
            graph.nodes.push(GraphNode {
                id,
                kind,
                editor_position: None,
            });
            self.selected = Some(id);
        }
    }

    pub fn canvas(&mut self, ui: &mut egui::Ui, graph: &mut NodeGraph, status: &mut String) {
        ui.horizontal_wrapped(|ui| {
            ui.strong("Event graph");
            if ui.button("Reset view").clicked() {
                self.pan = Vec2::ZERO;
            }
            if self.from.is_some() && ui.button("Cancel link").clicked() {
                self.from = None;
            }
        });
        match self.from {
            Some(id) => ui.label(format!(
                "Choose an input port for the link from node #{id}."
            )),
            None => ui
                .label("Click an output on the right, then an input on the left to connect nodes."),
        };
        let (canvas, background) =
            ui.allocate_exact_size(ui.available_size().max(Vec2::splat(1.0)), Sense::drag());
        let painter = ui.painter_at(canvas);
        painter.rect_filled(canvas, 4.0, Color32::from_rgb(20, 27, 34));
        let origin = canvas.min + self.pan;
        draw_grid(&painter, canvas, origin);

        let mut positions = HashMap::new();
        for (index, node) in graph.nodes.iter().enumerate() {
            let [x, y] = node.editor_position.unwrap_or(default_position(index));
            positions.insert(node.id, Rect::from_min_size(origin + vec2(x, y), NODE_SIZE));
        }
        for edge in &graph.edges {
            if let (Some(from), Some(to)) = (positions.get(&edge.from), positions.get(&edge.to)) {
                draw_link(&painter, from.right_center(), to.left_center(), ACCENT);
            }
        }
        if let Some(from) = self.from.and_then(|id| positions.get(&id))
            && let Some(pointer) = ui.input(|input| input.pointer.hover_pos())
        {
            draw_link(
                &painter,
                from.right_center(),
                pointer,
                ACCENT.gamma_multiply(0.55),
            );
        }

        let mut input_target = None;
        for (index, node) in graph.nodes.iter_mut().enumerate() {
            let rect = positions[&node.id];
            // Bound interaction to the canvas, including nodes moved outside its view.
            if !rect.expand(12.0).intersects(canvas) {
                continue;
            }
            let id = ui.scope_id().with(("graph-node", node.id));
            let body = ui.interact(rect.intersect(canvas), id, Sense::click_and_drag());
            if body.clicked() || body.drag_started() {
                self.selected = Some(node.id);
            }
            if body.dragged() {
                let [x, y] = node.editor_position.unwrap_or(default_position(index));
                let delta = body.drag_delta();
                node.editor_position = Some([x + delta.x, y + delta.y]);
            }
            let selected = self.selected == Some(node.id);
            painter.rect_filled(rect, 6.0, Color32::from_rgb(32, 46, 57));
            painter.rect_stroke(
                rect,
                6.0,
                Stroke::new(1.5, if selected { ACCENT } else { FRAME }),
                StrokeKind::Inside,
            );
            painter.text(
                rect.center() - vec2(0.0, 9.0),
                Align2::CENTER_CENTER,
                node_name(&node.kind),
                FontId::proportional(15.0),
                Color32::WHITE,
            );
            painter.text(
                rect.center() + vec2(0.0, 12.0),
                Align2::CENTER_CENTER,
                node_subtitle(node),
                FontId::monospace(11.5),
                Color32::from_rgb(173, 191, 202),
            );

            if port(
                ui,
                &painter,
                canvas,
                rect.right_center(),
                id.with("output"),
                true,
            ) {
                self.from = Some(node.id);
                self.selected = Some(node.id);
            }
            if !matches!(node.kind, NodeKind::Start)
                && port(
                    ui,
                    &painter,
                    canvas,
                    rect.left_center(),
                    id.with("input"),
                    self.from.is_some(),
                )
            {
                input_target = Some(node.id);
            }
        }
        if let (Some(from), Some(to)) = (self.from, input_target) {
            if from == to || reaches(graph, to, from) {
                *status = "That link would create a cycle.".into();
            } else if graph
                .edges
                .iter()
                .any(|edge| edge.from == from && edge.to == to)
            {
                *status = "Those ports are already connected.".into();
            } else {
                graph.edges.push(GraphEdge { from, to });
                self.selected = Some(to);
                *status = format!("Connected nodes #{from} and #{to}.");
            }
            self.from = None;
        }
        if background.dragged() {
            self.pan += background.drag_delta();
        }
    }
}

fn reaches(graph: &NodeGraph, start: u32, goal: u32) -> bool {
    let mut seen = HashSet::new();
    let mut pending = vec![start];
    while let Some(node) = pending.pop() {
        if node == goal {
            return true;
        }
        if seen.insert(node) {
            pending.extend(
                graph
                    .edges
                    .iter()
                    .filter(|edge| edge.from == node)
                    .map(|edge| edge.to),
            );
        }
    }
    false
}

fn default_position(index: usize) -> [f32; 2] {
    [
        30.0 + (index % 2) as f32 * 222.0,
        32.0 + (index / 2) as f32 * 105.0,
    ]
}

fn node_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Start => "Match Start",
        NodeKind::SetAiAggression { .. } => "Set AI Aggression",
        NodeKind::SetWeaponHeat { .. } => "Set Weapon Heat",
    }
}

fn node_subtitle(node: &GraphNode) -> String {
    match &node.kind {
        NodeKind::Start => format!("#{}  Event", node.id),
        NodeKind::SetAiAggression { value } | NodeKind::SetWeaponHeat { value } => {
            format!("#{}  {:.0}%", node.id, value * 100.0)
        }
    }
}

fn port(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    canvas: Rect,
    center: Pos2,
    id: egui::Id,
    active: bool,
) -> bool {
    let bounds = Rect::from_center_size(center, Vec2::splat(20.0));
    if !bounds.intersects(canvas) {
        return false;
    }
    let response = ui.interact(bounds.intersect(canvas), id, Sense::click());
    let color = if active || response.hovered() {
        ACCENT
    } else {
        FRAME
    };
    painter.circle_filled(center, 6.5, color);
    painter.circle_stroke(center, 6.5, Stroke::new(1.0, Color32::from_rgb(17, 25, 32)));
    response.clicked()
}

fn draw_link(painter: &egui::Painter, from: Pos2, to: Pos2, color: Color32) {
    let bend = ((to.x - from.x).abs() * 0.45).clamp(26.0, 130.0);
    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
        [from, from + vec2(bend, 0.0), to - vec2(bend, 0.0), to],
        false,
        Color32::TRANSPARENT,
        Stroke::new(2.0, color),
    ));
}

fn draw_grid(painter: &egui::Painter, bounds: Rect, origin: Pos2) {
    let step = 24.0;
    let color = Color32::from_rgb(44, 57, 70);
    let mut x = bounds.left() + (origin.x - bounds.left()).rem_euclid(step);
    while x < bounds.right() {
        let mut y = bounds.top() + (origin.y - bounds.top()).rem_euclid(step);
        while y < bounds.bottom() {
            painter.circle_filled(pos2(x, y), 1.0, color);
            y += step;
        }
        x += step;
    }
}
