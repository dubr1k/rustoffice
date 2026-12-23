//! Чтение OMML. `None` означает, что запись содержит больше, чем уравнение.

use ro_codecs::xml::{NodeId, NodeKind, XmlTree};
use ro_equations::{Node, Placement, Row, Style, is_limit_name, usual_placement};
use ro_opc::ns;

use super::Look;

const MAX_DEPTH: usize = 60;

pub(super) struct Reader<'a> {
    tree: &'a XmlTree,
    depth: usize,
    runs: Vec<(Style, &'a str)>,
    controls: Vec<&'a str>,
    grows: Vec<&'a str>,
}

/// Свойства элемента: имя и значение `m:val`.
type Properties = Vec<(String, Option<String>)>;

impl<'a> Reader<'a> {
    pub fn new(tree: &'a XmlTree) -> Self {
        Self {
            tree,
            depth: 0,
            runs: Vec::new(),
            controls: Vec::new(),
            grows: Vec::new(),
        }
    }

    /// Общее оформление. Разное у разных частей пришлось бы потерять.
    pub fn look(self) -> Option<Look<'a>> {
        let mut runs: Vec<(Style, &str)> = Vec::new();
        for (style, raw) in self.runs {
            match runs.iter().find(|(known, _)| *known == style) {
                Some((_, known)) if *known != raw => return None,
                Some(_) => {}
                None => runs.push((style, raw)),
            }
        }
        Some(Look {
            runs,
            control: uniform(&self.controls)?,
            grow: uniform(&self.grows)?,
        })
    }

    /// Содержимое формулы или одной её части.
    pub fn row(&mut self, node: NodeId) -> Option<Row> {
        self.depth += 1;
        if self.depth > MAX_DEPTH || !self.is_clean(node) {
            return None;
        }
        let mut row = Row::default();
        for child in self.tree.elements(node) {
            if self.tree.namespace(child) != ns::MATH {
                return None;
            }
            row.push(self.node(child)?);
        }
        self.depth -= 1;
        Some(row)
    }

    /// Нет ли у элемента атрибутов и текста между вложенными элементами.
    fn is_clean(&self, node: NodeId) -> bool {
        let is_known = |kind, raw: &str| match kind {
            NodeKind::Element => true,
            NodeKind::Text => raw.trim().is_empty(),
            _ => false,
        };
        let mut children = self.tree.children(node);
        self.tree.attributes(node).is_empty()
            && children.all(|child| is_known(self.tree.kind(child), self.tree.raw(child)))
    }

    fn node(&mut self, node: NodeId) -> Option<Node> {
        match self.tree.local_name(node) {
            "r" => self.run(node),
            "f" => {
                let ([top, bottom], properties) = self.parts(node, "fPr", ["num", "den"])?;
                allow(&properties, |name, value| name == "type" && value == "bar")?;
                Some(Node::Fraction {
                    top: self.row(top)?,
                    bottom: self.row(bottom)?,
                })
            }
            "sSub" => {
                let ([base, sub], properties) = self.parts(node, "sSubPr", ["e", "sub"])?;
                allow(&properties, |_, _| false)?;
                Some(Node::Script {
                    base: self.row(base)?,
                    sub: Some(self.row(sub)?),
                    sup: None,
                })
            }
            "sSup" => {
                let ([base, sup], properties) = self.parts(node, "sSupPr", ["e", "sup"])?;
                allow(&properties, |_, _| false)?;
                Some(Node::Script {
                    base: self.row(base)?,
                    sub: None,
                    sup: Some(self.row(sup)?),
                })
            }
            "sSubSup" => {
                let names = ["e", "sub", "sup"];
                let ([base, sub, sup], properties) = self.parts(node, "sSubSupPr", names)?;
                allow(&properties, |name, value| {
                    name == "alnScr" && flag(value) == Some(false)
                })?;
                Some(Node::Script {
                    base: self.row(base)?,
                    sub: Some(self.row(sub)?),
                    sup: Some(self.row(sup)?),
                })
            }
            "rad" => {
                let ([degree, body], properties) = self.parts(node, "radPr", ["deg", "e"])?;
                allow(&properties, |name, value| {
                    name == "degHide" && flag(value).is_some()
                })?;
                Some(Node::Root {
                    degree: self.hidden(degree, &properties, "degHide")?,
                    body: self.row(body)?,
                })
            }
            "nary" => self.operator(node),
            "d" => self.fence(node),
            "m" => self.matrix(node),
            "eqArr" => {
                let (rows, properties) = self.list(node, "eqArrPr", "e")?;
                allow(&properties, |name, value| match name {
                    "baseJc" => value == "center",
                    "maxDist" | "objDist" => flag(value) == Some(false),
                    "rSpRule" | "rSp" => value == "0",
                    _ => false,
                })?;
                let rows: Option<Vec<Row>> = rows.into_iter().map(|row| self.row(row)).collect();
                Some(Node::Lines(rows?))
            }
            "func" => {
                let ([name, body], properties) = self.parts(node, "funcPr", ["fName", "e"])?;
                allow(&properties, |_, _| false)?;
                let (name, low, high) = self.function(name)?;
                Some(Node::Function {
                    name,
                    low,
                    high,
                    body: self.row(body)?,
                })
            }
            "acc" => {
                let ([body], properties) = self.parts(node, "accPr", ["e"])?;
                allow(&properties, |name, _| name == "chr")?;
                let mark = match value(&properties, "chr") {
                    Some(text) => single(&text?)?,
                    None => '\u{302}',
                };
                Some(Node::Accent {
                    mark,
                    body: self.row(body)?,
                })
            }
            "bar" => {
                let ([body], properties) = self.parts(node, "barPr", ["e"])?;
                allow(&properties, |name, value| {
                    name == "pos" && matches!(value, "top" | "bot")
                })?;
                let is_over = value(&properties, "pos") == Some(Some("top".to_owned()));
                Some(Node::Bar {
                    is_over,
                    body: self.row(body)?,
                })
            }
            _ => None,
        }
    }

    fn run(&mut self, node: NodeId) -> Option<Node> {
        let tree = self.tree;
        if !self.is_clean(node) {
            return None;
        }
        let mut style = Style::Italic;
        let mut look = "";
        let mut text = String::new();
        for child in tree.elements(node) {
            match (tree.namespace(child), tree.local_name(child)) {
                (ns::MATH, "rPr") => style = self.style(child)?,
                (ns::WORD, "rPr") => look = tree.raw(child),
                (ns::MATH, "t") => text.push_str(&node_text(tree, child)),
                _ => return None,
            }
        }
        self.runs.push((style, look));
        Some(Node::Text { text, style })
    }

    fn style(&self, node: NodeId) -> Option<Style> {
        let mut style = Style::Italic;
        let mut properties = self.tree.elements(node);
        if let Some(child) = properties.next() {
            let (name, value) = self.property(child)?;
            style = match (name.as_str(), value.as_deref()) {
                ("nor", value) if flag(value.unwrap_or("1"))? => Style::Words,
                ("sty", Some("i")) => Style::Italic,
                ("sty", Some("p")) => Style::Plain,
                ("sty", Some("b")) => Style::Bold,
                ("sty", Some("bi")) => Style::BoldItalic,
                _ => return None,
            };
        }
        properties.next().is_none().then_some(style)
    }

    fn property(&self, node: NodeId) -> Option<(String, Option<String>)> {
        let tree = self.tree;
        if tree.namespace(node) != ns::MATH || tree.elements(node).next().is_some() {
            return None;
        }
        let value = match &tree.attributes(node)[..] {
            [] => None,
            [only] if only.local == "val" && only.namespace == ns::MATH => {
                Some(only.value.clone().into_owned())
            }
            _ => return None,
        };
        Some((tree.local_name(node).to_owned(), value))
    }

    /// Части элемента в заданном порядке и его свойства.
    fn parts<const N: usize>(
        &mut self,
        node: NodeId,
        properties: &str,
        names: [&str; N],
    ) -> Option<([NodeId; N], Properties)> {
        let (found, known) = self.children(node, properties)?;
        let is_same = found.len() == N
            && found
                .iter()
                .zip(names)
                .all(|(child, name)| self.tree.local_name(*child) == name);
        let found: [NodeId; N] = found.try_into().ok()?;
        is_same.then_some((found, known))
    }

    /// Одинаковые части, число которых заранее неизвестно.
    fn list(
        &mut self,
        node: NodeId,
        properties: &str,
        name: &str,
    ) -> Option<(Vec<NodeId>, Properties)> {
        let (found, known) = self.children(node, properties)?;
        let mut names = found.iter().map(|child| self.tree.local_name(*child));
        names.all(|found| found == name).then_some((found, known))
    }

    fn children(&mut self, node: NodeId, name: &str) -> Option<(Vec<NodeId>, Properties)> {
        let tree = self.tree;
        if !self.is_clean(node) {
            return None;
        }
        let mut children: Vec<NodeId> = tree.elements(node).collect();
        if children
            .iter()
            .any(|child| tree.namespace(*child) != ns::MATH)
        {
            return None;
        }
        let mut properties = Vec::new();
        let mut control = "";
        if let Some(first) = children.first().copied()
            && tree.local_name(first) == name
        {
            children.remove(0);
            for child in tree.elements(first) {
                if tree.is(child, ns::MATH, "ctrlPr") {
                    // Отметку исправления нельзя повторять в нескольких знаках.
                    let mut inner = tree.elements(child);
                    if !inner.all(|inner| tree.is(inner, ns::WORD, "rPr")) {
                        return None;
                    }
                    control = tree.raw(child);
                } else if tree.is(child, ns::MATH, "mcs") {
                    properties.push(("mcs".into(), Some(self.columns(child)?)));
                } else {
                    properties.push(self.property(child)?);
                }
            }
        }
        self.controls.push(control);
        Some((children, properties))
    }

    /// Число столбцов матрицы. Выравнивание бывает только по середине.
    fn columns(&self, node: NodeId) -> Option<String> {
        let tree = self.tree;
        let mut total = 0usize;
        for group in tree.elements(node) {
            let properties = tree.child(group, ns::MATH, "mcPr")?;
            let mut count = 1;
            for child in tree.elements(properties) {
                let (name, value) = self.property(child)?;
                match (name.as_str(), value?) {
                    ("count", value) => count = value.parse().ok()?,
                    ("mcJc", value) if value == "center" => {}
                    _ => return None,
                }
            }
            total = total.checked_add(count)?;
        }
        Some(total.to_string())
    }

    /// Часть, которую свойство `name` прячет. Спрятанная часть пуста.
    fn hidden(&mut self, node: NodeId, properties: &Properties, name: &str) -> Option<Option<Row>> {
        let row = self.row(node)?;
        let is_hidden = match value(properties, name) {
            Some(value) => flag(value.as_deref().unwrap_or("1"))?,
            None => false,
        };
        match is_hidden {
            true => row.is_empty().then_some(None),
            false => Some(Some(row)),
        }
    }

    fn operator(&mut self, node: NodeId) -> Option<Node> {
        let names = ["sub", "sup", "e"];
        let ([sub, sup, body], properties) = self.parts(node, "naryPr", names)?;
        allow(&properties, |name, value| match name {
            "chr" => true,
            "limLoc" => matches!(value, "undOvr" | "subSup"),
            "grow" | "subHide" | "supHide" => flag(value).is_some(),
            _ => false,
        })?;
        let symbol = match value(&properties, "chr") {
            Some(text) => single(&text?)?,
            None => '∫',
        };
        let placement = match value(&properties, "limLoc") {
            Some(Some(place)) if place == "undOvr" => Placement::UnderOver,
            Some(_) => Placement::Side,
            None => usual_placement(symbol),
        };
        let grow = self
            .tree
            .path(node, ns::MATH, &["naryPr", "grow"])
            .map_or("", |node| self.tree.raw(node));
        self.grows.push(grow);
        Some(Node::Operator {
            symbol,
            placement,
            sub: self.hidden(sub, &properties, "subHide")?,
            sup: self.hidden(sup, &properties, "supHide")?,
            body: self.row(body)?,
        })
    }

    fn fence(&mut self, node: NodeId) -> Option<Node> {
        let (parts, properties) = self.list(node, "dPr", "e")?;
        allow(&properties, |name, value| match name {
            "begChr" | "sepChr" | "endChr" => true,
            "grow" => flag(value) == Some(true),
            "shp" => value == "centered",
            _ => false,
        })?;
        let side = |name: &str, usual: char| match value(&properties, name) {
            None => Some(Some(usual)),
            Some(Some(text)) if text.is_empty() => Some(None),
            Some(text) => single(&text?).map(Some),
        };
        let separator = match parts.len() {
            // С одной частью разделитель не виден.
            0 | 1 => '|',
            _ => side("sepChr", '|')??,
        };
        let rows: Option<Vec<Row>> = parts.into_iter().map(|part| self.row(part)).collect();
        Some(Node::Fence {
            open: side("begChr", '(')?,
            separator,
            close: side("endChr", ')')?,
            parts: rows?,
        })
    }

    fn matrix(&mut self, node: NodeId) -> Option<Node> {
        let (lines, properties) = self.list(node, "mPr", "mr")?;
        allow(&properties, |name, value| match name {
            "mcs" => true,
            "baseJc" => value == "center",
            "plcHide" => flag(value) == Some(false),
            "rSpRule" | "cGpRule" | "rSp" | "cSp" | "cGp" => value == "0",
            _ => false,
        })?;
        let mut rows = Vec::new();
        for line in lines {
            let mut cells = self.tree.elements(line);
            if !self.is_clean(line) || !cells.all(|cell| self.tree.is(cell, ns::MATH, "e")) {
                return None;
            }
            let cells: Vec<NodeId> = self.tree.elements(line).collect();
            let cells: Option<Vec<Row>> = cells.into_iter().map(|cell| self.row(cell)).collect();
            rows.push(cells?);
        }
        let width = rows.first().map_or(0, Vec::len);
        let declared = value(&properties, "mcs").flatten();
        let is_even = rows.iter().all(|row| row.len() == width)
            && declared.is_none_or(|count| count == width.to_string());
        is_even.then_some(Node::Matrix(rows))
    }

    /// Имя функции вместе с индексами.
    fn function(&mut self, node: NodeId) -> Option<(String, Option<Row>, Option<Row>)> {
        let mut name = node;
        let (mut low, mut high) = (None, None);
        if let Some(limit) = self.only(name, "limLow") {
            let ([base, under], properties) = self.parts(limit, "limLowPr", ["e", "lim"])?;
            allow(&properties, |_, _| false)?;
            low = Some(self.row(under)?);
            name = base;
        }
        let is_under = low.is_some();
        let scripts = ["sSub", "sSup", "sSubSup"];
        if let Some(script) = scripts.iter().find_map(|kind| self.only(name, kind)) {
            let Node::Script { base, sub, sup } = self.node(script)? else {
                return None;
            };
            if is_under && sub.is_some() {
                return None;
            }
            low = low.or(sub);
            high = sup;
            return self.named(&base, is_under, low, high);
        }
        let base = self.row(name)?;
        self.named(&base, is_under, low, high)
    }

    fn named(
        &self,
        base: &Row,
        is_under: bool,
        low: Option<Row>,
        high: Option<Row>,
    ) -> Option<(String, Option<Row>, Option<Row>)> {
        let [
            Node::Text {
                text,
                style: Style::Plain,
            },
        ] = base.nodes()
        else {
            return None;
        };
        // Место нижнего индекса следует из имени, иначе запись его потеряет.
        let is_usual = low.is_none() || is_under == is_limit_name(text);
        is_usual.then(|| (text.clone(), low, high))
    }

    fn only(&self, node: NodeId, name: &str) -> Option<NodeId> {
        let mut children = self.tree.elements(node);
        let first = children.next()?;
        (children.next().is_none() && self.tree.is(first, ns::MATH, name)).then_some(first)
    }
}

fn uniform<'a>(found: &[&'a str]) -> Option<Option<&'a str>> {
    let Some(first) = found.first() else {
        return Some(None);
    };
    let is_same = found.iter().all(|raw| raw == first);
    is_same.then(|| Some(*first).filter(|raw| !raw.is_empty()))
}

/// Проверяет, что все свойства понятны. Отсутствующее значение — «включено».
fn allow(properties: &Properties, is_known: impl Fn(&str, &str) -> bool) -> Option<()> {
    let mut properties = properties.iter();
    properties
        .all(|(name, value)| is_known(name, value.as_deref().unwrap_or("1")))
        .then_some(())
}

fn value(properties: &Properties, name: &str) -> Option<Option<String>> {
    let found = properties.iter().find(|(known, _)| known == name);
    found.map(|(_, value)| value.clone())
}

fn flag(value: &str) -> Option<bool> {
    match value {
        "1" | "on" | "true" => Some(true),
        "0" | "off" | "false" => Some(false),
        _ => None,
    }
}

fn single(text: &str) -> Option<char> {
    let mut symbols = text.chars();
    symbols.next().filter(|_| symbols.next().is_none())
}

/// Текст элемента. Крайние пробелы без `xml:space="preserve"` не считаются.
fn node_text(tree: &XmlTree, node: NodeId) -> String {
    let raw = tree.text(node);
    let is_kept = tree
        .attributes(node)
        .iter()
        .any(|own| own.local == "space" && own.value == "preserve");
    let text = match is_kept {
        true => raw.as_str(),
        false => raw.trim_matches([' ', '\t', '\n', '\r']),
    };
    let known = text
        .chars()
        .filter(|symbol| !symbol.is_control() || symbol.is_ascii_whitespace());
    known
        .map(|symbol| match symbol.is_ascii_whitespace() {
            true => ' ',
            false => symbol,
        })
        .collect()
}
