//! Стили документа, шрифты и имена рецензентов.

use ro_codecs::bytes::Bytes;
use ro_manuscript::{Manuscript, Paragraph, ParagraphLook, Style, StyleKind, TextLook};

use super::lists::Lists;
use super::look::{self, Marks};
use super::paragraphs::State;
use super::rows;
use crate::{standard, strings};

/// Номер, который означает «без основы».
const NO_STYLE: u16 = 0x0FFF;
/// Встроенный стиль «Основной шрифт абзаца» ничего не меняет.
const PLAIN_CHARACTERS: u16 = 65;

/// Описание стиля до разбора оформления.
struct Raw<'a> {
    number: u16,
    kind: u16,
    base: u16,
    next: u16,
    name: String,
    /// Перечни правок по порядку файла.
    parts: Vec<&'a [u8]>,
}

/// Сведения, на которые правки ссылаются номерами.
#[derive(Debug, Default)]
pub(super) struct Sheet {
    fonts: Vec<String>,
    reviewers: Vec<String>,
    /// Имя стиля в общем описании по номеру в файле.
    ids: Vec<Option<(StyleKind, String)>>,
    /// Основа и правки строк у стилей таблиц.
    tables: Vec<Option<(u16, Vec<u8>)>>,
}

impl Sheet {
    pub fn new(fonts: Vec<String>, reviewers: Vec<String>) -> Self {
        Self {
            fonts,
            reviewers,
            ..Self::default()
        }
    }

    pub fn font(&self, index: u16) -> Option<String> {
        let name = self.fonts.get(usize::from(index))?;
        (!name.is_empty()).then(|| name.clone())
    }

    pub fn reviewer(&self, index: u16) -> String {
        let name = self.reviewers.get(usize::from(index));
        name.cloned().unwrap_or_default()
    }

    fn id(&self, index: u16, kind: StyleKind) -> Option<String> {
        let (own, id) = self.ids.get(usize::from(index))?.as_ref()?;
        (*own == kind).then(|| id.clone())
    }

    pub fn character(&self, index: u16) -> Option<String> {
        self.id(index, StyleKind::Character)
    }

    pub fn paragraph(&self, index: u16) -> Option<String> {
        self.id(index, StyleKind::Paragraph)
    }

    /// Правки строк у стиля таблицы, начиная с самой дальней основы.
    pub fn table(&self, index: u16) -> Vec<&[u8]> {
        let mut output = Vec::new();
        let mut next = index;
        while let Some(Some((base, data))) = self.tables.get(usize::from(next)) {
            output.push(data.as_slice());
            if output.len() > ro_manuscript::MAX_DEPTH {
                break;
            }
            next = *base;
        }
        output.reverse();
        output
    }

    /// Читает стили в общее описание.
    pub fn read(
        &mut self,
        data: &[u8],
        manuscript: &mut Manuscript,
        lists: &mut Lists,
        stream: &[u8],
    ) -> Option<()> {
        let mut input = Bytes::new(data);
        let size = usize::from(input.u16()?);
        let mut head = Bytes::new(input.take(size)?);
        let count = head.u16()?;
        let base_size = usize::from(head.u16()?);
        head.skip(8)?;
        manuscript.text = TextLook {
            font: head.u16().and_then(|font| self.font(font)),
            half_points: Some(20),
            ..TextLook::default()
        };
        manuscript.paragraph = ParagraphLook {
            widow_control: Some(true),
            ..ParagraphLook::default()
        };
        let mut raws = Vec::new();
        for _ in 0..count {
            let Some(size) = input.u16() else {
                break;
            };
            let Some(own) = input.take(usize::from(size)) else {
                break;
            };
            raws.push(raw(own, base_size));
        }
        self.name(&raws);
        for (index, raw) in raws.iter().enumerate() {
            let Some(raw) = raw else {
                continue;
            };
            let index = index as u16;
            if let Some(style) = self.style(raw, index, lists, stream) {
                manuscript.styles.push(style);
            }
        }
        for (index, raw) in raws.iter().enumerate() {
            if let Some(raw) = raw.as_ref().filter(|raw| raw.kind == 4) {
                // Стиль списка только называет сам список.
                let mut state = State::default();
                state.apply(raw.parts.first().copied().unwrap_or_default(), stream);
                lists.link(index as u16, state.list);
            }
        }
        Some(())
    }

    /// Раздаёт стилям имена без повторов.
    fn name(&mut self, raws: &[Option<Raw>]) {
        let mut known = std::collections::HashSet::new();
        for (index, raw) in raws.iter().enumerate() {
            let own = raw.as_ref().and_then(|raw| {
                let kind = match raw.kind {
                    1 => StyleKind::Paragraph,
                    2 if raw.number != PLAIN_CHARACTERS => StyleKind::Character,
                    _ => return None,
                };
                let id = standard::name(raw.number).map(standard::id);
                let id = id.filter(|id| !known.contains(id));
                let id = id.unwrap_or_else(|| format!("Style{index}"));
                known.insert(id.clone());
                Some((kind, id))
            });
            self.ids.push(own);
            let table = raw.as_ref().filter(|raw| raw.kind == 3);
            self.tables.push(table.map(|raw| {
                let data = raw.parts.first().copied().unwrap_or_default();
                (raw.base, data.to_vec())
            }));
        }
    }

    fn style(&self, raw: &Raw, index: u16, lists: &mut Lists, stream: &[u8]) -> Option<Style> {
        let (kind, id) = self.ids.get(usize::from(index))?.clone()?;
        let mut style = Style {
            id,
            name: match standard::name(raw.number) {
                Some(name) => name.to_owned(),
                // Через запятую идут другие названия того же стиля.
                None => raw.name.split(',').next().unwrap_or_default().to_owned(),
            },
            kind,
            parent: self.id(raw.base, kind),
            next: self.id(raw.next, kind).filter(|_| raw.next != index),
            is_default: index == 0,
            ..Style::default()
        };
        if style.name.trim().is_empty() {
            style.name.clone_from(&style.id);
        }
        let mut parts = raw.parts.iter();
        if kind == StyleKind::Paragraph {
            let mut state = State::default();
            let data = parts.next().copied().unwrap_or_default();
            // Первым записан номер самого стиля.
            state.apply(data.get(2..).unwrap_or_default(), stream);
            style.paragraph = state.look;
            if let Some(number) = state.list {
                let level = state.level.or_else(|| lists.level_of(number, index));
                let place = lists.place(number);
                style.paragraph.list = place.map(|place| (place, level.unwrap_or(0)));
            }
            if let level @ 1..=9 = raw.number {
                style.paragraph.outline = Some(level as u8 - 1);
            }
        }
        let data = parts.next().copied().unwrap_or_default();
        let mut marks = Marks::default();
        look::text(data, &mut style.text, &mut marks, self, &|look| {
            look.clone()
        });
        Some(style)
    }
}

fn raw(data: &[u8], base_size: usize) -> Option<Raw<'_>> {
    let mut input = Bytes::new(data);
    let number = input.u16()? & 0x0FFF;
    let (kind, next) = (input.u16()?, input.u16()?);
    let mut input = Bytes::new(data.get(base_size..)?);
    let name = strings::counted(&mut input)?;
    input.skip(2)?;
    let mut parts = Vec::new();
    for _ in 0..next & 0x0F {
        let Some(size) = input.u16().map(usize::from) else {
            break;
        };
        let Some(own) = input.take(size) else {
            break;
        };
        parts.push(own);
        // Перечни выровнены по чётным местам.
        if size % 2 == 1 {
            input.skip(1);
        }
    }
    Some(Raw {
        number,
        kind: kind & 0x0F,
        base: Some(kind >> 4)
            .filter(|base| *base != NO_STYLE)
            .unwrap_or(NO_STYLE),
        next: next >> 4,
        name,
        parts,
    })
}

/// Оформление стиля для сравнения с прямыми правками.
pub(super) fn base_text(
    manuscript: &Manuscript,
    style: Option<&String>,
    look: &TextLook,
) -> TextLook {
    let paragraph = Paragraph {
        style: style.cloned(),
        ..Paragraph::default()
    };
    let bare = TextLook {
        style: look.style.clone(),
        ..TextLook::default()
    };
    manuscript.text_look(&paragraph, &bare)
}

/// Описание строки из стиля таблицы.
pub(super) fn table_plan(sheet: &Sheet, index: u16) -> ro_manuscript::RowPlan {
    let mut plan = ro_manuscript::RowPlan::default();
    for data in sheet.table(index) {
        rows::apply(data, &mut plan, &[]);
    }
    plan
}
