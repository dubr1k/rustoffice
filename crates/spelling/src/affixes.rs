//! Правила окончаний и приставок из файла `.aff`.
//!
//! Поддержан набор, который нужен вложенным словарям: простые `SFX` и `PFX`
//! без вложенных отметок и таблица частых ошибок `REP`.

use std::collections::HashMap;

/// Условие на край основы: по одному набору символов на место.
#[derive(Debug, Clone, Copy)]
struct Condition(&'static str);

/// Один набор условия: точка, буква, `[абв]` или `[^абв]`.
fn split(pattern: &'static str) -> Option<(&'static str, &'static str)> {
    let first = pattern.chars().next()?;
    let end = match first {
        '[' => pattern.find(']').map_or(pattern.len(), |at| at + 1),
        _ => first.len_utf8(),
    };
    Some(pattern.split_at(end))
}

fn fits(set: &str, symbol: char) -> bool {
    match set.strip_prefix('[') {
        None => set == "." || set.starts_with(symbol),
        Some(inner) => {
            let inner = inner.strip_suffix(']').unwrap_or(inner);
            match inner.strip_prefix('^') {
                Some(others) => !others.contains(symbol),
                None => inner.contains(symbol),
            }
        }
    }
}

impl Condition {
    fn sets(self) -> impl Iterator<Item = &'static str> {
        let mut rest = self.0;
        std::iter::from_fn(move || {
            let (set, next) = split(rest)?;
            rest = next;
            Some(set)
        })
    }

    fn at_start(self, word: &str) -> bool {
        let mut symbols = word.chars();
        self.sets()
            .all(|set| set == "." || symbols.next().is_some_and(|symbol| fits(set, symbol)))
    }

    fn at_end(self, word: &str) -> bool {
        if self.0 == "." {
            return true;
        }
        let count = self.sets().count();
        let mut tail: Vec<char> = word.chars().rev().take(count).collect();
        tail.reverse();
        tail.len() == count && self.sets().zip(tail).all(|(set, symbol)| fits(set, symbol))
    }
}

/// Правило: у основы убирают `strip` и ставят на это место окончание или
/// приставку, по которой правило лежит в таблице.
#[derive(Debug, Clone, Copy)]
pub struct Rule {
    pub flag: char,
    strip: &'static str,
    condition: Condition,
    /// Можно ли одновременно с окончанием поставить приставку.
    pub crosses: bool,
}

#[derive(Debug, Default)]
pub struct Affixes {
    prefixes: HashMap<&'static str, Vec<Rule>>,
    suffixes: HashMap<&'static str, Vec<Rule>>,
    longest: usize,
    /// Частые ошибки: что набрали и что имели в виду.
    pub confusions: Vec<(&'static str, &'static str)>,
}

impl Affixes {
    pub fn parse(text: &'static str) -> Self {
        let mut output = Self::default();
        let mut crossing: HashMap<(&str, char), bool> = HashMap::new();
        for line in text.lines() {
            let mut parts = line.split_whitespace();
            let Some(kind) = parts.next() else { continue };
            let parts: Vec<&'static str> = parts.collect();
            match (kind, parts.as_slice()) {
                ("REP", [from, to]) => output.confusions.push((from, to)),
                ("SFX" | "PFX", [flag, crosses, _]) => {
                    if let Some(flag) = flag.chars().next() {
                        crossing.insert((kind, flag), *crosses == "Y");
                    }
                }
                ("SFX" | "PFX", [flag, strip, affix, condition, ..]) => {
                    let Some(flag) = flag.chars().next() else {
                        continue;
                    };
                    let whole = |text: &'static str| if text == "0" { "" } else { text };
                    let affix = whole(affix);
                    let rule = Rule {
                        flag,
                        strip: whole(strip),
                        condition: Condition(condition),
                        crosses: crossing.get(&(kind, flag)).copied().unwrap_or(false),
                    };
                    let table = match kind {
                        "SFX" => {
                            output.longest = output.longest.max(affix.len());
                            &mut output.suffixes
                        }
                        _ => &mut output.prefixes,
                    };
                    table.entry(affix).or_default().push(rule);
                }
                _ => {}
            }
        }
        output
    }

    /// Основы, от которых слово могло получить окончание.
    pub fn stems(&self, word: &str) -> impl Iterator<Item = (String, Rule)> {
        let from = word.len().saturating_sub(self.longest);
        let places = (from..=word.len()).filter(|at| word.is_char_boundary(*at));
        places.flat_map(move |at| {
            let (base, suffix) = word.split_at(at);
            let rules = self.suffixes.get(suffix).into_iter().flatten();
            rules.filter_map(move |rule| {
                let stem = format!("{base}{}", rule.strip);
                let is_fit = !stem.is_empty() && rule.condition.at_end(&stem);
                is_fit.then_some((stem, *rule))
            })
        })
    }

    /// То же для приставок.
    pub fn bases(&self, word: &str) -> impl Iterator<Item = (String, Rule)> {
        self.prefixes.iter().flat_map(move |(prefix, rules)| {
            let base = word.strip_prefix(prefix).filter(|base| !base.is_empty());
            base.into_iter().flat_map(move |base| {
                rules.iter().filter_map(move |rule| {
                    let stem = format!("{}{base}", rule.strip);
                    rule.condition.at_start(&stem).then_some((stem, *rule))
                })
            })
        })
    }
}
