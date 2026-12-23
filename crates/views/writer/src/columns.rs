//! Непрерывный раздел занимает оставшуюся часть листа. У каждого
//! участка своя сетка колонок, даже когда несколько разделов на одном листе.
use crate::{layout::Layout, paper::Paper};
use ro_pages::{Block, Pages, Part, Room, Sheet, paginate, paginate_flowing};
use ro_writer::Columns;

pub(crate) struct Band {
    page: usize,
    top: f32,
    pub bottom: f32,
    pub paper: Paper,
}

/// Где раздел начинается: высота и занят ли уже этот лист.
#[derive(Clone, Copy)]
pub(crate) struct Opening {
    pub start: f32,
    pub reuse: bool,
}

impl Layout {
    pub fn band(&self, page: usize, y: f32) -> usize {
        self.bands
            .partition_point(|b| b.page < page || (b.page == page && b.top <= y))
            .saturating_sub(1)
    }

    pub fn order(&self, page: usize, y: f32, shift: f32) -> usize {
        let index = self.band(page, y);
        index * usize::from(Columns::MAX) + self.bands[index].paper.column_at(shift + 0.5)
    }

    /// Размещаем непрерывный раздел на занятом листе, только если хватает
    /// места для начала текста и не меняется формат бумаги. Поля у разделов
    /// одного листа бывают разными: верхнее и нижнее поля нового раздела
    /// действуют со следующего листа.
    pub fn columns(
        &mut self,
        blocks: &[Block],
        paper: Paper,
        continuous: bool,
        balance: bool,
    ) -> (usize, Pages) {
        let sheet = paper.sheet;
        let shared = self.shared(blocks, &paper, continuous);
        let mut reuse = shared.is_some();
        let mut start = shared.unwrap_or(sheet.top);
        let mut limit = match reuse {
            true => self.floor(&sheet),
            false => sheet.top + sheet.body_height(),
        };
        let room = Room {
            top: start,
            bottom: limit,
            columns: paper.columns,
        };
        let mut pages = paginate_flowing(blocks, &sheet, room, &mut |_| None);
        if reuse && !fits(&pages, blocks, paper.columns, limit) {
            start = sheet.top;
            limit = sheet.top + sheet.body_height();
            reuse = false;
            pages = paginate(blocks, &sheet);
        }
        let count = pages.count.div_ceil(paper.columns);
        if balance && paper.columns > 1 {
            let (top, bottom) = match count {
                1 => (start, limit),
                _ => (sheet.top, sheet.top + sheet.body_height()),
            };
            balance_last(blocks, paper, (top, bottom), &mut pages);
        }
        let opening = Opening { start, reuse };
        (self.settle(blocks, paper, opening, &pages), pages)
    }

    /// Высота, с которой непрерывный раздел продолжает занятый лист.
    pub fn shared(&self, blocks: &[Block], paper: &Paper, continuous: bool) -> Option<f32> {
        let sheet = paper.sheet;
        if !continuous || blocks.first().is_some_and(|b| b.breaks_before) {
            return None;
        }
        let prev = self.bands.last()?;
        let has_room = prev.bottom < self.floor(&sheet);
        (has_room && is_same_paper(&prev.paper.sheet, &sheet)).then_some(prev.bottom)
    }

    /// Нижняя граница текста на последнем листе: под ней сноски прежних
    /// разделов. Поля листа задаёт раздел, который его начал.
    pub fn floor(&self, sheet: &Sheet) -> f32 {
        let last = self.pages.len().saturating_sub(1);
        let sheet = self.pages.last().map_or(sheet, |paper| &paper.sheet);
        sheet.top + sheet.body_height() - self.shelves.height(last)
    }

    /// Добавляет листы и участки готовой раскладки. Возвращает первый лист.
    pub fn settle(
        &mut self,
        blocks: &[Block],
        paper: Paper,
        opening: Opening,
        pages: &Pages,
    ) -> usize {
        let Opening { start, reuse } = opening;
        let sheet = paper.sheet;
        let count = pages.count.div_ceil(paper.columns);
        let base = self.pages.len() - usize::from(reuse);
        self.add_pages(paper, count - usize::from(reuse));
        let offset = self.bands.len();
        for n in 0..count {
            let top = if n == 0 { start } else { sheet.top };
            self.bands.push(Band {
                page: base + n,
                top,
                bottom: top,
                paper,
            });
        }
        for part in &pages.parts {
            let band = &mut self.bands[offset + part.page / paper.columns];
            let block = &blocks[part.block];
            band.bottom = band.bottom.max(bottom(part, block) + block.after);
        }
        base
    }
}

fn is_same_paper(a: &Sheet, b: &Sheet) -> bool {
    (a.width, a.height) == (b.width, b.height)
}

fn bottom(part: &Part, block: &Block) -> f32 {
    part.y + block.rows[part.rows.clone()].iter().sum::<f32>()
}

/// При уменьшении высоты нельзя разрывать цельный блок, цепочку
/// с заголовком или оставлять одну строку абзаца у границы колонок.
pub(crate) fn fits(pages: &Pages, blocks: &[Block], cols: usize, limit: f32) -> bool {
    let mut prev: Option<&Part> = None;
    for part in pages.parts.iter().take_while(|p| p.page < cols) {
        let b = &blocks[part.block];
        if bottom(part, b) > limit + 0.01 {
            return false;
        }
        if part.rows.len() < b.rows.len()
            && (b.is_solid || (!b.allow_widows && part.rows.len() < 2))
        {
            return false;
        }
        if let Some(last) = prev
            && last.page != part.page
            && last.block != part.block
            && blocks[last.block].keeps_with_next
        {
            return false;
        }
        prev = Some(part);
    }
    true
}

fn balance_last(blocks: &[Block], paper: Paper, room: (f32, f32), pages: &mut Pages) {
    let (top, bottom) = room;
    let first_col = (pages.count - 1) / paper.columns * paper.columns;
    let cut = pages.parts.partition_point(|part| part.page < first_col);
    let Some(part) = pages.parts.get(cut) else {
        return;
    };
    let (begin, row) = (part.block, part.rows.start);
    // Перевёрстываем только хвост последнего листа, включая часть
    // абзаца, перенесённую с предыдущей страницы.
    let source = &blocks[begin];
    let mut tail = Vec::with_capacity(blocks.len() - begin);
    tail.push(Block {
        rows: source.rows[row..].to_vec(),
        before: (part.y - top).max(0.0),
        notes: source.notes.get(row..).unwrap_or_default().to_vec(),
        ..*source
    });
    tail.extend_from_slice(&blocks[begin + 1..]);
    let mut low = 0.0;
    let mut high = bottom - top;
    let mut best = None;
    for _ in 0..16 {
        if high - low <= 0.01 {
            break;
        }
        let height = (low + high) * 0.5;
        let sheet = Sheet {
            height,
            top: 0.0,
            bottom: 0.0,
            ..paper.sheet
        };
        let candidate = paginate(&tail, &sheet);
        if candidate.count <= paper.columns && fits(&candidate, &tail, paper.columns, height) {
            high = height;
            best = Some(candidate);
        } else {
            low = height;
        }
    }
    let Some(mut balanced) = best else { return };
    if let Some(first) = balanced.parts.first_mut() {
        // Место под заголовок таблицы вошло в отступ первого блока.
        first.has_heading |= pages.parts[cut].has_heading;
    }
    for part in &mut balanced.parts {
        if part.block == 0 {
            part.rows = part.rows.start + row..part.rows.end + row;
        }
        part.block += begin;
        part.page += first_col;
        part.y += top;
    }
    pages.parts.truncate(cut);
    pages.parts.extend(balanced.parts);
    pages.count = first_col + balanced.count;
}

#[cfg(test)]
mod tests {
    use super::*;
    fn paper(columns: usize) -> Paper {
        let sheet = Sheet {
            top: 10.,
            bottom: 10.,
            height: 120.,
            width: 200.,
            left: 10.,
            right: 10.,
            note_gap: 5.,
        };
        Paper::even(sheet, columns, 80., 20.)
    }
    fn text(count: usize) -> Block {
        Block {
            rows: vec![10.; count],
            allow_widows: true,
            ..Block::default()
        }
    }
    #[test]
    fn only_last_page_is_balanced_even_inside_a_paragraph() {
        let mut layout = Layout::default();
        let (_, pages) = layout.columns(&[text(25)], paper(2), false, true);
        assert_eq!(layout.pages.len(), 2);
        let rows: Vec<_> = pages.parts.iter().map(|p| p.rows.clone()).collect();
        assert_eq!(rows, [0..10, 10..20, 20..23, 23..25]);
    }
    #[test]
    fn header_columns_and_footer_share_one_page() {
        let mut layout = Layout::default();
        layout.columns(&[text(1)], paper(1), false, true);
        let (base, cols) = layout.columns(&[text(10)], paper(2), true, true);
        assert_eq!(base, 0);
        assert_eq!(cols.parts[0].rows, 0..5);
        assert_eq!(cols.parts[1].rows, 5..10);
        assert_eq!(cols.parts[1].y, 20.);
        let (base, footer) = layout.columns(&[text(1)], paper(1), true, true);
        assert_eq!(base, 0);
        assert_eq!(footer.parts[0].y, 70.);
        assert_eq!(layout.pages.len(), 1);
        assert!(layout.order(0, 20., 100.) < layout.order(0, 70., 0.));
        let (base, _) = layout.columns(
            &[text(1)],
            Paper::even(
                Sheet {
                    width: 300.,
                    ..paper(1).sheet
                },
                1,
                80.,
                20.,
            ),
            true,
            true,
        );
        assert_eq!(base, 1);
        let (base, _) = layout.columns(
            &[Block {
                breaks_before: true,
                ..text(1)
            }],
            paper(1),
            true,
            true,
        );
        assert_eq!(base, 2);
    }
    #[test]
    fn short_first_sheet_keeps_solid_blocks_and_widows() {
        let mut layout = Layout::default();
        layout.columns(&[text(8)], paper(1), false, true);
        let (base, pages) = layout.columns(
            &[Block {
                is_solid: true,
                ..text(5)
            }],
            paper(2),
            true,
            true,
        );
        assert_eq!(base, 1);
        assert_eq!(pages.parts.len(), 1);
        let (_, pages) = layout.columns(
            &[Block {
                allow_widows: false,
                ..text(3)
            }],
            paper(2),
            false,
            true,
        );
        assert_eq!(pages.parts.len(), 1);
        let (_, pages) = layout.columns(
            &[
                Block {
                    keeps_with_next: true,
                    ..text(1)
                },
                text(1),
            ],
            paper(2),
            false,
            true,
        );
        assert_eq!(pages.count, 1);
    }
    #[test]
    fn spill_uses_full_columns_on_following_sheet() {
        let mut layout = Layout::default();
        layout.columns(&[text(7)], paper(1), false, true);
        let (base, pages) = layout.columns(&[text(16)], paper(2), true, true);
        assert_eq!(base, 0);
        let rows: Vec<_> = pages.parts.iter().map(|p| (p.y, p.rows.clone())).collect();
        assert_eq!(
            rows,
            [(80., 0..3), (80., 3..6), (10., 6..11), (10., 11..16)]
        );
    }
}
