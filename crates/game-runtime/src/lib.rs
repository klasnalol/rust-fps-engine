use engine_core::{NodeGraph, NodeKind, WeaponBake};
use thiserror::Error;

mod action;
pub use action::{CycleView, RuntimeWeapon};

#[derive(Debug, Clone, Default)]
pub struct AiState {
    pub aggression: f32,
    pub target: Option<[f32; 3]>,
}

#[derive(Debug, Error)]
pub enum GraphError {
    #[error("graph has no start node")]
    MissingStart,
    #[error("graph contains a dangling edge from node {0}")]
    DanglingEdge(u32),
    #[error("graph contains duplicate node id {0}")]
    DuplicateNode(u32),
    #[error("graph contains a cycle")]
    Cycle,
}

pub fn evaluate_graph(
    graph: &NodeGraph,
    ai: &mut AiState,
    weapon: &mut RuntimeWeapon,
) -> Result<(), GraphError> {
    let start = graph
        .nodes
        .iter()
        .find(|n| matches!(&n.kind, NodeKind::Start))
        .ok_or(GraphError::MissingStart)?;
    let mut by_id = std::collections::HashMap::new();
    for node in &graph.nodes {
        if by_id.insert(node.id, node).is_some() {
            return Err(GraphError::DuplicateNode(node.id));
        }
    }
    let mut outgoing: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    for edge in &graph.edges {
        if !by_id.contains_key(&edge.from) || !by_id.contains_key(&edge.to) {
            return Err(GraphError::DanglingEdge(edge.from));
        }
        outgoing.entry(edge.from).or_default().push(edge.to);
    }
    let mut actions = Vec::new();
    let mut states = std::collections::HashMap::<u32, u8>::new();
    let mut stack = vec![(start.id, false)];
    while let Some((id, exiting)) = stack.pop() {
        if exiting {
            states.insert(id, 2);
            continue;
        }
        match states.get(&id).copied().unwrap_or(0) {
            1 => return Err(GraphError::Cycle),
            2 => continue,
            _ => {}
        }
        states.insert(id, 1);
        actions.push(&by_id[&id].kind);
        stack.push((id, true));
        if let Some(next) = outgoing.get(&id) {
            stack.extend(next.iter().rev().map(|next_id| (*next_id, false)));
        }
    }
    for action in actions {
        match *action {
            NodeKind::Start => {}
            NodeKind::SetAiAggression { value } => ai.aggression = unit(value),
            NodeKind::SetWeaponHeat { value } => weapon.heat = unit(value),
        }
    }
    Ok(())
}

pub fn unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

mod arena;
pub use arena::{Actor, Arena, BOT_ID, Command, EYE_HEIGHT, Orb, STEP_SECONDS};

use anyhow::Context;
use engine_core::{MapDocument, load_asset};
use mod_runtime::{ModHost, ModInstance};
use std::{collections::BTreeMap, path::Path};

pub struct Session {
    pub arena: Arena,
    module: Option<ModInstance>,
}

impl Session {
    pub fn load(
        map_path: &Path,
        weapon_path: Option<&Path>,
        graph_path: Option<&Path>,
        mod_path: Option<&Path>,
    ) -> anyhow::Result<(MapDocument, Self)> {
        let map = load_asset::<MapDocument>(map_path, "fps-map")
            .with_context(|| format!("load map {}", map_path.display()))?;
        let bake = match weapon_path {
            Some(path) => load_asset::<WeaponBake>(path, "fps-weapon-bake")
                .with_context(|| format!("load launcher bake {}", path.display()))?,
            None => weapon_sim::bake(&weapon_sim::training_design())?,
        };
        weapon_sim::validate_bake(&bake)?;
        let graph = graph_path
            .map(|path| {
                load_asset::<NodeGraph>(path, "fps-node-graph")
                    .with_context(|| format!("load node graph {}", path.display()))
            })
            .transpose()?;
        let module = if let Some(path) = mod_path {
            Some(
                ModHost::new()?
                    .load(path)
                    .with_context(|| format!("load mod {}", path.display()))?,
            )
        } else {
            None
        };
        let arena = Arena::new(&map, bake, graph.as_ref())?;
        Ok((map, Self { arena, module }))
    }

    pub fn step(&mut self, commands: &BTreeMap<u32, Command>) {
        if let Some(module) = &mut self.module {
            match module.tick(self.arena.tick) {
                Ok(actions) => {
                    if let Some(aggression) = actions.ai_aggression {
                        self.arena.set_ai_aggression(aggression);
                    }
                }
                Err(error) => {
                    eprintln!("Gameplay mod stopped at tick {}: {error}", self.arena.tick);
                    self.module = None;
                }
            }
        }
        self.arena.step(commands);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine_core::{GraphEdge, GraphNode};

    #[test]
    fn heat_and_wear_are_applied() {
        let mut bake = weapon_sim::bake(&weapon_sim::training_design()).unwrap();
        bake.heat_per_shot = 0.4;
        bake.heat_limit = 0.65;
        bake.cooling_per_second = 0.0;
        bake.action.feed_tolerance = 1.0;
        let cycle_ticks =
            u16::from(bake.action.retreat_ticks) + u16::from(bake.action.return_ticks);
        let mut weapon = RuntimeWeapon::new(bake);
        assert!(weapon.fire());
        for _ in 0..cycle_ticks {
            weapon.tick(false);
        }
        assert!(weapon.fire());
        for _ in 0..cycle_ticks {
            weapon.tick(false);
        }
        assert!(weapon.overheated());
        assert!(weapon.wear > 0.0);
        assert!(!weapon.fire());
        weapon.bake.cooling_per_second = 0.15;
        weapon.cool(10.0);
        assert!(weapon.fire());
    }

    #[test]
    fn hotter_launcher_wears_faster_from_the_same_shot() {
        let bake = weapon_sim::bake(&weapon_sim::training_design()).unwrap();
        let mut cool = RuntimeWeapon::new(bake);
        let mut warm = cool.clone();
        warm.heat = 0.5;
        assert!(cool.fire() && warm.fire());
        assert!(warm.wear > cool.wear);
    }

    #[test]
    fn invalid_graph_does_not_apply_actions() {
        let bake = weapon_sim::bake(&weapon_sim::training_design()).unwrap();
        let mut weapon = RuntimeWeapon::new(bake);
        let mut ai = AiState::default();
        let mut graph = NodeGraph {
            name: "Setup".into(),
            nodes: vec![
                GraphNode {
                    id: 1,
                    kind: NodeKind::Start,
                    editor_position: None,
                },
                GraphNode {
                    id: 2,
                    kind: NodeKind::SetAiAggression { value: 0.7 },
                    editor_position: None,
                },
            ],
            edges: vec![GraphEdge { from: 1, to: 2 }, GraphEdge { from: 2, to: 1 }],
        };
        assert!(matches!(
            evaluate_graph(&graph, &mut ai, &mut weapon),
            Err(GraphError::Cycle)
        ));
        assert_eq!(ai.aggression, 0.0);
        graph.edges.pop();
        evaluate_graph(&graph, &mut ai, &mut weapon).unwrap();
        assert_eq!(ai.aggression, 0.7);
    }
}
