//! Редактор таблиц. Вычисления выполняет `ro-calc`, здесь листы, оформление,
//! диаграммы, ввод пользователя и обратимые правки.

mod analysis;
mod anchors;
mod autofill;
mod book_links;
mod border;
mod chart;
mod clip;
mod commands;
mod comment;
mod conditional;
mod error;
mod external;
mod figure;
mod filter;
mod format;
mod goal;
mod input;
mod joint;
mod lines;
mod link;
mod linked;
mod merge;
mod operation;
mod pasted;
mod picture;
mod pivot;
mod print;
mod protection;
mod references;
mod scatter;
mod scenario;
mod selection;
mod series;
mod sheet_list;
mod slicer;
mod sort;
mod structure;
mod table;
mod transform;
mod validation;
mod view;
mod workbook;

pub use analysis::{
    CubeLink, Loaded, Look as GridLook, ModelRefresh, NoAccess, QueryAccess, QueryGrid, QueryRun,
};
pub use anchors::{move_corners, move_split};
pub use book_links::SourceBook;
pub use border::{BorderLine, BorderSides, CellBorder, CellBorders};
pub use chart::{
    ChartAnchor, ChartEdit, ChartId, ChartObject, Corner, Placement, SeriesIn, SourcePoint,
};
pub use clip::CellClip;
pub use comment::{CommentEdit, SheetComment};
pub use conditional::{
    BarLook, Bound, BoundKind, Comparison, Condition, ConditionalRule, DataBar, Highlights,
    IconLook, IconRule, IconSet, Look, Period, RuleFormat, ScaleStop, TextMatch, operand,
    operand_text, rule_formula,
};
pub use error::EditError;
pub use external::{
    Connection, ConnectionKind, DataModel, DataSources, ModelRelation, Query, QueryLoad,
    StoredModel, StoredTables,
};
pub use figure::{FigureEdit, FigureId, SheetFigure};
pub use filter::{
    ColumnFilter, DateGroup, FilterChange, FilterKind, Join, RowFilter, Test, Top, folded,
    quarter_months,
};
pub use format::{CellFormat, HorizontalAlign, NumberFormat, StyleId, VerticalAlign};
pub use goal::{Found, Goal};
pub use input::{Entry, parse_entry};
pub use lines::SheetLine;
pub use link::{Hyperlink, LinkTarget};
pub use operation::{Content, Operation};
pub use pasted::{PastedCell, PastedLook};
pub use picture::{PictureData, PictureEdit, PictureId, SheetPicture};
pub use pivot::{
    DatePart, GroupBy, LineKind, NumberSteps, PeriodUnit, PivotBase, PivotCaptions, PivotCube,
    PivotEdit, PivotField, PivotForm, PivotGroup, PivotId, PivotItem, PivotLine, PivotNeighbour,
    PivotOrder, PivotPeriod, PivotPlace, PivotRecords, PivotRule, PivotShow, PivotSource,
    PivotSpec, PivotTable, PivotTest, PivotTop, PivotTotal, PivotValue, PivotValueSpec,
    SharedItems,
};
pub use print::{BandFields, BandRun, Paper, PrintScale, PrintSetup, band_sections};
pub use protection::{BookProtection, SheetProtection, SheetRight};
pub use references::{SheetRule, rewrite_formula, rewrite_name};
pub use ro_charts as charts;
pub use ro_comments::{CommentId, Remark, Signature, Thread, ThreadEdit};
pub use ro_figures as figures;
pub use ro_properties as properties;
pub use ro_protection::{Algorithm, Lock, Owner};
pub use ro_shapes as shapes;
pub use scatter::{places, scatter};
pub use scenario::Scenario;
pub use selection::Selection;
pub use series::{DateUnit, SeriesKind};
pub use sheet_list::{SheetContent, rewrite_table_formula};
pub use slicer::{Slicer, SlicerEdit, SlicerId, SlicerItem};
pub use sort::{SortArea, SortBarrier, SortKey, Sorted};
pub use structure::{LockScope, Removed, Renamed, StructureChange, StructureLock};
pub use table::{
    ColumnTotal, OldTable, Place as TablePlace, SheetTable, TableEdit, TableLook, TableStyle,
    ThemeColors, TotalKind,
};
pub use transform::{
    Aggregate, ConvertColumn, DataKind, SplitColumn, Transform, TransformFilter, TransformResult,
    TransformTest, TransformTotal,
};
pub use validation::{
    Choice, Criterion, Message, Quantity, Severity, Validation, list_source, validation_limit,
    validation_limit_text,
};
pub use view::ShownCell;
pub use workbook::{SheetLayout, SheetVisibility, Workbook};

pub type SheetsSession = ro_session::Session<Workbook>;
pub type SheetsTransaction = ro_session::Transaction<Workbook>;
