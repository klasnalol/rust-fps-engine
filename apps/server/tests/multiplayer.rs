use engine_core::ActionPhase;
use game_runtime::BOT_ID;
use net_protocol::{
    BUTTON_FIRE, ClientInput, ClientMessage, LauncherState, MAX_PACKET_BYTES, MAX_PLAYERS,
    PROTOCOL_VERSION, PlayerState, SNAPSHOT_ORBS, ServerMessage, WorldSnapshot, decode_server,
    encode_client, encode_look, encode_server, is_newer,
};
use std::{
    collections::BTreeSet,
    io::{BufRead, BufReader, ErrorKind},
    net::{SocketAddr, UdpSocket},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const POLL_INTERVAL: Duration = Duration::from_millis(25);
const TRANSPORT_DEADLINE: Duration = Duration::from_secs(4);

struct Server(Child);

impl Server {
    fn start() -> (Self, SocketAddr) {
        let map = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/arena.map.ron");
        let mut server = Self(
            Command::new(env!("CARGO_BIN_EXE_game-server"))
                .args(["--bind", "127.0.0.1:0", "--max-players", "16", "--map"])
                .arg(map)
                .stdout(Stdio::piped())
                .spawn()
                .expect("start the dedicated server"),
        );
        let output = server.0.stdout.take().expect("server stdout");
        let (ready, address) = mpsc::sync_channel(1);
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if let Some((_, address)) = line.split_once(" listening on ")
                    && let Some(address) = address.split_whitespace().next()
                    && let Ok(address) = address.parse::<SocketAddr>()
                {
                    let _ = ready.try_send(address);
                }
            }
        });
        let address = address
            .recv_timeout(TRANSPORT_DEADLINE)
            .expect("server announces a bound loopback port");
        (server, address)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Peer {
    socket: UdpSocket,
    id: Option<u32>,
    rejection: Option<String>,
    sequence: u32,
    polls: u32,
    latest: Option<WorldSnapshot>,
    incoming_snapshots: u32,
    dropped_snapshots: u32,
    last_dropped_tick: Option<u32>,
    dropped_inputs: u32,
    simulate_loss: bool,
    buttons: u16,
    reload_id: u8,
}

impl Peer {
    fn connect(address: SocketAddr) -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").expect("bind client");
        socket.connect(address).expect("connect client");
        socket
            .set_nonblocking(true)
            .expect("set client nonblocking");
        Self {
            socket,
            id: None,
            rejection: None,
            sequence: 0,
            polls: 0,
            latest: None,
            incoming_snapshots: 0,
            dropped_snapshots: 0,
            last_dropped_tick: None,
            dropped_inputs: 0,
            simulate_loss: false,
            buttons: 0,
            reload_id: 0,
        }
    }

    fn drive(&mut self, move_axes: [i8; 2]) {
        self.receive();
        self.polls += 1;
        if self.id.is_none() {
            if self.polls % 4 == 1 {
                self.send(ClientMessage::Join {
                    protocol_version: PROTOCOL_VERSION,
                });
            }
            return;
        }
        self.sequence += 1;
        if self.simulate_loss && self.sequence.is_multiple_of(3) {
            self.dropped_inputs += 1;
            return;
        }
        self.send(ClientMessage::Input(ClientInput {
            protocol_version: PROTOCOL_VERSION,
            tick: self.latest.as_ref().map_or(0, |snapshot| snapshot.tick),
            sequence: self.sequence,
            move_axes,
            look: encode_look(0.0, 0.0),
            buttons: self.buttons,
            reload_id: self.reload_id,
        }));
    }

    fn send(&self, message: ClientMessage) {
        let bytes = encode_client(&message).expect("encode client packet");
        self.socket.send(&bytes).expect("send client packet");
    }

    fn receive(&mut self) {
        let mut bytes = [0; MAX_PACKET_BYTES + 1];
        loop {
            let count = match self.socket.recv(&mut bytes) {
                Ok(count) => count,
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => panic!("receive server packet: {error}"),
            };
            match decode_server(&bytes[..count]).expect("decode server packet") {
                ServerMessage::Welcome {
                    protocol_version,
                    player_id,
                } => {
                    assert_eq!(protocol_version, PROTOCOL_VERSION);
                    assert_ne!(player_id, BOT_ID);
                    self.id = Some(player_id);
                }
                ServerMessage::Rejected { reason } => self.rejection = Some(reason),
                ServerMessage::Snapshot(snapshot) => {
                    assert_eq!(snapshot.protocol_version, PROTOCOL_VERSION);
                    self.incoming_snapshots += 1;
                    if self.simulate_loss && self.incoming_snapshots.is_multiple_of(3) {
                        self.dropped_snapshots += 1;
                        self.last_dropped_tick = Some(snapshot.tick);
                        continue;
                    }
                    if self
                        .latest
                        .as_ref()
                        .is_none_or(|previous| is_newer(snapshot.tick, previous.tick))
                    {
                        self.latest = Some(snapshot);
                    }
                }
            }
        }
    }
}

fn until(timeout: Duration, reason: &str, mut poll: impl FnMut() -> bool) {
    let deadline = Instant::now() + timeout;
    while !poll() {
        assert!(Instant::now() < deadline, "{reason}");
        thread::sleep(POLL_INTERVAL);
    }
}

fn drive(peers: &mut [Peer], first_move: [i8; 2]) {
    for (index, peer) in peers.iter_mut().enumerate() {
        peer.drive(if index == 0 { first_move } else { [0, 0] });
    }
}

fn position(snapshot: &WorldSnapshot, actor: u32) -> [f32; 3] {
    snapshot
        .players
        .iter()
        .find(|player| player.player_id == actor)
        .expect("snapshot contains actor")
        .position
}

#[test]
fn full_snapshot_fits_in_one_udp_payload() {
    let player_ids = std::iter::once(BOT_ID).chain((0..MAX_PLAYERS as u32).map(|i| u32::MAX - i));
    let message = ServerMessage::Snapshot(WorldSnapshot {
        protocol_version: PROTOCOL_VERSION,
        tick: u32::MAX,
        players: player_ids
            .map(|player_id| PlayerState {
                player_id,
                position: [6.3, 0.35, -8.5],
                velocity: [-2.5, 0.4, 3.1],
                yaw: 2.4,
                health: 100,
                heat: u8::MAX,
                wear: u8::MAX,
                action: LauncherState::new(u8::MAX, u8::MAX, ActionPhase::Reloading, 1.0, 1.0),
            })
            .collect(),
        orbs: vec![[0.7, 1.2, -9.4]; SNAPSHOT_ORBS],
    });
    let bytes = encode_server(&message).expect("encode full snapshot");
    assert!(
        bytes.len() <= MAX_PACKET_BYTES,
        "{} byte snapshot exceeds the {MAX_PACKET_BYTES} byte datagram budget",
        bytes.len()
    );
    assert_eq!(
        decode_server(&bytes).expect("decode full snapshot"),
        message
    );
}

#[test]
fn sixteen_players_and_ai_recover_from_loss_and_rejoin_after_timeout() {
    let (_server, address) = Server::start();
    let mut peers: Vec<_> = (0..MAX_PLAYERS).map(|_| Peer::connect(address)).collect();
    until(
        TRANSPORT_DEADLINE,
        "all 16 clients should receive a welcome",
        || {
            drive(&mut peers, [0, 0]);
            peers.iter().all(|peer| peer.id.is_some())
        },
    );

    let player_ids: BTreeSet<_> = peers.iter().map(|peer| peer.id.unwrap()).collect();
    assert_eq!(player_ids.len(), MAX_PLAYERS);
    let mut expected_actors = player_ids;
    expected_actors.insert(BOT_ID);
    until(
        TRANSPORT_DEADLINE,
        "each client should see all players and the AI",
        || {
            drive(&mut peers, [0, 0]);
            peers.iter().all(|peer| {
                peer.latest.as_ref().is_some_and(|snapshot| {
                    let actors: BTreeSet<_> = snapshot
                        .players
                        .iter()
                        .map(|player| player.player_id)
                        .collect();
                    actors == expected_actors
                })
            })
        },
    );

    let mut overflow = Peer::connect(address);
    until(
        TRANSPORT_DEADLINE,
        "the 17th player should be rejected",
        || {
            drive(&mut peers, [0, 0]);
            overflow.drive([0, 0]);
            overflow.rejection.is_some()
        },
    );
    assert!(overflow.id.is_none());
    assert!(overflow.rejection.unwrap().contains("full"));

    let moving = peers[0].id.unwrap();
    let before = peers[1].latest.as_ref().unwrap();
    let player_before = position(before, moving);
    let bot_before = position(before, BOT_ID);
    let before_tick = before.tick;
    peers[0].simulate_loss = true;
    until(
        TRANSPORT_DEADLINE,
        "server should move the player and AI despite packet loss",
        || {
            drive(&mut peers, [0, 127]);
            let lossy = &peers[0];
            let observed = peers[1].latest.as_ref().unwrap();
            let recovered = lossy.latest.as_ref().unwrap();
            let bot = position(observed, BOT_ID);
            lossy.dropped_inputs >= 2
                && lossy.dropped_snapshots >= 2
                && is_newer(recovered.tick, before_tick)
                && lossy
                    .last_dropped_tick
                    .is_some_and(|tick| is_newer(recovered.tick, tick))
                && position(observed, moving)[0] > player_before[0] + 0.4
                && position(recovered, moving)[0] > player_before[0] + 0.4
                && (bot[0] - bot_before[0]).hypot(bot[2] - bot_before[2]) > 0.05
        },
    );

    let observed_action = |peers: &[Peer]| {
        peers[1]
            .latest
            .as_ref()
            .unwrap()
            .players
            .iter()
            .find(|player| player.player_id == moving)
            .unwrap()
            .action
    };
    let capacity = observed_action(&peers).capacity;
    assert!(capacity > 0);
    peers[0].buttons = BUTTON_FIRE;
    until(
        TRANSPORT_DEADLINE,
        "a shot should consume ammo on the server",
        || {
            drive(&mut peers, [0, 0]);
            observed_action(&peers).ammo < capacity
        },
    );
    peers[0].buttons = 0;
    until(
        TRANSPORT_DEADLINE,
        "the carrier should finish cycling",
        || {
            drive(&mut peers, [0, 0]);
            observed_action(&peers).phase != ActionPhase::Cycling
        },
    );
    peers[0].reload_id = peers[0].reload_id.wrapping_add(1);
    until(
        TRANSPORT_DEADLINE,
        "the reload phase should replicate",
        || {
            drive(&mut peers, [0, 0]);
            observed_action(&peers).phase == ActionPhase::Reloading
        },
    );
    until(
        TRANSPORT_DEADLINE,
        "reload should restore ammo despite dropped inputs",
        || {
            drive(&mut peers, [0, 0]);
            observed_action(&peers).ammo == capacity
                && observed_action(&peers).phase == ActionPhase::Ready
        },
    );

    let mut disconnected = peers.pop().unwrap();
    let previous_id = disconnected.id.unwrap();
    until(
        Duration::from_secs(8),
        "silent peer should be removed after timeout",
        || {
            drive(&mut peers, [0, 0]);
            let snapshot = peers[1].latest.as_ref().unwrap();
            snapshot.players.len() == MAX_PLAYERS
                && snapshot
                    .players
                    .iter()
                    .all(|player| player.player_id != previous_id)
        },
    );

    disconnected.receive();
    disconnected.id = None;
    disconnected.latest = None;
    until(
        TRANSPORT_DEADLINE,
        "disconnected client should be able to rejoin",
        || {
            drive(&mut peers, [0, 0]);
            disconnected.drive([0, 0]);
            disconnected.id.is_some()
        },
    );
    let new_id = disconnected.id.unwrap();
    assert_ne!(new_id, previous_id);
    until(
        TRANSPORT_DEADLINE,
        "clients should see the new player and retain the AI",
        || {
            drive(&mut peers, [0, 0]);
            disconnected.drive([0, 0]);
            let snapshot = peers[1].latest.as_ref().unwrap();
            snapshot.players.len() == MAX_PLAYERS + 1
                && snapshot
                    .players
                    .iter()
                    .any(|player| player.player_id == new_id)
                && snapshot
                    .players
                    .iter()
                    .any(|player| player.player_id == BOT_ID)
        },
    );
}
