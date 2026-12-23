//! Таблица стилей. Первые места закреплены за обычным стилем, заголовками и
//! тремя встроенными стилями без оформления.

use std::collections::{HashMap, HashSet};

use ro_codecs::bytes::Put;
use ro_manuscript::{Manuscript, NO_LIST, ParagraphLook, Style, StyleKind, TextLook};

use super::names::{Names, counted};
use super::prls::Prls;
use super::{look, paragraph};
use crate::standard;

/// Мест, закреплённых за встроенными стилями.
const FIXED: u16 = 15;
const MAX_STYLES: usize = 0x0FFE;
const NO_STYLE: u16 = 0x0FFF;
const USER: u16 = 0x0FFE;
/// На единицу больше самого большого номера встроенного стиля.
const STANDARD_END: u16 = 267;
const MAX_NAME: usize = 200;

const PLAIN_CHARACTERS: u16 = 10;
const PLAIN_TABLE: u16 = 11;
const NO_LIST_STYLE: u16 = 12;

/// Какое место занимает стиль документа.
#[derive(Debug, Default)]
pub struct Slots {
    paragraphs: HashMap<String, u16>,
    characters: HashMap<String, u16>,
    /// Номер стиля документа на каждом месте.
    order: Vec<Option<usize>>,
}

impl Slots {
    pub fn new(manuscript: &Manuscript) -> Self {
        let mut output = Self {
            order: vec![None; usize::from(FIXED)],
            ..Self::default()
        };
        let mut waiting = Vec::new();
        for (index, style) in manuscript.styles.iter().enumerate() {
            let fixed = match style.kind {
                StyleKind::Paragraph if style.is_default => Some(0),
                StyleKind::Paragraph => {
                    standard::number(&style.name).filter(|own| (1..=9).contains(own))
                }
                StyleKind::Character => {
                    let is_plain = style.is_default || style.name == "Default Paragraph Font";
                    is_plain.then_some(PLAIN_CHARACTERS)
                }
            };
            let free = fixed.filter(|place| output.order[usize::from(*place)].is_none());
            match free {
                Some(place) => output.set(place, index, style),
                None => waiting.push((index, style)),
            }
        }
        for (index, style) in waiting {
            if output.order.len() < MAX_STYLES {
                output.order.push(None);
                output.set(output.order.len() as u16 - 1, index, style);
            }
        }
        output
    }

    fn set(&mut self, place: u16, index: usize, style: &Style) {
        self.order[usize::from(place)] = Some(index);
        let known = match style.kind {
            StyleKind::Paragraph => &mut self.paragraphs,
            StyleKind::Character => &mut self.characters,
        };
        known.entry(style.id.clone()).or_insert(place);
    }

    pub fn paragraph(&self, id: &str) -> Option<u16> {
        self.paragraphs.get(id).copied()
    }

    pub fn character(&self, id: &str) -> Option<u16> {
        self.characters.get(id).copied()
    }

    fn of(&self, kind: StyleKind, id: Option<&String>) -> Option<u16> {
        match kind {
            StyleKind::Paragraph => self.paragraph(id?),
            StyleKind::Character => self.character(id?),
        }
    }

    /// Стили уровней каждого списка.
    pub fn of_lists(&self, manuscript: &Manuscript) -> HashMap<(usize, u8), u16> {
        let mut output = HashMap::new();
        for (place, index) in self.order.iter().enumerate() {
            let style = index.and_then(|index| manuscript.styles.get(index));
            if let Some(list) = style.and_then(|style| style.paragraph.list) {
                output.entry(list).or_insert(place as u16);
            }
        }
        output
    }

    /// Основа стиля, если цепочка основ не замкнута.
    fn base(&self, manuscript: &Manuscript, style: &Style) -> Option<u16> {
        let own = self.of(style.kind, style.parent.as_ref())?;
        let mut next = Some(style);
        for _ in 0..=manuscript.styles.len() {
            next = match next {
                Some(style) => style.parent.as_deref().and_then(|id| manuscript.style(id)),
                None => return Some(own),
            };
        }
        None
    }
}

/// Описание стиля до записи.
struct Entry {
    number: u16,
    kind: u16,
    base: u16,
    next: u16,
    name: String,
    /// Перечни правок по порядку, который задаёт вид стиля.
    parts: Vec<Vec<u8>>,
}

impl Entry {
    fn put(&self, output: &mut Vec<u8>) {
        let mut own = Vec::new();
        own.put_u16(self.number);
        own.put_u16(self.kind | self.base << 4);
        own.put_u16(self.parts.len() as u16 | self.next << 4);
        // Сюда встанет размер всего описания.
        own.put_u16(0);
        own.put_u16(0);
        counted(&mut own, &self.name, 255);
        own.put_u16(0);
        for part in &self.parts {
            own.put_u16(part.len() as u16);
            own.put(part);
            if part.len() % 2 == 1 {
                own.put_u8(0);
            }
        }
        let size = own.len() as u16;
        own[6..8].copy_from_slice(&size.to_le_bytes());
        output.put_u16(size);
        output.put(&own);
    }
}

/// Стиль абзаца начинается с собственного номера.
fn numbered(place: u16, prls: Prls) -> Vec<u8> {
    let mut output = place.to_le_bytes().to_vec();
    output.put(&prls.0);
    output
}

/// Встроенные стили, которые Word ждёт на своих местах.
fn built_in(place: u16) -> Option<Entry> {
    let empty = || numbered(place, Prls::default());
    let (number, kind, name, parts) = match place {
        PLAIN_CHARACTERS => (65, 2, "Default Paragraph Font", vec![Vec::new()]),
        PLAIN_TABLE => {
            let mut row = Prls::default();
            // Отступ перед строкой и поля ячеек: сверху и снизу, по бокам.
            row.0.put(&[0x17, 0xF6, 3, 0, 0]);
            row.data(0xD634, &[0, 1, 0x05, 3, 0, 0]);
            row.data(0xD634, &[0, 1, 0x0A, 3, 108, 0]);
            (105, 3, "Normal Table", vec![row.0, empty(), Vec::new()])
        }
        NO_LIST_STYLE => (107, 4, "No List", vec![empty()]),
        _ => return None,
    };
    Some(Entry {
        number,
        kind,
        base: NO_STYLE,
        next: place,
        name: name.to_owned(),
        parts,
    })
}

/// Раздаёт стилям названия без запятых и повторов.
struct Titles(HashSet<String>);

impl Titles {
    fn add(&mut self, name: &str) -> String {
        let clean = |symbol: char| if symbol == ',' { ' ' } else { symbol };
        let name: String = name
            .chars()
            .filter(|symbol| !symbol.is_control())
            .map(clean)
            .take(MAX_NAME)
            .collect();
        let name = match name.trim() {
            "" => "Style",
            name => name,
        };
        let mut output = name.to_owned();
        let mut count = 1;
        while !self.0.insert(output.to_lowercase()) {
            count += 1;
            output = format!("{name} {count}");
        }
        output
    }
}

/// Таблица стилей целиком.
pub fn write(manuscript: &Manuscript, slots: &Slots, names: &mut Names) -> Vec<u8> {
    let mut output = Vec::new();
    output.put_u16(20);
    for value in [slots.order.len() as u16, 10, 1, STANDARD_END, FIXED, 0] {
        output.put_u16(value);
    }
    // Шрифт документа для всех видов письма.
    output.put(&[0; 8]);
    let mut titles = Titles(HashSet::new());
    let mut numbers = HashSet::new();
    // Встроенные названия закреплены раньше остальных.
    let mut entries: Vec<Option<Entry>> = (0..slots.order.len())
        .map(|place| built_in(place as u16))
        .collect();
    for entry in entries.iter().flatten() {
        titles.add(&entry.name);
        numbers.insert(entry.number);
    }
    for (place, index) in slots.order.iter().enumerate() {
        let style = index.and_then(|index| manuscript.styles.get(index));
        let place = place as u16;
        let is_plain = place == PLAIN_CHARACTERS;
        if let Some(style) = style.filter(|_| !is_plain) {
            let known = standard::number(&style.name).filter(|own| match *own {
                0..=9 => *own == place,
                own => !numbers.contains(&own),
            });
            let number = match place {
                0 => 0,
                _ => known.unwrap_or(USER),
            };
            if number != USER {
                numbers.insert(number);
            }
            let name = match standard::name(number) {
                Some(name) => titles.add(name),
                None => titles.add(&style.name),
            };
            let mut own = entry(manuscript, slots, names, (place, style));
            own.number = number;
            own.name = name;
            entries[usize::from(place)] = Some(own);
        } else if place == 0 {
            // Без обычного стиля документ не открывается.
            let mut parts = [Prls::default(), Prls::default()];
            paragraph::look(&manuscript.paragraph, &mut parts[0]);
            parts[1] = look::text(&manuscript.text, names, slots);
            let [paragraph, text] = parts;
            entries[0] = Some(Entry {
                number: 0,
                kind: 1,
                base: NO_STYLE,
                next: 0,
                name: titles.add("Normal"),
                parts: vec![numbered(0, paragraph), text.0],
            });
        }
    }
    for entry in &entries {
        match entry {
            Some(entry) => entry.put(&mut output),
            None => output.put_u16(0),
        }
    }
    output
}

fn entry(
    manuscript: &Manuscript,
    slots: &Slots,
    names: &mut Names,
    (place, style): (u16, &Style),
) -> Entry {
    let base = slots.base(manuscript, style).filter(|_| place != 0);
    let is_paragraph = style.kind == StyleKind::Paragraph;
    let (mut own_text, mut own_paragraph) = (style.text.clone(), style.paragraph.clone());
    // Общих умолчаний в DOC нет: их несут стили без основы.
    if is_paragraph && base.is_none() {
        own_text = own_text.over(&manuscript.text);
        own_paragraph = own_paragraph.over(&manuscript.paragraph);
    }
    // Стиль не может ссылаться на стиль символов и на исправление.
    own_text = TextLook {
        style: None,
        revision: None,
        ..own_text
    };
    let text = look::text(&own_text, names, slots);
    let mut parts = Vec::new();
    if is_paragraph {
        indent(manuscript, &mut own_paragraph);
        let mut prls = Prls::default();
        paragraph::look(&own_paragraph, &mut prls);
        parts.push(numbered(place, prls));
    }
    parts.push(text.0);
    let usual = if is_paragraph {
        NO_STYLE
    } else {
        PLAIN_CHARACTERS
    };
    Entry {
        number: USER,
        kind: if is_paragraph { 1 } else { 2 },
        base: base.unwrap_or(usual),
        next: slots.of(style.kind, style.next.as_ref()).unwrap_or(place),
        name: String::new(),
        parts,
    }
}

/// Отступы уровня списка, который назначает стиль: свои отступы стиля
/// сильнее списка, поэтому они записываются прямо в стиль.
fn indent(manuscript: &Manuscript, look: &mut ParagraphLook) {
    let Some((list, level)) = look.list.filter(|(list, _)| *list != NO_LIST) else {
        return;
    };
    let list = manuscript.lists.get(list);
    if let Some(level) = list.and_then(|list| list.levels.get(usize::from(level))) {
        look.start = look.start.or(Some(level.start_indent));
        look.first = look.first.or(Some(level.first_indent));
    }
}
