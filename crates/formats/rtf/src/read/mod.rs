//! Чтение RTF.

mod characters;
mod destination;
mod flow;
mod lists;
mod paragraphs;
mod picture;
mod sections;
mod settle;
mod sheet;
mod state;
mod table;

use std::collections::HashMap;

use ro_codecs::charset::Charset;
use ro_i18n::Phrase;
use ro_manuscript::{Flow, Manuscript, PageSetup, RowPlan, Section, Tab};

use crate::token::{Token, Tokens};
use crate::{RtfError, is_rtf};
use state::{Dest, Group, State};

/// Глубже настоящие документы не бывают.
const MAX_GROUPS: usize = 2000;

struct Reader {
    manuscript: Manuscript,
    groups: Vec<Group>,
    state: State,
    sheet: sheet::Sheet,
    lists: lists::Lists,
    /// Тексты служебных групп, которые сейчас читаются.
    captures: Vec<String>,
    /// Основной текст и открытые внутри него сноски и колонтитулы.
    flows: Vec<Flow>,
    picture: picture::Shot,
    shape: Option<picture::Frame>,
    rows: [RowPlan; 2],
    /// Линия, которую описывают следующие слова.
    side: Option<table::Side>,
    tab: Tab,
    section: Section,
    page: PageSetup,
    has_section: bool,
    /// Номер, с которого начинается раздел.
    first_page: u32,
    /// Номера примечаний файла.
    remarks: HashMap<String, usize>,
    remark: ro_manuscript::Comment,
    remark_name: String,
    custom_name: String,
    /// Байты текста, которые ещё не прочитаны в кодировке шрифта.
    bytes: Vec<u8>,
    charset: Charset,
    /// Сколько знаков замены после `\u` пропустить.
    skip: usize,
    high: Option<u16>,
    is_starred: bool,
    notices: Vec<Phrase>,
}

/// Читает документ и сообщает, что из него не перенесено.
pub fn read(bytes: &[u8]) -> Result<(Manuscript, Vec<Phrase>), RtfError> {
    if !is_rtf(bytes) {
        return Err(RtfError::NotRtf);
    }
    let mut reader = Reader {
        manuscript: Manuscript::default(),
        groups: Vec::new(),
        state: State::default(),
        sheet: sheet::Sheet::default(),
        lists: lists::Lists::default(),
        captures: Vec::new(),
        flows: vec![Flow::default()],
        picture: picture::Shot::default(),
        shape: None,
        rows: Default::default(),
        side: None,
        tab: paragraphs::NO_TAB,
        section: Section::default(),
        page: PageSetup::LETTER,
        has_section: false,
        first_page: 1,
        remarks: HashMap::new(),
        remark: Default::default(),
        remark_name: String::new(),
        custom_name: String::new(),
        bytes: Vec::new(),
        charset: Charset::by_code_page(1252).unwrap_or_default(),
        skip: 0,
        high: None,
        is_starred: false,
        notices: Vec::new(),
    };
    for token in Tokens::new(bytes) {
        reader.token(token)?;
    }
    // Незакрытые скобки бывают у обрезанных файлов.
    while !reader.groups.is_empty() {
        reader.close();
    }
    Ok(reader.finish())
}

impl Reader {
    fn token(&mut self, token: Token) -> Result<(), RtfError> {
        match token {
            Token::Open => {
                self.flush();
                self.skip = 0;
                if self.groups.len() >= MAX_GROUPS {
                    return Err(RtfError::TooDeep);
                }
                self.groups.push(Group {
                    state: self.state.clone(),
                    closing: None,
                });
            }
            Token::Close => {
                self.flush();
                self.skip = 0;
                self.close();
            }
            Token::Text(text) => {
                let text = &text[self.skip.min(text.len())..];
                self.skip = 0;
                self.is_starred = false;
                match self.state.dest {
                    Dest::Skip | Dest::Quiet => {}
                    Dest::Picture => self.picture.digits(text),
                    _ => self.bytes.extend_from_slice(text),
                }
            }
            Token::Byte(byte) => {
                if self.skip > 0 {
                    self.skip -= 1;
                } else if self.state.dest == Dest::LevelText && byte < 32 {
                    self.flush();
                    self.text(char::from(byte).encode_utf8(&mut [0; 4]));
                } else if !matches!(self.state.dest, Dest::Skip | Dest::Quiet) {
                    self.bytes.push(byte);
                }
            }
            Token::Binary(data) => {
                if self.state.dest == Dest::Picture {
                    self.picture.data.extend_from_slice(data);
                }
            }
            Token::Symbol(symbol) => self.symbol(symbol),
            Token::Word(word, value) => {
                self.flush();
                let is_starred = std::mem::take(&mut self.is_starred);
                if self.state.dest == Dest::Skip {
                    return Ok(());
                }
                if self.destination(word, value) {
                    return Ok(());
                }
                match is_starred {
                    // Незнакомая служебная группа пропускается целиком.
                    true => self.state.dest = Dest::Skip,
                    false => self.word(word, value),
                }
            }
        }
        Ok(())
    }

    fn symbol(&mut self, symbol: u8) {
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        if symbol == b'*' {
            self.flush();
            self.is_starred = true;
            return;
        }
        if self.state.dest == Dest::Skip {
            return;
        }
        match symbol {
            b'\\' | b'{' | b'}' => self.bytes.push(symbol),
            other => {
                self.flush();
                let text = match other {
                    b'~' => "\u{A0}",
                    b'-' => "\u{AD}",
                    b'_' => "\u{2011}",
                    b'\t' => "\t",
                    _ => return,
                };
                self.text(text);
            }
        }
    }

    /// Слово вне начала служебной группы.
    fn word(&mut self, word: &str, value: Option<i32>) {
        if word == "u" {
            self.unicode(value.unwrap_or_default());
            return;
        }
        if word == "uc" {
            self.state.skip = usize::try_from(value.unwrap_or(1)).unwrap_or(1);
            return;
        }
        let is_known = self.sheet_word(word, value)
            || self.list_word(word, value)
            || self.picture_word(word, value)
            || self.table_word(word, value)
            || self.character(word, value)
            || self.paragraph_word(word, value)
            || self.section_word(word, value);
        if !is_known {
            self.special(word);
        }
    }

    /// Знаки и переходы, у которых есть своё слово.
    fn special(&mut self, word: &str) {
        let text = match word {
            "tab" => "\t",
            "emdash" => "—",
            "endash" => "–",
            "lquote" => "‘",
            "rquote" => "’",
            "ldblquote" => "“",
            "rdblquote" => "”",
            "bullet" => "•",
            "emspace" => "\u{2003}",
            "enspace" => "\u{2002}",
            "qmspace" => "\u{2005}",
            "zwj" => "\u{200D}",
            "zwnj" => "\u{200C}",
            "zwbo" => "\u{200B}",
            "zwnbo" => "\u{2060}",
            "ltrmark" => "\u{200E}",
            "rtlmark" => "\u{200F}",
            _ => return self.movement(word),
        };
        self.text(text);
    }

    /// Знак Юникода: число шестнадцатибитное и может быть отрицательным.
    fn unicode(&mut self, value: i32) {
        self.skip = self.state.skip;
        let unit = value as u16;
        let units = match (self.high.take(), unit) {
            (_, 0xD800..=0xDBFF) => {
                self.high = Some(unit);
                return;
            }
            (Some(high), 0xDC00..=0xDFFF) => String::from_utf16_lossy(&[high, unit]),
            _ => String::from_utf16_lossy(&[unit]),
        };
        self.text(&units);
    }

    /// Дочитывает накопленные байты в кодировке текущего шрифта.
    fn flush(&mut self) {
        if self.bytes.is_empty() {
            return;
        }
        let bytes = std::mem::take(&mut self.bytes);
        let font = self.state.font.and_then(|font| self.sheet.fonts.get(&font));
        let text = match font {
            // Знаки символьных шрифтов лежат в отдельной области Юникода.
            Some(font) if font.is_symbol && self.state.dest == Dest::Body => bytes
                .iter()
                .filter(|byte| **byte >= 32)
                .filter_map(|byte| char::from_u32(0xF000 + u32::from(*byte)))
                .collect(),
            _ => {
                let charset = font.and_then(|font| font.charset).unwrap_or(self.charset);
                charset.decode(&bytes).0.into_owned()
            }
        };
        self.text(&text);
    }

    fn text(&mut self, text: &str) {
        match self.state.dest {
            Dest::Skip | Dest::Quiet | Dest::Picture => {}
            Dest::Body => {
                let look = self.state.text.clone();
                self.flow().line.text(text, &look);
            }
            Dest::Code => self.flow().line.code(text),
            Dest::Fonts | Dest::Colors | Dest::Authors => self.entries(text),
            Dest::Capture | Dest::LevelText => {
                if let Some(capture) = self.captures.last_mut() {
                    capture.push_str(text);
                }
            }
        }
    }

    fn notice(&mut self, notice: Phrase) {
        if !self.notices.contains(&notice) {
            self.notices.push(notice);
        }
    }
}
