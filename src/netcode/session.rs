//! Deterministic tick-expiring reconnect sessions.
//!
//! Tokens are stable identifiers, not cryptographic authentication. Expiry and
//! heartbeat use simulation ticks only, keeping reconnection replayable.

use super::auth::hmac_sha256;
use super::{Packet, MAX_CLIENTS};
use crate::error::{KeystoneError, Result};
use std::collections::BTreeMap;

fn splitmix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// Stable reconnect token derived from a client identity and session seed.
pub fn session_token(client_id: u64, seed: u64) -> u64 {
    splitmix64(client_id ^ seed)
}

/// Derives per-session packet-authentication keys from a master secret.
#[derive(Debug, Clone, Copy)]
pub struct SessionKeyAuthority {
    master: [u8; 32],
}

impl SessionKeyAuthority {
    pub fn new(master: [u8; 32]) -> Self {
        Self { master }
    }

    pub fn derive(&self, ticket: &SessionTicket) -> [u8; 32] {
        let mut material = Vec::with_capacity(45);
        material.extend_from_slice(b"keystone-session-key-v1");
        material.extend_from_slice(&ticket.client_id.to_le_bytes());
        material.extend_from_slice(&ticket.seed.to_le_bytes());
        material.extend_from_slice(&ticket.start_tick.to_le_bytes());
        material.extend_from_slice(&ticket.server_tick.to_le_bytes());
        material.extend_from_slice(&ticket.token.to_le_bytes());
        hmac_sha256(&self.master, &material)
    }

    pub fn derive_from_packet(&self, packet: &Packet) -> Result<[u8; 32]> {
        let (client_id, seed, start_tick, server_tick) = match packet {
            Packet::Welcome { client_id, seed, start_tick } => {
                (*client_id, *seed, *start_tick, start_tick.saturating_sub(1))
            }
            Packet::Resumed { client_id, seed, start_tick, server_tick } => {
                (*client_id, *seed, *start_tick, *server_tick)
            }
            _ => {
                return Err(KeystoneError::invalid("session key requires a Welcome or Resumed packet"));
            }
        };
        let ticket = SessionTicket {
            client_id,
            seed,
            start_tick,
            server_tick,
            token: session_token(client_id, seed),
        };
        Ok(self.derive(&ticket))
    }
}

/// Resolved connection or reconnection parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionTicket {
    pub client_id: u64,
    pub seed: u64,
    pub start_tick: u32,
    pub server_tick: u32,
    pub token: u64,
}

impl SessionTicket {
    pub fn welcome(&self) -> Packet {
        Packet::Welcome {
            client_id: self.client_id,
            seed: self.seed,
            start_tick: self.start_tick,
        }
    }

    pub fn resumed_packet(&self) -> Packet {
        Packet::Resumed {
            client_id: self.client_id,
            seed: self.seed,
            start_tick: self.start_tick,
            server_tick: self.server_tick,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Session {
    seed: u64,
    last_tick: u32,
    expires_at: u64,
}

/// Bounded server-side session registry with deterministic tick expiry.
#[derive(Debug, Clone)]
pub struct SessionRegistry {
    master_seed: u64,
    ttl_ticks: u64,
    next_client_id: u64,
    sessions: BTreeMap<u64, Session>,
    tokens: BTreeMap<u64, u64>,
}

impl SessionRegistry {
    pub fn new(master_seed: u64, ttl_ticks: u64) -> Result<Self> {
        if ttl_ticks == 0 {
            return Err(KeystoneError::invalid("session TTL must be positive"));
        }
        Ok(Self {
            master_seed,
            ttl_ticks,
            next_client_id: 1,
            sessions: BTreeMap::new(),
            tokens: BTreeMap::new(),
        })
    }

    pub fn active_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn connect(&mut self, nonce: u64, now_tick: u64) -> Result<SessionTicket> {
        self.advance(now_tick);
        if self.sessions.len() >= MAX_CLIENTS {
            return Err(KeystoneError::invalid("session registry has reached its client limit"));
        }
        let client_id = self.next_client_id;
        let next_client_id = client_id.checked_add(1)
            .ok_or_else(|| KeystoneError::state("session client identity exhausted"))?;
        let seed = self.master_seed ^ splitmix64(nonce) ^ splitmix64(client_id);
        let token = session_token(client_id, seed);
        if self.tokens.contains_key(&token) {
            return Err(KeystoneError::state("session token collision"));
        }
        let expires_at = now_tick.checked_add(self.ttl_ticks)
            .ok_or_else(|| KeystoneError::state("session expiry tick exhausted"))?;
        self.sessions.insert(client_id, Session { seed, last_tick: 0, expires_at });
        self.tokens.insert(token, client_id);
        self.next_client_id = next_client_id;
        Ok(SessionTicket { client_id, seed, start_tick: 0, server_tick: 0, token })
    }

    pub fn resume(
        &mut self,
        token: u64,
        last_tick: u32,
        now_tick: u64,
    ) -> Result<Option<SessionTicket>> {
        self.advance(now_tick);
        let Some(&client_id) = self.tokens.get(&token) else { return Ok(None); };
        let session = self.sessions.get(&client_id)
            .ok_or_else(|| KeystoneError::state("session token references a missing session"))?;
        if last_tick > session.last_tick {
            return Err(KeystoneError::invalid("reconnect tick is ahead of the server session"));
        }
        let start_tick = last_tick.checked_add(1)
            .ok_or_else(|| KeystoneError::state("reconnect tick exhausted"))?;
        Ok(Some(SessionTicket {
            client_id,
            seed: session.seed,
            start_tick,
            server_tick: session.last_tick,
            token,
        }))
    }

    pub fn heartbeat(&mut self, client_id: u64, tick: u32, now_tick: u64) -> Result<bool> {
        self.advance(now_tick);
        let Some(session) = self.sessions.get_mut(&client_id) else { return Ok(false); };
        session.last_tick = session.last_tick.max(tick);
        session.expires_at = now_tick.checked_add(self.ttl_ticks)
            .ok_or_else(|| KeystoneError::state("session expiry tick exhausted"))?;
        Ok(true)
    }

    /// Expire sessions at or before `now_tick`, returning the removed count.
    pub fn advance(&mut self, now_tick: u64) -> usize {
        let expired = self.sessions.iter()
            .filter(|(_, session)| session.expires_at <= now_tick)
            .map(|(client_id, _)| *client_id)
            .collect::<Vec<_>>();
        let removed = expired.len();
        for client_id in expired {
            self.sessions.remove(&client_id);
        }
        self.tokens.retain(|_, client_id| self.sessions.contains_key(client_id));
        removed
    }
}
