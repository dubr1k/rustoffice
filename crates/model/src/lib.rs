//! Модель данных книги, аналог Power Pivot.
//!
//! [`Model`] описывает таблицы, связи, вычисляемые столбцы и меры. [`Dataset`]
//! хранит загруженные столбцы со словарями и вычисляет DAX. Пакет не знает о
//! листах и файлах: данные приходят готовыми таблицами [`SourceTable`].

mod context;
mod dataset;
mod definition;
mod eval;
mod fault;
mod functions;
mod mdx;
mod pivot;
mod report;
mod scalar;
pub mod syntax;

pub use dataset::{Dataset, Limits, SourceColumn, SourceTable};
pub use definition::{
    CalculatedColumn, Kpi, Measure, Model, ModelTable, PlacedReport, Relation, SortedColumn,
    TableSource,
};
pub use eval::{Answer, AnswerColumn};
pub use fault::Fault;
pub use functions::names as function_names;
pub use mdx::{KpiPart, Member, MemberFault, MemberOrder};
pub use pivot::{ModelField, PivotAnswer, PivotQuery};
pub use report::{Grid, Report, ReportField, ReportFilter, ReportValue};
pub use scalar::{Kind, Scalar};
