//! Значки окна. Заданы линиями на сетке 16×16, поэтому чётко видны при любом
//! масштабе и принимают цвет темы.

mod arrange;
mod drawing;
mod graphs;
mod layout;

use egui::{Color32, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Paste,
    Copy,
    Cut,
    Crop,
    Filter,
    Link,
    Print,
    Plus,
    Minus,
    Close,
    Open,
    Save,
    History,
    Undo,
    Redo,
    Search,
    Keyboard,
    Outline,
    Inspector,
    Assistant,
    ChevronUp,
    ChevronDown,
    ChevronRight,
    AlignStart,
    AlignCenter,
    AlignEnd,
    Justify,
    Bullets,
    Numbers,
    Play,
    Note,
    Highlight,
    Frame,
    FitPage,
    FitWidth,
    FitHeight,
    Image,
    Recognize,
    /// Поворот страницы по часовой стрелке.
    Turn,
    Function,
    Check,
    Warning,
    Fill,
    /// Заливка ячеек.
    Paint,
    /// Цвет букв.
    Letter,
    Hidden,
    SourceCode,
    SplitView,
    Preview,
    ParagraphStyles,
    NewStyle,
    Text,
    Table,
    Slide,
    Mark,
    Page,
    Dots,
    Send,
    Stop,
    /// Границы ячеек.
    Borders,
    /// Перенос текста в ячейке.
    Wrap,
    /// Объединение ячеек.
    Merge,
    /// Сетка слайдов.
    Sorter,
    /// Экран докладчика.
    Presenter,
    /// Звук и видео.
    Film,
    /// Готовые фигуры.
    Shapes,
    /// Поле, значение которого считает документ.
    Field,
    /// Слои и порядок.
    Layers,
    /// Контур.
    Pen,
    /// Правка самой страницы.
    Rewrite,
    /// Избранное.
    Star,
    Chart,
    // Текст, таблицы и рисунки.
    TextTop,
    TextMiddle,
    TextBottom,
    Header,
    Footer,
    Landscape,
    RowAbove,
    RowBelow,
    ColumnLeft,
    ColumnRight,
    DeleteRow,
    DeleteColumn,
    DeleteTable,
    MergeDown,
    SplitCell,
    FlipHorizontal,
    FlipVertical,
    InlineImage,
    ImageLeft,
    ImageRight,
    ImageFront,
    ImageBehind,
    // Диаграммы и схемы.
    ChartBars,
    ChartLine,
    ChartArea,
    ChartPie,
    ChartScatter,
    ChartBubble,
    ChartRadar,
    ChartStock,
    Process,
    Cycle,
    Hierarchy,
    // Направления, пометки и инструменты рисования.
    TurnLeft,
    Oval,
    Arrow,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowUpRight,
    ArrowDownRight,
    ArrowDownLeft,
    ArrowUpLeft,
    Line,
    Underline,
    Strike,
    Redact,
    Eraser,
    Ruler,
    Polygon,
    // Порядок, интервалы и сортировка.
    Front,
    Forward,
    Backward,
    Back,
    DistributeAcross,
    DistributeDown,
    SortAscending,
    SortDescending,
    Group,
    Ungroup,
}

enum Part {
    Line(&'static [(f32, f32)]),
    Box(f32, f32, f32, f32, f32),
    /// Вспомогательный контур, относительно которого видно смещение.
    Guide(f32, f32, f32, f32, f32),
    Circle(f32, f32, f32),
    Dot(f32, f32, f32),
}

use Part::{Box, Circle, Dot, Line};

impl Icon {
    fn parts(self) -> &'static [Part] {
        match self {
            Self::TextTop => layout::TEXT_TOP,
            Self::TextMiddle => layout::TEXT_MIDDLE,
            Self::TextBottom => layout::TEXT_BOTTOM,
            Self::Header => layout::HEADER,
            Self::Footer => layout::FOOTER,
            Self::Landscape => layout::LANDSCAPE,
            Self::RowAbove => layout::ROW_ABOVE,
            Self::RowBelow => layout::ROW_BELOW,
            Self::ColumnLeft => layout::COLUMN_LEFT,
            Self::ColumnRight => layout::COLUMN_RIGHT,
            Self::DeleteRow => layout::DELETE_ROW,
            Self::DeleteColumn => layout::DELETE_COLUMN,
            Self::DeleteTable => layout::DELETE_TABLE,
            Self::MergeDown => layout::MERGE_DOWN,
            Self::SplitCell => layout::SPLIT_CELL,
            Self::FlipHorizontal => layout::FLIP_HORIZONTAL,
            Self::FlipVertical => layout::FLIP_VERTICAL,
            Self::InlineImage => layout::INLINE_IMAGE,
            Self::ImageLeft => layout::IMAGE_LEFT,
            Self::ImageRight => layout::IMAGE_RIGHT,
            Self::ImageFront => layout::IMAGE_FRONT,
            Self::ImageBehind => layout::IMAGE_BEHIND,
            Self::ChartBars => graphs::CHART_BARS,
            Self::ChartLine => graphs::CHART_LINE,
            Self::ChartArea => graphs::CHART_AREA,
            Self::ChartPie => graphs::CHART_PIE,
            Self::ChartScatter => graphs::CHART_SCATTER,
            Self::ChartBubble => graphs::CHART_BUBBLE,
            Self::ChartRadar => graphs::CHART_RADAR,
            Self::ChartStock => graphs::CHART_STOCK,
            Self::Process => graphs::PROCESS,
            Self::Cycle => graphs::CYCLE,
            Self::Hierarchy => graphs::HIERARCHY,
            Self::TurnLeft => drawing::TURN_LEFT,
            Self::Oval => drawing::OVAL,
            Self::Arrow => drawing::ARROW,
            Self::ArrowUp => drawing::ARROW_UP,
            Self::ArrowDown => drawing::ARROW_DOWN,
            Self::ArrowLeft => drawing::ARROW_LEFT,
            Self::ArrowUpRight => drawing::ARROW_UP_RIGHT,
            Self::ArrowDownRight => drawing::ARROW_DOWN_RIGHT,
            Self::ArrowDownLeft => drawing::ARROW_DOWN_LEFT,
            Self::ArrowUpLeft => drawing::ARROW_UP_LEFT,
            Self::Line => drawing::LINE,
            Self::Underline => drawing::UNDERLINE,
            Self::Strike => drawing::STRIKE,
            Self::Redact => drawing::REDACT,
            Self::Eraser => drawing::ERASER,
            Self::Ruler => drawing::RULER,
            Self::Polygon => drawing::POLYGON,
            Self::Front => arrange::FRONT,
            Self::Forward => arrange::FORWARD,
            Self::Backward => arrange::BACKWARD,
            Self::Back => arrange::BACK,
            Self::DistributeAcross => arrange::DISTRIBUTE_ACROSS,
            Self::DistributeDown => arrange::DISTRIBUTE_DOWN,
            Self::SortAscending => arrange::SORT_ASCENDING,
            Self::SortDescending => arrange::SORT_DESCENDING,
            Self::Group => arrange::GROUP,
            Self::Ungroup => arrange::UNGROUP,
            Self::Paste => &[
                Box(3., 3., 13., 14., 1.),
                Box(6., 1., 10., 4., 0.6),
                Line(&[(6., 7.), (10., 7.)]),
                Line(&[(6., 10.), (9., 10.)]),
            ],
            Self::Copy => &[
                Box(6., 5., 14., 14., 1.),
                Line(&[(4., 11.), (2., 11.), (2., 2.), (10., 2.), (10., 3.)]),
            ],
            Self::Crop => &[
                Line(&[(3.5, 1.), (3.5, 12.5), (15., 12.5)]),
                Line(&[(1., 3.5), (12.5, 3.5), (12.5, 15.)]),
            ],
            Self::Cut => &[
                Circle(4., 12., 2.),
                Circle(12., 12., 2.),
                Line(&[(5., 10.), (13., 2.)]),
                Line(&[(11., 10.), (3., 2.)]),
            ],
            Self::Filter => &[Line(&[
                (1., 2.),
                (15., 2.),
                (9., 8.),
                (9., 13.),
                (7., 14.),
                (7., 8.),
                (1., 2.),
            ])],
            Self::Link => &[
                Line(&[(5., 7.), (2., 10.), (2., 13.), (5., 14.), (9., 10.)]),
                Line(&[(7., 6.), (11., 2.), (14., 3.), (14., 6.), (11., 9.)]),
                Line(&[(5., 11.), (11., 5.)]),
            ],
            Self::Print => &[
                Box(4., 9., 12., 14., 0.5),
                Line(&[
                    (3., 11.),
                    (1., 11.),
                    (1., 5.),
                    (15., 5.),
                    (15., 11.),
                    (13., 11.),
                ]),
                Line(&[(4., 4.), (4., 1.), (12., 1.), (12., 4.)]),
            ],
            Self::Plus => &[
                Line(&[(8.0, 3.0), (8.0, 13.0)]),
                Line(&[(3.0, 8.0), (13.0, 8.0)]),
            ],
            Self::Chart => &[
                Line(&[(2.5, 2.5), (2.5, 13.5), (13.5, 13.5)]),
                Box(4.5, 8.0, 6.5, 13.5, 0.0),
                Box(7.5, 4.0, 9.5, 13.5, 0.0),
                Box(10.5, 6.5, 12.5, 13.5, 0.0),
            ],
            Self::Minus => &[Line(&[(3.0, 8.0), (13.0, 8.0)])],
            Self::Close => &[
                Line(&[(4.0, 4.0), (12.0, 12.0)]),
                Line(&[(12.0, 4.0), (4.0, 12.0)]),
            ],
            Self::Open => &[Line(&[
                (2.0, 13.0),
                (2.0, 3.5),
                (6.0, 3.5),
                (7.5, 5.5),
                (13.0, 5.5),
                (13.0, 7.5),
                (14.5, 7.5),
                (12.5, 13.0),
                (2.0, 13.0),
                (4.0, 7.5),
                (13.0, 7.5),
            ])],
            Self::Save => &[
                Line(&[
                    (2.5, 2.5),
                    (11.0, 2.5),
                    (13.5, 5.0),
                    (13.5, 13.5),
                    (2.5, 13.5),
                    (2.5, 2.5),
                ]),
                Line(&[(5.0, 2.5), (5.0, 6.0), (10.0, 6.0), (10.0, 2.5)]),
                Line(&[(4.5, 13.5), (4.5, 9.0), (11.5, 9.0), (11.5, 13.5)]),
            ],
            Self::History => &[
                Line(&[(1.4, 2.4), (1.4, 6.1), (5.1, 6.1)]),
                Line(&[
                    (1.6, 5.9),
                    (2.6, 4.),
                    (4.1, 2.6),
                    (6., 1.7),
                    (8.2, 1.4),
                    (10.6, 1.9),
                    (12.6, 3.2),
                    (14., 5.3),
                    (14.6, 8.),
                    (14., 10.6),
                    (12.5, 12.7),
                    (10.4, 14.1),
                    (8., 14.6),
                    (5.4, 14.1),
                    (3.3, 12.6),
                    (2., 10.5),
                ]),
                Line(&[(8., 4.5), (8., 8.1), (10.6, 9.8)]),
            ],
            Self::Undo => &[
                Line(&[(6.0, 3.0), (3.0, 6.0), (6.0, 9.0)]),
                Line(&[
                    (3.0, 6.0),
                    (10.0, 6.0),
                    (12.5, 7.2),
                    (13.2, 9.5),
                    (12.5, 11.8),
                    (10.0, 13.0),
                    (6.0, 13.0),
                ]),
            ],
            Self::Redo => &[
                Line(&[(10.0, 3.0), (13.0, 6.0), (10.0, 9.0)]),
                Line(&[
                    (13.0, 6.0),
                    (6.0, 6.0),
                    (3.5, 7.2),
                    (2.8, 9.5),
                    (3.5, 11.8),
                    (6.0, 13.0),
                    (10.0, 13.0),
                ]),
            ],
            Self::Search => &[Circle(7.0, 7.0, 4.2), Line(&[(10.2, 10.2), (13.5, 13.5)])],
            Self::Keyboard => &[
                Box(1., 3., 15., 13., 1.5),
                Dot(3.5, 5.75, 0.75),
                Dot(6.5, 5.75, 0.75),
                Dot(9.5, 5.75, 0.75),
                Dot(12.5, 5.75, 0.75),
                Dot(5., 8., 0.75),
                Dot(8., 8., 0.75),
                Dot(11., 8., 0.75),
                Line(&[(5., 10.5), (11., 10.5)]),
            ],
            Self::Outline => &[
                Box(2.0, 3.0, 14.0, 13.0, 1.5),
                Line(&[(6.0, 3.0), (6.0, 13.0)]),
            ],
            Self::Inspector => &[
                Box(2.0, 3.0, 14.0, 13.0, 1.5),
                Line(&[(10.0, 3.0), (10.0, 13.0)]),
            ],
            Self::Assistant => &[
                Line(&[
                    (7.0, 2.5),
                    (8.4, 6.6),
                    (12.5, 8.0),
                    (8.4, 9.4),
                    (7.0, 13.5),
                    (5.6, 9.4),
                    (1.5, 8.0),
                    (5.6, 6.6),
                    (7.0, 2.5),
                ]),
                Line(&[(12.8, 2.0), (12.8, 5.0)]),
                Line(&[(11.3, 3.5), (14.3, 3.5)]),
            ],
            Self::ChevronUp => &[Line(&[(4.0, 10.0), (8.0, 6.0), (12.0, 10.0)])],
            Self::ChevronDown => &[Line(&[(4.5, 6.5), (8.0, 10.0), (11.5, 6.5)])],
            Self::ChevronRight => &[Line(&[(6.5, 4.5), (10.0, 8.0), (6.5, 11.5)])],
            Self::AlignStart => &[
                Line(&[(2.5, 4.0), (13.5, 4.0)]),
                Line(&[(2.5, 8.0), (9.5, 8.0)]),
                Line(&[(2.5, 12.0), (12.0, 12.0)]),
            ],
            Self::AlignCenter => &[
                Line(&[(2.5, 4.0), (13.5, 4.0)]),
                Line(&[(4.5, 8.0), (11.5, 8.0)]),
                Line(&[(3.5, 12.0), (12.5, 12.0)]),
            ],
            Self::AlignEnd => &[
                Line(&[(2.5, 4.0), (13.5, 4.0)]),
                Line(&[(6.5, 8.0), (13.5, 8.0)]),
                Line(&[(4.0, 12.0), (13.5, 12.0)]),
            ],
            Self::Justify => &[
                Line(&[(2.5, 4.0), (13.5, 4.0)]),
                Line(&[(2.5, 8.0), (13.5, 8.0)]),
                Line(&[(2.5, 12.0), (13.5, 12.0)]),
            ],
            Self::Bullets => &[
                Dot(3.0, 4.0, 1.2),
                Dot(3.0, 8.0, 1.2),
                Dot(3.0, 12.0, 1.2),
                Line(&[(6.0, 4.0), (13.5, 4.0)]),
                Line(&[(6.0, 8.0), (13.5, 8.0)]),
                Line(&[(6.0, 12.0), (13.5, 12.0)]),
            ],
            Self::Numbers => &[
                Line(&[(2.4, 3.2), (3.4, 2.5), (3.4, 6.0)]),
                Line(&[(2.2, 10.6), (3.8, 10.4), (2.2, 13.4), (4.0, 13.4)]),
                Line(&[(6.5, 4.0), (13.5, 4.0)]),
                Line(&[(6.5, 8.0), (13.5, 8.0)]),
                Line(&[(6.5, 12.0), (13.5, 12.0)]),
            ],
            Self::Play => &[Line(&[(5.0, 3.0), (13.0, 8.0), (5.0, 13.0), (5.0, 3.0)])],
            Self::Note => &[Line(&[
                (2.5, 3.0),
                (13.5, 3.0),
                (13.5, 11.0),
                (8.0, 11.0),
                (5.0, 14.0),
                (5.0, 11.0),
                (2.5, 11.0),
                (2.5, 3.0),
            ])],
            Self::Highlight => &[
                Line(&[
                    (4.0, 9.0),
                    (10.0, 3.0),
                    (13.0, 6.0),
                    (7.0, 12.0),
                    (4.0, 12.0),
                    (4.0, 9.0),
                ]),
                Line(&[(2.5, 14.0), (13.5, 14.0)]),
            ],
            Self::Presenter => &[
                Box(1.5, 2.5, 14.5, 9.0, 1.0),
                Circle(8.0, 10.8, 1.6),
                Line(&[(4.8, 14.5), (5.6, 13.0), (10.4, 13.0), (11.2, 14.5)]),
            ],
            Self::Film => &[
                Box(2.0, 3.5, 14.0, 12.5, 1.2),
                Line(&[(6.5, 5.8), (6.5, 10.2), (10.3, 8.0), (6.5, 5.8)]),
            ],
            Self::Shapes => &[Circle(5.5, 5.5, 3.3), Box(7.0, 7.0, 13.5, 13.5, 0.5)],
            Self::Field => &[
                Line(&[(5.0, 3.0), (2.5, 3.0), (2.5, 13.0), (5.0, 13.0)]),
                Line(&[(11.0, 3.0), (13.5, 3.0), (13.5, 13.0), (11.0, 13.0)]),
                Line(&[(5.5, 8.0), (10.5, 8.0)]),
            ],
            Self::Layers => &[
                Line(&[(8.0, 2.5), (14.0, 6.0), (8.0, 9.5), (2.0, 6.0), (8.0, 2.5)]),
                Line(&[(2.0, 9.5), (8.0, 13.0), (14.0, 9.5)]),
            ],
            Self::Star => &[Line(&[
                (8.0, 2.0),
                (9.8, 6.0),
                (14.0, 6.4),
                (10.8, 9.3),
                (11.8, 13.6),
                (8.0, 11.3),
                (4.2, 13.6),
                (5.2, 9.3),
                (2.0, 6.4),
                (6.2, 6.0),
                (8.0, 2.0),
            ])],
            Self::Pen => &[Line(&[
                (3.0, 13.0),
                (3.8, 9.8),
                (10.8, 2.8),
                (13.2, 5.2),
                (6.2, 12.2),
                (3.0, 13.0),
            ])],
            Self::Rewrite => &[
                Line(&[(2.0, 3.5), (10.0, 3.5)]),
                Line(&[(2.0, 7.0), (7.0, 7.0)]),
                Line(&[(2.0, 10.5), (4.5, 10.5)]),
                Line(&[
                    (6.5, 13.5),
                    (7.1, 11.1),
                    (12.4, 5.8),
                    (14.2, 7.6),
                    (8.9, 12.9),
                    (6.5, 13.5),
                ]),
            ],
            Self::Frame => &[Box(2.5, 3.5, 13.5, 12.5, 0.0)],
            Self::FitWidth => &[
                Line(&[(1., 2.), (1., 14.)]),
                Line(&[(15., 2.), (15., 14.)]),
                Line(&[(3., 8.), (13., 8.)]),
                Line(&[(6., 5.), (3., 8.), (6., 11.)]),
                Line(&[(10., 5.), (13., 8.), (10., 11.)]),
            ],
            Self::FitHeight => &[
                Line(&[(2., 1.), (14., 1.)]),
                Line(&[(2., 15.), (14., 15.)]),
                Line(&[(8., 3.), (8., 13.)]),
                Line(&[(5., 6.), (8., 3.), (11., 6.)]),
                Line(&[(5., 10.), (8., 13.), (11., 10.)]),
            ],
            Self::FitPage => &[
                Line(&[(1., 5.), (1., 1.), (5., 1.)]),
                Line(&[(11., 1.), (15., 1.), (15., 5.)]),
                Line(&[(15., 11.), (15., 15.), (11., 15.)]),
                Line(&[(5., 15.), (1., 15.), (1., 11.)]),
                Box(5., 3.5, 11., 12.5, 0.5),
            ],
            Self::Image => &[
                Box(2.5, 3.5, 13.5, 12.5, 1.0),
                Circle(6.0, 6.5, 1.0),
                Line(&[
                    (3.0, 11.5),
                    (6.5, 8.5),
                    (8.5, 10.0),
                    (11.0, 7.5),
                    (13.5, 10.0),
                ]),
            ],
            Self::Recognize => &[
                Line(&[(2.5, 5.0), (2.5, 2.5), (5.0, 2.5)]),
                Line(&[(11.0, 2.5), (13.5, 2.5), (13.5, 5.0)]),
                Line(&[(13.5, 11.0), (13.5, 13.5), (11.0, 13.5)]),
                Line(&[(5.0, 13.5), (2.5, 13.5), (2.5, 11.0)]),
                Line(&[(5.0, 5.5), (11.0, 5.5)]),
                Line(&[(8.0, 5.5), (8.0, 11.0)]),
            ],
            Self::Turn => &[
                Line(&[
                    (12.5, 7.0),
                    (11.2, 4.6),
                    (8.5, 3.5),
                    (5.6, 4.3),
                    (3.8, 6.6),
                    (3.8, 9.4),
                    (5.6, 11.7),
                    (8.5, 12.5),
                    (11.2, 11.4),
                ]),
                Line(&[(9.5, 7.0), (12.5, 7.0), (12.5, 4.0)]),
            ],
            Self::Function => &[Line(&[
                (12.0, 3.0),
                (4.0, 3.0),
                (8.5, 8.0),
                (4.0, 13.0),
                (12.0, 13.0),
            ])],
            Self::Check => &[Line(&[(3.0, 8.5), (6.5, 12.0), (13.0, 4.5)])],
            Self::Warning => &[
                Line(&[(8.0, 2.5), (14.0, 13.0), (2.0, 13.0), (8.0, 2.5)]),
                Line(&[(8.0, 6.5), (8.0, 9.5)]),
                Dot(8.0, 11.3, 0.8),
            ],
            Self::Fill => &[
                Line(&[(8.0, 2.5), (8.0, 11.0)]),
                Line(&[(4.5, 7.5), (8.0, 11.0), (11.5, 7.5)]),
                Line(&[(3.0, 13.5), (13.0, 13.5)]),
            ],
            Self::Paint => &[
                Line(&[(7.0, 2.5), (12.5, 8.0), (7.5, 13.0), (2.0, 7.5), (7.0, 2.5)]),
                Line(&[(2.2, 7.8), (12.0, 7.8)]),
                Dot(14.0, 11.8, 1.3),
            ],
            Self::Letter => &[
                Line(&[(3.8, 11.0), (8.0, 1.8), (12.2, 11.0)]),
                Line(&[(5.4, 7.8), (10.6, 7.8)]),
            ],
            Self::Hidden => &[
                Line(&[(1.5, 8.0), (4.5, 4.8), (8.0, 3.8), (11.5, 4.8), (14.5, 8.0)]),
                Line(&[
                    (1.5, 8.0),
                    (4.5, 11.2),
                    (8.0, 12.2),
                    (11.5, 11.2),
                    (14.5, 8.0),
                ]),
                Line(&[(3.0, 13.5), (13.0, 2.5)]),
            ],
            Self::SourceCode => &[
                Line(&[(4.5, 4.5), (1., 8.), (4.5, 11.5)]),
                Line(&[(9.5, 2.5), (6.5, 13.5)]),
                Line(&[(11.5, 4.5), (15., 8.), (11.5, 11.5)]),
            ],
            Self::SplitView => &[
                Box(1.25, 2.5, 14.75, 13.5, 1.5),
                Line(&[(8., 2.5), (8., 13.5)]),
                Line(&[(3.5, 6.), (5.75, 6.)]),
                Line(&[(3.5, 9.), (5., 9.)]),
                Line(&[(10.25, 6.), (12.5, 6.)]),
                Line(&[(10.25, 9.), (12.5, 9.)]),
            ],
            Self::Preview => &[
                Line(&[
                    (1., 8.),
                    (2.5, 5.9),
                    (4.25, 4.4),
                    (6., 3.6),
                    (8., 3.3),
                    (10., 3.6),
                    (11.75, 4.4),
                    (13.5, 5.9),
                    (15., 8.),
                    (13.5, 10.1),
                    (11.75, 11.6),
                    (10., 12.4),
                    (8., 12.7),
                    (6., 12.4),
                    (4.25, 11.6),
                    (2.5, 10.1),
                    (1., 8.),
                ]),
                Circle(8., 8., 2.25),
            ],
            Self::ParagraphStyles => &[
                Line(&[(1.25, 10.), (4.5, 2.), (7.75, 10.)]),
                Line(&[(2.4, 7.3), (6.6, 7.3)]),
                Line(&[(9.5, 3.5), (14.75, 3.5)]),
                Line(&[(9.5, 6.75), (14.75, 6.75)]),
                Line(&[(10.5, 10.), (14.75, 10.)]),
                Line(&[(1.25, 13.5), (12., 13.5)]),
            ],
            Self::NewStyle => &[
                Line(&[(7., 14.5), (2., 14.5), (2., 1.5), (12., 1.5), (12., 7.)]),
                Line(&[(4.75, 4.5), (9.25, 4.5)]),
                Line(&[(4.75, 7.5), (7.25, 7.5)]),
                Line(&[(9., 11.75), (14.5, 11.75)]),
                Line(&[(11.75, 9.), (11.75, 14.5)]),
            ],
            Self::Text => &[
                Box(3.0, 1.5, 13.0, 14.5, 1.5),
                Line(&[(5.5, 5.5), (10.5, 5.5)]),
                Line(&[(5.5, 8.0), (10.5, 8.0)]),
                Line(&[(5.5, 10.5), (9.0, 10.5)]),
            ],
            Self::Table => &[
                Box(2.0, 2.5, 14.0, 13.5, 1.5),
                Line(&[(2.0, 6.2), (14.0, 6.2)]),
                Line(&[(2.0, 9.8), (14.0, 9.8)]),
                Line(&[(6.5, 2.5), (6.5, 13.5)]),
            ],
            Self::Slide => &[
                Box(1.5, 3.0, 14.5, 11.0, 1.2),
                Line(&[(8.0, 11.0), (8.0, 14.0)]),
                Line(&[(5.0, 14.0), (11.0, 14.0)]),
            ],
            Self::Borders => &[
                Box(2.5, 2.5, 13.5, 13.5, 0.0),
                Line(&[(8.0, 2.5), (8.0, 13.5)]),
                Line(&[(2.5, 8.0), (13.5, 8.0)]),
            ],
            Self::Wrap => &[
                Line(&[(2.0, 3.5), (14.0, 3.5)]),
                Line(&[
                    (2.0, 8.0),
                    (12.0, 8.0),
                    (14.0, 10.0),
                    (12.0, 12.0),
                    (7.5, 12.0),
                ]),
                Line(&[(9.5, 10.0), (7.5, 12.0), (9.5, 14.0)]),
                Line(&[(2.0, 12.0), (5.0, 12.0)]),
            ],
            Self::Merge => &[
                Box(1.5, 3.5, 14.5, 12.5, 0.0),
                Line(&[(3.5, 8.0), (7.0, 8.0)]),
                Line(&[(5.5, 6.3), (7.2, 8.0), (5.5, 9.7)]),
                Line(&[(12.5, 8.0), (9.0, 8.0)]),
                Line(&[(10.5, 6.3), (8.8, 8.0), (10.5, 9.7)]),
            ],
            Self::Sorter => &[
                Box(2.0, 3.0, 7.0, 7.0, 1.0),
                Box(9.0, 3.0, 14.0, 7.0, 1.0),
                Box(2.0, 9.0, 7.0, 13.0, 1.0),
                Box(9.0, 9.0, 14.0, 13.0, 1.0),
            ],
            Self::Mark => &[
                Box(1.5, 3.5, 14.5, 12.5, 1.5),
                Line(&[(4.0, 10.0), (4.0, 6.0), (6.0, 8.2), (8.0, 6.0), (8.0, 10.0)]),
                Line(&[(11.2, 6.0), (11.2, 10.0)]),
                Line(&[(9.8, 8.6), (11.2, 10.0), (12.6, 8.6)]),
            ],
            Self::Page => &[
                Line(&[
                    (9.5, 1.5),
                    (3.5, 1.5),
                    (3.5, 14.5),
                    (12.5, 14.5),
                    (12.5, 4.5),
                    (9.5, 1.5),
                    (9.5, 4.5),
                    (12.5, 4.5),
                ]),
                Line(&[
                    (5.8, 11.5),
                    (8.0, 7.0),
                    (10.2, 11.5),
                    (5.8, 9.8),
                    (10.2, 9.8),
                    (5.8, 11.5),
                ]),
            ],
            Self::Dots => &[Dot(3.5, 8.0, 1.3), Dot(8.0, 8.0, 1.3), Dot(12.5, 8.0, 1.3)],
            Self::Send => &[
                Line(&[(8.0, 13.0), (8.0, 3.5)]),
                Line(&[(4.0, 7.5), (8.0, 3.5), (12.0, 7.5)]),
            ],
            Self::Stop => &[Box(4.0, 4.0, 12.0, 12.0, 1.0)],
        }
    }
}

// Поля исходной сетки у разных рисунков неодинаковы. Учитываем и
// окружности, чтобы точка, например у лупы или заливки, не сместила центр.
fn bounds(parts: &[Part]) -> Rect {
    let mut rect = Rect::NOTHING;
    for part in parts {
        match *part {
            Line(points) => {
                for &(x, y) in points {
                    rect.extend_with(Pos2::new(x, y));
                }
            }
            Box(x, y, right, bottom, _) | Part::Guide(x, y, right, bottom, _) => {
                rect.extend_with(Pos2::new(x, y));
                rect.extend_with(Pos2::new(right, bottom));
            }
            Circle(x, y, r) | Dot(x, y, r) => {
                rect.extend_with(Pos2::new(x - r, y - r));
                rect.extend_with(Pos2::new(x + r, y + r));
            }
        }
    }
    rect
}

pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let scale = rect.width().min(rect.height()) / 16.0;
    let parts = icon.parts();
    let origin = rect.center() - bounds(parts).center().to_vec2() * scale;
    let at = |x: f32, y: f32| -> Pos2 { origin + vec2(x, y) * scale };
    let stroke = Stroke::new(1.35 * scale.max(0.8), color);
    for part in parts {
        match part {
            Line(points) => {
                painter.line(points.iter().map(|(x, y)| at(*x, *y)).collect(), stroke);
            }
            Box(left, top, right, bottom, radius)
            | Part::Guide(left, top, right, bottom, radius) => {
                let stroke = if matches!(part, Part::Guide(..)) {
                    Stroke::new(scale.max(1.), color.gamma_multiply(0.55))
                } else {
                    stroke
                };
                let area = Rect::from_min_max(at(*left, *top), at(*right, *bottom));
                painter.rect_stroke(area, radius * scale, stroke, StrokeKind::Middle);
            }
            Circle(x, y, radius) => {
                painter.circle_stroke(at(*x, *y), radius * scale, stroke);
            }
            Dot(x, y, radius) => {
                painter.circle_filled(at(*x, *y), radius * scale, color);
            }
        }
    }
}

/// Кнопка со значком. Название видно в подсказке и доступно программам чтения.
pub fn icon_button(ui: &mut Ui, icon: Icon, title: &str, enabled: bool) -> Response {
    button(ui, icon, title, enabled, None).on_hover_text(title)
}

/// Кнопка с состоянием «включено».
pub fn toggle_button(ui: &mut Ui, icon: Icon, title: &str, on: bool) -> Response {
    toggle_with_hint(ui, icon, title, on, title)
}

/// Краткое имя переключателя для чтения с экрана и подробная подсказка.
pub fn toggle_with_hint(ui: &mut Ui, icon: Icon, title: &str, on: bool, tip: &str) -> Response {
    button(ui, icon, title, true, Some(on)).on_hover_text(tip)
}

fn button(ui: &mut Ui, icon: Icon, title: &str, enabled: bool, on: Option<bool>) -> Response {
    let sense = match enabled {
        true => Sense::click(),
        false => Sense::hover(),
    };
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), sense);
    response.widget_info(|| match on {
        Some(on) => egui::WidgetInfo::selected(egui::accesskit::Role::Button, enabled, on, title),
        None => egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, title),
    });
    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        let is_lit = on == Some(true) || enabled && (response.hovered() || response.has_focus());
        if is_lit {
            ui.painter()
                .rect_filled(rect, 6.0, visuals.widgets.hovered.weak_bg_fill);
        }
        if response.has_focus() {
            let stroke = visuals.selection.stroke;
            ui.painter()
                .rect_stroke(rect, 6.0, stroke, StrokeKind::Inside);
        }
        let color = match (enabled, on) {
            (false, _) => visuals.weak_text_color().gamma_multiply(0.5),
            (_, Some(true)) => visuals.hyperlink_color,
            _ => visuals.text_color(),
        };
        paint_icon(ui.painter(), rect.shrink(6.0), icon, color);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn painted_icons_stay_centered_in_small_and_large_buttons() {
        let ctx = egui::Context::default();
        for side in [16., 26.] {
            let target = Rect::from_center_size(Pos2::new(50., 50.), vec2(side, side));
            for icon in [
                Icon::Keyboard,
                Icon::Search,
                Icon::TextTop,
                Icon::TextMiddle,
                Icon::TextBottom,
                Icon::FitPage,
                Icon::FitWidth,
                Icon::FitHeight,
                Icon::Header,
                Icon::Footer,
                Icon::Landscape,
                Icon::RowAbove,
                Icon::RowBelow,
                Icon::ColumnLeft,
                Icon::ColumnRight,
                Icon::DeleteRow,
                Icon::DeleteColumn,
                Icon::DeleteTable,
                Icon::MergeDown,
                Icon::SplitCell,
                Icon::FlipHorizontal,
                Icon::FlipVertical,
                Icon::InlineImage,
                Icon::ImageLeft,
                Icon::ImageRight,
                Icon::ImageFront,
                Icon::ImageBehind,
                Icon::ChartBars,
                Icon::ChartLine,
                Icon::ChartArea,
                Icon::ChartPie,
                Icon::ChartScatter,
                Icon::ChartBubble,
                Icon::ChartRadar,
                Icon::ChartStock,
                Icon::Process,
                Icon::Cycle,
                Icon::Hierarchy,
                Icon::TurnLeft,
                Icon::Oval,
                Icon::Arrow,
                Icon::ArrowUp,
                Icon::ArrowDown,
                Icon::ArrowLeft,
                Icon::ArrowUpRight,
                Icon::ArrowDownRight,
                Icon::ArrowDownLeft,
                Icon::ArrowUpLeft,
                Icon::Line,
                Icon::Underline,
                Icon::Strike,
                Icon::Redact,
                Icon::Eraser,
                Icon::Ruler,
                Icon::Polygon,
                Icon::Front,
                Icon::Forward,
                Icon::Backward,
                Icon::Back,
                Icon::DistributeAcross,
                Icon::DistributeDown,
                Icon::SortAscending,
                Icon::SortDescending,
                Icon::Group,
                Icon::Ungroup,
                Icon::Crop,
                Icon::Paste,
                Icon::Play,
                Icon::Wrap,
                Icon::Recognize,
                Icon::Search,
                Icon::Paint,
                Icon::History,
                Icon::SourceCode,
                Icon::Rewrite,
                Icon::SplitView,
                Icon::Preview,
                Icon::ParagraphStyles,
                Icon::NewStyle,
            ] {
                let mut frame = ctx.run_ui(Default::default(), |ui| {
                    paint_icon(ui.painter(), target, icon, Color32::WHITE);
                });
                frame.textures_delta.clear();
                let ink = frame.shapes.iter().fold(Rect::NOTHING, |area, s| {
                    area.union(s.shape.visual_bounding_rect())
                });
                assert!(target.expand(0.5).contains_rect(ink), "{icon:?} {ink:?}");
                assert!(
                    ink.center().distance(target.center()) <= 0.6,
                    "{icon:?} {ink:?}"
                );
            }
        }
    }
}
