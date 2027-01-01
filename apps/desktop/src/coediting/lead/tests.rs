//! Два сеанса окна с настоящим соединением. В обычном прогоне оба локальные.
use std::io::Write;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ro_coediting::{Invite, RelayProfile, RelayStatus};
use ro_documents::{DocumentKind, OpenOptions};
use ro_relay::Server;

use super::{Context, Door, Lead, LeadNews, OpenDocument, Right};
use crate::coediting::{Follow, FollowNews, Stage};

fn insert(document: &mut OpenDocument, text: &str) {
    let OpenDocument::Markdown(opened) = document else {
        panic!("ожидался Markdown");
    };
    let edit = opened.session.model().replace(0..0, text);
    opened.session.commit(edit).unwrap();
}

fn check_shared(document: &OpenDocument) {
    let bytes = document.write().unwrap();
    let mut lines = std::str::from_utf8(&bytes)
        .unwrap()
        .lines()
        .collect::<Vec<_>>();
    lines.sort();
    assert_eq!(lines, ["ведущий", "после разрыва", "участник"]);
}

fn wait(start: Instant) {
    assert!(
        start.elapsed() < Duration::from_secs(30),
        "истекло время ожидания"
    );
    thread::sleep(Duration::from_millis(5));
}

fn participate(code: &str) {
    let ctx = Context::default();
    let mut follow = Follow::call(&ctx, 1, Invite::read(code).unwrap(), "Анна").unwrap();
    let mut copy: Option<OpenDocument> = None;
    let mut offline = false;
    let mut replaced = false;
    let start = Instant::now();
    loop {
        wait(start);
        for event in follow.tend(&ctx, copy.as_mut()) {
            match event {
                FollowNews::Document(bytes) => {
                    let mut new = OpenDocument::read_shared(&bytes).unwrap();
                    if let Some(old) = &mut copy {
                        // До замены окно сможет открыть эту версию отдельной вкладкой.
                        assert!(old.has_pending());
                        assert!(
                            String::from_utf8(old.write().unwrap())
                                .unwrap()
                                .contains("черновик")
                        );
                        assert_eq!(follow.right, Right::Read);
                        replaced = true;
                    }
                    follow.attach(&mut new);
                    if !replaced {
                        assert_eq!(follow.right, Right::Edit);
                        insert(&mut new, "участник\n");
                    }
                    copy = Some(new);
                }
                FollowNews::Right(_) | FollowNews::Diverged => {}
                _ => panic!("неожиданный ответ ведущего"),
            }
        }
        let Some(document) = &mut copy else { continue };
        if !offline && matches!(follow.stage, Stage::Calling(_)) {
            insert(document, "черновик\n");
            offline = true;
        }
        if offline && follow.right == Right::Read && follow.stage == Stage::Live {
            assert!(
                replaced,
                "после отзыва права осталась своя неподтверждённая правка"
            );
            if document.seen() == 3 {
                assert!(!document.has_pending());
                return check_shared(document);
            }
        }
    }
}

#[test]
fn offline_edit_survives_revoked_permission() {
    if std::env::var_os("RO_TEST_COEDIT_GUEST").is_some() {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).unwrap();
        return participate(line.trim());
    }
    let ctx = Context::default();
    let options = OpenOptions::default();
    let blank = OpenDocument::blank(DocumentKind::Markdown, &options).unwrap();
    let (bytes, mut document) = blank.share(&options).unwrap();
    let remote = std::env::var_os("RO_TEST_COEDIT_RUNNER");
    let local;
    let profile = if remote.is_some() {
        let path = std::env::var_os("RO_TEST_RELAY_PROFILE_FILE").unwrap();
        RelayProfile::read(&std::fs::read_to_string(path).unwrap()).unwrap()
    } else {
        local = Server::start(([127, 0, 0, 1], 0).into(), [1; 32]).unwrap();
        RelayProfile::new(&local.local_addr().to_string(), [1; 32]).unwrap()
    };
    let door = Door::open(&ctx, profile, document.kind()).unwrap();
    let start = Instant::now();
    while door.status() != RelayStatus::Ready {
        wait(start);
    }
    let mut lead = Lead::new(door, "Иван", bytes, &mut document);
    let code = lead.code(Right::Edit).unwrap();
    let guest = thread::spawn(move || {
        let Some(runner) = remote else {
            return participate(&code);
        };
        // Приглашение передаётся только в закрытый канал ввода.
        let mut child = Command::new(runner).stdin(Stdio::piped()).spawn().unwrap();
        writeln!(child.stdin.take().unwrap(), "{code}").unwrap();
        assert!(child.wait().unwrap().success());
    });
    let start = Instant::now();
    let mut disconnected = false;
    while !guest.is_finished() {
        wait(start);
        for event in lead.tend(&ctx, &mut document) {
            match event {
                LeadNews::Knock(_) => {
                    assert!(!disconnected);
                    assert!(lead.admit(0, Right::Edit, document.seen()).is_some());
                    insert(&mut document, "ведущий\n");
                }
                LeadNews::Left(_) => {}
                _ => panic!("неожиданное событие у ведущего: {event:?}"),
            }
        }
        if !disconnected && document.seen() == 2 {
            lead.host.dismiss(lead.people[0].peer.unwrap());
            lead.set_right(0, Right::Read);
            insert(&mut document, "после разрыва\n");
            disconnected = true;
        }
    }
    guest.join().unwrap();
    assert!(disconnected);
    check_shared(&document);
}
