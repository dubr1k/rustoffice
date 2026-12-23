//! Правка текста. Диапазоны макроса сдвигаются вместе со своим текстом.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ro_basic::Fault;
use ro_commands::Edit;
use ro_i18n::Phrase;
use ro_writer::{
    Document, EditError, OBJECT, Operation, ParagraphId, Place as Home, Position, Selection,
    TextFormat, WriterTransaction,
};

use super::Word;
use super::place::{after, following};
use super::thing::{Grid, Place, Span, Spot};

const BREAK: Phrase = Phrase::new(
    "знак разрыва страницы внутри текста не вставляется. Используйте InsertBreak",
    "a page break character cannot be put into text. Use InsertBreak",
);

/// Что станет с концом диапазона после правки.
#[derive(Clone, Copy)]
enum Fate {
    Same,
    /// Место удаляется, остаётся его начало.
    Lost,
    /// Место за правкой: расстояние до конца абзаца не меняется.
    Tail(usize),
}

pub(super) fn selection(span: Span) -> Selection {
    Selection {
        anchor: span.start,
        head: span.end,
    }
}

/// Текст VBA без знаков, которых нет в документе. Абзацы разделяет `\r`,
/// строки внутри абзаца — `\u{b}`.
fn cleaned(text: &str) -> String {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    let is_known =
        |own: &char| *own != OBJECT && (!own.is_control() || matches!(own, '\t' | '\r' | '\u{b}'));
    text.chars().filter(is_known).collect()
}

impl Word {
    /// Новый диапазон макроса.
    pub(super) fn keep(&mut self, span: Span) -> Place {
        // Забытые диапазоны убираются, когда их становится много.
        if self.spots.len() >= self.sweep {
            self.spots.retain(|own| own.strong_count() > 0);
            self.sweep = (self.spots.len() * 2).max(1_000);
        }
        let own = Rc::new(Spot {
            span: Cell::new(span),
            search: RefCell::default(),
        });
        self.spots.push(Rc::downgrade(&own));
        Place(own)
    }

    pub(super) fn grid(&mut self, table: usize) -> Grid {
        self.grids.retain(|own| own.strong_count() > 0);
        let own = Rc::new(Cell::new(Some(table)));
        self.grids.push(Rc::downgrade(&own));
        Grid(own)
    }

    /// Правка редактора, для которой нет адресной операции.
    pub(super) fn commit(
        &mut self,
        edit: Result<WriterTransaction, EditError>,
    ) -> Result<(), Fault> {
        let edit = edit.map_err(|error| self.wrong(&error))?;
        let done = self.draft.commit(edit);
        done.map_err(|error| crate::suite::refused(&error, self.language))
    }

    pub(super) fn wrong(&self, error: &EditError) -> Fault {
        let error = ro_commands::CommandError::invalid(error);
        crate::suite::refused(&error, self.language)
    }

    /// Правка, после которой абзацы и таблицы могли исчезнуть.
    pub(super) fn upset(
        &mut self,
        work: impl FnOnce(&mut Self) -> Result<(), Fault>,
    ) -> Result<(), Fault> {
        let table = |home: Home| match home {
            Home::Cell { table, .. } => Some(table as usize),
            Home::Body => None,
        };
        let known = self.model().paragraphs().iter();
        let known: Vec<(ParagraphId, Option<usize>)> =
            known.map(|own| (own.id, table(own.place))).collect();
        let done = work(self);
        let model = self.model();
        let is_alive = |id: ParagraphId| model.index_of(id).is_ok();
        let settled = |at: Position| {
            if is_alive(at.paragraph) {
                return model.clamp(at);
            }
            let gone = known.iter().skip_while(|(id, _)| *id != at.paragraph);
            let mut next = gone.map(|(id, _)| *id).filter(|id| is_alive(*id));
            match next.next() {
                Some(id) => Position::new(id, 0),
                None => super::place::end(model),
            }
        };
        for spot in self.spots.iter().filter_map(std::rc::Weak::upgrade) {
            let span = spot.span.get();
            spot.span.set(Span {
                start: settled(span.start),
                end: settled(span.end),
                mark: span.mark && is_alive(span.end.paragraph),
            });
        }
        for grid in self.grids.iter().filter_map(std::rc::Weak::upgrade) {
            let own = grid.get().and_then(|number| {
                let mut own = known.iter().filter(|(_, table)| *table == Some(number));
                own.find_map(|(id, _)| table(model.paragraph(*id).ok()?.place))
            });
            grid.set(own);
        }
        done
    }

    /// Заменяет отрезок текстом и возвращает место нового текста.
    pub(super) fn write(&mut self, span: Span, text: &str) -> Result<Span, Fault> {
        if text.contains('\u{c}') {
            return Err(self.unsupported(BREAK));
        }
        let mut text = cleaned(text);
        let mut span = span;
        if span.mark {
            // Новый конец абзаца стоит там же, где прежний.
            if text.ends_with('\r') {
                text.pop();
                span.mark = false;
            } else {
                span.mark = following(self.model(), span.end).is_some();
            }
        }
        if span.mark && span.start.offset == 0 {
            // Абзацы удаляются целиком: следующий сохраняет своё оформление.
            let at = format!("{}:{}", span.start.paragraph, span.end.paragraph);
            let next = after(self.model(), span);
            self.upset(|own| own.edit(&Edit::Delete { at }))?;
            span = Span::caret(next);
        }
        let end = after(self.model(), span);
        let has_paragraphs = text.contains('\r');
        if span.start.paragraph == end.paragraph && !has_paragraphs {
            return self.put(span.start, end, &text.replace('\u{b}', "\n"), false);
        }
        // Строка внутри абзаца вставляется отдельно: в общей правке перевод
        // строки начинает абзац.
        let mut lines = text.split('\u{b}');
        let first = lines.next().unwrap_or_default().replace('\r', "\n");
        let mut whole = self.put(span.start, end, &first, true)?;
        for line in lines {
            whole.end = self.put(whole.end, whole.end, "\n", false)?.end;
            let line = line.replace('\r', "\n");
            whole.end = self.put(whole.end, whole.end, &line, true)?.end;
        }
        Ok(whole)
    }

    /// Одна правка модели. `breaks` — перевод строки начинает новый абзац.
    fn put(
        &mut self,
        start: Position,
        end: Position,
        text: &str,
        breaks: bool,
    ) -> Result<Span, Fault> {
        if text.is_empty() && start == end {
            return Ok(Span::caret(start));
        }
        let model = self.model();
        let chosen = Selection {
            anchor: start,
            head: end,
        };
        let edit = model.check_field_edges(start, end).and_then(|()| {
            let is_line = !breaks && text.contains('\n');
            let is_inside = start.paragraph == end.paragraph && !(breaks && text.contains('\n'));
            // Замена внутри абзаца сохраняет оформление первого знака.
            match is_inside && (start != end || is_line) {
                true if text.is_empty() => model.delete_selection(&chosen),
                true => model.replace_range(start.paragraph, start.offset..end.offset, text),
                false => model.insert_text(&chosen, text),
            }
        });
        let edit = edit.map_err(|error| self.wrong(&error))?;
        let caret = edit.selection.as_ref().map_or(start, |own| own.head);
        let tracks = model.tracks_changes;
        self.shift((start, end), breaks && text.contains('\n'), caret, edit)?;
        // Удалённый исправлением текст остаётся перед новым.
        let from = match tracks && caret.offset >= text.len() && !text.contains('\n') {
            true => Position::new(caret.paragraph, caret.offset - text.len()),
            false => start,
        };
        Ok(Span {
            start: self.model().clamp(from),
            end: self.model().clamp(caret),
            mark: false,
        })
    }

    /// Выполняет правку между двумя местами и сдвигает диапазоны за ней.
    fn shift(
        &mut self,
        (start, end): (Position, Position),
        is_split: bool,
        caret: Position,
        edit: WriterTransaction,
    ) -> Result<(), Fault> {
        let model = self.model();
        let key = |at: Position| (model.index_of(at.paragraph).unwrap_or(0), at.offset);
        let size = |model: &Document, id| model.paragraph(id).map_or(0, |own| own.len());
        let (from, to, old) = (key(start), key(end), size(model, end.paragraph));
        // Диапазон, который кончается у вставки, новый текст не захватывает.
        let fate = |at: Position, stays: bool| match key(at) {
            own if own.0 == to.0 && own >= to && !(stays && own == to) => {
                Fate::Tail(old.saturating_sub(at.offset))
            }
            own if own > from && own < to => Fate::Lost,
            _ => Fate::Same,
        };
        let is_insertion = start == end;
        let spots: Vec<Rc<Spot>> = self
            .spots
            .iter()
            .filter_map(std::rc::Weak::upgrade)
            .collect();
        let fates: Vec<(Fate, Fate)> = spots
            .iter()
            .map(|spot| {
                let span = spot.span.get();
                let is_caret = span.is_caret();
                (
                    fate(span.start, is_insertion && is_caret),
                    fate(span.end, is_insertion && !span.mark),
                )
            })
            .collect();
        self.commit(Ok(edit))?;
        let model = self.model();
        let tail = match (is_split, model.index_of(end.paragraph)) {
            (true, _) => caret.paragraph,
            (false, Ok(_)) => end.paragraph,
            (false, Err(_)) => start.paragraph,
        };
        let new = size(model, tail);
        let moved = |at: Position, fate: Fate| match fate {
            Fate::Same => at,
            Fate::Lost => start,
            Fate::Tail(left) => model.clamp(Position::new(tail, new.saturating_sub(left))),
        };
        for (spot, (start, end)) in spots.iter().zip(fates) {
            let span = spot.span.get();
            spot.span.set(Span {
                start: moved(span.start, start),
                end: moved(span.end, end),
                // Конец абзаца, попавший в удалённое, в диапазон не входит.
                mark: span.mark && !matches!(end, Fate::Lost),
            });
        }
        Ok(())
    }

    /// Меняет прямое оформление знаков отрезка.
    pub(super) fn restyle(
        &mut self,
        span: Span,
        change: impl Fn(&mut TextFormat),
    ) -> Result<(), Fault> {
        let mut operations = Vec::new();
        for (id, range) in self.stretches(span) {
            let Ok(own) = self.model().paragraph(id) else {
                continue;
            };
            let part = own.content.slice(range.clone());
            let part = part.map_err(|error| self.wrong(&error))?;
            operations.push(Operation::Replace {
                paragraph: id,
                range,
                with: part.restyle(&change),
            });
        }
        let label = Phrase::new("Оформление", "Formatting");
        self.commit(Ok(WriterTransaction::new(label, operations)))
    }

    /// Непустые отрезки абзацев.
    pub(super) fn stretches(&self, span: Span) -> Vec<(ParagraphId, std::ops::Range<usize>)> {
        let model = self.model();
        let range = super::place::touched(model, span);
        let last = range.end() - range.start();
        let own = model.paragraphs()[range].iter().enumerate();
        own.map(|(at, own)| {
            let from = if at == 0 { span.start.offset } else { 0 };
            let to = if at == last {
                span.end.offset
            } else {
                own.len()
            };
            (own.id, from..to)
        })
        .filter(|(_, range)| range.start < range.end)
        .collect()
    }

    /// Текст отрезка в записи Word.
    pub(super) fn text_of(&self, span: Span) -> String {
        let model = self.model();
        let range = super::place::touched(model, span);
        let (first, last) = (*range.start(), *range.end());
        let mut output = String::new();
        for (at, own) in model.paragraphs()[range].iter().enumerate() {
            let at = first + at;
            let from = if at == first { span.start.offset } else { 0 };
            let to = if at == last {
                span.end.offset
            } else {
                own.len()
            };
            let Ok(part) = own.content.slice(from..to.max(from)) else {
                continue;
            };
            let mut objects = part.objects().iter();
            for symbol in part.text().chars() {
                match symbol {
                    '\n' => output.push('\u{b}'),
                    OBJECT => output.push_str(&objects.next().map_or_else(String::new, shown)),
                    own => output.push(own),
                }
            }
            if at < last || span.mark {
                output.push('\r');
                let is_cell = own.place != Home::Body;
                if is_cell && following(model, Position::new(own.id, 0)).is_none() {
                    output.push('\u{7}');
                }
            }
        }
        output
    }
}

/// Знак, которым Word показывает объект в тексте.
fn shown(object: &ro_writer::InlineObject) -> String {
    use ro_writer::ObjectKind::{Endnote, Field, Footnote, Math, PageBreak};
    match object.kind {
        PageBreak => "\u{c}".to_owned(),
        Footnote | Endnote => "\u{2}".to_owned(),
        Field | Math => object.label.clone(),
        _ => "\u{1}".to_owned(),
    }
}
