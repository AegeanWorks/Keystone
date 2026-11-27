//! HMAC packet authentication and replay protection contracts.

use keystone::netcode::auth::{hmac_sha256, AuthenticatedUdpTransport, PacketAuth, MAX_REPLAY_WINDOW}; // aikit:allow-secret -- Rust import path, not a credential.
use keystone::netcode::Packet;
use std::time::{Duration, Instant};

fn key(value: u8) -> [u8; 32] {
    [value; 32]
}

#[test]
fn hmac_sha256_matches_the_standard_test_vector() {
    let tag = hmac_sha256(b"key", b"The quick brown fox jumps over the lazy dog");
    assert_eq!(
        tag,
        [
            0xf7, 0xbc, 0x83, 0xf4, 0x30, 0x53, 0x84, 0x24,
            0xb1, 0x32, 0x98, 0xe6, 0xaa, 0x6f, 0xb1, 0x43,
            0xef, 0x4d, 0x59, 0xa1, 0x49, 0x46, 0x17, 0x59,
            0x97, 0x47, 0x9d, 0xbc, 0x2d, 0x1a, 0x3c, 0xd8,
        ]
    );
}

#[test]
fn sealed_packet_round_trips_with_identity_and_sequence() {
    let mut sender = PacketAuth::new(7, key(1)).unwrap();
    let mut receiver = PacketAuth::new(7, key(1)).unwrap();
    let packet = Packet::Ping { nonce: 42 };
    let frame = sender.seal(&packet).unwrap();
    assert_eq!(receiver.open(&frame).unwrap(), packet);
    assert_eq!(sender.sequence(), 1);
}

#[test]
fn tampered_frames_and_wrong_keys_are_rejected() {
    let mut sender = PacketAuth::new(7, key(1)).unwrap();
    let frame = sender.seal(&Packet::Ping { nonce: 42 }).unwrap();
    let mut tampered = frame.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xff;
    assert!(PacketAuth::new(7, key(1)).unwrap().open(&tampered).is_err());
    assert!(PacketAuth::new(7, key(2)).unwrap().open(&frame).is_err());
    assert!(PacketAuth::new(8, key(1)).unwrap().open(&frame).is_err());
    assert!(PacketAuth::new(7, key(1)).unwrap().open(&frame[..frame.len() - 1]).is_err());
}

#[test]
fn replayed_and_stale_sequences_are_rejected() {
    let mut sender = PacketAuth::new(7, key(1)).unwrap();
    let mut receiver = PacketAuth::new(7, key(1)).unwrap();
    let frame = sender.seal(&Packet::Ping { nonce: 1 }).unwrap();
    assert_eq!(receiver.open(&frame).unwrap(), Packet::Ping { nonce: 1 });
    assert!(receiver.open(&frame).is_err());

    for _ in 0..MAX_REPLAY_WINDOW + 2 {
        let fresh = sender.seal(&Packet::Ping { nonce: 2 }).unwrap();
        receiver.open(&fresh).unwrap();
    }
    let mut stale_sender = PacketAuth::new(7, key(1)).unwrap();
    let stale = stale_sender.seal(&Packet::Ping { nonce: 3 }).unwrap();
    assert!(receiver.open(&stale).is_err());
}

#[test]
fn replay_window_state_is_bounded() {
    let mut sender = PacketAuth::new(7, key(1)).unwrap();
    let mut receiver = PacketAuth::new(7, key(1)).unwrap();
    for _ in 0..MAX_REPLAY_WINDOW * 2 {
        let frame = sender.seal(&Packet::Ping { nonce: 9 }).unwrap();
        receiver.open(&frame).unwrap();
    }
    assert!(receiver.seen_len() as u64 <= MAX_REPLAY_WINDOW);
}

fn recv_deadline(
    transport: &mut AuthenticatedUdpTransport,
    deadline: Instant,
) -> keystone::Result<Packet> {
    loop {
        if let Some((_, packet)) = transport.recv_from()? { return Ok(packet); }
        if Instant::now() >= deadline {
            return Err(keystone::KeystoneError::state("authenticated UDP receive timed out"));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn authenticated_packets_exchange_over_udp_loopback() {
    let mut server = AuthenticatedUdpTransport::new("127.0.0.1:0", 7, key(1)).unwrap();
    let mut client = AuthenticatedUdpTransport::new("127.0.0.1:0", 7, key(1)).unwrap();
    let server_addr = server.local_addr().unwrap();
    client.send_to(server_addr, &Packet::Hello { nonce: 99 }).unwrap();
    assert_eq!(
        recv_deadline(&mut server, Instant::now() + Duration::from_secs(2)).unwrap(),
        Packet::Hello { nonce: 99 }
    );
    server.send_to(client.local_addr().unwrap(), &Packet::Pong { nonce: 99 }).unwrap();
    assert_eq!(
        recv_deadline(&mut client, Instant::now() + Duration::from_secs(2)).unwrap(),
        Packet::Pong { nonce: 99 }
    );
}
