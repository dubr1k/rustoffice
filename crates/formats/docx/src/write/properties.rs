//! Точечное изменение `w:rPr` и `w:pPr`. Незнакомые свойства остаются.

use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::ns;
use ro_writer::{Alignment, Fill, ParagraphEdges, ParagraphFormat, TextFormat};

/// Порядок элементов задан схемой, Word проверяет его при открытии.
const RUN_ORDER: &[&str] = &[
    "rStyle",
    "rFonts",
    "b",
    "bCs",
    "i",
    "iCs",
    "caps",
    "smallCaps",
    "strike",
    "dstrike",
    "outline",
    "shadow",
    "emboss",
    "imprint",
    "noProof",
    "snapToGrid",
    "vanish",
    "webHidden",
    "color",
    "spacing",
    "w",
    "kern",
    "position",
    "sz",
    "szCs",
    "highlight",
    "u",
    "effect",
    "bdr",
    "shd",
    "fitText",
    "vertAlign",
    "rtl",
    "cs",
    "em",
    "lang",
    "eastAsianLayout",
    "specVanish",
    "oMath",
    "rPrChange",
];
const PARAGRAPH_ORDER: &[&str] = &[
    "pStyle",
    "keepNext",
    "keepLines",
    "pageBreakBefore",
    "framePr",
    "widowControl",
    "numPr",
    "suppressLineNumbers",
    "pBdr",
    "shd",
    "tabs",
    "suppressAutoHyphens",
    "kinsoku",
    "wordWrap",
    "overflowPunct",
    "topLinePunct",
    "autoSpaceDE",
    "autoSpaceDN",
    "bidi",
    "adjustRightInd",
    "snapToGrid",
    "spacing",
    "ind",
    "contextualSpacing",
    "mirrorIndents",
    "suppressOverlap",
    "jc",
    "textDirection",
    "textAlignment",
    "textboxTightWrap",
    "outlineLvl",
    "divId",
    "cnfStyle",
    "rPr",
    "sectPr",
    "pPrChange",
];

const CELL_ORDER: &[&str] = &[
    "cnfStyle",
    "tcW",
    "gridSpan",
    "hMerge",
    "vMerge",
    "tcBorders",
    "shd",
    "noWrap",
    "tcMar",
    "textDirection",
    "tcFitText",
    "vAlign",
    "hideMark",
    "headers",
];

const STYLE_ORDER: &[&str] = &[
    "name",
    "aliases",
    "basedOn",
    "next",
    "link",
    "autoRedefine",
    "hidden",
    "uiPriority",
    "semiHidden",
    "unhideWhenUsed",
    "qFormat",
    "locked",
    "personal",
    "personalCompose",
    "personalReply",
    "rsid",
    "pPr",
    "rPr",
    "tblPr",
    "trPr",
    "tcPr",
    "tblStylePr",
];

/// Элемент свойств, который собирается заново из исходных частей.
pub(super) struct Properties<'a> {
    prefix: &'a str,
    name: &'static str,
    order: &'static [&'static str],
    children: Vec<(String, String)>,
    source: Option<(&'a XmlTree, NodeId)>,
}

impl<'a> Properties<'a> {
    pub fn run(tree: &'a XmlTree, prefix: &'a str, node: Option<NodeId>) -> Self {
        Self::read(tree, prefix, node, "rPr", RUN_ORDER)
    }

    pub fn paragraph(tree: &'a XmlTree, prefix: &'a str, node: Option<NodeId>) -> Self {
        Self::read(tree, prefix, node, "pPr", PARAGRAPH_ORDER)
    }

    pub fn cell(tree: &'a XmlTree, prefix: &'a str, node: Option<NodeId>) -> Self {
        Self::read(tree, prefix, node, "tcPr", CELL_ORDER)
    }

    /// Содержимое `w:style`. Его атрибуты пишет вызывающий.
    pub fn style(tree: &'a XmlTree, prefix: &'a str, node: Option<NodeId>) -> Self {
        Self::read(tree, prefix, node, "style", STYLE_ORDER)
    }

    fn read(
        tree: &'a XmlTree,
        prefix: &'a str,
        node: Option<NodeId>,
        name: &'static str,
        order: &'static [&'static str],
    ) -> Self {
        let children = node
            .into_iter()
            .flat_map(|node| tree.elements(node))
            .map(|child| {
                (
                    tree.local_name(child).to_owned(),
                    tree.raw(child).to_owned(),
                )
            })
            .collect();
        Self {
            prefix,
            name,
            order,
            children,
            source: node.map(|node| (tree, node)),
        }
    }

    /// Оставляет только перечисленные части.
    pub fn retain(&mut self, names: &[&str]) {
        let is_listed = |name: &String| names.contains(&name.as_str());
        self.children.retain(|(known, _)| is_listed(known));
    }

    pub fn remove(&mut self, name: &str) {
        self.children.retain(|(known, _)| known != name);
    }

    /// Заменяет элемент или ставит его на место, заданное схемой.
    pub fn set(&mut self, name: &str, xml: String) {
        if let Some(slot) = self.children.iter_mut().find(|(known, _)| known == name) {
            slot.1 = xml;
            return;
        }
        let rank = |name: &str| self.order.iter().position(|known| *known == name);
        let own = rank(name);
        let at = self
            .children
            .iter()
            .position(|(known, _)| rank(known) > own)
            .unwrap_or(self.children.len());
        self.children.insert(at, (name.to_owned(), xml));
    }

    /// Ставит готовый элемент, пустой убирает.
    pub fn put(&mut self, name: &str, xml: String) {
        match xml.is_empty() {
            true => self.remove(name),
            false => self.set(name, xml),
        }
    }

    pub fn set_value(&mut self, name: &str, value: Option<&str>) {
        match value {
            Some(value) => {
                let value = escape_attribute(value);
                self.set(
                    name,
                    format!("<{0}{name} {0}val=\"{value}\"/>", self.prefix),
                );
            }
            None => self.remove(name),
        }
    }

    fn set_toggle(&mut self, name: &str, value: Option<bool>) {
        match value {
            Some(true) => self.set(name, format!("<{}{name}/>", self.prefix)),
            Some(false) => self.set_value(name, Some("0")),
            None => self.remove(name),
        }
    }

    /// Переносит различия между двумя оформлениями.
    pub fn restyle(&mut self, from: &TextFormat, to: &TextFormat) {
        if from.style != to.style {
            self.set_value("rStyle", to.style.as_deref());
        }
        if from.font != to.font {
            self.set_font(to.font.as_deref());
        }
        if from.bold != to.bold {
            self.set_toggle("b", to.bold);
        }
        if from.italic != to.italic {
            self.set_toggle("i", to.italic);
        }
        if from.strike != to.strike {
            self.set_toggle("strike", to.strike);
        }
        if from.underline != to.underline {
            let value = to.underline.map(|on| if on { "single" } else { "none" });
            self.set_value("u", value);
        }
        if from.color != to.color {
            let value = to.color.map(|[r, g, b]| format!("{r:02X}{g:02X}{b:02X}"));
            self.set_value("color", value.as_deref());
        }
        if from.fill != to.fill {
            self.set_value("highlight", None);
            self.set_fill(to.fill);
        }
        if from.half_points != to.half_points {
            let value = to.half_points.map(|size| size.to_string());
            self.set_value("sz", value.as_deref());
            self.set_value("szCs", value.as_deref());
        }
    }

    /// Меняет шрифт латиницы и кириллицы. Шрифт иероглифов остаётся прежним.
    fn set_font(&mut self, font: Option<&str>) {
        let known = self.source.and_then(|(tree, node)| {
            let fonts = tree.child(node, ns::WORD, "rFonts")?;
            Some((tree, fonts))
        });
        let font = font.map(escape_attribute);
        let Some((tree, fonts)) = known else {
            let xml = font.map(|font| {
                let attributes = ["ascii", "hAnsi", "cs"];
                let attributes =
                    attributes.map(|name| format!(" {}{name}=\"{font}\"", self.prefix));
                format!("<{}rFonts{}/>", self.prefix, attributes.concat())
            });
            self.put("rFonts", xml.unwrap_or_default());
            return;
        };
        let values = [
            ("ascii", font.clone()),
            ("hAnsi", font.clone()),
            ("cs", font),
            ("asciiTheme", None),
            ("hAnsiTheme", None),
            ("cstheme", None),
        ];
        let xml = super::metrics::update(tree, Some(fonts), "rFonts", &values);
        self.set("rFonts", xml);
    }

    pub fn set_style(&mut self, style: Option<&str>) {
        self.set_value("pStyle", style);
    }

    pub fn pagination(&mut self, from: &ParagraphFormat, to: &ParagraphFormat) {
        for (name, old, new) in [
            ("keepNext", from.keep_with_next, to.keep_with_next),
            ("keepLines", from.keep_lines, to.keep_lines),
            (
                "pageBreakBefore",
                from.page_break_before,
                to.page_break_before,
            ),
            ("widowControl", from.widow_control, to.widow_control),
        ] {
            if old != new {
                self.set_toggle(name, new);
            }
        }
        if from.contextual != to.contextual {
            self.set_toggle("contextualSpacing", to.contextual);
        }
        if from.fill != to.fill {
            self.set_fill(to.fill);
        }
        if from.edges != to.edges {
            self.set_edges(to.edges);
        }
    }

    fn set_fill(&mut self, fill: Option<Fill>) {
        let p = self.prefix;
        let xml = fill.map(|fill| {
            let color = fill
                .color()
                .map(|[r, g, b]| format!("{r:02X}{g:02X}{b:02X}"));
            let color = color.unwrap_or_else(|| "auto".to_owned());
            format!("<{p}shd {p}val=\"clear\" {p}color=\"auto\" {p}fill=\"{color}\"/>")
        });
        self.put("shd", xml.unwrap_or_default());
    }

    fn set_edges(&mut self, edges: Option<ParagraphEdges>) {
        let p = self.prefix;
        let xml = edges.map(|edges| {
            let names = ["top", "left", "bottom", "right"];
            let sides = names.iter().zip(edges.0).filter_map(|(name, side)| {
                let (style, space) = side?;
                let color = style.color.map(|[r, g, b]| format!("{r:02X}{g:02X}{b:02X}"));
                let color = color.unwrap_or_else(|| "auto".to_owned());
                let size = style.eighths;
                Some(format!(
                    "<{p}{name} {p}val=\"single\" {p}sz=\"{size}\" {p}space=\"{space}\" {p}color=\"{color}\"/>"
                ))
            });
            format!("<{p}pBdr>{}</{p}pBdr>", sides.collect::<String>())
        });
        self.put("pBdr", xml.unwrap_or_default());
    }

    pub fn set_alignment(&mut self, alignment: Option<Alignment>) {
        let value = alignment.map(|alignment| match alignment {
            Alignment::Start => "left",
            Alignment::Center => "center",
            Alignment::End => "right",
            Alignment::Justify => "both",
        });
        self.set_value("jc", value);
    }

    /// Список `0` отменяет список, который задаёт стиль.
    pub fn set_list(&mut self, list: Option<(&str, u8)>) {
        match list {
            Some((list, level)) => {
                let p = self.prefix;
                let list = escape_attribute(list);
                self.set(
                    "numPr",
                    format!("<{p}numPr><{p}ilvl {p}val=\"{level}\"/><{p}numId {p}val=\"{list}\"/></{p}numPr>"),
                );
            }
            None => self.remove("numPr"),
        }
    }

    /// Убирает то, что не должно повториться в копии абзаца: границу раздела,
    /// историю оформления и отметки об исправлении знака абзаца.
    pub fn forget_identity(&mut self, tree: &'a XmlTree, node: Option<NodeId>) {
        self.remove("sectPr");
        self.remove("pPrChange");
        let mark = node
            .into_iter()
            .flat_map(|node| tree.elements(node))
            .find(|child| tree.local_name(*child) == "rPr");
        if mark.is_some() {
            let mut inner = Self::run(tree, self.prefix, mark);
            for name in ["ins", "del", "moveFrom", "moveTo", "rPrChange"] {
                inner.remove(name);
            }
            match inner.to_xml() {
                xml if xml.is_empty() => self.remove("rPr"),
                xml => self.set("rPr", xml),
            }
        }
    }

    pub fn inner_xml(&self) -> String {
        self.children.iter().map(|(_, xml)| xml.as_str()).collect()
    }

    pub fn to_xml(&self) -> String {
        if self.children.is_empty() {
            return String::new();
        }
        let inner = self.inner_xml();
        format!("<{0}{1}>{inner}</{0}{1}>", self.prefix, self.name)
    }
}
