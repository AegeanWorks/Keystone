//! Deterministic netcode protocol, UDP transport and lockstep contracts.

use keystone::netcode::{
    LockstepServer, Packet, UdpTransport, MAX_PAYLOAD_BYTES, MAX_TICK_QUEUE,
    PROTOCOL_VERSION,
};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

fn packets() -> Vec<Packet> {
    vec![
        Packet::Hello { nonce: 41 },
        Packet::Welcome { client_id: 7, seed: 99, start_tick: 12 },
        Packet::Input { client_id: 7, tick: 12, sequence: 3, payload: vec![1, 2, 3, 4] },
        Packet::Snapshot { tick: 12, payload: vec![9, 8, 7] },
        Packet::Ack { client_id: 7, tick: 12, sequence: 3 },
        Packet::Ping { nonce: 41 },
        Packet::Pong { nonce: 41 },
    ]
}

#[test]
fn every_packet_round_trips_through_the_binary_protocol() {
    for packet in packets() {
        let encoded = packet.encode().unwrap();
        assert_eq!(&encoded[..4], b"KNT1");
        assert_eq!(Packet::decode(&encoded).unwrap(), packet);
    }
}

#[test]
fn malformed_truncated_and_oversized_packets_are_rejected() {
    let encoded = Packet::Input {
        client_id: 1, tick: 2, sequence: 3, payload: vec![4, 5, 6],
    }.encode().unwrap();
    assert!(Packet::decode(&encoded[..encoded.len() - 1]).is_err());

    let mut bad_magic = encoded.clone();
    bad_magic[0] = b'X';
    assert!(Packet::decode(&bad_magic).is_err());

    let mut bad_version = encoded.clone();
    bad_version[4..6].copy_from_slice(&(PROTOCOL_VERSION + 1).to_le_bytes());
    assert!(Packet::decode(&bad_version).is_err());

    let mut bad_checksum = encoded.clone();
    let last = bad_checksum.len() - 1;
    bad_checksum[last] ^= 0xff;
    let error = Packet::decode(&bad_checksum).unwrap_err();
    assert!(error.to_string().contains("checksum"), "{error}");

    let mut trailing = encoded;
    trailing.push(0);
    assert!(Packet::decode(&trailing).is_err());
    assert!(Packet::Snapshot {
        tick: 0, payload: vec![0; MAX_PAYLOAD_BYTES + 1],
    }.encode().is_err());
}

#[test]
fn lockstep_waits_for_every_registered_client() {
    let mut server = LockstepServer::new();
    assert!(server.register_client(1).unwrap());
    assert!(server.register_client(2).unwrap());
    assert!(server.submit(1, 0, 0, vec![10]).unwrap());
    assert!(server.advance().unwrap().is_none());
    assert!(server.submit(2, 0, 0, vec![20]).unwrap());
    let frame = server.advance().unwrap().unwrap();
    assert_eq!(frame.tick, 0);
    assert_eq!(frame.inputs, vec![(1, vec![10]), (2, vec![20])]);
    assert_eq!(server.next_tick(), 1);
}

#[test]
fn duplicate_input_is_idempotent_but_conflicts_and_bad_ticks_fail() {
    let mut server = LockstepServer::new();
    server.register_client(1).unwrap();
    assert!(server.submit(1, 0, 7, vec![1, 2]).unwrap());
    assert!(!server.submit(1, 0, 7, vec![1, 2]).unwrap());
    assert!(server.submit(1, 0, 7, vec![9]).is_err());
    assert!(server.submit(1, 0, 8, vec![1, 2]).is_err());
    assert!(server.submit(99, 0, 0, vec![0]).is_err());

    let mut late = LockstepServer::new();
    late.register_client(1).unwrap();
    late.submit(1, 0, 0, vec![0]).unwrap();
    late.advance().unwrap().unwrap();
    late.submit(1, 1, 0, vec![0]).unwrap();
    assert!(late.submit(1, 0, 0, vec![0]).is_err());
    assert!(late.submit(1, MAX_TICK_QUEUE as u32 + 1, 0, vec![0]).is_err());
}

#[test]
fn removing_a_client_unblocks_the_tick_and_client_order_is_stable() {
    let mut server = LockstepServer::new();
    server.register_client(1).unwrap();
    server.register_client(2).unwrap();
    server.submit(1, 0, 0, vec![1]).unwrap();
    assert!(server.remove_client(2));
    let frame = server.advance().unwrap().unwrap();
    assert_eq!(frame.inputs, vec![(1, vec![1])]);

    let mut first = LockstepServer::new();
    let mut second = LockstepServer::new();
    for server in [&mut first, &mut second] {
        server.register_client(1).unwrap();
        server.register_client(2).unwrap();
    }
    first.submit(2, 0, 0, vec![2]).unwrap();
    first.submit(1, 0, 0, vec![1]).unwrap();
    second.submit(1, 0, 0, vec![1]).unwrap();
    second.submit(2, 0, 0, vec![2]).unwrap();
    assert_eq!(first.advance().unwrap(), second.advance().unwrap());
}

fn recv_deadline(
    transport: &UdpTransport,
    deadline: Instant,
) -> keystone::Result<(SocketAddr, Packet)> {
    loop {
        if let Some(packet) = transport.recv_from()? { return Ok(packet); }
        if Instant::now() >= deadline {
            return Err(keystone::KeystoneError::state("UDP receive timed out"));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn udp_transport_exchanges_checksummed_packets_on_loopback() {
    let server = UdpTransport::bind("127.0.0.1:0").unwrap();
    let client = UdpTransport::bind("127.0.0.1:0").unwrap();
    assert!(server.recv_from().unwrap().is_none(), "transport must be nonblocking");

    client.send_to(server.local_addr().unwrap(), &Packet::Hello { nonce: 77 }).unwrap();
    let (from, packet) = recv_deadline(&server, Instant::now() + Duration::from_secs(2)).unwrap();
    assert_eq!(from, client.local_addr().unwrap());
    assert_eq!(packet, Packet::Hello { nonce: 77 });

    server.send_to(from, &Packet::Welcome { client_id: 7, seed: 99, start_tick: 0 }).unwrap();
    assert_eq!(
        recv_deadline(&client, Instant::now() + Duration::from_secs(2)).unwrap().1,
        Packet::Welcome { client_id: 7, seed: 99, start_tick: 0 }
    );
}
