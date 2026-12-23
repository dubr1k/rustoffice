use std::ops::Range;

use super::Order;

/// Переносит замену участка текста через чужую замену.
///
/// Своя правка меняет `range` на текст длиной `len`, чужая успела заменить
/// `over` текстом длиной `inserted`. Возвращает участки, которые нужно
/// заменить по порядку, и признак: сюда ставится свой текст, а не пустота.
/// Чужой новый текст остаётся на месте.
pub fn splice(
    range: &Range<usize>,
    len: usize,
    over: &Range<usize>,
    inserted: usize,
    order: Order,
) -> Vec<(Range<usize>, bool)> {
    let (is_point, is_over_point) = (range.is_empty(), over.is_empty());
    let shift = |at: usize| at - over.end + over.start + inserted;
    let is_tie = is_point && is_over_point && range.start == over.start;
    let is_before = match is_tie {
        true => order == Order::First,
        // Вставка у начала чужого удаления остаётся перед ним.
        false => range.end <= over.start,
    };
    if is_before {
        return vec![(range.clone(), true)];
    }
    if range.start >= over.end {
        return vec![(shift(range.start)..shift(range.end), true)];
    }
    // Участки пересекаются: удаляется то, что осталось от своего.
    let left = over.start.saturating_sub(range.start);
    let right = range.end.saturating_sub(over.end);
    let goes_first = range.start < over.start || range.start == over.start && order == Order::First;
    let mut output = Vec::new();
    if inserted == 0 {
        let start = range.start.min(over.start);
        output.push((start..start + left + right, true));
    } else if goes_first {
        output.push((range.start..range.start + left, true));
        if right > 0 {
            let start = range.start + len + inserted;
            output.push((start..start + right, false));
        }
    } else {
        let start = over.start + inserted;
        output.push((start..start + right, true));
    }
    output.retain(|(range, has_text)| !range.is_empty() || *has_text && len > 0);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Обе стороны правят одну строку по-своему и сходятся.
    fn meet(text: &str, one: (Range<usize>, &str), two: (Range<usize>, &str)) -> String {
        let apply = |text: &str, (range, with): &(Range<usize>, &str)| {
            let mut text = text.to_owned();
            text.replace_range(range.clone(), with);
            text
        };
        let carried =
            |text: String, own: &(Range<usize>, &str), over: &(Range<usize>, &str), order| {
                let parts = splice(&own.0, own.1.len(), &over.0, over.1.len(), order);
                parts.into_iter().fold(text, |text, (range, has_text)| {
                    apply(&text, &(range, if has_text { own.1 } else { "" }))
                })
            };
        let left = carried(apply(text, &one), &two, &one, Order::Second);
        let right = carried(apply(text, &two), &one, &two, Order::First);
        assert_eq!(left, right, "{text}: {one:?} и {two:?}");
        left
    }

    #[test]
    fn both_sides_come_to_one_text() {
        assert_eq!(meet("abcd", (1..1, "X"), (3..3, "Y")), "aXbcYd");
        assert_eq!(meet("abcd", (2..2, "X"), (2..2, "Y")), "abXYcd");
        assert_eq!(meet("abcd", (0..4, ""), (2..2, "Y")), "Y");
        assert_eq!(meet("abcd", (0..3, "X"), (2..4, "Y")), "XY");
    }

    #[test]
    fn every_pair_of_changes_converges() {
        let texts = ["", "X", "YZ"];
        let ranges: Vec<Range<usize>> = (0..=4)
            .flat_map(|start| (start..=4).map(move |end| start..end))
            .collect();
        for one in &ranges {
            for two in &ranges {
                for (with, other) in texts.iter().flat_map(|a| texts.map(|b| (*a, b))) {
                    meet("abcd", (one.clone(), with), (two.clone(), other));
                }
            }
        }
    }
}
