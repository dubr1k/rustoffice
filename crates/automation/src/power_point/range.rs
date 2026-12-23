//! `TextRange`: части текста, вставка, поиск и замена.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;
use ro_slides::Selection;

use super::text::{Part, length};
use super::thing::{Clicked, Extent, Home, Painted, Thing, Unit};
use super::{Clipping, PowerPoint};
use crate::given::{arranged, needed, nothing, text, truth, whole};

fn is_letter(own: char) -> bool {
    own.is_alphanumeric() || own == '_'
}

/// Отрезки единиц внутри текста. Слово берёт пробелы после себя, абзац —
/// свой разделитель: так их считает PowerPoint.
fn pieces(own: &[char], unit: Unit) -> Vec<(usize, usize)> {
    let mut output = Vec::new();
    let mut start = 0;
    while start < own.len() {
        let rest = &own[start..];
        let size = match unit {
            Unit::Character | Unit::Run => 1,
            Unit::Paragraph => {
                let end = rest.iter().position(|own| *own == '\r');
                end.map_or(rest.len(), |own| own + 1)
            }
            Unit::Sentence => {
                let end = rest.iter().enumerate().position(|(at, own)| {
                    let next = rest.get(at + 1);
                    *own == '\r'
                        || (matches!(own, '.' | '!' | '?')
                            && next.is_none_or(|own| own.is_whitespace()))
                });
                let end = end.map_or(rest.len(), |own| own + 1);
                let spaces = rest[end..].iter().take_while(|own| **own == ' ');
                end + if rest[end - 1] == '\r' {
                    0
                } else {
                    spaces.count()
                }
            }
            Unit::Word => {
                let first = is_letter(rest[0]);
                let word = rest.iter().take_while(|own| is_letter(**own)).count();
                let size = if first { word } else { 1 };
                let spaces = rest[size..].iter().take_while(|own| **own == ' ').count();
                size + if rest[0] == '\r' { 0 } else { spaces }
            }
        };
        output.push((start, start + size));
        start += size;
    }
    output
}

/// Ищет образец. Возвращает начало от нуля.
fn search(
    own: &[char],
    what: &[char],
    from: usize,
    matches_case: bool,
    is_word: bool,
) -> Option<usize> {
    let folded = |own: char| own.to_lowercase().next().unwrap_or(own);
    let is_same = |one: &char, two: &char| match matches_case {
        true => one == two,
        false => folded(*one) == folded(*two),
    };
    if what.is_empty() || own.len() < what.len() {
        return None;
    }
    (from..=own.len() - what.len()).find(|at| {
        let end = at + what.len();
        let inner = own[*at..end].iter().zip(what);
        let is_edge = |at: Option<&char>| at.is_none_or(|own| !is_letter(*own));
        inner.into_iter().all(|(one, two)| is_same(one, two))
            && (!is_word
                || (is_edge(at.checked_sub(1).and_then(|at| own.get(at))) && is_edge(own.get(end))))
    })
}

fn recased(own: &str, kind: i64) -> Option<String> {
    Some(match kind {
        // С прописной только первая буква предложения.
        1 => {
            let mut is_start = true;
            let own = own.chars().flat_map(|own| {
                let next: Vec<char> = match is_start && own.is_alphabetic() {
                    true => own.to_uppercase().collect(),
                    false => own.to_lowercase().collect(),
                };
                if own.is_alphanumeric() {
                    is_start = false;
                } else if matches!(own, '.' | '!' | '?' | '\r') {
                    is_start = true;
                }
                next
            });
            own.collect()
        }
        2 => own.to_lowercase(),
        3 => own.to_uppercase(),
        4 => {
            let mut is_start = true;
            let own = own.chars().flat_map(|own| {
                let next: Vec<char> = match is_start {
                    true => own.to_uppercase().collect(),
                    false => own.to_lowercase().collect(),
                };
                is_start = !own.is_alphanumeric();
                next
            });
            own.collect()
        }
        5 => {
            let own = own.chars().flat_map(|own| -> Vec<char> {
                match own.is_uppercase() {
                    true => own.to_lowercase().collect(),
                    false => own.to_uppercase().collect(),
                }
            });
            own.collect()
        }
        _ => return None,
    })
}

impl PowerPoint {
    /// Части отрезка в номерах знаков всего текста.
    fn pieces(&self, part: Part<'_>, unit: Unit) -> Result<Vec<(usize, usize)>, Fault> {
        let (start, end) = self.bounds(part)?;
        if unit == Unit::Run {
            return self.runs(part);
        }
        let own: Vec<char> = self.text_in(part)?.chars().collect();
        let mut output = pieces(&own, unit);
        // Пустой последний абзац тоже абзац.
        if unit == Unit::Paragraph
            && own.last().is_none_or(|own| *own == '\r')
            && !output.is_empty()
        {
            let size = length(&self.lines(part.0)?);
            if end == size {
                output.push((own.len(), own.len()));
            }
        }
        output
            .iter_mut()
            .for_each(|own| *own = (own.0 + start, own.1 + start));
        Ok(output)
    }

    /// Участки одного оформления.
    fn runs(&self, part: Part<'_>) -> Result<Vec<(usize, usize)>, Fault> {
        let (start, end) = self.bounds(part)?;
        let mut output = Vec::new();
        let mut at = 0;
        for line in self.paragraphs(part.0)? {
            for run in &line.runs {
                let next = at + run.text.chars().count();
                let own = (at.max(start), next.min(end));
                if own.0 < own.1 {
                    output.push(own);
                }
                at = next;
            }
            at += 1;
        }
        Ok(output)
    }

    /// Несколько частей подряд: `Paragraphs(2, 3)`.
    fn piece(&self, part: Part<'_>, unit: Unit, given: &[Given]) -> Result<Value, Fault> {
        let [start, count] = arranged(given, ["start", "length"])?;
        let first = needed(whole(&start)?)?;
        let count = whole(&count)?.unwrap_or(1);
        let all = self.pieces(part, unit)?;
        let (_, end) = self.bounds(part)?;
        let first = usize::try_from(first)
            .ok()
            .and_then(|own| own.checked_sub(1));
        let first = first.ok_or(Fault::ARGUMENT)?;
        let count = usize::try_from(count).map_err(|_| Fault::ARGUMENT)?;
        // Номер за концом даёт пустой отрезок в конце, как в PowerPoint.
        let from = all.get(first).map_or(end, |own| own.0);
        let last = first.saturating_add(count).min(all.len());
        let to = match last.checked_sub(1) {
            Some(last) if last >= first => all[last].1,
            _ => from,
        };
        Ok(Thing::Text(part.0, Extent::new(from, to)).value())
    }

    pub(super) fn of_pieces(
        &mut self,
        part: Part<'_>,
        unit: Unit,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "count" => {
                nothing(given)?;
                Ok(Value::count(self.pieces(part, unit)?.len()))
            }
            "item" => self.piece(part, unit, given),
            "" if !given.is_empty() => self.piece(part, unit, given),
            _ => self.of_text(part, member, given),
        }
    }

    pub(super) fn of_text(
        &mut self,
        part: Part<'_>,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let (home, extent) = part;
        let unit = match member {
            "characters" => Some(Unit::Character),
            "words" => Some(Unit::Word),
            "sentences" => Some(Unit::Sentence),
            "paragraphs" => Some(Unit::Paragraph),
            "runs" => Some(Unit::Run),
            _ => None,
        };
        if let Some(unit) = unit {
            return match given.is_empty() {
                true => Ok(Thing::Pieces(home, extent.clone(), unit).value()),
                false => self.piece(part, unit, given),
            };
        }
        let (start, end) = self.bounds(part)?;
        match member {
            "" | "text" => Ok(Value::from(self.text_in(part)?.as_str())),
            "start" => Ok(Value::count(start + 1)),
            "length" => Ok(Value::count(end - start)),
            "count" => Ok(Value::Long(1)),
            "item" => Ok(Thing::Text(home, extent.clone()).value()),
            "font" => Ok(Thing::Font(home, extent.clone()).value()),
            "paragraphformat" => Ok(Thing::ParagraphFormat(home, extent.clone()).value()),
            "indentlevel" => {
                let (_, span) = self.span(part)?;
                let own = self.paragraphs(home)?;
                let own = &own[span.start().paragraph..=span.end().paragraph];
                let first = own.first().map_or(0, |own| own.level);
                let is_same = own.iter().all(|own| own.level == first);
                Ok(Value::Long(if is_same { i32::from(first) + 1 } else { -2 }))
            }
            "insertafter" | "insertbefore" => {
                let [added] = arranged(given, ["newtext"])?;
                let added = text(&added, self.locale())?.unwrap_or_default();
                let at = if member == "insertafter" { end } else { start };
                let size = self.write(home, (at, at), &added)?;
                if extent.0.get().is_some() {
                    extent.0.set(Some((start, end + size)));
                }
                Ok(Thing::Text(home, Extent::new(at, at + size)).value())
            }
            "delete" => {
                nothing(given)?;
                self.write(home, (start, end), "")?;
                extent.0.set(Some((start, start)));
                Ok(Value::Empty)
            }
            "copy" | "cut" => {
                nothing(given)?;
                self.clip = Some(Clipping::Text(self.text_in(part)?));
                match member {
                    "cut" => self.of_text(part, "delete", &[]),
                    _ => Ok(Value::Empty),
                }
            }
            "paste" => {
                nothing(given)?;
                let Some(Clipping::Text(own)) = &self.clip else {
                    return Err(self.unsupported(Phrase::new(
                        "макрос ещё не скопировал текст. Общий буфер обмена ему недоступен",
                        "the macro has not copied any text yet. The system clipboard is not available to it",
                    )));
                };
                let own = own.clone();
                let size = self.write(home, (start, end), &own)?;
                Ok(Thing::Text(home, Extent::new(start, start + size)).value())
            }
            "select" => {
                nothing(given)?;
                let (place, span) = self.span(part)?;
                self.chosen = Selection {
                    slide: place.slide,
                    shape: Some(place.shape),
                    cell: place.cell,
                    text: Some(span),
                    ..Selection::default()
                };
                Ok(Value::Empty)
            }
            "find" => {
                let [what, after, case, word] =
                    arranged(given, ["findwhat", "after", "matchcase", "wholewords"])?;
                let what = needed(text(&what, self.locale())?)?;
                let found = self.found(part, &what, &after, (&case, &word))?;
                Ok(match found {
                    Some((from, to)) => Thing::Text(home, Extent::new(from, to)).value(),
                    None => Value::NOTHING,
                })
            }
            "replace" => {
                let [what, with, after, case, word] = arranged(
                    given,
                    [
                        "findwhat",
                        "replacewhat",
                        "after",
                        "matchcase",
                        "wholewords",
                    ],
                )?;
                let what = needed(text(&what, self.locale())?)?;
                let with = needed(text(&with, self.locale())?)?;
                let Some((from, to)) = self.found(part, &what, &after, (&case, &word))? else {
                    return Ok(Value::NOTHING);
                };
                let size = self.write(home, (from, to), &with)?;
                if extent.0.get().is_some() {
                    extent.0.set(Some((start, end + size - (to - from))));
                }
                Ok(Thing::Text(home, Extent::new(from, from + size)).value())
            }
            "changecase" => {
                let [kind] = arranged(given, ["type"])?;
                let kind = needed(whole(&kind)?)?;
                // Участки по отдельности: иначе пропало бы их оформление.
                let whole = recased(&self.text_in(part)?, kind).ok_or(Fault::ARGUMENT)?;
                let whole: Vec<char> = whole.chars().collect();
                if whole.len() != end - start {
                    return Err(self.unsupported(Phrase::new(
                        "в тексте есть буква, у которой другой регистр длиннее",
                        "the text has a letter that becomes longer in another case",
                    )));
                }
                let runs = match home {
                    Home::Place(_) => self.runs(part)?,
                    Home::Notes(_) => vec![(start, end)],
                };
                for (from, to) in runs {
                    let own: String = whole[from - start..to - start].iter().collect();
                    self.write(home, (from, to), &own)?;
                }
                Ok(Value::Empty)
            }
            "trimtext" => {
                nothing(given)?;
                let own: Vec<char> = self.text_in(part)?.chars().collect();
                let is_blank = |own: &&char| own.is_whitespace();
                let left = own.iter().take_while(is_blank).count();
                let right = own.iter().rev().take_while(is_blank).count();
                let to = (end - right).max(start + left.min(end - start));
                Ok(Thing::Text(home, Extent::new(start + left, to)).value())
            }
            "actionsettings" => {
                let own = Clicked::Text(home, extent.clone());
                match given.is_empty() {
                    true => Ok(Thing::Actions(own).value()),
                    false => self.of_actions(&own, "item", given),
                }
            }
            "boundleft" | "boundtop" | "boundwidth" | "boundheight" | "lines" => {
                Err(self.no_layout())
            }
            "parent" => Ok(Thing::TextFrame(home, false).value()),
            "addperiods" | "removeperiods" | "insertslidenumber" | "insertdatetime"
            | "insertsymbol" | "pastespecial" => Err(self.unsupported(Phrase::new(
                "поля и знаки макрос не вставляет",
                "a macro does not insert fields and symbols",
            ))),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Найденное место в номерах знаков всего текста.
    fn found(
        &self,
        part: Part<'_>,
        what: &str,
        after: &Value,
        (case, word): (&Value, &Value),
    ) -> Result<Option<(usize, usize)>, Fault> {
        let (start, _) = self.bounds(part)?;
        let own: Vec<char> = self.text_in(part)?.chars().collect();
        let what: Vec<char> = what.chars().collect();
        let after = whole(after)?.unwrap_or(0);
        let after = usize::try_from(after).map_err(|_| Fault::ARGUMENT)?;
        let case = truth(case, self.locale())?.unwrap_or(false);
        let word = truth(word, self.locale())?.unwrap_or(false);
        let found = search(&own, &what, after, case, word);
        Ok(found.map(|at| (start + at, start + at + what.len())))
    }

    pub(super) fn set_text(
        &mut self,
        part: Part<'_>,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let (home, extent) = part;
        match member {
            "" | "text" => {
                let own = self.text_of(value)?;
                let (start, end) = self.bounds(part)?;
                let size = self.write(home, (start, end), &own)?;
                if extent.0.get().is_some() {
                    extent.0.set(Some((start, start + size)));
                }
                Ok(())
            }
            "indentlevel" => {
                let level = match value.whole()? {
                    own @ 1..=9 => (own - 1) as u8,
                    _ => return Err(Fault::ARGUMENT),
                };
                self.reshape(part, |line| line.level = level)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Заливка букв: у `TextRange2.Font` цвет задают через неё.
    pub(super) fn letters((home, extent): Part<'_>) -> Value {
        Thing::Fill(Painted::Text(home, extent.clone())).value()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(text: &str, unit: Unit) -> Vec<String> {
        let own: Vec<char> = text.chars().collect();
        let all = pieces(&own, unit).into_iter();
        all.map(|(from, to)| own[from..to].iter().collect())
            .collect()
    }

    #[test]
    fn pieces_take_their_separators() {
        assert_eq!(
            cut("Раз два,\rтри", Unit::Word),
            ["Раз ", "два", ",", "\r", "три"]
        );
        assert_eq!(
            cut("Да. Нет!\rЕщё", Unit::Sentence),
            ["Да. ", "Нет!", "\r", "Ещё"]
        );
        assert_eq!(cut("a\r\rb", Unit::Paragraph), ["a\r", "\r", "b"]);
    }

    #[test]
    fn search_respects_case_and_words() {
        let own: Vec<char> = "Котик и кот".chars().collect();
        let what: Vec<char> = "кот".chars().collect();
        assert_eq!(search(&own, &what, 0, false, false), Some(0));
        assert_eq!(search(&own, &what, 0, true, false), Some(8));
        assert_eq!(search(&own, &what, 0, false, true), Some(8));
        assert_eq!(search(&own, &what, 9, false, false), None);
    }

    #[test]
    fn case_changes_keep_the_length() {
        assert_eq!(recased("дА. нЕт", 1).as_deref(), Some("Да. Нет"));
        assert_eq!(recased("два слова", 4).as_deref(), Some("Два Слова"));
        assert_eq!(recased("Аб", 5).as_deref(), Some("аБ"));
        assert_eq!(recased("Аб", 9), None);
    }
}
