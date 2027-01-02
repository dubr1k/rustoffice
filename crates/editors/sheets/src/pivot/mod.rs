//! Сводные таблицы: поля источника на строках, столбцах, в фильтре и в
//! значениях. Готовый итог лежит в обычных ячейках листа, здесь его описание.

mod arrange;
mod collect;
mod commands;
mod cube_copy;
mod data;
mod filter;
mod formula;
mod group;
mod guard;
mod lines;
mod look;
mod merge;
mod model;
mod period;
mod records;
mod relative;
mod source;
mod steps;
mod subtotal;
mod total;

use std::sync::Arc;

use ro_calc::{Cell, Range, SheetId, Value};
use ro_i18n::{Language, Phrase};

pub use commands::{PivotEdit, PivotPlace, PivotSpec, PivotValueSpec};
pub use cube_copy::PivotCube;
pub use filter::{PivotRule, PivotTest, PivotTop};
pub use group::{DatePart, PivotGroup};
pub use lines::{LineKind, PivotLine};
pub use period::{PeriodUnit, PivotPeriod};
pub use records::{PivotRecords, SharedItems};
pub use steps::{GroupBy, NumberSteps};
pub use total::{PivotShow, PivotTotal};

use crate::NumberFormat;

pub(crate) const PIVOT: Phrase =
    Phrase::new("сводная таблица на листе", "a pivot table on the sheet");
pub(crate) const PIVOT_CELLS: Phrase = Phrase::new(
    "сводная таблица: её ячейки меняет обновление, а не ввод",
    "a pivot table: its cells change on refresh, not by typing",
);
pub(crate) const PIVOT_SOURCE: Phrase = Phrase::new(
    "сводная таблица, построенная по данным этого листа",
    "a pivot table built from the data of this sheet",
);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct PivotId(pub u32);

/// Откуда берутся записи.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum PivotSource {
    Cells {
        sheet: SheetId,
        range: Range,
    },
    /// Таблица Excel по имени.
    Table(String),
    /// Модель данных RustOffice. Итоги считают меры и формулы DAX.
    Model,
    /// Другая книга, куб или запрос.
    Outside,
}

/// Порядок значений поля.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum PivotOrder {
    #[default]
    Ascending,
    Descending,
    /// Порядок, который задал пользователь.
    Manual,
    /// По итогу значения с этим номером.
    ByValue {
        value: usize,
        descending: bool,
    },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PivotItem {
    pub value: Value,
    /// Подпись, которую задали вместо значения.
    pub caption: Option<String>,
    pub is_hidden: bool,
    pub is_collapsed: bool,
    /// Остальной отбор не оставил записей с этим значением. Известно только
    /// у полей со срезом.
    pub is_empty: bool,
}

/// Столбец источника.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PivotField {
    pub name: String,
    /// Подпись, которую задали вместо имени столбца.
    pub caption: Option<String>,
    /// Значения в порядке показа. Есть только у полей на осях и со срезом.
    pub items: Vec<PivotItem>,
    pub order: PivotOrder,
    /// Отбор групп по условию. Действует, пока поле стоит на строках или
    /// столбцах.
    #[serde(default)]
    pub rule: Option<PivotRule>,
    pub has_subtotal: bool,
    /// Итог стоит под группой, а не в строке её заголовка.
    #[serde(default)]
    pub subtotal_below: bool,
    /// Подпись повторяется в каждой строке группы. В сжатой форме не действует.
    #[serde(default)]
    pub repeats_label: bool,
    /// Свои функции итогов группы. Пусто — та же функция, что у значения.
    #[serde(default)]
    pub subtotals: Vec<PivotTotal>,
    pub is_date: bool,
    /// Отбор поля показывает срез. Он действует и вне осей.
    pub is_sliced: bool,
    /// Мера модели: её можно поставить только в значения.
    #[serde(default)]
    pub is_measure: bool,
    /// Группа дат другого столбца.
    #[serde(default)]
    pub group: Option<PivotGroup>,
    /// Формула вычисляемого поля в записи файла, без знака равенства.
    #[serde(default)]
    pub formula: Option<String>,
}

impl PivotField {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            caption: None,
            items: Vec::new(),
            order: PivotOrder::default(),
            rule: None,
            has_subtotal: true,
            subtotal_below: false,
            repeats_label: false,
            subtotals: Vec::new(),
            is_date: false,
            is_sliced: false,
            is_measure: false,
            group: None,
            formula: None,
        }
    }

    pub fn title(&self) -> &str {
        self.caption.as_deref().unwrap_or(&self.name)
    }

    /// Имя в подписи значения: «Сумма по полю Цена».
    fn short(&self, source: &PivotSource) -> &str {
        match source {
            PivotSource::Model => self.title(),
            _ => &self.name,
        }
    }

    /// Группа стоит отдельным полем рядом со своим столбцом.
    pub fn is_derived(&self) -> bool {
        let group = self.group.as_ref();
        group.is_some_and(|own| own.base.to_lowercase() != self.name.to_lowercase())
    }

    /// Отобраны ли не все значения.
    pub fn is_filtered(&self) -> bool {
        self.items.iter().any(|item| item.is_hidden)
    }
}

/// С какой группой поля сравнивается значение.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum PivotNeighbour {
    Previous,
    Next,
    Item(Value),
}

/// Поле и его группа, относительно которых идёт дополнительное вычисление. Поле
/// названо именем: номера меняются вместе с составом сводной.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PivotBase {
    pub field: String,
    pub item: PivotNeighbour,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PivotValue {
    pub field: usize,
    pub total: PivotTotal,
    pub show: PivotShow,
    /// Нужно разнице, проценту от группы и нарастающему итогу.
    #[serde(default)]
    pub base: Option<PivotBase>,
    /// Заголовок столбца значений.
    pub name: String,
    pub number: Option<NumberFormat>,
}

/// Как расставлены подписи строк.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum PivotForm {
    /// Все поля строк в одном столбце.
    #[default]
    Compact,
    /// У каждого поля свой столбец, итог группы над ней.
    Outline,
    /// У каждого поля свой столбец, итог группы под ней.
    Tabular,
}

/// Подписи, заданные вместо обычных.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct PivotCaptions {
    pub rows: Option<String>,
    pub columns: Option<String>,
    pub total: Option<String>,
    /// Заголовок над именами значений.
    #[serde(default)]
    pub values: Option<String>,
    /// Что показывать вместо пустого итога и вместо ошибки. Число остаётся
    /// числом.
    #[serde(default)]
    pub blank: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PivotTable {
    pub id: PivotId,
    pub name: String,
    /// Сводные с одним номером построены по общей копии данных и обновляются
    /// вместе.
    pub cache: u32,
    pub source: PivotSource,
    pub fields: Vec<PivotField>,
    /// Номера полей на строках, столбцах и в фильтре.
    pub rows: Vec<usize>,
    pub columns: Vec<usize>,
    pub pages: Vec<usize>,
    pub values: Vec<PivotValue>,
    /// Несколько значений стоят друг под другом, внутренним уровнем строк, а не
    /// рядом в столбцах.
    #[serde(default)]
    pub values_on_rows: bool,
    pub form: PivotForm,
    /// Добавка к отступу каждого уровня в сжатой форме.
    #[serde(default)]
    pub indent: u8,
    /// Столбцы расширяются под подписи при каждом обновлении.
    #[serde(default)]
    pub fits_columns: bool,
    /// Макет прежних версий Excel: имя единственного значения стоит в углу, а
    /// над числами — «Итог».
    #[serde(default)]
    pub is_classic: bool,
    /// Подписи групп и итогов занимают объединённые ячейки.
    #[serde(default)]
    pub merges_labels: bool,
    /// Строка «Значения» над именами нескольких значений.
    #[serde(default)]
    pub values_row: bool,
    /// Месяцы и дни недели стоят по алфавиту, а не по календарю.
    #[serde(default)]
    pub ignores_lists: bool,
    /// Общий итог справа, по каждой строке.
    pub row_totals: bool,
    /// Общий итог снизу, по каждому столбцу.
    pub column_totals: bool,
    pub style: Option<String>,
    pub captions: PivotCaptions,
    /// Готовая область без строк фильтра.
    pub range: Range,
    pub header_rows: u32,
    pub label_columns: u32,
    pub row_lines: Vec<PivotLine>,
    pub column_lines: Vec<PivotLine>,
    /// Копия данных последнего обновления. У открытого файла её нет.
    pub records: Option<Arc<PivotRecords>>,
    /// Что мешает обновить и изменить сводную.
    pub lock: Option<Phrase>,
    /// Номер сводной на листе исходного файла.
    pub origin: Option<usize>,
    /// Имя книги на месте сводной по модели. Excel такую сводную не знает, а имя
    /// сдвигает вместе с ячейками.
    #[serde(default)]
    pub area: Option<String>,
    /// Сводную построил Excel по модели Power Pivot этой книги.
    #[serde(default)]
    pub cube: Option<PivotCube>,
}

impl PivotTable {
    pub const STYLE: &str = "PivotStyleLight16";

    /// Строки фильтра над сводной: подпись и выбранное значение.
    pub fn page_range(&self) -> Option<Range> {
        let count = u32::try_from(self.pages.len()).ok()?;
        let start = self.range.start;
        let row = start.row.checked_sub(count + 1)?;
        (count > 0).then(|| {
            Range::new(
                Cell::new(row, start.column),
                Cell::new(row + count - 1, start.column + 1),
            )
        })
    }

    /// Формула вычисляемого поля на языке программы.
    pub fn formula_of(&self, field: usize, language: Language) -> Option<String> {
        formula::shown(self.fields.get(field)?, &self.fields, language)
    }

    /// Обычное имя значения.
    pub fn value_name(&self, field: usize, total: PivotTotal, language: Language) -> String {
        let Some(field) = self.fields.get(field) else {
            return String::new();
        };
        if field.is_measure {
            return field.title().to_owned();
        }
        let title = total.title().get(language);
        let of = language.pick("по полю", "of");
        format!("{title} {of} {}", field.short(&self.source))
    }

    pub fn contains(&self, cell: Cell) -> bool {
        self.areas().any(|range| range.contains(cell))
    }

    pub(crate) fn areas(&self) -> impl Iterator<Item = Range> {
        std::iter::once(self.range).chain(self.page_range())
    }

    pub fn field(&self, name: &str) -> Option<usize> {
        let wanted = name.trim().to_lowercase();
        let is_same = |known: &str| known.trim().to_lowercase() == wanted;
        let named = |field: &PivotField| is_same(&field.name) || is_same(field.title());
        // Поля «Город» и «Город » различаются только при точном имени.
        let exact = self.fields.iter().position(|field| field.name == name);
        exact.or_else(|| self.fields.iter().position(named))
    }

    /// Видна ли строка «Значения», когда на столбцах только они. Классический
    /// макет показывает её всегда.
    pub fn shows_values_row(&self) -> bool {
        self.values_row || self.is_classic
    }

    /// Разделяются ли столбцы ещё и по значениям.
    pub fn splits_columns(&self) -> bool {
        self.values.len() > 1 && !self.values_on_rows
    }

    /// Разделяются ли по значениям строки.
    pub fn splits_rows(&self) -> bool {
        self.values.len() > 1 && self.values_on_rows
    }

    /// Какое значение стоит на пересечении.
    pub(crate) fn value_at(&self, row: &PivotLine, column: &PivotLine) -> usize {
        match self.splits_rows() {
            true => row.value,
            false => column.value,
        }
    }
}

impl crate::Workbook {
    pub fn pivots(&self) -> impl Iterator<Item = (SheetId, &PivotTable)> {
        let layouts = self.layouts.iter();
        layouts.flat_map(|layout| layout.pivots.iter().map(|pivot| (layout.id, pivot)))
    }

    pub fn pivot(&self, id: PivotId) -> Option<(SheetId, &PivotTable)> {
        self.pivots().find(|(_, pivot)| pivot.id == id)
    }

    pub fn pivot_at(&self, key: ro_calc::CellKey) -> Option<&PivotTable> {
        let layout = self.layout(key.sheet)?;
        layout.pivots.iter().find(|own| own.contains(key.cell))
    }

    /// Сводная по имени. Имена разных листов могут совпадать, тогда нужен лист.
    pub fn pivot_named(&self, name: &str, sheet: Option<SheetId>) -> Option<&PivotTable> {
        let wanted = name.to_lowercase();
        let mut found = self.pivots().filter(|(home, pivot)| {
            sheet.is_none_or(|sheet| sheet == *home) && pivot.name.to_lowercase() == wanted
        });
        let (_, first) = found.next()?;
        found.next().is_none().then_some(first)
    }
}
