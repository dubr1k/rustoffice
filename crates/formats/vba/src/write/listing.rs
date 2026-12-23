//! Поток `dir`: перечень модулей записывается заново, остальное не меняется.

use ro_codecs::CodecError;
use ro_codecs::charset::Charset;
use ro_compound::Storage;
use ro_macros::ModuleKind;

use super::{LISTING, Placed, Plan};
use crate::compression;
use crate::dir::{Dir, ids, records};

const MAX_DIR: usize = 16 << 20;

/// Где в потоках модулей начинается текст.
pub fn offsets(root: &Storage) -> Vec<(String, usize)> {
    let packed = root.stream(LISTING);
    let bytes = packed.and_then(|own| compression::unpack(own, MAX_DIR));
    let (dir, _) = Dir::read(&bytes.unwrap_or_default().0);
    let modules = dir.modules.into_iter();
    modules.map(|own| (own.stream, own.offset)).collect()
}

pub fn write(root: &mut Storage, plan: &Plan, charset: Charset) -> Result<(), CodecError> {
    let damaged = || CodecError::malformed(LISTING, "no module list");
    let packed = root.stream(LISTING).ok_or_else(damaged)?;
    let (bytes, _) = compression::unpack(packed, MAX_DIR).ok_or_else(damaged)?;
    let known = records(&bytes).ok_or_else(damaged)?;
    let start = known.iter().position(|own| own.id == ids::MODULES);
    let head = &known[..start.ok_or_else(damaged)?];
    let end = head.last().map_or(0, |own| own.end);
    let mut output = bytes[..end].to_vec();
    let count = u16::try_from(plan.modules.len())
        .map_err(|_| CodecError::malformed(LISTING, "too many modules"))?;
    record(&mut output, ids::MODULES, &count.to_le_bytes());
    record(&mut output, ids::COOKIE, &[0xFF; 2]);
    // Записи каждого прежнего модуля, начиная с его имени.
    let groups = known[head.len()..].split(|own| own.id == ids::MODULE_END);
    let groups: Vec<_> = groups
        .filter_map(|group| {
            let stream = group.iter().find(|own| own.id == ids::MODULE_STREAM_WIDE);
            let narrow = || group.iter().find(|own| own.id == ids::MODULE_STREAM);
            let stream = match stream {
                Some(own) => crate::dir::wide(own.data),
                None => charset.decode(narrow()?.data).0.into_owned(),
            };
            Some((stream, group))
        })
        .collect();
    for placed in &plan.modules {
        names(&mut output, placed, charset);
        let known = groups.iter().find(|(stream, _)| *stream == placed.stream);
        match known.filter(|_| !placed.is_new) {
            Some((_, group)) => {
                let rest = group.iter().filter(|own| !REPLACED.contains(&own.id));
                for own in rest {
                    record(&mut output, own.id, own.data);
                }
            }
            None => {
                record(&mut output, ids::MODULE_HELP, &[0; 4]);
                record(&mut output, ids::MODULE_COOKIE, &[0xFF; 2]);
                let kind = match placed.module.kind {
                    ModuleKind::Procedural => ids::MODULE_PROCEDURAL,
                    _ => ids::MODULE_OTHER,
                };
                record(&mut output, kind, &[]);
            }
        }
        record(&mut output, ids::MODULE_END, &[]);
    }
    record(&mut output, ids::END, &[]);
    root.set_stream(LISTING, compression::pack(&output));
    Ok(())
}

/// Записи, которые `names` создаёт сам, и записи перед первым модулем.
const REPLACED: [u16; 9] = [
    ids::MODULES,
    ids::COOKIE,
    ids::MODULE_NAME,
    ids::MODULE_NAME_WIDE,
    ids::MODULE_STREAM,
    ids::MODULE_STREAM_WIDE,
    ids::MODULE_DESCRIPTION,
    ids::MODULE_DESCRIPTION_WIDE,
    ids::MODULE_OFFSET,
];

/// Имя, поток, описание и место текста: он теперь лежит с начала потока.
fn names(output: &mut Vec<u8>, placed: &Placed, charset: Charset) {
    let module = placed.module;
    let mut pair = |narrow: u16, other: u16, text: &str| {
        record(output, narrow, &charset.encode(text).0);
        record(output, other, &wide(text));
    };
    pair(ids::MODULE_NAME, ids::MODULE_NAME_WIDE, &module.name);
    pair(ids::MODULE_STREAM, ids::MODULE_STREAM_WIDE, &placed.stream);
    pair(
        ids::MODULE_DESCRIPTION,
        ids::MODULE_DESCRIPTION_WIDE,
        &module.description,
    );
    record(output, ids::MODULE_OFFSET, &[0; 4]);
}

pub fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

pub fn record(output: &mut Vec<u8>, id: u16, data: &[u8]) {
    output.extend(id.to_le_bytes());
    output.extend(u32::try_from(data.len()).unwrap_or_default().to_le_bytes());
    output.extend(data);
}
