//! Таблицы DOCX, их строки и столбцы. Адрес — `t1`, `t1/r2`, `t1/r2:r4`,
//! `t1/c3`, `t1/r2c3`.

use std::collections::HashSet;
use std::ops::Range;

use ro_i18n::{Language, Phrase, tr};
use ro_writer::{Axis, CellArea, CellPlace, Document, ParagraphId, Place, Position, Selection};
use serde_json::Value;

use super::message;
use crate::edit::BORDER_SIDES as SIDES;
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit};

/// Адрес, ряд ячеек и признак вставки.
fn request(edit: &Edit) -> Option<(&str, Axis, bool)> {
    match edit {
        Edit::InsertRows { at } => Some((at, Axis::Rows, true)),
        Edit::DeleteRows { at } => Some((at, Axis::Rows, false)),
        Edit::InsertColumns { at } => Some((at, Axis::Columns, true)),
        Edit::DeleteColumns { at } => Some((at, Axis::Columns, false)),
        _ => None,
    }
}

/// Номер таблицы, первой строки или столбца с нуля и их число.
fn parse(at: &str, axis: Axis) -> Option<(usize, u32, u32)> {
    let (table, lines) = at.trim().split_once('/')?;
    let table = table.strip_prefix('t')?.parse::<usize>().ok()?;
    let letter = match axis {
        Axis::Rows => 'r',
        Axis::Columns => 'c',
    };
    let number = |text: &str| {
        let number = text.strip_prefix(letter)?.parse::<u32>().ok()?;
        number.checked_sub(1)
    };
    let (first, last) = lines.split_once(':').unwrap_or((lines, lines));
    let (first, last) = (number(first)?, number(last)?);
    let count = last.checked_sub(first)?.checked_add(1)?;
    Some((table.checked_sub(1)?, first, count))
}

/// Номер таблицы и место ячейки с нуля по адресу `t1/r2c3`.
fn parse_cell(at: &str) -> Option<(usize, CellPlace)> {
    let (table, cell) = at.trim().split_once('/')?;
    let (row, column) = cell.strip_prefix('r')?.split_once('c')?;
    let index = |text: &str| text.parse::<u32>().ok()?.checked_sub(1);
    Some((number(table)?, (index(row)?, index(column)?)))
}

fn known_cell(document: &Document, at: &str) -> Result<(usize, CellPlace), CommandError> {
    let found = parse_cell(at).filter(|(table, (row, column))| {
        let table = document.tables.get(*table);
        table.is_some_and(|table| *row < table.rows && *column < table.columns)
    });
    found.ok_or_else(|| CommandError::unknown_address(at))
}

/// Номер таблицы с нуля по адресу `t1`.
pub(super) fn number(at: &str) -> Option<usize> {
    at.trim()
        .strip_prefix('t')?
        .parse::<usize>()
        .ok()?
        .checked_sub(1)
}

/// Таблица со значениями после абзаца.
pub(super) fn add(
    scratch: &mut Scratch<Document>,
    after: ParagraphId,
    values: &[Vec<Value>],
    has_place: bool,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    if has_place {
        return Err(CommandError::invalid(&Phrase::new(
            "rect задаёт место только на слайде",
            "rect sets the place only on a slide",
        )));
    }
    let document = scratch.model();
    let columns = values.iter().map(Vec::len).max().unwrap_or(0);
    let text = |line: &Vec<Value>| -> Vec<String> {
        let cells = line.iter().map(|value| super::cell_text(value, language));
        cells.collect()
    };
    let texts: Vec<_> = values.iter().map(text).collect();
    let selection = Selection::caret(Position::new(after, 0));
    let size = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
    let edit = document.insert_table(&selection, size(values.len()), size(columns), &texts);
    let edit = edit.map_err(|error| message(&error))?;
    let known: HashSet<ParagraphId> = document.paragraphs().iter().map(|p| p.id).collect();
    scratch.commit(edit)?;
    let added = scratch.model().paragraphs().iter();
    let mut added = added.filter(|p| !known.contains(&p.id)).peekable();
    let table = |place: Place| match place {
        Place::Cell { table, .. } => Some(table),
        Place::Body => None,
    };
    // Пустой абзац под таблицей в перечень не входит.
    let own = added.peek().and_then(|first| table(first.place));
    Ok(added
        .filter(|p| table(p.place) == own)
        .map(|paragraph| Change {
            at: paragraph.id.to_string(),
            after: paragraph.current_text(),
            ..Change::default()
        })
        .collect())
}

/// Удаляет таблицу целиком. Её текст виден в перечне до применения.
pub(super) fn remove(
    scratch: &mut Scratch<Document>,
    at: &str,
) -> Result<Vec<Change>, CommandError> {
    let document = scratch.model();
    let number = number(at).filter(|number| *number < document.tables.len());
    let number = number.ok_or_else(|| CommandError::unknown_address(at))?;
    let edit = document.remove_table(number);
    let edit = edit.map_err(|error| message(&error))?;
    let mut before = String::new();
    let mut last = None;
    for paragraph in document.paragraphs() {
        let Place::Cell { table, row, column } = paragraph.place else {
            continue;
        };
        if table as usize != number {
            continue;
        }
        before.push_str(match last {
            None => "",
            Some((known, cell)) if known == row && cell != column => " | ",
            Some(_) => "\n",
        });
        last = Some((row, column));
        before.push_str(&paragraph.current_text());
    }
    scratch.commit(edit)?;
    Ok(vec![Change {
        at: at.trim().to_owned(),
        before,
        ..Change::default()
    }])
}

/// Абзацы таблицы, которую меняет правка. Правка структуры затрагивает её всю.
pub(super) fn paragraphs(document: &Document, edit: &Edit) -> Option<Range<usize>> {
    let number = match edit {
        Edit::AlignTableCells { at, .. } => number(at).or_else(|| parse_cell(at).map(|p| p.0))?,
        Edit::Delete { at } | Edit::SetTableBorders { at, .. } | Edit::SetHeaderRows { at, .. } => {
            number(at)?
        }
        Edit::MergeCells { at, .. } | Edit::SplitCell { at } => parse_cell(at)?.0,
        _ => {
            let (at, axis, _) = request(edit)?;
            parse(at, axis)?.0
        }
    };
    let is_inside =
        |place: Place| matches!(place, Place::Cell { table, .. } if table as usize == number);
    let mut inside = document
        .paragraphs()
        .iter()
        .enumerate()
        .filter(|(_, paragraph)| is_inside(paragraph.place))
        .map(|(index, _)| index);
    let first = inside.next()?;
    Some(first..inside.next_back().unwrap_or(first) + 1)
}

fn hex(style: ro_writer::BorderStyle) -> String {
    style
        .color
        .map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}"))
        .unwrap_or_else(|| "auto".to_owned())
}

pub(super) fn styles(table: &ro_writer::Table) -> Value {
    Value::Object(
        SIDES
            .into_iter()
            .zip(table.border_styles)
            .map(|(name, style)| {
                let data = if style.protected {
                    serde_json::json!({"protected":true})
                } else {
                    serde_json::json!({"color":hex(style),"width_pt":f64::from(style.eighths)/8.0})
                };
                (name.to_owned(), data)
            })
            .collect(),
    )
}

/// Показывает смену оформления один раз для таблицы, без копирования текста ячеек.
pub(super) fn borders(
    scratch: &mut Scratch<Document>,
    at: &str,
    visible: bool,
    side: Option<&str>,
    color: Option<&str>,
    width_pt: Option<f64>,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let document = scratch.model();
    let number = number(at)
        .filter(|n| *n < document.tables.len())
        .ok_or_else(|| CommandError::unknown_address(at))?;
    let key = side
        .map(|s| {
            SIDES
                .into_iter()
                .zip(ro_writer::BorderSide::ALL)
                .find_map(|(name, key)| (s == name).then_some(key))
                .ok_or_else(|| {
                    CommandError::invalid(&Phrase::new(
                        "Неизвестная сторона таблицы",
                        "Unknown table border side",
                    ))
                })
        })
        .transpose()?;
    let styling = color.is_some() || width_pt.is_some();
    let edit = if styling {
        let side = key.filter(|_| visible).ok_or_else(|| {
            CommandError::invalid(&Phrase::new(
                "Для оформления укажите сторону и visible=true",
                "Styling requires side and visible=true",
            ))
        })?;
        let width = width_pt
            .map(|pt| {
                let value = pt * 8.0;
                if (2.0..=96.0).contains(&value) && value.fract() == 0.0 {
                    Ok(value as u8)
                } else {
                    Err(CommandError::invalid(&Phrase::new(
                        "Толщина от 0,25 до 12 пт с шагом 0,125",
                        "Width from 0.25 to 12 pt in 0.125 steps",
                    )))
                }
            })
            .transpose()?;
        document.style_border(
            number,
            side,
            color.map(crate::formatting::parse_color).transpose()?,
            width,
        )
    } else {
        document.set_border(number, key, visible)
    }
    .map_err(|e| message(&e))?;
    if edit.operations.is_empty() {
        return Ok(Vec::new());
    }
    let label = |value| match value {
        Some(true) => language.pick("Все границы", "All borders"),
        Some(false) => language.pick("Нет границ", "No borders"),
        None => language.pick("По стилю таблицы", "From table style"),
    };
    let label_for = |borders: ro_writer::TableBorders| match borders {
        ro_writer::TableBorders::Mixed(sides) => {
            let names = SIDES
                .into_iter()
                .zip(sides)
                .filter_map(|(name, on)| on.then_some(name))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "{} ({names})",
                language.pick("Видимые границы", "Visible borders")
            )
        }
        _ => label(borders.visible()).to_owned(),
    };
    let describe = |table: &ro_writer::Table| {
        let mut text = label_for(table.borders);
        if styling && let Some(side) = key {
            let style = table.border_styles[side as usize];
            let unit = language.pick("пт", "pt");
            text.push_str(&format!(
                ", {} {} {} {unit}",
                SIDES[side as usize],
                hex(style),
                f64::from(style.eighths) / 8.0
            ));
        }
        text
    };
    let before = describe(&document.tables[number]);
    scratch.commit(edit)?;
    Ok(vec![Change {
        at: format!("t{}", number + 1),
        before,
        after: describe(&scratch.model().tables[number]),
        ..Change::default()
    }])
}

/// Повтор первых строк на каждой странице таблицы.
pub(super) fn headings(
    scratch: &mut Scratch<Document>,
    at: &str,
    rows: u32,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let document = scratch.model();
    let number = number(at).filter(|number| *number < document.tables.len());
    let number = number.ok_or_else(|| CommandError::unknown_address(at))?;
    let edit = document.set_heading_rows(number, rows);
    let edit = edit.map_err(|error| message(&error))?;
    if edit.operations.is_empty() {
        return Ok(Vec::new());
    }
    let describe = |document: &Document| {
        let count = document.tables[number].heading_rows();
        match count {
            0 => language.pick("Без повтора", "Not repeated").to_owned(),
            count => format!(
                "{}: {count}",
                language.pick("Повторяется строк", "Repeated rows")
            ),
        }
    };
    let before = describe(document);
    scratch.commit(edit)?;
    Ok(vec![Change {
        at: format!("t{}", number + 1),
        before,
        after: describe(scratch.model()),
        ..Change::default()
    }])
}

/// Объединяет прямоугольник ячеек. Тексты видны до применения вместе со
/// своими прежними местами.
pub(super) fn merge(
    scratch: &mut Scratch<Document>,
    at: &str,
    to: &str,
) -> Result<Vec<Change>, CommandError> {
    let document = scratch.model();
    let (table, from) = known_cell(document, at)?;
    let (other, last) = known_cell(document, to)?;
    if table != other {
        return Err(CommandError::unknown_address(to));
    }
    let edit = document.merge_cells(table, from, last);
    let edit = edit.map_err(|error| message(&error))?;
    let whole = document.merged_area(table, from, last);
    let whole = whole.map_err(|error| message(&error))?;
    let texts = |document: &Document, (row, column): CellPlace| {
        let inside = document.cell(table as u32, row, column);
        let texts: Vec<_> = inside.map(|paragraph| paragraph.current_text()).collect();
        texts.join("\n")
    };
    let mut parts = String::new();
    for (row, cells) in document.tables[table].layout().iter().enumerate() {
        let inside =
            |area: &&CellArea| area.row as usize == row && whole.contains(area.row, area.column);
        for (step, area) in cells.iter().filter(inside).enumerate() {
            if !parts.is_empty() || step > 0 {
                parts.push_str(if step > 0 { " | " } else { "\n" });
            }
            parts.push_str(&texts(document, (area.row, area.column)));
        }
    }
    scratch.commit(edit)?;
    Ok(vec![Change {
        at: format!("t{}/r{}c{}", table + 1, whole.row + 1, whole.column + 1),
        before: parts,
        after: texts(scratch.model(), (whole.row, whole.column)),
        ..Change::default()
    }])
}

/// Разделяет ячейку и перечисляет новые: их адреса нужны для заполнения.
pub(super) fn split(
    scratch: &mut Scratch<Document>,
    at: &str,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let document = scratch.model();
    let (table, cell) = known_cell(document, at)?;
    let edit = document.split_cell(table, cell);
    let edit = edit.map_err(|error| message(&error))?;
    let known: HashSet<ParagraphId> = document.paragraphs().iter().map(|p| p.id).collect();
    scratch.commit(edit)?;
    let added = scratch.model().paragraphs().iter();
    Ok(added
        .filter(|paragraph| !known.contains(&paragraph.id))
        .filter_map(|paragraph| match paragraph.place {
            Place::Cell { row, column, .. } => Some(Change {
                at: paragraph.id.to_string(),
                after: new_cell(row, column, language),
                ..Change::default()
            }),
            Place::Body => None,
        })
        .collect())
}

fn new_cell(row: u32, column: u32, language: Language) -> String {
    let (row, column) = (row + 1, column + 1);
    tr!(
        language,
        "новая ячейка: строка {row}, столбец {column}",
        "new cell: row {row}, column {column}"
    )
}

/// Новые ячейки и удалённые абзацы перечисляются по одному: их адреса нужны
/// для заполнения, а текст — чтобы видеть потерю до применения.
pub(super) fn edit(
    scratch: &mut Scratch<Document>,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let Some((at, axis, is_new)) = request(edit) else {
        return Ok(Vec::new());
    };
    let document = scratch.model();
    let found = parse(at, axis).filter(|(table, ..)| *table < document.tables.len());
    let (table, first, count) = found.ok_or_else(|| CommandError::unknown_address(at))?;
    let transaction = match is_new {
        true => document.insert_table_lines(table, axis, first, count),
        false => document.remove_table_lines(table, axis, first, count),
    };
    let transaction = transaction.map_err(|error| message(&error))?;
    let cells = |document: &Document| -> Vec<(ParagraphId, String, String)> {
        let inside = document.paragraphs().iter().filter_map(|paragraph| {
            let Place::Cell {
                table: own,
                row,
                column,
            } = paragraph.place
            else {
                return None;
            };
            let line = match axis {
                Axis::Rows => row,
                Axis::Columns => column,
            };
            (own as usize == table && (first..first + count).contains(&line)).then(|| {
                let place = new_cell(row, column, language);
                (paragraph.id, paragraph.current_text(), place)
            })
        });
        inside.collect()
    };
    let removed = match is_new {
        true => Vec::new(),
        false => cells(document),
    };
    scratch.commit(transaction)?;
    let changes = match is_new {
        true => cells(scratch.model())
            .into_iter()
            .map(|(id, _, place)| Change {
                at: id.to_string(),
                after: place,
                ..Change::default()
            })
            .collect(),
        // Текст объединённой ячейки остаётся, пока жива хотя бы её часть.
        false => removed
            .into_iter()
            .filter(|(id, ..)| scratch.model().index_of(*id).is_err())
            .map(|(id, text, _)| Change {
                at: id.to_string(),
                before: text,
                ..Change::default()
            })
            .collect(),
    };
    Ok(changes)
}

pub(super) fn align(
    scratch: &mut Scratch<Document>,
    at: &str,
    to: Option<&str>,
    horizontal: crate::TextAlign,
    vertical: crate::CellAlign,
) -> Result<Vec<Change>, CommandError> {
    let doc = scratch.model();
    let whole = number(at);
    let (index, first) = match whole {
        Some(i) if to.is_none() && i < doc.tables.len() => (i, (0, 0)),
        Some(_) => return Err(CommandError::unknown_address(at)),
        None => known_cell(doc, at)?,
    };
    let position = |cell: CellPlace| {
        let area = doc.tables[index].area_at(cell.0, cell.1);
        doc.cell(index as u32, area.row, area.column)
            .next()
            .map(|p| Position::new(p.id, 0))
            .ok_or_else(|| CommandError::unknown_address(at))
    };
    let mut selection = Selection::caret(position(first)?);
    if let Some(end) = to {
        let (other, last) = known_cell(doc, end)?;
        if other != index {
            return Err(CommandError::unknown_address(end));
        }
        selection.head = position(last)?;
    }
    let h = match horizontal {
        crate::TextAlign::Start => ro_writer::Alignment::Start,
        crate::TextAlign::Center => ro_writer::Alignment::Center,
        crate::TextAlign::End => ro_writer::Alignment::End,
        crate::TextAlign::Justify => ro_writer::Alignment::Justify,
    };
    let v = match vertical {
        crate::CellAlign::Top => ro_writer::CellAlign::Top,
        crate::CellAlign::Center => ro_writer::CellAlign::Center,
        crate::CellAlign::Bottom => ro_writer::CellAlign::Bottom,
    };
    let edit = doc
        .align_cells(&selection, h, v, whole.is_some())
        .map_err(|error| message(&error))?;
    if edit.operations.is_empty() {
        return Ok(vec![]);
    }
    scratch.commit(edit)?;
    Ok(vec![Change {
        at: to.map_or_else(|| at.to_owned(), |end| format!("{at}:{end}")),
        after: format!("{horizontal:?} / {vertical:?}"),
        ..Change::default()
    }])
}
