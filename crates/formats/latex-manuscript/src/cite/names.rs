//! Авторы: `Иванов, Иван and Петров, Пётр and others`.

/// Одно имя. Разметка внутри частей сохраняется.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Name {
    pub first: String,
    /// Частица перед фамилией: `von`, `de`.
    pub von: String,
    pub last: String,
    pub junior: String,
}

/// Имена по порядку и признак `and others`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Names {
    pub all: Vec<Name>,
    pub has_more: bool,
}

/// Делит текст вне скобок.
fn divide(text: &str, is_mark: impl Fn(&str) -> Option<usize>) -> Vec<String> {
    let mut output = vec![String::new()];
    let mut depth = 0_i32;
    let mut at = 0;
    while let Some(symbol) = text[at..].chars().next() {
        match symbol {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0
            && let Some(size) = is_mark(&text[at..]).filter(|size| *size > 0)
        {
            output.push(String::new());
            at += size;
            continue;
        }
        if let Some(last) = output.last_mut() {
            last.push(symbol);
        }
        at += symbol.len_utf8();
    }
    output
}

impl Names {
    pub fn read(text: &str) -> Self {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let is_and = |rest: &str| {
            let head = rest.get(..5)?;
            head.eq_ignore_ascii_case(" and ").then_some(5)
        };
        let mut output = Self::default();
        for own in divide(&text, is_and) {
            match own.trim() {
                "" => {}
                "others" => output.has_more = true,
                own => output.all.push(Name::read(own)),
            }
        }
        output
    }
}

impl Name {
    fn read(text: &str) -> Self {
        let commas = divide(text, |rest| rest.starts_with(',').then_some(1));
        let clean = |own: &str| own.trim().to_owned();
        let is_small = |word: &str| word.chars().next().is_some_and(char::is_lowercase);
        let words = |own: &str| -> Vec<String> {
            let words = divide(own, |rest| {
                rest.starts_with([' ', '~', '\u{A0}'])
                    .then(|| rest.chars().next().map_or(1, char::len_utf8))
            });
            words.into_iter().filter(|own| !own.is_empty()).collect()
        };
        let family = |own: &str| {
            let all = words(own);
            let small = all.iter().take_while(|word| is_small(word)).count();
            let small = small.min(all.len().saturating_sub(1));
            (all[..small].join(" "), all[small..].join(" "))
        };
        match commas.as_slice() {
            [family_part, junior, first, ..] => {
                let (von, last) = family(family_part);
                Self {
                    first: clean(first),
                    von,
                    last,
                    junior: clean(junior),
                }
            }
            [family_part, first] => {
                let (von, last) = family(family_part);
                Self {
                    first: clean(first),
                    von,
                    last,
                    junior: String::new(),
                }
            }
            _ => {
                let all = words(text);
                let end = all.len().saturating_sub(1);
                // Фамилия начинается с частицы, а без неё — с последнего слова.
                let start = all[..end].iter().position(|word| is_small(word));
                let start = start.unwrap_or(end);
                let mut last = start;
                while last < end && is_small(&all[last]) {
                    last += 1;
                }
                Self {
                    first: all[..start].join(" "),
                    von: all[start..last].join(" "),
                    last: all[last..].join(" "),
                    junior: String::new(),
                }
            }
        }
    }

    pub fn family(&self) -> String {
        match self.von.is_empty() {
            true => self.last.clone(),
            false => format!("{} {}", self.von, self.last),
        }
    }

    /// Инициалы: `И.~И.`, `J.-P.`.
    pub fn initials(&self) -> String {
        let words = self.first.split([' ', '~']).filter(|own| !own.is_empty());
        let short = words.map(|word| {
            let parts = word.split('-').filter_map(|part| {
                let letter = letter(part)?;
                Some(format!("{letter}."))
            });
            parts.collect::<Vec<_>>().join("-")
        });
        let short: Vec<String> = short.filter(|own| !own.is_empty()).collect();
        short.join("~")
    }

    pub fn whole(&self) -> String {
        let parts = [&self.first, &self.von, &self.last, &self.junior];
        let parts: Vec<&str> = parts
            .into_iter()
            .map(String::as_str)
            .filter(|own| !own.is_empty())
            .collect();
        parts.join(" ")
    }
}

/// Первая буква слова. Команда ударения остаётся вместе с буквой.
fn letter(word: &str) -> Option<String> {
    let word = word.trim_start_matches('{');
    if let Some(rest) = word.strip_prefix('\\') {
        let end = rest.find(char::is_alphabetic)?;
        let mark = &rest[..end];
        let letter = rest[end..].chars().next()?;
        return Some(match mark.trim_matches(['{', ' ']) {
            // `\v{S}`: само имя команды — буква.
            "" => {
                let base = rest[end + letter.len_utf8()..].trim_start_matches(['{', ' ']);
                let base = base.chars().next().filter(|own| own.is_alphabetic());
                base.map_or(letter.to_string(), |base| format!("\\{letter}{{{base}}}"))
            }
            mark => format!("\\{mark}{{{letter}}}"),
        });
    }
    word.chars()
        .find(|own| own.is_alphabetic())
        .map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_divided_like_in_bibtex() {
        let names =
            Names::read("Ludwig van Beethoven and Иванов, Иван  Петрович and {A and B} and others");
        assert!(names.has_more);
        assert_eq!(names.all.len(), 3);
        assert_eq!(names.all[0].family(), "van Beethoven");
        assert_eq!(names.all[0].initials(), "L.");
        assert_eq!(names.all[1].initials(), "И.~П.");
        assert_eq!(names.all[1].last, "Иванов");
        assert_eq!(names.all[2].last, "{A and B}");
        let jean = Names::read("Smith, Jr, Jean-Paul");
        assert_eq!(jean.all[0].initials(), "J.-P.");
        assert_eq!(jean.all[0].junior, "Jr");
        assert_eq!(
            Names::read("Erd{\\H{o}}s, {\\'E}va").all[0].initials(),
            "\\'{E}."
        );
    }
}
