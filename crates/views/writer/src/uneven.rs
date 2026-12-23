//! Раздел с колонками разной ширины. Текст измеряется заново при каждом
//! переходе в колонку, поэтому перенос строк зависит от разбиения и считается
//! вместе с ним.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use egui::Galley;
use egui::text::LayoutJob;
use ro_pages::{Block, Pages, Room, Sheet, Turn, paginate_flowing};

use crate::columns::{Opening, fits};
use crate::cuts::{Cut, compose, count, rows};
use crate::layout::{Flow, Owner, Placed, room};
use crate::paper::Paper;
use crate::shape::Shaper;
use crate::tabs::Fill;

/// Часть блока, свёрстанная под одну колонку.
#[derive(Clone)]
struct Segment {
    /// Первая строка внутри блока.
    row: usize,
    column: usize,
    symbols: Range<usize>,
    /// Сколько символов в каждой строке.
    counts: Vec<usize>,
}

/// Текст блока. `None` у таблиц, сносок и абзацев у рисунка: их строки
/// остаются такими, какими свёрстаны под первую колонку.
#[derive(Clone)]
struct Text {
    placed: usize,
    symbols: Range<usize>,
}

struct Shaped {
    job: Arc<LayoutJob>,
    fills: Vec<Fill>,
    start: f32,
}

/// Одна раскладка: блоки с новыми строками и части каждого из них.
struct Attempt {
    pages: Pages,
    blocks: Vec<Block>,
    segments: Vec<Vec<Segment>>,
}

/// Номер в `placed`, части, вёрстка и заполнители табуляции.
type Composed = (usize, Vec<Cut>, Arc<Galley>, Vec<Fill>);

struct Composer<'a, 'b> {
    shaper: &'a mut Shaper<'b>,
    placed: &'a [Placed],
    paper: Paper,
    /// Задания абзацев под колонки.
    jobs: HashMap<(usize, usize), Shaped>,
}

impl Composer<'_, '_> {
    fn job(&mut self, placed: usize, column: usize) -> &Shaped {
        let (paper, shaper) = (&self.paper, &mut *self.shaper);
        let known = &self.placed[placed];
        self.jobs.entry((placed, column)).or_insert_with(|| {
            let document = shaper.document;
            let paragraph = known.paragraph.map(|index| &document.paragraphs()[index]);
            let Some(paragraph) = paragraph else {
                // Сюда попадают только абзацы документа.
                return Shaped {
                    job: Arc::clone(&known.galley.job),
                    fills: Vec::new(),
                    start: 0.0,
                };
            };
            let (start, width) = room(shaper, paragraph, paper.width(column));
            let shaped = shaper.paragraph(paragraph, width);
            Shaped {
                job: Arc::new(shaped.job),
                fills: shaped.fills,
                start: start - known.start,
            }
        })
    }

    fn run(
        &mut self,
        blocks: &[Block],
        texts: &[Option<Text>],
        sheet: &Sheet,
        (top, bottom): (f32, f32),
    ) -> Attempt {
        let mut output = blocks.to_vec();
        let mut segments: Vec<Vec<Segment>> = vec![Vec::new(); blocks.len()];
        let paper = self.paper;
        let columns = paper.columns;
        let is_same = |a: usize, b: usize| (paper.width(a) - paper.width(b)).abs() < 0.01;
        let room = Room {
            top,
            bottom,
            columns,
        };
        let pages = paginate_flowing(blocks, sheet, room, &mut |turn| {
            let Turn { block, row, page } = turn;
            let text = texts[block].as_ref()?;
            let column = page % columns;
            let known = &mut segments[block];
            let from = match known.last() {
                Some(last) if is_same(last.column, column) => return None,
                Some(last) => {
                    let passed: usize = last.counts[..row - last.row].iter().sum();
                    last.symbols.start + passed
                }
                None => text.symbols.start,
            };
            // Часть, из которой не встало ни строки, заменяется целиком.
            known.retain(|segment| segment.row < row);
            if let Some(last) = known.last_mut() {
                last.symbols.end = from;
                last.counts.truncate(row - last.row);
            }
            let symbols = from..text.symbols.end;
            let job = Arc::clone(&self.job(text.placed, column).job);
            let rows = rows(self.shaper.ctx, &job, &symbols);
            let heights = heights(&rows);
            known.push(Segment {
                row,
                column,
                symbols,
                counts: rows.iter().map(count).collect(),
            });
            let own = &mut output[block].rows;
            own.truncate(row);
            own.extend_from_slice(&heights);
            Some(heights)
        });
        Attempt {
            pages,
            blocks: output,
            segments,
        }
    }

    /// Складывает абзацы из частей и пересчитывает первые строки блоков.
    fn finish(
        &mut self,
        texts: &[Option<Text>],
        segments: Vec<Vec<Segment>>,
        owners: &mut [Owner],
    ) -> Vec<Composed> {
        let mut output: Vec<Composed> = Vec::new();
        let mut passed = 0;
        for (index, (text, segments)) in texts.iter().zip(segments).enumerate() {
            let Some(text) = text else { continue };
            // Блоки одного абзаца идут подряд.
            if output
                .last()
                .is_none_or(|(known, ..)| *known != text.placed)
            {
                let galley = Arc::clone(&self.placed[text.placed].galley);
                output.push((text.placed, Vec::new(), galley, Vec::new()));
                passed = 0;
            }
            owners[index] = Owner::Text(text.placed, passed);
            for segment in segments {
                passed += segment.counts.len();
                let shaped = self.job(text.placed, segment.column);
                let cut = Cut {
                    symbols: segment.symbols,
                    job: Arc::clone(&shaped.job),
                    start: shaped.start,
                };
                let is_own = |fill: &&Fill| cut.symbols.contains(&fill.symbol);
                let fills: Vec<Fill> = shaped.fills.iter().filter(is_own).cloned().collect();
                if let Some((_, cuts, _, known)) = output.last_mut() {
                    cuts.push(cut);
                    known.extend(fills);
                }
            }
        }
        for (_, cuts, galley, _) in &mut output {
            let job = Arc::clone(&galley.job);
            match cuts.as_slice() {
                // Абзац целиком стоит в колонке такой же ширины, что первая.
                [only] if only.job.wrap.max_width == job.wrap.max_width => cuts.clear(),
                _ => *galley = compose(self.shaper.ctx, &job, cuts),
            }
        }
        output
    }

    /// Уменьшает высоту последнего листа, пока текст помещается в колонки.
    fn balance(&mut self, whole: &mut Attempt, texts: &[Option<Text>], room: (f32, f32)) {
        let columns = self.paper.columns;
        let first = (whole.pages.count - 1) / columns * columns;
        let cut = whole.pages.parts.partition_point(|part| part.page < first);
        let Some(part) = whole.pages.parts.get(cut) else {
            return;
        };
        let (begin, row) = (part.block, part.rows.start);
        let full = self.paper.sheet;
        let (top, bottom) = match first {
            0 => room,
            _ => (full.top, full.top + full.body_height()),
        };
        let mut blocks = whole.blocks[begin..].to_vec();
        blocks[0].before = (part.y - top).max(0.0);
        blocks[0].rows.drain(..row);
        let mut texts = texts[begin..].to_vec();
        if let Some(text) = &mut texts[0] {
            text.symbols.start = symbol(&whole.segments[begin], row);
        }
        let (mut low, mut high) = (0.0, bottom - top);
        let mut best = None;
        for _ in 0..12 {
            if high - low <= 0.25 {
                break;
            }
            let height = (low + high) * 0.5;
            let sheet = Sheet {
                height,
                top: 0.0,
                bottom: 0.0,
                ..full
            };
            let attempt = self.run(&blocks, &texts, &sheet, (0.0, height));
            let is_whole = attempt.pages.count <= columns;
            if is_whole && fits(&attempt.pages, &attempt.blocks, columns, height) {
                high = height;
                best = Some(attempt);
            } else {
                low = height;
            }
        }
        if let Some(best) = best {
            whole.join(best, (cut, begin, row), (first, top));
        }
    }
}

impl Attempt {
    /// Заменяет хвост раскладки, начиная с части `cut` и строки `row` блока.
    fn join(&mut self, mut tail: Self, from: (usize, usize, usize), at: (usize, f32)) {
        let (cut, begin, row) = from;
        let (first, top) = at;
        if let Some(part) = tail.pages.parts.first_mut() {
            // Место под заголовок таблицы вошло в отступ первого блока.
            part.has_heading |= self.pages.parts[cut].has_heading;
        }
        self.pages.parts.truncate(cut);
        self.pages.count = first + tail.pages.count;
        for mut part in tail.pages.parts {
            if part.block == 0 {
                part.rows = part.rows.start + row..part.rows.end + row;
            }
            part.block += begin;
            part.page += first;
            part.y += top;
            self.pages.parts.push(part);
        }
        for (index, (block, segments)) in tail.blocks.into_iter().zip(tail.segments).enumerate() {
            let at = begin + index;
            if index > 0 {
                self.blocks[at] = block;
                self.segments[at] = segments;
                continue;
            }
            self.blocks[at].rows.truncate(row);
            self.blocks[at].rows.extend(block.rows);
            let end = symbol(&self.segments[at], row);
            let known = &mut self.segments[at];
            known.retain(|segment| segment.row < row);
            if let Some(last) = known.last_mut() {
                last.symbols.end = end;
                last.counts.truncate(row - last.row);
            }
            known.extend(segments.into_iter().map(|segment| Segment {
                row: segment.row + row,
                ..segment
            }));
        }
    }
}

/// Символ, с которого начинается строка блока.
fn symbol(segments: &[Segment], row: usize) -> usize {
    let Some(segment) = segments.iter().rev().find(|segment| segment.row <= row) else {
        return 0;
    };
    let passed = (row - segment.row).min(segment.counts.len());
    segment.symbols.start + segment.counts[..passed].iter().sum::<usize>()
}

fn heights(rows: &[egui::epaint::text::PlacedRow]) -> Vec<f32> {
    let end = rows.last().map_or(0.0, |row| row.rect().bottom());
    let tops = rows.iter().map(|row| row.rect().top());
    let tops: Vec<f32> = tops.chain([end]).collect();
    tops.windows(2).map(|pair| pair[1] - pair[0]).collect()
}

impl Flow<'_> {
    /// Размещает блоки раздела. Возвращает лист, на котором он начался.
    pub fn uneven(&mut self, shaper: &mut Shaper<'_>, paper: Paper, continuous: bool) -> usize {
        let count = self.blocks.len();
        if count == 0 {
            return self.layout.place(&[], &[], paper, continuous);
        }
        let texts: Vec<_> = (0..count).map(|index| self.source(index)).collect();
        let placed = std::mem::take(&mut self.layout.placed);
        let mut composer = Composer {
            shaper,
            placed: &placed,
            paper,
            jobs: HashMap::new(),
        };
        let mut segments = Vec::with_capacity(count);
        let mut ready = Vec::new();
        let mut start = 0;
        for end in 1..=count {
            // Явный разрыв начинает лист, а не колонку.
            if end < count && !self.blocks[end].breaks_before {
                continue;
            }
            let (blocks, own) = (&self.blocks[start..end], &texts[start..end]);
            let sheet = paper.sheet;
            let shared = self.layout.shared(blocks, &paper, continuous && start == 0);
            let mut opening = Opening {
                start: shared.unwrap_or(sheet.top),
                reuse: shared.is_some(),
            };
            let full = sheet.top + sheet.body_height();
            let mut limit = match opening.reuse {
                true => self.layout.floor(&sheet),
                false => full,
            };
            let mut attempt = composer.run(blocks, own, &sheet, (opening.start, limit));
            if opening.reuse && !fits(&attempt.pages, &attempt.blocks, paper.columns, limit) {
                opening = Opening {
                    start: sheet.top,
                    reuse: false,
                };
                limit = full;
                attempt = composer.run(blocks, own, &sheet, (opening.start, limit));
            }
            if end == count {
                composer.balance(&mut attempt, own, (opening.start, limit));
            }
            let layout = &mut *self.layout;
            let base = layout.settle(&attempt.blocks, paper, opening, &attempt.pages);
            segments.extend(attempt.segments);
            ready.push((base, start, attempt.pages));
            start = end;
        }
        let whole = composer.finish(&texts, segments, &mut self.owners);
        self.layout.placed = placed;
        for (index, cuts, galley, fills) in whole {
            let placed = &mut self.layout.placed[index];
            (placed.cuts, placed.galley, placed.fills) = (cuts, galley, fills);
        }
        let first = ready.first().map_or(0, |(base, ..)| *base);
        for (base, start, pages) in ready {
            self.layout
                .assign(&self.owners, paper, (base, start), pages);
        }
        first
    }

    fn source(&self, block: usize) -> Option<Text> {
        let Owner::Text(index, first) = &self.owners[block] else {
            return None;
        };
        let placed = &self.layout.placed[*index];
        if placed.paragraph.is_none() || placed.exclusion.is_some() {
            return None;
        }
        let rows = &placed.galley.rows;
        let end = first + self.blocks[block].rows.len();
        let passed = |to: usize| rows[..to].iter().map(count).sum();
        Some(Text {
            placed: *index,
            symbols: passed(*first)..passed(end),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{layout::Layout, shape::Shaper};
    use ro_writer::{Column, Columns, Document, PageSetup, Paragraph, ParagraphId, Section};

    #[test]
    fn text_wraps_to_the_width_of_its_column() {
        let words = "Слово за словом ".repeat(120);
        let mut second = Paragraph::new(ParagraphId(1), &words);
        second.format.widow_control = Some(false);
        let mut document =
            Document::from_paragraphs(vec![Paragraph::new(ParagraphId(0), "Начало"), second]);
        let side = |width, gap| Column { width, gap };
        document.last_section = Section {
            page: PageSetup {
                width: 9000,
                height: 4000,
                margin_left: 500,
                margin_right: 500,
                margin_top: 500,
                margin_bottom: 500,
                ..PageSetup::default()
            },
            columns: Columns {
                count: 2,
                own: vec![side(5000, 400), side(2600, 0)],
                ..Columns::default()
            },
            ..Section::default()
        };
        let mut stage = ro_stage::Stage::new(900., 900.);
        let mut kit = ro_view_kit::Kit::new(ro_i18n::Language::Russian);
        let mut layout = Layout::default();
        stage.frame(vec![], |ui| {
            layout.update(&mut Shaper {
                ctx: ui.ctx(),
                fonts: &mut kit.fonts,
                document: &document,
                scale: 1.,
            })
        });
        let placed = &layout.placed[1];
        assert!(placed.cuts.len() > 1);
        let rows = &placed.galley.rows;
        let symbols: usize = rows.iter().map(super::count).sum();
        assert_eq!(symbols, words.chars().count());
        let mut next = 0;
        for piece in &placed.pieces {
            assert_eq!(piece.rows.start, next);
            next = piece.rows.end;
            let width = if piece.shift == 0. { 250. } else { 130. };
            for row in &rows[piece.rows.clone()] {
                let ink = row.glyphs.iter().rfind(|glyph| glyph.chr != ' ');
                assert!(ink.is_none_or(|glyph| glyph.max_x() <= width + 1.));
            }
        }
        assert_eq!(next, rows.len());
        assert!(placed.pieces.iter().any(|piece| piece.shift == 270.));
    }
}
