//! Мелкие записи, общие для частей диаграммы.

use std::fmt::Write as _;

use ro_charts::DataRange;
use ro_codecs::xml::{NodeId, XmlTree, escape_text};
use ro_opc::ns;

/// Префиксы и объявления новой записи.
pub(super) struct Pen<'a> {
    /// Префикс диаграммы вместе с двоеточием.
    pub c: &'a str,
    /// Цвета темы: совпавший цвет записывается ссылкой на неё.
    pub accents: &'a [[u8; 3]],
}

impl Pen<'_> {
    /// Пространство DrawingML объявлено у каждой новой записи: у корня чужого
    /// файла его может не быть.
    fn open(&self, name: &str) -> String {
        format!("<{}{name} xmlns:a=\"{}\">", self.c, ns::DRAWING)
    }

    pub fn value(&self, name: &str, value: impl std::fmt::Display) -> String {
        format!("<{}{name} val=\"{value}\"/>", self.c)
    }

    pub fn flag(&self, name: &str, is_on: bool) -> String {
        self.value(name, u8::from(is_on))
    }

    pub fn wrap(&self, name: &str, inner: &str) -> String {
        let c = self.c;
        format!("<{c}{name}>{inner}</{c}{name}>")
    }

    pub fn fill(&self, color: [u8; 3]) -> String {
        let known = self.accents.iter().position(|accent| *accent == color);
        let color = match known {
            Some(index) => format!("<a:schemeClr val=\"accent{}\"/>", index + 1),
            None => {
                let [red, green, blue] = color;
                format!("<a:srgbClr val=\"{red:02X}{green:02X}{blue:02X}\"/>")
            }
        };
        format!("<a:solidFill>{color}</a:solidFill>")
    }

    /// Оформление фигуры: заливка или линия.
    pub fn look(&self, inner: &str) -> String {
        format!("{}{inner}</{}spPr>", self.open("spPr"), self.c)
    }

    /// Название диаграммы или оси.
    pub fn title(&self, text: &str, size: Option<u32>, is_upright: bool) -> String {
        let size = size.map_or(String::new(), |size| format!(" sz=\"{size}\""));
        let turn = match is_upright {
            true => " rot=\"-5400000\" vert=\"horz\"",
            false => "",
        };
        let mut lines = String::new();
        for line in text.split('\n') {
            let line = escape_text(line);
            let _ = write!(
                lines,
                "<a:p><a:pPr><a:defRPr{size}/></a:pPr><a:r><a:rPr{size}/><a:t>{line}</a:t></a:r></a:p>"
            );
        }
        let rich = format!(
            "{}<a:bodyPr{turn}/><a:lstStyle/>{lines}</{}rich>",
            self.open("rich"),
            self.c
        );
        let inner = self.wrap("tx", &rich) + &self.flag("overlay", false);
        self.wrap("title", &inner)
    }

    /// Кегль всех надписей.
    pub fn text(&self, size: u32) -> String {
        format!(
            "{}<a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"{size}\"/></a:pPr><a:endParaRPr lang=\"en-US\"/></a:p></{}txPr>",
            self.open("txPr"),
            self.c
        )
    }

    fn points<T>(
        &self,
        name: &str,
        format: &str,
        points: &[T],
        text: impl Fn(&T) -> Option<String>,
    ) -> String {
        let c = self.c;
        let mut inner = format!("{format}<{c}ptCount val=\"{}\"/>", points.len());
        for (index, point) in points.iter().enumerate() {
            if let Some(text) = text(point) {
                let text = escape_text(&text);
                let _ = write!(inner, "<{c}pt idx=\"{index}\"><{c}v>{text}</{c}v></{c}pt>");
            }
        }
        self.wrap(name, &inner)
    }

    fn formula(&self, name: &str, formula: &str, cache: &str) -> String {
        let formula = self.wrap("f", &escape_text(formula));
        self.wrap(name, &(formula + cache))
    }

    /// Название ряда. `None` — его нет.
    pub fn name(&self, data: &DataRange<String>) -> Option<String> {
        let inner = match &data.formula {
            Some(formula) => {
                let cache = self.points("strCache", "", &data.points, |text| Some(text.clone()));
                self.formula("strRef", formula, &cache)
            }
            None if data.points.is_empty() => return None,
            None => self.wrap("v", &escape_text(&data.points.join(" "))),
        };
        Some(self.wrap("tx", &inner))
    }

    /// Подписи категорий.
    pub fn texts(&self, name: &str, data: &DataRange<String>) -> Option<String> {
        let text = |text: &String| Some(text.clone()).filter(|text| !text.is_empty());
        let inner = match &data.formula {
            Some(formula) => {
                let cache = self.points("strCache", "", &data.points, text);
                self.formula("strRef", formula, &cache)
            }
            None if data.points.is_empty() => return None,
            None => self.points("strLit", "", &data.points, text),
        };
        Some(self.wrap(name, &inner))
    }

    pub fn numbers(
        &self,
        name: &str,
        data: &DataRange<Option<f64>>,
        is_percent: bool,
    ) -> Option<String> {
        let format = self.wrap("formatCode", if is_percent { "0%" } else { "General" });
        let text = |value: &Option<f64>| {
            let value = value.filter(|value| value.is_finite())?;
            Some(value.to_string())
        };
        let inner = match &data.formula {
            Some(formula) => {
                let cache = self.points("numCache", &format, &data.points, text);
                self.formula("numRef", formula, &cache)
            }
            None if data.points.is_empty() => return None,
            None => self.points("numLit", &format, &data.points, text),
        };
        Some(self.wrap(name, &inner))
    }
}

/// Прежние записи названных элементов, в порядке списка.
pub(super) fn kept(tree: &XmlTree, node: NodeId, names: &[&str]) -> String {
    let all = names
        .iter()
        .flat_map(|name| tree.children_named(node, ns::CHART, name));
    all.map(|node| tree.raw(node)).collect()
}
