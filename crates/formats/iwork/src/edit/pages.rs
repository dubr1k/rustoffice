//! Правки документа Pages.

use std::collections::BTreeMap;

use ro_i18n::Phrase;
use ro_manuscript::{Bands, Block, Break, Manuscript, Paragraph, Piece, Table};

use super::{Edits, Kept, Spot, flow, typed};
use crate::file::File;
use crate::lost::Lost;
use crate::table::{Cells, Table as Source};
use crate::text::story::Changes;
use crate::{IworkError, pages};

/// Вложенность, до которой сравниваются таблицы в ячейках.
const MAX_DEPTH: usize = 8;

/// Текст, который можно править: без номеров страниц и удалённого рецензентом.
fn plain(own: &Paragraph) -> String {
    fn walk(pieces: &[Piece], output: &mut String) {
        for piece in pieces {
            match piece {
                Piece::Text(own, look) if !look.is_deleted() => output.push_str(own),
                Piece::Break(Break::Line) => output.push('\n'),
                Piece::Link(_, inner) => walk(inner, output),
                Piece::Field(code, inner) => {
                    let name = code.split_whitespace().next().unwrap_or_default();
                    if !["PAGE", "NUMPAGES"].contains(&name.to_uppercase().as_str()) {
                        walk(inner, output);
                    }
                }
                _ => {}
            }
        }
    }
    let mut output = String::new();
    walk(&own.pieces, &mut output);
    output
}

fn whole(blocks: &[Block]) -> String {
    let lines = blocks.iter().map(|own| match own {
        Block::Paragraph(own) => plain(own),
        Block::Table(_) => String::new(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// По чему сопоставляются блоки: таблица остаётся таблицей.
fn keys(blocks: &[Block]) -> Vec<Option<String>> {
    let own = blocks.iter().map(|own| match own {
        Block::Paragraph(own) => Some(plain(own)),
        Block::Table(_) => None,
    });
    own.collect()
}

/// Пары блоков одного вида. Абзац и таблица на одном месте — разные блоки.
fn pairs(old: &[Block], new: &[Block]) -> Vec<flow::Pair> {
    let is_table = |own: &Block| matches!(own, Block::Table(_));
    let mut output = Vec::new();
    for pair in flow::pairs(&keys(old), &keys(new)) {
        match pair {
            (Some(a), Some(b)) if is_table(&old[a]) != is_table(&new[b]) => {
                output.extend([(Some(a), None), (None, Some(b))]);
            }
            own => output.push(own),
        }
    }
    output
}

/// Переносит места абзацев на документ, прошедший через DOCX.
fn mark(from: &[Block], to: &mut [Block], depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    for pair in pairs(from, to) {
        let (Some(old), Some(new)) = pair else {
            continue;
        };
        match (&from[old], &mut to[new]) {
            (Block::Paragraph(from), Block::Paragraph(to)) => to.origin = from.origin,
            (Block::Table(from), Block::Table(to)) if is_alike(from, to) => {
                let to = to.rows.iter_mut().flat_map(|own| &mut own.cells);
                let from = from.rows.iter().flat_map(|own| &own.cells);
                for (from, to) in from.zip(to) {
                    mark(&from.blocks, &mut to.blocks, depth + 1);
                }
            }
            _ => {}
        }
    }
}

/// Одинаково ли таблицы разбиты на ячейки.
fn is_alike(one: &Table, other: &Table) -> bool {
    one.rows.len() == other.rows.len()
        && one.rows.iter().zip(&other.rows).all(|(a, b)| {
            let span = |cell: &ro_manuscript::Cell| (cell.columns.max(1), cell.merge);
            a.cells.iter().map(span).eq(b.cells.iter().map(span))
        })
}

struct Reader<'e, 'a> {
    edits: &'e mut Edits<'a>,
    spots: Vec<Spot>,
    stories: BTreeMap<u64, Changes>,
    cells: BTreeMap<u64, Cells>,
}

/// `before` и `after` — исходный и нынешний документ, записанные в DOCX и
/// прочитанные одинаково: так видны только правки человека.
pub fn write(
    file: &File,
    mut before: Manuscript,
    after: &Manuscript,
) -> Result<(Vec<u8>, Vec<Phrase>), IworkError> {
    let (own, _, spots) = pages::read(file)?;
    mark(&own.blocks, &mut before.blocks, 0);
    for (from, to) in own.notes.iter().zip(&mut before.notes) {
        mark(&from.blocks, &mut to.blocks, 0);
    }
    for (from, to) in own.sections.iter().zip(&mut before.sections) {
        for (from, to) in [
            (&from.headers, &mut to.headers),
            (&from.footers, &mut to.footers),
        ] {
            for (from, to) in
                bands(from)
                    .into_iter()
                    .zip([&mut to.every, &mut to.first, &mut to.even])
            {
                if let (Some(from), Some(to)) = (from, to) {
                    mark(from, to, 0);
                }
            }
        }
    }
    let mut edits = Edits::new(file);
    let mut reader = Reader {
        edits: &mut edits,
        spots,
        stories: BTreeMap::new(),
        cells: BTreeMap::new(),
    };
    reader.blocks(&before.blocks, &after.blocks, 0);
    reader.notes(&before, after);
    reader.sections(&before, after);
    let (stories, cells) = (reader.stories, reader.cells);
    for (id, changes) in stories {
        edits.story(id, &changes);
    }
    for (id, cells) in cells {
        edits.table(id, cells);
    }
    edits.checked(|_| true)
}

fn bands(own: &Bands) -> [Option<&Vec<Block>>; 3] {
    [own.every.as_ref(), own.first.as_ref(), own.even.as_ref()]
}

impl Reader<'_, '_> {
    fn spot(&self, own: &Paragraph) -> Option<Spot> {
        self.spots.get(own.origin? as usize).copied()
    }

    fn blocks(&mut self, before: &[Block], after: &[Block], depth: usize) {
        if depth > MAX_DEPTH {
            if before != after {
                self.edits.keep(Kept::Order);
            }
            return;
        }
        // Абзац, после которого встанут новые.
        let mut last: Option<(u64, usize)> = None;
        let mut head: Vec<String> = Vec::new();
        for pair in pairs(before, after) {
            let old = pair.0.map(|own| &before[own]);
            let new = pair.1.map(|own| &after[own]);
            match (old, new) {
                (Some(Block::Paragraph(old)), new) => {
                    let new = match new {
                        Some(Block::Paragraph(own)) => Some(plain(own)),
                        _ => None,
                    };
                    let known = plain(old);
                    let Some(Spot::Line(id, line)) = self.spot(old) else {
                        if new.unwrap_or_default() != known {
                            self.edits.keep(Kept::Text);
                        }
                        continue;
                    };
                    let story = self.stories.entry(id).or_default();
                    for text in head.drain(..) {
                        story.added.push((line.checked_sub(1), text));
                    }
                    let Some(new) = new else {
                        story.removed.insert(line);
                        continue;
                    };
                    if new != known {
                        story.texts.insert(line, (known, new));
                    }
                    last = Some((id, line));
                }
                (Some(Block::Table(old)), Some(Block::Table(new))) => self.table(old, new, depth),
                (None, Some(Block::Paragraph(own))) => match last {
                    Some((id, line)) => {
                        let story = self.stories.entry(id).or_default();
                        story.added.push((Some(line), plain(own)));
                    }
                    None => head.push(plain(own)),
                },
                _ => self.edits.keep(Kept::Order),
            }
        }
        if !head.is_empty() {
            self.edits.keep(Kept::Text);
        }
    }

    fn table(&mut self, before: &Table, after: &Table, depth: usize) {
        if !is_alike(before, after) {
            self.edits.keep(Kept::Order);
            return;
        }
        let before = before.rows.iter().flat_map(|own| &own.cells);
        let after = after.rows.iter().flat_map(|own| &own.cells);
        for (before, after) in before.zip(after) {
            let first = before.blocks.iter().find_map(|own| match own {
                Block::Paragraph(own) => self.spot(own),
                Block::Table(_) => None,
            });
            let Some(Spot::Cell(id, row, column)) = first else {
                self.blocks(&before.blocks, &after.blocks, depth + 1);
                continue;
            };
            let text = whole(&after.blocks);
            if text == whole(&before.blocks) {
                continue;
            }
            let own = Source::read(self.edits.file, id, &mut Lost::default());
            let entry = own.and_then(|own| own.cells.get(&(row, column)).copied());
            let entry = entry.unwrap_or_default();
            if entry.formula.is_some() {
                self.edits.keep(Kept::Formula);
            }
            let value = typed::value(&text, entry.content);
            let cells = self.cells.entry(id).or_default();
            cells.insert((row, column), (value, false));
        }
    }

    /// Сноски идут в порядке ссылок, поэтому новая сдвигает остальные.
    fn notes(&mut self, before: &Manuscript, after: &Manuscript) {
        let texts = |own: &Manuscript| -> Vec<String> {
            own.notes.iter().map(|own| whole(&own.blocks)).collect()
        };
        for (old, new) in flow::pairs(&texts(before), &texts(after)) {
            match (old, new) {
                (Some(old), Some(new)) => {
                    let (old, new) = (&before.notes[old], &after.notes[new]);
                    self.blocks(&old.blocks, &new.blocks, 0);
                }
                // Сноска удалённого абзаца уходит вместе с ним.
                (Some(_), None) => {}
                _ => self.edits.keep(Kept::Order),
            }
        }
    }

    fn sections(&mut self, before: &Manuscript, after: &Manuscript) {
        if before.sections.len() != after.sections.len() {
            self.edits.keep(Kept::Order);
        }
        for (before, after) in before.sections.iter().zip(&after.sections) {
            for (before, after) in [
                (&before.headers, &after.headers),
                (&before.footers, &after.footers),
            ] {
                for (before, after) in bands(before).into_iter().zip(bands(after)) {
                    match (before, after) {
                        (Some(before), Some(after)) => self.blocks(before, after, 0),
                        (None, None) => {}
                        _ => self.edits.keep(Kept::Text),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_manuscript::{Cell, Merge, Row};

    #[test]
    fn same_number_of_cells_does_not_guarantee_same_merge_boundaries() {
        let table = |columns: [usize; 2], merge| Table {
            rows: vec![Row {
                cells: columns
                    .map(|columns| Cell {
                        columns,
                        merge,
                        ..Default::default()
                    })
                    .to_vec(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let old = table([1, 2], Merge::None);
        assert!(is_alike(&old, &old));
        assert!(!is_alike(&old, &table([2, 1], Merge::None)));
        assert!(!is_alike(&old, &table([1, 2], Merge::Start)));
    }
}
