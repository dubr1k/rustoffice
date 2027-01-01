//! Книга и листы.

use std::collections::BTreeMap;
use std::sync::Arc;

use ro_calc::{Cell, Formula, Range, Value};
use ro_properties::Properties;
use ro_shapes::Theme;
use ro_sheets::{
    BookProtection, ChartObject, ConditionalRule, Hyperlink, PrintSetup, RowFilter, Scenario,
    SheetComment, SheetFigure, SheetPicture, SheetProtection, SheetVisibility, Validation,
};

use crate::{Font, Look};

#[derive(Debug, Clone)]
pub struct Ledger {
    /// Первое оформление действует по умолчанию.
    pub looks: Vec<Look>,
    pub sheets: Vec<Sheet>,
    pub names: Vec<Name>,
    pub is_1904: bool,
    /// Повторный счёт циклических ссылок: сколько раз и с какой точностью.
    pub iteration: Option<(u32, f64)>,
    /// Лист, который был открыт.
    pub active: usize,
    /// Были ли в книге таблицы Excel. Здесь они уже обычные диапазоны.
    pub has_tables: bool,
    pub protection: Option<BookProtection>,
    pub properties: Properties,
    /// Тема, по которой читаются цвета фигур.
    pub scheme: Arc<Theme>,
}

impl Default for Ledger {
    fn default() -> Self {
        Self {
            looks: vec![Look::default()],
            sheets: Vec::new(),
            names: Vec::new(),
            is_1904: false,
            iteration: None,
            active: 0,
            has_tables: false,
            protection: None,
            properties: Properties::default(),
            scheme: Arc::default(),
        }
    }
}

/// Имя диапазона или формулы.
#[derive(Debug, Clone)]
pub struct Name {
    pub name: String,
    /// Лист, которому имя принадлежит.
    pub sheet: Option<usize>,
    pub formula: Arc<Formula>,
    pub is_hidden: bool,
}

/// Кусок текста ячейки. Без своего шрифта действует шрифт ячейки.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub text: String,
    pub font: Option<Font>,
}

#[derive(Debug, Clone, Default)]
pub struct Entry {
    /// Значение или сохранённый результат формулы.
    pub value: Value,
    pub formula: Option<Arc<Formula>>,
    /// Номер в [`Ledger::looks`].
    pub look: usize,
    /// Текст с разным оформлением частей. Вместе куски дают `value`.
    pub runs: Vec<Run>,
}

/// Соседние столбцы с одинаковыми свойствами, номера включительно.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Columns {
    pub first: u32,
    pub last: u32,
    /// Ширина в пунктах.
    pub width: Option<f64>,
    pub look: usize,
    pub is_hidden: bool,
    /// Уровень группы.
    pub level: u8,
    pub is_collapsed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Row {
    /// Высота в пунктах, если её задали руками.
    pub height: Option<f64>,
    pub look: Option<usize>,
    pub is_hidden: bool,
    pub level: u8,
    pub is_collapsed: bool,
}

/// То, что редактор уже умеет записывать в XLSX сам.
#[derive(Debug, Clone, Default)]
pub struct Extras {
    pub protection: Option<SheetProtection>,
    pub scenarios: Vec<Scenario>,
    pub rules: Vec<ConditionalRule>,
    pub validations: Vec<Validation>,
    pub links: Vec<Hyperlink>,
    pub comments: Vec<SheetComment>,
    /// У рисунков данные лежат рядом, номера назначаются при сборке.
    pub pictures: Vec<SheetPicture>,
    pub figures: Vec<SheetFigure>,
    pub charts: Vec<ChartObject>,
    pub filter: Option<RowFilter>,
    pub print: PrintSetup,
}

#[derive(Debug, Clone, Default)]
pub struct Sheet {
    pub name: String,
    /// Имя модуля листа в проекте VBA.
    pub code_name: Option<String>,
    pub visibility: SheetVisibility,
    pub cells: BTreeMap<Cell, Entry>,
    pub columns: Vec<Columns>,
    pub rows: BTreeMap<u32, Row>,
    pub default_width: Option<f64>,
    pub default_height: Option<f64>,
    pub merged: Vec<Range>,
    /// Закреплённые строки и столбцы.
    pub frozen: Cell,
    pub hides_grid: bool,
    /// Столбцы идут справа налево.
    pub is_from_right: bool,
    /// Масштаб в процентах.
    pub zoom: Option<u32>,
    pub tab: Option<[u8; 3]>,
    pub extras: Extras,
}

impl Ledger {
    /// Ширина цифры шрифта книги в точках.
    pub fn digit(&self) -> f64 {
        let font = self.looks.first().map(|look| look.font.clone());
        let font = font.unwrap_or_default();
        ro_xlsx::units::digit(&font.name, font.size)
    }

    /// Номер оформления. Одинаковые хранятся один раз.
    pub fn look(&mut self, look: Look) -> usize {
        // Повторы идут подряд, поэтому поиск с конца обычно короткий.
        let known = self.looks.iter().rposition(|own| *own == look);
        known.unwrap_or_else(|| {
            self.looks.push(look);
            self.looks.len() - 1
        })
    }
}
