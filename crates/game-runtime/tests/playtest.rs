use engine_core::{ActionPhase, GraphEdge, GraphNode, NodeGraph, NodeKind, save_asset};
use game_runtime::{BOT_ID, Command, Session};
use std::{collections::BTreeMap, path::PathBuf};

fn sample_map() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/arena.map.ron")
}

#[test]
fn arena_wall_collides_with_player_and_bot_acts_on_fixed_ticks() {
    let (_, mut session) = Session::load(&sample_map(), None, None, None).unwrap();
    session.arena.add_player(1, 0);
    let bot_start = session.arena.actors[&BOT_ID].position;
    let commands = BTreeMap::from([(
        1,
        Command {
            forward: 1.0,
            yaw: std::f32::consts::FRAC_PI_2,
            ..Default::default()
        },
    )]);
    for _ in 0..140 {
        session.step(&commands);
    }
    let player = &session.arena.actors[&1];
    assert!(
        player.position[2] > 11.0 && player.position[2] < 11.6,
        "{:?}",
        player.position
    );
    assert!(player.position[1].abs() < 0.10);
    assert_ne!(session.arena.actors[&BOT_ID].position, bot_start);
    assert_eq!(session.arena.tick, 140);
}

#[test]
fn saved_bake_graph_and_mod_are_applied_in_the_playtest() {
    let directory =
        std::env::temp_dir().join(format!("fps-authoring-playtest-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let graph = directory.join("demo.logic.ron");
    let bake_file = directory.join("demo.weapon-bake.ron");
    let module = directory.join("demo.wat");
    let design = weapon_sim::training_design();
    let bake = weapon_sim::bake(&design).unwrap();
    save_asset(&bake_file, "fps-weapon-bake", &bake).unwrap();
    save_asset(
        &graph,
        "fps-node-graph",
        &NodeGraph {
            name: "Test setup".into(),
            nodes: vec![
                GraphNode {
                    id: 1,
                    kind: NodeKind::Start,
                    editor_position: None,
                },
                GraphNode {
                    id: 2,
                    kind: NodeKind::SetWeaponHeat { value: 0.4 },
                    editor_position: None,
                },
                GraphNode {
                    id: 3,
                    kind: NodeKind::SetAiAggression { value: 0.0 },
                    editor_position: None,
                },
            ],
            edges: vec![GraphEdge { from: 1, to: 2 }, GraphEdge { from: 1, to: 3 }],
        },
    )
    .unwrap();
    std::fs::write(
        &module,
        r#"
        (module
            (import "fps_v1" "set_ai_aggression" (func $aggression (param i32)))
            (func (export "mod_tick") i32.const 1000 call $aggression))
    "#,
    )
    .unwrap();
    let (_, mut session) =
        Session::load(&sample_map(), Some(&bake_file), Some(&graph), Some(&module)).unwrap();
    session.arena.add_player(1, 0);
    assert_eq!(session.arena.actors[&1].weapon.heat, 0.4);
    assert_eq!(session.arena.actors[&1].weapon.bake, bake);
    let bot_z = session.arena.actors[&BOT_ID].position[2];
    for _ in 0..90 {
        session.step(&BTreeMap::new());
    }
    assert!(session.arena.actors[&BOT_ID].position[2] > bot_z + 1.0);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn projectiles_update_health_and_respect_map_collision() {
    let (mut map, _) = Session::load(&sample_map(), None, None, None).unwrap();
    let bake = weapon_sim::bake(&weapon_sim::training_design()).unwrap();
    let spawn = |map: &engine_core::MapDocument| {
        let mut arena = game_runtime::Arena::new(map, bake.clone(), None).unwrap();
        arena.set_ai_aggression(0.0);
        arena.add_player(1, 0);
        arena
    };
    let blocked = engine_core::MapEntity {
        name: "Test barrier".into(),
        kind: engine_core::EntityKind::Static,
        position: [0.0, 1.1, 1.0],
        size: Some([4.0, 2.2, 0.5]),
        color: None,
    };
    let mut clear_arena = spawn(&map);
    map.entities.push(blocked);
    let mut blocked_arena = spawn(&map);
    let command = BTreeMap::from([(
        1,
        Command {
            yaw: -std::f32::consts::FRAC_PI_2,
            fire: true,
            ..Default::default()
        },
    )]);
    for _ in 0..65 {
        clear_arena.step(&command);
        blocked_arena.step(&command);
    }
    assert!(clear_arena.actors[&BOT_ID].health < 100);
    assert_eq!(blocked_arena.actors[&BOT_ID].health, 100);
}

#[test]
fn arena_uses_baked_capacity_and_refills_after_the_players_reload_command() {
    let (map, _) = Session::load(&sample_map(), None, None, None).unwrap();
    let mut design = weapon_sim::training_design();
    design.action.magazine.capacity = 4;
    let bake = weapon_sim::bake(&design).unwrap();
    let reload_ticks = bake.action.reload_ticks;
    let cycle_ticks = u16::from(bake.action.retreat_ticks) + u16::from(bake.action.return_ticks);
    let mut arena = game_runtime::Arena::new(&map, bake, None).unwrap();
    arena.set_ai_aggression(0.0);
    arena.add_player(1, 0);
    assert_eq!(arena.actors[&1].weapon.cycle_view().ammo, 4);

    let shot = Command {
        fire: true,
        ..Command::default()
    };
    arena.step(&BTreeMap::from([(1, shot)]));
    assert_eq!(arena.actors[&1].weapon.cycle_view().ammo, 3);
    assert!(!arena.orbs.is_empty());

    let reload = Command {
        reload: true,
        ..Command::default()
    };
    arena.step(&BTreeMap::from([(1, reload)]));
    for _ in 1..cycle_ticks {
        arena.step(&BTreeMap::new());
    }
    assert_eq!(
        arena.actors[&1].weapon.cycle_view().phase,
        ActionPhase::Reloading
    );
    for _ in 0..reload_ticks {
        arena.step(&BTreeMap::new());
    }
    let launcher = arena.actors[&1].weapon.cycle_view();
    assert_eq!(launcher.ammo, 4);
    assert_eq!(launcher.phase, ActionPhase::Ready);
}
