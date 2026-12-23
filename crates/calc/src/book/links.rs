//! Связи с другими книгами. Чужой файл не открывается: формулы считаются по
//! значениям, которые сохранил последний, кто его читал.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use super::{Book, BookError, Content, Formula, FormulaKind, Record, SheetData, ValueSource};
use crate::CalculationState;
use crate::address::{Area, Cell, CellKey, Range, SheetId};
use crate::eval::range_of;
use crate::syntax::{Expr, SheetSpec};
use crate::value::Value;
use ro_i18n::Language;

/// Листы связанных книг получают номера выше собственных листов.
const FIRST: u32 = 1 << 30;
/// Сколько листов может быть у одной связанной книги.
const SHEETS: u32 = 1 << 14;
/// Сколько связей различают номера листов.
const LINKS: usize = 1 << 15;

/// Области, которые читают формулы, по номеру связи и листа в ней.
pub type LinkedRanges = BTreeMap<(usize, usize), BTreeSet<Range>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LinkKind {
    Workbook,
    /// DDE или OLE: данные даёт другая программа. Её не вызываем.
    Program,
}

/// Одна связь: `[1]` в формулах файла.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BookLink {
    /// Путь к книге в том виде, в каком он записан в файле.
    pub target: String,
    pub kind: LinkKind,
    pub sheets: Vec<LinkedSheet>,
    pub names: Vec<LinkedName>,
    /// Порядковый номер в исходном файле.
    pub origin: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LinkedSheet {
    data: SheetData,
    has_values: bool,
    /// Что из листа сохранено. Пустая ячейка внутри действительно пуста, про
    /// остальные ничего не известно.
    cells: HashSet<Range>,
    areas: Vec<Range>,
}

/// Имя связанной книги.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LinkedName {
    pub name: String,
    /// Номер листа, которым ограничено имя.
    pub sheet: Option<usize>,
    /// Адрес в английской записи без знака равенства.
    pub refers: String,
}

impl LinkedSheet {
    pub fn new(name: &str) -> Self {
        Self {
            data: SheetData::new(SheetId(FIRST), name),
            has_values: false,
            cells: HashSet::new(),
            areas: Vec::new(),
        }
    }

    pub fn name(&self) -> &str {
        &self.data.name
    }

    /// Заменяет сохранённые значения.
    pub fn set_values(&mut self, values: impl IntoIterator<Item = (Cell, Value)>) {
        self.data.columns.clear();
        self.has_values = true;
        for (cell, value) in values {
            if value.is_blank() {
                continue;
            }
            self.data.insert(
                cell,
                Record {
                    content: Content::Constant,
                    value,
                    annotation: None,
                    state: CalculationState::Current,
                    source: ValueSource::Cached,
                    dirty: false,
                },
            );
        }
    }

    pub(super) fn data(&self) -> &SheetData {
        &self.data
    }

    pub fn has_values(&self) -> bool {
        self.has_values
    }

    pub fn values(&self) -> impl Iterator<Item = (Cell, &Value)> {
        self.data.values()
    }

    /// Отмечает, что значения этих ячеек сохранены.
    pub fn trust(&mut self, range: Range) {
        if self.cells.insert(range) && !range.is_single() {
            self.areas.push(range);
        }
    }

    fn covers(&self, range: Range) -> bool {
        let within = |known: &Range| known.contains(range.start) && known.contains(range.end);
        self.cells.contains(&range) || self.areas.iter().any(within)
    }
}

impl BookLink {
    pub fn new(target: String) -> Self {
        Self {
            target,
            kind: LinkKind::Workbook,
            sheets: Vec::new(),
            names: Vec::new(),
            origin: None,
        }
    }

    /// Имя файла без папки.
    pub fn name(&self) -> String {
        let last = self.target.rsplit(['/', '\\']).next();
        decoded(last.unwrap_or_default())
    }

    /// Путь к файлу для показа и поиска. Сам файл он не открывает.
    pub fn location(&self) -> String {
        let text = decoded(&self.target);
        let Some(rest) = text.strip_prefix("file://") else {
            return text;
        };
        let bytes = rest.as_bytes();
        match rest.strip_prefix('/') {
            // `file:///C:/data` — это `C:/data`.
            Some(path) if bytes.get(2) == Some(&b':') => path.to_owned(),
            Some(_) => rest.to_owned(),
            None => format!("//{rest}"),
        }
    }

    fn sheet_index(&self, name: &str) -> Option<usize> {
        let wanted = name.to_lowercase();
        let mut sheets = self.sheets.iter();
        sheets.position(|sheet| sheet.name().to_lowercase() == wanted)
    }

    /// Номера листов ссылки, в том числе `[1]Первый:Последний!A1`.
    fn places(&self, spec: &SheetSpec) -> Option<std::ops::RangeInclusive<usize>> {
        let first = self.sheet_index(&spec.first)?;
        let last = match &spec.last {
            Some(last) => self.sheet_index(last)?,
            None => first,
        };
        Some(first.min(last)..=first.max(last))
    }
}

/// `Book%20one.xlsx` в пути — это `Book one.xlsx`.
fn decoded(text: &str) -> String {
    let mut output = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((byte, tail)) = rest.split_first() {
        let code = (*byte == b'%')
            .then(|| tail.get(..2))
            .flatten()
            .and_then(|code| std::str::from_utf8(code).ok())
            .and_then(|code| u8::from_str_radix(code, 16).ok());
        match code {
            Some(code) => {
                output.push(code);
                rest = &tail[2..];
            }
            None => {
                output.push(*byte);
                rest = tail;
            }
        }
    }
    String::from_utf8(output).unwrap_or_else(|_| text.to_owned())
}

fn id(link: usize, sheet: usize) -> Option<SheetId> {
    let fits = link < LINKS && sheet < SHEETS as usize;
    fits.then(|| SheetId(FIRST + link as u32 * SHEETS + sheet as u32))
}

fn place(id: SheetId) -> Option<(usize, usize)> {
    let own = id.0.checked_sub(FIRST)?;
    Some(((own / SHEETS) as usize, (own % SHEETS) as usize))
}

impl Book {
    pub fn links(&self) -> &[Arc<BookLink>] {
        &self.links
    }

    /// Ставит связи книги целиком и отмечает к пересчёту формулы с ними.
    pub fn set_links(&mut self, links: Vec<Arc<BookLink>>) -> Vec<Arc<BookLink>> {
        let before = std::mem::replace(&mut self.links, links);
        let is_linked = |areas: &[Area]| areas.iter().any(|area| place(area.sheet).is_some());
        for sheet in 0..self.sheets.len() {
            let own = &self.sheets[sheet];
            let id = own.id;
            let formulas = own.formulas();
            let formulas: Vec<_> = formulas.map(|(at, own)| (at, Arc::clone(own))).collect();
            for (cell, formula) in formulas {
                let key = CellKey::new(id, cell);
                let (areas, volatile) = self.precedents(key, &formula.expr);
                let was_linked = is_linked(self.graph.precedents(key));
                if was_linked || is_linked(&areas) {
                    self.graph.remove(key);
                    self.graph.insert(key, areas, volatile);
                } else if link_specs(&formula.expr).is_empty() {
                    continue;
                }
                self.changed.insert(key);
            }
        }
        before
    }

    /// Загружает связи из файла до формул. Пересчёт они не вызывают.
    pub fn load_links(&mut self, links: Vec<Arc<BookLink>>) {
        self.links = links;
    }

    /// Программа, записавшая файл, сохранила всё, что прочитали посчитанные
    /// формулы. Про остальные ячейки связанных книг ничего не известно.
    pub fn trust_links(&mut self) {
        if self.links.is_empty() {
            return;
        }
        for ((link, sheet), ranges) in self.ranges_of(|source| source == ValueSource::Cached) {
            let link = self.links.get_mut(link).map(Arc::make_mut);
            if let Some(sheet) = link.and_then(|link| link.sheets.get_mut(sheet)) {
                ranges.into_iter().for_each(|range| sheet.trust(range));
            }
        }
    }

    /// Области связанных книг, которые читают формулы: номер связи и листа.
    pub fn linked_ranges(&self) -> LinkedRanges {
        self.ranges_of(|_| true)
    }

    fn ranges_of(&self, wanted: impl Fn(ValueSource) -> bool) -> LinkedRanges {
        let mut output = LinkedRanges::new();
        for sheet in &self.sheets {
            for (cell, _) in sheet.formulas() {
                if !sheet.record(cell).is_some_and(|own| wanted(own.source)) {
                    continue;
                }
                for area in self.graph.precedents(CellKey::new(sheet.id, cell)) {
                    if let Some(at) = place(area.sheet) {
                        output.entry(at).or_default().insert(area.range);
                    }
                }
            }
        }
        output
    }

    /// Номер связи по её номеру в формуле или по имени файла.
    pub fn link_index(&self, book: &str) -> Option<usize> {
        if let Ok(number) = book.parse::<usize>() {
            return number.checked_sub(1).filter(|at| *at < self.links.len());
        }
        let name = book.rsplit(['/', '\\']).next().unwrap_or(book);
        let wanted = name.to_lowercase();
        let mut links = self.links.iter();
        links.position(|link| link.name().to_lowercase() == wanted)
    }

    pub(super) fn linked_sheet(&self, sheet: SheetId) -> Option<&SheetData> {
        let (link, sheet) = place(sheet)?;
        let sheet = self.links.get(link)?.sheets.get(sheet)?;
        Some(&sheet.data)
    }

    /// Связь и лист, которым принадлежит номер.
    pub fn linked(&self, sheet: SheetId) -> Option<(&BookLink, &LinkedSheet)> {
        let (link, sheet) = place(sheet)?;
        let link = self.links.get(link)?;
        Some((link, link.sheets.get(sheet)?))
    }

    fn workbook_link(&self, spec: &SheetSpec) -> Option<(usize, &BookLink)> {
        let at = self.link_index(spec.book.as_deref()?)?;
        let link = self.links.get(at)?;
        (link.kind == LinkKind::Workbook).then_some((at, &**link))
    }

    pub(super) fn linked_sheets(&self, spec: &SheetSpec) -> Option<Vec<SheetId>> {
        let (at, link) = self.workbook_link(spec)?;
        link.places(spec)?.map(|sheet| id(at, sheet)).collect()
    }

    /// Области ссылки, если все их значения сохранены.
    pub(crate) fn linked_areas(&self, spec: &SheetSpec, range: Range) -> Option<Vec<Area>> {
        let (at, link) = self.workbook_link(spec)?;
        let areas = link.places(spec)?.map(|sheet| {
            let known = &link.sheets[sheet];
            let ready = known.has_values && known.covers(range);
            ready.then_some(Area::new(id(at, sheet)?, range))
        });
        areas.collect()
    }

    /// Область, которую называет имя связанной книги.
    pub(crate) fn linked_name(&self, spec: &SheetSpec, name: &str) -> Option<(SheetSpec, Range)> {
        let (_, link) = self.workbook_link(spec)?;
        let home = link.sheet_index(&spec.first);
        let same = |known: &&LinkedName| known.name.to_lowercase() == name.to_lowercase();
        let known = || link.names.iter().filter(same);
        let found = known().find(|known| home.is_some() && known.sheet == home);
        let found = found.or_else(|| known().find(|known| known.sheet.is_none()))?;
        let text = format!("={}", found.refers.trim_start_matches('='));
        let kind = FormulaKind::Dynamic;
        let formula = Formula::parse(&text, Language::English, kind, Cell::default()).ok()?;
        let Expr::Reference(reference) = &*formula.expr else {
            return None;
        };
        let sheets = reference.sheets.as_ref().filter(|own| own.book.is_none());
        let spec = SheetSpec {
            book: spec.book.clone(),
            ..sheets?.clone()
        };
        Some((spec, range_of(reference)))
    }

    /// Заменяет имя файла в набранной формуле номером связи, как в файле.
    pub fn with_links(&self, formula: Arc<Formula>) -> Result<Arc<Formula>, BookError> {
        if link_specs(&formula.expr).is_empty() {
            return Ok(formula);
        }
        let mut unknown = None;
        let expr = map_books(
            (*formula.expr).clone(),
            &mut |book| match self.link_index(&book) {
                Some(at) => (at + 1).to_string(),
                None => {
                    unknown.get_or_insert_with(|| book.clone());
                    book
                }
            },
        );
        match unknown {
            Some(book) => Err(BookError::UnknownBook(book)),
            None => Ok(Arc::new(Formula::from_expr(expr, formula.kind))),
        }
    }

    /// Показывает имена файлов вместо номеров связей.
    pub(super) fn named_links(&self, expr: Expr) -> Expr {
        if self.links.is_empty() {
            return expr;
        }
        map_books(expr, &mut |book| match self.link_index(&book) {
            Some(at) if book.parse::<usize>().is_ok() => self.links[at].name(),
            _ => book,
        })
    }
}

/// Номера и имена чужих книг в выражении.
pub fn link_specs(expr: &Expr) -> BTreeSet<String> {
    let mut output = BTreeSet::new();
    expr.visit(&mut |node| {
        let sheets = match node {
            Expr::Reference(reference) => reference.sheets.as_ref(),
            Expr::Name { sheets, .. } | Expr::BrokenReference(sheets) => sheets.as_ref(),
            _ => None,
        };
        output.extend(sheets.and_then(|spec| spec.book.clone()));
    });
    output
}

/// Меняет имя или номер чужой книги во всех ссылках выражения.
pub fn map_books(expr: Expr, change: &mut impl FnMut(String) -> String) -> Expr {
    expr.transform(&mut |mut node| {
        let sheets = match &mut node {
            Expr::Reference(reference) => reference.sheets.as_mut(),
            Expr::Name { sheets, .. } | Expr::BrokenReference(sheets) => sheets.as_mut(),
            _ => None,
        };
        if let Some(book) = sheets.and_then(|spec| spec.book.as_mut()) {
            *book = change(std::mem::take(book));
        }
        node
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linked() -> (Book, SheetId) {
        let mut book = Book::new();
        let own = book.add_sheet("Sheet1").unwrap();
        let mut link = BookLink::new("file:///C:/data/Rates%202026.xlsx".into());
        let mut sheet = LinkedSheet::new("Data");
        let cell = |text| Cell::parse(text).unwrap();
        sheet.set_values([
            (cell("A1"), Value::Number(2.0)),
            (cell("A2"), Value::Number(5.0)),
        ]);
        sheet.trust(Range::new(cell("A1"), cell("A3")));
        link.sheets.push(sheet);
        link.names.push(LinkedName {
            name: "Rate".into(),
            sheet: None,
            refers: "Data!$A$2".into(),
        });
        book.set_links(vec![Arc::new(link)]);
        (book, own)
    }

    #[test]
    fn formulas_read_saved_values() {
        let (mut book, own) = linked();
        let key = |text| CellKey::new(own, Cell::parse(text).unwrap());
        for (at, text) in [
            ("B1", "=SUM([1]Data!A1:A3)"),
            ("B2", "='[Rates 2026.xlsx]Data'!A3+1"),
            ("B3", "=[1]Data!Z9"),
            ("B4", "=[1]!Rate*2"),
        ] {
            let kind = FormulaKind::Dynamic;
            let formula = Formula::parse(text, Language::English, kind, Cell::default()).unwrap();
            let formula = book.with_links(Arc::new(formula)).unwrap();
            book.set_formula(key(at), formula).unwrap();
        }
        book.recalculate();
        assert_eq!(book.value(key("B1")), Value::Number(7.0));
        assert_eq!(book.value(key("B2")), Value::Number(1.0));
        assert!(matches!(
            book.view(key("B3")).state,
            CalculationState::Unsupported(_)
        ));
        assert_eq!(book.value(key("B4")), Value::Number(10.0));
        let shown = book.formula_text(key("B1"), Language::English).unwrap();
        assert_eq!(shown, "=SUM('[Rates 2026.xlsx]Data'!A1:A3)");
    }

    #[test]
    fn unknown_book_is_refused() {
        let (book, _) = linked();
        let kind = FormulaKind::Dynamic;
        let text = "=[Other.xlsx]Data!A1";
        let formula = Formula::parse(text, Language::English, kind, Cell::default()).unwrap();
        let refused = book.with_links(Arc::new(formula));
        assert_eq!(refused, Err(BookError::UnknownBook("Other.xlsx".into())));
    }
}
