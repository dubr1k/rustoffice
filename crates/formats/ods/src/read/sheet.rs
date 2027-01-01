//! Лист: столбцы, строки и ячейки.

use std::collections::BTreeMap;

use ro_calc::{Cell, FormulaKind, MAX_COLUMNS, MAX_ROWS, Range, Value};
use ro_codecs::xml::NodeId;
use ro_comments::{CommentId, Remark, Signature, Thread};
use ro_i18n::Phrase;
use ro_ledger::{Columns, Entry, Row, Sheet};
use ro_odf::units::{color, points};
use ro_odf::{OdfError, Scope};
use ro_sheets::{Hyperlink, LinkTarget, SheetComment, SheetVisibility};

use super::{Reader, text};
use crate::formula;

/// Предел ячеек книги: повторы в крошечном файле описывают миллиарды.
const MAX_CELLS: usize = 5_000_000;
/// Длиннее этого подряд идущие пустые ячейки одного вида — это вид строки.
const LONG: u32 = 64;
/// Столько одинаковых строк без данных бывает только в хвосте листа.
const TAIL: u32 = 2048;
/// Глубже группы не вкладывают ни Excel, ни LibreOffice.
const MAX_LEVEL: u8 = 7;

const FORMULAS: Phrase = Phrase::new(
    "Часть формул не перенесена, вместо них остались значения",
    "Some formulas were not carried over, their values remain",
);

/// Где стоят особые ячейки. Правила листа ссылаются на них именами.
#[derive(Default)]
pub(super) struct Places {
    /// Ячейки с проверкой данных.
    pub validations: BTreeMap<String, Vec<Range>>,
    /// Ячейки каждого стиля. Нужны для старых условных форматов.
    pub styles: Option<BTreeMap<String, Vec<Range>>>,
}

/// Читаемый лист.
pub(super) struct Draft {
    pub sheet: Sheet,
    pub places: Places,
    /// Стиль ячеек каждого столбца по умолчанию.
    columns: Vec<(u32, u32, String)>,
    row: u32,
    column: u32,
    /// Сколько строк и столбцов занимает каждый размер: самый частый — обычный.
    heights: BTreeMap<i64, u32>,
    widths: BTreeMap<i64, u32>,
    /// Повторяемые на каждой странице строки и столбцы.
    title_rows: Option<(u32, u32)>,
    title_columns: Option<(u32, u32)>,
}

/// Во что вложены строка или столбец.
#[derive(Clone, Copy, Default)]
struct Nest {
    level: u8,
    is_title: bool,
}

/// Размер для сравнения: сотые доли пункта.
fn key(size: f64) -> i64 {
    (size * 100.0).round() as i64
}

fn usual(sizes: &BTreeMap<i64, u32>) -> Option<f64> {
    let most = sizes.iter().max_by_key(|(_, count)| **count)?;
    Some(*most.0 as f64 / 100.0)
}

fn extend(known: &mut Option<(u32, u32)>, first: u32, last: u32) {
    let old = known.unwrap_or((first, last));
    *known = Some((old.0.min(first), old.1.max(last)));
}

impl Reader<'_> {
    pub(super) fn sheet(&mut self, table: NodeId) -> Result<(), OdfError> {
        let part = self.part;
        let number = self.ledger.sheets.len() + 1;
        let name = part.attribute(table, "table:name");
        let mut draft = Draft {
            sheet: Sheet {
                name: name.unwrap_or_else(|| format!("Sheet{number}")),
                ..Sheet::default()
            },
            places: Places {
                // Новая запись условных форматов заменяет старую.
                styles: part
                    .child(table, "calcext:conditional-formats")
                    .is_none()
                    .then(BTreeMap::new),
                ..Places::default()
            },
            columns: Vec::new(),
            row: 0,
            column: 0,
            heights: BTreeMap::new(),
            widths: BTreeMap::new(),
            title_rows: None,
            title_columns: None,
        };
        draft.sheet.extras.protection = crate::protection::sheet(part, table)?;
        self.columns(table, Nest::default(), &mut draft);
        self.rows(table, Nest::default(), &mut draft)?;
        let sheet = &mut draft.sheet;
        sheet.default_width = usual(&draft.widths);
        sheet.default_height = usual(&draft.heights);
        let base = sheet.default_height;
        for row in sheet.rows.values_mut() {
            if row.height == base {
                row.height = None;
            }
        }
        sheet.rows.retain(|_, row| *row != Row::default());
        let style = part.attribute(table, "table:style-name");
        let look = self
            .file
            .styles
            .look(Scope::Content, "table", style.as_deref());
        let get = |name: &str| look.get("table", name);
        if get("table:display") == Some("false") {
            sheet.visibility = SheetVisibility::Hidden;
        }
        sheet.is_from_right = get("style:writing-mode") == Some("rl-tb");
        let tab = get("tableooo:tab-color").or_else(|| get("table:tab-color"));
        sheet.tab = tab.and_then(color);
        sheet.extras.print.title_rows = draft.title_rows;
        sheet.extras.print.title_columns = draft.title_columns;
        self.page(table, style.as_deref(), &mut draft.sheet);
        self.rules(table, &mut draft);
        self.checks(&mut draft);
        // Место рисунка считается по размерам строк, поэтому они уже готовы.
        self.drawings(table, &mut draft.sheet);
        self.ledger.sheets.push(draft.sheet);
        self.names(table, Some(number - 1));
        Ok(())
    }

    fn columns(&mut self, node: NodeId, nest: Nest, draft: &mut Draft) {
        let part = self.part;
        for child in part.elements(node) {
            match part.name(child) {
                ("table", "table-column") => self.column(child, nest, draft),
                ("table", "table-columns") => self.columns(child, nest, draft),
                ("table", "table-header-columns") => {
                    let nest = Nest {
                        is_title: true,
                        ..nest
                    };
                    self.columns(child, nest, draft);
                }
                ("table", "table-column-group") if nest.level < MAX_LEVEL => {
                    let nest = Nest {
                        level: nest.level + 1,
                        ..nest
                    };
                    let start = draft.sheet.columns.len();
                    self.columns(child, nest, draft);
                    if part.attribute(child, "table:display").as_deref() == Some("false") {
                        for column in &mut draft.sheet.columns[start..] {
                            column.is_hidden = true;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn column(&mut self, node: NodeId, nest: Nest, draft: &mut Draft) {
        let part = self.part;
        let first = draft.column;
        let count = self.repeated(node, "table:number-columns-repeated");
        let count = count.min(MAX_COLUMNS.saturating_sub(first));
        if count == 0 {
            return;
        }
        let last = first + count - 1;
        draft.column += count;
        let style = part.attribute(node, "table:style-name");
        let styles = &self.file.styles;
        let size = styles.look(Scope::Content, "table-column", style.as_deref());
        let width = size
            .get("table-column", "style:column-width")
            .and_then(points);
        if let Some(width) = width {
            *draft.widths.entry(key(width)).or_default() += count;
        }
        if size.get("table-column", "fo:break-before") == Some("page") {
            draft.sheet.extras.print.column_breaks.insert(first);
        }
        if nest.is_title {
            extend(&mut draft.title_columns, first, last);
        }
        let mut look = 0;
        if let Some(name) = part.attribute(node, "table:default-cell-style-name") {
            look = self.look(&name);
            draft.columns.push((first, last, name));
        }
        let visibility = part.attribute(node, "table:visibility");
        draft.sheet.columns.push(Columns {
            first,
            last,
            width,
            look,
            is_hidden: matches!(visibility.as_deref(), Some("collapse" | "filter")),
            level: nest.level,
            is_collapsed: false,
        });
    }

    fn repeated(&self, node: NodeId, name: &str) -> u32 {
        let count = self.part.number(node, name).unwrap_or(1);
        count.clamp(1, i64::from(MAX_ROWS)) as u32
    }

    fn rows(&mut self, node: NodeId, nest: Nest, draft: &mut Draft) -> Result<(), OdfError> {
        let part = self.part;
        for child in part.elements(node) {
            match part.name(child) {
                ("table", "table-row") => self.row(child, nest, draft)?,
                ("table", "table-rows") => self.rows(child, nest, draft)?,
                ("table", "table-header-rows") => {
                    let nest = Nest {
                        is_title: true,
                        ..nest
                    };
                    self.rows(child, nest, draft)?;
                }
                ("table", "table-row-group") => {
                    let level = (nest.level + 1).min(MAX_LEVEL);
                    // Глубина групп ограничена, поэтому и вложенность тоже.
                    if nest.level >= MAX_LEVEL {
                        self.notice(Phrase::new(
                            "Часть вложенных групп строк не перенесена",
                            "Some nested row groups were not carried over",
                        ));
                        continue;
                    }
                    let start = draft.row;
                    self.rows(child, Nest { level, ..nest }, draft)?;
                    if part.attribute(child, "table:display").as_deref() == Some("false") {
                        for (_, row) in draft.sheet.rows.range_mut(start..draft.row) {
                            row.is_hidden = true;
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn row(&mut self, node: NodeId, nest: Nest, draft: &mut Draft) -> Result<(), OdfError> {
        let part = self.part;
        let first = draft.row;
        let count = self.repeated(node, "table:number-rows-repeated");
        let count = count.min(MAX_ROWS.saturating_sub(first));
        if count == 0 {
            return Ok(());
        }
        draft.row += count;
        let style = part.attribute(node, "table:style-name");
        let size = self
            .file
            .styles
            .look(Scope::Content, "table-row", style.as_deref());
        let height = size.get("table-row", "style:row-height").and_then(points);
        if let Some(height) = height {
            *draft.heights.entry(key(height)).or_default() += count;
        }
        if size.get("table-row", "fo:break-before") == Some("page") {
            draft.sheet.extras.print.row_breaks.insert(first);
        }
        if nest.is_title {
            extend(&mut draft.title_rows, first, first + count - 1);
        }
        let visibility = part.attribute(node, "table:visibility");
        let mut row = Row {
            height: height.map(|height| key(height) as f64 / 100.0),
            look: None,
            is_hidden: matches!(visibility.as_deref(), Some("collapse" | "filter")),
            level: nest.level,
            is_collapsed: false,
        };
        let usual = part.attribute(node, "table:default-cell-style-name");
        if let Some(name) = &usual {
            row.look = Some(self.look(name));
        }
        let has_data = self.cells(node, (first, count), usual.as_deref(), &mut row, draft)?;
        // Хвост листа одним повтором занимает сотни тысяч строк.
        if count > TAIL && !has_data {
            if draft.sheet.extras.protection.is_some() && row.look.is_some() {
                return Err(OdfError::TooLarge);
            }
            if row.look.is_some_and(|look| look != 0) || row.is_hidden {
                self.notice(Phrase::new(
                    "Оформление пустых строк в конце листа не перенесено",
                    "Formatting of the empty rows at the end of a sheet was not carried over",
                ));
            }
            return Ok(());
        }
        for own in first..first + count {
            draft.sheet.rows.insert(own, row);
        }
        Ok(())
    }

    /// Ячейки одной или нескольких одинаковых строк. Возвращает, были ли в них
    /// данные.
    fn cells(
        &mut self,
        node: NodeId,
        (first, rows): (u32, u32),
        usual: Option<&str>,
        row: &mut Row,
        draft: &mut Draft,
    ) -> Result<bool, OdfError> {
        let part = self.part;
        let mut column = 0;
        let mut has_data = false;
        for node in part.elements(node) {
            let ("table", name @ ("table-cell" | "covered-table-cell")) = part.name(node) else {
                continue;
            };
            let start = column;
            let count = self.repeated(node, "table:number-columns-repeated");
            let count = count.min(MAX_COLUMNS.saturating_sub(start));
            if count == 0 {
                break;
            }
            column += count;
            let place = Cell::new(first, start);
            let area = Range::new(place, Cell::new(first + rows - 1, column - 1));
            let own = part.attribute(node, "table:style-name");
            let default = draft.columns.iter();
            let default = default
                .clone()
                .find(|(from, to, _)| (*from..=*to).contains(&start));
            let default = usual.or(default.map(|(.., name)| name.as_str()));
            let style = own.as_deref().or(default).unwrap_or("Default").to_owned();
            if let Some(styles) = &mut draft.places.styles {
                styles.entry(style.clone()).or_default().push(area);
            }
            if let Some(name) = part.attribute(node, "table:content-validation-name") {
                draft.places.validations.entry(name).or_default().push(area);
            }
            let look = self.look(&style);
            let mut entry = self.entry(node, place, look, draft);
            let is_empty = entry.value.is_blank() && entry.formula.is_none();
            has_data |= !is_empty;
            if name == "table-cell" {
                self.merged(node, place, draft);
            }
            let protected = draft.sheet.extras.protection.is_some();
            if is_empty && (own.is_none() || own.as_deref() == usual || (rows > TAIL && !protected))
            {
                continue;
            }
            if is_empty && count > LONG && !protected {
                if row.look.is_none() {
                    row.look = Some(look);
                }
                continue;
            }
            self.cells += count as usize * rows as usize;
            if self.cells > MAX_CELLS {
                return Err(OdfError::TooLarge);
            }
            for column in area.start.column..=area.end.column {
                if count > 1 && own.is_none() && usual.is_none() {
                    // При повторе ячеек объединяется значение. Права и
                    // оформление могут зависеть от каждого столбца отдельно.
                    let columns = &draft.sheet.columns;
                    let index = columns.partition_point(|span| span.last < column);
                    entry.look = columns.get(index).map_or(0, |span| span.look);
                }
                for row in area.start.row..=area.end.row {
                    draft
                        .sheet
                        .cells
                        .insert(Cell::new(row, column), entry.clone());
                }
            }
        }
        Ok(has_data)
    }

    fn entry(&mut self, node: NodeId, cell: Cell, look: usize, draft: &mut Draft) -> Entry {
        let part = self.part;
        let base = self.ledger.looks[look].font.clone();
        let strand = self.strand(node, &base);
        let text = strand.text();
        let value = self
            .value(node, &text)
            .unwrap_or_else(|| match text.is_empty() {
                true => Value::Blank,
                false => Value::text(&text),
            });
        let mut entry = Entry {
            value,
            look,
            ..Entry::default()
        };
        // Показанный текст числа не хранит: оформление частей бывает у строк.
        if matches!(&entry.value, Value::Text(own) if **own == *text)
            && strand.runs.iter().any(|run| run.font.is_some())
        {
            entry.runs = strand.runs;
        }
        if let Some(address) = strand.link {
            let target = target(&address);
            draft.sheet.extras.links.push(Hyperlink {
                range: Range::cell(cell),
                target,
                tip: String::new(),
            });
        }
        if let Some(source) = part.attribute(node, "table:formula") {
            let size = |name: &str| {
                part.number(node, name)
                    .and_then(|own| u32::try_from(own).ok())
            };
            // Пустая строка — тоже результат, пустой ячейкой она не становится.
            if entry.value.is_blank()
                && part.attribute(node, "office:value-type").as_deref() == Some("string")
            {
                entry.value = Value::text("");
            }
            let kind = match (
                size("table:number-matrix-rows-spanned"),
                size("table:number-matrix-columns-spanned"),
            ) {
                (None, None) => FormulaKind::Legacy,
                (rows, columns) => FormulaKind::Array {
                    rows: rows.unwrap_or(1).clamp(1, MAX_ROWS - cell.row),
                    columns: columns.unwrap_or(1).clamp(1, MAX_COLUMNS - cell.column),
                },
            };
            entry.formula = formula::cell(&source, kind, cell).map(Into::into);
            if entry.formula.is_none() {
                self.notice(FORMULAS);
            }
        }
        if let Some(note) = part.child(node, "office:annotation") {
            self.comment(note, cell, draft);
        }
        entry
    }

    fn comment(&mut self, node: NodeId, cell: Cell, draft: &mut Draft) {
        let part = self.part;
        let get = |name: &str| part.child(node, name).map(|node| part.text(node));
        let signature = Signature::new(&get("dc:creator").unwrap_or_default(), String::new());
        let known = self
            .ledger
            .sheets
            .iter()
            .map(|sheet| sheet.extras.comments.len());
        let number = known.sum::<usize>() + draft.sheet.extras.comments.len() + 1;
        let text = text::plain(part, node);
        // Пустое примечание Excel не хранит.
        if let Ok(remark) = Remark::new(CommentId(number as u32), &signature, &text) {
            draft.sheet.extras.comments.push(SheetComment {
                cell,
                thread: Thread::new(remark),
                is_note: true,
            });
        }
    }

    fn merged(&self, node: NodeId, cell: Cell, draft: &mut Draft) {
        let rows = self.repeated(node, "table:number-rows-spanned");
        let columns = self.repeated(node, "table:number-columns-spanned");
        let end = Cell::new(
            cell.row.saturating_add(rows - 1).min(MAX_ROWS - 1),
            cell.column.saturating_add(columns - 1).min(MAX_COLUMNS - 1),
        );
        let range = Range::new(cell, end);
        let mut known = draft.sheet.merged.iter();
        if !range.is_single() && known.all(|own| own.intersection(&range).is_none()) {
            draft.sheet.merged.push(range);
        }
    }
}

/// Цель ссылки. Место внутри книги начинается с решётки: `#Лист1.A1`.
fn target(address: &str) -> LinkTarget {
    let Some(place) = address.strip_prefix('#') else {
        return LinkTarget::external(address.to_owned());
    };
    let known = formula::address::to_excel(place);
    LinkTarget::Place(known.map_or_else(|| place.to_owned(), |known| known.replace('$', "")))
}
