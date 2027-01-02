//! Каталог операций. По нему строятся справка, перечень возможностей и схемы
//! инструментов, поэтому описание живёт в одном месте.

mod analysis;
mod charts;
mod figures;
mod macros;
mod markdown;
mod pdf;
mod pivots;
mod protection;
mod shared;
mod sheets;
mod slicers;
mod slides;
mod sources;
mod tables;
mod transform;
mod what_if;
mod writer;

use std::sync::LazyLock;

use ro_documents::DocumentKind;
use ro_i18n::{Language, Phrase};
use ro_sheets::FilterKind;
use serde_json::{Map, Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldType {
    Text,
    Number,
    Integer,
    IntegerRange(usize, usize),
    Flag,
    /// `x, y, ширина, высота` в пунктах.
    Rect,
    /// Строки из значений ячеек.
    Cells,
    /// Распознанные слова с координатами.
    Words,
    /// Столбцы сортировки по порядку важности.
    SortKeys,
    FilterCriteria,
    SlideAddresses,
    /// Перечень строк.
    Texts,
    /// Перечень имён, который может быть пустым.
    Names,
    /// Итоги сводной таблицы.
    PivotValues,
    /// Отбор групп сводной по условию.
    PivotFilter,
    /// Диапазоны чисел поля сводной.
    PivotRanges,
    PivotJoin,
    PictureFit,
    Transform,
    /// Поля, меры и отборы отчёта по модели.
    ModelReport,
    /// Номера страниц PDF с единицы.
    Pages,
    /// Ширина и высота в пунктах.
    Size,
    /// Линии из точек `[x, y]` в пунктах.
    Strokes,
    /// Точки одной линии `[x, y]` в пунктах.
    Points,
    /// Вложенный список обычных правок.
    Edits,
    /// Текст, флажок или несколько вариантов поля формы.
    FieldValue,
    /// Диапазон или строки значений для диаграммы.
    ChartData,
    /// Вид отдельных рядов диаграммы.
    ChartSeries,
    Choice(&'static [&'static str]),
    /// Несколько значений из перечня.
    Choices(&'static [&'static str]),
}

impl FieldType {
    fn schema(self) -> Value {
        match self {
            Self::Text => json!({"type": "string"}),
            Self::Number => json!({"type": "number"}),
            Self::Integer => json!({"type": "integer", "minimum": 1}),
            Self::IntegerRange(min, max) => {
                json!({"type": "integer","minimum": min, "maximum": max})
            }
            Self::Flag => json!({"type": "boolean"}),
            Self::PictureFit => json!({"type":"string","enum":["keep","fit","fill"]}),
            Self::Transform => transform::schema(),
            Self::ModelReport => analysis::report_schema(),
            Self::Rect => json!({
                "type": "array", "items": {"type": "number"}, "minItems": 4, "maxItems": 4,
            }),
            Self::Cells => json!({
                "type": "array",
                "items": {
                    "type": "array",
                    "items": {"type": ["string", "number", "boolean", "null"]},
                },
            }),
            Self::Edits => json!({
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "object",
                    "properties": {"op": {"type": "string"}},
                    "required": ["op"],
                },
            }),
            Self::FieldValue => json!({
                "type": ["string", "number", "boolean", "array"],
                "items": {"type": "string"},
            }),
            Self::Words => json!({
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "text": {"type": "string"},
                        "rect": Self::Rect.schema(),
                        "confidence": {"type": "number"},
                        "line": {"type": "integer"},
                    },
                    "required": ["text", "rect"],
                    "additionalProperties": false,
                },
            }),
            Self::SlideAddresses => json!({
                "type": "array", "minItems": 1, "uniqueItems": true,
                "items": {"type": "string", "pattern": "^(s|#)[0-9]+$"}
            }),
            Self::Texts => json!({
                "type": "array", "minItems": 1, "items": {"type": "string"},
            }),
            Self::Names => json!({"type": "array", "items": {"type": "string"}}),
            Self::PivotValues => json!({
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "field": {"type": "string"},
                        "total": {"type": "string", "enum": crate::pivot::FUNCTIONS},
                        "show": {"type": "string", "enum": crate::pivot::SHARES},
                        "base_field": {"type": "string"},
                        "base_item": {"type": "string"},
                        "name": {"type": "string"},
                        "number_format": {"type": "string"},
                    },
                    "required": ["field"],
                    "additionalProperties": false,
                },
            }),
            Self::PivotJoin => json!({
                "type": "object",
                "properties": {
                    "items": {"type": "array", "items": {"type": "string"}, "minItems": 1},
                    "name": {"type": "string"},
                },
                "required": ["items"],
                "additionalProperties": false,
            }),
            Self::PivotRanges => json!({
                "type": "object",
                "properties": {
                    "step": {"type": "number", "minimum": 0},
                    "start": {"type": ["string", "number"]},
                    "end": {"type": ["string", "number"]},
                },
                "required": ["step"],
                "additionalProperties": false,
            }),
            Self::PivotFilter => json!({
                "type": "object",
                "properties": {
                    "by": {"type": "string", "enum": crate::pivot::BY},
                    "test": {"type": "string", "enum": crate::pivot::TESTS},
                    "value": {"type": ["string", "number"]},
                    "other": {"type": ["string", "number"]},
                    "measure": {"type": "string"},
                    "unit": {"type": "string", "enum": crate::pivot::UNITS},
                },
                "required": ["by"],
                "additionalProperties": false,
            }),
            Self::Pages => json!({
                "type": "array", "minItems": 1, "uniqueItems": true,
                "items": {"type": "integer", "minimum": 1},
            }),
            Self::Size => json!({
                "type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2,
            }),
            Self::Strokes => json!({
                "type": "array", "minItems": 1,
                "items": {
                    "type": "array", "minItems": 1,
                    "items": {
                        "type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2,
                    },
                },
            }),
            Self::Points => json!({
                "type": "array", "minItems": 1,
                "items": {
                    "type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2,
                },
            }),
            Self::FilterCriteria => json!({
                "type": "array",
                "minItems": 1,
                "maxItems": ro_sheets::RowFilter::MAX_COLUMNS,
                "items": {
                    "type": "object",
                    "properties": {
                        "column": {"type": "string", "pattern": "^[A-Za-z]{1,3}$"},
                        "group": {"type":"string","enum":["month","quarter","year","mixed"]},
                        "when": filter_kinds(|_| true),
                        "value": {"type": "string", "maxLength": 1024},
                        "value2": {"type": "string", "maxLength": 1024},
                        "and": filter_test(),
                        "or": filter_test(),
                        "values": {
                            "type": "array",
                            "minItems": 1,
                            "maxItems": ro_sheets::RowFilter::MAX_VALUES,
                            "uniqueItems": true,
                            "items": {"type": "string", "minLength": 1, "maxLength": 1024},
                        },
                    },
                    "required": ["column"],
                    "additionalProperties": false,
                },
            }),
            Self::SortKeys => json!({
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "object",
                    "properties": {
                        "column": {"type": "string", "pattern": "^[A-Za-z]{1,3}$"},
                        "descending": {"type": "boolean"},
                    },
                    "required": ["column"],
                    "additionalProperties": false,
                },
            }),
            Self::ChartData => json!({
                "type": ["string", "array"],
                "items": {
                    "type": "array",
                    "items": {"type": ["string", "number", "boolean", "null"]},
                },
            }),
            Self::ChartSeries => json!({
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "object",
                    "properties": {
                        "index": {"type": "integer", "minimum": 1},
                        "color": {"type": "string", "pattern": "^#[0-9A-Fa-f]{6}$"},
                        "kind": {"type": "string", "enum": ["column", "line", "area"]},
                        "second_axis": {"type": "boolean"},
                        "line": {"type": "boolean"},
                        "markers": {"type": "boolean"},
                        "smooth": {"type": "boolean"},
                    },
                    "required": ["index"],
                    "additionalProperties": false,
                },
            }),
            Self::Choice(values) => json!({"type": "string", "enum": values}),
            Self::Choices(values) => json!({
                "type": "array", "minItems": 1, "uniqueItems": true,
                "items": {"type": "string", "enum": values},
            }),
        }
    }
}

fn filter_kinds(is_listed: fn(FilterKind) -> bool) -> Value {
    let kinds = FilterKind::ALL.into_iter().filter(|kind| is_listed(*kind));
    let names: Vec<&str> = kinds.map(FilterKind::name).collect();
    json!({"type": "string", "enum": names})
}

/// Второе сравнение столбца.
fn filter_test() -> Value {
    json!({
        "type": "object",
        "properties": {
            "when": filter_kinds(FilterKind::is_test),
            "value": {"type": "string", "maxLength": 1024},
        },
        "required": ["when"],
        "additionalProperties": false,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub name: &'static str,
    pub kind: FieldType,
    pub required: bool,
    pub about: Phrase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OperationInfo {
    pub name: &'static str,
    pub kinds: &'static [DocumentKind],
    pub about: Phrase,
    pub fields: &'static [Field],
    /// Готовый запрос. У операции для нескольких форматов адрес подставляет
    /// `operation_example`.
    pub(crate) example: Phrase,
}

/// Пример, в котором нечего переводить.
const fn same(example: &'static str) -> Phrase {
    Phrase::new(example, example)
}

const fn field(
    name: &'static str,
    kind: FieldType,
    required: bool,
    russian: &'static str,
    english: &'static str,
) -> Field {
    Field {
        name,
        kind,
        required,
        about: Phrase::new(russian, english),
    }
}

const AT: Field = field(
    "at",
    FieldType::Text,
    true,
    "адрес из ответа read, search или inspect",
    "an address returned by read, search or inspect",
);
const CELL: Field = field(
    "at",
    FieldType::Text,
    true,
    "ячейка, в DOCX t1/r2c3, на слайде s256/o4/r2c3",
    "a cell, in DOCX t1/r2c3, on a slide s256/o4/r2c3",
);
const WHERE: Field = field(
    "at",
    FieldType::Text,
    false,
    "где искать, по умолчанию во всём документе",
    "where to look, the whole document by default",
);
const TEXT: Field = field("text", FieldType::Text, true, "новый текст", "the new text");
const PAGE: Field = field(
    "page",
    FieldType::Integer,
    true,
    "номер страницы с единицы",
    "page number starting from 1",
);
const RECT: Field = field(
    "rect",
    FieldType::Rect,
    true,
    "x, y, ширина и высота в пунктах от левого верхнего угла",
    "x, y, width and height in points from the top left corner",
);

static OPERATIONS: LazyLock<Vec<OperationInfo>> = LazyLock::new(|| {
    [
        shared::OPERATIONS,
        macros::OPERATIONS,
        tables::OPERATIONS,
        writer::OPERATIONS,
        sheets::OPERATIONS,
        slides::OPERATIONS,
        pivots::OPERATIONS,
        slicers::OPERATIONS,
        protection::OPERATIONS,
        what_if::OPERATIONS,
        transform::OPERATIONS,
        analysis::OPERATIONS,
        sources::OPERATIONS,
        charts::OPERATIONS,
        figures::OPERATIONS,
        markdown::OPERATIONS,
        pdf::OPERATIONS,
    ]
    .concat()
});

pub fn operations() -> &'static [OperationInfo] {
    &OPERATIONS
}

/// Операции, доступные для вида документа.
pub fn operations_for(kind: DocumentKind) -> impl Iterator<Item = &'static OperationInfo> {
    OPERATIONS
        .iter()
        .filter(move |info| info.kinds.contains(&kind))
}

/// JSON Schema одной операции.
pub fn operation_schema(info: &OperationInfo, language: Language) -> Value {
    let mut properties = Map::new();
    properties.insert("op".into(), json!({"const": info.name}));
    let mut required = vec!["op"];
    for field in info.fields {
        let mut schema = field.kind.schema();
        schema["description"] = field.about.get(language).into();
        properties.insert(field.name.into(), schema);
        if field.required {
            required.push(field.name);
        }
    }
    let mut schema = json!({
        "type": "object",
        "description": info.about.get(language),
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    });
    if matches!(info.name, "add_pdf_link" | "set_pdf_link") {
        let mut choices = vec![json!({"required":["url"]}), json!({"required":["to_page"]})];
        if info.name == "set_pdf_link" {
            choices.push(json!({"required":["rect"]}));
        }
        schema["anyOf"] = Value::Array(choices);
        schema["not"] = json!({"required":["url", "to_page"]});
    }
    schema
}
