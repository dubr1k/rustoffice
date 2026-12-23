//! Сопоставление нового содержимого абзаца с исходным.

use std::ops::Range;

use ro_writer::{Fragment, OBJECT, TextFormat};

/// Участок, который сохранился или был заменён.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Step {
    pub old: Range<usize>,
    pub new: Range<usize>,
    pub kept: bool,
}

/// Предел таблицы сравнения слов. Больший участок заменяется целиком.
const MAX_CELLS: usize = 4_000_000;

/// Символ вместе с тем, что отличает его от такого же рядом.
#[derive(Clone, Copy)]
struct Symbol<'a> {
    at: usize,
    symbol: char,
    format: &'a TextFormat,
    object: Option<u32>,
}

impl Symbol<'_> {
    fn end(&self) -> usize {
        self.at + self.symbol.len_utf8()
    }

    fn same_text(&self, other: &Self) -> bool {
        // Новый объект не имеет исходного номера и ничему не равен.
        self.symbol == other.symbol
            && (self.symbol != OBJECT || (self.object.is_some() && self.object == other.object))
    }

    fn same(&self, other: &Self) -> bool {
        self.same_text(other) && self.format == other.format
    }
}

fn symbols(content: &Fragment) -> Vec<Symbol<'_>> {
    let mut runs = content.runs().iter();
    let mut objects = content.objects().iter();
    let mut output: Vec<Symbol> = Vec::with_capacity(content.len());
    let mut run = runs.next();
    let mut end = run.map_or(0, |run| run.len);
    for (at, symbol) in content.text().char_indices() {
        while at >= end {
            let Some(next) = runs.next() else { break };
            end += next.len;
            run = Some(next);
        }
        let Some(run) = run else { break };
        let object = if symbol == OBJECT {
            objects.next().and_then(|object| object.origin)
        } else {
            None
        };
        output.push(Symbol {
            at,
            symbol,
            format: &run.format,
            object,
        });
    }
    output
}

pub(super) fn align(old: &Fragment, new: &Fragment) -> Vec<Step> {
    let (a, b) = (symbols(old), symbols(new));
    let prefix = a.iter().zip(&b).take_while(|(a, b)| a.same(b)).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(a, b)| a.same(b))
        .count();
    let mut steps = Steps::default();
    let middle_a = &a[prefix..a.len() - suffix];
    let middle_b = &b[prefix..b.len() - suffix];
    steps.keep(&a[..prefix], &b[..prefix]);
    compare(middle_a, middle_b, &mut steps);
    steps.keep(&a[a.len() - suffix..], &b[b.len() - suffix..]);
    steps.output
}

#[derive(Default)]
struct Steps {
    output: Vec<Step>,
    old: usize,
    new: usize,
}

impl Steps {
    fn push(&mut self, old: usize, new: usize, kept: bool) {
        if old == self.old && new == self.new {
            return;
        }
        let step = Step {
            old: self.old..old,
            new: self.new..new,
            kept,
        };
        (self.old, self.new) = (old, new);
        match self.output.last_mut() {
            Some(last) if last.kept == kept => {
                last.old.end = old;
                last.new.end = new;
            }
            _ => self.output.push(step),
        }
    }

    fn keep(&mut self, a: &[Symbol], b: &[Symbol]) {
        if let (Some(last_a), Some(last_b)) = (a.last(), b.last()) {
            self.push(last_a.end(), last_b.end(), true);
        }
    }

    fn change(&mut self, a: &[Symbol], b: &[Symbol]) {
        let old = a.last().map_or(self.old, Symbol::end);
        let new = b.last().map_or(self.new, Symbol::end);
        self.push(old, new, false);
    }
}

/// Делит символы на слова. Остальные символы стоят отдельно.
fn words<'a, 'b>(symbols: &'b [Symbol<'a>]) -> Vec<&'b [Symbol<'a>]> {
    symbols
        .chunk_by(|a, b| a.symbol.is_alphanumeric() && b.symbol.is_alphanumeric())
        .collect()
}

fn same_word(a: &[Symbol], b: &[Symbol]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.same_text(b))
}

fn compare(a: &[Symbol], b: &[Symbol], steps: &mut Steps) {
    let (a, b) = (words(a), words(b));
    let width = b.len() + 1;
    if (a.len() + 1).saturating_mul(width) > MAX_CELLS {
        steps.change(&a.concat(), &b.concat());
        return;
    }
    // Длина наибольшей общей последовательности для каждой пары хвостов.
    let mut common = vec![0u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            common[i * width + j] = if same_word(a[i], b[j]) {
                common[(i + 1) * width + j + 1] + 1
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && same_word(a[i], b[j]) {
            steps.keep(a[i], b[j]);
            i += 1;
            j += 1;
        } else if j == b.len()
            || (i < a.len() && common[(i + 1) * width + j] >= common[i * width + j + 1])
        {
            steps.change(a[i], &[]);
            i += 1;
        } else {
            steps.change(&[], b[j]);
            j += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Fragment {
        Fragment::plain(text, TextFormat::default())
    }

    fn changed(old: &str, new: &str) -> Vec<(String, String)> {
        let steps = align(&plain(old), &plain(new));
        let mut rebuilt = String::new();
        for step in &steps {
            rebuilt.push_str(&new[step.new.clone()]);
            if step.kept {
                assert_eq!(old[step.old.clone()], new[step.new.clone()]);
            }
        }
        assert_eq!(rebuilt, new);
        assert_eq!(steps.last().map_or(0, |step| step.old.end), old.len());
        steps
            .iter()
            .filter(|step| !step.kept)
            .map(|step| (old[step.old.clone()].into(), new[step.new.clone()].into()))
            .collect()
    }

    #[test]
    fn finds_smallest_changes() {
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(changed("за Июнь года", "за Июль года"), [pair("н", "л")]);
        assert_eq!(
            changed("один два три четыре", "раз два три пять"),
            [pair("один", "раз"), pair("четыре", "пять")]
        );
        assert_eq!(changed("", "текст"), [pair("", "текст")]);
        assert_eq!(changed("текст", ""), [pair("текст", "")]);
        assert!(changed("то же", "то же").is_empty());
    }
}
