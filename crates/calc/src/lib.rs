//! Движок формул Excel.
//!
//! Разбор, вычисление, граф зависимостей и пересчёт разделены по модулям.
//! Приложение, CLI, MCP и проверка предложений ИИ вызывают один и тот же код.

mod address;
mod book;
pub mod catalog;
pub mod coerce;
mod cube;
pub mod datetime;
mod eval;
pub mod format;
mod functions;
pub mod numeric;
pub mod order;
mod rich;
pub mod syntax;
mod value;

pub use address::{
    Area, Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range, SheetId, column_name, parse_column,
};
pub use book::{
    Book, BookError, BookLink, CalculationMode, CalculationState, CellView, DefinedName,
    DetachedSheet, Displaced, Formula, FormulaKind, LinkKind, LinkedName, LinkedRanges,
    LinkedSheet, PivotData, PivotPlaceKey, PivotSpot, Recalculation, Reordered, Settings,
    SheetData, StoredCell, Table, TableChange, TableColumn, TableUndo, ValueSource, follow_tables,
    link_specs, map_books,
};
pub use cube::{Cube, CubeArgument, CubeMember, CubeOrder};
pub use eval::{Environment, Lambda, TextPlatform, worksheet_function};
pub use functions::{Criterion, Relation, is_implemented};
pub use rich::{Annotation, Rich, ValueFormat};
pub use value::{Array, ErrorKind, Value, general_text};
