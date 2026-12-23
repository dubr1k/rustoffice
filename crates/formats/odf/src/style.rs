//! Стили: общие, автоматические и умолчания.

use std::collections::{BTreeMap, HashMap};

use ro_codecs::xml::NodeId;

use crate::Part;

/// Глубже настоящие стили не наследуются.
const MAX_LINEAGE: usize = 32;

/// Откуда ссылка на стиль. Автоматические стили содержимого и колонтитулов
/// называются одинаково, но это разные стили.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    Content,
    Common,
}

/// Свойства одного вида: `fo:color` и значение.
pub type Props = BTreeMap<String, String>;

#[derive(Debug, Clone)]
pub struct Style {
    pub name: String,
    /// Название для людей.
    pub title: String,
    pub parent: Option<String>,
    pub is_automatic: bool,
    /// Прочие атрибуты самого стиля, например `style:master-page-name`.
    pub own: Props,
    /// Свойства по видам: `text`, `paragraph`, `table-cell`.
    pub groups: BTreeMap<String, Props>,
    pub scope: Scope,
    pub node: NodeId,
}

impl Style {
    pub fn get(&self, group: &str, name: &str) -> Option<&str> {
        self.groups.get(group)?.get(name).map(String::as_str)
    }

    pub fn own(&self, name: &str) -> Option<&str> {
        self.own.get(name).map(String::as_str)
    }
}

/// Итоговые свойства стиля вместе с предками и умолчаниями.
#[derive(Debug, Clone, Default)]
pub struct Look {
    groups: BTreeMap<String, Props>,
}

impl Look {
    pub fn get(&self, group: &str, name: &str) -> Option<&str> {
        self.groups.get(group)?.get(name).map(String::as_str)
    }

    pub fn group(&self, group: &str) -> Option<&Props> {
        self.groups.get(group)
    }
}

type Key = (String, String);

#[derive(Debug, Clone)]
pub struct Styles {
    /// Общие стили в порядке файла.
    order: Vec<Key>,
    common: HashMap<Key, Style>,
    automatic: HashMap<(Scope, Key), Style>,
    defaults: HashMap<String, Style>,
    /// Имена шрифтов из объявлений.
    fonts: HashMap<String, String>,
    /// Содержимое нужно для стилей, у которых есть вложенные элементы.
    content: Part,
    other: Option<Part>,
}

impl Styles {
    pub(crate) fn read(content: &Part, other: Option<Part>) -> Self {
        let mut styles = Self {
            order: Vec::new(),
            common: HashMap::new(),
            automatic: HashMap::new(),
            defaults: HashMap::new(),
            fonts: HashMap::new(),
            content: content.clone(),
            other,
        };
        styles.gather(Scope::Content, content);
        if let Some(part) = styles.other.clone() {
            styles.gather(Scope::Common, &part);
        }
        styles
    }

    /// Часть, в которой лежат стили этой области. У файла из одного XML она одна.
    pub fn part(&self, scope: Scope) -> &Part {
        match (scope, &self.other) {
            (Scope::Common, Some(part)) => part,
            _ => &self.content,
        }
    }

    /// Область колонтитулов и образцов страниц.
    pub fn common_scope(&self) -> Scope {
        match self.other {
            Some(_) => Scope::Common,
            None => Scope::Content,
        }
    }

    fn gather(&mut self, scope: Scope, part: &Part) {
        for section in part.elements(part.root()) {
            let is_automatic = part.is(section, "office:automatic-styles");
            if part.is(section, "office:font-face-decls") {
                self.fonts(part, section);
            } else if is_automatic || part.is(section, "office:styles") {
                for node in part.elements(section) {
                    self.one(scope, part, node, is_automatic);
                }
            }
        }
    }

    fn fonts(&mut self, part: &Part, section: NodeId) {
        for node in part.children(section, "style:font-face") {
            let name = part.attribute(node, "style:name");
            let family = part.attribute(node, "svg:font-family");
            if let (Some(name), Some(family)) = (name, family) {
                self.fonts.insert(name, plain_font(&family));
            }
        }
    }

    fn one(&mut self, scope: Scope, part: &Part, node: NodeId, is_automatic: bool) {
        let (prefix, local) = part.name(node);
        let mut own: Props = part.attributes(node).collect();
        // Стили списков, страниц и чисел лежат рядом и различаются элементом.
        let family = match (prefix, local) {
            ("style", "style" | "default-style") => own.remove("style:family"),
            ("style" | "text" | "number" | "table" | "draw" | "svg", _) => Some(local.to_owned()),
            _ => None,
        };
        let Some(family) = family else {
            return;
        };
        let mut groups = BTreeMap::new();
        for child in part.elements(node) {
            // Свойства заливки абзацев и ячеек LibreOffice пишет в своём
            // пространстве.
            if let ("style" | "loext", name) = part.name(child)
                && let Some(name) = name.strip_suffix("-properties")
            {
                groups.insert(name.to_owned(), part.attributes(child).collect());
            }
        }
        let is_default = local == "default-style";
        let mut name = own.remove("style:name").unwrap_or_default();
        if name.is_empty() {
            name = own.get("draw:name").cloned().unwrap_or_default();
        }
        let style = Style {
            title: own
                .remove("style:display-name")
                .unwrap_or_else(|| readable(&name)),
            parent: own
                .remove("style:parent-style-name")
                .filter(|parent| !parent.is_empty()),
            name,
            is_automatic,
            own,
            groups,
            scope,
            node,
        };
        if is_default {
            self.defaults.insert(family, style);
            return;
        }
        let key = (family, style.name.clone());
        if is_automatic {
            self.automatic.insert((scope, key), style);
        } else {
            self.order.push(key.clone());
            self.common.insert(key, style);
        }
    }

    pub fn find(&self, scope: Scope, family: &str, name: &str) -> Option<&Style> {
        let key = (family.to_owned(), name.to_owned());
        if let Some(style) = self.common.get(&key) {
            return self.automatic.get(&(scope, key)).or(Some(style));
        }
        self.automatic.get(&(scope, key))
    }

    pub fn default(&self, family: &str) -> Option<&Style> {
        self.defaults.get(family)
    }

    /// Общие стили одного семейства в порядке файла.
    pub fn named<'a>(&'a self, family: &'a str) -> impl Iterator<Item = &'a Style> {
        let keys = self.order.iter().filter(move |(own, _)| own == family);
        keys.filter_map(|key| self.common.get(key))
    }

    /// Стиль и его предки.
    pub fn lineage<'a>(
        &'a self,
        scope: Scope,
        family: &'a str,
        name: &str,
    ) -> impl Iterator<Item = &'a Style> {
        let first = self.find(scope, family, name);
        std::iter::successors(first, move |style| {
            self.find(scope, family, style.parent.as_deref()?)
        })
        .take(MAX_LINEAGE)
    }

    /// Всё, что получилось с учётом предков и умолчаний семейства.
    pub fn look(&self, scope: Scope, family: &str, name: Option<&str>) -> Look {
        let mut look = Look::default();
        let lineage = name
            .into_iter()
            .flat_map(|name| self.lineage(scope, family, name));
        for style in lineage.chain(self.default(family)) {
            for (group, props) in &style.groups {
                let known = look.groups.entry(group.clone()).or_default();
                for (name, value) in props {
                    if !known.contains_key(name) {
                        known.insert(name.clone(), value.clone());
                    }
                }
            }
        }
        look
    }

    /// Имя шрифта по объявлению.
    pub fn font(&self, props: &Props) -> Option<String> {
        if let Some(name) = props.get("style:font-name") {
            let known = self.fonts.get(name).cloned();
            return Some(known.unwrap_or_else(|| name.clone()));
        }
        props.get("fo:font-family").map(|name| plain_font(name))
    }
}

/// Первое имя из списка без кавычек.
fn plain_font(family: &str) -> String {
    let first = family.split(',').next().unwrap_or_default().trim();
    first.trim_matches(['\'', '"']).trim().to_owned()
}

/// `Heading_20_1` — это `Heading 1`: знаки вне имени XML записаны номерами.
fn readable(name: &str) -> String {
    let mut output = String::new();
    let mut rest = name;
    while let Some(start) = rest.find('_') {
        output.push_str(&rest[..start]);
        let tail = &rest[start + 1..];
        let symbol = tail.split_once('_').and_then(|(code, after)| {
            let is_code = (1..=6).contains(&code.len());
            let symbol = char::from_u32(u32::from_str_radix(code, 16).ok()?)?;
            (is_code && !symbol.is_control()).then_some((symbol, after))
        });
        match symbol {
            Some((symbol, after)) => {
                output.push(symbol);
                rest = after;
            }
            None => {
                output.push('_');
                rest = tail;
            }
        }
    }
    output + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_readable() {
        assert_eq!(readable("Heading_20_1"), "Heading 1");
        assert_eq!(readable("my_style"), "my_style");
        assert_eq!(readable("_"), "_");
        assert_eq!(plain_font("'Liberation Sans', Arial"), "Liberation Sans");
    }
}
