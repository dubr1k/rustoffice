//! Буквы, собранные в слова и строки по их месту.

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Symbol {
    pub text: String,
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    /// Базовая линия: у букв одной строки она общая.
    pub base: f64,
}

impl Symbol {
    fn size(&self) -> f64 {
        self.bottom - self.top
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Word {
    pub text: String,
    pub left: f64,
    pub right: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Row {
    pub words: Vec<Word>,
    pub top: f64,
    pub bottom: f64,
}

impl Row {
    pub fn size(&self) -> f64 {
        self.bottom - self.top
    }

    pub fn text(&self) -> String {
        let words: Vec<&str> = self.words.iter().map(|own| own.text.as_str()).collect();
        words.join(" ")
    }
}

/// Строки сверху вниз, слова слева направо.
pub(super) fn rows<'s>(letters: impl Iterator<Item = &'s Symbol>) -> Vec<Row> {
    let mut all: Vec<&Symbol> = letters.collect();
    all.sort_by(|a, b| a.base.total_cmp(&b.base));
    let mut output = Vec::new();
    let mut line: Vec<&Symbol> = Vec::new();
    for own in all {
        // Индексы и степени остаются в своей строке.
        let is_new = line
            .last()
            .is_some_and(|last| own.base - last.base > last.size().min(own.size()) * 0.3);
        if is_new {
            output.push(row(&mut line));
        }
        line.push(own);
    }
    if !line.is_empty() {
        output.push(row(&mut line));
    }
    output
}

fn row(line: &mut Vec<&Symbol>) -> Row {
    line.sort_by(|a, b| a.left.total_cmp(&b.left));
    let mut output = Row {
        words: Vec::new(),
        top: f64::INFINITY,
        bottom: f64::NEG_INFINITY,
    };
    for own in line.drain(..) {
        output.top = output.top.min(own.top);
        output.bottom = output.bottom.max(own.bottom);
        match output.words.last_mut() {
            Some(last) if own.left - last.right <= own.size() * 0.18 => {
                last.text.push_str(&own.text);
                last.right = last.right.max(own.right);
            }
            _ => output.words.push(Word {
                text: own.text.clone(),
                left: own.left,
                right: own.right,
            }),
        }
    }
    output
}
