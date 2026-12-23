//! Разбиение на страницы.
//!
//! Здесь нет текста и шрифтов: на вход приходят высоты строк, на выход идут
//! места блоков. Одна и та же раскладка служит экрану, курсору и печати.

use std::borrow::Cow;
use std::ops::Range;

/// Размеры страницы и поля. Единицы выбирает вызывающий.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sheet {
    pub width: f32,
    pub height: f32,
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
    /// Промежуток с чертой между текстом и первой сноской.
    pub note_gap: f32,
}

impl Sheet {
    /// Высота, доступная тексту. Поля шире страницы не делают её нулевой.
    pub fn body_height(&self) -> f32 {
        (self.height - self.top - self.bottom).max(self.height * 0.1)
    }

    pub fn body_width(&self) -> f32 {
        (self.width - self.left - self.right).max(self.width * 0.1)
    }
}

/// Абзац или строка таблицы.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Block {
    /// Высоты строк.
    pub rows: Vec<f32>,
    pub before: f32,
    pub after: f32,
    pub breaks_before: bool,
    pub keeps_with_next: bool,
    /// Разрешить одиночную строку в начале и конце страницы.
    pub allow_widows: bool,
    /// Не делить строку таблицы или абзац, если он помещается на чистой странице.
    pub is_solid: bool,
    /// Высота заголовка таблицы, который повторяется над блоком, когда тот
    /// переходит на следующую страницу.
    pub heading: f32,
    /// Высота сносок к каждой строке. Они занимают место внизу той страницы,
    /// куда попала строка. В конце списка нули можно не писать.
    pub notes: Vec<f32>,
}

impl Block {
    fn notes(&self, rows: Range<usize>) -> f32 {
        let known = rows.start.min(self.notes.len())..rows.end.min(self.notes.len());
        self.notes[known].iter().sum()
    }
}

/// Часть блока на одной странице.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub block: usize,
    pub page: usize,
    /// Отступ от верхнего края страницы.
    pub y: f32,
    pub rows: Range<usize>,
    /// Над частью оставлено место для повторённого заголовка таблицы.
    pub has_heading: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Pages {
    pub count: usize,
    pub parts: Vec<Part>,
}

/// Сколько строк абзаца нельзя отрывать от остальных.
const WIDOW: usize = 2;

pub fn paginate(blocks: &[Block], sheet: &Sheet) -> Pages {
    paginate_from(blocks, sheet, sheet.top, 0)
}

/// Первые `columns` колонок начинаются под предыдущим разделом.
/// При переходе на следующий лист снова доступна полная высота.
pub fn paginate_from(blocks: &[Block], sheet: &Sheet, start: f32, columns: usize) -> Pages {
    let bottom = sheet.top + sheet.body_height();
    let room = Room {
        top: start.clamp(sheet.top, bottom),
        bottom,
        columns,
    };
    paginate_flowing(blocks, sheet, room, &mut |_| None)
}

/// Свободная часть листа, который начал предыдущий раздел.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    pub top: f32,
    /// Ниже стоят сноски предыдущего раздела.
    pub bottom: f32,
    /// Сколько первых колонок стоят на этом листе.
    pub columns: usize,
}

/// Место, с которого строки блока продолжаются в колонке.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Turn {
    pub block: usize,
    /// Первая ещё не размещённая строка.
    pub row: usize,
    /// Сквозной номер колонки.
    pub page: usize,
}

/// Новые высоты строк блока, начиная с `Turn::row`. `None` оставляет прежние.
pub type Measure<'a> = dyn FnMut(Turn) -> Option<Vec<f32>> + 'a;

/// Как `paginate_from`, но у колонок разная ширина: перед блоком и после
/// каждого перехода оставшиеся строки можно измерить заново.
pub fn paginate_flowing(
    blocks: &[Block],
    sheet: &Sheet,
    room: Room,
    measure: &mut Measure<'_>,
) -> Pages {
    let bottom = sheet.top + sheet.body_height();
    let (top, first_bottom) = match room.columns {
        0 => (sheet.top, bottom),
        // Поля занятого листа задал раздел, который его начал.
        _ => (room.top.min(room.bottom), room.bottom),
    };
    let mut flow = Flow {
        bottom: first_bottom,
        full_bottom: bottom,
        top,
        full_top: sheet.top,
        columns: room.columns,
        notes: 0.0,
        note_gap: sheet.note_gap,
        y: top,
        page: 0,
        is_fresh: true,
        parts: Vec::with_capacity(blocks.len()),
    };
    for (index, block) in blocks.iter().enumerate() {
        if block.breaks_before && !flow.is_fresh {
            flow.turn();
        }
        flow.place(index, &blocks[index..], sheet.body_height(), measure);
    }
    Pages {
        count: flow.page + 1,
        parts: flow.parts,
    }
}

/// Высота, которой должно хватить, чтобы не оторвать заголовок от текста.
/// Строки первого блока передаются отдельно: их могли измерить заново.
fn kept_height(own: &[f32], blocks: &[Block], capacity: f32) -> f32 {
    let mut height = 0.0;
    for (index, block) in blocks.iter().enumerate() {
        let rows = if index == 0 { own } else { &block.rows };
        // Сноски отнимают высоту у текста, поэтому считаются вместе с ним.
        let full = rows.iter().sum::<f32>() + block.notes(0..rows.len());
        let before = if index == 0 { 0.0 } else { block.before };
        let follows = block.keeps_with_next
            && blocks
                .get(index + 1)
                .is_some_and(|next| !next.breaks_before);
        if !follows {
            // Три строки нельзя разделить на две части хотя бы по две строки.
            let minimum = if block.allow_widows { 1 } else { WIDOW };
            if (block.is_solid || rows.len() < minimum * 2) && full <= capacity {
                return height + before + full;
            }
            let first = rows.iter().take(minimum).sum::<f32>();
            return height + before + first + block.notes(0..minimum);
        }
        height += before + full + block.after;
        if height > capacity {
            break;
        }
    }
    height
}

struct Flow {
    top: f32,
    full_top: f32,
    columns: usize,
    bottom: f32,
    full_bottom: f32,
    /// Занято сносками внизу страницы вместе с промежутком.
    notes: f32,
    note_gap: f32,
    y: f32,
    page: usize,
    /// На странице ещё ничего нет.
    is_fresh: bool,
    parts: Vec<Part>,
}

impl Flow {
    fn turn(&mut self) {
        self.page += 1;
        if self.page == self.columns {
            self.top = self.full_top;
            self.bottom = self.full_bottom;
        }
        self.notes = 0.0;
        self.y = self.top;
        self.is_fresh = true;
    }

    /// Сколько займут сноски страницы, если добавить к ним ещё.
    fn notes_with(&self, used: f32, more: f32) -> f32 {
        let is_first = used <= 0.0 && more > 0.0;
        used + more + if is_first { self.note_gap } else { 0.0 }
    }

    /// Переход, после которого сверху повторяется заголовок таблицы.
    fn turn_under(&mut self, heading: f32) {
        self.turn();
        self.y += heading;
    }

    fn place(&mut self, index: usize, blocks: &[Block], capacity: f32, measure: &mut Measure<'_>) {
        let block = &blocks[0];
        let mut rows = Cow::Borrowed(block.rows.as_slice());
        let mut renew = |rows: &mut Cow<'_, [f32]>, row: usize, page: usize| {
            let turn = Turn {
                block: index,
                row,
                page,
            };
            if let Some(tail) = measure(turn) {
                let rows = rows.to_mut();
                rows.truncate(row);
                rows.extend(tail);
            }
        };
        renew(&mut rows, 0, self.page);
        // Слишком высокий заголовок не оставил бы места самой строке.
        let row = rows.first().copied().unwrap_or(0.0);
        let heading = match block.heading + row <= self.bottom - self.full_top {
            true => block.heading,
            false => 0.0,
        };
        let mut has_heading = false;
        let kept = kept_height(&rows, blocks, capacity);
        // Отступ перед абзацем в начале страницы не нужен, кроме самой первой.
        let is_start = self.is_fresh && self.page > 0 && !block.breaks_before;
        if !is_start {
            self.y += block.before;
        }
        // Промежуток перед первой сноской: сама она уже вошла в `kept`.
        let linked = blocks.iter().take_while(|own| own.keeps_with_next).count();
        let mut linked = blocks.iter().take(linked + 1);
        let has_notes = linked.any(|own| own.notes(0..own.rows.len()) > 0.0);
        let gap = match self.notes <= 0.0 && has_notes {
            true => self.note_gap,
            false => 0.0,
        };
        let fits = self.y + kept + gap <= self.bottom - self.notes
            || kept + gap + heading > self.bottom - self.top;
        if !fits && !self.is_fresh {
            self.turn_under(heading);
            has_heading = heading > 0.0;
            renew(&mut rows, 0, self.page);
        }
        let mut from = 0;
        while from < rows.len() {
            let mut to = self.rows_that_fit(block, &rows, from);
            if to == from {
                if !self.is_fresh {
                    self.turn_under(heading);
                    has_heading = heading > 0.0;
                    renew(&mut rows, from, self.page);
                    continue;
                }
                // Строка выше страницы остаётся видимой хотя бы частично.
                to = from + 1;
            }
            self.parts.push(Part {
                block: index,
                page: self.page,
                y: self.y,
                rows: from..to,
                has_heading,
            });
            self.y += rows[from..to].iter().sum::<f32>();
            self.notes = self.notes_with(self.notes, block.notes(from..to));
            self.is_fresh = false;
            from = to;
            if from < rows.len() {
                self.turn_under(heading);
                has_heading = heading > 0.0;
                renew(&mut rows, from, self.page);
            }
        }
        self.y += block.after;
    }

    /// Конец части, которая помещается, с учётом висячих строк.
    fn rows_that_fit(&self, block: &Block, rows: &[f32], from: usize) -> usize {
        let count = rows.len();
        let mut y = self.y;
        let mut to = from;
        let mut notes = self.notes;
        while to < count {
            let next = self.notes_with(notes, block.notes(to..to + 1));
            if y + rows[to] + next > self.bottom + 0.01 {
                break;
            }
            notes = next;
            y += rows[to];
            to += 1;
        }
        if to == count || to == from {
            return to;
        }
        // Если блок выше целой страницы, разрешаем обычный перенос.
        let full = rows.iter().sum::<f32>() + self.notes_with(0.0, block.notes(0..count));
        if block.is_solid && from == 0 && !self.is_fresh && full <= self.bottom - self.top {
            return from;
        }
        if block.allow_widows {
            return to;
        }
        // Последней странице нужно не меньше двух строк, этой — тоже.
        let moved = if count - to < WIDOW {
            count.saturating_sub(WIDOW)
        } else {
            to
        };
        if moved >= from + WIDOW {
            moved
        } else if self.is_fresh {
            to
        } else {
            from
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_columns_only_on_first_sheet() {
        let block = Block {
            rows: vec![10.; 15],
            allow_widows: true,
            ..Block::default()
        };
        let result = paginate_from(&[block], &SHEET, 80., 2);
        let parts = result
            .parts
            .iter()
            .map(|p| (p.page, p.y, p.rows.clone()))
            .collect::<Vec<_>>();
        assert_eq!(parts, [(0, 80., 0..3), (1, 80., 3..6), (2, 10., 6..15)]);
    }

    #[test]
    fn rows_are_measured_again_in_a_column_of_another_width() {
        // Вторая колонка вдвое уже: каждая оставшаяся строка занимает две.
        let block = Block {
            rows: vec![10.; 12],
            allow_widows: true,
            ..Block::default()
        };
        let mut turns = Vec::new();
        let room = Room {
            top: 80.,
            bottom: 110.,
            columns: 2,
        };
        let result = paginate_flowing(&[block], &SHEET, room, &mut |turn| {
            turns.push((turn.row, turn.page));
            (turn.page == 1).then(|| vec![10.; (12 - turn.row) * 2])
        });
        assert_eq!(turns[..2], [(0, 0), (3, 1)]);
        let rows: Vec<_> = result.parts.iter().map(|p| p.rows.clone()).collect();
        assert_eq!(rows, [0..3, 3..6, 6..16, 16..21]);
    }

    const SHEET: Sheet = Sheet {
        width: 100.0,
        height: 120.0,
        top: 10.0,
        bottom: 10.0,
        left: 10.0,
        right: 10.0,
        note_gap: 5.0,
    };

    #[test]
    fn notes_take_room_on_the_page_of_their_row() {
        let with_notes = |rows, notes: &[f32]| Block {
            notes: notes.to_vec(),
            allow_widows: true,
            ..text(rows)
        };
        // Сноска в 15 и промежуток в 5 отнимают две строки.
        let parts = places(&[with_notes(12, &[15.0])]);
        assert_eq!(parts, [(0, 0, 10.0, 0..8), (0, 1, 10.0, 8..12)]);
        // Строка со сноской не помещается вместе с ней и переходит дальше.
        let mut late = vec![0.0; 9];
        late.push(15.0);
        let parts = places(&[with_notes(12, &late)]);
        assert_eq!(parts, [(0, 0, 10.0, 0..9), (0, 1, 10.0, 9..12)]);
        // Промежуток один на страницу.
        let parts = places(&[with_notes(9, &[10.0, 5.0])]);
        assert_eq!(parts, [(0, 0, 10.0, 0..8), (0, 1, 10.0, 8..9)]);
        // Сноска выше страницы не останавливает разбиение.
        assert_eq!(places(&[with_notes(2, &[500.0])]).len(), 2);
    }

    #[test]
    fn a_heading_leaves_with_the_text_whose_note_does_not_fit() {
        let heading = Block {
            keeps_with_next: true,
            ..text(1)
        };
        let next = Block {
            notes: vec![15.0],
            ..text(2)
        };
        let parts = places(&[text(6), heading.clone(), next.clone()]);
        assert_eq!((parts[1].1, parts[2].1), (1, 1));
        let parts = places(&[text(5), heading, next]);
        assert_eq!((parts[1].1, parts[2].1), (0, 0));
    }

    #[test]
    fn notes_of_the_previous_section_limit_only_the_shared_sheet() {
        let room = Room {
            top: 50.,
            bottom: 80.,
            columns: 1,
        };
        let block = Block {
            allow_widows: true,
            ..text(12)
        };
        let pages = paginate_flowing(&[block], &SHEET, room, &mut |_| None);
        let rows: Vec<_> = pages.parts.iter().map(|part| part.rows.clone()).collect();
        assert_eq!(rows, [0..3, 3..12]);
    }

    fn text(rows: usize) -> Block {
        Block {
            rows: vec![10.0; rows],
            ..Block::default()
        }
    }

    fn places(blocks: &[Block]) -> Vec<(usize, usize, f32, Range<usize>)> {
        let pages = paginate(blocks, &SHEET);
        let parts = pages.parts.into_iter();
        parts
            .map(|part| (part.block, part.page, part.y, part.rows))
            .collect()
    }

    #[test]
    fn table_heading_is_repeated_above_the_rows_of_the_next_page() {
        let row = Block {
            rows: vec![30.0],
            is_solid: true,
            heading: 20.0,
            ..Block::default()
        };
        let head = Block {
            rows: vec![20.0],
            heading: 0.0,
            ..row.clone()
        };
        let blocks = [head, row.clone(), row.clone(), row.clone(), row];
        let pages = paginate(&blocks, &SHEET);
        let parts = pages.parts.iter();
        let parts: Vec<_> = parts.map(|p| (p.page, p.y, p.has_heading)).collect();
        assert_eq!(
            parts,
            [
                (0, 10.0, false),
                (0, 30.0, false),
                (0, 60.0, false),
                (1, 30.0, true),
                (1, 60.0, false),
            ]
        );
    }

    #[test]
    fn long_paragraph_continues_on_the_next_page() {
        assert_eq!(
            places(&[text(12)]),
            [(0, 0, 10.0, 0..10), (0, 1, 10.0, 10..12)]
        );
        // Одиночная строка не остаётся на новой странице.
        assert_eq!(
            places(&[text(11)]),
            [(0, 0, 10.0, 0..9), (0, 1, 10.0, 9..11)]
        );
        // И не остаётся одна внизу старой.
        assert_eq!(
            places(&[text(9), text(3)]),
            [(0, 0, 10.0, 0..9), (1, 1, 10.0, 0..3)]
        );
    }

    #[test]
    fn paragraph_rules_respect_available_space() {
        let solid = Block {
            is_solid: true,
            ..text(5)
        };
        assert_eq!(places(&[text(7), solid])[1], (1, 1, 10.0, 0..5));
        let long = Block {
            is_solid: true,
            ..text(24)
        };
        assert_eq!(
            places(&[long]),
            [
                (0, 0, 10.0, 0..10),
                (0, 1, 10.0, 10..20),
                (0, 2, 10.0, 20..24)
            ]
        );
        let loose = Block {
            allow_widows: true,
            ..text(2)
        };
        assert_eq!(places(&[text(9), loose])[1], (1, 0, 100.0, 0..1));
    }

    #[test]
    fn heading_respects_following_paragraph_rules_and_explicit_breaks() {
        let heading = Block {
            keeps_with_next: true,
            ..text(1)
        };
        let forced = Block {
            breaks_before: true,
            ..text(3)
        };
        assert_eq!(places(&[text(9), heading.clone(), forced])[1].1, 0);
        let parts = places(&[text(7), heading.clone(), text(3)]);
        assert_eq!((parts[1].1, parts[2].1), (1, 1));
        let loose = Block {
            allow_widows: true,
            ..text(3)
        };
        assert_eq!(places(&[text(8), heading, loose])[1].1, 0);
    }

    #[test]
    fn heading_stays_with_its_text() {
        let heading = Block {
            keeps_with_next: true,
            before: 5.0,
            ..text(1)
        };
        let found = places(&[text(8), heading.clone(), text(4)]);
        assert_eq!(found[1], (1, 1, 10.0, 0..1));
        assert_eq!(found[2].1, 1);
        // Цепочка длиннее страницы не зацикливается.
        assert_eq!(paginate(&vec![heading; 40], &SHEET).parts.len(), 40);
    }

    #[test]
    fn breaks_spaces_and_solid_rows() {
        let next = Block {
            breaks_before: true,
            before: 7.0,
            ..text(1)
        };
        assert_eq!(places(&[text(1), next])[1], (1, 1, 17.0, 0..1));
        let spaced = Block {
            after: 4.0,
            ..text(1)
        };
        assert_eq!(places(&[spaced, text(1)])[1].2, 24.0);
        let row = Block {
            rows: vec![30.0],
            is_solid: true,
            ..Block::default()
        };
        assert_eq!(places(&[text(8), row])[1], (1, 1, 10.0, 0..1));
        let tall = Block {
            rows: vec![500.0],
            ..Block::default()
        };
        assert_eq!(paginate(&[tall, text(1)], &SHEET).count, 2);
        assert_eq!(paginate(&[], &SHEET).count, 1);
    }
}
