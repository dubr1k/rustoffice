//! Правки презентации Keynote.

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
    if own.slides.len() != before.slides.len() {
        return Err(IworkError::Unverified);
    }
    let mut edits = Edits::new(file);
    let order = |own: &Presentation| own.slides.iter().map(|own| own.id).collect::<Vec<_>>();
    if order(before) != order(after) {
        edits.keep(Kept::Order);
    }
    let mut writer = Writer {
        edits: &mut edits,
        places: &places,
        slide: 0,
    };
    for (index, old) in before.slides.iter().enumerate() {
        let Some(new) = after.slides.iter().find(|own| own.id == old.id) else {
            continue;
        };
        writer.slide = index;
        writer.shapes(&old.shapes, &new.shapes, 0);
        writer.notes(old, new);
        if old != new {
            writer.node(new.hidden);
        }
    }
    edits.save()
}

struct Writer<'e, 'a> {
    edits: &'e mut Edits<'a>,
    places: &'e Places,
    slide: usize,
}

impl Writer<'_, '_> {
    fn shapes(&mut self, before: &[Shape], after: &[Shape], depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        let ids = |own: &[Shape]| own.iter().map(|own| own.id).collect::<Vec<_>>();
        if ids(before) != ids(after) {
            self.edits.keep(Kept::Order);
        }
        for old in before {
            let Some(new) = after.iter().find(|own| own.id == old.id) else {
                continue;
            };
            if let (Some(old), Some(new)) = (&old.group, &new.group) {
                self.shapes(&old.shapes, &new.shapes, depth + 1);
            }
            let place = self.places.shapes.get(&(self.slide, old.id)).copied();
            if let (Some(own), Some(new)) = (&old.table, &new.table) {
                match place {
                    Some(Holder::Table(id)) => self.table(id, own, new),
                    _ => self.edits.keep(Kept::Table),
                }
                continue;
            }
            let own = |own: &Shape| own.text.as_deref().map(lines);
            let (old, new) = (own(old).unwrap_or_default(), own(new).unwrap_or_default());
            if old == new {
                continue;
            }
            match place {
                Some(Holder::Story(id)) => self.edits.story(id, &flow::lines(&old, &new)),
                _ => self.edits.keep(Kept::Text),
            }
        }
    }

    fn table(&mut self, id: u64, before: &Table, after: &Table) {
        let size = |own: &Table| (own.rows.len(), own.widths.len());
        if size(before) != size(after) {
            self.edits.keep(Kept::Order);
            return;
        }
        let Some(own) = Source::read(self.edits.file, id, &mut Lost::default()) else {
            self.edits.keep(Kept::Table);
            return;
        };
        let (rows, columns) = own.shown_bands(keynote::MAX_ROWS, keynote::MAX_COLUMNS);
        let mut cells = Cells::new();
        for (row, (old, new)) in rows.iter().zip(before.rows.iter().zip(&after.rows)) {
            for (column, (old, new)) in columns.iter().zip(old.cells.iter().zip(&new.cells)) {
                let (old, new) = (lines(&old.text).join("\n"), lines(&new.text).join("\n"));
                if old == new {
                    continue;
                }
                // Значение объединения лежит в его первой ячейке.
                let area = own.area(*row, *column);
                let at = (area.rows.0, area.columns.0);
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
    fn node(&mut self, is_hidden: bool) {
        const HIDDEN: u64 = 4;
        const STALE: u64 = 14;
        let id = self.places.nodes.get(self.slide).copied();
        let own = id.and_then(|id| self.edits.message(id, &[ids::SLIDE_NODE]));
        let own =
            own.and_then(|own| own.with_numbers(&[(HIDDEN, u64::from(is_hidden)), (STALE, 1)]));
        if let Some((id, own)) = id.zip(own) {
            self.edits.put(id, own);
        }
    }
}
