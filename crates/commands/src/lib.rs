//! Общие команды окна, CLI, MCP и предложений ИИ.
//!
//! Пакет работает с открытым документом и не обращается к диску. Адреса,
//! операции и коды ошибок не переводятся, пояснения строятся на выбранном языке.

mod catalog;
mod chart;
mod check;
mod control;
mod details;
mod draft;
mod edit;
mod editors;
mod effects;
mod error;
mod example;
mod figure;
mod formatting;
mod health;
mod item;
mod leftover;
mod macros;
mod pivot;
mod plan;
mod print;
mod relocate;
mod rule;
mod scratch;
mod selection;
mod sheet_right;
mod slicer;
mod source;
mod spelling;
mod styling;
mod surface;
mod table;
mod validation;

pub use catalog::{Field, FieldType, OperationInfo, operation_schema, operations, operations_for};
pub use chart::{ChartData, ChartFields, ChartSeries};
pub use check::{Difference, Expectation, cell_matches_copy, compare};
pub use control::{ControlFields, ControlType};
pub use details::{PropertyEdit, details, hidden, signatures};
pub use draft::{AnyDraft, Draft, draft};
pub use edit::{
    AnnotationShape, Edit, EffectStart, FieldValue, FilterBy, FilterTest, LayerOrder, PlanFilter,
    PlanValue, RecognizedWord, ReferenceShow, ReportPlan, Restriction, SCHEMA_VERSION, Series,
    SortBy, TextStep,
};
pub use editors::{
    PdfImage, QueryInput, ocr_doubts, page_tables, pdf_image, pdf_tables, select_page,
};
pub use effects::ShapeEffects;
pub use error::{CommandError, ErrorCode};
pub use example::operation_example;
pub use figure::ShapeFields;
pub use formatting::{CellAlign, Formatting, ListStyle, TextAlign};
pub use health::warnings;
pub use item::{Change, Item, Overview};
pub use leftover::{echoes, leftovers};
pub use macros::{edit_macros, macros};
pub use pivot::{
    PivotFields, PivotFunction, PivotLayout, PivotMeasure, PivotSettings, PivotShare, PivotSort,
};
pub use plan::{Plan, plan};
pub use print::{Centering, Orientation, PageOrder, PrintEdit};
pub use relocate::address_in_copy;
pub use rule::{DatePeriod, RuleEdit, When};
pub use selection::{go_to, is_within, selected};
pub use sheet_right::AllowedAction;
pub use slicer::{SlicerFields, SlicerSettings};
pub use source::{CitationNote, CitationStyle, SourceFields, SourceType};
pub use spelling::{Hints, Misspelling, misspellings};
pub use styling::{StyleSettings, StyleTarget};
pub use surface::{items, overview, read, search_text};
pub use table::{TableSettings, Total};
pub use validation::{Allow, Compare, OnError, ValidationEdit};
