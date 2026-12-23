//! Сравнение двух последовательностей. Что в них лежит, решает вызывающий:
//! слова абзаца, абзацы документа или строки таблицы.

mod words;

use std::collections::HashMap;
use std::hash::Hash;
use std::ops::Range;

pub use words::words;

/// Участок, который сохранился или был заменён. У замены может не быть старой
/// или новой части.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub old: Range<usize>,
    pub new: Range<usize>,
    pub is_same: bool,
}

/// Таблица сравнения больше этого размера заметно задержала бы работу.
const MAX_TABLE: usize = 4_000_000;

/// Превращает старую последовательность в новую. Участки идут по порядку и
/// покрывают обе целиком.
pub fn compare<T: Eq + Hash>(old: &[T], new: &[T]) -> Vec<Step> {
    let mut pairs = Vec::new();
    matched(old, new, (0, 0), &mut pairs);
    let mut output: Vec<Step> = Vec::new();
    let (mut i, mut j) = (0, 0);
    pairs.push((old.len(), new.len()));
    for (a, b) in pairs {
        if i < a || j < b {
            output.push(Step {
                old: i..a,
                new: j..b,
                is_same: false,
            });
        }
        if a == old.len() || b == new.len() {
            break;
        }
        match output.last_mut() {
            Some(last) if last.is_same => {
                last.old.end = a + 1;
                last.new.end = b + 1;
            }
            _ => output.push(Step {
                old: a..a + 1,
                new: b..b + 1,
                is_same: true,
            }),
        }
        (i, j) = (a + 1, b + 1);
    }
    output
}

type Pairs = Vec<(usize, usize)>;

fn matched<T: Eq + Hash>(old: &[T], new: &[T], at: (usize, usize), output: &mut Pairs) {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    output.extend((0..start).map(|index| (at.0 + index, at.1 + index)));
    let (old, new) = (&old[start..], &new[start..]);
    let ends = old.iter().rev().zip(new.iter().rev());
    let end = ends.take_while(|(a, b)| a == b).count();
    let (old, new) = (&old[..old.len() - end], &new[..new.len() - end]);
    let at = (at.0 + start, at.1 + start);
    if !old.is_empty() && !new.is_empty() {
        match old.len().saturating_mul(new.len()) <= MAX_TABLE {
            true => longest(old, new, at, output),
            false => between_anchors(old, new, at, output),
        }
    }
    let at = (at.0 + old.len(), at.1 + new.len());
    output.extend((0..end).map(|index| (at.0 + index, at.1 + index)));
}

/// Наибольшая общая последовательность.
fn longest<T: Eq>(old: &[T], new: &[T], at: (usize, usize), output: &mut Pairs) {
    let width = new.len() + 1;
    let mut table = vec![0u32; (old.len() + 1) * width];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            table[i * width + j] = match old[i] == new[j] {
                true => table[(i + 1) * width + j + 1] + 1,
                false => table[(i + 1) * width + j].max(table[i * width + j + 1]),
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            output.push((at.0 + i, at.1 + j));
            (i, j) = (i + 1, j + 1);
        } else if table[(i + 1) * width + j] >= table[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
}

/// Большие последовательности делятся там, где обе содержат один и тот же
/// неповторимый элемент.
fn between_anchors<T: Eq + Hash>(old: &[T], new: &[T], at: (usize, usize), output: &mut Pairs) {
    let mut known: HashMap<&T, [Option<usize>; 2]> = HashMap::new();
    let mut repeated = std::collections::HashSet::new();
    for (side, items) in [old, new].into_iter().enumerate() {
        for (index, item) in items.iter().enumerate() {
            let place = &mut known.entry(item).or_default()[side];
            if place.replace(index).is_some() {
                repeated.insert(item);
            }
        }
    }
    let mut anchors: Pairs = known
        .iter()
        .filter(|(item, _)| !repeated.contains(*item))
        .filter_map(|(_, places)| Some((places[0]?, places[1]?)))
        .collect();
    anchors.sort_unstable();
    let mut from = (0, 0);
    for (a, b) in rising(&anchors) {
        let place = (at.0 + from.0, at.1 + from.1);
        matched(&old[from.0..a], &new[from.1..b], place, output);
        output.push((at.0 + a, at.1 + b));
        from = (a + 1, b + 1);
    }
    // Без общих неповторимых элементов участок заменяется целиком.
    if from != (0, 0) {
        let place = (at.0 + from.0, at.1 + from.1);
        matched(&old[from.0..], &new[from.1..], place, output);
    }
}

/// Самая длинная цепочка, в которой растут оба номера.
fn rising(pairs: &[(usize, usize)]) -> Pairs {
    let mut ends: Vec<usize> = Vec::new();
    let mut before = vec![None; pairs.len()];
    for (index, (_, new)) in pairs.iter().enumerate() {
        let length = ends.partition_point(|end| pairs[*end].1 < *new);
        before[index] = length.checked_sub(1).map(|length| ends[length]);
        match ends.get_mut(length) {
            Some(end) => *end = index,
            None => ends.push(index),
        }
    }
    let mut output = Vec::new();
    let mut next = ends.last().copied();
    while let Some(index) = next {
        output.push(pairs[index]);
        next = before[index];
    }
    output.reverse();
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covers(old: &[u32], new: &[u32]) -> usize {
        let steps = compare(old, new);
        let (mut i, mut j, mut same) = (0, 0, 0);
        for step in &steps {
            assert_eq!((step.old.start, step.new.start), (i, j));
            (i, j) = (step.old.end, step.new.end);
            if step.is_same {
                assert_eq!(old[step.old.clone()], new[step.new.clone()]);
                same += step.old.len();
            }
        }
        assert_eq!((i, j), (old.len(), new.len()));
        same
    }

    #[test]
    fn steps_cover_both_sides() {
        assert_eq!(covers(&[], &[]), 0);
        assert_eq!(covers(&[1, 2, 3], &[1, 2, 3]), 3);
        assert_eq!(covers(&[1, 2, 3, 4], &[1, 3, 5, 4]), 3);
        assert_eq!(covers(&[1], &[]), 0);
    }

    #[test]
    fn long_sequences_are_split_at_unique_items() {
        let old: Vec<u32> = (0..5000).collect();
        let mut new: Vec<u32> = (0..5000).filter(|item| item % 100 != 7).collect();
        new.insert(0, 9999);
        new.push(9998);
        assert_eq!(covers(&old, &new), 4950);
    }
}
