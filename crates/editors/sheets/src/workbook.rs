use std::collections::BTreeMap;
use std::sync::Arc;

use ro_calc::{Book, Cell, CellKey, Range, Recalculation, SheetId};

use crate::{
    CellFormat, ChartId, ChartObject, ConditionalRule, SortBarrier, StructureChange, StructureLock,
    StyleId,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum SheetVisibility {
    #[default]
    Visible,
    Hidden,
    /// Лист скрыт так, что показать его можно только из программы.
    VeryHidden,
}

/// Оформление листа. Значения и формулы хранит книга движка.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SheetLayout {
    pub id: SheetId,
    /// Имя модуля листа в проекте VBA. У новых листов и копий его нет.
    pub code_name: Option<String>,
    pub visibility: SheetVisibility,
    /// Ширина столбца в пунктах.
    pub default_width: f64,
    pub default_height: f64,
    pub widths: BTreeMap<u32, f64>,
    pub heights: BTreeMap<u32, f64>,
    pub hidden_columns: std::collections::BTreeSet<u32>,
    pub styles: BTreeMap<Cell, StyleId>,
    pub column_styles: BTreeMap<u32, StyleId>,
    pub row_styles: BTreeMap<u32, StyleId>,
    pub merged: Vec<Range>,
    /// Закреплённые строки и столбцы.
    pub frozen: Cell,
    pub show_grid: bool,
    pub filter: Option<crate::RowFilter>,
    /// Входные ячейки всех цепочек формул, участвующих в отборе.
    pub filter_inputs: std::collections::BTreeSet<Cell>,
    /// В исходном файле есть отбор, который нельзя безопасно заменить.
    pub filter_locked: bool,
    pub charts: Vec<ChartObject>,
    /// Условное форматирование, старшее правило первое.
    pub rules: Vec<ConditionalRule>,
    pub validations: Vec<crate::Validation>,
    pub links: Vec<crate::Hyperlink>,
    /// Примечания построчно.
    pub comments: Vec<crate::SheetComment>,
    /// Рисунки от нижнего к верхнему.
    pub pictures: Vec<crate::SheetPicture>,
    /// Фигуры и надписи от нижней к верхней.
    pub figures: Vec<crate::SheetFigure>,
    /// Вид таблиц Excel. Их место и столбцы хранит движок.
    pub tables: Vec<crate::TableLook>,
    pub pivots: Vec<crate::PivotTable>,
    pub slicers: Vec<crate::Slicer>,
    pub print: crate::PrintSetup,
    pub protection: Option<crate::SheetProtection>,
    pub scenarios: Vec<crate::Scenario>,
}

impl SheetLayout {
    pub fn new(id: SheetId) -> Self {
        Self {
            id,
            code_name: None,
            visibility: SheetVisibility::Visible,
            default_width: 48.0,
            default_height: 15.0,
            widths: BTreeMap::new(),
            heights: BTreeMap::new(),
            hidden_columns: std::collections::BTreeSet::new(),
            styles: BTreeMap::new(),
            column_styles: BTreeMap::new(),
            row_styles: BTreeMap::new(),
            merged: Vec::new(),
            frozen: Cell::default(),
            show_grid: true,
            filter: None,
            filter_inputs: Default::default(),
            filter_locked: false,
            charts: Vec::new(),
            rules: Vec::new(),
            validations: Vec::new(),
            links: Vec::new(),
            comments: Vec::new(),
            pictures: Vec::new(),
            figures: Vec::new(),
            tables: Vec::new(),
            pivots: Vec::new(),
            slicers: Vec::new(),
            print: crate::PrintSetup::default(),
            protection: None,
            scenarios: Vec::new(),
        }
    }

    pub fn style(&self, cell: Cell) -> StyleId {
        let own = self.styles.get(&cell).copied();
        own.unwrap_or_else(|| self.inherited(cell))
    }

    /// Формат строки или столбца для ячейки без собственного.
    pub(crate) fn inherited(&self, cell: Cell) -> StyleId {
        self.row_styles
            .get(&cell.row)
            .or_else(|| self.column_styles.get(&cell.column))
            .copied()
            .unwrap_or_default()
    }

    pub fn width(&self, column: u32) -> f64 {
        if self.hidden_columns.contains(&column) {
            return 0.0;
        }
        self.widths
            .get(&column)
            .copied()
            .unwrap_or(self.default_width)
    }

    /// Объединённая область, в которую входит ячейка.
    pub fn merged_at(&self, cell: Cell) -> Option<Range> {
        self.merged
            .iter()
            .copied()
            .find(|range| range.contains(cell))
    }
}

#[derive(Debug, Clone)]
pub struct Workbook {
    pub book: Book,
    pub layouts: Vec<SheetLayout>,
    /// Таблица форматов. Первый используется по умолчанию.
    pub formats: Vec<CellFormat>,
    /// Цвета темы для стилей таблиц.
    pub theme: crate::ThemeColors,
    /// Цвета и шрифты темы для фигур.
    pub scheme: Arc<ro_shapes::Theme>,
    /// Что посчитано после последней правки.
    pub last_calculation: Recalculation,
    /// Что мешает менять структуру книги.
    pub locks: Vec<StructureLock>,
    /// Что мешает переставлять строки: данные файла, которых модель не хранит.
    pub barriers: Vec<SortBarrier>,
    /// Сведения о файле: название, автор, даты.
    pub properties: ro_properties::Properties,
    /// Проект VBA. Код хранится и показывается, сам не запускается.
    pub macros: Option<Arc<ro_macros::Project>>,
    /// Защита состава и имён листов.
    pub protection: Option<crate::BookProtection>,
    /// Подключения, запросы и модель данных.
    pub sources: Arc<crate::DataSources>,
    /// Прочитанные данные модели. Живут только в памяти.
    pub(crate) snapshot: Option<Arc<crate::analysis::ModelCube>>,
    pub(crate) structure: Vec<StructureChange>,
    /// Откуда берутся номера новых листов, объектов и примечаний.
    pub(crate) lane: ro_session::Lane,
}

impl Default for Workbook {
    fn default() -> Self {
        Self {
            book: Book::new(),
            layouts: Vec::new(),
            formats: vec![CellFormat::default()],
            theme: crate::ThemeColors::default(),
            scheme: Arc::default(),
            last_calculation: Recalculation::default(),
            locks: Vec::new(),
            barriers: Vec::new(),
            properties: ro_properties::Properties::default(),
            macros: None,
            protection: None,
            sources: Arc::default(),
            snapshot: None,
            structure: Vec::new(),
            lane: ro_session::Lane::HOST,
        }
    }
}

impl Workbook {
    /// Новая книга с одним листом.
    pub fn with_sheet(name: &str) -> Result<Self, ro_calc::BookError> {
        let mut workbook = Self::default();
        let id = workbook.book.add_sheet(name)?;
        workbook.layouts.push(SheetLayout::new(id));
        Ok(workbook)
    }

    pub fn layout(&self, sheet: SheetId) -> Option<&SheetLayout> {
        self.layouts.iter().find(|layout| layout.id == sheet)
    }

    /// Видны все ячейки диапазона, включая пустые и промежуточные.
    /// Поиск идёт по индексам скрытых строк и столбцов, без обхода листа.
    pub fn range_is_visible(&self, sheet: SheetId, range: Range) -> bool {
        let (Some(layout), Some(data)) = (self.layout(sheet), self.book.sheet(sheet)) else {
            return false;
        };
        let rows = range.start.row..=range.end.row;
        let columns = range.start.column..=range.end.column;
        layout.visibility == SheetVisibility::Visible
            && !rows.is_empty()
            && !columns.is_empty()
            && layout.hidden_columns.range(columns).next().is_none()
            && data.hidden_rows.range(rows.clone()).next().is_none()
            && data.filtered_rows.range(rows).next().is_none()
    }

    pub(crate) fn layout_mut(&mut self, sheet: SheetId) -> Option<&mut SheetLayout> {
        self.layouts.iter_mut().find(|layout| layout.id == sheet)
    }

    pub fn style(&self, key: CellKey) -> StyleId {
        self.layout(key.sheet)
            .map(|layout| layout.style(key.cell))
            .unwrap_or_default()
    }

    pub fn format(&self, key: CellKey) -> &CellFormat {
        let index = self.style(key).0 as usize;
        self.formats.get(index).unwrap_or(&self.formats[0])
    }

    pub fn chart(&self, id: ChartId) -> Option<&ChartObject> {
        self.charts().find(|chart| chart.id == id)
    }

    pub fn charts(&self) -> impl Iterator<Item = &ChartObject> {
        self.layouts.iter().flat_map(|layout| &layout.charts)
    }

    /// Первый видимый лист.
    pub fn first_sheet(&self) -> Option<SheetId> {
        self.layouts
            .iter()
            .find(|layout| layout.visibility == SheetVisibility::Visible)
            .or_else(|| self.layouts.first())
            .map(|layout| layout.id)
    }

    /// Адрес с именем листа для показа: `Итоги!B2`.
    pub fn address(&self, key: CellKey) -> String {
        let name = self
            .book
            .sheet(key.sheet)
            .map_or("", |sheet| sheet.name.as_str());
        format!("{}!{}", ro_calc::syntax::quote_sheet(name), key.cell)
    }

    /// Разбирает `Лист!A1:B2`. Без имени листа берётся `current`.
    pub fn parse_range(&self, text: &str, current: SheetId) -> Option<(SheetId, Range)> {
        let (sheet, range) = match text.rsplit_once('!') {
            None => (current, text),
            Some((name, range)) => {
                let name = match name
                    .strip_prefix('\'')
                    .and_then(|rest| rest.strip_suffix('\''))
                {
                    Some(quoted) => quoted.replace("''", "'"),
                    None => name.to_owned(),
                };
                (self.book.sheet_by_name(&name)?.id, range)
            }
        };
        Some((sheet, Range::parse(&range.to_uppercase())?))
    }
}
