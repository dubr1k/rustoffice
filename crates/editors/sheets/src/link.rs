//! Гиперссылки: адрес принадлежит области ячеек, а не их содержимому.

use std::fmt;

use ro_calc::syntax::quote_sheet;
use ro_calc::{CellKey, Range, SheetId, Value};
use ro_i18n::Phrase;

use crate::commands::limit;
use crate::conditional::without;
use crate::{
    CellFormat, Content, EditError, Operation, Selection, SheetsTransaction, StructureChange,
    Workbook, rewrite_formula, scatter,
};

const LINK: Phrase = Phrase::new("Гиперссылка", "Hyperlink");
const REMOVE: Phrase = Phrase::new("Удаление гиперссылки", "Remove hyperlink");
const BAD: Phrase = Phrase::new(
    "адрес начинается с https://, http:// или mailto:, а место в книге — с #, например #Лист1!A1",
    "an address starts with https://, http:// or mailto:, a place in the workbook with #, such as #Sheet1!A1",
);
const NO_PLACE: Phrase = Phrase::new(
    "в книге нет такого листа, диапазона или имени",
    "the workbook has no such sheet, range or name",
);
const NO_LINK: Phrase = Phrase::new(
    "в этих ячейках нет гиперссылки",
    "these cells have no hyperlink",
);
const LONG_TIP: Phrase = Phrase::new(
    "подсказка ссылки не длиннее 255 знаков",
    "a link tip takes up to 255 characters",
);
const MANY: Phrase = Phrase::new(
    "на листе слишком много гиперссылок",
    "the sheet has too many hyperlinks",
);

/// Предел листа Excel.
const MAX_LINKS: usize = 65_530;
const MAX_ADDRESS: usize = 2048;
const MAX_TIP: usize = 255;

/// Обычный цвет ссылки в Office.
const COLOR: [u8; 3] = [0x05, 0x63, 0xC1];

/// Куда ведёт ссылка.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LinkTarget {
    /// Адрес в сети или почта. Открывается только по согласию пользователя.
    Address(String),
    /// Ячейки этой книги или её имя: `Итоги!A1`.
    Place(String),
    /// Файл или программа: сохраняется, но не открывается.
    Foreign(String),
}

impl LinkTarget {
    /// Цель без проверки: такой она записана в файле.
    pub fn external(address: String) -> Self {
        match is_web(&address) {
            true => Self::Address(address),
            false => Self::Foreign(address),
        }
    }
}

/// Запись для поля ввода и агентов.
impl fmt::Display for LinkTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address(text) | Self::Foreign(text) => f.write_str(text),
            Self::Place(place) => write!(f, "#{place}"),
        }
    }
}

fn is_web(address: &str) -> bool {
    let lower = address.to_ascii_lowercase();
    let mut known = ["https://", "http://", "mailto:"].iter();
    known.any(|scheme| lower.len() > scheme.len() && lower.starts_with(scheme))
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Hyperlink {
    pub range: Range,
    pub target: LinkTarget,
    /// Подсказка под указателем.
    pub tip: String,
}

impl Hyperlink {
    /// Ссылка листа `home` после правки структуры. `None` — её ячейки удалены.
    pub(crate) fn follow(
        mut self,
        home: (SheetId, &str),
        change: &StructureChange,
    ) -> Option<Self> {
        if let StructureChange::Cells { sheet, edit, .. } = change
            && *sheet == home.0
        {
            self.range = edit.range(self.range)?;
        }
        if let LinkTarget::Place(place) = &mut self.target
            && let Some(moved) = rewrite_formula(place, Some(home), std::slice::from_ref(change))
        {
            *place = moved;
        }
        Some(self)
    }
}

/// Ссылки после перестановки строк области.
pub(crate) fn reorder(links: &[Hyperlink], area: Range, places: &[u32]) -> Vec<Hyperlink> {
    let parts = links.iter().flat_map(|link| {
        let ranges = scatter(link.range, area, places).into_iter();
        ranges.map(|range| Hyperlink {
            range,
            ..link.clone()
        })
    });
    parts.collect()
}

fn dress(format: &mut CellFormat) {
    format.color = Some(COLOR);
    format.underline = true;
}

/// Снимает только тот вид, который дала ссылка.
fn undress(format: &mut CellFormat) {
    if format.underline && format.color == Some(COLOR) {
        format.color = None;
        format.underline = false;
    }
}

impl Workbook {
    pub fn links(&self, sheet: SheetId) -> &[Hyperlink] {
        self.layout(sheet)
            .map_or(&[], |layout| layout.links.as_slice())
    }

    pub fn link_at(&self, key: CellKey) -> Option<&Hyperlink> {
        let mut links = self.links(key.sheet).iter();
        links.find(|link| link.range.contains(key.cell))
    }

    /// Разбирает набранный адрес. Место без имени листа относится к `sheet`.
    pub fn link_target(&self, text: &str, sheet: SheetId) -> Result<LinkTarget, EditError> {
        let text = text.trim();
        if let Some(place) = text.strip_prefix('#') {
            let place = place.trim();
            if let Some((sheet, range)) = self.cells_named(place, sheet) {
                let name = self.book.sheet(sheet).map_or("", |sheet| &sheet.name);
                return Ok(LinkTarget::Place(format!("{}!{range}", quote_sheet(name))));
            }
            let mut names = self.book.names().iter();
            let known = names.find(|known| known.name.to_lowercase() == place.to_lowercase());
            let known = known.ok_or(EditError::Rule(NO_PLACE))?;
            return Ok(LinkTarget::Place(known.name.clone()));
        }
        let is_plain = |symbol: char| {
            !symbol.is_control() && !symbol.is_whitespace() && !matches!(symbol, '"' | '<' | '>')
        };
        match is_web(text) && text.len() <= MAX_ADDRESS && text.chars().all(is_plain) {
            true => Ok(LinkTarget::Address(text.to_owned())),
            false => Err(EditError::Rule(BAD)),
        }
    }

    /// Ячейки, к которым ведёт место внутри книги.
    pub fn link_cells(&self, place: &str, sheet: SheetId) -> Option<(SheetId, Range)> {
        if let Some(found) = self.cells_named(place, sheet) {
            return Some(found);
        }
        let names = self.book.names().iter();
        let own = names.filter(|known| known.name.to_lowercase() == place.to_lowercase());
        // Имя листа важнее одноимённого имени книги.
        let known = own.max_by_key(|known| known.scope == Some(sheet))?;
        self.cells_named(&known.source, sheet)
    }

    fn cells_named(&self, place: &str, sheet: SheetId) -> Option<(SheetId, Range)> {
        // Знак доллара бывает и в имени листа, там он остаётся.
        let place = match place.rsplit_once('!') {
            Some((sheet, cells)) => format!("{sheet}!{}", cells.replace('$', "")),
            None => place.replace('$', ""),
        };
        self.parse_range(&place, sheet)
    }

    /// Ставит ссылку на выделение вместо прежних. Пустая первая ячейка
    /// получает адрес как текст, иначе ссылку не было бы видно.
    pub fn set_link(
        &self,
        selection: &Selection,
        target: &str,
        tip: &str,
    ) -> Result<SheetsTransaction, EditError> {
        let target = self.link_target(target, selection.sheet)?;
        let tip = tip.trim();
        if tip.chars().count() > MAX_TIP {
            return Err(EditError::Rule(LONG_TIP));
        }
        let (sheet, range) = (selection.sheet, self.link_area(selection));
        let key = CellKey::new(sheet, range.start);
        let view = self.book.view(key);
        let mut operations = Vec::new();
        if view.value.is_blank() && view.formula.is_none() {
            let text = match &target {
                LinkTarget::Place(place) => place.clone(),
                other => other.to_string(),
            };
            let content = Content::Value(Value::Text(text.into()));
            operations.push(Operation::SetCell { key, content });
        }
        let mut links = cut(self.links(sheet), range);
        links.push(Hyperlink {
            range,
            target,
            tip: tip.to_owned(),
        });
        if links.len() > MAX_LINKS {
            return Err(EditError::Rule(MANY));
        }
        operations.push(Operation::SetLinks { sheet, links });
        // Вид существующей ссылки пользователь мог поменять сам.
        if limit(range).is_ok() {
            let cells = range.cells().filter(|cell| {
                let key = CellKey::new(sheet, *cell);
                self.link_at(key).is_none()
            });
            let cells = cells.map(|cell| (cell, ()));
            operations.extend(self.restyle_cells(sheet, cells, |(), format| dress(format)));
        }
        Ok(SheetsTransaction::new(LINK, operations).select(*selection))
    }

    /// Убирает ссылку с выделенных ячеек. Текст остаётся.
    pub fn remove_link(&self, selection: &Selection) -> Result<SheetsTransaction, EditError> {
        let (sheet, area) = (selection.sheet, self.link_area(selection));
        let known = self.links(sheet).iter();
        let gone: Vec<Range> = known
            .filter_map(|link| link.range.intersection(&area))
            .collect();
        if gone.is_empty() {
            return Err(EditError::Rule(NO_LINK));
        }
        let links = cut(self.links(sheet), area);
        let mut operations = vec![Operation::SetLinks { sheet, links }];
        let small = gone.into_iter().filter(|range| limit(*range).is_ok());
        let cells: std::collections::BTreeSet<_> = small.flat_map(|range| range.cells()).collect();
        let cells = cells.into_iter().map(|cell| (cell, ()));
        operations.extend(self.restyle_cells(sheet, cells, |(), format| undress(format)));
        Ok(SheetsTransaction::new(REMOVE, operations).select(*selection))
    }

    /// Одна выделенная ячейка объединения означает его целиком.
    fn link_area(&self, selection: &Selection) -> Range {
        let range = selection.range();
        let layout = self.layout(selection.sheet).filter(|_| range.is_single());
        layout
            .and_then(|layout| layout.merged_at(range.start))
            .unwrap_or(range)
    }

    pub(crate) fn apply_links(
        &mut self,
        sheet: SheetId,
        links: &[Hyperlink],
    ) -> Result<Operation, EditError> {
        self.check_rules_lock(sheet)?;
        let known = &mut self.sheet_layout(sheet)?.links;
        Ok(Operation::SetLinks {
            sheet,
            links: std::mem::replace(known, links.to_vec()),
        })
    }
}

/// Ссылки на ячейках вне области.
fn cut(links: &[Hyperlink], area: Range) -> Vec<Hyperlink> {
    let parts = links.iter().flat_map(|link| {
        let ranges = without(link.range, area).into_iter();
        ranges.map(|range| Hyperlink {
            range,
            ..link.clone()
        })
    });
    parts.collect()
}
