//! Образцы поиска Word: обычные со знаками `^p` и подстановочные.

use ro_basic::Fault;

/// Столько сравнений хватает большому документу, но не бесконечному перебору.
const BUDGET: usize = 50_000_000;
const MAX_GROUPS: usize = 9;

#[derive(Debug, Clone, PartialEq)]
enum One {
    Any,
    Char(char),
    Digit,
    Letter,
    Space,
    /// Перечень `[a-z!]` и признак отрицания.
    Set(Vec<(char, char)>, bool),
}

#[derive(Debug, Clone, PartialEq)]
enum Step {
    Repeat {
        one: One,
        min: usize,
        max: usize,
        /// Берёт как можно меньше: так ведут себя `*` и `@`.
        is_lazy: bool,
    },
    Open(usize),
    Close(usize),
    WordStart,
    WordEnd,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Pattern {
    steps: Vec<Step>,
    matches_case: bool,
    is_word: bool,
}

/// Найденный отрезок и его части в скобках.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Found {
    pub range: (usize, usize),
    pub groups: Vec<(usize, usize)>,
}

fn folded(own: char) -> char {
    own.to_lowercase().next().unwrap_or(own)
}

fn is_letter(own: char) -> bool {
    own.is_alphanumeric() || own == '_'
}

fn single(one: One) -> Step {
    Step::Repeat {
        one,
        min: 1,
        max: 1,
        is_lazy: false,
    }
}

/// Знак после `^` в строке поиска или замены.
pub(super) fn special(own: char) -> Option<char> {
    Some(match own {
        'p' => '\r',
        't' => '\t',
        'l' => '\u{b}',
        's' => '\u{a0}',
        '~' => '\u{2011}',
        '-' => '\u{ad}',
        '+' => '—',
        '=' => '–',
        '^' => '^',
        _ => return None,
    })
}

/// Код знака после `^`: `^13`, `^0160`.
pub(super) fn coded(own: &[char]) -> Option<(char, usize)> {
    let digits: String = own
        .iter()
        .take(5)
        .take_while(|own| own.is_ascii_digit())
        .collect();
    let code = digits.parse::<u32>().ok()?;
    let own = match code {
        11 => '\u{b}',
        13 => '\r',
        _ => char::from_u32(code).filter(|own| *own >= ' ' || *own == '\t')?,
    };
    Some((own, digits.len()))
}

impl Pattern {
    /// Обычная строка поиска.
    pub fn plain(text: &str, matches_case: bool, is_word: bool) -> Self {
        let text: Vec<char> = text
            .replace("\r\n", "\r")
            .replace('\n', "\r")
            .chars()
            .collect();
        let mut steps = Vec::new();
        let mut at = 0;
        while let Some(own) = text.get(at) {
            at += 1;
            if *own != '^' {
                steps.push(single(One::Char(*own)));
                continue;
            }
            if let Some((own, size)) = coded(&text[at..]) {
                steps.push(single(One::Char(own)));
                at += size;
                continue;
            }
            let Some(next) = text.get(at) else {
                steps.push(single(One::Char('^')));
                break;
            };
            at += 1;
            let step = match next {
                '?' => single(One::Any),
                '#' => single(One::Digit),
                '$' => single(One::Letter),
                'w' => Step::Repeat {
                    one: One::Space,
                    min: 1,
                    max: usize::MAX,
                    is_lazy: false,
                },
                own => match special(own.to_ascii_lowercase()) {
                    Some(own) => single(One::Char(own)),
                    None => {
                        steps.push(single(One::Char('^')));
                        single(One::Char(*own))
                    }
                },
            };
            steps.push(step);
        }
        Self {
            steps,
            matches_case,
            is_word,
        }
    }

    /// Подстановочные знаки. Регистр в них Word различает всегда.
    pub fn wild(text: &str) -> Result<Self, Fault> {
        let text: Vec<char> = text.chars().collect();
        let mut steps: Vec<Step> = Vec::new();
        let (mut at, mut groups) = (0, 0);
        let mut open = Vec::new();
        let repeated =
            |steps: &mut Vec<Step>, from: usize, to: usize, lazy: bool| match steps.last_mut() {
                Some(Step::Repeat {
                    min, max, is_lazy, ..
                }) if (*min, *max) == (1, 1) => {
                    (*min, *max, *is_lazy) = (from, to, lazy);
                    Ok(())
                }
                _ => Err(Fault::ARGUMENT),
            };
        while let Some(own) = text.get(at) {
            at += 1;
            match own {
                '?' => steps.push(single(One::Any)),
                '*' => steps.push(Step::Repeat {
                    one: One::Any,
                    min: 0,
                    max: usize::MAX,
                    is_lazy: true,
                }),
                '@' => repeated(&mut steps, 1, usize::MAX, true)?,
                '<' => steps.push(Step::WordStart),
                '>' => steps.push(Step::WordEnd),
                '(' => {
                    if groups == MAX_GROUPS {
                        return Err(Fault::ARGUMENT);
                    }
                    open.push(groups);
                    steps.push(Step::Open(groups));
                    groups += 1;
                }
                ')' => steps.push(Step::Close(open.pop().ok_or(Fault::ARGUMENT)?)),
                '{' => {
                    let size = text[at..].iter().position(|own| *own == '}');
                    let size = size.ok_or(Fault::ARGUMENT)?;
                    let inside: String = text[at..at + size].iter().collect();
                    at += size + 1;
                    // Разделитель зависит от языка системы.
                    let (from, to) = match inside.split_once([',', ';']) {
                        Some((from, to)) => (from.trim().to_owned(), Some(to.trim().to_owned())),
                        None => (inside.trim().to_owned(), None),
                    };
                    let number = |own: &str| own.parse::<usize>().map_err(|_| Fault::ARGUMENT);
                    let from = number(&from)?;
                    let to = match to.as_deref() {
                        None => from,
                        Some("") => usize::MAX,
                        Some(own) => number(own)?,
                    };
                    if to < from.max(1) {
                        return Err(Fault::ARGUMENT);
                    }
                    repeated(&mut steps, from, to, false)?;
                }
                '[' => {
                    let is_not = text.get(at) == Some(&'!');
                    at += usize::from(is_not);
                    let mut set = Vec::new();
                    loop {
                        let mut own = *text.get(at).ok_or(Fault::ARGUMENT)?;
                        at += 1;
                        match own {
                            ']' if !set.is_empty() => break,
                            '\\' => {
                                own = *text.get(at).ok_or(Fault::ARGUMENT)?;
                                at += 1;
                            }
                            '^' => {
                                if let Some((code, size)) = coded(&text[at..]) {
                                    own = code;
                                    at += size;
                                }
                            }
                            _ => {}
                        }
                        let is_range = text.get(at) == Some(&'-')
                            && text.get(at + 1).is_some_and(|own| *own != ']');
                        match is_range {
                            true => {
                                set.push((own, text[at + 1]));
                                at += 2;
                            }
                            false => set.push((own, own)),
                        }
                    }
                    steps.push(single(One::Set(set, is_not)));
                }
                '\\' => {
                    let own = text.get(at).ok_or(Fault::ARGUMENT)?;
                    at += 1;
                    steps.push(single(One::Char(*own)));
                }
                '^' => {
                    if let Some((own, size)) = coded(&text[at..]) {
                        at += size;
                        steps.push(single(One::Char(own)));
                    } else {
                        // `^p` с подстановочными знаками Word не принимает,
                        // но смысл его однозначен.
                        let own = text.get(at).and_then(|own| special(*own));
                        steps.push(single(One::Char(own.ok_or(Fault::ARGUMENT)?)));
                        at += 1;
                    }
                }
                own => steps.push(single(One::Char(*own))),
            }
        }
        match open.is_empty() {
            true => Ok(Self {
                steps,
                matches_case: true,
                is_word: false,
            }),
            false => Err(Fault::ARGUMENT),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// Может ли найденное занять несколько абзацев.
    pub fn crosses(&self) -> bool {
        self.steps.iter().any(|step| match step {
            Step::Repeat { one, max, .. } => match one {
                One::Char(own) => *own == '\r',
                One::Set(..) => *max > 1,
                One::Any => true,
                One::Space | One::Digit | One::Letter => false,
            },
            _ => false,
        })
    }

    fn accepts(&self, one: &One, own: char) -> bool {
        match one {
            One::Any => true,
            One::Char(known) if self.matches_case => *known == own,
            One::Char(known) => folded(*known) == folded(own),
            One::Digit => own.is_ascii_digit(),
            One::Letter => own.is_alphabetic(),
            One::Space => own != '\r' && own.is_whitespace(),
            One::Set(set, is_not) => {
                set.iter().any(|(from, to)| (*from..=*to).contains(&own)) != *is_not
            }
        }
    }

    fn run(
        &self,
        text: &[char],
        at: usize,
        step: usize,
        groups: &mut Vec<(usize, usize)>,
        budget: &mut usize,
    ) -> Result<Option<usize>, Fault> {
        *budget = budget.checked_sub(1).ok_or(Fault::MEMORY)?;
        let is_word = |at: Option<usize>| {
            at.and_then(|at| text.get(at))
                .is_some_and(|own| is_letter(*own))
        };
        match self.steps.get(step) {
            None => Ok(Some(at)),
            Some(Step::WordStart) => match !is_word(at.checked_sub(1)) && is_word(Some(at)) {
                true => self.run(text, at, step + 1, groups, budget),
                false => Ok(None),
            },
            Some(Step::WordEnd) => match is_word(at.checked_sub(1)) && !is_word(Some(at)) {
                true => self.run(text, at, step + 1, groups, budget),
                false => Ok(None),
            },
            Some(Step::Open(own) | Step::Close(own)) => {
                if groups.len() <= *own {
                    groups.resize(own + 1, (0, 0));
                }
                let known = groups[*own];
                match self.steps[step] {
                    Step::Open(_) => groups[*own].0 = at,
                    _ => groups[*own].1 = at,
                }
                let done = self.run(text, at, step + 1, groups, budget)?;
                if done.is_none() {
                    groups[*own] = known;
                }
                Ok(done)
            }
            Some(Step::Repeat {
                one,
                min,
                max,
                is_lazy,
            }) => {
                let accepts = |at: usize| text.get(at).is_some_and(|own| self.accepts(one, *own));
                let mut count = 0;
                while count < *min {
                    if !accepts(at + count) {
                        return Ok(None);
                    }
                    count += 1;
                }
                if *is_lazy {
                    loop {
                        let done = self.run(text, at + count, step + 1, groups, budget)?;
                        if done.is_some() || count >= *max || !accepts(at + count) {
                            return Ok(done);
                        }
                        count += 1;
                    }
                }
                while count < *max && accepts(at + count) {
                    count += 1;
                    *budget = budget.checked_sub(1).ok_or(Fault::MEMORY)?;
                }
                loop {
                    let done = self.run(text, at + count, step + 1, groups, budget)?;
                    if done.is_some() || count == *min {
                        return Ok(done);
                    }
                    count -= 1;
                }
            }
        }
    }

    /// Все непересекающиеся вхождения не ближе `from`. `only_first` — хватит
    /// одного.
    pub fn find(&self, text: &[char], only_first: bool) -> Result<Vec<Found>, Fault> {
        let mut budget = BUDGET;
        let mut output = Vec::new();
        let mut at = 0;
        while at < text.len() {
            let mut groups = Vec::new();
            let end = self.run(text, at, 0, &mut groups, &mut budget)?;
            let is_edge = |own: Option<&char>| own.is_none_or(|own| !is_letter(*own));
            let end = end.filter(|end| {
                let before = at.checked_sub(1).and_then(|at| text.get(at));
                *end > at && (!self.is_word || (is_edge(before) && is_edge(text.get(*end))))
            });
            match end {
                Some(end) => {
                    output.push(Found {
                        range: (at, end),
                        groups,
                    });
                    if only_first {
                        break;
                    }
                    at = end;
                }
                None => at += 1,
            }
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(pattern: &Pattern, text: &str) -> Vec<String> {
        let text: Vec<char> = text.chars().collect();
        let found = pattern.find(&text, false).unwrap();
        let own = found.into_iter();
        own.map(|own| text[own.range.0..own.range.1].iter().collect())
            .collect()
    }

    #[test]
    fn plain_search_knows_special_signs() {
        assert_eq!(
            all(&Pattern::plain("Да", false, false), "да ДА еда"),
            ["да", "ДА", "да"]
        );
        assert_eq!(all(&Pattern::plain("да", false, true), "да еда"), ["да"]);
        assert_eq!(
            all(&Pattern::plain("^p^p", false, false), "a\r\rb"),
            ["\r\r"]
        );
        assert_eq!(all(&Pattern::plain("^#^w", false, false), "1  2"), ["1  "]);
        assert_eq!(all(&Pattern::plain("^13", false, false), "a\r"), ["\r"]);
    }

    #[test]
    fn wildcards_work_like_in_word() {
        let own = |text: &str| Pattern::wild(text).unwrap();
        assert_eq!(all(&own("<к*т>"), "кот и кит"), ["кот", "кит"]);
        assert_eq!(all(&own("[0-9]{2,}"), "1 22 333"), ["22", "333"]);
        assert_eq!(all(&own("[!а-я ]@"), "аБ"), ["Б"]);
        assert_eq!(all(&own("\\(*\\)"), "a (b) c"), ["(b)"]);
        assert!(Pattern::wild("(a").is_err());
        let text: Vec<char> = "01.02".chars().collect();
        let found = own("([0-9]{2}).([0-9]{2})").find(&text, true).unwrap();
        assert_eq!(found[0].groups, [(0, 2), (3, 5)]);
    }
}
