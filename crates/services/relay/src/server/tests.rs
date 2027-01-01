use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

use super::Server;
use crate::wire::{ABSENT, BUSY, PAIRED, PULSE, READY, register, visit};

const KEY: [u8; 32] = [3; 32];

fn start() -> Server {
    Server::start(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)), KEY).unwrap()
}

fn call(server: &Server) -> TcpStream {
    let stream = TcpStream::connect(server.local_addr()).unwrap();
    let timeout = Some(Duration::from_secs(8));
    stream.set_read_timeout(timeout).unwrap();
    stream.set_write_timeout(timeout).unwrap();
    stream
}

fn status(stream: &mut TcpStream, expected: u8) {
    let mut byte = [0];
    stream.read_exact(&mut byte).unwrap();
    assert_eq!(byte, [expected]);
}

fn host(server: &Server, room: u8, expected: u8) -> TcpStream {
    let mut stream = call(server);
    register(&mut stream, &KEY, &[room; 32]).unwrap();
    status(&mut stream, expected);
    stream
}

fn join(server: &Server, room: u8, host: &mut TcpStream) -> TcpStream {
    let mut guest = call(server);
    visit(&mut guest, &[room; 32]).unwrap();
    status(&mut guest, PAIRED);
    status(host, PAIRED);
    guest
}

fn closed(mut stream: TcpStream) {
    match stream.read(&mut [0]) {
        Ok(0) => {}
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
            ) => {}
        result => panic!("ожидалось закрытие соединения, получено {result:?}"),
    }
}

#[test]
fn rooms_are_isolated_and_the_next_pair_can_join_immediately() {
    let server = start();
    let mut first = host(&server, 1, READY);
    let mut second = host(&server, 2, READY);
    let mut absent = call(&server);
    visit(&mut absent, &[4; 32]).unwrap();
    status(&mut absent, ABSENT);
    closed(absent);
    closed(host(&server, 1, BUSY));
    let mut guest = join(&server, 1, &mut first);
    let mut third = host(&server, 1, READY);
    let mut next = join(&server, 1, &mut third);
    let mut other = join(&server, 2, &mut second);

    guest.write_all(b"abc").unwrap();
    third.write_all(b"xyz").unwrap();
    other.write_all(b"123").unwrap();
    for (stream, message) in [
        (&mut next, b"xyz"),
        (&mut second, b"123"),
        (&mut first, b"abc"),
    ] {
        let mut bytes = [0; 3];
        stream.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, message);
    }
    drop(guest);
    closed(first);
    drop(second);
    closed(other);
}

#[test]
fn shutdown_closes_pending_idle_and_paired_connections_and_releases_port() {
    let server = start();
    let address = server.local_addr();
    let mut lead = host(&server, 1, READY);
    let guest = join(&server, 1, &mut lead);
    let idle = host(&server, 1, READY);
    let partial = call(&server);
    drop(server);
    let replacement = Server::start(address, KEY).unwrap();
    for stream in [lead, guest, idle, partial] {
        closed(stream);
    }
    let mut lead = host(&replacement, 1, READY);
    let _guest = join(&replacement, 1, &mut lead);
}

#[test]
fn idle_pulse_precedes_pairing_and_never_enters_the_data_stream() {
    let server = start();
    let mut lead = host(&server, 1, READY);
    status(&mut lead, PULSE);
    let mut guest = join(&server, 1, &mut lead);
    guest.write_all(&[READY]).unwrap();
    status(&mut lead, READY);
}

#[test]
fn idle_room_limit_is_released_when_an_invalid_host_is_disconnected() {
    let server = start();
    let limit = u8::try_from(super::rooms::MAX_ROOMS).unwrap();
    let mut waiting: Vec<_> = (0..limit).map(|id| host(&server, id, READY)).collect();
    closed(host(&server, limit, BUSY));
    let mut invalid = waiting.pop().unwrap();
    invalid.write_all(b"early").unwrap();
    closed(invalid);
    let mut lead = host(&server, limit, READY);
    let _guest = join(&server, limit, &mut lead);
}

#[test]
fn paired_streams_preserve_large_simultaneous_transfers() {
    let server = start();
    let mut lead = host(&server, 1, READY);
    let mut guest = join(&server, 1, &mut lead);
    let mut outgoing = lead.try_clone().unwrap();
    let mut incoming = guest.try_clone().unwrap();
    let data: Vec<_> = (0u8..=255).cycle().take(2 * 1024 * 1024).collect();
    let other: Vec<_> = data.iter().rev().copied().collect();
    std::thread::scope(|scope| {
        scope.spawn(|| outgoing.write_all(&data).unwrap());
        scope.spawn(|| incoming.write_all(&other).unwrap());
        let mut bytes = vec![0; data.len()];
        lead.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes, other);
        guest.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes, data);
    });
}
