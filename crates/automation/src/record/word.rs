//! Действия в тексте: код двигает выделение и печатает, как это делает
//! пользователь.

mod format;
mod typing;

use ro_session::{Played, Tape};
use ro_writer::{Document, Operation, Paragraph, Selection};

use super::script::{Script, difference, number};
use crate::word::linear;
use format::{Region, Restyled};

type Step<'a> = Played<'a, Document>;

/// Пишет код и помнит, где в макросе стоит выделение.
struct Scribe {
    script: Script,
    /// Начало и конец номерами знаков. `None` — место неизвестно.
    at: Option<(usize, usize)>,
}

/// Концы выделения по порядку.
fn ends(document: &Document, selection: &Selection) -> (usize, usize) {
    let anchor = linear(document, selection.anchor);
    let head = linear(document, selection.head);
    (anchor.min(head), anchor.max(head))
}

/// Весь текст так, как его считает Word: конец абзаца — тоже знак.
fn text_of(document: &Document) -> Vec<char> {
    let mut output = Vec::new();
    for (at, own) in document.paragraphs().iter().enumerate() {
        if at > 0 {
            output.push('\r');
        }
        output.extend(own.text().chars());
    }
    output
}

/// `None` — историю не удалось отмотать к началу.
pub(super) fn record(mut tape: Tape<Document>, start: Selection) -> Option<Script> {
    if !tape.rewind() {
        return None;
    }
    let mut scribe = Scribe {
        script: Script::default(),
        at: None,
    };
    let mut is_first = true;
    while let Some(step) = tape.play() {
        // Запись начинается там, где стоял курсор.
        if std::mem::take(&mut is_first) && step.was.open_band().is_none() {
            scribe.at = Some(ends(&step.was, &start));
        }
        let size = scribe.script.size();
        if scribe.step(&step).is_none() {
            scribe.script.settle(size, step.label);
            scribe.at = None;
        }
    }
    Some(scribe.script)
}

/// Что за правка: от этого зависит, как её разбирать.
#[derive(Default)]
struct Kinds {
    /// Абзацы, в которых заменяли текст.
    replaced: Vec<ro_writer::ParagraphId>,
    is_split: bool,
    is_text: bool,
    is_look: bool,
}

impl Kinds {
    fn of(operations: &[Operation]) -> Option<Self> {
        let mut own = Self::default();
        for operation in operations {
            match operation {
                Operation::Replace { paragraph, .. } | Operation::Split { paragraph, .. } => {
                    own.is_text = true;
                    if !own.replaced.contains(paragraph) {
                        own.replaced.push(*paragraph);
                    }
                }
                Operation::Insert { .. } | Operation::Remove { .. } => {
                    own.is_text = true;
                    own.is_split = true;
                }
                Operation::SetStyle { .. }
                | Operation::SetPageRule { .. }
                | Operation::SetAlignment { .. }
                | Operation::SetList { .. }
                | Operation::PutList(..)
                | Operation::ParagraphLayout(..) => own.is_look = true,
                Operation::SetMacros(_) => {}
                _ => return None,
            }
        }
        Some(own)
    }
}

impl Scribe {
    /// `None` — шаг целиком кодом не выразить.
    fn step(&mut self, step: &Step<'_>) -> Option<()> {
        // В колонтитуле свой счёт знаков, а объектная модель его не открывает.
        if step.was.open_band().is_some() || step.now.open_band().is_some() {
            return None;
        }
        match step.operations {
            [Operation::TrackChanges(own)] => {
                let own = super::script::truth(*own);
                self.script
                    .code(format!("ActiveDocument.TrackRevisions = {own}"));
                return Some(());
            }
            [.., Operation::InsertTable(content)] | [Operation::InsertTable(content), ..] => {
                return self.table(step, content);
            }
            _ => {}
        }
        let kinds = Kinds::of(step.operations)?;
        if !kinds.is_text && !kinds.is_look {
            return Some(());
        }
        let mut typed = None;
        let (start, end) = ends(&step.was, step.before);
        self.select(start, end);
        if kinds.is_text {
            let (old, new) = (text_of(&step.was), text_of(step.now));
            let caret = ends(step.now, step.after).1;
            if let Some((start, gone, range)) = difference(&old, &new, caret) {
                // Замена во многих местах сразу — не набор на месте выделения.
                if kinds.replaced.len() > 1 && !kinds.is_split {
                    return None;
                }
                let text = &new[range];
                self.replace(step, start, gone, text)?;
                typed = Some(start..start + text.len());
            }
        }
        self.restyle(step, typed)
    }

    fn table(&mut self, step: &Step<'_>, content: &ro_writer::TableContent) -> Option<()> {
        let is_plain = |own: &Paragraph| own.text().is_empty();
        if !content.paragraphs.iter().all(is_plain) {
            return None;
        }
        let rows = content.paragraphs.iter().filter_map(|own| match own.place {
            ro_writer::Place::Cell { row, .. } => Some(row + 1),
            ro_writer::Place::Body => None,
        });
        let (rows, columns) = (rows.max()?, content.table.widths.len());
        let (start, end) = ends(&step.was, step.before);
        self.select(start, end);
        self.script.code(format!(
            "ActiveDocument.Tables.Add Range:=Selection.Range, NumRows:={rows}, NumColumns:={columns}"
        ));
        // Куда программа поставит курсор, код не проверяет.
        self.at = None;
        Some(())
    }

    /// Ставит выделение от знака `start` до знака `end`.
    fn select(&mut self, start: usize, end: usize) {
        let Some((from, to)) = self.at.replace((start, end)) else {
            self.script
                .code(format!("Selection.SetRange Start:={start}, End:={end}"));
            return;
        };
        if (from, to) == (start, end) {
            return;
        }
        let mut step = |side: &str, count: usize| {
            if count > 0 {
                self.script.code(format!(
                    "Selection.Move{side} Unit:=wdCharacter, Count:={count}"
                ));
            }
        };
        if from == to {
            step("Right", start.saturating_sub(from));
            step("Left", from.saturating_sub(start));
        } else if start >= to {
            // Первый шаг только снимает выделение.
            step("Right", start - to + 1);
        } else if start <= from {
            step("Left", from - start + 1);
        } else {
            step("Left", 1);
            step("Right", start - from);
        }
        if end > start {
            self.script.code(format!(
                "Selection.MoveRight Unit:=wdCharacter, Count:={}, Extend:=wdExtend",
                end - start
            ));
        }
    }

    /// Оформление, которое изменилось у прежнего текста и новых абзацев.
    fn restyle(&mut self, step: &Step<'_>, typed: Option<std::ops::Range<usize>>) -> Option<()> {
        let Restyled { letters, lines } = Restyled::between(step, typed)?;
        for (regions, target) in [(letters, "Selection.Font"), (lines, "")] {
            let same = regions.first().map(|own| own.lines.clone());
            // Правка касалась всего выделения, даже если часть уже была такой.
            let chosen = self.at.filter(|(start, end)| {
                let inside = |own: &Region| *start <= own.start && own.end <= *end;
                regions.iter().all(inside)
                    && regions.iter().all(|own| Some(&own.lines) == same.as_ref())
            });
            if let (Some(_), Some(own)) = (chosen, same) {
                self.write(target, &own);
                continue;
            }
            for own in regions {
                // Свойства абзаца меняет и выделение внутри него.
                let is_near =
                    target.is_empty() && self.at.is_some_and(|at| own.touches(step.now, at));
                if !is_near {
                    self.select(own.start, own.end);
                }
                self.write(target, &own.lines);
            }
        }
        Some(())
    }

    fn write(&mut self, target: &str, lines: &[String]) {
        if !target.is_empty() {
            return self.script.with(target, lines);
        }
        // Строки абзаца сами называют объект, а `ParagraphFormat` — один блок.
        let (format, own): (Vec<_>, Vec<_>) =
            lines.iter().cloned().partition(|own| own.starts_with('.'));
        for line in own {
            self.script.code(line);
        }
        self.script.with("Selection.ParagraphFormat", &format);
    }
}

/// Двадцатые доли пункта числом для кода.
fn twips(own: i32) -> String {
    number(f64::from(own) / 20.0)
}
