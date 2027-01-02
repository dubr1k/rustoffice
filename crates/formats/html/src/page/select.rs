//! Поиск элементов страницы по селекторам CSS: так запрос Power Query выбирает
//! значения функцией `Html.Table`.

use super::charset;
use super::tables::content;
use crate::read::tree::{self, Node};

/// Найденный элемент: текст и атрибуты.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageNode {
    pub text: String,
    pub attributes: Vec<(String, String)>,
}

/// Строка — по одной ячейке на селектор столбца.
pub type PageRow = Vec<Option<PageNode>>;

/// Строка начинается с элемента `row`, а её значения — первые подходящие
/// элементы до начала следующей. Без `row` строки начинает первый столбец.
/// Ошибка называет селектор, который не удалось разобрать.
pub fn select_rows(
    bytes: &[u8],
    row: Option<&str>,
    columns: &[&str],
) -> Result<Vec<PageRow>, String> {
    let text = charset(bytes).decode(bytes).0;
    let page = Page::new(tree::parse(&text));
    let find = |selector: &str| -> Result<Vec<usize>, String> {
        let rules = parse(selector).ok_or_else(|| selector.to_owned())?;
        Ok(page.select(&rules))
    };
    let mut found = Vec::with_capacity(columns.len());
    for column in columns {
        found.push(find(column)?);
    }
    let starts = match row {
        Some(row) => find(row)?,
        None => found.first().cloned().unwrap_or_default(),
    };
    let mut output = Vec::with_capacity(starts.len());
    for (at, start) in starts.iter().enumerate() {
        let end = starts.get(at + 1).copied().unwrap_or(usize::MAX);
        let cells = found.iter().map(|places| {
            let first = places.partition_point(|place| place < start);
            let place = places.get(first).filter(|place| **place < end)?;
            Some(page.node(page.order[*place]))
        });
        output.push(cells.collect());
    }
    Ok(output)
}

/// Место элемента среди соседей: все и того же вида, с начала и с конца.
#[derive(Clone, Copy, Default)]
struct Place {
    first: [i64; 2],
    last: [i64; 2],
}

struct Page {
    nodes: Vec<Node>,
    /// Элементы в порядке страницы.
    order: Vec<usize>,
    parents: Vec<usize>,
    places: Vec<Place>,
}

impl Page {
    fn new(nodes: Vec<Node>) -> Self {
        let mut output = Self {
            order: Vec::with_capacity(nodes.len()),
            parents: vec![0; nodes.len()],
            places: vec![Place::default(); nodes.len()],
            nodes,
        };
        let mut stack = vec![0];
        while let Some(id) = stack.pop() {
            if !output.nodes[id].tag().is_empty() {
                output.order.push(id);
            }
            let children = output.elements(id);
            let mut kinds: std::collections::HashMap<&str, i64> = Default::default();
            let mut places = Vec::with_capacity(children.len());
            for (at, child) in children.iter().enumerate() {
                let own = kinds.entry(output.nodes[*child].tag()).or_default();
                *own += 1;
                places.push((at as i64 + 1, *own));
            }
            let places: Vec<Place> = children
                .iter()
                .zip(places)
                .map(|(child, (at, own))| Place {
                    first: [at, own],
                    last: [
                        children.len() as i64 - at + 1,
                        kinds[output.nodes[*child].tag()] - own + 1,
                    ],
                })
                .collect();
            for (child, place) in children.iter().zip(places) {
                output.parents[*child] = id;
                output.places[*child] = place;
            }
            stack.extend(children.into_iter().rev());
        }
        output
    }

    fn elements(&self, id: usize) -> Vec<usize> {
        let children = self.nodes[id].children.iter().copied();
        children
            .filter(|own| !self.nodes[*own].tag().is_empty())
            .collect()
    }

    fn node(&self, id: usize) -> PageNode {
        PageNode {
            text: content(&self.nodes, id),
            attributes: self.nodes[id].attributes(),
        }
    }

    /// Места подходящих элементов в порядке страницы. Каждый шаг селектора —
    /// один проход, поэтому глубокая страница расчёт не замедляет.
    fn select(&self, rules: &[Rule]) -> Vec<usize> {
        let mut fits = vec![false; self.nodes.len()];
        for rule in rules {
            let mut found: Vec<bool> = vec![false; self.nodes.len()];
            for id in &self.order {
                found[*id] = self.matches(*id, &rule.first);
            }
            for (link, step) in &rule.rest {
                let reached = self.reached(&found, *link);
                for id in &self.order {
                    found[*id] = reached[*id] && self.matches(*id, step);
                }
            }
            for (all, own) in fits.iter_mut().zip(found) {
                *all |= own;
            }
        }
        let places = self.order.iter().enumerate();
        places
            .filter(|(_, id)| fits[**id])
            .map(|(at, _)| at)
            .collect()
    }

    /// Куда можно попасть из найденных элементов одним переходом.
    fn reached(&self, found: &[bool], link: Link) -> Vec<bool> {
        let mut output = vec![false; self.nodes.len()];
        match link {
            Link::Child | Link::Inside => {
                for id in &self.order {
                    let parent = self.parents[*id];
                    output[*id] = found[parent] || link == Link::Inside && output[parent];
                }
            }
            Link::Next | Link::After => {
                for parent in std::iter::once(&0).chain(&self.order) {
                    let mut is_open = false;
                    for child in self.elements(*parent) {
                        output[child] = is_open;
                        is_open = found[child] || link == Link::After && is_open;
                    }
                }
            }
        }
        output
    }

    fn matches(&self, id: usize, step: &Step) -> bool {
        let node = &self.nodes[id];
        step.iter().all(|test| match test {
            Test::Tag(tag) => node.tag() == tag,
            Test::Id(own) => node.attribute("id") == Some(own),
            Test::Class(own) => {
                let classes = node.attribute("class").unwrap_or_default();
                classes.split_whitespace().any(|class| class == own)
            }
            Test::Attribute(name, test, wanted) => {
                let Some(value) = node.attribute(name) else {
                    return false;
                };
                let has_text = !wanted.is_empty();
                match test {
                    Compare::Exists => true,
                    Compare::Equals => value == wanted,
                    Compare::Starts => has_text && value.starts_with(wanted),
                    Compare::Ends => has_text && value.ends_with(wanted),
                    Compare::Contains => has_text && value.contains(wanted),
                    Compare::Word => value.split_whitespace().any(|own| own == wanted),
                    Compare::Dash => value
                        .strip_prefix(wanted.as_str())
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with('-')),
                }
            }
            Test::Nth {
                step,
                shift,
                from_end,
                of_type,
            } => {
                let place = self.places[id];
                let own = if *from_end { place.last } else { place.first };
                let far = own[usize::from(*of_type)] - shift;
                match step {
                    0 => far == 0,
                    step => far % step == 0 && far / step >= 0,
                }
            }
            Test::Empty => node.children.is_empty(),
            Test::Root => self.parents[id] == 0,
            Test::Not(steps) => !steps.iter().any(|own| self.matches(id, own)),
        })
    }
}

/// Один селектор из перечисленных через запятую.
struct Rule {
    first: Step,
    rest: Vec<(Link, Step)>,
}

type Step = Vec<Test>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Link {
    Inside,
    Child,
    Next,
    After,
}

enum Compare {
    Exists,
    Equals,
    Starts,
    Ends,
    Contains,
    Word,
    Dash,
}

enum Test {
    Tag(String),
    Id(String),
    Class(String),
    Attribute(String, Compare, String),
    /// `step`·n + `shift`.
    Nth {
        step: i64,
        shift: i64,
        from_end: bool,
        of_type: bool,
    },
    Empty,
    Root,
    Not(Vec<Step>),
}

fn parse(text: &str) -> Option<Vec<Rule>> {
    let mut reader = Reader { rest: text.trim() };
    let mut output = Vec::new();
    loop {
        let first = reader.step()?;
        let mut rest = Vec::new();
        loop {
            let had_space = reader.space();
            let link = match reader.rest.chars().next() {
                None | Some(',') => break,
                Some('>') => Link::Child,
                Some('+') => Link::Next,
                Some('~') => Link::After,
                Some(_) if had_space => Link::Inside,
                Some(_) => return None,
            };
            if link != Link::Inside {
                reader.rest = &reader.rest[1..];
                reader.space();
            }
            rest.push((link, reader.step()?));
        }
        output.push(Rule { first, rest });
        if !reader.take(',') {
            return reader.rest.is_empty().then_some(output);
        }
        reader.space();
    }
}

struct Reader<'t> {
    rest: &'t str,
}

impl Reader<'_> {
    fn space(&mut self) -> bool {
        let before = self.rest.len();
        self.rest = self.rest.trim_start();
        before != self.rest.len()
    }

    fn take(&mut self, sign: char) -> bool {
        let rest = self.rest.strip_prefix(sign);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    fn name(&mut self) -> Option<String> {
        let mut output = String::new();
        let mut letters = self.rest.char_indices();
        let mut end = self.rest.len();
        while let Some((at, letter)) = letters.next() {
            match letter {
                '\\' => output.push(letters.next()?.1),
                '-' | '_' => output.push(letter),
                own if own.is_alphanumeric() => output.push(own),
                _ => {
                    end = at;
                    break;
                }
            }
        }
        self.rest = &self.rest[end..];
        (!output.is_empty()).then_some(output)
    }

    /// Значение в кавычках или без них.
    fn value(&mut self) -> Option<String> {
        let quote = self.rest.chars().next()?;
        if !matches!(quote, '"' | '\'') {
            let end = self.rest.find([']', ' ']).unwrap_or(self.rest.len());
            let (own, rest) = self.rest.split_at(end);
            self.rest = rest;
            return Some(own.to_owned());
        }
        let (own, rest) = self.rest[1..].split_once(quote)?;
        self.rest = rest;
        Some(own.to_owned())
    }

    fn step(&mut self) -> Option<Step> {
        let mut output = Vec::new();
        let is_any = self.take('*');
        if !is_any && self.rest.starts_with(|own: char| own.is_alphanumeric()) {
            output.push(Test::Tag(self.name()?.to_lowercase()));
        }
        loop {
            if self.take('#') {
                output.push(Test::Id(self.name()?));
            } else if self.take('.') {
                output.push(Test::Class(self.name()?));
            } else if self.take('[') {
                output.push(self.attribute()?);
            } else if self.take(':') {
                self.take(':');
                self.pseudo(&mut output)?;
            } else {
                break;
            }
        }
        (is_any || !output.is_empty()).then_some(output)
    }

    fn attribute(&mut self) -> Option<Test> {
        self.space();
        let name = self.name()?.to_lowercase();
        self.space();
        if self.take(']') {
            return Some(Test::Attribute(name, Compare::Exists, String::new()));
        }
        let compare = match self.rest.chars().next()? {
            '^' => Compare::Starts,
            '$' => Compare::Ends,
            '*' => Compare::Contains,
            '~' => Compare::Word,
            '|' => Compare::Dash,
            _ => Compare::Equals,
        };
        if !matches!(compare, Compare::Equals) {
            self.rest = &self.rest[1..];
        }
        if !self.take('=') {
            return None;
        }
        self.space();
        let value = self.value()?;
        self.space();
        self.take(']')
            .then_some(Test::Attribute(name, compare, value))
    }

    fn pseudo(&mut self, output: &mut Step) -> Option<()> {
        let name = self.name()?.to_lowercase();
        let of_type = name.ends_with("-of-type");
        let nth = |step, shift, from_end| Test::Nth {
            step,
            shift,
            from_end,
            of_type,
        };
        match name.as_str() {
            "first-child" | "first-of-type" => output.push(nth(0, 1, false)),
            "last-child" | "last-of-type" => output.push(nth(0, 1, true)),
            "only-child" | "only-of-type" => {
                output.extend([nth(0, 1, false), nth(0, 1, true)]);
            }
            "nth-child" | "nth-of-type" | "nth-last-child" | "nth-last-of-type" => {
                if !self.take('(') {
                    return None;
                }
                let (own, rest) = self.rest.split_once(')')?;
                self.rest = rest;
                let (step, shift) = formula(own)?;
                output.push(nth(step, shift, name.contains("last")));
            }
            "empty" => output.push(Test::Empty),
            "root" => output.push(Test::Root),
            "not" => {
                if !self.take('(') {
                    return None;
                }
                let mut steps = Vec::new();
                loop {
                    self.space();
                    steps.push(self.step()?);
                    self.space();
                    if !self.take(',') {
                        break;
                    }
                }
                if !self.take(')') {
                    return None;
                }
                output.push(Test::Not(steps));
            }
            _ => return None,
        }
        Some(())
    }
}

/// `odd`, `even`, `3`, `2n+1`, `-n+3`.
fn formula(text: &str) -> Option<(i64, i64)> {
    let text: String = text.to_lowercase().split_whitespace().collect();
    match text.as_str() {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    let number = |own: &str| -> Option<i64> {
        let own: i32 = own.parse().ok()?;
        Some(i64::from(own))
    };
    let Some((step, shift)) = text.split_once('n') else {
        return Some((0, number(&text)?));
    };
    let step = match step {
        "" | "+" => 1,
        "-" => -1,
        own => number(own)?,
    };
    let shift = if shift.is_empty() { 0 } else { number(shift)? };
    Some((step, shift))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "<div class='shop big' id=main><ul><li class=p data-n='1-a'><b>Чай</b><i>5</i>\
        <li class='p sale'><b>Кофе</b><li class=p><b>Сок</b><i>7</i></ul><p>итог</p></div><p>после</p>";

    fn texts(selector: &str) -> Result<Vec<String>, String> {
        let rows = select_rows(PAGE.as_bytes(), None, &[selector])?;
        let cells = rows.into_iter().flatten().flatten();
        Ok(cells.map(|own| own.text).collect())
    }

    #[test]
    fn selectors_find_elements() {
        for (selector, wanted) in [
            ("b", "Чай Кофе Сок"),
            ("UL > li.p.sale b", "Кофе"),
            ("#main li:nth-child(odd) > b", "Чай Сок"),
            ("li:nth-child(-n+2) b", "Чай Кофе"),
            ("li:last-child b, li.sale b", "Кофе Сок"),
            ("li:not(.sale) b", "Чай Сок"),
            ("li.sale + li b", "Сок"),
            ("li[data-n] ~ li b", "Кофе Сок"),
            ("[data-n^='1-'] i", "5"),
            ("[data-n|=1] i", "5"),
            ("div.shop > * + p", "итог"),
            ("div ~ p", "после"),
            ("b:only-of-type", "Чай Кофе Сок"),
            ("span", ""),
        ] {
            let found = texts(selector).unwrap();
            assert_eq!(found.join(" "), wanted, "{selector}");
        }
        for wrong in ["", "b >", "b:hover", "li[", "b,,i", ".", "li:nth-child(x)"] {
            assert_eq!(texts(wrong), Err(wrong.to_owned()));
        }
    }

    #[test]
    fn rows_keep_missing_values_empty() {
        let rows = select_rows(PAGE.as_bytes(), Some("li"), &["b", "i", "li"]).unwrap();
        let text = |own: &Option<PageNode>| own.as_ref().map(|own| own.text.clone());
        let second: Vec<_> = rows[1].iter().map(text).collect();
        assert_eq!(rows.len(), 3);
        assert_eq!(second, [Some("Кофе".into()), None, Some("Кофе".into())]);
        let own = rows[0][2].as_ref().unwrap();
        assert!(own.attributes.contains(&("data-n".into(), "1-a".into())));
    }

    #[test]
    fn deep_pages_are_searched_without_recursion() {
        let page = "<div>".repeat(5_000) + "<b>дно";
        let rows = select_rows(page.as_bytes(), None, &["div div div b"]).unwrap();
        assert_eq!(rows.len(), 1);
    }
}
