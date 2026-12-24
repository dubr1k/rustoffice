//! Таблицы ToUnicode содержат буквы даже после удаления операторов показа.
//! При переписывании меняем только собственные ресурсы страницы.

use std::collections::{BTreeMap, HashSet};

use hayro_interpret::hayro_syntax::object::{Dict, Name, Stream};
use hayro_interpret::hayro_syntax::page::Page as Source;

use super::{Font, index};
use crate::syntax::{Entries, ObjectId, Update, operators, plain_name};

/// Проверяем происхождение по типу и имени карты. Совпадения префикса
/// недостаточно для удаления или замены чужого шрифта.
fn owned(source: &Source<'_>) -> Option<Vec<(String, ObjectId)>> {
    let fonts = &source.resources().fonts;
    let mut result = Vec::new();
    for key in fonts.keys() {
        let name = key.as_str();
        if !name.starts_with("RoOcr") {
            continue;
        }
        if result.len() >= 512 || name.len() > 15 {
            return None;
        }
        name.strip_prefix("RoOcr")?.parse::<u32>().ok()?;
        let font = fonts.get::<Dict<'_>>(name)?;
        for (field, expected) in [
            ("Subtype", "Type1"),
            ("BaseFont", "Courier"),
            ("Encoding", "WinAnsiEncoding"),
        ] {
            if font.get::<Name<'_>>(field)?.as_str() != expected {
                return None;
            }
        }
        let id = font.get_ref("ToUnicode")?;
        let stream = font.get::<Stream<'_>>("ToUnicode")?;
        let map = stream.decoded_data().ok()?;
        if map.len() > 16 * 1024 {
            return None;
        }
        let expected = format!("/CMapName /{name}UCS def");
        if !map
            .split(|&byte| byte == b'\n')
            .any(|line| line == expected.as_bytes())
        {
            return None;
        }
        result.push((name.to_owned(), (id.obj_number, id.gen_number)));
    }
    Some(result)
}

pub(in crate::write) fn clean(source: &Source<'_>, entries: &mut Entries) -> Option<()> {
    let tail = index::tail(source)?;
    let base = source
        .page_stream()?
        .trim_ascii_end()
        .strip_suffix(tail.trim_ascii_end())?;
    // Если тот же ресурс используется вне проверенного блока, подмена
    // шрифта могла бы изменить видимый текст.
    for operator in operators(base) {
        if operator.name(base) == b"Tf"
            && plain_name(operator.operands(base).first()?).starts_with(b"RoOcr")
        {
            return None;
        }
    }
    let mut resources = Entries::parse(entries.get("Resources")?)?;
    let mut fonts = Entries::parse(resources.get("Font")?)?;
    for (name, _) in owned(source)? {
        fonts.get(&name)?;
        fonts.remove(&name);
    }
    resources.set("Font", fonts.to_bytes());
    entries.set("Resources", resources.to_bytes());
    Some(())
}

pub(in crate::write) fn refresh(
    source: &Source<'_>,
    resources: &mut Entries,
    mut surviving: BTreeMap<String, BTreeMap<u8, char>>,
    forbidden: &mut HashSet<ObjectId>,
    update: &mut Update,
) -> Option<()> {
    let names = owned(source)?;
    if !names.is_empty() {
        let mut fonts = Entries::parse(resources.get("Font")?)?;
        for (name, id) in names {
            forbidden.insert(id);
            fonts.get(&name)?;
            fonts.remove(&name);
            if let Some(codes) = surviving.remove(&name) {
                fonts.set(&name, Font::remaining(codes).write(&name, update));
            }
        }
        resources.set("Font", fonts.to_bytes());
    }
    surviving.is_empty().then_some(())
}
