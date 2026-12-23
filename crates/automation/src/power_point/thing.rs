//! Объекты PowerPoint, которые видит макрос.

use std::cell::Cell;
use std::rc::Rc;

use ro_basic::value::{Foreign, Value};
use ro_slides::{CommentId, LayoutId, ShapeId, SlideId, TextPlace};

/// Фигура на слайде, макете или образце.
pub(super) type At = (SlideId, ShapeId);

/// Где лежит текст.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Home {
    Place(TextPlace),
    /// Заметки докладчика: у них нет оформления.
    Notes(SlideId),
}

impl From<At> for Home {
    fn from((slide, shape): At) -> Self {
        Self::Place(TextPlace::new(slide, shape))
    }
}

/// Начало и длина в знаках; абзацы разделяет один знак. `None` — весь текст,
/// каким бы он ни стал. После собственной правки отрезок меняется вместе с ней.
#[derive(Debug, Clone, Default)]
pub(super) struct Extent(pub Rc<Cell<Option<(usize, usize)>>>);

impl Extent {
    pub fn new(start: usize, end: usize) -> Self {
        Self(Rc::new(Cell::new(Some((start, end)))))
    }
}

impl PartialEq for Extent {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

/// Часть текста, на которую делят отрезок.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unit {
    Character,
    Word,
    Sentence,
    Paragraph,
    Run,
}

/// У чего есть заливка.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Painted {
    Shape(At),
    Cell(TextPlace),
    Background(SlideId),
    Text(Home, Extent),
}

/// У чего есть линия. У ячейки сторона: слева, сверху, справа, снизу.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Stroke {
    Shape(At),
    Border(TextPlace, usize),
}

/// Чей цвет меняют.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Tint {
    Front(Painted),
    Back(Painted),
    Line(Stroke),
}

/// Что открывает щелчок.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Clicked {
    Shape(At),
    Text(Home, Extent),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Thing {
    Application,
    Presentations,
    Presentation,
    Window,
    View,
    Selection,
    PageSetup,
    Properties,
    Property(ro_slides::properties::Property),
    Slides,
    Slide(SlideId),
    SlideRange(Rc<[SlideId]>),
    Sections,
    Masters,
    Master(usize),
    Layouts(usize),
    Layout(LayoutId),
    NotesPage(SlideId),
    NotesShapes(SlideId),
    NotesShape(SlideId),
    /// Эскиз слайда на странице заметок.
    NotesPicture(SlideId),
    /// `PlaceholderFormat` страницы заметок: номер вида.
    NotesFormat(i32),
    Background(SlideId),
    Transition(SlideId),
    Comments(SlideId),
    Comment(SlideId, CommentId),
    Shapes(SlideId),
    Placeholders(SlideId),
    Shape(At),
    ShapeRange(SlideId, Rc<[ShapeId]>),
    Placeholder(At),
    Fill(Painted),
    Line(Stroke),
    Color(Tint),
    Shadow(At),
    /// `true` — в виде `TextFrame2`: у него другие единицы и номера.
    TextFrame(Home, bool),
    Text(Home, Extent),
    /// Тот же отрезок, поделённый на части: их число и номера свои.
    Pieces(Home, Extent, Unit),
    Font(Home, Extent),
    ParagraphFormat(Home, Extent),
    Bullet(Home, Extent),
    Actions(Clicked),
    Action(Clicked),
    Link(Clicked),
    Table(At),
    Rows(At),
    Row(At, usize),
    Columns(At),
    Column(At, usize),
    /// Ячейки строки.
    Cells(At, usize),
    Cell(TextPlace),
    CellShape(TextPlace),
    Borders(TextPlace),
}

impl Foreign for Thing {
    fn class(&self) -> &str {
        match self {
            Self::Application => "Application",
            Self::Presentations => "Presentations",
            Self::Presentation => "Presentation",
            Self::Window => "DocumentWindow",
            Self::View => "View",
            Self::Selection => "Selection",
            Self::PageSetup => "PageSetup",
            Self::Properties => "DocumentProperties",
            Self::Property(_) => "DocumentProperty",
            Self::Slides => "Slides",
            Self::Slide(_) => "Slide",
            Self::SlideRange(_) | Self::NotesPage(_) => "SlideRange",
            Self::Sections => "SectionProperties",
            Self::Masters => "Designs",
            Self::Master(_) => "Master",
            Self::Layouts(_) => "CustomLayouts",
            Self::Layout(_) => "CustomLayout",
            Self::Background(_) => "ShapeRange",
            Self::Transition(_) => "SlideShowTransition",
            Self::Comments(_) => "Comments",
            Self::Comment(..) => "Comment",
            Self::Shapes(_) | Self::NotesShapes(_) => "Shapes",
            Self::Placeholders(_) => "Placeholders",
            Self::Shape(_) | Self::NotesShape(_) | Self::NotesPicture(_) | Self::CellShape(_) => {
                "Shape"
            }
            Self::ShapeRange(..) => "ShapeRange",
            Self::Placeholder(_) | Self::NotesFormat(_) => "PlaceholderFormat",
            Self::Fill(_) => "FillFormat",
            Self::Line(_) => "LineFormat",
            Self::Color(_) => "ColorFormat",
            Self::Shadow(_) => "ShadowFormat",
            Self::TextFrame(_, false) => "TextFrame",
            Self::TextFrame(_, true) => "TextFrame2",
            Self::Text(..) | Self::Pieces(..) => "TextRange",
            Self::Font(..) => "Font",
            Self::ParagraphFormat(..) => "ParagraphFormat",
            Self::Bullet(..) => "BulletFormat",
            Self::Actions(_) => "ActionSettings",
            Self::Action(_) => "ActionSetting",
            Self::Link(_) => "Hyperlink",
            Self::Table(_) => "Table",
            Self::Rows(_) => "Rows",
            Self::Row(..) => "Row",
            Self::Columns(_) => "Columns",
            Self::Column(..) => "Column",
            Self::Cells(..) => "CellRange",
            Self::Cell(_) => "Cell",
            Self::Borders(_) => "Borders",
        }
    }

    fn is_same(&self, other: &dyn Foreign) -> bool {
        let other: &dyn std::any::Any = other;
        other.downcast_ref::<Self>() == Some(self)
    }
}

impl Thing {
    pub fn value(self) -> Value {
        Value::object(self)
    }
}
