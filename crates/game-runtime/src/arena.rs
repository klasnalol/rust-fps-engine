use std::collections::BTreeMap;

use engine_core::{ActionPhase, EntityKind, MapDocument, NodeGraph, WeaponBake};
use rapier3d::{control::KinematicCharacterController, prelude::*};

use crate::{AiState, GraphError, RuntimeWeapon, evaluate_graph, unit};

pub const STEP_SECONDS: f32 = 1.0 / 60.0;
pub const EYE_HEIGHT: f32 = 1.6;
pub const BOT_ID: u32 = 0;
const BODY_CENTER: f32 = 0.9;
const MAX_ORBS: usize = 256;

#[derive(Clone, Copy, Debug, Default)]
pub struct Command {
    pub strafe: f32,
    pub forward: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub fire: bool,
    pub jump: bool,
    pub reload: bool,
}

#[derive(Clone)]
pub struct Actor {
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub yaw: f32,
    pub health: u16,
    pub weapon: RuntimeWeapon,
    grounded: bool,
    cooldown: f32,
    respawn: f32,
    spawn: [f32; 3],
}

#[derive(Clone)]
pub struct Orb {
    pub position: [f32; 3],
    velocity: Vector,
    owner: u32,
    damage: u16,
    life: f32,
}

pub struct Arena {
    pub actors: BTreeMap<u32, Actor>,
    pub orbs: Vec<Orb>,
    pub tick: u32,
    physics: PhysicsWorld,
    spawns: Vec<[f32; 3]>,
    initial_weapon: RuntimeWeapon,
    aggression: f32,
}

impl Arena {
    pub fn new(
        map: &MapDocument,
        bake: WeaponBake,
        graph: Option<&NodeGraph>,
    ) -> Result<Self, GraphError> {
        let mut physics = PhysicsWorld::new();
        physics.integration_parameters.dt = STEP_SECONDS;
        for block in map
            .entities
            .iter()
            .filter(|entity| entity.kind == EntityKind::Static)
        {
            let half = Vector::from_array(block.block_size()) * 0.5;
            let position = Vector::from_array(block.position);
            if half.is_finite() && half.min_element() > 0.0 && position.is_finite() {
                physics
                    .colliders
                    .insert(ColliderBuilder::cuboid(half.x, half.y, half.z).translation(position));
            }
        }
        physics.step();
        let mut weapon = RuntimeWeapon::new(bake);
        let mut ai = AiState {
            aggression: 0.55,
            ..Default::default()
        };
        if let Some(graph) = graph {
            evaluate_graph(graph, &mut ai, &mut weapon)?;
        }
        let mut spawns: Vec<_> = map
            .entities
            .iter()
            .filter(|entity| entity.kind == EntityKind::Spawn)
            .map(|entity| entity.position)
            .filter(|position| position.iter().all(|axis| axis.is_finite()))
            .collect();
        if spawns.is_empty() {
            spawns.extend(
                map.spawn_points
                    .iter()
                    .copied()
                    .filter(|position| position.iter().all(|axis| axis.is_finite())),
            );
        }
        if spawns.is_empty() {
            spawns.push([0.0, 0.0, 4.0]);
        }
        let bot_spawn = map
            .entities
            .iter()
            .find(|entity| {
                entity.kind == EntityKind::AiStart
                    && entity.position.iter().all(|axis| axis.is_finite())
            })
            .map_or([0.0, 0.0, -4.0], |entity| entity.position);
        let mut arena = Self {
            actors: BTreeMap::new(),
            orbs: Vec::new(),
            tick: 0,
            physics,
            spawns,
            initial_weapon: weapon,
            aggression: ai.aggression,
        };
        arena.spawn(BOT_ID, bot_spawn);
        Ok(arena)
    }

    pub fn add_player(&mut self, id: u32, slot: usize) {
        self.spawn(id, self.spawns[slot % self.spawns.len()]);
    }

    fn spawn(&mut self, id: u32, position: [f32; 3]) {
        let facing = self
            .actors
            .get(&BOT_ID)
            .map_or(-std::f32::consts::FRAC_PI_2, |bot| {
                (bot.position[2] - position[2]).atan2(bot.position[0] - position[0])
            });
        self.actors.insert(
            id,
            Actor {
                position,
                velocity: [0.0; 3],
                yaw: facing,
                health: 100,
                weapon: self.initial_weapon.clone(),
                grounded: false,
                cooldown: 0.0,
                respawn: 0.0,
                spawn: position,
            },
        );
    }

    pub fn set_ai_aggression(&mut self, value: f32) {
        self.aggression = unit(value);
    }

    pub fn step(&mut self, commands: &BTreeMap<u32, Command>) {
        self.tick = self.tick.wrapping_add(1);
        let bot = self.bot_command();
        let queries = self.physics.query_pipeline();
        for (&id, actor) in &mut self.actors {
            if actor.health == 0 || actor.position[1] < -40.0 {
                actor.respawn += STEP_SECONDS;
                if actor.respawn >= 2.0 {
                    actor.health = 100;
                    actor.respawn = 0.0;
                    actor.position = actor.spawn;
                    actor.velocity = [0.0; 3];
                    actor.weapon = self.initial_weapon.clone();
                    actor.grounded = false;
                    actor.cooldown = 0.0;
                }
                continue;
            }
            let command = if id == BOT_ID {
                bot
            } else {
                commands.get(&id).copied().unwrap_or(Command {
                    yaw: actor.yaw,
                    ..Default::default()
                })
            };
            actor.yaw = command.yaw;
            move_actor(
                actor,
                command,
                &queries,
                if id == BOT_ID { 3.1 } else { 5.0 },
            );
            actor.weapon.tick(command.reload);
            actor.cooldown = (actor.cooldown - STEP_SECONDS).max(0.0);
            if command.fire
                && actor.cooldown == 0.0
                && self.orbs.len() < MAX_ORBS
                && actor.weapon.fire()
            {
                let direction = Vector::new(
                    command.yaw.cos() * command.pitch.cos(),
                    command.pitch.sin(),
                    command.yaw.sin() * command.pitch.cos(),
                );
                actor.cooldown = if id == BOT_ID {
                    0.65
                } else {
                    1.0 / actor.weapon.bake.rounds_per_second
                };
                self.orbs.push(Orb {
                    position: (Vector::from_array(actor.position) + Vector::Y * EYE_HEIGHT)
                        .to_array(),
                    velocity: direction * actor.weapon.bake.projectile_speed,
                    owner: id,
                    damage: if id == BOT_ID {
                        10
                    } else {
                        actor.weapon.bake.damage
                    },
                    life: 2.0,
                });
            }
        }
        self.orbs.retain_mut(|orb| {
            let origin = Vector::from_array(orb.position);
            let distance = orb.velocity.length() * STEP_SECONDS;
            let direction = orb.velocity.normalize();
            let wall = queries
                .cast_ray(&Ray::new(origin, direction), distance, true)
                .map(|(_, toi)| toi);
            let mut closest = wall.unwrap_or(distance);
            let mut hit = None;
            for (&id, actor) in &self.actors {
                if id == orb.owner || actor.health == 0 {
                    continue;
                }
                // The abstract game avatar uses two overlapping collision volumes.
                for center_height in [0.85, 1.45] {
                    let center = Vector::from_array(actor.position) + Vector::Y * center_height;
                    let offset = center - origin;
                    let along = offset.dot(direction);
                    let discriminant =
                        0.40_f32.powi(2) - (offset - along * direction).length_squared();
                    if discriminant >= 0.0 && along + discriminant.sqrt() >= 0.0 {
                        let entry = (along - discriminant.sqrt()).max(0.0);
                        if entry <= distance && entry < closest {
                            closest = entry;
                            hit = Some(id);
                        }
                    }
                }
            }
            if let Some(id) = hit {
                let actor = self
                    .actors
                    .get_mut(&id)
                    .expect("hit refers to a current actor");
                actor.health = actor.health.saturating_sub(orb.damage);
                return false;
            }
            orb.position = (origin + orb.velocity * STEP_SECONDS).to_array();
            orb.life -= STEP_SECONDS;
            wall.is_none() && orb.life > 0.0
        });
        self.physics.step();
    }

    fn bot_command(&self) -> Command {
        let bot = &self.actors[&BOT_ID];
        let reload = matches!(
            bot.weapon.cycle_view().phase,
            ActionPhase::Empty | ActionPhase::Stalled
        );
        let origin = Vector::from_array(bot.position);
        let target = self
            .actors
            .iter()
            .filter(|(id, actor)| **id != BOT_ID && actor.health > 0)
            .map(|(_, actor)| Vector::from_array(actor.position) - origin)
            .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
        let Some(delta) = target else {
            return Command {
                yaw: bot.yaw,
                reload,
                ..Default::default()
            };
        };
        let distance = delta.length();
        let visible = distance > 0.01
            && self
                .physics
                .cast_ray(
                    &Ray::new(origin + Vector::Y * EYE_HEIGHT, delta.normalize()),
                    distance,
                    true,
                    QueryFilter::default(),
                )
                .is_none();
        let phase = (self.tick as f32 * STEP_SECONDS * 1.3).sin();
        Command {
            yaw: delta.z.atan2(delta.x),
            pitch: delta.y.atan2(delta.x.hypot(delta.z)),
            forward: if !visible || distance > 8.0 {
                self.aggression
            } else {
                0.0
            },
            strafe: phase * if visible { 0.35 } else { 0.85 },
            fire: visible && distance < 7.0 + self.aggression * 14.0 && self.aggression > 0.0,
            jump: false,
            reload,
        }
    }
}

fn move_actor(actor: &mut Actor, command: Command, queries: &QueryPipeline, speed: f32) {
    let (sin, cos) = command.yaw.sin_cos();
    let forward = Vector::new(cos, 0.0, sin);
    let right = Vector::new(-sin, 0.0, cos);
    let mut velocity =
        (forward * command.forward + right * command.strafe).clamp_length_max(1.0) * speed;
    velocity.y = if actor.grounded && command.jump {
        5.0
    } else {
        (actor.velocity[1] - 15.0 * STEP_SECONDS).max(-20.0)
    };
    let center = Vector::from_array(actor.position) + Vector::Y * BODY_CENTER;
    let movement = KinematicCharacterController::default().move_shape(
        STEP_SECONDS,
        queries,
        &Capsule::new_y(0.55, 0.32),
        &Pose::from_translation(center),
        velocity * STEP_SECONDS,
        |_| {},
    );
    actor.grounded = movement.grounded;
    actor.position = (Vector::from_array(actor.position) + movement.translation).to_array();
    actor.velocity = (movement.translation / STEP_SECONDS).to_array();
}
