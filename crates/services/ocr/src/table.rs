//! Разбор таблицы, которую печатает Tesseract.

/// Слово с рамкой в точках изображения.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
    pub confidence: f32,
    /// Номер строки с нуля.
    pub line: u32,
}

/// Столбцы: уровень, страница, блок, абзац, строка, слово, четыре стороны
/// рамки, уверенность, текст. Слова имеют уровень 5.
pub(crate) fn parse(text: &str) -> Vec<Word> {
    let mut line = 0;
    let mut place = None;
    let mut words = Vec::new();
    for row in text.lines() {
        let cells: Vec<&str> = row.splitn(12, '\t').collect();
        let [
            level,
            page,
            block,
            paragraph,
            number,
            _,
            left,
            top,
            width,
            height,
            confidence,
            text,
        ] = cells[..]
        else {
            continue;
        };
        let text = text.trim();
        if level != "5" || text.is_empty() {
            continue;
        }
        let side = |cell: &str| cell.parse::<u32>().ok();
        let (Some(left), Some(top), Some(width), Some(height)) =
            (side(left), side(top), side(width), side(height))
        else {
            continue;
        };
        let current = [page, block, paragraph, number].map(str::to_owned);
        if let Some(previous) = place.replace(current.clone())
            && previous != current
        {
            line += 1;
        }
        words.push(Word {
            text: text.to_owned(),
            left,
            top,
            width,
            height,
            confidence: confidence.parse().unwrap_or(0.0_f32).clamp(0.0, 100.0),
            line,
        });
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_words_and_counts_lines() {
        let table = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
            4\t1\t1\t1\t1\t0\t0\t0\t9\t9\t-1\t\n\
            5\t1\t1\t1\t1\t1\t10\t20\t30\t40\t96.5\tИтог:\n\
            5\t1\t1\t1\t1\t2\t50\t20\t30\t40\t90\t50\n\
            5\t1\t1\t1\t2\t1\t10\t70\t30\t40\t12\tslовo\n\
            5\t1\t2\t1\t1\t1\t-1\t70\t30\t40\t12\tбитая\n\
            5\t1\t2\t1\t1\t2\t1\t70\t30\t40\t-1\t \n";
        let words = parse(table);
        let lines: Vec<_> = words.iter().map(|word| (&*word.text, word.line)).collect();
        assert_eq!(lines, [("Итог:", 0), ("50", 0), ("slовo", 1)]);
        assert_eq!((words[0].left, words[0].height), (10, 40));
        assert_eq!(words[0].confidence, 96.5);
    }
}
