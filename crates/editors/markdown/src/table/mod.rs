//! Таблицы верхнего уровня. Разборщик определяет границы, исходник — отступы
//! и разделители. Вложенная и неполная разметка остаётся для ручной правки.
mod create;
mod edit;
pub use create::insert_table;

use crate::{Block, BlockKind, EditError, Source, Syntax, preview::options};
use pulldown_cmark::{Event, Parser, Tag};
use ro_i18n::Phrase;
use std::ops::Range;

pub use edit::GfmEdit;

const MAX_BYTES: usize = 512 * 1024;
const MAX_CELLS: usize = 32768;

pub struct GfmTable<'a> {
    text: &'a str,
    range: Range<usize>,
    rows: Vec<Row>,
    width: usize,
}

struct Row {
    range: Range<usize>,
    cells: Vec<Range<usize>>,
}

fn invalid() -> EditError {
    EditError::InvalidText(Phrase::new(
        "Нужна прямоугольная таблица GFM верхнего уровня до 512 КиБ и 32 768 ячеек. Проверьте разделители и экранирование.",
        "Expected a rectangular top-level GFM table up to 512 KiB and 32,768 cells. Check delimiters and escapes.",
    ))
}

fn missing() -> EditError {
    EditError::NotFound(Phrase::new(
        "таблица GFM, строка или столбец",
        "GFM table, row or column",
    ))
}

fn checked(n: usize, max: usize) -> Result<usize, EditError> {
    n.checked_sub(1).filter(|i| *i < max).ok_or_else(missing)
}

impl<'a> GfmTable<'a> {
    /// Номер физической строки заголовка с единицы.
    pub fn find(source: &'a Source, header: usize) -> Result<Self, EditError> {
        if source.syntax() != Syntax::Markdown {
            return Err(missing());
        }
        let line = source.line_range(header).ok_or_else(missing)?;
        let text = source.text();
        let mut depth = 0usize;
        for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
            if range.start > line.end {
                break;
            }
            match event {
                Event::Start(Tag::Table(cols)) if depth == 0 && range.start >= line.start => {
                    return Self::parse(text, range, cols.len());
                }
                Event::Start(_) => depth += 1,
                Event::End(_) => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        Err(missing())
    }

    /// Окно передаёт блок верхнего уровня из уже готового дерева той же ревизии.
    pub fn from_block(text: &'a str, block: &Block) -> Result<Self, EditError> {
        let BlockKind::Table(cols) = &block.kind else {
            return Err(missing());
        };
        let table = Self::parse(text, block.range.clone(), cols.len())?;
        if block.children.len() != table.rows.len() - 1 {
            return Err(invalid());
        }
        Ok(table)
    }

    fn parse(text: &'a str, range: Range<usize>, width: usize) -> Result<Self, EditError> {
        if width == 0 || width > MAX_CELLS || range.len() > MAX_BYTES {
            return Err(invalid());
        }
        let raw = text.get(range.clone()).ok_or_else(invalid)?;
        let mut rows = Vec::new();
        let mut at = range.start;
        for line in raw.split_inclusive('\n') {
            if (rows.len() + 1) * width > MAX_CELLS {
                return Err(invalid());
            }
            let content = line.trim_end_matches(['\r', '\n']);
            let offset = if at == 0 && content.starts_with('\u{feff}') {
                3
            } else {
                0
            };
            let start = at + offset;
            let end = at + content.len();
            let cells = split(&text[start..end], start, width)?;
            rows.push(Row {
                range: start..end,
                cells,
            });
            at += line.len();
        }
        if rows.len() < 2 {
            return Err(invalid());
        }
        Ok(Self {
            text,
            range,
            rows,
            width,
        })
    }

    fn row(&self, n: usize) -> Result<usize, EditError> {
        let index = checked(n, self.rows.len() - 1)?;
        Ok(if index == 0 { 0 } else { index + 1 })
    }

    fn inner(&self, row: usize, col: usize) -> Range<usize> {
        let range = &self.rows[row].cells[col];
        let raw = &self.text[range.clone()];
        let body = raw.trim_start_matches([' ', '\t']);
        let start = range.end - body.len();
        if body.is_empty() {
            let center = range.start + range.len().div_ceil(2);
            return center..center;
        }
        start..start + body.trim_end_matches([' ', '\t']).len()
    }

    pub fn cell(&self, row: usize, column: usize) -> Result<&'a str, EditError> {
        Ok(&self.text[self.inner(self.row(row)?, checked(column, self.width)?)])
    }
}

/// Пары обратных косых черт оставляют разделитель активным, в том числе в коде.
fn split(line: &str, at: usize, width: usize) -> Result<Vec<Range<usize>>, EditError> {
    let mut cells = Vec::with_capacity(width);
    let mut from = 0;
    let mut escaped = false;
    for (pos, b) in line.bytes().enumerate() {
        if b == b'|' && !escaped {
            if from != 0 || !line[..pos].trim_matches([' ', '\t']).is_empty() {
                cells.push(at + from..at + pos);
                if cells.len() > width {
                    return Err(invalid());
                }
            }
            from = pos + 1;
        }
        escaped = b == b'\\' && !escaped;
    }
    if from == 0 || !line[from..].trim_matches([' ', '\t']).is_empty() {
        cells.push(at + from..at + line.len());
    }
    if cells.len() != width {
        return Err(invalid());
    }
    Ok(cells)
}
