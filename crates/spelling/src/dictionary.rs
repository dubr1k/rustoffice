//! Словарь одного языка: основы и правила словоизменения.

use crate::affixes::Affixes;

/// Отметка слов, которые верны, но в подсказках не нужны.
const UNWANTED: char = '!';

#[derive(Debug)]
pub struct Dictionary {
    /// Строки словаря `основа/отметки`, упорядоченные по основе.
    entries: Vec<&'static str>,
    pub affixes: Affixes,
}

fn parts(entry: &'static str) -> (&'static str, &'static str) {
    entry.split_once('/').unwrap_or((entry, ""))
}

impl Dictionary {
    pub fn new(affixes: &'static str, lists: &[&'static str]) -> Self {
        let lines = lists.iter().flat_map(|list| list.lines());
        // Первая строка словаря — число слов.
        let is_word = |line: &&str| line.chars().next().is_some_and(char::is_alphabetic);
        let mut entries: Vec<&'static str> = lines.map(str::trim_end).filter(is_word).collect();
        entries.sort_unstable_by_key(|entry| parts(entry).0);
        Self {
            entries,
            affixes: Affixes::parse(affixes),
        }
    }

    fn flags(&self, stem: &str) -> impl Iterator<Item = &'static str> {
        let from = self.entries.partition_point(|entry| parts(entry).0 < stem);
        let same = self.entries[from..].iter().map(|entry| parts(entry));
        same.take_while(move |(found, _)| *found == stem)
            .map(|(_, flags)| flags)
    }

    /// Отметки основы, от которой образовано слово. Регистр важен.
    pub fn find(&self, word: &str) -> Option<&'static str> {
        if let Some(flags) = self.flags(word).next() {
            return Some(flags);
        }
        let suffixed = self
            .affixes
            .stems(word)
            .find_map(|(stem, rule)| self.flags(&stem).find(|flags| flags.contains(rule.flag)));
        suffixed.or_else(|| {
            self.affixes.bases(word).find_map(|(base, prefix)| {
                let plain = self.flags(&base).find(|flags| flags.contains(prefix.flag));
                plain.or_else(|| {
                    let mut stems = self.affixes.stems(&base);
                    stems.find_map(|(stem, suffix)| {
                        let is_pair = prefix.crosses && suffix.crosses;
                        let both = |flags: &&str| {
                            is_pair && flags.contains(prefix.flag) && flags.contains(suffix.flag)
                        };
                        self.flags(&stem).find(both)
                    })
                })
            })
        })
    }

    pub fn has(&self, word: &str) -> bool {
        self.find(word).is_some()
    }

    /// Можно ли предложить слово вместо ошибочного.
    pub fn offers(&self, word: &str) -> bool {
        self.find(word)
            .is_some_and(|flags| !flags.contains(UNWANTED))
    }
}
