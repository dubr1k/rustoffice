//! Новые форматы ячеек. Каждый образуется копированием исходной записи, чтобы
//! сохранить защиту, рамки и другие свойства.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::{Package, ns};
use ro_sheets::{CellBorder, CellFormat, HorizontalAlign, RuleFormat, VerticalAlign, Workbook};

use super::after;
use super::conditional::Formats;
use crate::read::number;
use crate::read::styles::{BUILTIN, LINES, SIDES, read_differential};
use crate::{XlsxError, XlsxFile, blank};

const TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
/// Номера до 164 заняты встроенными форматами.
const FIRST_CUSTOM: u32 = 164;

pub(super) fn write(
    file: &XlsxFile,
    workbook: &Workbook,
    rules: Vec<&RuleFormat>,
    package: &mut Package,
) -> Result<Formats, XlsxError> {
    let added = workbook.formats.get(file.formats..).unwrap_or_default();
    if added.is_empty() && rules.is_empty() {
        return Ok(Formats::new());
    }
    let part = match file.package.related(&file.main, "styles")? {
        Some(name) if file.package.contains(&name) => name,
        _ => {
            let name = match file.main.rsplit_once('/') {
                Some((folder, _)) => format!("{folder}/styles.xml"),
                None => "styles.xml".into(),
            };
            package.add_part(&name, TYPE, blank::styles().into_bytes())?;
            package.add_relationship(&file.main, REL, &name)?;
            name
        }
    };
    let tree = package.xml(&part)?;
    let mut tables = Tables::new(&tree);
    for format in added {
        tables.add(format, &workbook.formats);
    }
    let mut formats = Formats::new();
    if !rules.is_empty() {
        let theme = ro_drawing::Theme::read(&file.package, &file.main)?;
        let known = read_differential(&tree, &theme);
        for format in rules {
            let at = match known.iter().position(|known| known == format) {
                Some(at) => at,
                None => {
                    let number = format.number.as_ref();
                    let number = number.map(|number| tables.number(number.code()));
                    let xml = super::differential::record(tables.prefix, format, number);
                    tables.differential.push(xml)
                }
            };
            formats.push((format.clone(), at as u32));
        }
    }
    let patch = tables.finish();
    package.patch(&part, patch)?;
    Ok(formats)
}

/// Номера числовых форматов, нужных вне ячеек. Недостающие добавляются.
pub(super) fn numbers(
    package: &mut Package,
    main: &str,
    codes: &[&str],
) -> Result<std::collections::HashMap<String, u32>, XlsxError> {
    let Some(part) = package.related(main, "styles")? else {
        return Ok(Default::default());
    };
    let tree = package.xml(&part)?;
    let mut tables = Tables::new(&tree);
    let own = codes.iter();
    let output = own
        .map(|code| ((*code).to_owned(), tables.number(code)))
        .collect();
    let patch = tables.finish();
    package.patch(&part, patch)?;
    Ok(output)
}

/// Список записей, который можно только дополнять.
struct List {
    name: &'static str,
    node: Option<NodeId>,
    known: Vec<NodeId>,
    added: Vec<String>,
}

impl List {
    fn new(tree: &XmlTree, name: &'static str) -> Self {
        let node = tree.child(tree.root(), ns::SHEET, name);
        Self {
            name,
            node,
            known: node
                .map(|node| tree.elements(node).collect())
                .unwrap_or_default(),
            added: Vec::new(),
        }
    }

    /// Номер такой же добавленной записи или новой.
    fn push(&mut self, xml: String) -> usize {
        let at = self.added.iter().position(|known| *known == xml);
        self.known.len()
            + at.unwrap_or_else(|| {
                self.added.push(xml);
                self.added.len() - 1
            })
    }
}

struct Tables<'a> {
    tree: &'a XmlTree,
    prefix: &'a str,
    numbers: List,
    fonts: List,
    fills: List,
    borders: List,
    records: List,
    differential: List,
    next_number: u32,
    codes: Vec<(String, u32)>,
}

impl<'a> Tables<'a> {
    fn new(tree: &'a XmlTree) -> Self {
        let numbers = List::new(tree, "numFmts");
        let codes: Vec<(String, u32)> = numbers
            .known
            .iter()
            .filter_map(|node| {
                let code = tree.attribute(*node, "formatCode")?.into_owned();
                Some((code, number(tree, *node, "numFmtId")?))
            })
            .collect();
        let next_number = codes.iter().map(|(_, id)| id + 1).max().unwrap_or(0);
        Self {
            tree,
            prefix: tree.prefix(tree.root()),
            numbers,
            fonts: List::new(tree, "fonts"),
            fills: List::new(tree, "fills"),
            borders: List::new(tree, "borders"),
            records: List::new(tree, "cellXfs"),
            differential: List::new(tree, "dxfs"),
            next_number: next_number.max(FIRST_CUSTOM),
            codes,
        }
    }

    fn add(&mut self, format: &CellFormat, all: &[CellFormat]) {
        let base = format.origin.map_or(0, |origin| origin.0 as usize);
        let record = self.records.known.get(base).copied();
        let default = CellFormat::default();
        let before = all.get(base).unwrap_or(&default);
        let of = |name: &str| record.and_then(|node| number::<usize>(self.tree, node, name));
        let mut font = of("fontId").unwrap_or(0);
        let mut fill = of("fillId").unwrap_or(0);
        let mut code = of("numFmtId").unwrap_or(0) as u32;
        let mut border = of("borderId").unwrap_or(0);
        let parent = of("xfId").unwrap_or(0);
        if !same_font(before, format) {
            let xml = self.font(font, before, format);
            font = self.fonts.push(xml);
        }
        if before.fill != format.fill {
            fill = match format.fill {
                Some(color) => {
                    let xml = self.fill(color);
                    self.fills.push(xml)
                }
                None => 0,
            };
        }
        if before.number != format.number {
            code = self.number(format.number.code());
        }
        let has_new_borders = before.borders != format.borders;
        if has_new_borders {
            let xml = self.border(border, before, format);
            border = self.borders.push(xml);
        }
        let locks = |own: &CellFormat| (own.is_locked, own.hides_formula);
        let has_new_locks = locks(before) != locks(format);
        let p = self.prefix;
        let mut extra = String::new();
        let mut inner = String::new();
        if let Some(node) = record {
            for attribute in self.tree.attributes(node) {
                let known = ["numFmtId", "fontId", "fillId", "borderId", "xfId"];
                let flags = [
                    "applyNumberFormat",
                    "applyFont",
                    "applyFill",
                    "applyAlignment",
                ];
                let is_replaced = has_new_borders && attribute.local == "applyBorder"
                    || has_new_locks && attribute.local == "applyProtection";
                if !known.contains(&attribute.local)
                    && !flags.contains(&attribute.local)
                    && !is_replaced
                {
                    extra.push_str(&self.tree.source()[attribute.full_range]);
                }
            }
        }
        if has_new_borders {
            extra.push_str(" applyBorder=\"1\"");
        }
        if has_new_locks {
            extra.push_str(" applyProtection=\"1\"");
        }
        let alignment = record.and_then(|node| self.tree.child(node, ns::SHEET, "alignment"));
        inner.push_str(&self.alignment(alignment, before, format));
        let known = |node| self.tree.child(node, ns::SHEET, "protection");
        let protection = record.and_then(known).filter(|_| has_new_locks);
        if has_new_locks {
            let (locked, hidden) = (u8::from(format.is_locked), u8::from(format.hides_formula));
            inner.push_str(&format!(
                "<{p}protection locked=\"{locked}\" hidden=\"{hidden}\"/>"
            ));
        }
        if let Some(node) = record {
            for child in self
                .tree
                .elements(node)
                .filter(|child| Some(*child) != alignment && Some(*child) != protection)
            {
                inner.push_str(self.tree.raw(child));
            }
        }
        let body = if inner.is_empty() {
            "/>".to_owned()
        } else {
            format!(">{inner}</{p}xf>")
        };
        // Записи нельзя объединять: номер должен совпасть с номером в модели.
        self.records.added.push(format!(
            "<{p}xf numFmtId=\"{code}\" fontId=\"{font}\" fillId=\"{fill}\" borderId=\"{border}\" xfId=\"{parent}\" \
             applyNumberFormat=\"1\" applyFont=\"1\" applyFill=\"1\" applyAlignment=\"1\"{extra}{body}"
        ));
    }

    fn number(&mut self, code: &str) -> u32 {
        if let Some((id, _)) = BUILTIN.iter().find(|(_, known)| *known == code) {
            return *id;
        }
        if let Some((_, id)) = self.codes.iter().find(|(known, _)| known == code) {
            return *id;
        }
        let id = self.next_number;
        self.next_number += 1;
        self.codes.push((code.to_owned(), id));
        let text = escape_attribute(code);
        let p = self.prefix;
        self.numbers.push(format!(
            "<{p}numFmt numFmtId=\"{id}\" formatCode=\"{text}\"/>"
        ));
        id
    }

    fn fill(&self, color: [u8; 3]) -> String {
        let p = self.prefix;
        let color = hex(color);
        format!(
            "<{p}fill><{p}patternFill patternType=\"solid\"><{p}fgColor rgb=\"{color}\"/><{p}bgColor indexed=\"64\"/></{p}patternFill></{p}fill>"
        )
    }

    /// Граница собирается из исходной: диагональ и нетронутые стороны вместе с
    /// цветами темы остаются прежними.
    fn border(&self, base: usize, before: &CellFormat, format: &CellFormat) -> String {
        let (tree, p) = (self.tree, self.prefix);
        let base = self.borders.known.get(base).copied();
        let (mut attributes, mut rest) = (String::new(), String::new());
        if let Some(node) = base {
            for attribute in tree.attributes(node) {
                attributes.push_str(&tree.source()[attribute.full_range]);
            }
            let others = tree.elements(node);
            for child in others.filter(|child| !SIDES.contains(&tree.local_name(*child))) {
                rest.push_str(tree.raw(child));
            }
        }
        let sides = SIDES.iter().zip(before.borders.iter().zip(&format.borders));
        let sides: String = sides
            .map(|(name, (old, new))| {
                let known = base.and_then(|node| tree.child(node, ns::SHEET, name));
                match known.filter(|_| old == new) {
                    Some(known) => tree.raw(known).to_owned(),
                    None => side(p, name, *new),
                }
            })
            .collect();
        format!("<{p}border{attributes}>{sides}{rest}</{p}border>")
    }

    /// Шрифт собирается из исходного. Порядок элементов задан схемой.
    fn font(&self, base: usize, before: &CellFormat, format: &CellFormat) -> String {
        const ORDER: [&str; 15] = [
            "b",
            "i",
            "strike",
            "condense",
            "extend",
            "outline",
            "shadow",
            "u",
            "vertAlign",
            "sz",
            "color",
            "name",
            "family",
            "charset",
            "scheme",
        ];
        let (tree, p) = (self.tree, self.prefix);
        let mut parts: Vec<(String, String)> = self
            .fonts
            .known
            .get(base)
            .map(|node| {
                tree.elements(*node)
                    .map(|child| {
                        (
                            tree.local_name(child).to_owned(),
                            tree.raw(child).to_owned(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut set = |name: &str, xml: Option<String>| {
            parts.retain(|(known, _)| known != name);
            if let Some(xml) = xml {
                parts.push((name.to_owned(), xml));
            }
        };
        let toggles = [
            ("b", before.bold, format.bold),
            ("i", before.italic, format.italic),
            ("strike", before.strike, format.strike),
            ("u", before.underline, format.underline),
        ];
        for (name, old, new) in toggles {
            if old != new {
                set(name, new.then(|| format!("<{p}{name}/>")));
            }
        }
        if before.size != format.size {
            set("sz", Some(format!("<{p}sz val=\"{}\"/>", format.size)));
        }
        if before.color != format.color {
            set(
                "color",
                format
                    .color
                    .map(|color| format!("<{p}color rgb=\"{}\"/>", hex(color))),
            );
        }
        if before.font != format.font {
            let name = escape_attribute(&format.font);
            set("name", Some(format!("<{p}name val=\"{name}\"/>")));
            // Схема темы вернула бы прежний шрифт.
            set("scheme", None);
        }
        parts.sort_by_key(|(name, _)| ORDER.iter().position(|known| known == name));
        let inner: String = parts.into_iter().map(|(_, xml)| xml).collect();
        format!("<{p}font>{inner}</{p}font>")
    }

    fn alignment(&self, node: Option<NodeId>, before: &CellFormat, format: &CellFormat) -> String {
        let (tree, p) = (self.tree, self.prefix);
        let same = before.horizontal == format.horizontal
            && before.vertical == format.vertical
            && before.wrap == format.wrap
            && before.indent == format.indent;
        if same {
            return node
                .map(|node| tree.raw(node).to_owned())
                .unwrap_or_default();
        }
        // Нетронутые свойства остаются как в файле: модель различает не все
        // виды выравнивания Excel.
        let changed = [
            ("horizontal", before.horizontal != format.horizontal),
            ("vertical", before.vertical != format.vertical),
            ("wrapText", before.wrap != format.wrap),
            ("indent", before.indent != format.indent),
        ];
        let is_changed = |name: &str| changed.contains(&(name, true));
        let mut attributes: String = node
            .map(|node| {
                tree.attributes(node)
                    .into_iter()
                    .filter(|a| !is_changed(a.local))
                    .map(|a| tree.source()[a.full_range].to_owned())
                    .collect()
            })
            .unwrap_or_default();
        let horizontal = match format.horizontal {
            HorizontalAlign::General => None,
            HorizontalAlign::Left => Some("left"),
            HorizontalAlign::Center => Some("center"),
            HorizontalAlign::Right => Some("right"),
        };
        let vertical = match format.vertical {
            VerticalAlign::Top => Some("top"),
            VerticalAlign::Center => Some("center"),
            VerticalAlign::Bottom => None,
        };
        for (name, value) in [("horizontal", horizontal), ("vertical", vertical)] {
            if let Some(value) = value.filter(|_| is_changed(name)) {
                attributes.push_str(&format!(" {name}=\"{value}\""));
            }
        }
        if format.wrap && is_changed("wrapText") {
            attributes.push_str(" wrapText=\"1\"");
        }
        if format.indent > 0 && is_changed("indent") {
            attributes.push_str(&format!(" indent=\"{}\"", format.indent));
        }
        if attributes.is_empty() {
            return String::new();
        }
        format!("<{p}alignment{attributes}/>")
    }

    fn finish(self) -> Patch {
        let tree = self.tree;
        let mut patch = Patch::new();
        for list in [
            &self.numbers,
            &self.fonts,
            &self.fills,
            &self.borders,
            &self.records,
            &self.differential,
        ] {
            if list.added.is_empty() {
                continue;
            }
            let items = list.added.concat();
            let count = list.known.len() + list.added.len();
            match list.node.and_then(|node| Some((node, tree.inner(node)?))) {
                Some((node, inner)) => {
                    patch.set_attribute(tree, node, "count", Some(&count.to_string()));
                    patch.insert(inner.end, items);
                }
                None => {
                    let (p, name) = (self.prefix, list.name);
                    let xml = format!("<{p}{name} count=\"{count}\">{items}</{p}{name}>");
                    match list.node {
                        Some(empty) => patch.replace(tree.span(empty), xml),
                        // Числовые форматы идут первыми, форматы правил после
                        // стилей. Остальные списки есть всегда.
                        None if name == "dxfs" => {
                            patch.insert(after(tree, &["cellXfs", "cellStyles"]), xml);
                        }
                        None => patch.insert(tree.open_tag(tree.root()).end, xml),
                    }
                }
            }
        }
        patch
    }
}

pub(super) fn side(p: &str, name: &str, border: Option<CellBorder>) -> String {
    let line = border.and_then(|border| {
        let mut lines = LINES.iter();
        let (line, _) = lines.find(|(_, known)| *known == border.line)?;
        Some((*line, border.color))
    });
    let Some((line, color)) = line else {
        return format!("<{p}{name}/>");
    };
    let color = match color {
        Some(color) => format!("rgb=\"{}\"", hex(color)),
        None => "auto=\"1\"".to_owned(),
    };
    format!("<{p}{name} style=\"{line}\"><{p}color {color}/></{p}{name}>")
}

pub(super) fn hex([red, green, blue]: [u8; 3]) -> String {
    format!("FF{red:02X}{green:02X}{blue:02X}")
}

fn same_font(a: &CellFormat, b: &CellFormat) -> bool {
    a.bold == b.bold
        && a.italic == b.italic
        && a.underline == b.underline
        && a.strike == b.strike
        && a.font == b.font
        && a.size == b.size
        && a.color == b.color
}
