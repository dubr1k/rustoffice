//! Редактор презентаций. Координаты хранятся в EMU, как в формате PowerPoint.

mod animation;
mod commands;
mod comment;
mod custom_show;
mod diagram;
mod error;
mod inherit;
mod joint;
mod link;
mod model;
mod operation;
mod page;
mod section;
mod shape;
mod show;
mod table;
mod text;
mod themes;
mod track;

pub use animation::{
    Action, Change, Direction, Effect, EffectClass, FOREVER, Gap, Key, Leg, Lettering, Part,
    Preset, Route, Space, Spot, Start, TextUnit, Timing, Transition, TransitionKind,
    TransitionOption, Value, presets, variant_code,
};
pub use commands::{Clip, Edge, HolderKind, Order};
pub use comment::{Comment, CommentEdit};
pub use custom_show::{CustomShow, CustomShows, ShowOptions};
pub use error::EditError;
pub use inherit::{
    Holder, INSETS, Inherited, Layout, Level, Master, by_layout, by_master, inherited, levels_over,
    resolve_levels,
};
pub use link::Link;
pub use model::{
    Caret, EMU_PER_POINT, Frame, LayoutId, Media, Presentation, Selection, ShapeId, Slide, SlideId,
    TextPlace, TextSpan,
};
pub use operation::Operation;
pub use page::PageKind;
pub use ro_charts as charts;
pub use ro_charts::{ChartAppearance, ChartSource};
pub use ro_comments::{CommentError, CommentId, Remark, Signature, Thread, ThreadEdit};
pub use ro_figures as figures;
pub use ro_properties as properties;
pub use ro_shapes as shapes;
pub use section::{Section, Sections, free_id as free_section_id};
pub use shape::{
    Anchor, BodyStyle, Flow, Group, HolderKey, Own, Placeholder, Shape, ShapeKind, Source,
};
pub use show::Show;
pub use table::{
    Borders, CELL_INSETS, Cell, CellLook, Row, Table, TablePart, TableParts, TableStyle,
};
pub use text::{
    Align, Bullet, Caps, Count, Digits, LINE_BREAK, LevelStyle, Marker, MarkerSize, Spacing,
    TabKind, TabStop, Tabs, TextParagraph, TextRun, TextStyle,
};
pub use themes::themes;
pub use track::{Playback, Recording, Track};

pub type SlidesSession = ro_session::Session<Presentation>;
pub type SlidesTransaction = ro_session::Transaction<Presentation>;
