//! Таблица: общая для трёх программ модель, которую каждый редактор переводит
//! в свою.

mod cells;
mod edges;
mod format;
mod formula;
mod functions;
mod record;
mod write;

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use ro_calc::format::FormatCode;
use ro_calc::{ErrorKind, Value, general_text};
use ro_i18n::Language;

pub use cells::{Content, Entry};
pub use edges::Stroke;
pub use formula::Grid;
pub use write::{Cells, Value as Entered, write};

use crate::draw::Anchor;
use crate::file::{File, Message};
use crate::ids;
use crate::lost::Loss;
use crate::paint::{self, Ink, Keeper};
use crate::style::Style;
use crate::text::{Align, Letters, Paragraph, Texts, plain};
use edges::Edges;

/// Первое января 2001 года в днях Excel.
const START: f64 = 36_892.0;
const DAY: f64 = 86_400.0;
/// Больше строк и столбцов Numbers не создаёт.
const MAX_ROWS: u32 = 1_000_000;
const MAX_COLUMNS: u32 = 1_000;
const PROPERTIES: u64 = 11;

/// Дата Excel из секунд от начала 2001 года.
pub fn moment(seconds: f64) -> f64 {
    START + seconds / DAY
}

/// Область ячеек, концы включены.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub rows: (u32, u32),
    pub columns: (u32, u32),
}

impl Area {
    pub fn cell(row: u32, column: u32) -> Self {
        Self {
            rows: (row, row),
            columns: (column, column),
        }
    }

    pub fn has(self, row: u32, column: u32) -> bool {
        (self.rows.0..=self.rows.1).contains(&row)
            && (self.columns.0..=self.columns.1).contains(&column)
    }
}

/// Размер строки или столбца в пунктах.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub size: f64,
    pub is_hidden: bool,
}

/// Списки, на которые ссылаются ячейки.
#[derive(Default)]
struct Lists<'a> {
    strings: HashMap<u32, Rc<str>>,
    styles: HashMap<u32, u64>,
    formulas: HashMap<u32, Message<'a>>,
    formats: HashMap<u32, Message<'a>>,
    old_formats: HashMap<u32, Message<'a>>,
    rich: HashMap<u32, u64>,
    comments: HashMap<u32, u64>,
}

/// Оформление ячейки до перевода в модель редактора.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Look {
    pub letters: Letters,
    pub align: Option<Align>,
    pub anchor: Anchor,
    pub fill: Option<Ink>,
    pub wraps: bool,
    /// Поля: слева, сверху, справа, снизу.
    pub insets: [f64; 4],
}

pub struct Table<'a> {
    pub name: String,
    pub shows_name: bool,
    pub rows: u32,
    pub columns: u32,
    pub header_rows: u32,
    pub header_columns: u32,
    pub footer_rows: u32,
    pub is_frozen: (bool, bool),
    pub row_bands: BTreeMap<u32, Band>,
    pub column_bands: BTreeMap<u32, Band>,
    pub row_height: f64,
    pub column_width: f64,
    pub cells: BTreeMap<(u32, u32), Entry>,
    pub merged: Vec<Area>,
    owner: Option<u128>,
    edges: Edges,
    lists: Lists<'a>,
    /// Чередующаяся заливка строк.
    band: Option<Ink>,
    model: Message<'a>,
    /// Готовые оформления по стилям и части таблицы.
    looks: HashMap<(Option<u32>, Option<u32>, Part), Rc<Look>>,
}

/// Часть таблицы со своим оформлением по умолчанию.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Part {
    Body,
    Row,
    Column,
    Footer,
}

/// Номер списка файла в номере без старших битов.
fn key(own: Message) -> Option<u32> {
    u32::try_from(own.number(1)?).ok()
}

/// Строки списка. Большой список разделён на части.
fn entries<'a>(file: &'a File, id: Option<u64>) -> Vec<Message<'a>> {
    let Some(list) = file.get(id, &[ids::DATA_LIST]) else {
        return Vec::new();
    };
    let mut output: Vec<Message> = list.messages(3).collect();
    for part in list.references(4) {
        if let Some(own) = file.get(Some(part), &[ids::DATA_SEGMENT]) {
            output.extend(own.messages(3));
        }
    }
    output
}

impl<'a> Lists<'a> {
    fn read(file: &'a File, store: Message<'a>) -> Self {
        let list = |field: u64| entries(file, store.reference(field));
        let messages = |field: u64, inner: u64| -> HashMap<u32, Message<'a>> {
            let own = list(field).into_iter();
            own.filter_map(|own| Some((key(own)?, own.message(inner)?)))
                .collect()
        };
        let references = |field: u64, inner: u64| -> HashMap<u32, u64> {
            let own = list(field).into_iter();
            own.filter_map(|own| Some((key(own)?, own.reference(inner)?)))
                .collect()
        };
        let strings = list(4).into_iter();
        Self {
            strings: strings
                .filter_map(|own| Some((key(own)?, own.text(3)?.into())))
                .collect(),
            styles: references(5, 4),
            formulas: messages(6, 5),
            formats: messages(22, 6),
            old_formats: messages(11, 6),
            rich: references(17, 9),
            comments: references(19, 10),
        }
    }
}

fn bands(file: &File, buckets: impl IntoIterator<Item = u64>, usual: f64) -> BTreeMap<u32, Band> {
    let mut output = BTreeMap::new();
    for id in buckets {
        let Some(own) = file.get(Some(id), &[ids::HEADERS]) else {
            continue;
        };
        for own in own.messages(2) {
            let size = own.float(2).unwrap_or(0.0);
            let band = Band {
                size: if size > 0.0 {
                    size.min(10_000.0)
                } else {
                    usual
                },
                is_hidden: own.number(3).unwrap_or(0) != 0,
            };
            if let Some(index) = key(own)
                && (band.is_hidden || band.size != usual)
            {
                output.insert(index, band);
            }
        }
    }
    output
}

impl<'a> Table<'a> {
    /// `id` — описание таблицы на странице, сама она лежит отдельно.
    pub fn read(file: &'a File, id: u64, keeper: &mut dyn Keeper) -> Option<Self> {
        let info = file.object(id)?;
        let info = match info.kind {
            ids::PAGES_TABLE => info.message.message(1)?,
            _ => info.message,
        };
        if info.flag(16).unwrap_or(false) {
            keeper.lose(Loss::Pivot);
        }
        let model = file.get(info.reference(2), &[ids::TABLE_MODEL])?;
        let store = model.message(4)?;
        let count = |field: u64, max: u32| {
            let own = model.number(field).unwrap_or(0);
            own.min(u64::from(max)) as u32
        };
        let usual = |field: u64, own: f64| {
            let size = model.float(field).filter(|own| *own > 0.0);
            size.unwrap_or(own).min(10_000.0)
        };
        let (row_height, column_width) = (usual(16, 20.0), usual(17, 98.0));
        let rows = count(6, MAX_ROWS);
        let columns = count(7, MAX_COLUMNS);
        let buckets = store.message(1).unwrap_or_default();
        let style = Style::read(file, model.reference(3), ids::TABLE_STYLE, &[1]);
        let banded = style.find(PROPERTIES, |own| own.flag(1)).unwrap_or(false);
        let band = style.find(PROPERTIES, |own| own.message(2));
        let owner = model.path(&[84, 1]).and_then(formula::unique);
        let mut table = Self {
            name: model.text(8).unwrap_or_default(),
            shows_name: model.flag(22).unwrap_or(false),
            rows,
            columns,
            header_rows: count(9, rows),
            header_columns: count(10, columns),
            footer_rows: count(11, rows),
            is_frozen: (
                model.flag(12).unwrap_or(false),
                model.flag(13).unwrap_or(false),
            ),
            row_bands: bands(file, buckets.references(2), row_height),
            column_bands: bands(file, store.reference(2), column_width),
            row_height,
            column_width,
            cells: BTreeMap::new(),
            merged: Vec::new(),
            owner: owner
                .map(|own| base(file, own).unwrap_or(own))
                .or_else(|| named(&model.text(1)?)),
            edges: Edges::default(),
            lists: Lists::read(file, store),
            band: band.filter(|_| banded).and_then(paint::flat_fill),
            model,
            looks: HashMap::new(),
        };
        table.fill(file, store);
        table.merged = table.merges(file, store);
        table.edges = Edges::read(file, &table, &style, model.reference(49));
        if table.cells.values().any(|own| own.has_rule) {
            keeper.lose(Loss::Rules);
        }
        Some(table)
    }

    fn fill(&mut self, file: &File, store: Message) {
        let tiles = store.message(3).unwrap_or_default();
        let size = tiles.number(2).filter(|own| *own > 0).unwrap_or(256);
        for own in tiles.messages(1) {
            let start = own.number(1).unwrap_or(0).saturating_mul(size);
            let Some(tile) = file.get(own.reference(2), &[ids::TILE]) else {
                continue;
            };
            for own in tile.messages(5) {
                let row = start.saturating_add(own.number(1).unwrap_or(0));
                let Some(row) = u32::try_from(row).ok().filter(|row| *row < self.rows) else {
                    continue;
                };
                for (column, entry) in cells::row(own) {
                    if column < self.columns {
                        self.cells.insert((row, column), entry);
                    }
                }
            }
        }
    }

    /// Объединения. Разные версии хранят их в разных местах.
    fn merges(&self, file: &File, store: Message) -> Vec<Area> {
        const TRACT: u64 = 67;
        let mut found: Vec<[Option<u64>; 4]> = Vec::new();
        let formulas = self.model.path(&[47, 2]);
        for own in formulas.iter().flat_map(|own| own.messages(3)) {
            let node = own.path(&[2, 1, 1]);
            let Some(own) = node.filter(|own| own.number(1) == Some(TRACT)) else {
                continue;
            };
            let ends = |field: u64| {
                let own = own.message(40).and_then(|own| own.message(field));
                let from = own.and_then(|own| own.number(1));
                (from, own.and_then(|own| own.number(2)).or(from))
            };
            let (rows, columns) = (ends(4), ends(3));
            found.push([rows.0, rows.1, columns.0, columns.1]);
        }
        if found.is_empty() {
            found = self.old_merges(file);
        }
        if found.is_empty()
            && let Some(own) = file.get(store.reference(13), &[ids::MERGE_MAP])
        {
            for own in own.messages(1) {
                // Столбец и строка сложены в одно число.
                let parts = |field: u64| {
                    let own = own.message(field)?.fixed(1)?;
                    Some((own >> 16, own & 0xFFFF))
                };
                let (Some(from), Some(size)) = (parts(1), parts(2)) else {
                    continue;
                };
                let end = |from: u32, size: u32| (from + size).checked_sub(1).map(u64::from);
                found.push([
                    Some(from.1.into()),
                    end(from.1, size.1),
                    Some(from.0.into()),
                    end(from.0, size.0),
                ]);
            }
        }
        let mut output: Vec<Area> = Vec::new();
        for own in found {
            let [Some(top), Some(bottom), Some(left), Some(right)] = own else {
                continue;
            };
            let (rows, columns) = (u64::from(self.rows), u64::from(self.columns));
            if top > bottom || left > right || top >= rows || left >= columns {
                continue;
            }
            let area = Area {
                rows: (top as u32, bottom.min(rows - 1) as u32),
                columns: (left as u32, right.min(columns - 1) as u32),
            };
            let is_single = area.rows.0 == area.rows.1 && area.columns.0 == area.columns.1;
            let crosses = |own: &Area| {
                own.rows.0 <= area.rows.1
                    && area.rows.0 <= own.rows.1
                    && own.columns.0 <= area.columns.1
                    && area.columns.0 <= own.columns.1
            };
            if !is_single && !output.iter().any(crosses) {
                output.push(area);
            }
        }
        output
    }

    /// Объединения из зависимостей расчёта.
    fn old_merges(&self, file: &File) -> Vec<[Option<u64>; 4]> {
        /// Вид владельца «объединения».
        const MERGES: u64 = 5;
        let Some(own_id) = self.owner else {
            return Vec::new();
        };
        let mut output = Vec::new();
        let engines = file.all(ids::CALC_ENGINE);
        let entries = engines
            .iter()
            .filter_map(|own| own.message.path(&[2, 3]))
            .flat_map(|own| own.messages(1).collect::<Vec<_>>());
        let owners: HashMap<u64, u128> = entries
            .filter_map(|own| Some((own.number(1)?, formula::owner(own.message(2)?)?)))
            .collect();
        for own in file.all(ids::OWNER_DEPENDENCIES) {
            if own.message.number(3) != Some(MERGES) {
                continue;
            }
            let ranges = own.message.message(5).unwrap_or_default();
            for own in ranges.messages(2) {
                let Some(own) = own.message(4) else {
                    continue;
                };
                let id = own.number(1).and_then(|id| owners.get(&id));
                if let Some(range) = own.message(2).filter(|_| id == Some(&own_id)) {
                    let get = |field: u64| range.number(field);
                    output.push([get(2), get(4), get(1), get(3)]);
                }
            }
        }
        output
    }

    /// Размеры для ссылок. Имя листа задаёт книга.
    pub fn grid(&self, sheet: String) -> Grid {
        Grid {
            owner: self.owner,
            sheet,
            rows: self.rows,
            columns: self.columns,
            header_rows: self.header_rows,
            header_columns: self.header_columns,
            footer_rows: self.footer_rows,
        }
    }

    /// Видимые строки и столбцы, не больше заданного числа.
    pub fn shown_bands(&self, rows: u32, columns: u32) -> (Vec<u32>, Vec<u32>) {
        let shown = |count: u32, bands: &BTreeMap<u32, Band>| {
            let is_shown = |at: &u32| bands.get(at).is_none_or(|own| !own.is_hidden);
            (0..count).filter(is_shown).collect()
        };
        (
            shown(self.rows.min(rows), &self.row_bands),
            shown(self.columns.min(columns), &self.column_bands),
        )
    }

    pub fn width(&self, column: u32) -> f64 {
        let own = self.column_bands.get(&column);
        own.map_or(self.column_width, |own| own.size)
    }

    pub fn height(&self, row: u32) -> f64 {
        let own = self.row_bands.get(&row);
        own.map_or(self.row_height, |own| own.size)
    }

    /// Текст формулы. `None` — формулы нет или Excel её не поймёт.
    pub fn formula(
        &self,
        place: (u32, u32),
        entry: &Entry,
        grids: &[Grid],
        own: usize,
    ) -> Option<String> {
        let formula = self.lists.formulas.get(&entry.formula?)?;
        formula::text(*formula, grids, own, place)
    }

    /// Код числового формата.
    pub fn format(&self, entry: &Entry) -> Option<String> {
        let list = match entry.is_old {
            true => &self.lists.old_formats,
            false => &self.lists.formats,
        };
        let value = match entry.content {
            Content::Number(own) => own,
            _ => 0.0,
        };
        let own = entry.format.and_then(|key| list.get(&key));
        let code = own.and_then(|own| format::code(*own, value));
        // Без кода дата и длительность показались бы числами.
        code.or_else(|| match entry.content {
            Content::Moment(_) => Some("yyyy-mm-dd".to_owned()),
            Content::Span(_) => Some("[h]:mm:ss".to_owned()),
            _ => None,
        })
    }

    /// Текст, который оформлен по кускам.
    pub fn storage(&self, file: &File, entry: &Entry) -> Option<u64> {
        let Content::Rich(key) = entry.content else {
            return None;
        };
        let id = self.lists.rich.get(&key)?;
        file.get(Some(*id), &[ids::RICH_TEXT])?.reference(1)
    }

    pub fn comment(&self, entry: &Entry) -> Option<u64> {
        self.lists.comments.get(&entry.comment?).copied()
    }

    pub fn value(&self, texts: &mut Texts, file: &File, entry: &Entry) -> Value {
        match entry.content {
            Content::Blank => Value::Blank,
            Content::Number(own) => Value::Number(own),
            Content::Text(key) => match self.lists.strings.get(&key) {
                Some(own) => Value::Text((&**own).into()),
                None => Value::Blank,
            },
            Content::Moment(own) => Value::Number(moment(own)),
            Content::Span(own) => Value::Number(own / DAY),
            Content::Bool(own) => Value::Bool(own),
            // Какая именно ошибка, ячейка не говорит.
            Content::Error => Value::Error(ErrorKind::Value),
            Content::Rich(_) => {
                let own = self.storage(file, entry);
                Value::Text(plain(&texts.read(own)).into())
            }
        }
    }

    /// Значение так, как его видит человек.
    pub fn shown(&self, texts: &mut Texts, file: &File, entry: &Entry) -> String {
        let value = self.value(texts, file, entry);
        match (&value, self.format(entry)) {
            (Value::Text(own), _) => own.to_string(),
            (Value::Number(own), None) => general_text(*own),
            (_, code) => {
                let code =
                    FormatCode::parse(code.as_deref().unwrap_or("General"), Language::English);
                code.render(&value, Language::English, false).text
            }
        }
    }

    fn part(&self, row: u32, column: u32) -> Part {
        if row < self.header_rows {
            Part::Row
        } else if row >= self.rows - self.footer_rows {
            Part::Footer
        } else if column < self.header_columns {
            Part::Column
        } else {
            Part::Body
        }
    }

    /// Оформление ячейки, в том числе пустой.
    pub fn look(&mut self, texts: &mut Texts<'a>, file: &'a File, at: (u32, u32)) -> Rc<Look> {
        let entry = self.cells.get(&at).copied().unwrap_or_default();
        let part = self.part(at.0, at.1);
        let key = (entry.cell_style, entry.text_style, part);
        let mut look = match self.looks.get(&key) {
            Some(own) => Rc::clone(own),
            None => {
                let own = Rc::new(self.styled(texts, file, key));
                self.looks.insert(key, Rc::clone(&own));
                own
            }
        };
        // Чередование считается от первой строки данных.
        let is_banded = part == Part::Body && (at.0 - self.header_rows) % 2 == 1;
        if let Some(ink) = self.band.filter(|_| is_banded && look.fill.is_none()) {
            Rc::make_mut(&mut look).fill = Some(ink);
        }
        look
    }

    fn styled(
        &self,
        texts: &mut Texts<'a>,
        file: &'a File,
        (cell, text, part): (Option<u32>, Option<u32>, Part),
    ) -> Look {
        let (cell_field, text_field) = match part {
            Part::Body => (18, 24),
            Part::Row => (19, 25),
            Part::Column => (20, 26),
            Part::Footer => (21, 27),
        };
        let own = |key: Option<u32>, field: u64| {
            let own = key.and_then(|key| self.lists.styles.get(&key)).copied();
            own.or_else(|| self.model.reference(field))
        };
        let style = Style::read(file, own(cell, cell_field), ids::CELL_STYLE, &[1]);
        let fill = style.find(PROPERTIES, |own| own.message(1));
        let fill = fill.and_then(paint::flat_fill);
        let inset = |field: u64| {
            let own = style.find(PROPERTIES, |own| own.message(9)?.float(field));
            own.unwrap_or(4.0).clamp(0.0, 100.0)
        };
        let words = texts.paragraph(own(text, text_field));
        Look {
            letters: Letters::of(&words),
            align: Paragraph::of(&words).align,
            anchor: match style.find(PROPERTIES, |own| own.number(8)) {
                Some(1) => Anchor::Middle,
                Some(2) => Anchor::Bottom,
                _ => Anchor::Top,
            },
            fill: fill.filter(|own| !own.is_clear()),
            wraps: style.find(PROPERTIES, |own| own.flag(3)).unwrap_or(true),
            insets: [1, 2, 3, 4].map(inset),
        }
    }

    /// Линии вокруг ячейки: слева, сверху, справа, снизу.
    pub fn strokes(&self, row: u32, column: u32) -> [Option<Stroke>; 4] {
        self.edges.around(self.area(row, column))
    }

    /// Объединение, в которое входит ячейка, или она сама.
    pub fn area(&self, row: u32, column: u32) -> Area {
        let own = self.merged.iter().find(|own| own.has(row, column));
        own.copied().unwrap_or(Area::cell(row, column))
    }
}

/// Номер из текста, как его писали старые версии.
fn named(own: &str) -> Option<u128> {
    u128::from_str_radix(&own.replace('-', ""), 16).ok()
}

/// Номер, под которым таблицу знают формулы.
fn base(file: &File, own: u128) -> Option<u128> {
    /// Вид владельца «сама таблица».
    const TABLE: u64 = 35;
    let owners = file.all(ids::OWNER_DEPENDENCIES);
    let found = owners.iter().find(|item| {
        let id = item.message.message(1).and_then(formula::unique);
        item.message.number(3) == Some(TABLE) && id == Some(own)
    });
    found?.message.message(12).and_then(formula::unique)
}
