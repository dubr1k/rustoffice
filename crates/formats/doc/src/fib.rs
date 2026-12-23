//! Оглавление файла: длины частей текста и места таблиц.

use ro_codecs::bytes::Bytes;

use crate::DocError;

pub const WORD: u16 = 0xA5EC;
/// Версия записей Word 97.
pub const WORD_97: u16 = 0x00C1;

/// Номера таблиц в оглавлении.
pub mod place {
    pub const STYLES: usize = 1;
    pub const FOOTNOTE_MARKS: usize = 2;
    pub const FOOTNOTES: usize = 3;
    pub const COMMENT_MARKS: usize = 4;
    pub const COMMENTS: usize = 5;
    pub const SECTIONS: usize = 6;
    pub const HEADERS: usize = 11;
    pub const CHARACTER_BINS: usize = 12;
    pub const PARAGRAPH_BINS: usize = 13;
    pub const FONTS: usize = 15;
    pub const FIELDS: usize = 16;
    pub const HEADER_FIELDS: usize = 17;
    pub const FOOTNOTE_FIELDS: usize = 18;
    pub const COMMENT_FIELDS: usize = 19;
    pub const BOOKMARK_NAMES: usize = 21;
    pub const BOOKMARK_STARTS: usize = 22;
    pub const BOOKMARK_ENDS: usize = 23;
    pub const SETTINGS: usize = 31;
    pub const LABELS: usize = 32;
    pub const PIECES: usize = 33;
    pub const COMMENT_AUTHORS: usize = 36;
    pub const COMMENT_NAMES: usize = 37;
    pub const SHAPES: usize = 40;
    pub const HEADER_SHAPES: usize = 41;
    pub const COMMENT_STARTS: usize = 42;
    pub const COMMENT_ENDS: usize = 43;
    pub const ENDNOTE_MARKS: usize = 46;
    pub const ENDNOTES: usize = 47;
    pub const ENDNOTE_FIELDS: usize = 48;
    pub const DRAWINGS: usize = 50;
    pub const REVIEWERS: usize = 51;
    pub const BOXES: usize = 56;
    pub const HEADER_BOXES: usize = 58;
    pub const LISTS: usize = 73;
    pub const LIST_CHANGES: usize = 74;
    /// Письма рецензентов, есть с Word 2000.
    pub const THREADS: usize = 94;
    /// Есть с Word 2002.
    pub const COMMENT_DATES: usize = 112;
}

/// Часть текста документа. Они лежат в файле одна за другой.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Main,
    Footnotes,
    Headers,
    Comments,
    Endnotes,
    Boxes,
    HeaderBoxes,
}

#[derive(Debug, Clone, Default)]
pub struct Fib {
    flags: u16,
    /// Проверка пароля или размер описания шифра.
    pub key: u32,
    counts: [u32; 7],
    places: Vec<(u32, u32)>,
}

impl Fib {
    pub fn read(stream: &[u8]) -> Result<Self, DocError> {
        let mut input = Bytes::new(stream);
        let (word, version) = input.u16().zip(input.u16()).ok_or(DocError::Damaged)?;
        // У Word 6 и 95 другой номер в начале потока.
        if matches!(word, 0xA5DB | 0xA5DC | 0xA59C | 0xA699) {
            return Err(DocError::Old);
        }
        if word != WORD {
            return Err(DocError::Damaged);
        }
        if version < WORD_97 {
            return Err(DocError::Old);
        }
        Self::rest(input).ok_or(DocError::Damaged)
    }

    fn rest(mut input: Bytes) -> Option<Self> {
        input.skip(6)?;
        let flags = input.u16()?;
        input.skip(2)?;
        let key = input.u32()?;
        input.skip(14)?;
        let words = usize::from(input.u16()?);
        input.skip(words * 2)?;
        let numbers = usize::from(input.u16()?);
        let mut own = Bytes::new(input.take(numbers * 4)?);
        own.skip(12)?;
        let mut count = || own.u32().map(|count| count.min(i32::MAX as u32));
        let (main, footnotes, headers) = (count()?, count()?, count()?);
        count()?;
        let (comments, endnotes, boxes, header_boxes) = (count()?, count()?, count()?, count()?);
        let mut places = Vec::new();
        for _ in 0..input.u16()? {
            // Файл может оборваться на необязательных таблицах.
            let Some(place) = input.u32().zip(input.u32()) else {
                break;
            };
            places.push(place);
        }
        Some(Self {
            flags,
            key,
            counts: [
                main,
                footnotes,
                headers,
                comments,
                endnotes,
                boxes,
                header_boxes,
            ],
            places,
        })
    }

    pub fn is_encrypted(&self) -> bool {
        self.flags & 0x0100 != 0
    }

    pub fn is_masked(&self) -> bool {
        self.flags & 0x8000 != 0
    }

    /// Поток, где лежат таблицы.
    pub fn table_name(&self) -> &'static str {
        if self.flags & 0x0200 != 0 {
            "1Table"
        } else {
            "0Table"
        }
    }

    /// Номера знаков части: начало и конец.
    pub fn part(&self, part: Part) -> (u32, u32) {
        let index = part as usize;
        let start = self.counts[..index]
            .iter()
            .fold(0_u32, |sum, count| sum.saturating_add(*count));
        (start, start.saturating_add(self.counts[index]))
    }

    /// Таблица из потока таблиц. У отсутствующей данных нет.
    pub fn slice<'a>(&self, table: &'a [u8], index: usize) -> &'a [u8] {
        let (start, size) = self.places.get(index).copied().unwrap_or_default();
        let rest = table.get(start as usize..).unwrap_or_default();
        &rest[..rest.len().min(size as usize)]
    }

    /// Данные таблицы и всё, что стоит за ней: так записаны уровни списков.
    pub fn open_slice<'a>(&self, table: &'a [u8], index: usize) -> &'a [u8] {
        match self.places.get(index) {
            Some((start, size)) if *size > 0 => table.get(*start as usize..).unwrap_or_default(),
            _ => &[],
        }
    }
}
