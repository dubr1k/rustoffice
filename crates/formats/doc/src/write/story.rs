//! Абзацы и таблицы любой части документа.

use ro_codecs::bytes::Put;
use ro_manuscript::{Block, Paragraph, TextLook};

use super::prls::Prls;
use super::{Writer, look, paragraph};

const CELL: u16 = 0x07;
const SECTION: u16 = 0x0C;
const PARAGRAPH: u16 = 0x0D;
/// Правки длиннее не помещаются на страницу и уходят в поток данных.
const MAX_NEAR: usize = 480;

/// Чем кончается последний абзац перечня.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Paragraph,
    Section,
    Cell,
}

/// Перечисляет таблицу, в которой стоит абзац.
fn inside(depth: u8, output: &mut Prls) {
    if depth > 0 {
        output.byte(0x2416, 1);
        output.long(0x6649, u32::from(depth));
    }
}

impl Writer<'_> {
    /// Записывает блоки. Абзац в конце есть всегда: на нём стоит нужный знак.
    pub fn blocks(&mut self, blocks: &[Block], depth: u8, last: Mark) {
        for (index, block) in blocks.iter().enumerate() {
            match block {
                Block::Paragraph(own) => {
                    let is_last = index + 1 == blocks.len();
                    let mark = if is_last { last } else { Mark::Paragraph };
                    self.paragraph(own, depth, mark);
                }
                Block::Table(table) => self.table(table, depth.saturating_add(1)),
            }
        }
        if !matches!(blocks.last(), Some(Block::Paragraph(_))) {
            self.paragraph(&Paragraph::default(), depth, last);
        }
    }

    fn paragraph(&mut self, own: &Paragraph, depth: u8, mark: Mark) {
        self.lead();
        self.pieces(&own.pieces);
        let mut prls = Prls::default();
        inside(depth, &mut prls);
        if mark == Mark::Cell && depth > 1 {
            prls.byte(0x244B, 1);
        }
        paragraph::look(&own.look, &mut prls);
        let style = own.style.as_deref().and_then(|id| self.slots.paragraph(id));
        let unit = match mark {
            Mark::Section => SECTION,
            Mark::Cell if depth == 1 => CELL,
            _ => PARAGRAPH,
        };
        let look = TextLook {
            revision: None,
            ..own.mark.clone()
        };
        self.end(unit, &look, style.unwrap_or(0), prls);
    }

    /// Конец строки таблицы с её описанием.
    pub fn end_row(&mut self, depth: u8, row: Prls) {
        let mut prls = Prls::default();
        inside(depth, &mut prls);
        prls.byte(if depth > 1 { 0x244C } else { 0x2417 }, 1);
        prls.0.put(&row.0);
        let unit = if depth > 1 { PARAGRAPH } else { CELL };
        self.end(unit, &TextLook::default(), 0, prls);
    }

    /// Пустой абзац, который отделяет части документа.
    pub fn guard(&mut self) {
        self.end(PARAGRAPH, &TextLook::default(), 0, Prls::default());
    }

    fn end(&mut self, unit: u16, look: &TextLook, style: u16, prls: Prls) {
        let look = look::text(look, &mut self.names, &self.slots);
        let mut data = style.to_le_bytes().to_vec();
        if prls.0.len() + data.len() > MAX_NEAR {
            let place = self.data.len() as u32;
            let mut far = Prls::default();
            far.word(0x4600, style);
            far.0.put(&prls.0);
            self.data.put_u16(far.0.len() as u16);
            self.data.put(&far.0);
            let mut near = Prls::default();
            near.long(0x6646, place);
            data = vec![0, 0];
            data.put(&near.0);
        } else {
            data.put(&prls.0);
        }
        self.text.end(unit, &look.0, data);
    }
}
