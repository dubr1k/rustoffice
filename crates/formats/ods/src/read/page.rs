//! Печать: бумага, поля, колонтитулы и печатаемые области.

use ro_codecs::xml::NodeId;
use ro_ledger::Sheet;
use ro_odf::units::{percent, points};
use ro_odf::{Part, Scope};
use ro_sheets::{Paper, PrintScale, PrintSetup};

use super::Reader;
use crate::{FIELDS, formula};

const INCH: f64 = 72.0;

impl Reader<'_> {
    pub(super) fn page(&mut self, table: NodeId, style: Option<&str>, sheet: &mut Sheet) {
        let setup = &mut sheet.extras.print;
        let areas = self.part.attribute(table, "table:print-ranges");
        let areas = formula::address::ranges(areas.as_deref().unwrap_or_default());
        setup.areas = areas.into_iter().map(|(_, range)| range).collect();
        let styles = &self.file.styles;
        let master = style.and_then(|name| {
            let mut lineage = styles.lineage(Scope::Content, "table", name);
            lineage.find_map(|style| style.own("style:master-page-name"))
        });
        let scope = styles.common_scope();
        let part = styles.part(scope);
        let masters = part.child(part.root(), "office:master-styles");
        let master = masters.and_then(|masters| {
            let wanted = master.unwrap_or("Default");
            let mut pages = part.children(masters, "style:master-page");
            pages.find(|node| part.attribute(*node, "style:name").as_deref() == Some(wanted))
        });
        let Some(master) = master else {
            return;
        };
        let layout = part.attribute(master, "style:page-layout-name");
        let layout = layout.and_then(|name| styles.find(scope, "page-layout", &name));
        // Высота колонтитула входит в поле листа Excel.
        let mut bands = [0.0; 2];
        if let Some(layout) = layout {
            let own = styles.part(layout.scope);
            for (at, name) in ["style:header-style", "style:footer-style"]
                .iter()
                .enumerate()
            {
                let node = own.child(layout.node, name);
                let node = node.and_then(|node| own.child(node, "style:header-footer-properties"));
                let get = |name: &str| node.and_then(|node| points(&own.attribute(node, name)?));
                let height = get("svg:height").or_else(|| get("fo:min-height"));
                bands[at] = height.unwrap_or(0.0);
            }
            paper(&|name| layout.get("page-layout", name), setup);
        }
        let names = ["style:header", "style:footer"];
        for (at, name) in names.iter().enumerate() {
            let Some(node) = part.child(master, name) else {
                continue;
            };
            if part.attribute(node, "style:display").as_deref() == Some("false") {
                continue;
            }
            let text = band(part, node);
            if text.is_empty() {
                continue;
            }
            // Расстояние до колонтитула — это поле страницы, а поле листа
            // начинается под ним.
            setup.margins[4 + at] = setup.margins[2 + at];
            setup.margins[2 + at] += bands[at] / INCH;
            match at {
                0 => setup.header = text,
                _ => setup.footer = text,
            }
        }
    }
}

fn paper<'a>(get: &dyn Fn(&str) -> Option<&'a str>, setup: &mut PrintSetup) {
    let length = |name: &str| get(name).and_then(points);
    setup.is_landscape = get("style:print-orientation") == Some("landscape");
    if let Some((width, height)) = length("fo:page-width").zip(length("fo:page-height")) {
        setup.is_landscape |= width > height;
        let (short, long) = (width.min(height), width.max(height));
        let mut all = Paper::ALL.into_iter();
        let known =
            all.find(|own| (own.width - short).abs() < 4.0 && (own.height - long).abs() < 4.0);
        setup.paper = known.map_or(Paper::A4, |own| own.code);
    }
    let whole = length("fo:margin");
    for (at, side) in ["left", "right", "top", "bottom"].iter().enumerate() {
        let own = length(&format!("fo:margin-{side}")).or(whole);
        setup.margins[at] = own.map_or(setup.margins[at], |own| (own / INCH).clamp(0.0, 20.0));
    }
    let number = |name: &str| get(name).and_then(|own| own.parse::<u32>().ok());
    if let Some(share) = get("style:scale-to").and_then(percent) {
        setup.scale = PrintScale::Percent((share.round() as u32).clamp(10, 400));
    }
    // Число страниц без ширины и высоты Excel записать не может, ближе всего
    // лист в одну страницу шириной.
    let wide = number("style:scale-to-X").or_else(|| number("loext:scale-to-X"));
    let tall = number("style:scale-to-Y").or_else(|| number("loext:scale-to-Y"));
    if wide.is_some() || tall.is_some() {
        setup.scale = PrintScale::Fit {
            wide: wide.unwrap_or(0).min(32_767),
            tall: tall.unwrap_or(0).min(32_767),
        };
    } else if let Some(count) = number("style:scale-to-pages") {
        setup.scale = PrintScale::Fit {
            wide: 1,
            tall: count.min(32_767),
        };
    }
    let centering = get("style:table-centering").unwrap_or_default();
    setup.is_centered = [
        matches!(centering, "horizontal" | "both"),
        matches!(centering, "vertical" | "both"),
    ];
    let mut shown = get("style:print").unwrap_or_default().split_whitespace();
    setup.has_grid = shown.clone().any(|own| own == "grid");
    setup.has_headings = shown.any(|own| own == "headers");
    setup.goes_across = get("style:print-page-order") == Some("ltr");
}

/// Колонтитул в записи Excel.
fn band(part: &Part, node: NodeId) -> String {
    let regions = [
        ("style:region-left", "&L"),
        ("style:region-center", "&C"),
        ("style:region-right", "&R"),
    ];
    let mut output = String::new();
    for (name, code) in regions {
        if let Some(region) = part.child(node, name) {
            let text = lines(part, region);
            if !text.is_empty() {
                output += &format!("{code}{text}");
            }
        }
    }
    if output.is_empty() {
        let text = lines(part, node);
        if !text.is_empty() {
            output = format!("&C{text}");
        }
    }
    // Длиннее Excel не хранит.
    output.chars().take(PrintSetup::MAX_BAND).collect()
}

fn lines(part: &Part, node: NodeId) -> String {
    let lines = part.children(node, "text:p").map(|paragraph| {
        let mut output = String::new();
        codes(part, paragraph, &mut output, 0);
        output
    });
    let lines: Vec<String> = lines.collect();
    lines.join("\n").trim().to_owned()
}

fn codes(part: &Part, node: NodeId, output: &mut String, depth: usize) {
    for child in part.nodes(node) {
        if let Some(text) = part.characters(child) {
            *output += &text.replace('&', "&&");
            continue;
        }
        let ("text", name) = part.name(child) else {
            continue;
        };
        if let Some((code, _)) = FIELDS.iter().find(|(_, own)| *own == name) {
            output.push('&');
            output.push(*code);
        } else if name == "s" {
            output.push(' ');
        } else if name == "title" {
            *output += "&F";
        } else if depth < 16 {
            codes(part, child, output, depth + 1);
        }
    }
}
