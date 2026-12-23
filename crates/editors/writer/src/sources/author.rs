//! Авторы источника: люди или организация.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Person {
    pub last: String,
    pub first: String,
    pub middle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Authors {
    pub people: Vec<Person>,
    /// Организация. У источника либо она, либо люди.
    pub group: String,
}

impl Person {
    /// «И. И.»
    pub(super) fn initials(&self) -> String {
        let names = [&self.first, &self.middle].into_iter();
        let words = names.flat_map(|name| name.split([' ', '.']));
        let letters = words.filter_map(|word| word.chars().next());
        let letters = letters.map(|letter| format!("{}.", letter.to_uppercase()));
        letters.collect::<Vec<_>>().join(" ")
    }
}

impl Authors {
    pub fn is_empty(&self) -> bool {
        self.people.is_empty() && self.group.trim().is_empty()
    }

    /// Разбирает «Иванов, Иван Иванович; Петров П. П.». Одно имя без запятой
    /// и инициалов — организация.
    pub fn parse(text: &str) -> Self {
        let names = text.split(';').map(str::trim);
        let names: Vec<&str> = names.filter(|name| !name.is_empty()).collect();
        let person = |name: &str| {
            let words = |text: &str| {
                let mut words = text.split_whitespace();
                let first = words.next().unwrap_or_default().to_owned();
                (first, words.collect::<Vec<_>>().join(" "))
            };
            let (last, rest) = match name.split_once(',') {
                Some((last, rest)) => (last.trim().to_owned(), rest.trim().to_owned()),
                None => words(name),
            };
            // «И.И.» — это два имени.
            let (first, middle) = words(&rest.replace('.', ". "));
            Person {
                last,
                first,
                middle,
            }
        };
        let is_initial = |word: &str| word.ends_with('.') || word.chars().count() == 1;
        let is_person = |name: &str| {
            let mut words = name.split_whitespace().skip(1).peekable();
            name.contains(',') || (words.peek().is_some() && words.all(is_initial))
        };
        match names.as_slice() {
            [group] if !is_person(group) => Self {
                people: Vec::new(),
                group: (*group).to_owned(),
            },
            _ => Self {
                people: names.into_iter().map(person).collect(),
                group: String::new(),
            },
        }
    }
}

/// Запись, которую снова читает [`Authors::parse`].
impl fmt::Display for Authors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.people.is_empty() {
            return f.write_str(self.group.trim());
        }
        for (number, person) in self.people.iter().enumerate() {
            if number > 0 {
                f.write_str("; ")?;
            }
            let names = [person.first.trim(), person.middle.trim()];
            let names: Vec<&str> = names.into_iter().filter(|name| !name.is_empty()).collect();
            write!(f, "{}, {}", person.last.trim(), names.join(" "))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_told_from_organizations() {
        let known = Authors::parse("Иванов И.И.; Петров, Пётр Ильич");
        assert_eq!(known.people.len(), 2);
        assert_eq!(known.people[0].initials(), "И. И.");
        assert_eq!(known.people[1].middle, "Ильич");
        assert_eq!(Authors::parse(&known.to_string()), known);
        let group = Authors::parse("Министерство транспорта");
        assert_eq!(group.group, "Министерство транспорта");
        assert!(Authors::parse(" ; ").is_empty());
    }
}
