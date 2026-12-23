//! Изменение `a:rPr` без потери незнакомых свойств.

use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_drawing::look::color_xml;
use ro_slides::{Caps, TextStyle};

/// Порядок дочерних элементов задан схемой.
const ORDER: [&str; 20] = [
    "ln",
    "noFill",
    "solidFill",
    "gradFill",
    "blipFill",
    "pattFill",
    "grpFill",
    "effectLst",
    "effectDag",
    "highlight",
    "uLnTx",
    "uLn",
    "uFillTx",
    "uFill",
    "latin",
    "ea",
    "cs",
    "sym",
    "hlinkClick",
    "hlinkMouseOver",
];
const FILLS: [&str; 6] = [
    "noFill",
    "solidFill",
    "gradFill",
    "blipFill",
    "pattFill",
    "grpFill",
];

/// Свойства с перенесёнными различиями. Имя элемента задаётся отдельно:
/// те же свойства хранит `endParaRPr`.
pub(super) fn properties(
    known: Option<(&XmlTree, NodeId)>,
    p: &str,
    name: &str,
    from: &TextStyle,
    to: &TextStyle,
) -> String {
    let mut attributes: Vec<(String, String)> = Vec::new();
    let mut children: Vec<(String, String)> = Vec::new();
    if let Some((tree, node)) = known {
        for attribute in tree.attributes(node) {
            let raw = tree.source()[attribute.full_range].to_owned();
            attributes.push((attribute.local.to_owned(), raw));
        }
        for child in tree.elements(node) {
            children.push((
                tree.local_name(child).to_owned(),
                tree.raw(child).to_owned(),
            ));
        }
    }
    let mut set = |name: &str, value: Option<String>| {
        let raw = value.map(|value| format!(" {name}=\"{value}\""));
        let at = attributes.iter().position(|(known, _)| known == name);
        match (at, raw) {
            (Some(at), Some(raw)) => attributes[at].1 = raw,
            (Some(at), None) => {
                attributes.remove(at);
            }
            (None, Some(raw)) => attributes.push((name.to_owned(), raw)),
            (None, None) => {}
        }
    };
    let digit = |on: bool| if on { "1".to_owned() } else { "0".to_owned() };
    if from.bold != to.bold {
        set("b", to.bold.map(digit));
    }
    if from.italic != to.italic {
        set("i", to.italic.map(digit));
    }
    if from.underline != to.underline {
        let value = to.underline.map(|on| if on { "sng" } else { "none" });
        set("u", value.map(str::to_owned));
    }
    if from.strike != to.strike {
        let value = to
            .strike
            .map(|on| if on { "sngStrike" } else { "noStrike" });
        set("strike", value.map(str::to_owned));
    }
    if from.baseline != to.baseline {
        set("baseline", to.baseline.map(|shift| shift.to_string()));
    }
    if from.caps != to.caps {
        let value = to.caps.map(|caps| match caps {
            Caps::None => "none",
            Caps::Small => "small",
            Caps::All => "all",
        });
        set("cap", value.map(str::to_owned));
    }
    if from.centipoints != to.centipoints {
        set("sz", to.centipoints.map(|size| size.to_string()));
    }
    let mut place = |names: &[&str], name: &str, xml: Option<String>| {
        children.retain(|(known, _)| !names.contains(&known.as_str()));
        if let Some(xml) = xml {
            let rank = |name: &str| ORDER.iter().position(|known| *known == name);
            let own = rank(name);
            let at = children
                .iter()
                .position(|(known, _)| rank(known).is_none_or(|rank| Some(rank) > own));
            children.insert(at.unwrap_or(children.len()), (name.to_owned(), xml));
        }
    };
    if from.color != to.color {
        let xml = to
            .color
            .as_ref()
            .map(|color| format!("<{p}solidFill>{}</{p}solidFill>", color_xml(color, p)));
        place(&FILLS, "solidFill", xml);
    }
    if from.font != to.font {
        let xml = to
            .font
            .as_ref()
            .map(|font| format!("<{p}latin typeface=\"{}\"/>", escape_attribute(font)));
        place(&["latin"], "latin", xml);
    }
    if attributes.is_empty() && children.is_empty() {
        return String::new();
    }
    let attributes: String = attributes.into_iter().map(|(_, raw)| raw).collect();
    let inner: String = children.into_iter().map(|(_, raw)| raw).collect();
    if inner.is_empty() {
        format!("<{p}{name}{attributes}/>")
    } else {
        format!("<{p}{name}{attributes}>{inner}</{p}{name}>")
    }
}
