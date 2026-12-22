use crate::render::Camera;
use game_runtime::Command;
use net_protocol::{
    BUTTON_FIRE, BUTTON_JUMP, ClientInput, ClientMessage, MAX_PACKET_BYTES, MAX_PLAYERS,
    PROTOCOL_VERSION, SNAPSHOT_ORBS, ServerMessage, WorldSnapshot, decode_server, encode_client,
    encode_look, is_newer,
};
use std::{
    io::ErrorKind,
    net::{SocketAddr, UdpSocket},
    time::{Duration, Instant},
};

pub struct NetworkClient {
    socket: UdpSocket,
    pub player_id: Option<u32>,
    pub snapshot: Option<WorldSnapshot>,
    sequence: u32,
    reload_id: u8,
    last_join: Instant,
    last_seen: Instant,
    status: String,
    needs_initial_yaw: bool,
}

impl NetworkClient {
    pub fn connect(server: SocketAddr) -> anyhow::Result<Self> {
        let socket = UdpSocket::bind(if server.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        })?;
        socket.connect(server)?;
        socket.set_nonblocking(true)?;
        let now = Instant::now();
        Ok(Self {
            socket,
            player_id: None,
            snapshot: None,
            sequence: 0,
            reload_id: 0,
            last_join: now - Duration::from_secs(1),
            last_seen: now,
            status: format!("Joining {server}"),
            needs_initial_yaw: true,
        })
    }

    pub fn poll(&mut self, now: Instant, camera: &mut Camera) {
        let mut bytes = [0; MAX_PACKET_BYTES + 1];
        for _ in 0..64 {
            match self.socket.recv(&mut bytes) {
                Ok(size) => match decode_server(&bytes[..size]) {
                    Ok(ServerMessage::Welcome {
                        protocol_version,
                        player_id,
                    }) if protocol_version == PROTOCOL_VERSION => {
                        if self.player_id != Some(player_id) {
                            self.snapshot = None;
                            self.needs_initial_yaw = true;
                            self.reload_id = 0;
                        }
                        self.last_seen = now;
                        self.player_id = Some(player_id);
                        self.status = format!("Online player {player_id}");
                    }
                    Ok(ServerMessage::Snapshot(snapshot)) if self.accepts(&snapshot) => {
                        if self.needs_initial_yaw
                            && let Some(local) = snapshot
                                .players
                                .iter()
                                .find(|actor| Some(actor.player_id) == self.player_id)
                        {
                            camera.yaw = local.yaw;
                            self.needs_initial_yaw = false;
                        }
                        self.last_seen = now;
                        self.snapshot = Some(snapshot);
                    }
                    Ok(ServerMessage::Rejected { reason }) => self.status = reason,
                    _ => {}
                },
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        if now.duration_since(self.last_seen) > Duration::from_secs(2) {
            if self.player_id.take().is_some() {
                self.status = "Reconnecting".into();
            }
            self.snapshot = None;
        }
        if self.player_id.is_none()
            && now.duration_since(self.last_join) >= Duration::from_millis(500)
        {
            self.last_join = now;
            self.send(ClientMessage::Join {
                protocol_version: PROTOCOL_VERSION,
            });
        }
    }

    fn accepts(&self, next: &WorldSnapshot) -> bool {
        self.player_id.is_some()
            && next.protocol_version == PROTOCOL_VERSION
            && next.players.len() <= MAX_PLAYERS + 1
            && next.orbs.len() <= SNAPSHOT_ORBS
            && next
                .players
                .iter()
                .all(|actor| actor.position.iter().all(|v| v.is_finite()) && actor.yaw.is_finite())
            && next.orbs.iter().flatten().all(|axis| axis.is_finite())
            && self
                .snapshot
                .as_ref()
                .is_none_or(|previous| is_newer(next.tick, previous.tick))
    }

    pub fn send_command(&mut self, yaw: f32, pitch: f32, command: Command) {
        if self.player_id.is_none() || self.needs_initial_yaw {
            return;
        }
        self.sequence = self.sequence.wrapping_add(1);
        let buttons = (if command.fire { BUTTON_FIRE } else { 0 })
            | (if command.jump { BUTTON_JUMP } else { 0 });
        self.send(ClientMessage::Input(ClientInput {
            protocol_version: PROTOCOL_VERSION,
            tick: self.snapshot.as_ref().map_or(0, |snapshot| snapshot.tick),
            sequence: self.sequence,
            move_axes: [
                (command.strafe * 127.0) as i8,
                (command.forward * 127.0) as i8,
            ],
            look: encode_look(yaw, pitch),
            buttons,
            reload_id: self.reload_id,
        }));
    }

    pub fn request_reload(&mut self) {
        if self.player_id.is_some() {
            self.reload_id = self.reload_id.wrapping_add(1);
        }
    }

    fn send(&self, message: ClientMessage) {
        if let Ok(bytes) = encode_client(&message) {
            let _ = self.socket.send(&bytes);
        }
    }

    pub fn status(&self) -> &str {
        &self.status
    }
}
