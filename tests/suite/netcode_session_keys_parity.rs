//! Deterministic per-session authentication key contracts.

use keystone::netcode::auth::PacketAuth;
use keystone::netcode::session::{session_token, SessionKeyAuthority, SessionTicket};
use keystone::netcode::Packet;

fn ticket(client_id: u64, seed: u64, start_tick: u32) -> SessionTicket {
    SessionTicket {
        client_id,
        seed,
        start_tick,
        server_tick: start_tick.saturating_sub(1),
        token: session_token(client_id, seed),
    }
}

#[test]
fn session_keys_are_deterministic_and_session_specific() {
    let authority = SessionKeyAuthority::new([7u8; 32]);
    let first = ticket(1, 99, 0);
    assert_eq!(authority.derive(&first), authority.derive(&first));
    assert_ne!(authority.derive(&first), authority.derive(&ticket(2, 99, 0)));
    assert_ne!(authority.derive(&first), authority.derive(&ticket(1, 100, 0)));
    assert_ne!(authority.derive(&first), authority.derive(&ticket(1, 99, 1)));
    assert_ne!(authority.derive(&first), SessionKeyAuthority::new([8u8; 32]).derive(&first));
}

#[test]
fn welcome_and_resumed_packets_derive_the_ticket_key() {
    let authority = SessionKeyAuthority::new([3u8; 32]);
    let session = ticket(4, 50, 6);
    assert_eq!(
        authority.derive_from_packet(&session.welcome()).unwrap(),
        authority.derive(&session)
    );
    assert_eq!(
        authority.derive_from_packet(&session.resumed_packet()).unwrap(),
        authority.derive(&session)
    );
}

#[test]
fn non_handshake_packets_have_no_session_key() {
    let authority = SessionKeyAuthority::new([1u8; 32]);
    assert!(authority.derive_from_packet(&Packet::Ping { nonce: 1 }).is_err());
}

#[test]
fn derived_keys_authenticate_packets_between_server_and_client() {
    let master = [9u8; 32];
    let authority = SessionKeyAuthority::new(master);
    let session = ticket(11, 22, 0);
    let server_key = authority.derive(&session);
    let client_key = authority.derive_from_packet(&session.welcome()).unwrap();
    let mut sender = PacketAuth::new(session.client_id, server_key).unwrap();
    let mut receiver = PacketAuth::new(session.client_id, client_key).unwrap();
    let frame = sender.seal(&Packet::Pong { nonce: 55 }).unwrap();
    assert_eq!(receiver.open(&frame).unwrap(), Packet::Pong { nonce: 55 });
}
