//! Ведущий и участник на одном компьютере.

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use ro_coediting::{
    Arrived, FromGuest, FromHost, Guest, Heard, Host, Invite, PeerId, Refusal, Resume, Right,
    Welcome,
};

const LIMIT: Duration = Duration::from_secs(20);

fn host() -> (Host, Receiver<Arrived>) {
    let (sender, arrived) = channel();
    let host = Host::open(0, move |message| {
        let _ = sender.send(message);
    });
    (host.unwrap(), arrived)
}

fn guest(invite: Invite) -> (Guest, Receiver<Heard>) {
    let (sender, heard) = channel();
    let guest = Guest::open(invite, "1", "Анна", move |message| {
        let _ = sender.send(message);
    });
    (guest.unwrap(), heard)
}

fn hello(arrived: &Receiver<Arrived>) -> (PeerId, Right, Option<Resume>) {
    loop {
        if let Arrived::Message(peer, right, FromGuest::Hello(own)) =
            arrived.recv_timeout(LIMIT).unwrap()
        {
            assert_eq!(own.name, "Анна");
            return (peer, right, own.resume);
        }
    }
}

fn next(heard: &Receiver<Heard>) -> FromHost {
    loop {
        if let Heard::Message(message) = heard.recv_timeout(LIMIT).unwrap() {
            return message;
        }
    }
}

fn welcome() -> FromHost {
    FromHost::Welcome(Welcome {
        lane: 1,
        token: [5; 16],
        right: Right::Edit,
        last: 0,
        start: Some(vec![9; 200_000]),
    })
}

#[test]
fn guest_returns_after_a_break_and_says_what_it_has() {
    let (host, arrived) = host();
    let code = host.invite("127.0.0.1", Right::Edit).code();
    let (guest, heard) = guest(Invite::read(&code).unwrap());
    let (peer, right, resume) = hello(&arrived);
    assert_eq!((right, resume), (Right::Edit, None));
    assert!(host.send(peer, &welcome()));
    assert_eq!(next(&heard), welcome());

    assert!(guest.send(&FromGuest::Batch(vec![1, 2, 3])));
    let batch = arrived.recv_timeout(LIMIT).unwrap();
    assert!(matches!(batch, Arrived::Message(own, _, FromGuest::Batch(_)) if own == peer));

    let known = Resume {
        token: [5; 16],
        seen: Some(4),
    };
    guest.remember(known.clone());
    host.dismiss(peer);
    let (_, _, resume) = hello(&arrived);
    assert_eq!(resume, Some(known));
}

#[test]
fn wrong_secret_never_reaches_the_host() {
    let (host, arrived) = host();
    let (other, _) = self::host();
    let mut invite = other.invite("127.0.0.1", Right::Read);
    invite.port = host.port();
    let (_guest, heard) = guest(invite);
    assert!(matches!(heard.recv_timeout(LIMIT), Ok(Heard::Lost(_))));
    assert!(arrived.try_recv().is_err());
}

#[test]
fn refused_guest_does_not_call_again() {
    let (host, arrived) = host();
    let (_guest, heard) = guest(host.invite("127.0.0.1", Right::Read));
    let (peer, right, _) = hello(&arrived);
    assert_eq!(right, Right::Read);
    host.send(peer, &FromHost::Refused(Refusal::Declined));
    host.dismiss(peer);
    let refused = heard.recv_timeout(LIMIT).unwrap();
    assert!(matches!(refused, Heard::Refused(Refusal::Declined)));
    assert!(heard.recv_timeout(Duration::from_secs(3)).is_err());
}

#[test]
fn guest_cannot_send_edits_before_it_is_admitted() {
    let (host, arrived) = host();
    let (guest, _heard) = guest(host.invite("127.0.0.1", Right::Edit));
    let (peer, ..) = hello(&arrived);
    guest.send(&FromGuest::Batch(vec![1]));
    let gone = arrived.recv_timeout(LIMIT).unwrap();
    assert!(matches!(gone, Arrived::Gone(own) if own == peer));
}

#[test]
fn local_session_always_advertises_the_loopback_socket() {
    let (host, _) = host();
    assert_eq!(host.local_addr().ip(), std::net::Ipv4Addr::LOCALHOST);
    assert_ne!(host.port(), 0);
    for right in [Right::Read, Right::Edit] {
        let code = host.invite("192.0.2.1", right).code();
        let decoded = Invite::read(&code).unwrap();
        assert_eq!(decoded.host, "127.0.0.1");
        assert_eq!(decoded.port, host.local_addr().port());
    }
}

#[test]
fn host_refuses_wildcard_multicast_and_broadcast() {
    use std::net::Ipv4Addr;
    for address in [
        Ipv4Addr::UNSPECIFIED,
        Ipv4Addr::BROADCAST,
        Ipv4Addr::new(224, 0, 0, 1),
    ] {
        let result = Host::open_on(address, 0, |_| {});
        assert!(matches!(result,Err(error) if error.kind()==std::io::ErrorKind::InvalidInput));
    }
}

/// Тот же тестовый файл запускается вторым процессом. Одноразовые приглашения
/// передаются через канал ввода, не через аргументы или журнал.
#[test]
fn loopback_processes_resume_after_the_last_received_record() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    const CHILD: &str = "RO_TEST_LOOPBACK_GUEST";
    let resume = Resume {
        token: [5; 16],
        seen: Some(1),
    };
    let welcome = |right: Right, last: u64| {
        FromHost::Welcome(Welcome {
            lane: 1,
            token: resume.token,
            right,
            last,
            start: (last == 1).then(|| vec![0]),
        })
    };
    if std::env::var_os(CHILD).is_some() {
        for right in [Right::Read, Right::Edit] {
            let mut line = String::new();
            std::io::stdin().read_line(&mut line).unwrap();
            let (guest, heard) = guest(Invite::read(line.trim()).unwrap());
            assert_eq!(next(&heard), welcome(right, 1));
            assert_eq!(next(&heard), FromHost::Record(vec![1]));
            guest.remember(resume.clone());
            assert!(guest.send(&FromGuest::Cursor {
                base: 1,
                place: None
            }));
            assert_eq!(next(&heard), welcome(right, 2));
            assert_eq!(next(&heard), FromHost::Record(vec![2]));
            assert!(guest.send(&FromGuest::Cursor {
                base: 2,
                place: None
            }));
            assert_eq!(next(&heard), FromHost::Right(right));
        }
        return;
    }
    let (host, arrived) = host();
    assert!(host.local_addr().ip().is_loopback());
    assert!(Host::open(host.port(), |_| {}).is_err());
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "loopback_processes_resume_after_the_last_received_record",
        ])
        .env(CHILD, "1")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for right in [Right::Read, Right::Edit] {
        writeln!(input, "{}", host.invite("192.0.2.1", right).code()).unwrap();
        for last in 1..=2 {
            let (peer, actual, known) = hello(&arrived);
            assert_eq!(actual, right);
            assert_eq!(known, (last == 2).then(|| resume.clone()));
            assert!(host.send(peer, &welcome(right, last)));
            assert!(host.send(peer, &FromHost::Record(vec![last as u8])));
            assert!(matches!(arrived.recv_timeout(LIMIT).unwrap(),
                Arrived::Message(id,_,FromGuest::Cursor{base,..}) if id==peer && base==last));
            if last == 1 {
                host.dismiss(peer)
            } else {
                assert!(host.send(peer, &FromHost::Right(right)));
            }
        }
    }
    assert!(child.wait().unwrap().success());
}
