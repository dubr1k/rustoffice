//! Одна схема команды в палитре, меню приложения и меню документа.
//! Сравниваем команды, поэтому язык и сочетания клавиш не влияют на выбор.

use ro_pdf::AnnotationKind;
use ro_sheets::VerticalAlign;
use ro_shell::{
    Action, Align, Command, ExportFormat, Line, ListKind, Panel,
    actions::{CellAction, ChartAction, PageAction, SlideAction},
};
use ro_slides::{Edge, Order};
use ro_view_kit::Icon;
use ro_writer::LayoutEdit;

pub(crate) fn command(command: &Command) -> Option<Icon> {
    use Command as C;
    use ExportFormat as F;
    Some(match command {
        C::New(kind) => super::kind_look(*kind).0,
        C::Open => Icon::Open,
        C::Save | C::SaveAs | C::SaveAsTemplate => Icon::Save,
        C::Print => Icon::Print,
        C::Versions | C::EditJournal => Icon::History,
        C::ReviewSettings | C::ReviewTools => Icon::Rewrite,
        C::Discussion => Icon::Note,
        C::Close | C::CloseWindow => Icon::Close,
        C::Cut => Icon::Cut,
        C::Copy => Icon::Copy,
        C::Paste | C::PastePlain => Icon::Paste,
        C::Find => Icon::Search,
        C::Palette => Icon::Keyboard,
        C::WordCount => Icon::ChartBars,
        C::Toggle(Panel::Outline) => Icon::Outline,
        C::Toggle(Panel::Inspector) => Icon::Inspector,
        C::Toggle(Panel::Assistant) => Icon::Assistant,
        C::Toggle(Panel::Macros) => Icon::SourceCode,
        C::Focus => Icon::Frame,
        C::Updates => Icon::History,
        C::EditorTint => Icon::Paint,
        C::ShowPages => Icon::SplitView,
        C::StartShow | C::StartShowHere => Icon::Play,
        C::StartPresenter => Icon::Presenter,
        C::SortSlides => Icon::Sorter,
        C::InsertRecording | C::RecordShow => Icon::Film,
        C::Pen => Icon::Pen,
        C::EditPage => Icon::Rewrite,
        C::Redact => Icon::Redact,
        C::Recognize | C::RecognizeAll => Icon::Recognize,
        C::InsertImage | C::ReplaceImage | C::Export(F::Images | F::Jpeg) => Icon::Image,
        C::EditLink => Icon::Link,
        C::EditNote(_) | C::AddComment | C::Export(F::Annotations) => Icon::Note,
        C::InsertEquation => Icon::Function,
        C::NewStyle => Icon::NewStyle,
        C::JoinFile(ro_documents::Joining::Compare) => Icon::SplitView,
        C::JoinFile(ro_documents::Joining::Combine) => Icon::Layers,
        C::FilterCalendar | C::FilterRule => Icon::Filter,
        C::Export(F::Pdf | F::FlatPdf | F::Archive) => Icon::Page,
        C::Export(F::Word | F::Rtf | F::Txt) => Icon::Text,
        C::Export(F::Excel | F::ExcelTable | F::Csv | F::Tsv | F::Binary) => Icon::Table,
        C::Export(F::PowerPoint | F::PowerPointText) => Icon::Slide,
        C::Edit(action) => return edit(action),
        _ => return None,
    })
}

fn edit(action: &Action) -> Option<Icon> {
    use Action as A;
    use CellAction as Cell;
    use SlideAction as Slide;
    Some(match action {
        A::Undo => Icon::Undo,
        A::Redo => Icon::Redo,
        A::Underline => Icon::Underline,
        A::Strike => Icon::Strike,
        A::Align(Align::Justify) => Icon::Justify,
        A::List(ListKind::Bullets) => Icon::Bullets,
        A::List(ListKind::Numbers) => Icon::Numbers,
        A::ResolveRevision(true) | A::ResolveAll(true) => Icon::Check,
        A::ResolveRevision(false) | A::ResolveAll(false) => Icon::Close,
        A::NextRevision { back: true } => Icon::ArrowLeft,
        A::NextRevision { back: false } => Icon::Arrow,
        A::Insert(Line::Rows) => Icon::RowAbove,
        A::Insert(Line::Columns) => Icon::ColumnLeft,
        A::Remove(Line::Rows) => Icon::DeleteRow,
        A::Remove(Line::Columns) => Icon::DeleteColumn,
        A::Sort { descending: false } => Icon::SortAscending,
        A::Sort { descending: true } => Icon::SortDescending,
        A::FilterByCell
        | A::FilterBySelection
        | A::FilterByMonth
        | A::FilterByQuarter
        | A::FilterByYear => Icon::Filter,
        A::Fill => Icon::Fill,
        A::Cells(Cell::Wrap) => Icon::Wrap,
        A::Cells(Cell::Merge { .. }) | A::Layout(LayoutEdit::MergeCells) => Icon::Merge,
        A::Cells(Cell::Split) | A::Layout(LayoutEdit::SplitCell) => Icon::SplitCell,
        A::Cells(Cell::AddTable) | A::Slide(Slide::Table(..)) => Icon::Table,
        A::Layout(LayoutEdit::TableBorders(true)) => Icon::Borders,
        A::Layout(LayoutEdit::RemoveTable) => Icon::DeleteTable,
        A::Chart(ChartAction::Add(kind)) => crate::inspector::chart::kind_icon(*kind),
        A::ToggleHidden => Icon::Hidden,
        A::Page(PageAction::Turn(1)) => Icon::Turn,
        A::Page(PageAction::Turn(3)) => Icon::TurnLeft,
        A::Page(PageAction::Shift(-1))
        | A::Slide(Slide::Shift(-1) | Slide::ShiftSection(_, -1)) => Icon::ArrowUp,
        A::Page(PageAction::Shift(1)) | A::Slide(Slide::Shift(1) | Slide::ShiftSection(_, 1)) => {
            Icon::ArrowDown
        }
        A::Page(PageAction::AddBlank) | A::Slide(Slide::Add(_) | Slide::AddLayout) => Icon::Plus,
        A::Page(PageAction::Remove)
        | A::Slide(Slide::Remove | Slide::RemoveLayout | Slide::RemoveSection(_)) => Icon::Minus,
        A::Align(Align::Start) | A::Slide(Slide::Align(Edge::Left)) => Icon::AlignStart,
        A::Align(Align::Center) | A::Slide(Slide::Align(Edge::Center)) => Icon::AlignCenter,
        A::Align(Align::End) | A::Slide(Slide::Align(Edge::Right)) => Icon::AlignEnd,
        A::Cells(Cell::Vertical(VerticalAlign::Top)) | A::Slide(Slide::Align(Edge::Top)) => {
            Icon::TextTop
        }
        A::Cells(Cell::Vertical(VerticalAlign::Center)) | A::Slide(Slide::Align(Edge::Middle)) => {
            Icon::TextMiddle
        }
        A::Cells(Cell::Vertical(VerticalAlign::Bottom)) | A::Slide(Slide::Align(Edge::Bottom)) => {
            Icon::TextBottom
        }
        A::Slide(Slide::Order(value)) => order(*value),
        A::Slide(Slide::Distribute(true)) => Icon::DistributeAcross,
        A::Slide(Slide::Distribute(false)) => Icon::DistributeDown,
        A::Slide(Slide::Group) => Icon::Group,
        A::Slide(Slide::Ungroup) => Icon::Ungroup,
        A::Slide(Slide::Duplicate | Slide::DuplicateLayout) => Icon::Copy,
        A::Slide(Slide::TextBox) => Icon::Text,
        A::Slide(Slide::Arrow) => Icon::Arrow,
        A::Annotate(kind) => return annotation(*kind),
        _ => return None,
    })
}

pub(crate) fn annotation(kind: AnnotationKind) -> Option<Icon> {
    Some(match kind {
        AnnotationKind::Highlight => Icon::Highlight,
        AnnotationKind::Underline => Icon::Underline,
        AnnotationKind::Strikeout => Icon::Strike,
        AnnotationKind::Rectangle => Icon::Frame,
        AnnotationKind::Note => Icon::Note,
        AnnotationKind::TextBox => Icon::Text,
        AnnotationKind::Redaction => Icon::Redact,
        AnnotationKind::Ink => Icon::Pen,
        AnnotationKind::Stamp => Icon::Image,
        AnnotationKind::Other => return None,
    })
}

pub(crate) fn order(value: Order) -> Icon {
    match value {
        Order::Front => Icon::Front,
        Order::Forward => Icon::Forward,
        Order::Backward => Icon::Backward,
        Order::Back => Icon::Back,
    }
}
