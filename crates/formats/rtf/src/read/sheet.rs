//! Таблицы шрифтов, цветов, рецензентов и стилей.

use std::collections::{BTreeMap, HashMap, HashSet};

use ro_codecs::charset::Charset;
use ro_manuscript::{Style, StyleKind};

use super::Reader;
use super::state::{Closing, Dest, State};

#[derive(Debug, Clone, Default)]
pub(super) struct Font {
    pub name: String,
    pub charset: Option<Charset>,
    pub is_symbol: bool,
}

/// Стиль, у которого ещё не известны имена основы и продолжения.
pub(super) struct RawStyle {
    pub style: Style,
    pub parent: Option<i32>,
    pub next: Option<i32>,
    /// Номер списка: таблица списков стоит в файле позже стилей.
    pub list: Option<i32>,
}

#[derive(Default)]
pub(super) struct Sheet {
    pub fonts: HashMap<i32, Font>,
    pub colors: Vec<Option<[u8; 3]>>,
    pub authors: Vec<String>,
    /// Абзацы и символы нумеруются отдельно.
    pub styles: BTreeMap<(bool, i32), RawStyle>,
    pub default_font: Option<i32>,
    pub created: [i32; 5],
    /// Запись, которая сейчас читается.
    entry: String,
    color: [Option<u8>; 3],
    is_character: bool,
    parent: Option<i32>,
    next: Option<i32>,
    pub list: Option<i32>,
}

impl Sheet {
    pub fn color(&self, index: Option<i32>) -> Option<[u8; 3]> {
        let index = usize::try_from(index?).ok()?;
        self.colors.get(index).copied().flatten()
    }
}

impl Reader {
    /// Текст таблиц, где записи кончаются точкой с запятой.
    pub(super) fn entries(&mut self, text: &str) {
        for (index, part) in text.split(';').enumerate() {
            if index > 0 {
                self.entry();
            }
            self.sheet.entry.push_str(part);
        }
    }

    fn entry(&mut self) {
        let text = std::mem::take(&mut self.sheet.entry);
        let text = text.trim();
        match self.state.dest {
            Dest::Fonts => {
                let number = self.state.font.unwrap_or_default();
                self.sheet.fonts.entry(number).or_default().name = text.to_owned();
            }
            Dest::Colors => {
                let parts = std::mem::take(&mut self.sheet.color);
                let is_set = parts.iter().any(Option::is_some);
                let color = is_set.then(|| parts.map(Option::unwrap_or_default));
                self.sheet.colors.push(color);
            }
            Dest::Authors => self.sheet.authors.push(text.to_owned()),
            _ => {}
        }
    }

    /// Начало стиля внутри таблицы стилей: `\s1`, `\*\cs10`, `\ts11`.
    pub(super) fn style_group(&mut self, word: &str, value: Option<i32>) -> bool {
        if !self.state.is_sheet || self.state.dest != Dest::Quiet {
            return false;
        }
        match word {
            "ts" | "tsrowd" | "ds" => self.state.dest = Dest::Skip,
            "s" | "cs" => {
                self.open_style(word == "cs");
                self.state.style = value;
            }
            _ => {
                // У основного стиля номера нет, группа сразу описывает вид.
                let is_style = self.groups.len() >= 3;
                if is_style {
                    self.open_style(false);
                }
                return false;
            }
        }
        true
    }

    fn open_style(&mut self, is_character: bool) {
        self.capture(Closing::Style);
        self.sheet.is_character = is_character;
        self.sheet.parent = None;
        self.sheet.next = None;
        self.sheet.list = None;
        self.state.text = self.plain();
        self.state.look = Default::default();
        self.state.style = None;
    }

    pub(super) fn finish_style(&mut self, inner: &State, text: &str) {
        let name = text.trim_end_matches(';').trim();
        // После запятой идут другие имена того же стиля.
        let name = name.split(',').next().unwrap_or_default().to_owned();
        let number = inner.style.unwrap_or_default();
        let is_character = self.sheet.is_character;
        let mut text = inner.text.clone();
        text.style = None;
        let style = Style {
            id: self.style_id(&name, is_character, number),
            name,
            kind: match is_character {
                true => StyleKind::Character,
                false => StyleKind::Paragraph,
            },
            text,
            paragraph: match is_character {
                true => Default::default(),
                false => inner.look.clone(),
            },
            is_default: number == 0 && !is_character,
            ..Style::default()
        };
        let raw = RawStyle {
            style,
            parent: self.sheet.parent,
            next: self.sheet.next,
            list: self.sheet.list,
        };
        self.sheet.styles.insert((is_character, number), raw);
    }

    /// Имя стиля внутри документа. Встроенные получают имена Word.
    fn style_id(&self, name: &str, is_character: bool, number: i32) -> String {
        let taken: HashSet<&str> = self
            .sheet
            .styles
            .values()
            .map(|raw| raw.style.id.as_str())
            .collect();
        let mut id = String::new();
        for word in name.split_whitespace() {
            let mut letters = word.chars().filter(char::is_ascii_alphanumeric);
            id.extend(letters.next().map(|first| first.to_ascii_uppercase()));
            id.extend(letters);
        }
        let is_plain = name.is_ascii() && !id.is_empty();
        match is_plain && !taken.contains(id.as_str()) {
            true => id,
            false if is_character => format!("rtfc{number}"),
            false => format!("rtf{number}"),
        }
    }

    pub(super) fn sheet_word(&mut self, word: &str, value: Option<i32>) -> bool {
        let number = value.unwrap_or_default();
        let part = || u8::try_from(number.clamp(0, 255)).unwrap_or_default();
        match word {
            "red" => self.sheet.color[0] = Some(part()),
            "green" => self.sheet.color[1] = Some(part()),
            "blue" => self.sheet.color[2] = Some(part()),
            "f" if self.state.dest == Dest::Fonts => self.state.font = value,
            "fcharset" => {
                let page = match number {
                    0 => 1252,
                    77 => 10_000,
                    128 => 932,
                    129 => 949,
                    134 => 936,
                    136 => 950,
                    161 => 1253,
                    162 => 1254,
                    163 => 1258,
                    177 => 1255,
                    178 => 1256,
                    186 => 1257,
                    204 => 1251,
                    222 => 874,
                    238 => 1250,
                    _ => 0,
                };
                // Русские программы часто пишут западный набор в файле с
                // русской кодовой страницей. Тогда верна страница файла.
                let own = Charset::by_code_page(page).filter(|_| page != 1252);
                let font = self.font_entry();
                font.charset = own;
                font.is_symbol = number == 2;
            }
            "cpg" => {
                let own = Charset::by_code_page(number.unsigned_abs());
                self.font_entry().charset = own;
            }
            "deff" => self.sheet.default_font = value,
            "ansicpg" => {
                if let Some(own) = Charset::by_code_page(number.unsigned_abs()) {
                    self.charset = own;
                }
            }
            "mac" | "pc" | "pca" => {
                let page = if word == "mac" { 10_000 } else { 866 };
                self.charset = Charset::by_code_page(page).unwrap_or_default();
            }
            "sbasedon" => self.sheet.parent = value.filter(|number| *number != 222),
            "snext" => self.sheet.next = value,
            "yr" => self.sheet.created[0] = number.clamp(0, 9999),
            "mo" => self.sheet.created[1] = number.clamp(1, 12),
            "dy" => self.sheet.created[2] = number.clamp(1, 31),
            "hr" => self.sheet.created[3] = number.clamp(0, 23),
            "min" => self.sheet.created[4] = number.clamp(0, 59),
            _ => return false,
        }
        true
    }

    fn font_entry(&mut self) -> &mut Font {
        let number = self.state.font.unwrap_or_default();
        self.sheet.fonts.entry(number).or_default()
    }
}
