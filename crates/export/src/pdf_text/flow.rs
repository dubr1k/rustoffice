//! Порядок чтения для TXT и DOCX. Если PDF рисует строки попеременно
//! в двух колонках, сначала читаем левую колонку до конца, потом правую.
//! Номера фрагментов самого документа остаются прежними.

use ro_pdf::{Page, Rect, TextFragment};

fn same_row(a: &TextFragment, b: &TextFragment) -> bool {
    (a.rect.y - b.rect.y).abs() < a.rect.height.max(b.rect.height) * 0.5
}

fn prose(text: &str, last: bool) -> bool {
    // Короткие подписи, числа и разбитые строки могут быть ячейками.
    // Для письма справа налево порядок колонок может быть обратным.
    let mut letters = 0;
    for c in text.chars() {
        if c.is_numeric() || c.is_control() {
            return false;
        }
        if c.is_alphabetic() {
            if !matches!(c, 'A'..='Z' | 'a'..='z' | '\u{00c0}'..='\u{024f}' | '\u{0370}'..='\u{052f}')
            {
                return false;
            }
            letters += 1;
        }
    }
    letters >= 12
        && text
            .split_whitespace()
            .filter(|word| word.chars().any(char::is_alphabetic))
            // Последняя строка абзаца может заканчиваться двумя длинными словами.
            .nth(if last && text.ends_with(['.', '!', '?', '…']) {
                1
            } else {
                2
            })
            .is_some()
}

fn columns(pairs: &[[TextFragment; 2]], bounds: Rect) -> bool {
    if pairs.len() < 3 || !bounds.is_finite() {
        return false;
    }
    let [left, right] = &pairs[0];
    let em = left.rect.height;
    let span = right.rect.x - left.rect.x;
    if !(bounds.width * 0.32..=bounds.width * 0.65).contains(&span) || em <= 0. {
        return false;
    }
    let mut previous: Option<[f32; 2]> = None;
    let mut left_end: f32 = 0.;
    let mut right_start = bounds.width;
    for (index, [a, b]) in pairs.iter().enumerate() {
        // Проверяем всю серию пар, чтобы не переставить только часть таблицы.
        for (line, origin) in [(a, left.rect.x), (b, right.rect.x)] {
            let r = line.rect;
            if !r.is_finite()
                || r.x < 0.
                || r.y < 0.
                || r.right() > bounds.width
                || r.bottom() > bounds.height
                || !(em * 0.8..=em * 1.2).contains(&r.height)
                || (r.x - origin).abs() > em
                || r.width < span * 0.4
                || !prose(&line.text, index + 1 == pairs.len())
            {
                return false;
            }
        }
        left_end = left_end.max(a.rect.right());
        right_start = right_start.min(b.rect.x);
        let spacing = em * 0.95..=em * 2.2;
        if (a.rect.y - b.rect.y).abs() > em * 0.25
            || previous.is_some_and(|[l, r]| {
                !spacing.contains(&(a.rect.y - l)) || !spacing.contains(&(b.rect.y - r))
            })
        {
            return false;
        }
        previous = Some([a.rect.y, b.rect.y]);
    }
    right_start - left_end >= em * 1.5
}

pub(crate) fn reading_order(page: &Page) -> String {
    let mut rows = page.text.chunk_by(same_row).peekable();
    let mut at = 0;
    let mut copied = 0;
    let mut text = Vec::new();
    while let Some(row) = rows.next() {
        let start = at;
        at += row.len();
        if row.len() != 2 {
            continue;
        }
        while rows.next_if(|next| next.len() == 2).is_some() {
            at += 2;
        }
        let pairs = page.text[start..at].as_chunks::<2>().0;
        if !columns(pairs, page.bounds()) {
            continue;
        }
        text.extend_from_slice(&page.text[copied..start]);
        text.extend(pairs.iter().map(|[a, _]| a.clone()));
        text.extend(pairs.iter().map(|[_, b]| b.clone()));
        copied = at;
    }
    if copied == 0 {
        return page.plain_text();
    }
    // Результат собирает сама модель со всеми её правилами для заголовков,
    // удалённых строк, переводов строк и принятого распознавания.
    text.extend_from_slice(&page.text[copied..]);
    Page {
        text,
        ocr: page.ocr.clone(),
        ..Page::default()
    }
    .plain_text()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_pdf::{OcrLayer, OcrWord};

    fn fragment(x: f32, y: f32, text: &str) -> TextFragment {
        TextFragment {
            rect: Rect::new(x, y, 170., 14.),
            text: text.to_owned(),
        }
    }

    fn columns_page() -> Page {
        Page {
            width: 595.,
            height: 842.,
            text: vec![
                fragment(55., 44., "Заголовок\n\nПодзаголовок"),
                fragment(55., 110., "У каменного моста"),
                fragment(314., 110., "На другом берегу"),
                fragment(55., 130., "мы увидели лодку."),
                fragment(314., 130., "за сосновым лесом"),
                fragment(55., 150., "Она стояла у воды."),
                fragment(314., 150., "начиналась тропа."),
                fragment(55., 180., "Примечание"),
            ],
            ..Page::default()
        }
    }

    #[test]
    fn flow_preserves_headings_blank_lines_footers_and_ocr() {
        let mut page = columns_page();
        let word = |text: &str, line| OcrWord {
            text: text.to_owned(),
            rect: Rect::new(44., 200., 30., 10.),
            line,
            confidence: 99.,
            corrected: false,
        };
        page.ocr.push(OcrLayer {
            words: vec![word("Текст", 1), word("скана", 1), word("проверен", 2)],
            ..Default::default()
        });
        let original = page.clone();
        let expected = "Заголовок\n\nПодзаголовок\nУ каменного моста\nмы увидели лодку.\nОна стояла у воды.\nНа другом берегу\nза сосновым лесом\nначиналась тропа.\nПримечание\nТекст скана\nпроверен";
        assert_eq!(reading_order(&page), expected);
        assert_eq!(page, original);
    }

    #[test]
    fn flow_keeps_separate_sections_in_place() {
        let mut page = columns_page();
        let other = page
            .text
            .iter()
            .cloned()
            .map(|mut line| {
                line.rect.y += 230.;
                line.text = line.text.replace("Заголовок", "Вторая часть");
                line
            })
            .collect::<Vec<_>>();
        let first = reading_order(&page);
        page.text.extend(other);
        let second = first.replace("Заголовок", "Вторая часть");
        assert_eq!(reading_order(&page), format!("{first}\n{second}"));
    }

    #[test]
    fn flow_leaves_uncertain_rows_as_drawn() {
        for text in [
            "A",
            "краткая подпись",
            "начиналась тропа.",
            "Цена за упаковку 120 руб.",
            "12345",
            "",
        ] {
            let mut page = columns_page();
            page.text[4].text = text.to_owned();
            assert_eq!(reading_order(&page), page.plain_text());
        }
        for rect in [
            Rect::new(90., 130., 170., 14.),
            Rect::new(55., 130., 255., 14.),
            Rect::new(55., 130., 40., 14.),
            Rect::new(55., 130., 170., 30.),
            Rect::new(55., 130., f32::NAN, 14.),
        ] {
            let mut page = columns_page();
            page.text[3].rect = rect;
            assert_eq!(reading_order(&page), page.plain_text());
        }
        let mut page = columns_page();
        page.text.truncate(5);
        assert_eq!(reading_order(&page), page.plain_text());
    }
}
