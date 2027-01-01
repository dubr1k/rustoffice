//! Правки презентации Keynote.

mod check;
mod position;
mod support;

use ro_i18n::Phrase;
use ro_slides::{LINE_BREAK, Presentation, Shape, Slide, Table, TextParagraph};

use super::{Edits, Kept, flow, typed};
use crate::file::File;
use crate::keynote::{self, Holder, Places};
use crate::lost::Lost;
use crate::table::{Cells, Table as Source};
use crate::text::story;
use crate::{IworkError, ids};

/// Группа в группе глубже бывает только у повреждённого файла.
const MAX_DEPTH: usize = 16;

/// Абзацы без номеров слайдов: их вычисляет программа.
fn lines(own: &[TextParagraph]) -> Vec<String> {
    let mut output: Vec<String> = own
        .iter()
        .map(|own| {
            let runs = own.runs.iter().filter(|own| !own.locked && !own.is_number);
            let text: String = runs.map(|own| own.text.as_str()).collect();
            text.replace(LINE_BREAK, "\n")
        })
        .collect();
    if output.is_empty() {
        output.push(String::new());
    }
    output
}

/// `before` и `after` — заново открытый исходник и нынешняя презентация. Номера
/// слайдов и фигур у них общие.
pub fn write(
    file: &File,
    before: &Presentation,
    after: &Presentation,
) -> Result<(Vec<u8>, Vec<Phrase>), IworkError> {
    let (own, _, places) = keynote::read(file)?;
    if own.slides.len() != before.slides.len() || before.slides.len() != after.slides.len() {
        return Err(IworkError::Structure);
    }
    let mut edits = Edits::new(file);
    support::deck(before, after)?;
    if before.show_options.loops != after.show_options.loops {
        let id = file
            .get(Some(1), &[ids::DOCUMENT])
            .and_then(|own| own.reference(2))
            .ok_or(IworkError::Unverified)?;
        edits.flag(id, ids::SHOW, 8, after.show_options.loops)?;
    }
    let mut writer = Writer {
        edits: &mut edits,
        places: &places,
        slide: 0,
    };
    for (index, (old, new)) in before.slides.iter().zip(&after.slides).enumerate() {
        let source = &own.slides[index];
        if source.id != old.id || old.id != new.id || old.source != new.source {
            return Err(IworkError::Structure);
        }
        support::slide(old, new)?;
        writer.slide = index;
        writer.shapes(&source.shapes, &old.shapes, &new.shapes, 0)?;
        writer.notes(old, new);
        if old != new {
            writer.node(old.hidden, new.hidden)?;
        }
    }
    edits.checked(|file| check::saved(file, &own, before, after))
}

struct Writer<'e, 'a> {
    edits: &'e mut Edits<'a>,
    places: &'e Places,
    slide: usize,
}

impl Writer<'_, '_> {
    fn shapes(
        &mut self,
        source: &[Shape],
        before: &[Shape],
        after: &[Shape],
        depth: usize,
    ) -> Result<(), IworkError> {
        if depth > MAX_DEPTH || source.len() != before.len() || before.len() != after.len() {
            return Err(IworkError::Structure);
        }
        for ((source, old), new) in source.iter().zip(before).zip(after) {
            if source.id != old.id
                || old.id != new.id
                || old.source != new.source
                || old.kind != new.kind
                || old.table.is_some() != new.table.is_some()
            {
                return Err(IworkError::Structure);
            }
            support::shape(old, new)?;
            match (&source.group, &old.group, &new.group) {
                (Some(source), Some(old), Some(new)) => {
                    if old.space != new.space {
                        return Err(IworkError::UnsupportedEdit);
                    }
                    self.shapes(&source.shapes, &old.shapes, &new.shapes, depth + 1)?
                }
                (None, None, None) => {}
                _ => return Err(IworkError::Structure),
            }
            let place = self.places.shapes.get(&(self.slide, old.id)).copied();
            if old.frame != new.frame {
                let shape = match place {
                    Some(Holder::Story { shape, .. } | Holder::Table(shape)) => shape,
                    None => return Err(IworkError::UnsupportedEdit),
                };
                let mut expected = old.frame;
                expected.x = new.frame.x;
                expected.y = new.frame.y;
                if new.frame != expected
                    || old.frame.x != source.frame.x
                    || old.frame.y != source.frame.y
                {
                    return Err(IworkError::UnsupportedEdit);
                }
                position::translate(self.edits, shape, old.frame, new.frame)?;
            }
            if let (Some(own), Some(new)) = (&old.table, &new.table) {
                if own != new {
                    let Some(Holder::Table(id)) = place else {
                        return Err(IworkError::UnsupportedEdit);
                    };
                    self.table(id, own, new)?;
                }
                continue;
            }
            let text = match (&old.text, &new.text) {
                (Some(old), Some(new)) => support::text(old, new)?,
                (None, None) => None,
                _ => return Err(IworkError::UnsupportedEdit),
            };
            let Some(support::UpdatedText { old, new }) = text else {
                continue;
            };
            let Some(Holder::Story { storage, .. }) = place else {
                return Err(IworkError::UnsupportedEdit);
            };
            let source = self
                .edits
                .message(storage, &ids::STORAGES)
                .map(story::lines);
            if source.as_ref() != Some(&old) {
                return Err(IworkError::UnsupportedEdit);
            }
            self.edits.story(storage, &flow::lines(&old, &new));
        }
        Ok(())
    }

    fn table(&mut self, id: u64, before: &Table, after: &Table) -> Result<(), IworkError> {
        let size = |own: &Table| (own.rows.len(), own.widths.len());
        if size(before) != size(after) {
            return Err(IworkError::Structure);
        }
        if before.widths != after.widths
            || before.style != after.style
            || before.parts != after.parts
        {
            return Err(IworkError::UnsupportedEdit);
        }
        let Some(own) = Source::read(self.edits.file, id, &mut Lost::default()) else {
            return Err(IworkError::UnsupportedEdit);
        };
        let (rows, columns) = own.shown_bands(keynote::MAX_ROWS, keynote::MAX_COLUMNS);
        if (rows.len(), columns.len()) != size(before) {
            return Err(IworkError::Structure);
        }
        let mut cells = Cells::new();
        for (row, (old, new)) in rows.iter().zip(before.rows.iter().zip(&after.rows)) {
            if old.source != new.source
                || old.cells.len() != columns.len()
                || new.cells.len() != columns.len()
            {
                return Err(IworkError::Structure);
            }
            if old.height != new.height {
                return Err(IworkError::UnsupportedEdit);
            }
            for (column, (old, new)) in columns.iter().zip(old.cells.iter().zip(&new.cells)) {
                if old.source != new.source
                    || old.span != new.span
                    || old.is_covered != new.is_covered
                {
                    return Err(IworkError::Structure);
                }
                if old.fill != new.fill
                    || old.borders != new.borders
                    || old.anchor != new.anchor
                    || old.insets != new.insets
                {
                    return Err(IworkError::UnsupportedEdit);
                }
                let Some(text) = support::text(&old.text, &new.text)? else {
                    continue;
                };
                let new = text.new.join("\n");
                if text.old.join("\n") == new {
                    return Err(IworkError::UnsupportedEdit);
                }
                // Значение объединения лежит в его первой ячейке.
                let area = own.area(*row, *column);
                let at = (area.rows.0, area.columns.0);
                if old.is_covered || cells.contains_key(&at) {
                    return Err(IworkError::CellRange);
                }
                let entry = own.cells.get(&at).copied().unwrap_or_default();
                if entry.formula.is_some() {
                    self.edits.keep(Kept::Formula);
                }
                cells.insert(at, (typed::value(&new, entry.content), false));
            }
        }
        if !cells.is_empty() {
            self.edits.table(id, cells);
        }
        Ok(())
    }

    fn notes(&mut self, before: &Slide, after: &Slide) {
        if before.notes == after.notes {
            return;
        }
        let id = self.places.notes.get(self.slide).copied().flatten();
        let own = id.and_then(|id| self.edits.message(id, &ids::STORAGES));
        let Some((id, own)) = id.zip(own.map(story::lines)) else {
            self.edits.keep(Kept::Text);
            return;
        };
        // Перенос строки в заметке не отличить от нового абзаца.
        let is_plain = own.iter().all(|own| !own.contains('\n'));
        if !is_plain || own.join("\n").trim_end() != before.notes {
            self.edits.keep(Kept::Text);
            return;
        }
        let new: Vec<String> = after.notes.split('\n').map(str::to_owned).collect();
        self.edits.story(id, &flow::lines(&own, &new));
    }

    /// Отмечает скрытый слайд и устаревшую миниатюру.
    fn node(&mut self, before: bool, after: bool) -> Result<(), IworkError> {
        let id = self
            .places
            .nodes
            .get(self.slide)
            .copied()
            .ok_or(IworkError::Unverified)?;
        if before != after {
            self.edits.flag(id, ids::SLIDE_NODE, 4, after)?;
        }
        self.edits.flag(id, ids::SLIDE_NODE, 14, true)
    }
}
