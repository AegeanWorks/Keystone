//! Deterministic reconnect packet and session lifecycle contracts.

use keystone::netcode::session::{session_token, SessionRegistry};
use keystone::netcode::{Packet, UdpTransport, MAX_CLIENTS};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

#[test]
fn reconnect_packets_round_trip_through_the_binary_protocol() {
    for packet in [
        Packet::Resume { token: 41, last_tick: 12 },
        Packet::Resumed { client_id: 7, seed: 99, start_tick: 13, server_tick: 20 },
    ] {
        assert_eq!(Packet::decode(&packet.encode().unwrap()).unwrap(), packet);
    }
}

#[test]
fn connect_issues_a_deterministic_token_and_welcome() {
    let mut registry = SessionRegistry::new(42, 10).unwrap();
    let ticket = registry.connect(99, 0).unwrap();
    assert_eq!(ticket.client_id, 1);
    assert_eq!(ticket.start_tick, 0);
    assert_eq!(ticket.server_tick, 0);
    assert_eq!(ticket.token, session_token(ticket.client_id, ticket.seed));
    assert_eq!(ticket.welcome(), Packet::Welcome {
        client_id: ticket.client_id,
        seed: ticket.seed,
        start_tick: 0,
    });
    assert_eq!(registry.active_count(), 1);
}

#[test]
fn resume_preserves_identity_and_uses_the_acknowledged_tick() {
    let mut registry = SessionRegistry::new(42, 10).unwrap();
    let first = registry.connect(99, 0).unwrap();
    assert!(registry.heartbeat(first.client_id, 4, 6).unwrap());
    let resumed = registry.resume(first.token, 4, 7).unwrap().unwrap();
    assert_eq!(resumed.client_id, first.client_id);
    assert_eq!(resumed.seed, first.seed);
    assert_eq!(resumed.start_tick, 5);
    assert_eq!(resumed.server_tick, 4);
    assert_eq!(resumed.resumed_packet(), Packet::Resumed {
        client_id: first.client_id,
        seed: first.seed,
        start_tick: 5,
        server_tick: 4,
    });
}

#[test]
fn unknown_expired_and_client_ahead_resumes_are_rejected() {
    let mut registry = SessionRegistry::new(42, 10).unwrap();
    let ticket = registry.connect(99, 0).unwrap();
    assert!(registry.resume(ticket.token.wrapping_add(1), 0, 1).unwrap().is_none());
    assert!(registry.resume(ticket.token, 1, 1).is_err());
    assert_eq!(registry.advance(10), 1);
    assert!(registry.resume(ticket.token, 0, 11).unwrap().is_none());
}

#[test]
fn heartbeat_extends_the_lease_and_advances_server_tick() {
    let mut registry = SessionRegistry::new(42, 10).unwrap();
    let ticket = registry.connect(99, 0).unwrap();
    assert!(registry.heartbeat(ticket.client_id, 8, 9).unwrap());
    assert_eq!(registry.advance(10), 0);
    assert!(registry.heartbeat(ticket.client_id, 7, 12).unwrap());
    let resumed = registry.resume(ticket.token, 8, 13).unwrap().unwrap();
    assert_eq!(resumed.server_tick, 8);
    assert_eq!(registry.advance(19), 0);
    assert_eq!(registry.advance(22), 1);
}

#[test]
fn registry_capacity_and_configuration_are_bounded() {
    assert!(SessionRegistry::new(0, 0).is_err());
    let mut registry = SessionRegistry::new(42, 10).unwrap();
    for nonce in 0..MAX_CLIENTS as u64 {
        assert!(registry.connect(nonce, 0).is_ok());
    }
    assert!(registry.connect(MAX_CLIENTS as u64, 0).is_err());
}

#[test]
fn session_tokens_are_deterministic_and_distinct() {
    assert_eq!(session_token(7, 99), session_token(7, 99));
    assert_ne!(session_token(7, 99), session_token(8, 99));
    assert_ne!(session_token(7, 99), session_token(7, 100));
}

fn recv_deadline(
    transport: &UdpTransport,
    deadline: Instant,
) -> keystone::Result<(SocketAddr, Packet)> {
    loop {
        if let Some(packet) = transport.recv_from()? { return Ok(packet); }
        if Instant::now() >= deadline {
            return Err(keystone::KeystoneError::state("UDP reconnect timed out"));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn reconnect_exchanges_resume_and_resumed_over_udp() {
    let server_socket = UdpTransport::bind("127.0.0.1:0").unwrap();
    let client_socket = UdpTransport::bind("127.0.0.1:0").unwrap();
    let mut registry = SessionRegistry::new(42, 10).unwrap();
    let ticket = registry.connect(99, 0).unwrap();
    client_socket.send_to(server_socket.local_addr().unwrap(), &Packet::Resume {
        token: ticket.token,
        last_tick: 0,
    }).unwrap();
    let (from, packet) = recv_deadline(
        &server_socket,
        Instant::now() + Duration::from_secs(2),
    ).unwrap();
    let Packet::Resume { token, last_tick } = packet else {
        panic!("expected Resume packet");
    };
    let resumed = registry.resume(token, last_tick, 1).unwrap().unwrap().resumed_packet();
    server_socket.send_to(from, &resumed).unwrap();
    assert_eq!(
        recv_deadline(&client_socket, Instant::now() + Duration::from_secs(2)).unwrap().1,
        resumed
    );
}
