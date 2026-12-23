//! Поля фигур и надписей, общие для листа и документа.

use ro_i18n::Phrase;
use ro_sheets::figures::{Anchor, Art, Diagram, DiagramKind, Figure, FigureChange, Side, TURN};
use ro_sheets::shapes::{ArrowKind, LookChange};
use serde::{Deserialize, Serialize};

use crate::editors::look;
use crate::{CellAlign, CommandError, TextAlign};

pub(crate) const ARROWS: &[&str] = &["none", "start", "end", "both"];

/// Фигура или надпись. Не указанные поля остаются прежними.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShapeFields {
    pub at: String,
    /// `text`, `arrow`, имя готовой фигуры или вид схемы.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// `#RRGGBB`, имя цвета темы или `none`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    /// Толщина линии в пунктах.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrows: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<TextAlign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical: Option<CellAlign>,
    /// Поворот в градусах по часовой стрелке.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Ячейка под левым верхним углом.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// Положение в документе: inline, left, right, front или behind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap: Option<String>,
    /// Отступы свободной фигуры от колонки и начала абзаца в пунктах.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
}

impl ShapeFields {
    /// Новый объект с видом по умолчанию. `size` — кегль в сотых долях пункта.
    pub(crate) fn art(&self, size: u32) -> Result<Art, CommandError> {
        let known = self.shape.as_deref();
        let known = known.ok_or_else(|| {
            CommandError::invalid(&Phrase::new(
                "укажите shape: text, arrow или имя фигуры",
                "set shape: text, arrow or a shape name",
            ))
        })?;
        if let Some(kind) = DiagramKind::parse(known) {
            return Ok(Diagram::new(kind).into());
        }
        let figure = match known {
            "text" => Figure::text_box(size),
            "arrow" => Figure::arrow(size),
            name => Figure::new(look::geometry(name)?, size),
        };
        Ok(figure.into())
    }

    /// Правка без формы: у новой фигуры она уже задана.
    pub(crate) fn look(&self) -> Result<FigureChange, CommandError> {
        let color = |text: &Option<String>| text.as_deref().map(look::color).transpose();
        let fill = |text: &Option<String>| text.as_deref().map(look::fill).transpose();
        let arrows = self.arrows.as_deref().map(|name| {
            let arrow = Some(ArrowKind::Triangle);
            match name {
                "none" => Ok((None, None)),
                "start" => Ok((arrow, None)),
                "end" => Ok((None, arrow)),
                "both" => Ok((arrow, arrow)),
                _ => Err(CommandError::invalid(&Phrase::new(
                    "arrows принимает none, start, end, both",
                    "arrows takes none, start, end, both",
                ))),
            }
        });
        let size = self.size.map(|size| match (1.0..=4000.0).contains(&size) {
            true => Ok((size * 100.0).round() as u32),
            false => Err(CommandError::invalid(&Phrase::new(
                "кегль от 1 до 4000 пунктов",
                "font size must be between 1 and 4000 points",
            ))),
        });
        let rotation = self.rotation.map(|angle| match angle.is_finite() {
            true => Ok((angle.rem_euclid(360.0) / 360.0 * TURN as f64).round() as i64),
            false => Err(CommandError::invalid(&Phrase::new(
                "rotation — угол в градусах",
                "rotation is an angle in degrees",
            ))),
        });
        Ok(FigureChange {
            fill: fill(&self.fill)?,
            line: fill(&self.line)?,
            width: self.line_width.map(look::width).transpose()?,
            dash: self.dash.as_deref().map(look::dash).transpose()?,
            arrows: arrows.transpose()?,
            looks: self.shadow.map(LookChange::Shadow).into_iter().collect(),
            text: self.text.clone(),
            size: size.transpose()?,
            bold: self.bold,
            italic: self.italic,
            underline: self.underline,
            color: color(&self.color)?,
            font: self.font.clone(),
            side: self.align.map(|align| match align {
                TextAlign::Start => Side::Start,
                TextAlign::Center => Side::Center,
                TextAlign::End => Side::End,
                TextAlign::Justify => Side::Justify,
            }),
            anchor: self.vertical.map(|vertical| match vertical {
                CellAlign::Top => Anchor::Top,
                CellAlign::Center => Anchor::Middle,
                CellAlign::Bottom => Anchor::Bottom,
            }),
            rotation: rotation.transpose()?,
            ..FigureChange::default()
        })
    }

    /// Правка прежней фигуры вместе с формой.
    pub(crate) fn change(&self) -> Result<FigureChange, CommandError> {
        let shape = self.shape.as_deref();
        if shape.is_none_or(|name| DiagramKind::parse(name).is_none()) {
            shape.map(look::geometry).transpose()?;
        }
        Ok(FigureChange {
            geometry: self.shape.clone(),
            ..self.look()?
        })
    }

    /// На листе место задаёт ячейка.
    pub(crate) fn check_sheet(&self) -> Result<(), CommandError> {
        match self.wrap.is_none() && self.x.is_none() && self.y.is_none() {
            true => Ok(()),
            false => Err(CommandError::invalid(&Phrase::new(
                "wrap, x и y относятся к документу, на листе место задаёт to",
                "wrap, x and y belong to documents, on a sheet set to",
            ))),
        }
    }

    pub(crate) fn dimensions(&self) -> Result<Option<(f64, f64)>, CommandError> {
        match (self.width, self.height) {
            (Some(width), Some(height)) => Ok(Some((width, height))),
            (None, None) => Ok(None),
            _ => Err(CommandError::invalid(&Phrase::new(
                "укажите width и height вместе",
                "set width and height together",
            ))),
        }
    }
}

/// Имя объекта, каким его принимает `shape`.
pub(crate) fn art_name(art: &Art) -> &str {
    match art {
        Art::Figure(figure) => shape_name(figure),
        Art::Group(_) => "group",
        Art::Diagram(own) => own.kind().map_or("smartart", DiagramKind::name),
    }
}

fn shape_name(figure: &Figure) -> &str {
    match (figure.is_text_box, figure.geometry.name()) {
        (true, Some("rect") | None) => "text",
        (_, Some(name)) => name,
        (false, None) => "custom",
    }
}
