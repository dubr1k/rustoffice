//! Поток `dir`: сведения о проекте, ссылки и список модулей.

use ro_codecs::bytes::Bytes;
use ro_codecs::charset::Charset;
use ro_macros::{Reference, ReferenceKind};

/// Больше модулей и ссылок настоящие проекты не содержат.
const MAX_ITEMS: usize = 10_000;

#[derive(Default)]
pub struct Dir {
    pub code_page: u16,
    pub name: String,
    pub description: String,
    pub constants: String,
    pub references: Vec<Reference>,
    pub modules: Vec<Entry>,
}

/// Модуль в списке.
#[derive(Default)]
pub struct Entry {
    pub name: String,
    pub stream: String,
    pub description: String,
    /// Где в потоке модуля начинается исходный текст.
    pub offset: usize,
    pub is_procedural: bool,
    pub is_private: bool,
    pub is_read_only: bool,
}

/// Номера записей.
pub mod ids {
    pub const SYSTEM: u16 = 0x01;
    pub const LANGUAGE: u16 = 0x02;
    pub const LANGUAGE_INVOKE: u16 = 0x14;
    pub const CODE_PAGE: u16 = 0x03;
    pub const NAME: u16 = 0x04;
    pub const DESCRIPTION: u16 = 0x05;
    pub const DESCRIPTION_WIDE: u16 = 0x40;
    pub const HELP_FILE: u16 = 0x06;
    pub const HELP_FILE_AGAIN: u16 = 0x3D;
    pub const HELP: u16 = 0x07;
    pub const LIBRARY_FLAGS: u16 = 0x08;
    pub const VERSION: u16 = 0x09;
    pub const CONSTANTS: u16 = 0x0C;
    pub const CONSTANTS_WIDE: u16 = 0x3C;
    pub const REFERENCE_LIBRARY: u16 = 0x0D;
    pub const REFERENCE_PROJECT: u16 = 0x0E;
    pub const END: u16 = 0x10;
    pub const REFERENCE_NAME: u16 = 0x16;
    pub const REFERENCE_NAME_WIDE: u16 = 0x3E;
    pub const REFERENCE_CONTROL: u16 = 0x2F;
    pub const REFERENCE_CONTROL_FULL: u16 = 0x30;
    pub const MODULES: u16 = 0x0F;
    pub const COOKIE: u16 = 0x13;
    pub const MODULE_NAME: u16 = 0x19;
    pub const MODULE_NAME_WIDE: u16 = 0x47;
    pub const MODULE_STREAM: u16 = 0x1A;
    pub const MODULE_STREAM_WIDE: u16 = 0x32;
    pub const MODULE_DESCRIPTION: u16 = 0x1C;
    pub const MODULE_DESCRIPTION_WIDE: u16 = 0x48;
    pub const MODULE_OFFSET: u16 = 0x31;
    pub const MODULE_HELP: u16 = 0x1E;
    pub const MODULE_COOKIE: u16 = 0x2C;
    pub const MODULE_PROCEDURAL: u16 = 0x21;
    pub const MODULE_OTHER: u16 = 0x22;
    pub const MODULE_READ_ONLY: u16 = 0x25;
    pub const MODULE_PRIVATE: u16 = 0x28;
    pub const MODULE_END: u16 = 0x2B;
}

impl Dir {
    pub fn charset(&self) -> Charset {
        charset(self.code_page)
    }

    /// Второе значение — прочитан ли поток до конца.
    pub fn read(data: &[u8]) -> (Self, bool) {
        let mut dir = Self {
            code_page: 1252,
            ..Self::default()
        };
        let mut input = Bytes::new(data);
        // Имя идёт перед ссылкой, к которой относится.
        let mut name = String::new();
        while let Some(id) = input.u16() {
            if id == ids::END {
                return (dir, true);
            }
            let Some(record) = body(id, &mut input) else {
                return (dir, false);
            };
            if dir.modules.len() > MAX_ITEMS || dir.references.len() > MAX_ITEMS {
                return (dir, false);
            }
            if !dir.reference(id, record, &mut name) && !dir.module(id, record) {
                dir.project(id, record);
            }
        }
        (dir, false)
    }

    fn text(&self, record: &[u8]) -> String {
        clean(&self.charset().decode(record).0)
    }

    fn project(&mut self, id: u16, record: &[u8]) {
        match id {
            ids::CODE_PAGE => {
                self.code_page = Bytes::new(record).u16().unwrap_or(self.code_page);
            }
            ids::NAME => self.name = self.text(record),
            ids::DESCRIPTION => self.description = self.text(record),
            ids::DESCRIPTION_WIDE => self.description = wide(record),
            ids::CONSTANTS => self.constants = self.text(record),
            ids::CONSTANTS_WIDE => self.constants = wide(record),
            _ => {}
        }
    }

    fn reference(&mut self, id: u16, record: &[u8], name: &mut String) -> bool {
        let mut input = Bytes::new(record);
        let kind = match id {
            ids::REFERENCE_NAME => {
                *name = self.text(record);
                return true;
            }
            ids::REFERENCE_NAME_WIDE => {
                *name = wide(record);
                return true;
            }
            ids::REFERENCE_LIBRARY => ReferenceKind::Library,
            ids::REFERENCE_CONTROL => ReferenceKind::Control,
            ids::REFERENCE_PROJECT => ReferenceKind::Project,
            ids::REFERENCE_CONTROL_FULL => {
                // Полная запись уточняет сокращённую.
                let known = self.sized(&mut input);
                if let (Some(last), Some(known)) = (self.references.last_mut(), known) {
                    describe(last, &known);
                    if !name.is_empty() {
                        last.name = std::mem::take(name);
                    }
                }
                return true;
            }
            _ => return false,
        };
        let mut reference = Reference {
            name: std::mem::take(name),
            kind,
            ..Reference::default()
        };
        let known = self.sized(&mut input).unwrap_or_default();
        if kind == ReferenceKind::Project {
            // Путь начинается со служебных знаков `*\C`.
            reference.path = known.get(3..).unwrap_or(&known).to_owned();
            self.sized(&mut input);
            if let (Some(major), Some(minor)) = (input.u32(), input.u16()) {
                reference.version = format!("{major}.{minor}");
            }
        } else {
            describe(&mut reference, &known);
        }
        self.references.push(reference);
        true
    }

    /// Строка с длиной впереди.
    fn sized(&self, input: &mut Bytes) -> Option<String> {
        let length = input.u32()? as usize;
        Some(self.text(input.take(length)?))
    }

    fn module(&mut self, id: u16, record: &[u8]) -> bool {
        if id == ids::MODULE_NAME {
            let name = self.text(record);
            self.modules.push(Entry {
                stream: name.clone(),
                name,
                ..Entry::default()
            });
            return true;
        }
        let text = self.text(record);
        let Some(module) = self.modules.last_mut() else {
            return false;
        };
        match id {
            ids::MODULE_NAME_WIDE => module.name = wide(record),
            ids::MODULE_STREAM => module.stream = text,
            ids::MODULE_STREAM_WIDE => module.stream = wide(record),
            ids::MODULE_DESCRIPTION => module.description = text,
            ids::MODULE_DESCRIPTION_WIDE => module.description = wide(record),
            ids::MODULE_OFFSET => {
                module.offset = Bytes::new(record).u32().unwrap_or_default() as usize;
            }
            ids::MODULE_PROCEDURAL => module.is_procedural = true,
            ids::MODULE_READ_ONLY => module.is_read_only = true,
            ids::MODULE_PRIVATE => module.is_private = true,
            _ => return false,
        }
        true
    }
}

/// Запись и место, где она кончается.
pub struct Record<'a> {
    pub id: u16,
    pub data: &'a [u8],
    pub end: usize,
}

/// Все записи до последней. `None` — поток оборван.
pub fn records(data: &[u8]) -> Option<Vec<Record<'_>>> {
    let mut input = Bytes::new(data);
    let (mut output, mut end) = (Vec::new(), 0);
    loop {
        let id = input.u16()?;
        if id == ids::END {
            return Some(output);
        }
        let own = body(id, &mut input)?;
        end += 6 + own.len();
        output.push(Record { id, data: own, end });
    }
}

/// Содержимое записи. У версии проекта длина записана неверно по самому
/// описанию формата: за ней идут шесть байтов.
fn body<'a>(id: u16, input: &mut Bytes<'a>) -> Option<&'a [u8]> {
    let size = input.u32()? as usize;
    input.take(if id == ids::VERSION { 6 } else { size })
}

pub fn charset(code_page: u16) -> Charset {
    let latin = || Charset::by_code_page(1252).unwrap_or_default();
    Charset::by_code_page(u32::from(code_page)).unwrap_or_else(latin)
}

pub fn wide(record: &[u8]) -> String {
    let text = Bytes::new(record).utf16(record.len() / 2);
    clean(&text.unwrap_or_default())
}

/// Строка до первого нуля.
fn clean(text: &str) -> String {
    text.split('\0').next().unwrap_or_default().to_owned()
}

/// Разбирает `*\G{…}#2.8#0#C:\…\msado28.tlb#Microsoft ActiveX…`.
fn describe(reference: &mut Reference, known: &str) {
    let mut parts = known.splitn(5, '#');
    let _class = parts.next();
    let mut next = || parts.next().unwrap_or_default().to_owned();
    // Номер версии записан шестнадцатеричными числами.
    let version = next();
    let numbers: Option<Vec<u32>> = version
        .split('.')
        .map(|part| u32::from_str_radix(part, 16).ok())
        .collect();
    let numbers = numbers.unwrap_or_default();
    let numbers: Vec<String> = numbers.iter().map(u32::to_string).collect();
    reference.version = numbers.join(".");
    next();
    reference.path = next();
    reference.title = next();
}
