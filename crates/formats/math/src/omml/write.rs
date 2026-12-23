//! Запись уравнения в OMML.

use ro_codecs::xml::{escape_attribute, escape_text};
use ro_equations::{Node, Placement, Row, Style, is_limit_name};

use super::Look;

pub(super) struct Writer<'a> {
    /// Префикс с двоеточием.
    prefix: &'a str,
    look: &'a Look<'a>,
}

impl<'a> Writer<'a> {
    pub fn new(prefix: &'a str, look: &'a Look<'a>) -> Self {
        Self { prefix, look }
    }

    pub fn row(&self, row: &Row) -> String {
        row.nodes().iter().map(|node| self.node(node)).collect()
    }

    fn element(&self, name: &str, inner: &str) -> String {
        match inner.is_empty() {
            true => format!("<{}{name}/>", self.prefix),
            false => format!("<{0}{name}>{inner}</{0}{name}>", self.prefix),
        }
    }

    fn part(&self, name: &str, row: &Row) -> String {
        self.element(name, &self.row(row))
    }

    fn value(&self, name: &str, value: &str) -> String {
        format!(
            "<{0}{name} {0}val=\"{1}\"/>",
            self.prefix,
            escape_attribute(value)
        )
    }

    fn symbol(&self, name: &str, symbol: Option<char>) -> String {
        self.value(name, &symbol.map(String::from).unwrap_or_default())
    }

    /// Свойства элемента. Пустые не записываются.
    fn properties(&self, name: &str, own: &str) -> String {
        let all = own.to_owned() + self.look.control.unwrap_or_default();
        match all.is_empty() {
            true => String::new(),
            false => self.element(name, &all),
        }
    }

    fn node(&self, node: &Node) -> String {
        let (name, properties, parts) = match node {
            Node::Text { text, style } => return self.run(text, *style),
            Node::Fraction { top, bottom } => (
                "f",
                self.properties("fPr", ""),
                self.part("num", top) + &self.part("den", bottom),
            ),
            Node::Script { base, sub, sup } => {
                return self.script(&self.row(base), sub.as_ref(), sup.as_ref());
            }
            Node::Root { degree, body } => {
                let hide = match degree {
                    Some(_) => String::new(),
                    None => self.value("degHide", "1"),
                };
                let degree = degree.as_ref().map(|row| self.row(row));
                let degree = self.element("deg", &degree.unwrap_or_default());
                (
                    "rad",
                    self.properties("radPr", &hide),
                    degree + &self.part("e", body),
                )
            }
            Node::Operator {
                symbol,
                placement,
                sub,
                sup,
                body,
            } => {
                let place = match placement {
                    Placement::UnderOver => "undOvr",
                    Placement::Side => "subSup",
                };
                let mut own = self.symbol("chr", Some(*symbol)) + &self.value("limLoc", place);
                own.push_str(self.look.grow.unwrap_or_default());
                let mut parts = String::new();
                for (name, hide, limit) in [("sub", "subHide", sub), ("sup", "supHide", sup)] {
                    if limit.is_none() {
                        own.push_str(&self.value(hide, "1"));
                    }
                    let inner = limit.as_ref().map(|row| self.row(row));
                    parts.push_str(&self.element(name, &inner.unwrap_or_default()));
                }
                (
                    "nary",
                    self.properties("naryPr", &own),
                    parts + &self.part("e", body),
                )
            }
            Node::Fence {
                open,
                separator,
                close,
                parts,
            } => {
                let mut own = self.symbol("begChr", *open);
                if parts.len() > 1 {
                    own.push_str(&self.symbol("sepChr", Some(*separator)));
                }
                own.push_str(&self.symbol("endChr", *close));
                let parts = parts.iter().map(|part| self.part("e", part)).collect();
                ("d", self.properties("dPr", &own), parts)
            }
            Node::Matrix(rows) => {
                let width = rows.first().map_or(0, Vec::len);
                let count = self.value("count", &width.to_string()) + &self.value("mcJc", "center");
                let group = self.element("mc", &self.element("mcPr", &count));
                let own = self.element("mcs", &group);
                let line = |row: &Vec<Row>| {
                    let cells: String = row.iter().map(|cell| self.part("e", cell)).collect();
                    self.element("mr", &cells)
                };
                (
                    "m",
                    self.properties("mPr", &own),
                    rows.iter().map(line).collect(),
                )
            }
            Node::Lines(rows) => (
                "eqArr",
                self.properties("eqArrPr", ""),
                rows.iter().map(|row| self.part("e", row)).collect(),
            ),
            Node::Function {
                name,
                low,
                high,
                body,
            } => {
                let name = self.function(name, low.as_ref(), high.as_ref());
                (
                    "func",
                    self.properties("funcPr", ""),
                    self.element("fName", &name) + &self.part("e", body),
                )
            }
            Node::Accent { mark, body } => (
                "acc",
                self.properties("accPr", &self.symbol("chr", Some(*mark))),
                self.part("e", body),
            ),
            Node::Bar { is_over, body } => {
                let place = self.value("pos", if *is_over { "top" } else { "bot" });
                (
                    "bar",
                    self.properties("barPr", &place),
                    self.part("e", body),
                )
            }
        };
        self.element(name, &(properties + &parts))
    }

    fn run(&self, text: &str, style: Style) -> String {
        let style_name = match style {
            Style::Italic => None,
            Style::Plain => Some(self.value("sty", "p")),
            Style::Bold => Some(self.value("sty", "b")),
            Style::BoldItalic => Some(self.value("sty", "bi")),
            Style::Words => Some(self.element("nor", "")),
        };
        let properties = style_name.map(|name| self.element("rPr", &name));
        let space = match text.starts_with(' ') || text.ends_with(' ') || text.contains("  ") {
            true => " xml:space=\"preserve\"",
            false => "",
        };
        let body = format!(
            "{}{}<{3}t{space}>{2}</{3}t>",
            properties.unwrap_or_default(),
            self.run_look(style),
            escape_text(text),
            self.prefix
        );
        self.element("r", &body)
    }

    /// Новое начертание берёт шрифт и цвет у того, которое в формуле уже есть.
    fn run_look(&self, style: Style) -> &str {
        let runs = &self.look.runs;
        let own = runs.iter().find(|(known, _)| *known == style);
        own.or(runs.first()).map_or("", |(_, raw)| *raw)
    }

    fn script(&self, base: &str, sub: Option<&Row>, sup: Option<&Row>) -> String {
        let name = match (sub, sup) {
            (Some(_), Some(_)) => "sSubSup",
            (Some(_), None) => "sSub",
            _ => "sSup",
        };
        let mut body = self.properties(&format!("{name}Pr"), "") + &self.element("e", base);
        for (name, row) in [("sub", sub), ("sup", sup)] {
            if let Some(row) = row {
                body.push_str(&self.part(name, row));
            }
        }
        self.element(name, &body)
    }

    fn function(&self, name: &str, low: Option<&Row>, high: Option<&Row>) -> String {
        let text = self.run(name, Style::Plain);
        if !is_limit_name(name) {
            return match (low, high) {
                (None, None) => text,
                _ => self.script(&text, low, high),
            };
        }
        let text = match high {
            Some(_) => self.script(&text, None, high),
            None => text,
        };
        let Some(low) = low else { return text };
        let properties = self.properties("limLowPr", "");
        let parts = self.element("e", &text) + &self.part("lim", low);
        self.element("limLow", &(properties + &parts))
    }
}
