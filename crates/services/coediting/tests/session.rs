//! Сервер, ведущий и участники соединяются через настоящие сокеты на этом компьютере.

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use ro_coediting::{
    Arrived, FromGuest, FromHost, Guest, Heard, Host, Invite, PeerId, Refusal, RelayProfile,
    RelayStatus, Resume, Right, Welcome,
};
use ro_relay::Server;

const LIMIT: Duration = Duration::from_secs(20);

const KEY: [u8; 32] = [0xab; 32];

fn start() -> Server {
    Server::start(([127, 0, 0, 1], 0).into(), KEY).unwrap()
}

fn open(server: &Server, key: [u8; 32]) -> (Host, Receiver<Arrived>) {
    let (sender, arrived) = channel();
    let profile = RelayProfile::new(&server.local_addr().to_string(), key).unwrap();
    let host = Host::open(profile, move |message| {
        let _ = sender.send(message);
    })
    .unwrap();
    (host, arrived)
}

fn host() -> (Server, Host, Receiver<Arrived>) {
    let server = start();
    let (host, arrived) = open(&server, KEY);
    assert!(matches!(
        arrived.recv_timeout(LIMIT),
        Ok(Arrived::Relay(RelayStatus::Ready))
    ));
    (server, host, arrived)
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
    let (_relay, host, arrived) = host();
    let code = host.invite(Right::Edit).code();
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
    let (_relay, host, arrived) = host();
    let code = host.invite(Right::Read).code();
    let (prefix, data) = code.split_once('#').unwrap();
    let mut bytes = data.as_bytes().to_vec();
    // Поменяли только секрет приглашения. Комната и идентификатор остались прежними.
    bytes[80] = if bytes[80] == b'0' { b'1' } else { b'0' };
    let invite = Invite::read(&format!("{prefix}#{}", String::from_utf8(bytes).unwrap())).unwrap();
    let (_guest, heard) = guest(invite);
    assert!(matches!(heard.recv_timeout(LIMIT), Ok(Heard::Lost(_))));
    assert!(arrived.try_recv().is_err());
}

#[test]
fn refused_guest_does_not_call_again() {
    let (_relay, host, arrived) = host();
    let (_guest, heard) = guest(host.invite(Right::Read));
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
    let (_relay, host, arrived) = host();
    let (guest, _heard) = guest(host.invite(Right::Edit));
    let (peer, ..) = hello(&arrived);
    guest.send(&FromGuest::Batch(vec![1]));
    let gone = arrived.recv_timeout(LIMIT).unwrap();
    assert!(matches!(gone, Arrived::Gone(own) if own == peer));
}

#[test]
fn both_invites_identify_only_the_relay_and_do_not_grant_host_rights() {
    let (relay, host, _) = host();
    let address = relay.local_addr().to_string();
    assert_eq!(host.endpoint(), address);
    for right in [Right::Read, Right::Edit] {
        let code = host.invite(right).code();
        let decoded = Invite::read(&code).unwrap();
        assert_eq!(decoded.endpoint(), address);
        assert!(RelayProfile::read(&code).is_none());
        assert!(!code.contains(&"ab".repeat(32)));
    }
}

#[test]
fn rejects_an_unrecognized_creation_key_before_any_guest_can_join() {
    let relay = start();
    let (host, arrived) = open(&relay, [0x77; 32]);
    assert!(matches!(
        arrived.recv_timeout(LIMIT),
        Ok(Arrived::Relay(RelayStatus::Denied))
    ));
    assert_eq!(host.status(), RelayStatus::Denied);
    let (_guest, heard) = guest(host.invite(Right::Read));
    assert!(matches!(heard.recv_timeout(LIMIT), Ok(Heard::Lost(_))));
    assert!(arrived.try_recv().is_err());
}

#[test]
fn same_invitation_and_resume_work_after_a_relay_restart() {
    let (relay, host, arrived) = host();
    let address = relay.local_addr();
    let invite = host.invite(Right::Edit);
    let (guest, heard) = guest(invite.clone());
    let (peer, ..) = hello(&arrived);
    assert!(host.send(peer, &welcome()));
    assert_eq!(next(&heard), welcome());
    let known = Resume {
        token: [5; 16],
        seen: Some(12),
    };
    guest.remember(known.clone());
    drop(relay);
    assert!(matches!(heard.recv_timeout(LIMIT), Ok(Heard::Lost(_))));
    while !matches!(
        arrived.recv_timeout(LIMIT).unwrap(),
        Arrived::Relay(RelayStatus::Offline)
    ) {}
    let _restarted = Server::start(address, KEY).unwrap();
    let (other, right, resume) = hello(&arrived);
    assert_ne!(peer, other);
    assert_eq!(right, Right::Edit);
    assert_eq!(resume, Some(known));
    assert_eq!(invite, host.invite(Right::Edit));
    assert!(host.send(other, &welcome()));
    assert_eq!(next(&heard), welcome());
}

#[test]
fn simultaneous_guests_keep_distinct_permissions() {
    let (_relay, host, arrived) = host();
    let (_reader, _a) = guest(host.invite(Right::Read));
    let (_editor, _b) = guest(host.invite(Right::Edit));
    let first = hello(&arrived);
    let second = hello(&arrived);
    assert_ne!(first.0, second.0);
    assert_ne!(first.1, second.1);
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
    let (_relay, host, arrived) = host();
    assert_eq!(host.endpoint(), _relay.local_addr().to_string());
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
        writeln!(input, "{}", host.invite(right).code()).unwrap();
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

#[test]
fn first_large_edit_after_admission_uses_the_admitted_limit() {
    let (_relay, host, arrived) = host();
    let (guest, heard) = guest(host.invite(Right::Edit));
    let (peer, ..) = hello(&arrived);
    // Ведущий уже ждёт первый кадр с ограничением до допуска.
    std::thread::sleep(Duration::from_millis(100));
    assert!(host.send(peer, &welcome()));
    assert_eq!(next(&heard), welcome());
    assert!(guest.send(&FromGuest::Batch(vec![1; 100_000])));
    assert!(
        matches!(arrived.recv_timeout(LIMIT), Ok(Arrived::Message(id, _, FromGuest::Batch(data))) if id==peer && data.len()==100_000)
    );
}

#[test]
fn closing_either_dialog_interrupts_a_silent_relay() {
    use std::io::Read;
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let profile = RelayProfile::new(&listener.local_addr().unwrap().to_string(), KEY).unwrap();
    let host = Host::open(profile, |_| {}).unwrap();
    let invite = host.invite(Right::Read);
    let cancel = |close: Box<dyn FnOnce()>| {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        socket.read_exact(&mut [0; 8]).unwrap();
        close();
        let mut bytes = vec![];
        socket.read_to_end(&mut bytes).unwrap();
    };
    cancel(Box::new(move || drop(host)));
    let (guest, _) = guest(invite);
    cancel(Box::new(move || drop(guest)));
}
