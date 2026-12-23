//! Шрифт, абзац и маркер списка.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;
use ro_slides::{
    Align, Bullet, Caps, Count, Marker, MarkerSize, Spacing, TextParagraph, TextStyle,
};

use super::text::{Part, slide_of};
use super::thing::{Painted, Thing, Tint};
use super::{PowerPoint, emu, points, state};
use crate::given::nothing;

/// Нумерация `ppBullet…`: образец с `%` на месте числа.
const NUMBERS: [(i64, &str); 5] = [(3, "%."), (2, "%)"), (13, "%"), (12, "(%)"), (-1, "%:")];

/// Общее значение или `None`, если участки различаются.
fn common<T, V: PartialEq>(all: &[T], own: impl Fn(&T) -> V) -> Option<V> {
    let mut all = all.iter().map(own);
    let first = all.next()?;
    all.all(|other| other == first).then_some(first)
}

fn mixed() -> Value {
    Value::Long(-2)
}

fn spacing(own: Spacing) -> (f64, bool) {
    match own {
        Spacing::Percent(own) => (f64::from(own) / 100_000.0, true),
        Spacing::Exact(own) => (f64::from(own) / 100.0, false),
    }
}

impl PowerPoint {
    pub(super) fn of_font(
        &mut self,
        part: Part<'_>,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let all = self.styles(part)?;
        let flag = |own: fn(&TextStyle) -> Option<bool>| {
            state(common(&all, |style| own(style).unwrap_or(false)))
        };
        let shift = |own: &TextStyle| own.baseline.unwrap_or(0);
        Ok(match member {
            "bold" => flag(|own| own.bold),
            "italic" => flag(|own| own.italic),
            "underline" | "underlinestyle" => {
                let own = common(&all, |own| own.underline.unwrap_or(false));
                match (member, own) {
                    // `msoUnderlineSingleLine`.
                    ("underlinestyle", Some(true)) => Value::Long(2),
                    _ => state(own),
                }
            }
            "strikethrough" => flag(|own| own.strike),
            "strike" => match common(&all, |own| own.strike.unwrap_or(false)) {
                Some(own) => Value::Long(i32::from(own)),
                None => mixed(),
            },
            "allcaps" => flag(|own| Some(own.caps == Some(Caps::All))),
            "smallcaps" => flag(|own| Some(own.caps == Some(Caps::Small))),
            "size" => match common(&all, |own| own.centipoints.unwrap_or(1800)) {
                Some(own) => Value::Single(own as f32 / 100.0),
                None => mixed(),
            },
            "" | "name" | "nameascii" | "nameother" => match common(&all, |own| own.font.clone()) {
                Some(own) => {
                    let slide = self.slide(slide_of(part.0))?;
                    let theme = self.model().theme(slide);
                    let own = own.unwrap_or_else(|| "+mn-lt".into());
                    Value::from(theme.font(&own).unwrap_or(""))
                }
                None => Value::from(""),
            },
            "subscript" => flag(|own| Some(own.baseline.unwrap_or(0) < 0)),
            "superscript" => flag(|own| Some(own.baseline.unwrap_or(0) > 0)),
            "baselineoffset" => match common(&all, shift) {
                Some(own) => Value::Single((f64::from(own) / 100_000.0) as f32),
                None => mixed(),
            },
            "color" => Thing::Color(Tint::Front(Painted::Text(part.0, part.1.clone()))).value(),
            "fill" => Self::letters(part),
            "shadow" | "emboss" | "line" | "glow" | "reflection" | "spacing" | "kerning" => {
                return Err(self.effects());
            }
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    fn effects(&self) -> Fault {
        self.unsupported(Phrase::new(
            "эффекты букв макросу недоступны",
            "letter effects are not available to macros",
        ))
    }

    pub(super) fn set_font(
        &mut self,
        part: Part<'_>,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        // `msoTriStateToggle` меняет состояние на обратное.
        let toggled = |own: fn(&TextStyle) -> bool| -> Result<bool, Fault> {
            match value.whole() {
                Ok(-3) => Ok(!self.styles(part)?.first().is_some_and(own)),
                _ => self.truth(value),
            }
        };
        match member {
            "bold" => {
                let own = Some(toggled(|own| own.bold == Some(true))?);
                self.restyle(part, |style| style.bold = own)
            }
            "italic" => {
                let own = Some(toggled(|own| own.italic == Some(true))?);
                self.restyle(part, |style| style.italic = own)
            }
            "underline" => {
                let own = Some(toggled(|own| own.underline == Some(true))?);
                self.restyle(part, |style| style.underline = own)
            }
            "underlinestyle" | "strike" => {
                let is_on = value.whole()? > 0;
                self.restyle(part, |style| match member {
                    "strike" => style.strike = Some(is_on),
                    _ => style.underline = Some(is_on),
                })
            }
            "strikethrough" => {
                let own = Some(toggled(|own| own.strike == Some(true))?);
                self.restyle(part, |style| style.strike = own)
            }
            "allcaps" | "smallcaps" => {
                let own = match (self.truth(value)?, member) {
                    (true, "allcaps") => Caps::All,
                    (true, _) => Caps::Small,
                    (false, _) => Caps::None,
                };
                self.restyle(part, |style| style.caps = Some(own))
            }
            "size" => {
                let own = self.number(value)?;
                if !(1.0..=4000.0).contains(&own) {
                    return Err(Fault::ARGUMENT);
                }
                let own = Some((own * 100.0).round() as u32);
                self.restyle(part, |style| style.centipoints = own)
            }
            "" | "name" | "nameascii" | "nameother" => {
                let own = self.text_of(value)?;
                if own.trim().is_empty() {
                    return Err(Fault::ARGUMENT);
                }
                self.restyle(part, |style| style.font = Some(own.clone()))
            }
            "subscript" | "superscript" => {
                let own = match (self.truth(value)?, member) {
                    (true, "subscript") => -25_000,
                    (true, _) => 30_000,
                    (false, _) => 0,
                };
                self.restyle(part, |style| style.baseline = Some(own))
            }
            "baselineoffset" => {
                let own = self.number(value)?;
                if !(-1.0..=1.0).contains(&own) {
                    return Err(Fault::ARGUMENT);
                }
                let own = Some((own * 100_000.0).round() as i32);
                self.restyle(part, |style| style.baseline = own)
            }
            "color" => {
                let own = Tint::Front(Painted::Text(part.0, part.1.clone()));
                self.set_color(&own, "", value)
            }
            "shadow" | "emboss" => match self.truth(value)? {
                true => Err(self.effects()),
                false => Ok(()),
            },
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Свойство абзацев отрезка с учётом уровня.
    fn lines_of<V: PartialEq>(
        &self,
        part: Part<'_>,
        own: impl Fn(&TextParagraph, &ro_slides::LevelStyle) -> V,
    ) -> Result<Option<V>, Fault> {
        let (place, span) = self.span(part)?;
        let shape = self.shape((place.slide, place.shape))?;
        let usual = ro_slides::LevelStyle::default();
        let all = self.paragraphs(part.0)?;
        let all = &all[span.start().paragraph..=span.end().paragraph];
        Ok(common(all, |line| {
            let level = shape.levels.get(usize::from(line.level));
            own(line, level.unwrap_or(&usual))
        }))
    }

    pub(super) fn of_format(
        &mut self,
        part: Part<'_>,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let space = |line: &TextParagraph, level: &ro_slides::LevelStyle| match member {
            "spacewithin" | "linerulewithin" => line
                .line
                .or(level.line)
                .unwrap_or(Spacing::Percent(100_000)),
            "spacebefore" | "linerulebefore" => {
                line.before.or(level.before).unwrap_or(Spacing::Exact(0))
            }
            _ => line.after.or(level.after).unwrap_or(Spacing::Exact(0)),
        };
        match member {
            "alignment" => {
                let own = self.lines_of(part, |line, level| line.align.unwrap_or(level.align))?;
                Ok(Value::Long(match own {
                    Some(Align::Start) => 1,
                    Some(Align::Center) => 2,
                    Some(Align::End) => 3,
                    Some(Align::Justify) => 4,
                    None => -2,
                }))
            }
            "bullet" => Ok(Thing::Bullet(part.0, part.1.clone()).value()),
            "spacewithin" | "spacebefore" | "spaceafter" => {
                let own = self.lines_of(part, space)?;
                Ok(own.map_or_else(mixed, |own| Value::Single(spacing(own).0 as f32)))
            }
            "linerulewithin" | "linerulebefore" | "lineruleafter" => {
                Ok(state(self.lines_of(part, space)?.map(|own| spacing(own).1)))
            }
            "leftindent" => {
                let own = self.lines_of(part, |line, level| line.margin.unwrap_or(level.margin))?;
                Ok(own.map_or_else(mixed, points))
            }
            "firstlineindent" => {
                let own = self.lines_of(part, |line, level| line.indent.unwrap_or(level.indent))?;
                Ok(own.map_or_else(mixed, points))
            }
            "textdirection" => Ok(Value::Long(1)),
            "wordwrap" => Ok(state(Some(true))),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_format(
        &mut self,
        part: Part<'_>,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        match member {
            "alignment" => {
                let own = match value.whole()? {
                    1 => Align::Start,
                    2 => Align::Center,
                    3 => Align::End,
                    4..=7 => Align::Justify,
                    _ => return Err(Fault::ARGUMENT),
                };
                self.reshape(part, |line| line.align = Some(own))
            }
            "spacewithin" | "spacebefore" | "spaceafter" => {
                let own = self.number(value)?;
                if !(0.0..=1584.0).contains(&own) {
                    return Err(Fault::ARGUMENT);
                }
                // Единицу задаёт соседнее свойство `LineRule…`.
                let rule = member.replace("space", "linerule");
                let in_lines = self.of_format(part, &rule, &[])?.whole()? != 0;
                let own = match in_lines {
                    true => Spacing::Percent((own * 100_000.0).round() as u32),
                    false => Spacing::Exact((own * 100.0).round() as u32),
                };
                self.space(part, member, own)
            }
            "linerulewithin" | "linerulebefore" | "lineruleafter" => {
                let in_lines = self.truth(value)?;
                let known = self.of_format(part, member, &[])?.whole()? != 0;
                if in_lines == known {
                    return Ok(());
                }
                let name = member.replace("linerule", "space");
                // Прежнее число в новых единицах смысла не имеет.
                let own = match (in_lines, name.as_str()) {
                    (true, "spacewithin") => Spacing::Percent(100_000),
                    (true, _) => Spacing::Percent(0),
                    (false, "spacewithin") => Spacing::Exact(1200),
                    (false, _) => Spacing::Exact(0),
                };
                self.space(part, &name, own)
            }
            "leftindent" | "firstlineindent" => {
                let own = self.number(value)?;
                if !(-4000.0..=4000.0).contains(&own) {
                    return Err(Fault::ARGUMENT);
                }
                let own = Some(emu(own));
                self.reshape(part, |line| match member {
                    "leftindent" => line.margin = own,
                    _ => line.indent = own,
                })
            }
            "wordwrap" | "textdirection" | "hangingpunctuation" => Ok(()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    fn space(&mut self, part: Part<'_>, member: &str, own: Spacing) -> Result<(), Fault> {
        self.reshape(part, |line| match member {
            "spacewithin" => line.line = Some(own),
            "spacebefore" => line.before = Some(own),
            _ => line.after = Some(own),
        })
    }

    pub(super) fn of_bullet(
        &mut self,
        part: Part<'_>,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let own = self.lines_of(part, |line, level| {
            line.bullet.clone().unwrap_or_else(|| level.bullet.clone())
        })?;
        let marker = |own: fn(&Marker) -> bool| {
            self.lines_of(part, move |line, level| {
                own(&line.marker.over(&level.marker))
            })
        };
        Ok(match member {
            "" | "visible" => state(own.map(|own| own.is_some())),
            "type" => Value::Long(match own {
                None => -2,
                Some(None) => 0,
                Some(Some(Bullet::Text(_))) => 1,
                Some(Some(Bullet::Number(_))) => 2,
            }),
            "character" => match own.flatten() {
                Some(Bullet::Text(own)) => {
                    let own = own.chars().next().map_or(0, |own| own as u32);
                    Value::Long(i32::try_from(own).unwrap_or(0))
                }
                _ => Value::Long(-2),
            },
            "style" => match own.flatten() {
                Some(Bullet::Number(own)) => {
                    let mut all = NUMBERS.iter();
                    let found = all.find(|(_, known)| Count::from(*known) == own);
                    Value::Long(found.map_or(-2, |(number, _)| *number as i32))
                }
                _ => Value::Long(-2),
            },
            "relativesize" => {
                let own = self.lines_of(part, |line, level| {
                    line.marker.over(&level.marker).size.flatten()
                })?;
                Value::Single(match own.flatten() {
                    Some(MarkerSize::Percent(own)) => own as f32 / 100_000.0,
                    _ => 1.0,
                })
            }
            "usetextcolor" => state(marker(|own| {
                own.color.as_ref().is_none_or(Option::is_none)
            })?),
            "usetextfont" => state(marker(|own| own.font.as_ref().is_none_or(Option::is_none))?),
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    pub(super) fn set_bullet(
        &mut self,
        part: Part<'_>,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let known = self.lines_of(part, |line, level| {
            line.bullet.clone().unwrap_or_else(|| level.bullet.clone())
        })?;
        let dot = || Bullet::Text("•".into());
        let next = match member {
            "" | "visible" => match self.truth(value)? {
                true => Some(known.flatten().unwrap_or_else(dot)),
                false => None,
            },
            "type" => match value.whole()? {
                0 => None,
                1 => Some(dot()),
                2 => Some(Bullet::Number("%.".into())),
                _ => {
                    return Err(self.unsupported(Phrase::new(
                        "маркер-рисунок макросу недоступен",
                        "picture bullets are not available to macros",
                    )));
                }
            },
            "character" => {
                // Коды больше 32767 приходят отрицательными числами `Integer`.
                let code = value.whole()?;
                let code = if code < 0 { code + 65_536 } else { code };
                let own = u32::try_from(code).ok().and_then(char::from_u32);
                let own = own.filter(|own| !own.is_control());
                Some(Bullet::Text(own.ok_or(Fault::ARGUMENT)?.to_string()))
            }
            "style" => {
                let number = value.whole()?;
                let mut all = NUMBERS.iter();
                let found = all.find(|(known, _)| *known == number).ok_or_else(|| {
                    self.unsupported(Phrase::new(
                        "нумерация буквами и римскими цифрами макросу недоступна",
                        "lettered and Roman numbering is not available to macros",
                    ))
                })?;
                Some(Bullet::Number(found.1.into()))
            }
            "relativesize" => {
                let own = self.number(value)?;
                if !(0.25..=4.0).contains(&own) {
                    return Err(Fault::ARGUMENT);
                }
                let own = MarkerSize::Percent((own * 100_000.0).round() as u32);
                return self.reshape(part, |line| line.marker.size = Some(Some(own)));
            }
            "usetextcolor" | "usetextfont" => {
                if !self.truth(value)? {
                    return Ok(());
                }
                return self.reshape(part, |line| match member {
                    "usetextcolor" => line.marker.color = Some(None),
                    _ => line.marker.font = Some(None),
                });
            }
            _ => return Err(Fault::MEMBER.about(member)),
        };
        self.reshape(part, |line| line.set_bullet(next.clone()))
    }
}
