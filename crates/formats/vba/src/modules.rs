//! Модули: исходный текст из потоков и вид каждого.

use ro_codecs::charset::Charset;
use ro_compound::Storage;
use ro_macros::{Module, ModuleKind};

use crate::dir::{Dir, Entry};
use crate::settings::Settings;
use crate::{CODE, compression, form};

/// Код одного модуля в распакованном виде.
const MAX_CODE: usize = 16 << 20;
/// Код всех модулей вместе.
const MAX_TOTAL: usize = 128 << 20;

pub fn read(root: &Storage, dir: &Dir, settings: &Settings) -> Vec<Module> {
    let mut left = MAX_TOTAL;
    let entries = dir.modules.iter();
    let modules = entries.map(|entry| {
        let mut module = one(root, entry, dir.charset(), left);
        left = left.saturating_sub(module.code.len());
        let designer = root.storage(&entry.stream);
        module.kind = match settings.kind(&entry.name) {
            Some(kind) => kind,
            None if entry.is_procedural => ModuleKind::Procedural,
            None if designer.is_some() => ModuleKind::Form,
            None => ModuleKind::Class,
        };
        if module.kind == ModuleKind::Form {
            module.form = designer.map(|designer| form::read(designer, dir.charset()));
        }
        module
    });
    modules.collect()
}

fn one(root: &Storage, entry: &Entry, charset: Charset, left: usize) -> Module {
    let mut module = Module {
        name: entry.name.clone(),
        description: entry.description.clone(),
        is_private: entry.is_private,
        is_read_only: entry.is_read_only,
        stream: entry.stream.clone(),
        is_damaged: true,
        ..Module::default()
    };
    let Some(stream) = root.stream(&format!("{CODE}/{}", entry.stream)) else {
        return module;
    };
    let packed = stream.get(entry.offset..).unwrap_or_default();
    let Some((bytes, is_whole)) = compression::unpack(packed, MAX_CODE.min(left)) else {
        return module;
    };
    module.is_damaged = !is_whole;
    let text = charset.decode(&bytes).0.replace("\r\n", "\n");
    let text = text.replace('\r', "\n");
    (module.header, module.code) = split(&text);
    module
}

/// Отделяет служебные строки в начале от кода.
fn split(text: &str) -> (String, String) {
    let is_service = |line: &&str| line.trim_start().starts_with("Attribute ");
    let lines = text.split_inclusive('\n');
    let size: usize = lines.take_while(is_service).map(str::len).sum();
    let (header, code) = text.split_at(size);
    (header.to_owned(), code.to_owned())
}
