//! Номера встроенных функций. Таблица `functions.tsv` составлена по разделу
//! Ftab спецификаций MS-XLS и MS-XLSB. Классы параметров: `V` — значение,
//! `R` — ссылка, `X` — и то и другое, `A` — массив. Последний класс действует и
//! на следующие параметры, а после `+` стоит повторяющаяся группа. Прочерк —
//! у функции нет параметров.

use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy)]
pub struct Function {
    pub id: u16,
    pub name: &'static str,
    /// Число параметров, если оно постоянно и функция записана коротким токеном.
    pub fixed: Option<usize>,
    head: &'static [u8],
    repeated: &'static [u8],
}

struct Catalog {
    functions: Vec<Function>,
    by_id: HashMap<u16, usize>,
    by_name: HashMap<&'static str, usize>,
}

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| load(include_str!("functions.tsv")));

fn load(source: &'static str) -> Catalog {
    let mut catalog = Catalog {
        functions: Vec::new(),
        by_id: HashMap::new(),
        by_name: HashMap::new(),
    };
    for line in source.lines().skip(1) {
        let mut fields = line.split('\t');
        let mut next = || fields.next().unwrap_or_default();
        let (id, name, _, most, form, classes) = (next(), next(), next(), next(), next(), next());
        let Ok(id) = id.parse() else { continue };
        let classes = classes.trim_start_matches('-');
        let (head, repeated) = classes.split_once('+').unwrap_or((classes, ""));
        let index = catalog.functions.len();
        catalog.functions.push(Function {
            id,
            name,
            fixed: (form == "fixed").then(|| most.parse().unwrap_or(0)),
            head: head.as_bytes(),
            repeated: repeated.as_bytes(),
        });
        catalog.by_id.insert(id, index);
        catalog.by_name.insert(name, index);
    }
    catalog
}

impl Function {
    pub(crate) fn is_toolpak(&self) -> bool {
        matches!(self.id, 384..=476)
    }

    /// Класс параметра с номером от нуля.
    pub fn class(&self, index: usize) -> u8 {
        if let Some(class) = self.head.get(index) {
            return *class;
        }
        if self.repeated.is_empty() {
            return self.head.last().copied().unwrap_or(b'X');
        }
        self.repeated[(index - self.head.len()) % self.repeated.len()]
    }

    /// Может ли функция вернуть ссылку.
    pub fn returns_reference(&self) -> bool {
        matches!(self.name, "IF" | "CHOOSE" | "INDEX" | "OFFSET" | "INDIRECT")
    }
}

pub fn by_id(id: u16) -> Option<&'static Function> {
    CATALOG
        .by_id
        .get(&id)
        .map(|index| &CATALOG.functions[*index])
}

pub fn by_name(name: &str) -> Option<&'static Function> {
    CATALOG
        .by_name
        .get(name)
        .map(|index| &CATALOG.functions[*index])
}

/// Функции «Пакета анализа» в XLS записываются именами надстройки.
pub fn is_toolpak(name: &str) -> bool {
    by_name(name).is_some_and(Function::is_toolpak)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_follow_the_last_one_or_the_group() {
        let sum = by_name("SUM").unwrap();
        assert_eq!((sum.id, sum.fixed, sum.class(7)), (4, None, b'X'));
        let sumifs = by_name("SUMIFS").unwrap();
        let classes: Vec<u8> = (0..7).map(|index| sumifs.class(index)).collect();
        assert_eq!(classes, b"RRVRVRV");
        assert_eq!(by_id(27).unwrap().fixed, Some(2));
        assert_eq!(by_name("PI").unwrap().fixed, Some(0));
    }
}
