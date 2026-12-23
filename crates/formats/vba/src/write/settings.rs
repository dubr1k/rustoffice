//! Поток `PROJECT`: перечень модулей и окна редактора.

use ro_codecs::charset::Charset;
use ro_compound::Storage;
use ro_macros::{ModuleKind, Project};

use super::{Plan, SETTINGS};

/// Ключи строк с модулями.
const ITEMS: [&[u8]; 4] = [b"Document", b"Module", b"Class", b"BaseClass"];

pub fn write(root: &mut Storage, before: &Project, plan: &Plan, charset: Charset) {
    let known = root.stream(SETTINGS).map(|own| own.to_vec());
    let known = known.unwrap_or_default();
    let mut lines: Vec<Vec<u8>> = Vec::new();
    // Новые модули встают за последним из прежних, а без них — за номером
    // проекта.
    let mut place = 0;
    let mut is_workspace = false;
    // Новое имя модуля. `None` — модуля больше нет, строка уходит.
    let renamed = |name: &[u8]| {
        let name = charset.decode(name).0.to_lowercase();
        let mut modules = before.modules.iter();
        let Some(known) = modules.find(|own| own.name.to_lowercase() == name) else {
            return Some(None);
        };
        let placed = plan.of_stream(&known.stream)?;
        let is_same = placed.module.name == known.name;
        Some((!is_same).then(|| charset.encode(&placed.module.name).0))
    };
    for line in known.split(|own| *own == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.starts_with(b"[") {
            is_workspace = line.eq_ignore_ascii_case(b"[Workspace]");
        }
        let split = line.iter().position(|own| *own == b'=');
        let (key, value) = match split {
            Some(at) => (&line[..at], &line[at + 1..]),
            None => (line, &line[line.len()..]),
        };
        let is_item = ITEMS.iter().any(|own| own.eq_ignore_ascii_case(key));
        let own = match (split.is_some(), is_workspace, is_item) {
            (true, true, _) => match renamed(key) {
                None => continue,
                Some(None) => line.to_vec(),
                Some(Some(name)) => [&name[..], b"=", value].concat(),
            },
            (true, false, true) => {
                let end = value.iter().position(|own| *own == b'/');
                let (name, rest) = value.split_at(end.unwrap_or(value.len()));
                match renamed(name) {
                    None => continue,
                    Some(None) => line.to_vec(),
                    Some(Some(name)) => [key, b"=", &name[..], rest].concat(),
                }
            }
            _ => line.to_vec(),
        };
        lines.push(own);
        let is_anchor = is_item || key.eq_ignore_ascii_case(b"ID");
        if is_anchor && !is_workspace {
            place = lines.len();
        }
    }
    let added = plan.modules.iter().filter(|own| own.is_new);
    let added = added.map(|own| {
        let name = charset.encode(&own.module.name).0;
        let (key, rest): (&[u8], &[u8]) = match own.module.kind {
            ModuleKind::Document => (b"Document=", b"/&H00000000"),
            ModuleKind::Procedural => (b"Module=", b""),
            ModuleKind::Class => (b"Class=", b""),
            ModuleKind::Form => (b"BaseClass=", b""),
        };
        [key, &name, rest].concat()
    });
    let added: Vec<Vec<u8>> = added.collect();
    lines.splice(place..place, added);
    root.set_stream(SETTINGS, lines.join(&b"\r\n"[..]));
}
