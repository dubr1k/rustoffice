//! Реестр функций Excel. Данные лежат в `catalog/functions.tsv`, по строке на функцию.

use std::collections::HashMap;
use std::sync::LazyLock;

use ro_i18n::Phrase;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// Каноническое английское имя.
    pub name: &'static str,
    /// Имя в файле вместе с префиксом `_xlfn.` для новых функций.
    pub file_name: &'static str,
    /// Имя в русском Excel.
    pub russian: &'static str,
    /// Другие русские написания, встречающиеся в справке и прежних версиях.
    /// Принимаются при вводе.
    pub aliases: &'static str,
    /// Источник русского имени. Например, excel-mac-16.118 означает
    /// чтение FormulaLocal в русской версии Excel для Mac.
    pub russian_source: &'static str,
    pub category: &'static str,
    /// Версия Excel, в которой функция появилась: `2007` означает «2007 и раньше».
    pub since: &'static str,
    pub syntax: &'static str,
    /// Внешняя зависимость: пусто, `service`, `host`, `addin`, `cube`.
    pub requires: &'static str,
    /// Пересчитывается при каждом изменении книги.
    pub volatile: bool,
}

struct Catalog {
    entries: Vec<Entry>,
    by_name: HashMap<&'static str, usize>,
    by_russian: HashMap<String, usize>,
}

static CATALOG: LazyLock<Catalog> =
    LazyLock::new(|| load(include_str!("../catalog/functions.tsv")));

fn load(source: &'static str) -> Catalog {
    let mut catalog = Catalog {
        entries: Vec::new(),
        by_name: HashMap::new(),
        by_russian: HashMap::new(),
    };
    for line in source.lines().skip(1) {
        let mut fields = line.split('\t');
        let mut next = || fields.next().unwrap_or_default();
        let (name, file_name) = (next(), next());
        let names = next();
        let (russian, aliases) = names.split_once('|').unwrap_or((names, ""));
        let entry = Entry {
            name,
            file_name,
            russian,
            aliases,
            russian_source: next(),
            category: next(),
            since: next(),
            requires: next(),
            volatile: next() == "yes",
            syntax: next(),
        };
        let index = catalog.entries.len();
        catalog.by_name.insert(entry.name, index);
        for name in names.split('|').filter(|name| !name.is_empty()) {
            catalog.by_russian.insert(fold(name), index);
        }
        catalog.entries.push(entry);
    }
    catalog
}

fn fold(name: &str) -> String {
    name.to_uppercase().replace('Ё', "Е")
}

static GAPS: LazyLock<HashMap<&'static str, Phrase>> = LazyLock::new(|| {
    include_str!("../catalog/gaps.tsv")
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut fields = line.split('\t');
            Some((fields.next()?, Phrase::new(fields.next()?, fields.next()?)))
        })
        .collect()
});

/// Почему движок не вычисляет функцию из реестра.
pub fn gap(name: &str) -> Option<Phrase> {
    GAPS.get(name).cloned()
}

pub fn entries() -> &'static [Entry] {
    &CATALOG.entries
}

/// Ищет по каноническому имени в верхнем регистре.
pub fn find(name: &str) -> Option<&'static Entry> {
    CATALOG
        .by_name
        .get(name)
        .map(|index| &CATALOG.entries[*index])
}

/// Ищет по русскому имени. Буквы «ё» и «е» равноценны: СЧЕТЕСЛИ и СЧЁТЕСЛИ.
pub fn by_russian_name(name: &str) -> Option<&'static Entry> {
    CATALOG
        .by_russian
        .get(&fold(name))
        .map(|index| &CATALOG.entries[*index])
}
