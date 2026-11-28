//! Deterministic multiplayer protocol, UDP transport and lockstep scheduling.
//!
//! The wire format is binary, versioned and checksummed. The scheduler is pure
//! in-memory state: it assembles a tick only after every registered client has
//! supplied exactly one matching input, so multiplayer follows the same fixed-step
//! determinism contract as single-player simulation. The [`replication`] module
//! adds authoritative snapshots, interpolation and reliable delivery tracking;
//! [`prediction`] adds client-side prediction and authoritative replay.

pub mod auth;
pub mod delta;
pub mod interest;
pub mod prediction;
pub mod replication;
pub mod session;

use crate::error::{KeystoneError, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::net::{SocketAddr, UdpSocket};

pub const PROTOCOL_VERSION: u16 = 3;
pub const MAX_PAYLOAD_BYTES: usize = 1024;
pub const MAX_PACKET_BYTES: usize = 1200;
pub const MAX_CLIENTS: usize = 64;
pub const MAX_TICK_QUEUE: usize = 120;

const MAGIC: &[u8; 4] = b"KNT1";
const HEADER_BYTES: usize = 14;
const TYPE_HELLO: u8 = 1;
const TYPE_WELCOME: u8 = 2;
const TYPE_INPUT: u8 = 3;
const TYPE_SNAPSHOT: u8 = 4;
const TYPE_ACK: u8 = 5;
const TYPE_PING: u8 = 6;
const TYPE_PONG: u8 = 7;
const TYPE_RESUME: u8 = 8;
const TYPE_RESUMED: u8 = 9;
const TYPE_SNAPSHOT_DELTA: u8 = 10;

/// One versioned game-network datagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Packet {
    Hello { nonce: u64 },
    Welcome { client_id: u64, seed: u64, start_tick: u32 },
    Input { client_id: u64, tick: u32, sequence: u32, payload: Vec<u8> },
    Snapshot { tick: u32, payload: Vec<u8> },
    SnapshotDelta { tick: u32, payload: Vec<u8> },
    Ack { client_id: u64, tick: u32, sequence: u32 },
    Ping { nonce: u64 },
    Pong { nonce: u64 },
    Resume { token: u64, last_tick: u32 },
    Resumed { client_id: u64, seed: u64, start_tick: u32, server_tick: u32 },
}

impl Packet {
    pub fn encode(&self) -> Result<Vec<u8>> {
        let (kind, mut body) = match self {
            Self::Hello { nonce } => (TYPE_HELLO, {
                let mut body = Vec::with_capacity(8);
                body.extend_from_slice(&nonce.to_le_bytes());
                body
            }),
            Self::Welcome { client_id, seed, start_tick } => (TYPE_WELCOME, {
                let mut body = Vec::with_capacity(20);
                body.extend_from_slice(&client_id.to_le_bytes());
                body.extend_from_slice(&seed.to_le_bytes());
                body.extend_from_slice(&start_tick.to_le_bytes());
                body
            }),
            Self::Input { client_id, tick, sequence, payload } => (TYPE_INPUT, {
                validate_payload(payload)?;
                let mut body = Vec::with_capacity(16 + payload.len());
                body.extend_from_slice(&client_id.to_le_bytes());
                body.extend_from_slice(&tick.to_le_bytes());
                body.extend_from_slice(&sequence.to_le_bytes());
                body.extend_from_slice(payload);
                body
            }),
            Self::Snapshot { tick, payload } => (TYPE_SNAPSHOT, {
                validate_payload(payload)?;
                let mut body = Vec::with_capacity(4 + payload.len());
                body.extend_from_slice(&tick.to_le_bytes());
                body.extend_from_slice(payload);
                body
            }),
            Self::SnapshotDelta { tick, payload } => (TYPE_SNAPSHOT_DELTA, {
                validate_payload(payload)?;
                let mut body = Vec::with_capacity(4 + payload.len());
                body.extend_from_slice(&tick.to_le_bytes());
                body.extend_from_slice(payload);
                body
            }),
            Self::Ack { client_id, tick, sequence } => (TYPE_ACK, {
                let mut body = Vec::with_capacity(16);
                body.extend_from_slice(&client_id.to_le_bytes());
                body.extend_from_slice(&tick.to_le_bytes());
                body.extend_from_slice(&sequence.to_le_bytes());
                body
            }),
            Self::Ping { nonce } | Self::Pong { nonce } => (
                if matches!(self, Self::Ping { .. }) { TYPE_PING } else { TYPE_PONG },
                {
                    let mut body = Vec::with_capacity(8);
                    body.extend_from_slice(&nonce.to_le_bytes());
                    body
                },
            ),
            Self::Resume { token, last_tick } => (TYPE_RESUME, {
                let mut body = Vec::with_capacity(12);
                body.extend_from_slice(&token.to_le_bytes());
                body.extend_from_slice(&last_tick.to_le_bytes());
                body
            }),
            Self::Resumed { client_id, seed, start_tick, server_tick } => (TYPE_RESUMED, {
                let mut body = Vec::with_capacity(24);
                body.extend_from_slice(&client_id.to_le_bytes());
                body.extend_from_slice(&seed.to_le_bytes());
                body.extend_from_slice(&start_tick.to_le_bytes());
                body.extend_from_slice(&server_tick.to_le_bytes());
                body
            }),
        };
        if HEADER_BYTES + body.len() > MAX_PACKET_BYTES {
            return Err(KeystoneError::invalid("network packet exceeds the datagram limit"));
        }
        let mut framed = Vec::with_capacity(HEADER_BYTES + body.len());
        framed.extend_from_slice(MAGIC);
        framed.extend_from_slice(&PROTOCOL_VERSION.to_le_bytes());
        framed.push(kind);
        framed.push(0);
        framed.extend_from_slice(&(body.len() as u16).to_le_bytes());
        let mut checked = framed.clone();
        checked.extend_from_slice(&body);
        framed.extend_from_slice(&crc32(&checked).to_le_bytes());
        framed.append(&mut body);
        Ok(framed)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < HEADER_BYTES || bytes.len() > MAX_PACKET_BYTES {
            return Err(KeystoneError::invalid("network packet length is invalid"));
        }
        if &bytes[..4] != MAGIC {
            return Err(KeystoneError::invalid("network packet magic is invalid"));
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != PROTOCOL_VERSION {
            return Err(KeystoneError::invalid(format!(
                "unsupported network protocol version {version}"
            )));
        }
        if bytes[7] != 0 {
            return Err(KeystoneError::invalid("network packet reserved flags are invalid"));
        }
        let body_len = u16::from_le_bytes([bytes[8], bytes[9]]) as usize;
        if HEADER_BYTES + body_len != bytes.len() {
            return Err(KeystoneError::invalid("network packet body length is invalid"));
        }
        let expected = u32::from_le_bytes([bytes[10], bytes[11], bytes[12], bytes[13]]);
        let mut checked = Vec::with_capacity(10 + body_len);
        checked.extend_from_slice(&bytes[..10]);
        checked.extend_from_slice(&bytes[HEADER_BYTES..]);
        if crc32(&checked) != expected {
            return Err(KeystoneError::invalid("network packet checksum is invalid"));
        }
        let mut reader = Reader { bytes: &bytes[HEADER_BYTES..] };
        let packet = match bytes[6] {
            TYPE_HELLO => Self::Hello { nonce: reader.u64()? },
            TYPE_WELCOME => Self::Welcome {
                client_id: reader.u64()?,
                seed: reader.u64()?,
                start_tick: reader.u32()?,
            },
            TYPE_INPUT => {
                let client_id = reader.u64()?;
                let tick = reader.u32()?;
                let sequence = reader.u32()?;
                let payload = reader.rest().to_vec();
                validate_payload(&payload)?;
                Self::Input { client_id, tick, sequence, payload }
            }
            TYPE_SNAPSHOT => {
                let tick = reader.u32()?;
                let payload = reader.rest().to_vec();
                validate_payload(&payload)?;
                Self::Snapshot { tick, payload }
            }
            TYPE_SNAPSHOT_DELTA => {
                let tick = reader.u32()?;
                let payload = reader.rest().to_vec();
                validate_payload(&payload)?;
                Self::SnapshotDelta { tick, payload }
            }
            TYPE_ACK => Self::Ack {
                client_id: reader.u64()?,
                tick: reader.u32()?,
                sequence: reader.u32()?,
            },
            TYPE_PING => Self::Ping { nonce: reader.u64()? },
            TYPE_PONG => Self::Pong { nonce: reader.u64()? },
            TYPE_RESUME => Self::Resume {
                token: reader.u64()?,
                last_tick: reader.u32()?,
            },
            TYPE_RESUMED => Self::Resumed {
                client_id: reader.u64()?,
                seed: reader.u64()?,
                start_tick: reader.u32()?,
                server_tick: reader.u32()?,
            },
            other => return Err(KeystoneError::invalid(format!("unknown network packet type {other}"))),
        };
        if !reader.is_empty() {
            return Err(KeystoneError::invalid("network packet has trailing body bytes"));
        }
        Ok(packet)
    }
}

pub(super) fn validate_payload(payload: &[u8]) -> Result<()> {
    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err(KeystoneError::invalid("network payload exceeds 1024 bytes"));
    }
    Ok(())
}

struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        if count > self.bytes.len() {
            return Err(KeystoneError::invalid("network packet body is truncated"));
        }
        let (head, tail) = self.bytes.split_at(count);
        self.bytes = tail;
        Ok(head)
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap_or_default()))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap_or_default()))
    }

    fn rest(&mut self) -> &'a [u8] {
        let remaining = self.bytes;
        self.bytes = &[];
        remaining
    }
    fn is_empty(&self) -> bool { self.bytes.is_empty() }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= *byte as u32;
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

/// Nonblocking UDP adapter. Encoding and validation stay in [`Packet`].
pub struct UdpTransport {
    socket: UdpSocket,
}

impl UdpTransport {
    pub fn bind(address: &str) -> Result<Self> {
        let socket = UdpSocket::bind(address)?;
        socket.set_nonblocking(true)?;
        Ok(Self { socket })
    }

    pub fn local_addr(&self) -> Result<SocketAddr> { Ok(self.socket.local_addr()?) }

    pub fn send_bytes(&self, address: SocketAddr, bytes: &[u8]) -> Result<usize> {
        Ok(self.socket.send_to(bytes, address)?)
    }

    pub fn recv_bytes(&self) -> Result<Option<(SocketAddr, Vec<u8>)>> {
        let mut buffer = [0u8; MAX_PACKET_BYTES];
        match self.socket.recv_from(&mut buffer) {
            Ok((count, address)) => Ok(Some((address, buffer[..count].to_vec()))),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub fn send_to(&self, address: SocketAddr, packet: &Packet) -> Result<usize> {
        self.send_bytes(address, &packet.encode()?)
    }

    pub fn recv_from(&self) -> Result<Option<(SocketAddr, Packet)>> {
        let Some((address, bytes)) = self.recv_bytes()? else { return Ok(None); };
        Ok(Some((address, Packet::decode(&bytes)?)))
    }
}

/// A complete, deterministically ordered set of client inputs for one tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TickInputs {
    pub tick: u32,
    pub inputs: Vec<(u64, Vec<u8>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct InputRecord {
    sequence: u32,
    payload: Vec<u8>,
}

/// Server-side lockstep command assembly.
#[derive(Debug, Clone)]
pub struct LockstepServer {
    next_tick: u32,
    clients: BTreeSet<u64>,
    queue: BTreeMap<u32, BTreeMap<u64, InputRecord>>,
}

impl Default for LockstepServer {
    fn default() -> Self { Self::new() }
}

impl LockstepServer {
    pub fn new() -> Self {
        Self { next_tick: 0, clients: BTreeSet::new(), queue: BTreeMap::new() }
    }

    pub fn next_tick(&self) -> u32 { self.next_tick }
    pub fn client_count(&self) -> usize { self.clients.len() }

    pub fn register_client(&mut self, client_id: u64) -> Result<bool> {
        if self.clients.contains(&client_id) { return Ok(false); }
        if self.clients.len() >= MAX_CLIENTS {
            return Err(KeystoneError::invalid("network server has reached its client limit"));
        }
        self.clients.insert(client_id);
        Ok(true)
    }

    pub fn remove_client(&mut self, client_id: u64) -> bool {
        if !self.clients.remove(&client_id) { return false; }
        for inputs in self.queue.values_mut() { inputs.remove(&client_id); }
        if self.clients.is_empty() { self.queue.clear(); }
        true
    }

    pub fn submit(&mut self, client_id: u64, tick: u32, sequence: u32, payload: Vec<u8>) -> Result<bool> {
        if !self.clients.contains(&client_id) {
            return Err(KeystoneError::invalid("network input came from an unregistered client"));
        }
        validate_payload(&payload)?;
        if tick < self.next_tick {
            return Err(KeystoneError::invalid("network input tick is older than the lockstep frontier"));
        }
        if tick >= self.next_tick.saturating_add(MAX_TICK_QUEUE as u32) {
            return Err(KeystoneError::invalid("network input tick is beyond the lockstep queue horizon"));
        }
        let inputs = self.queue.entry(tick).or_default();
        if let Some(existing) = inputs.get(&client_id) {
            if existing.sequence == sequence && existing.payload == payload { return Ok(false); }
            return Err(KeystoneError::invalid("conflicting network input for an already populated tick"));
        }
        inputs.insert(client_id, InputRecord { sequence, payload });
        Ok(true)
    }

    /// Return and consume the next tick only when every client has supplied it.
    pub fn advance(&mut self) -> Result<Option<TickInputs>> {
        if self.clients.is_empty() { return Ok(None); }
        let Some(inputs) = self.queue.get(&self.next_tick) else { return Ok(None); };
        if inputs.len() != self.clients.len() { return Ok(None); }
        let frame = TickInputs {
            tick: self.next_tick,
            inputs: inputs.iter().map(|(client, input)| (*client, input.payload.clone())).collect(),
        };
        self.next_tick = self.next_tick.checked_add(1)
            .ok_or_else(|| KeystoneError::state("network lockstep tick exhausted"))?;
        self.queue.retain(|tick, _| *tick >= self.next_tick);
        Ok(Some(frame))
    }
}
