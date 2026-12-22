use clap::Parser;
use game_runtime::{Command, Session};
use net_protocol::{
    BUTTON_FIRE, BUTTON_JUMP, ClientMessage, LauncherState, MAX_PACKET_BYTES, MAX_PLAYERS,
    PROTOCOL_VERSION, PlayerState, SIMULATION_HZ, SNAPSHOT_ORBS, ServerMessage, WorldSnapshot,
    decode_client, decode_look, encode_server, is_newer,
};
use std::{
    collections::{BTreeMap, HashMap},
    net::{SocketAddr, UdpSocket},
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

#[derive(Parser)]
#[command(about = "Dedicated server for the 3D arena")]
struct Args {
    #[arg(long, default_value = "127.0.0.1:27015")]
    bind: SocketAddr,
    #[arg(long, default_value_t = 16)]
    max_players: usize,
    #[arg(long)]
    map: Option<PathBuf>,
    #[arg(long)]
    weapon: Option<PathBuf>,
    #[arg(long)]
    graph: Option<PathBuf>,
    #[arg(long = "mod")]
    module: Option<PathBuf>,
}

struct Peer {
    player_id: u32,
    slot: usize,
    command: Command,
    sequence: Option<u32>,
    reload_id: u8,
    last_seen: Instant,
    last_input: Instant,
}

const PEER_TIMEOUT: Duration = Duration::from_secs(5);
const INPUT_TIMEOUT: Duration = Duration::from_millis(250);

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let (map, mut session) = Session::load(
        &args.map.unwrap_or_else(engine_core::default_map_path),
        args.weapon.as_deref(),
        args.graph.as_deref(),
        args.module.as_deref(),
    )?;
    let max_players = args.max_players.clamp(1, MAX_PLAYERS);
    let socket = UdpSocket::bind(args.bind)?;
    socket.set_nonblocking(true)?;
    println!(
        "{} listening on {} (max {max_players} players)",
        map.name,
        socket.local_addr()?
    );

    let mut peers = HashMap::<SocketAddr, Peer>::new();
    let mut next_player_id = 1u32;
    let tick_duration = Duration::from_secs_f64(1.0 / f64::from(SIMULATION_HZ));
    let mut next_tick = Instant::now();
    let mut buffer = [0u8; MAX_PACKET_BYTES + 1];

    loop {
        // Processing a finite batch prevents input traffic from starving the fixed tick.
        for _ in 0..256 {
            match socket.recv_from(&mut buffer) {
                Ok((size, address)) => {
                    let Ok(message) = decode_client(&buffer[..size]) else {
                        continue;
                    };
                    let now = Instant::now();
                    match message {
                        ClientMessage::Join { protocol_version } => {
                            if protocol_version != PROTOCOL_VERSION {
                                send(
                                    &socket,
                                    address,
                                    &ServerMessage::Rejected {
                                        reason: "Protocol version mismatch".into(),
                                    },
                                );
                                continue;
                            }
                            if let Some(peer) = peers.get_mut(&address) {
                                peer.last_seen = now;
                                welcome(&socket, address, peer.player_id);
                                continue;
                            }
                            let Some(slot) = (0..max_players)
                                .find(|slot| peers.values().all(|peer| peer.slot != *slot))
                            else {
                                send(
                                    &socket,
                                    address,
                                    &ServerMessage::Rejected {
                                        reason: "Server is full".into(),
                                    },
                                );
                                continue;
                            };
                            let id = next_player_id;
                            next_player_id = id.wrapping_add(1).max(1);
                            session.arena.add_player(id, slot);
                            peers.insert(
                                address,
                                Peer {
                                    player_id: id,
                                    slot,
                                    sequence: None,
                                    reload_id: 0,
                                    last_seen: now,
                                    last_input: now,
                                    command: Command {
                                        yaw: session.arena.actors[&id].yaw,
                                        ..Default::default()
                                    },
                                },
                            );
                            welcome(&socket, address, id);
                        }
                        ClientMessage::Input(input)
                            if input.protocol_version == PROTOCOL_VERSION =>
                        {
                            if let Some(peer) = peers.get_mut(&address) {
                                if peer
                                    .sequence
                                    .is_some_and(|sequence| !is_newer(input.sequence, sequence))
                                {
                                    continue;
                                }
                                peer.sequence = Some(input.sequence);
                                peer.last_seen = now;
                                peer.last_input = now;
                                let (yaw, pitch) = decode_look(input.look);
                                let reload = std::mem::take(&mut peer.command.reload)
                                    || input.reload_id != peer.reload_id;
                                peer.reload_id = input.reload_id;
                                peer.command = Command {
                                    strafe: f32::from(input.move_axes[0].max(-127)) / 127.0,
                                    forward: f32::from(input.move_axes[1].max(-127)) / 127.0,
                                    yaw,
                                    pitch,
                                    fire: input.buttons & BUTTON_FIRE != 0,
                                    jump: input.buttons & BUTTON_JUMP != 0,
                                    reload,
                                };
                            }
                        }
                        ClientMessage::Input(_) => {}
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                // Windows can surface an ICMP port-unreachable error for a departed UDP peer.
                Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => continue,
                Err(error) => return Err(error.into()),
            }
        }

        let now = Instant::now();
        if now < next_tick {
            thread::sleep((next_tick - now).min(Duration::from_millis(2)));
            continue;
        }
        peers.retain(|_, peer| {
            let retained = now.duration_since(peer.last_seen) < PEER_TIMEOUT;
            if !retained {
                session.arena.actors.remove(&peer.player_id);
            }
            retained
        });
        let commands: BTreeMap<_, _> = peers
            .values_mut()
            .filter_map(|peer| {
                let command = peer.command;
                peer.command.reload = false;
                (now.duration_since(peer.last_input) < INPUT_TIMEOUT)
                    .then_some((peer.player_id, command))
            })
            .collect();
        session.step(&commands);
        next_tick += tick_duration;
        if now.saturating_duration_since(next_tick) > tick_duration * 4 {
            next_tick = now + tick_duration;
        }

        if session.arena.tick.is_multiple_of(3) && !peers.is_empty() {
            let snapshot = ServerMessage::Snapshot(WorldSnapshot {
                protocol_version: PROTOCOL_VERSION,
                tick: session.arena.tick,
                players: session
                    .arena
                    .actors
                    .iter()
                    .map(|(&player_id, actor)| {
                        let action = actor.weapon.cycle_view();
                        PlayerState {
                            player_id,
                            position: actor.position,
                            velocity: actor.velocity,
                            yaw: actor.yaw,
                            health: actor.health,
                            heat: (actor.weapon.heat * 255.0).round() as u8,
                            wear: (actor.weapon.wear * 255.0).round() as u8,
                            action: LauncherState::new(
                                action.ammo,
                                action.capacity,
                                action.phase,
                                action.carrier_travel,
                                action.magazine_travel,
                            ),
                        }
                    })
                    .collect(),
                orbs: session
                    .arena
                    .orbs
                    .iter()
                    .rev()
                    .take(SNAPSHOT_ORBS)
                    .map(|orb| orb.position)
                    .collect(),
            });
            let bytes = encode_server(&snapshot)?;
            if bytes.len() <= MAX_PACKET_BYTES {
                for &address in peers.keys() {
                    let _ = socket.send_to(&bytes, address);
                }
            }
        }
    }
}

fn welcome(socket: &UdpSocket, address: SocketAddr, player_id: u32) {
    send(
        socket,
        address,
        &ServerMessage::Welcome {
            protocol_version: PROTOCOL_VERSION,
            player_id,
        },
    );
}

fn send(socket: &UdpSocket, address: SocketAddr, message: &ServerMessage) {
    if let Ok(bytes) = encode_server(message) {
        let _ = socket.send_to(&bytes, address);
    }
}
