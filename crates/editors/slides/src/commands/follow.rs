//! Анимация по абзацам следует за текстом.

use crate::{Effect, Part, Presentation, TextParagraph, TextPlace};

impl Presentation {
    /// Эффекты слайда после замены `count` абзацев фигуры, начиная с `first`.
    /// `None` — анимация не меняется.
    pub(super) fn follow_text(
        &self,
        place: TextPlace,
        first: usize,
        count: usize,
        with: &[TextParagraph],
    ) -> Option<Vec<Effect>> {
        let slide = self.slide(place.slide).ok()?;
        let is_own = |effect: &Effect| {
            effect.shape == place.shape && matches!(effect.part, Part::Paragraphs(..))
        };
        let is_free = place.cell.is_some() || with.len() == count;
        if is_free || !slide.effects.iter().any(is_own) {
            return None;
        }
        let before = self.paragraphs(place).ok()?;
        let places = matched(before.get(first..first + count)?, with);
        let moved = |at: usize| match at.checked_sub(first) {
            None => Some(at),
            Some(inner) if inner < count => places[inner].map(|to| first + to),
            Some(_) => Some(at - count + with.len()),
        };
        let effects = slide.effects.iter().filter_map(|effect| {
            let own = (effect.shape == place.shape).then_some(effect.part);
            let Some(Part::Paragraphs(from, to)) = own else {
                return Some(effect.clone());
            };
            let last = (to as usize).min(before.len().saturating_sub(1));
            if from as usize > last {
                // Файл сослался мимо текста: переносить нечего.
                return Some(effect.clone());
            }
            let mut left = (from as usize..=last).filter_map(moved);
            let start = left.next()?;
            let end = left.next_back().unwrap_or(start);
            Some(Effect {
                part: Part::Paragraphs(start as u32, end as u32),
                ..effect.clone()
            })
        });
        let effects: Vec<Effect> = effects.collect();
        (effects != slide.effects).then_some(effects)
    }
}

/// Для каждого прежнего абзаца — новый, в который перешёл его текст. Два
/// прежних в один не попадают: у пункта списка один эффект.
fn matched(old: &[TextParagraph], new: &[TextParagraph]) -> Vec<Option<usize>> {
    let text = |lines: &[TextParagraph]| -> Vec<String> {
        lines.iter().map(TextParagraph::text).collect()
    };
    let (old, new) = (text(old), text(new));
    // Обычно меняется середина, а начало и конец остаются.
    let same = |pairs: &mut dyn Iterator<Item = (&String, &String)>| {
        pairs.take_while(|(old, new)| old == new).count()
    };
    let head = same(&mut old.iter().zip(&new));
    let tail = same(&mut old[head..].iter().rev().zip(new[head..].iter().rev()));
    let (old_end, new_end) = (old.len() - tail, new.len() - tail);
    let mut next = head;
    let place = |(at, line): (usize, &String)| {
        if at < head {
            return Some(at);
        }
        if at >= old_end {
            return Some(at - old_end + new_end);
        }
        let scores = (next..new_end).map(|to| (likeness(line, &new[to]), to));
        let best = scores
            .filter(|(score, _)| *score > 0)
            .max_by_key(|(score, to)| (*score, std::cmp::Reverse(*to)));
        // Полностью переписанный абзац остаётся на своём месте.
        let found = best.map(|(_, to)| to);
        let found = found.or((next..new_end).contains(&at).then_some(at))?;
        next = found + 1;
        Some(found)
    };
    old.iter().enumerate().map(place).collect()
}

/// Сколько символов совпадает в начале и в конце.
fn likeness(a: &str, b: &str) -> usize {
    let head = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
    let tail = a.chars().rev().zip(b.chars().rev());
    let tail = tail.take_while(|(a, b)| a == b).count();
    let shorter = a.chars().count().min(b.chars().count());
    (head + tail).min(shorter)
}
