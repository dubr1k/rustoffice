//! Таблица форматов `cellXfs`.

use std::collections::HashMap;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::Theme;
use ro_opc::ns;
use ro_sheets::{
    BorderLine, CellBorder, CellBorders, CellFormat, HorizontalAlign, NumberFormat, RuleFormat,
    StyleId, VerticalAlign,
};

use super::{flag, number};

/// Форматы, которые файл не описывает, а задаёт только номером.
pub const BUILTIN: &[(u32, &str)] = &[
    (0, "General"),
    (1, "0"),
    (2, "0.00"),
    (3, "#,##0"),
    (4, "#,##0.00"),
    (9, "0%"),
    (10, "0.00%"),
    (11, "0.00E+00"),
    (12, "# ?/?"),
    (13, "# ??/??"),
    (14, "m/d/yyyy"),
    (15, "d-mmm-yy"),
    (16, "d-mmm"),
    (17, "mmm-yy"),
    (18, "h:mm AM/PM"),
    (19, "h:mm:ss AM/PM"),
    (20, "h:mm"),
    (21, "h:mm:ss"),
    (22, "m/d/yyyy h:mm"),
    (37, "#,##0 ;(#,##0)"),
    (38, "#,##0 ;[Red](#,##0)"),
    (39, "#,##0.00;(#,##0.00)"),
    (40, "#,##0.00;[Red](#,##0.00)"),
    (41, "_(* #,##0_);_(* \\(#,##0\\);_(* \"-\"_);_(@_)"),
    (42, "_($* #,##0_);_($* \\(#,##0\\);_($* \"-\"_);_(@_)"),
    (43, "_(* #,##0.00_);_(* \\(#,##0.00\\);_(* \"-\"??_);_(@_)"),
    (
        44,
        "_($* #,##0.00_);_($* \\(#,##0.00\\);_($* \"-\"??_);_(@_)",
    ),
    (45, "mm:ss"),
    (46, "[h]:mm:ss"),
    (47, "mmss.0"),
    (48, "##0.0E+0"),
    (49, "@"),
    // Даты и время восточноазиатских книг: вид зависит от страны, поэтому
    // показываются обычными. Стоят в конце, чтобы запись выбирала номера 14 и 21.
    (27, "m/d/yyyy"),
    (28, "m/d/yyyy"),
    (29, "m/d/yyyy"),
    (30, "m/d/yyyy"),
    (31, "m/d/yyyy"),
    (32, "h:mm:ss"),
    (33, "h:mm:ss"),
    (34, "h:mm:ss"),
    (35, "h:mm:ss"),
    (36, "m/d/yyyy"),
    (50, "m/d/yyyy"),
    (51, "m/d/yyyy"),
    (52, "m/d/yyyy"),
    (53, "m/d/yyyy"),
    (54, "m/d/yyyy"),
    (55, "m/d/yyyy"),
    (56, "m/d/yyyy"),
    (57, "m/d/yyyy"),
    (58, "m/d/yyyy"),
];

fn children(tree: &XmlTree, name: &str) -> Vec<NodeId> {
    tree.child(tree.root(), ns::SHEET, name)
        .map(|list| tree.elements(list).collect())
        .unwrap_or_default()
}

/// Коды числовых форматов книги по номерам.
pub(crate) fn codes(tree: &XmlTree) -> HashMap<u32, String> {
    let mut codes: HashMap<u32, String> = BUILTIN
        .iter()
        .map(|(id, code)| (*id, (*code).to_owned()))
        .collect();
    for node in children(tree, "numFmts") {
        if let Some((id, code)) =
            number(tree, node, "numFmtId").zip(tree.attribute(node, "formatCode"))
        {
            codes.insert(id, code.into_owned());
        }
    }
    codes
}

pub(super) fn read(tree: &XmlTree, theme: &Theme) -> Vec<CellFormat> {
    // Повторяющиеся коды разбираются один раз.
    let numbers: HashMap<u32, NumberFormat> = codes(tree)
        .into_iter()
        .map(|(id, code)| (id, NumberFormat::new(&code)))
        .collect();
    let (fonts, fills, borders) = (
        children(tree, "fonts"),
        children(tree, "fills"),
        children(tree, "borders"),
    );
    let mut formats: Vec<CellFormat> = children(tree, "cellXfs")
        .into_iter()
        .enumerate()
        .map(|(index, node)| {
            let part = |list: &[NodeId], name: &str| {
                number::<usize>(tree, node, name).and_then(|at| list.get(at).copied())
            };
            let mut format = CellFormat {
                origin: Some(StyleId(index as u32)),
                ..CellFormat::default()
            };
            if let Some(known) = number(tree, node, "numFmtId").and_then(|id: u32| numbers.get(&id))
            {
                format.number = known.clone();
            }
            if let Some(font) = part(&fonts, "fontId") {
                read_font(tree, font, theme, &mut format);
            }
            if let Some(fill) = part(&fills, "fillId") {
                format.fill = read_fill(tree, fill, theme);
            }
            if let Some(border) = part(&borders, "borderId") {
                format.borders = read_borders(tree, border, theme);
            }
            if let Some(alignment) = tree.child(node, ns::SHEET, "alignment") {
                read_alignment(tree, alignment, &mut format);
            }
            if let Some(protection) = tree.child(node, ns::SHEET, "protection") {
                format.is_locked = flag(tree, protection, "locked").unwrap_or(true);
                format.hides_formula = flag(tree, protection, "hidden").unwrap_or(false);
            }
            format
        })
        .collect();
    if formats.is_empty() {
        formats.push(CellFormat::default());
    }
    formats
}

/// Отличительные форматы `dxfs`: их накладывают правила.
pub(crate) fn read_differential(tree: &XmlTree, theme: &Theme) -> Vec<RuleFormat> {
    let list = children(tree, "dxfs").into_iter();
    list.map(|node| {
        let part = |name: &str| tree.child(node, ns::SHEET, name);
        let mut format = RuleFormat::default();
        for child in part("font")
            .into_iter()
            .flat_map(|font| tree.elements(font))
        {
            let on = flag(tree, child, "val").unwrap_or(true);
            match tree.local_name(child) {
                "b" => format.bold = Some(on),
                "i" => format.italic = Some(on),
                "strike" => format.strike = Some(on),
                "u" => {
                    let kind = tree.attribute(child, "val");
                    format.underline = Some(kind.as_deref() != Some("none"));
                }
                "color" => format.color = theme.color(tree, child),
                _ => {}
            }
        }
        let pattern = part("fill").and_then(|fill| tree.child(fill, ns::SHEET, "patternFill"));
        if let Some(pattern) = pattern
            && tree.attribute(pattern, "patternType").as_deref() != Some("none")
        {
            // Сплошную заливку Excel хранит здесь цветом фона, а не узора.
            let color = |name: &str| theme.color(tree, tree.child(pattern, ns::SHEET, name)?);
            format.fill = color("bgColor").or_else(|| color("fgColor"));
        }
        if let Some(border) = part("border") {
            format.borders = read_borders(tree, border, theme);
        }
        let code = part("numFmt").and_then(|node| tree.attribute(node, "formatCode"));
        format.number = code.map(|code| NumberFormat::new(&code));
        format
    })
    .collect()
}

fn read_font(tree: &XmlTree, node: NodeId, theme: &Theme, format: &mut CellFormat) {
    for child in tree.elements(node) {
        let on = || flag(tree, child, "val").unwrap_or(true);
        match tree.local_name(child) {
            "b" => format.bold = on(),
            "i" => format.italic = on(),
            "strike" => format.strike = on(),
            "u" => format.underline = tree.attribute(child, "val").as_deref() != Some("none"),
            "sz" => format.size = number(tree, child, "val").unwrap_or(format.size),
            "color" => format.color = theme.color(tree, child),
            "name" => {
                if let Some(name) = tree.attribute(child, "val") {
                    format.font = name.into_owned();
                }
            }
            _ => {}
        }
    }
}

fn read_fill(tree: &XmlTree, node: NodeId, theme: &Theme) -> Option<[u8; 3]> {
    let pattern = tree.child(node, ns::SHEET, "patternFill")?;
    match tree.attribute(pattern, "patternType").as_deref() {
        None | Some("none" | "gray125") => None,
        _ => theme.color(tree, tree.child(pattern, ns::SHEET, "fgColor")?),
    }
}

/// Названия линий в файле.
pub const LINES: [(&str, BorderLine); 13] = [
    ("hair", BorderLine::Hair),
    ("dotted", BorderLine::Dotted),
    ("dashed", BorderLine::Dashed),
    ("dashDot", BorderLine::DashDot),
    ("dashDotDot", BorderLine::DashDotDot),
    ("thin", BorderLine::Thin),
    ("mediumDashed", BorderLine::MediumDashed),
    ("mediumDashDot", BorderLine::MediumDashDot),
    ("mediumDashDotDot", BorderLine::MediumDashDotDot),
    ("slantDashDot", BorderLine::SlantDashDot),
    ("medium", BorderLine::Medium),
    ("thick", BorderLine::Thick),
    ("double", BorderLine::Double),
];

/// Стороны в том порядке, в каком их хранит модель и требует схема.
pub(crate) const SIDES: [&str; 4] = ["left", "right", "top", "bottom"];

fn read_borders(tree: &XmlTree, node: NodeId, theme: &Theme) -> CellBorders {
    SIDES.map(|side| {
        let side = tree.child(node, ns::SHEET, side)?;
        let name = tree.attribute(side, "style")?;
        let line = LINES.iter().find(|(known, _)| *known == name)?.1;
        let color = tree.child(side, ns::SHEET, "color");
        Some(CellBorder {
            line,
            color: color.and_then(|color| theme.color(tree, color)),
        })
    })
}

fn read_alignment(tree: &XmlTree, node: NodeId, format: &mut CellFormat) {
    format.horizontal = match tree.attribute(node, "horizontal").as_deref() {
        Some("left" | "justify" | "distributed" | "fill") => HorizontalAlign::Left,
        Some("center" | "centerContinuous") => HorizontalAlign::Center,
        Some("right") => HorizontalAlign::Right,
        _ => HorizontalAlign::General,
    };
    format.vertical = match tree.attribute(node, "vertical").as_deref() {
        Some("top") => VerticalAlign::Top,
        Some("center" | "justify" | "distributed") => VerticalAlign::Center,
        _ => VerticalAlign::Bottom,
    };
    format.wrap = flag(tree, node, "wrapText") == Some(true);
    let indent = tree.attribute(node, "indent");
    let indent = indent.and_then(|own| own.trim().parse().ok());
    format.indent = indent.unwrap_or(0u8).min(CellFormat::MAX_INDENT);
}
