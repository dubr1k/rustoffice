//! Фигура слайда.

use std::sync::Arc;

use ro_charts::{Chart, ChartSource};
use ro_shapes::{Color, Crop, Geometry, Look, Tone};

use crate::{Frame, Level, LevelStyle, ShapeId, SlideId, Table, TextParagraph};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Placeholder {
    Title,
    Subtitle,
    Body,
    Footer,
    Date,
    SlideNumber,
    Other,
}

/// Тип и номер заполнителя, по которым он находит образец.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub struct HolderKey {
    pub kind: Option<String>,
    pub index: Option<u32>,
}

impl HolderKey {
    /// Обобщённый тип: центрированный заголовок наследует стиль заголовка,
    /// подзаголовок и содержимое — стиль текста.
    pub fn family(&self) -> &str {
        match self.kind.as_deref() {
            Some("title" | "ctrTitle") => "title",
            None | Some("body" | "subTitle" | "obj" | "tbl" | "chart" | "pic" | "media") => "body",
            Some(other) => other,
        }
    }

    pub fn matches(&self, other: &Self) -> bool {
        match (self.index, other.index) {
            (Some(own), Some(wanted)) => own == wanted,
            // У p:ph значение idx по умолчанию равно нулю. На слайде
            // PowerPoint может оставить лишь индекс, а тип задать на макете.
            (None, Some(0)) | (Some(0), None) => true,
            (None, None) => self.family() == other.family(),
            _ => self.family() == other.family() && self.family() != "body",
        }
    }

    pub fn placeholder(&self) -> Placeholder {
        match self.kind.as_deref() {
            Some("title" | "ctrTitle") => Placeholder::Title,
            Some("subTitle") => Placeholder::Subtitle,
            None | Some("body" | "obj") => Placeholder::Body,
            Some("ftr") => Placeholder::Footer,
            Some("dt") => Placeholder::Date,
            Some("sldNum") => Placeholder::SlideNumber,
            Some(_) => Placeholder::Other,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum ShapeKind {
    /// Фигура с контуром и, возможно, текстом.
    #[default]
    Figure,
    /// Линия или соединитель.
    Line,
    Picture,
    Chart,
    Table,
    Group,
    /// Схема SmartArt с известными узлами.
    Diagram,
    Unknown,
}

/// Содержимое группы в её собственных координатах.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Group {
    /// Область координат, которая растягивается на рамку группы.
    pub space: Frame,
    pub shapes: Vec<Shape>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Anchor {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// Направление строк.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Flow {
    #[default]
    Horizontal,
    /// Строки повёрнуты по часовой стрелке.
    Down,
    /// Строки повёрнуты против часовой стрелки.
    Up,
}

/// Свойства, которые заданы у самой фигуры, а не унаследованы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Own {
    pub frame: bool,
    pub fill: bool,
    pub line: bool,
    pub effects: bool,
    pub solid: bool,
}

/// Собственные свойства текста фигуры. Пустые берутся из макета и образца.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BodyStyle {
    pub levels: Vec<Level>,
    /// Цвет текста из стиля фигуры: белый на цветной заливке.
    pub color: Option<Color>,
    pub anchor: Option<Anchor>,
    /// Поля: слева, сверху, справа, снизу.
    pub insets: [Option<i64>; 4],
    pub flow: Option<Flow>,
    /// Переносить ли строки по ширине фигуры.
    pub wraps: Option<bool>,
    /// Фигура растёт вместе с текстом.
    pub grows: bool,
    /// Текст сжимается, чтобы поместиться в фигуру.
    pub shrinks: Option<bool>,
}

/// Откуда при записи взять исходный XML: слайд и фигура файла.
pub type Source = (SlideId, ShapeId);

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Shape {
    pub id: ShapeId,
    /// У новой фигуры источника нет.
    pub source: Option<Source>,
    pub name: String,
    /// Описание для программ чтения с экрана.
    pub description: String,
    pub kind: ShapeKind,
    pub geometry: Geometry,
    pub holder: Option<HolderKey>,
    /// Надпись: фигура, созданная ради текста.
    pub is_text_box: bool,
    pub frame: Frame,
    pub own: Own,
    /// Заливка, линия и тень с учётом стиля и макета.
    pub look: Look,
    /// `None`, если у объекта нет текстового тела.
    pub text: Option<Vec<TextParagraph>>,
    pub body: BodyStyle,
    /// Оформление уровней текста с учётом макета и образца.
    pub levels: Vec<LevelStyle>,
    pub anchor: Anchor,
    /// Поля текста: слева, сверху, справа, снизу, в EMU.
    pub insets: [i64; 4],
    pub flow: Flow,
    pub wraps: bool,
    pub shrinks: bool,
    /// Сжатие текста по размеру фигуры: доли кегля и межстрочного интервала,
    /// которые убрал PowerPoint, в тысячных процента.
    pub shrink: (u32, u32),
    pub chart: Option<Chart>,
    pub chart_source: Option<Arc<ChartSource>>,
    pub table: Option<Table>,
    pub group: Option<Group>,
    /// Узлы схемы SmartArt. Её вид лежит в `preview`.
    pub diagram: Option<Box<ro_figures::Diagram>>,
    /// Готовый вид объекта, который не описан фигурами слайда: схема,
    /// внедрённый документ, содержимое новых версий PowerPoint.
    pub preview: Option<Group>,
    /// Звук или видео, которое показывает изображение.
    pub track: Option<crate::Track>,
    /// Переход по щелчку во время показа.
    pub link: Option<crate::Link>,
    /// Часть файла с изображением или диаграммой либо имя добавленного файла.
    pub resource: Option<String>,
    /// Обрезка изображения.
    pub crop: Crop,
    /// Прозрачность и перекраска изображения.
    pub tone: Tone,
}

impl Shape {
    pub fn placeholder(&self) -> Option<Placeholder> {
        self.holder.as_ref().map(HolderKey::placeholder)
    }

    /// Значок закадрового голоса.
    pub fn is_narration(&self) -> bool {
        self.track.as_ref().is_some_and(|track| track.is_narration)
    }

    pub fn plain_text(&self) -> String {
        match &self.diagram {
            Some(own) => own.outline(),
            None => lines(self.text.as_deref().unwrap_or_default()),
        }
    }

    /// Пустой заполнитель: на слайде виден только в редакторе.
    pub fn is_empty_holder(&self) -> bool {
        self.holder.is_some()
            && matches!(self.kind, ShapeKind::Figure)
            && self.text.iter().flatten().all(TextParagraph::is_empty)
    }
}

pub(crate) fn lines(text: &[TextParagraph]) -> String {
    let lines: Vec<String> = text.iter().map(TextParagraph::text).collect();
    lines.join("\n").replace(crate::LINE_BREAK, "\n")
}
