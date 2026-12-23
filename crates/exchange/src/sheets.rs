//! Ячейки листа.

use ro_calc::{Cell, CellKey, Range, Value};
use ro_excerpt::{Align, Block, Cell as Box, Excerpt, Look, Paragraph, Piece, Table};
use ro_i18n::Language;
use ro_sheets::{
    CellFormat, EditError, HorizontalAlign, PastedCell, PastedLook, SheetsSession, Workbook,
};

/// Больше ячеек с оформлением другим программам не передаём: остаётся текст.
const MAX_CELLS: u64 = 200_000;

pub(crate) fn copy(session: &SheetsSession, language: Language) -> Option<Excerpt> {
    let (book, selection) = (session.model(), session.selection());
    let range = selection.range();
    let extent = book.book.sheet(selection.sheet)?.extent();
    let end = Cell::new(
        range.end.row.min(extent.row.max(range.start.row)),
        range.end.column.min(extent.column.max(range.start.column)),
    );
    let range = Range::new(range.start, end);
    if u64::from(range.rows()) * u64::from(range.columns()) > MAX_CELLS {
        return None;
    }
    let plain = CellFormat::default();
    let layout = book.layout(selection.sheet);
    let rows = (range.start.row..=range.end.row).map(|row| {
        let columns = range.start.column..=range.end.column;
        let cells = columns.filter_map(|column| {
            let cell = Cell::new(row, column);
            let key = CellKey::new(selection.sheet, cell);
            let area = layout.and_then(|layout| layout.merged_at(cell));
            let area = area.unwrap_or(Range::cell(cell));
            let area = area.intersection(&range)?;
            (area.start == cell).then(|| shown(book, key, area, &plain, language))
        });
        cells.collect()
    });
    let table = Table {
        rows: rows.collect(),
    };
    Some(Excerpt {
        blocks: vec![Block::Table(table)],
    })
}

fn shown(
    book: &Workbook,
    key: CellKey,
    area: Range,
    plain: &CellFormat,
    language: Language,
) -> Box {
    let format = book.format(key);
    let look = Look {
        bold: format.bold,
        italic: format.italic,
        underline: format.underline,
        strike: format.strike,
        size: (format.size != plain.size).then_some(format.size as f32),
        color: format.color,
        font: (format.font != plain.font).then(|| format.font.clone()),
        ..Look::default()
    };
    let is_number = matches!(book.book.value(key), Value::Number(_));
    let align = match format.horizontal {
        HorizontalAlign::General => is_number.then_some(Align::End),
        HorizontalAlign::Left => Some(Align::Start),
        HorizontalAlign::Center => Some(Align::Center),
        HorizontalAlign::Right => Some(Align::End),
    };
    let text = book.shown(key, language).text;
    let mut paragraph = Paragraph {
        align,
        ..Paragraph::default()
    };
    paragraph.push(&text, &look);
    Box {
        paragraphs: vec![paragraph],
        columns: area.columns(),
        rows: area.rows(),
        fill: format.fill,
        is_heading: false,
    }
}

/// Абзацы встают в первый столбец по одному в строку, таблицы — под ними.
pub(crate) fn paste(
    session: &mut SheetsSession,
    excerpt: &Excerpt,
    language: Language,
) -> Result<usize, EditError> {
    let (mut cells, mut merged) = (Vec::new(), Vec::new());
    let (mut top, mut pictures) = (0_u32, 0);
    for block in &excerpt.blocks {
        match block {
            Block::Paragraph(paragraph) => {
                pictures += count(paragraph);
                cells.push(entered(
                    top,
                    0,
                    std::slice::from_ref(paragraph),
                    None,
                    false,
                ));
                top = top.saturating_add(1);
            }
            Block::Table(table) => {
                let (placed, rows, _) = table.grid();
                for one in placed {
                    let (row, column) = (top.saturating_add(one.row as u32), one.column as u32);
                    let cell = one.cell;
                    pictures += cell.paragraphs.iter().map(count).sum::<usize>();
                    let (fill, bold) = (cell.fill, cell.is_heading);
                    cells.push(entered(row, column, &cell.paragraphs, fill, bold));
                    if cell.columns > 1 || cell.rows > 1 {
                        let below = (rows - one.row) as u32;
                        let end = Cell::new(
                            row.saturating_add(cell.rows.clamp(1, below) - 1),
                            column.saturating_add(cell.columns.max(1) - 1),
                        );
                        merged.push(Range::new(Cell::new(row, column), end));
                    }
                }
                top = top.saturating_add(rows as u32);
            }
        }
    }
    let model = session.model();
    let edit = model.paste_cells(session.selection(), &cells, &merged, language)?;
    session.commit(edit)?;
    Ok(pictures)
}

fn count(paragraph: &Paragraph) -> usize {
    let pieces = paragraph.pieces.iter();
    pieces
        .filter(|piece| matches!(piece, Piece::Picture(_)))
        .count()
}

/// У ячейки одно оформление, его задаёт первый участок текста.
fn entered(
    row: u32,
    column: u32,
    paragraphs: &[Paragraph],
    fill: Option<[u8; 3]>,
    is_bold: bool,
) -> PastedCell {
    let lines: Vec<String> = paragraphs.iter().map(Paragraph::text).collect();
    // Неразрывные пробелы мешают узнать число.
    let text = lines.join("\n").trim().replace('\u{A0}', " ");
    let mut pieces = paragraphs.iter().flat_map(|paragraph| &paragraph.pieces);
    let look = pieces.find_map(|piece| match piece {
        Piece::Text(text, look) if !text.trim().is_empty() => Some(look.clone()),
        _ => None,
    });
    let look = look.unwrap_or_default();
    let is_heading = paragraphs
        .iter()
        .any(|paragraph| matches!(paragraph.kind, ro_excerpt::Kind::Heading(_)));
    let align = paragraphs.first().and_then(|paragraph| paragraph.align);
    PastedCell {
        row,
        column,
        look: PastedLook {
            bold: look.bold || is_bold || is_heading,
            italic: look.italic,
            underline: look.underline,
            strike: look.strike,
            wrap: text.contains('\n'),
            font: look.font,
            size: look.size.map(f64::from),
            color: look.color,
            fill: fill.or(look.background),
            horizontal: align.map(|align| match align {
                Align::Start | Align::Justify => HorizontalAlign::Left,
                Align::Center => HorizontalAlign::Center,
                Align::End => HorizontalAlign::Right,
            }),
        },
        text,
    }
}
