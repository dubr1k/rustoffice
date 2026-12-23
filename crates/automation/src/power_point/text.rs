//! Текст фигур: места, правка и рамка текста.
//!
//! Место в тексте — номер знака от начала. Абзацы разделяет один знак `\r`,
//! строки внутри абзаца — `\u{b}`: так текст видит код PowerPoint.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;
use ro_slides::{
    Anchor, Caret, Flow, Shape, SlideId, TextParagraph, TextPlace, TextSpan, TextStyle,
};

use super::thing::{Extent, Home, Thing};
use super::{PowerPoint, emu, points, state};
use crate::given::nothing;

const PLAIN: Phrase = Phrase::new(
    "у заметок докладчика меняется только текст",
    "only the text of speaker notes can be changed",
);
const LAYOUT: Phrase = Phrase::new(
    "строки и размеры текста зависят от вёрстки, макросу они недоступны",
    "text lines and sizes depend on the layout and are not available to macros",
);

pub(super) type Part<'a> = (Home, &'a Extent);

pub(super) fn slide_of(home: Home) -> SlideId {
    match home {
        Home::Place(place) => place.slide,
        Home::Notes(slide) => slide,
    }
}

/// Длина текста вместе с разделителями абзацев.
pub(super) fn length(lines: &[String]) -> usize {
    let own: usize = lines.iter().map(|own| own.chars().count()).sum();
    own + lines.len().saturating_sub(1)
}

pub(super) fn linear(lines: &[String], at: Caret) -> usize {
    let before = lines.iter().take(at.paragraph);
    let before: usize = before.map(|own| own.chars().count() + 1).sum();
    let line = lines.get(at.paragraph).and_then(|own| own.get(..at.offset));
    before + line.map_or(0, |own| own.chars().count())
}

/// Место по номеру знака. Номер после конца означает конец.
pub(super) fn caret(lines: &[String], mut at: usize) -> Caret {
    for (index, line) in lines.iter().enumerate() {
        let size = line.chars().count();
        if at <= size {
            let own = line.char_indices().nth(at);
            return Caret::new(index, own.map_or(line.len(), |(byte, _)| byte));
        }
        at -= size + 1;
    }
    let last = lines.len().saturating_sub(1);
    Caret::new(last, lines.last().map_or(0, String::len))
}

/// Текст VBA без знаков, которых нет в презентации.
fn cleaned(text: &str) -> String {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    let is_known = |own: &char| !own.is_control() || matches!(own, '\t' | '\r' | '\u{b}');
    text.chars().filter(is_known).collect()
}

impl PowerPoint {
    pub(super) fn paragraphs(&self, home: Home) -> Result<&[TextParagraph], Fault> {
        match home {
            Home::Place(place) => {
                let own = self.model().paragraphs(place);
                own.map_err(|error| self.wrong(&error))
            }
            Home::Notes(_) => Err(self.unsupported(PLAIN)),
        }
    }

    pub(super) fn lines(&self, home: Home) -> Result<Vec<String>, Fault> {
        match home {
            Home::Place(_) => {
                let own = self.paragraphs(home)?.iter();
                Ok(own.map(TextParagraph::text).collect())
            }
            Home::Notes(slide) => {
                let own = self.slide(slide)?.notes.split('\n');
                Ok(own.map(str::to_owned).collect())
            }
        }
    }

    /// Начало и конец отрезка в нынешнем тексте.
    pub(super) fn bounds(&self, (home, extent): Part<'_>) -> Result<(usize, usize), Fault> {
        let size = length(&self.lines(home)?);
        Ok(match extent.0.get() {
            Some((start, end)) => (start.min(size), end.clamp(start.min(size), size)),
            None => (0, size),
        })
    }

    pub(super) fn text_in(&self, part: Part<'_>) -> Result<String, Fault> {
        let (start, end) = self.bounds(part)?;
        let own = self.lines(part.0)?.join("\r");
        Ok(own.chars().skip(start).take(end - start).collect())
    }

    /// Отрезок редактора. У заметок его нет.
    pub(super) fn span(&self, part: Part<'_>) -> Result<(TextPlace, TextSpan), Fault> {
        let Home::Place(place) = part.0 else {
            return Err(self.unsupported(PLAIN));
        };
        let (start, end) = self.bounds(part)?;
        let lines = self.lines(part.0)?;
        let span = TextSpan {
            anchor: caret(&lines, start),
            head: caret(&lines, end),
        };
        Ok((place, span))
    }

    /// Заменяет знаки отрезка и возвращает длину нового текста.
    pub(super) fn write(
        &mut self,
        home: Home,
        (start, end): (usize, usize),
        text: &str,
    ) -> Result<usize, Fault> {
        let text = cleaned(text);
        let size = text.chars().count();
        let text = text.replace('\r', "\n");
        let lines = self.lines(home)?;
        let edit = match home {
            Home::Place(place) => {
                let span = TextSpan {
                    anchor: caret(&lines, start),
                    head: caret(&lines, end),
                };
                self.model().replace_span(place, &span, &text)
            }
            Home::Notes(slide) => {
                let old: Vec<char> = lines.join("\n").chars().collect();
                let parts = [&old[..start.min(old.len())], &old[end.min(old.len())..]];
                let [before, after] = parts.map(|own| own.iter().collect::<String>());
                let notes = format!("{before}{text}{after}");
                self.model().set_notes(slide, &notes)
            }
        };
        self.commit(edit)?;
        Ok(size)
    }

    /// Оформление участков отрезка с учётом макета и образца.
    pub(super) fn styles(&self, part: Part<'_>) -> Result<Vec<TextStyle>, Fault> {
        let (place, span) = self.span(part)?;
        let shape = self.shape((place.slide, place.shape))?;
        let cell = match place.cell {
            Some(_) => Some(self.cell_look(place)?.style),
            None => None,
        };
        let mut output: Vec<TextStyle> = Vec::new();
        for (index, line) in self.paragraphs(part.0)?.iter().enumerate() {
            let Some(range) = span.part(index, line.len()) else {
                continue;
            };
            let level = shape.levels.get(usize::from(line.level));
            let base = level.map(|own| own.style.clone()).unwrap_or_default();
            let base = match &cell {
                Some(own) => own.over(&base),
                None => base,
            };
            let mut start = 0;
            for run in &line.runs {
                let end = start + run.text.len();
                let is_inside = match range.is_empty() {
                    true => start <= range.start && range.start <= end,
                    false => start < range.end && range.start < end,
                };
                start = end;
                let own = run.style.over(&base);
                if is_inside && output.last() != Some(&own) {
                    output.push(own);
                }
            }
        }
        Ok(output)
    }

    pub(super) fn restyle(
        &mut self,
        part: Part<'_>,
        change: impl Fn(&mut TextStyle),
    ) -> Result<(), Fault> {
        let (place, span) = self.span(part)?;
        let edit = self.model().restyle(place, &span, change);
        self.commit(edit).map(|_| ())
    }

    pub(super) fn reshape(
        &mut self,
        part: Part<'_>,
        change: impl Fn(&mut TextParagraph),
    ) -> Result<(), Fault> {
        let (place, span) = self.span(part)?;
        let edit = self.model().reshape(place, &span, change);
        self.commit(edit).map(|_| ())
    }

    /// Фигура или ячейка, которой принадлежит рамка текста.
    fn sides(&self, home: Home) -> Result<([i64; 4], Anchor), Fault> {
        let Home::Place(place) = home else {
            return Err(self.unsupported(PLAIN));
        };
        let shape = self.shape((place.slide, place.shape))?;
        match place.cell {
            None => Ok((shape.insets, shape.anchor)),
            Some(cell) => {
                let table = shape.table.as_ref().ok_or(Fault::OBJECT)?;
                let cell = table.cell(cell).ok_or(Fault::SUBSCRIPT)?;
                Ok((cell.insets, cell.anchor))
            }
        }
    }

    pub(super) fn of_frame(
        &mut self,
        (home, is_new): (Home, bool),
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "" | "textrange" => {
                let whole = Extent::default();
                match given.is_empty() {
                    true => Ok(Thing::Text(home, whole).value()),
                    false => self.of_text((home, &whole), "characters", given),
                }
            }
            "hastext" => {
                nothing(given)?;
                let own = self.lines(home)?;
                Ok(state(Some(own.iter().any(|own| !own.is_empty()))))
            }
            "deletetext" => {
                nothing(given)?;
                let end = length(&self.lines(home)?);
                self.write(home, (0, end), "")?;
                Ok(Value::Empty)
            }
            "marginleft" | "margintop" | "marginright" | "marginbottom" => {
                let ([left, top, right, bottom], _) = self.sides(home)?;
                Ok(points(match member {
                    "marginleft" => left,
                    "margintop" => top,
                    "marginright" => right,
                    _ => bottom,
                }))
            }
            "verticalanchor" => {
                let (_, anchor) = self.sides(home)?;
                Ok(Value::Long(match anchor {
                    Anchor::Top => 1,
                    Anchor::Middle => 3,
                    Anchor::Bottom => 4,
                }))
            }
            "wordwrap" | "autosize" | "orientation" => {
                let Home::Place(place) = home else {
                    return Err(self.unsupported(PLAIN));
                };
                let shape = self.shape((place.slide, place.shape))?;
                Ok(match member {
                    "wordwrap" => state(Some(place.cell.is_some() || shape.wraps)),
                    "autosize" => Value::Long(match (shape.body.grows, shape.shrinks) {
                        (true, _) => 1,
                        // Сжатие текста знает только `TextFrame2`.
                        (_, true) if is_new => 2,
                        (_, true) => -2,
                        _ => 0,
                    }),
                    _ => Value::Long(match shape.flow {
                        Flow::Horizontal => 1,
                        Flow::Up => 2,
                        Flow::Down => 3,
                    }),
                })
            }
            "parent" => match home {
                Home::Place(place) if place.cell.is_some() => Ok(Thing::CellShape(place).value()),
                Home::Place(place) => Ok(Thing::Shape((place.slide, place.shape)).value()),
                Home::Notes(slide) => Ok(Thing::NotesShape(slide).value()),
            },
            "ruler" | "column" | "warpformat" | "threed" => Err(self.unsupported(LAYOUT)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_frame(
        &mut self,
        (home, _): (Home, bool),
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        if matches!(member, "" | "textrange") {
            return self.set_text((home, &Extent::default()), "", value);
        }
        let Home::Place(place) = home else {
            return Err(self.unsupported(PLAIN));
        };
        let side = match member {
            "marginleft" => Some(0),
            "margintop" => Some(1),
            "marginright" => Some(2),
            "marginbottom" => Some(3),
            _ => None,
        };
        if let Some(side) = side {
            let own = self.number(value)?;
            if !(0.0..=4000.0).contains(&own) {
                return Err(Fault::ARGUMENT);
            }
            let own = emu(own);
            return self.reframe(
                place,
                move |cell| cell.insets[side] = own,
                move |shape| {
                    shape.body.insets[side] = Some(own);
                },
            );
        }
        match member {
            "verticalanchor" => {
                let own = match value.whole()? {
                    1 | 2 => Anchor::Top,
                    3 => Anchor::Middle,
                    4 | 5 => Anchor::Bottom,
                    _ => return Err(Fault::ARGUMENT),
                };
                self.reframe(
                    place,
                    move |cell| cell.anchor = own,
                    move |shape| {
                        shape.body.anchor = Some(own);
                    },
                )
            }
            _ if place.cell.is_some() => Err(self.unsupported(Phrase::new(
                "у ячейки меняются только поля и положение текста",
                "only the margins and the text position of a cell can be changed",
            ))),
            "wordwrap" => {
                let own = self.truth(value)?;
                self.reframe(place, |_| {}, move |shape| shape.body.wraps = Some(own))
            }
            "autosize" => {
                let (grows, shrinks) = match value.whole()? {
                    0 => (false, false),
                    1 => (true, false),
                    2 => (false, true),
                    _ => return Err(Fault::ARGUMENT),
                };
                self.reframe(
                    place,
                    |_| {},
                    move |shape| {
                        shape.body.grows = grows;
                        shape.body.shrinks = Some(shrinks);
                    },
                )
            }
            "orientation" => {
                let own = match value.whole()? {
                    1 => Flow::Horizontal,
                    2 => Flow::Up,
                    3 | 5 => Flow::Down,
                    _ => return Err(Fault::ARGUMENT),
                };
                self.reframe(place, |_| {}, move |shape| shape.body.flow = Some(own))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    fn reframe(
        &mut self,
        place: TextPlace,
        cell: impl FnOnce(&mut ro_slides::Cell),
        shape: impl FnOnce(&mut Shape),
    ) -> Result<(), Fault> {
        let label = Phrase::new("Рамка текста", "Text frame");
        let edit = match place.cell {
            Some(at) => self.model().change_cell(place.slide, place.shape, at, cell),
            None => self
                .model()
                .change_shape(place.slide, place.shape, label, shape),
        };
        self.commit(edit).map(|_| ())
    }

    pub(super) fn no_layout(&self) -> Fault {
        self.unsupported(LAYOUT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_count_characters_with_paragraph_marks() {
        let lines = ["Да\u{b}нет".to_owned(), String::new(), "ab".to_owned()];
        assert_eq!(length(&lines), 10);
        assert_eq!(caret(&lines, 2), Caret::new(0, 4));
        assert_eq!(caret(&lines, 7), Caret::new(1, 0));
        assert_eq!(caret(&lines, 9), Caret::new(2, 1));
        assert_eq!(caret(&lines, 99), Caret::new(2, 2));
        for at in 0..=10 {
            assert_eq!(linear(&lines, caret(&lines, at)), at);
        }
    }
}
