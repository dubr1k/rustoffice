//! Заливка, линия, цвет и тень.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;
use ro_slides::shapes::{
    Arrow, ArrowKind, Backdrop, Base, Color, ColorChange, Dash, Fill, Gradient, GradientKind, Line,
    LookChange, Slot, Stop, Theme,
};
use ro_slides::{EMU_PER_POINT, SlideId};

use super::thing::{At, Painted, Stroke, Thing, Tint};
use super::{PowerPoint, points, state};
use crate::color;
use crate::given::{arranged, needed, nothing, whole};

const PICTURES: Phrase = Phrase::new(
    "заливка рисунком и узором макросу недоступна. Используйте Solid или TwoColorGradient",
    "picture and pattern fills are not available to macros. Use Solid or TwoColorGradient",
);
const DASHES: [(i64, Dash); 11] = [
    (1, Dash::Solid),
    (2, Dash::SystemDot),
    (3, Dash::Dot),
    (4, Dash::Dash),
    (5, Dash::DashDot),
    (6, Dash::SystemDashDotDot),
    (7, Dash::LongDash),
    (8, Dash::LongDashDot),
    (9, Dash::LongDashDotDot),
    (10, Dash::SystemDash),
    (12, Dash::SystemDashDot),
];
const ARROWS: [(i64, Option<ArrowKind>); 6] = [
    (1, None),
    (2, Some(ArrowKind::Triangle)),
    (3, Some(ArrowKind::Open)),
    (4, Some(ArrowKind::Stealth)),
    (5, Some(ArrowKind::Diamond)),
    (6, Some(ArrowKind::Oval)),
];
const SLOTS: [(i64, Slot); 16] = [
    (1, Slot::Dark1),
    (2, Slot::Light1),
    (3, Slot::Dark2),
    (4, Slot::Light2),
    (5, Slot::Accent1),
    (6, Slot::Accent2),
    (7, Slot::Accent3),
    (8, Slot::Accent4),
    (9, Slot::Accent5),
    (10, Slot::Accent6),
    (11, Slot::Link),
    (12, Slot::VisitedLink),
    (13, Slot::Text1),
    (14, Slot::Background1),
    (15, Slot::Text2),
    (16, Slot::Background2),
];

/// Непрозрачность, которую задаёт сам цвет, долями единицы.
fn alpha(own: &Color, theme: &Theme) -> f64 {
    f64::from(own.resolve(theme)[3]) / 255.0
}

fn with_alpha(mut own: Color, opacity: f64) -> Color {
    let is_alpha = |kind: ColorChange| {
        matches!(
            kind,
            ColorChange::Alpha | ColorChange::AlphaScale | ColorChange::AlphaShift
        )
    };
    own.changes.retain(|change| !is_alpha(change.kind));
    match opacity >= 1.0 {
        true => own,
        false => own.with(ColorChange::Alpha, (opacity * 100_000.0).round() as i32),
    }
}

fn each_color(fill: &mut Fill, change: impl Fn(Color) -> Color) {
    let apply = |own: &mut Color| *own = change(own.clone());
    match fill {
        Fill::Solid(own) => apply(own),
        Fill::Gradient(own) => own.stops.iter_mut().for_each(|stop| apply(&mut stop.color)),
        Fill::Pattern { front, back, .. } => {
            apply(front);
            apply(back);
        }
        Fill::None | Fill::Picture { .. } => {}
    }
}

/// Поправка яркости: светлее или темнее исходного цвета.
pub(crate) fn shaded(mut own: Color, amount: f64) -> Color {
    own.changes.retain(|change| {
        !matches!(
            change.kind,
            ColorChange::LightScale | ColorChange::LightShift
        )
    });
    let part = |own: f64| (own * 100_000.0).round() as i32;
    if amount < 0.0 {
        own.with(ColorChange::LightScale, part(1.0 + amount))
    } else if amount > 0.0 {
        let own = own.with(ColorChange::LightScale, part(1.0 - amount));
        own.with(ColorChange::LightShift, part(amount))
    } else {
        own
    }
}

/// Поправка, которой цвет отличается от исходного.
pub(crate) fn brightness(own: &Color) -> f64 {
    let find = |kind: ColorChange| {
        let mut all = own.changes.iter();
        let found = all.find(|change| change.kind == kind);
        found.map(|change| f64::from(change.amount) / 100_000.0)
    };
    match (find(ColorChange::LightScale), find(ColorChange::LightShift)) {
        (_, Some(shift)) => shift,
        (Some(scale), None) => scale - 1.0,
        (None, None) => 0.0,
    }
}

impl PowerPoint {
    fn theme(&self, slide: SlideId) -> Result<Theme, Fault> {
        Ok(self.model().theme(self.slide(slide)?).into_owned())
    }

    pub(super) fn cell_look(
        &self,
        place: ro_slides::TextPlace,
    ) -> Result<ro_slides::CellLook, Fault> {
        let shape = self.shape((place.slide, place.shape))?;
        let table = shape.table.as_ref().ok_or(Fault::OBJECT)?;
        let (row, column) = place.cell.ok_or(Fault::OBJECT)?;
        table.cell((row, column)).ok_or(Fault::SUBSCRIPT)?;
        let mut styles = self.model().table_styles.iter();
        let style = styles.find(|own| own.id == table.style);
        Ok(table.look(style, row, column))
    }

    fn fill(&self, own: &Painted) -> Result<Fill, Fault> {
        match own {
            Painted::Shape(own) => Ok(self.shape(*own)?.look.fill.clone()),
            Painted::Cell(own) => Ok(self.cell_look(*own)?.fill),
            Painted::Background(own) => {
                let known = self.model().background(self.slide(*own)?);
                Ok(known.map_or(Fill::None, |own| own.fill.clone()))
            }
            Painted::Text(home, extent) => {
                let style = self.styles((*home, extent))?.into_iter().next();
                let color = style.and_then(|own| own.color);
                Ok(Fill::Solid(color.unwrap_or(Color::theme(Slot::Text1))))
            }
        }
    }

    fn paint(&mut self, own: &Painted, fill: Fill) -> Result<(), Fault> {
        let edit = match own {
            Painted::Shape((slide, shape)) => self
                .model()
                .set_look(*slide, *shape, |look| look.fill = fill),
            Painted::Cell(own) => {
                let cell = own.cell.ok_or(Fault::OBJECT)?;
                let change = |own: &mut ro_slides::Cell| own.fill = Some(fill);
                self.model().change_cell(own.slide, own.shape, cell, change)
            }
            Painted::Background(own) => self.model().set_background(*own, Some(Backdrop { fill })),
            Painted::Text(home, extent) => {
                let color = fill.color().cloned().ok_or_else(|| {
                    self.unsupported(Phrase::new(
                        "у текста бывает только сплошной цвет",
                        "text can only have a solid color",
                    ))
                })?;
                return self.restyle((*home, extent), |style| {
                    style.color = Some(color.clone());
                });
            }
        };
        self.commit(edit).map(|_| ())
    }

    fn slide_of(own: &Painted) -> SlideId {
        match own {
            Painted::Shape((slide, _)) | Painted::Background(slide) => *slide,
            Painted::Cell(own) => own.slide,
            Painted::Text(home, _) => super::text::slide_of(*home),
        }
    }

    pub(super) fn of_fill(
        &mut self,
        own: &Painted,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let fill = self.fill(own)?;
        match member {
            "forecolor" => Ok(Thing::Color(Tint::Front(own.clone())).value()),
            "backcolor" => Ok(Thing::Color(Tint::Back(own.clone())).value()),
            "visible" => Ok(state(Some(!fill.is_none()))),
            "type" => Ok(Value::Long(match fill {
                Fill::None => -2,
                Fill::Solid(_) => 1,
                Fill::Pattern { .. } => 2,
                Fill::Gradient(_) => 3,
                Fill::Picture { is_tiled: true, .. } => 4,
                Fill::Picture { .. } => 6,
            })),
            "transparency" => {
                let theme = self.theme(Self::slide_of(own))?;
                let own = fill.color().map_or(1.0, |own| alpha(own, &theme));
                Ok(Value::Single((1.0 - own) as f32))
            }
            "solid" => {
                nothing(given)?;
                let color = fill.color().cloned();
                let color = color.unwrap_or(Color::theme(Slot::Accent1));
                self.paint(own, Fill::Solid(color))?;
                Ok(Value::Empty)
            }
            "twocolorgradient" | "onecolorgradient" => {
                let [style, variant, _] = arranged(given, ["style", "variant", "degree"])?;
                let front = fill.color().cloned();
                let front = front.unwrap_or(Color::theme(Slot::Accent1));
                let back = match &fill {
                    Fill::Gradient(own) => own.stops.last().map(|own| own.color.clone()),
                    Fill::Pattern { back, .. } => Some(back.clone()),
                    _ => None,
                };
                let back = back.unwrap_or(Color::rgb([255, 255, 255]));
                let turned = matches!(whole(&variant)?.unwrap_or(1), 2 | 4);
                let (front, back) = if turned { (back, front) } else { (front, back) };
                let line = |degrees: i32| GradientKind::Linear {
                    angle: degrees * 60_000,
                    scaled: false,
                };
                let kind = match needed(whole(&style)?)? {
                    1 => line(90),
                    2 => line(0),
                    3 => line(315),
                    4 => line(45),
                    5 | 6 => GradientKind::Rectangle {
                        focus: [0, 0, 100_000, 100_000],
                    },
                    7 => GradientKind::Rectangle { focus: [50_000; 4] },
                    _ => return Err(Fault::ARGUMENT),
                };
                let stop = |at: u32, color: Color| Stop { at, color };
                let fill = Fill::Gradient(Gradient {
                    kind,
                    stops: vec![stop(0, front), stop(100_000, back)],
                    turns: true,
                });
                self.paint(own, fill)?;
                Ok(Value::Empty)
            }
            "background" | "patterned" | "presetgradient" | "presettextured" | "userpicture"
            | "usertextured" | "gradientstops" | "pictureeffects" => {
                Err(self.unsupported(PICTURES))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_fill(
        &mut self,
        own: &Painted,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let mut fill = self.fill(own)?;
        match member {
            "visible" => match (self.truth(value)?, fill.is_none()) {
                (true, true) => fill = Fill::Solid(Color::theme(Slot::Accent1)),
                (false, false) => fill = Fill::None,
                _ => return Ok(()),
            },
            "transparency" => {
                let part = self.number(value)?;
                if !(0.0..=1.0).contains(&part) {
                    return Err(Fault::ARGUMENT);
                }
                each_color(&mut fill, |own| with_alpha(own, 1.0 - part));
            }
            // `Fill.ForeColor = RGB(…)` пишут и без `.RGB`.
            "forecolor" => return self.set_color(&Tint::Front(own.clone()), "", value),
            "backcolor" => return self.set_color(&Tint::Back(own.clone()), "", value),
            _ => return Err(Fault::MEMBER.about(member)),
        }
        self.paint(own, fill)
    }

    fn line(&self, own: Stroke) -> Result<Line, Fault> {
        match own {
            Stroke::Shape(own) => Ok(self.shape(own)?.look.line.clone()),
            Stroke::Border(place, side) => {
                let [left, top, right, bottom] = self.cell_look(place)?.borders;
                let own = [left, top, right, bottom].into_iter().nth(side).flatten();
                Ok(own.unwrap_or_default())
            }
        }
    }

    fn draw(&mut self, own: Stroke, line: Line) -> Result<(), Fault> {
        let edit = match own {
            Stroke::Shape((slide, shape)) => {
                self.model().set_look(slide, shape, |look| look.line = line)
            }
            Stroke::Border(place, side) => {
                let cell = place.cell.ok_or(Fault::OBJECT)?;
                let change = |own: &mut ro_slides::Cell| own.borders[side] = Some(line);
                self.model()
                    .change_cell(place.slide, place.shape, cell, change)
            }
        };
        self.commit(edit).map(|_| ())
    }

    pub(super) fn of_line(
        &mut self,
        own: Stroke,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let line = self.line(own)?;
        let arrow = |own: Option<Arrow>| {
            let kind = own.map(|own| own.kind);
            let mut all = ARROWS.iter();
            let found = all.find(|(_, known)| *known == kind);
            Value::Long(found.map_or(1, |(number, _)| *number as i32))
        };
        let size = |own: u8| Value::Long(i32::from(own) + 1);
        match member {
            "forecolor" => Ok(Thing::Color(Tint::Line(own)).value()),
            "visible" => Ok(state(Some(!line.is_none()))),
            "weight" => Ok(points(line.width)),
            "style" => Ok(Value::Long(1)),
            "dashstyle" => {
                let mut all = DASHES.iter();
                let found = all.find(|(_, known)| *known == line.dash);
                Ok(Value::Long(found.map_or(-2, |(number, _)| *number as i32)))
            }
            "transparency" => {
                let slide = match own {
                    Stroke::Shape((slide, _)) => slide,
                    Stroke::Border(place, _) => place.slide,
                };
                let theme = self.theme(slide)?;
                let own = line.fill.color().map_or(1.0, |own| alpha(own, &theme));
                Ok(Value::Single((1.0 - own) as f32))
            }
            "beginarrowheadstyle" => Ok(arrow(line.head)),
            "endarrowheadstyle" => Ok(arrow(line.tail)),
            "beginarrowheadwidth" => Ok(size(line.head.map_or(1, |own| own.width))),
            "beginarrowheadlength" => Ok(size(line.head.map_or(1, |own| own.length))),
            "endarrowheadwidth" => Ok(size(line.tail.map_or(1, |own| own.width))),
            "endarrowheadlength" => Ok(size(line.tail.map_or(1, |own| own.length))),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_line(
        &mut self,
        own: Stroke,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let mut line = self.line(own)?;
        let seen = |line: &mut Line| {
            if line.is_none() {
                line.fill = Fill::Solid(Color::theme(Slot::Text1));
            }
        };
        let arrow = |value: &Value| {
            let number = value.whole()?;
            let mut all = ARROWS.iter();
            let found = all.find(|(known, _)| *known == number);
            let (_, kind) = found.ok_or(Fault::ARGUMENT)?;
            Ok::<_, Fault>(kind.map(Arrow::new))
        };
        let size = |value: &Value| match value.whole()? {
            own @ 1..=3 => Ok((own - 1) as u8),
            _ => Err(Fault::ARGUMENT),
        };
        match member {
            "visible" => match (self.truth(value)?, line.is_none()) {
                (true, true) => seen(&mut line),
                (false, false) => line.fill = Fill::None,
                _ => return Ok(()),
            },
            "weight" => {
                let width = self.number(value)?;
                if !(0.0..=1584.0).contains(&width) {
                    return Err(Fault::ARGUMENT);
                }
                line.width = (width * EMU_PER_POINT as f64).round() as i64;
                // Толщина делает линию видимой, как в PowerPoint.
                seen(&mut line);
            }
            "dashstyle" => {
                let number = value.whole()?;
                // Старый номер системной точки.
                let number = if number == 11 { 2 } else { number };
                let mut all = DASHES.iter();
                let found = all.find(|(known, _)| *known == number);
                line.dash = found.ok_or(Fault::ARGUMENT)?.1;
                seen(&mut line);
            }
            "transparency" => {
                let part = self.number(value)?;
                if !(0.0..=1.0).contains(&part) {
                    return Err(Fault::ARGUMENT);
                }
                each_color(&mut line.fill, |own| with_alpha(own, 1.0 - part));
            }
            "forecolor" => return self.set_color(&Tint::Line(own), "", value),
            "style" if value.whole()? == 1 => return Ok(()),
            "style" => {
                return Err(self.unsupported(Phrase::new(
                    "двойные линии макросу недоступны",
                    "double lines are not available to macros",
                )));
            }
            "beginarrowheadstyle" => line.head = arrow(value)?,
            "endarrowheadstyle" => line.tail = arrow(value)?,
            "beginarrowheadwidth"
            | "beginarrowheadlength"
            | "endarrowheadwidth"
            | "endarrowheadlength" => {
                let size = size(value)?;
                let is_start = member.starts_with("begin");
                let arrow = if is_start {
                    &mut line.head
                } else {
                    &mut line.tail
                };
                let arrow = arrow.as_mut().ok_or(Fault::ARGUMENT)?;
                match member.ends_with("width") {
                    true => arrow.width = size,
                    false => arrow.length = size,
                }
            }
            _ => return Err(Fault::MEMBER.about(member)),
        }
        self.draw(own, line)
    }

    /// Нынешний цвет и тема, по которой он вычисляется.
    fn tint(&self, own: &Tint) -> Result<(Color, Theme), Fault> {
        let nothing = Color::rgb([255, 255, 255]);
        let (color, slide) = match own {
            Tint::Front(own) => (self.fill(own)?.color().cloned(), Self::slide_of(own)),
            Tint::Back(own) => {
                let color = match self.fill(own)? {
                    Fill::Gradient(own) => own.stops.last().map(|own| own.color.clone()),
                    Fill::Pattern { back, .. } => Some(back),
                    _ => None,
                };
                (color, Self::slide_of(own))
            }
            Tint::Line(own) => {
                let slide = match own {
                    Stroke::Shape((slide, _)) => *slide,
                    Stroke::Border(place, _) => place.slide,
                };
                (self.line(*own)?.fill.color().cloned(), slide)
            }
        };
        Ok((color.unwrap_or(nothing), self.theme(slide)?))
    }

    pub(super) fn of_color(
        &mut self,
        own: &Tint,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let (own, theme) = self.tint(own)?;
        match member {
            "" | "rgb" => Ok(color::to_value(own.opaque(&theme))),
            "type" => Ok(Value::Long(match own.base {
                Base::Rgb(_) => 1,
                Base::Theme(_) => 2,
            })),
            "objectthemecolor" => Ok(Value::Long(match own.base {
                Base::Rgb(_) => 0,
                Base::Theme(slot) => {
                    let mut all = SLOTS.iter();
                    let found = all.find(|(_, known)| *known == slot);
                    found.map_or(0, |(number, _)| *number as i32)
                }
            })),
            "brightness" | "tintandshade" => Ok(Value::Single(brightness(&own) as f32)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_color(
        &mut self,
        own: &Tint,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let (known, theme) = self.tint(own)?;
        let opacity = alpha(&known, &theme);
        let color = match member {
            "" | "rgb" => with_alpha(Color::rgb(color::from_value(value)?), opacity),
            "objectthemecolor" => {
                let number = value.whole()?;
                let mut all = SLOTS.iter();
                let found = all.find(|(known, _)| *known == number);
                with_alpha(Color::theme(found.ok_or(Fault::ARGUMENT)?.1), opacity)
            }
            "brightness" | "tintandshade" => {
                let part = self.number(value)?;
                if !(-1.0..=1.0).contains(&part) {
                    return Err(Fault::ARGUMENT);
                }
                shaded(known, part)
            }
            _ => return Err(Fault::MEMBER.about(member)),
        };
        match own {
            Tint::Front(own) => {
                let mut fill = self.fill(own)?;
                match &mut fill {
                    Fill::Gradient(own) if !own.stops.is_empty() => own.stops[0].color = color,
                    Fill::Pattern { front, .. } => *front = color,
                    _ => fill = Fill::Solid(color),
                }
                self.paint(own, fill)
            }
            Tint::Back(own) => {
                let mut fill = self.fill(own)?;
                match &mut fill {
                    Fill::Gradient(own) => match own.stops.last_mut() {
                        Some(own) => own.color = color,
                        None => return Err(Fault::ARGUMENT),
                    },
                    Fill::Pattern { back, .. } => *back = color,
                    // У сплошной заливки второго цвета не видно: PowerPoint
                    // его тоже никак не показывает.
                    _ => return Ok(()),
                }
                self.paint(own, fill)
            }
            Tint::Line(own) => {
                let mut line = self.line(*own)?;
                line.fill = Fill::Solid(color);
                self.draw(*own, line)
            }
        }
    }

    pub(super) fn of_shadow(
        &mut self,
        own: At,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        match member {
            "visible" => Ok(state(Some(self.shape(own)?.look.effects.shadow.is_some()))),
            _ => Err(self.unsupported(Phrase::new(
                "у тени макрос меняет только видимость",
                "a macro can only show or hide a shadow",
            ))),
        }
    }

    pub(super) fn set_shadow(
        &mut self,
        (slide, shape): At,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        match member {
            "visible" => {
                let is_on = self.truth(value)?;
                if self.shape((slide, shape))?.look.effects.shadow.is_some() == is_on {
                    return Ok(());
                }
                let edit = self.model().set_look(slide, shape, |look| {
                    look.change(&LookChange::Shadow(is_on));
                });
                self.commit(edit).map(|_| ())
            }
            _ => self.of_shadow((slide, shape), member, &[]).map(|_| ()),
        }
    }
}
