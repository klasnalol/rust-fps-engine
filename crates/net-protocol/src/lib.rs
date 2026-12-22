use engine_core::ActionPhase;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const PROTOCOL_VERSION: u16 = 3;
pub const SIMULATION_HZ: u32 = 60;
pub const MAX_PLAYERS: usize = 16;
pub const BUTTON_FIRE: u16 = 1 << 0;
pub const BUTTON_JUMP: u16 = 1 << 1;
pub const SNAPSHOT_ORBS: usize = 24;
pub const MAX_PACKET_BYTES: usize = 1200;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ClientMessage {
    Join { protocol_version: u16 },
    Input(ClientInput),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ServerMessage {
    Welcome {
        protocol_version: u16,
        player_id: u32,
    },
    Snapshot(WorldSnapshot),
    Rejected {
        reason: String,
    },
}

#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("malformed network message: {0}")]
    Decode(#[from] postcard::Error),
    #[error("network message exceeds the datagram limit")]
    TooLarge,
}

pub fn encode_client(message: &ClientMessage) -> Result<Vec<u8>, ProtocolError> {
    Ok(postcard::to_stdvec(message)?)
}

pub fn decode_client(bytes: &[u8]) -> Result<ClientMessage, ProtocolError> {
    decode(bytes)
}

pub fn encode_server(message: &ServerMessage) -> Result<Vec<u8>, ProtocolError> {
    Ok(postcard::to_stdvec(message)?)
}

pub fn decode_server(bytes: &[u8]) -> Result<ServerMessage, ProtocolError> {
    decode(bytes)
}

fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, ProtocolError> {
    if bytes.len() > MAX_PACKET_BYTES {
        return Err(ProtocolError::TooLarge);
    }
    let (message, remaining) = postcard::take_from_bytes(bytes)?;
    if !remaining.is_empty() {
        return Err(postcard::Error::DeserializeBadEncoding.into());
    }
    Ok(message)
}

pub fn is_newer(candidate: u32, previous: u32) -> bool {
    candidate != previous && candidate.wrapping_sub(previous) < (1 << 31)
}

pub fn encode_look(yaw: f32, pitch: f32) -> [i16; 2] {
    let pi = std::f32::consts::PI;
    let yaw = (yaw + pi).rem_euclid(2.0 * pi) - pi;
    [
        (yaw / pi * 32767.0).round() as i16,
        (pitch.clamp(-1.5, 1.5) / 1.5 * 32767.0).round() as i16,
    ]
}

pub fn decode_look(look: [i16; 2]) -> (f32, f32) {
    (
        f32::from(look[0]) / 32767.0 * std::f32::consts::PI,
        (f32::from(look[1]) / 32767.0 * 1.5).clamp(-1.5, 1.5),
    )
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ClientInput {
    pub protocol_version: u16,
    pub tick: u32,
    pub sequence: u32,
    pub move_axes: [i8; 2],
    pub look: [i16; 2],
    pub buttons: u16,
    /// Increments on each reload press and stays in subsequent packets so a dropped
    /// datagram cannot lose the request.
    pub reload_id: u8,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct LauncherState {
    pub ammo: u8,
    pub capacity: u8,
    pub phase: ActionPhase,
    carrier: u8,
    magazine: u8,
}

impl LauncherState {
    pub fn new(
        ammo: u8,
        capacity: u8,
        phase: ActionPhase,
        carrier_travel: f32,
        magazine_travel: f32,
    ) -> Self {
        let quantize = |travel: f32| (travel.clamp(0.0, 1.0) * 255.0).round() as u8;
        Self {
            ammo,
            capacity,
            phase,
            carrier: quantize(carrier_travel),
            magazine: quantize(magazine_travel),
        }
    }

    pub fn carrier_travel(self) -> f32 {
        f32::from(self.carrier) / 255.0
    }

    pub fn magazine_travel(self) -> f32 {
        f32::from(self.magazine) / 255.0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlayerState {
    pub player_id: u32,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub yaw: f32,
    pub health: u16,
    pub heat: u8,
    pub wear: u8,
    pub action: LauncherState,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorldSnapshot {
    pub protocol_version: u16,
    pub tick: u32,
    pub players: Vec<PlayerState>,
    pub orbs: Vec<[f32; 3]>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_messages_round_trip() {
        let message = ClientMessage::Input(ClientInput {
            protocol_version: PROTOCOL_VERSION,
            tick: 55,
            sequence: 9,
            move_axes: [127, -127],
            look: encode_look(0.4, -0.2),
            buttons: BUTTON_FIRE,
            reload_id: 17,
        });
        assert_eq!(
            decode_client(&encode_client(&message).expect("encode")).expect("decode"),
            message
        );
    }

    #[test]
    fn malformed_datagrams_are_rejected() {
        assert!(decode_client(&[0xff, 0xff, 0xff]).is_err());
    }
}
