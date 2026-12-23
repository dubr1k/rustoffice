//! Свойства элемента `w:sdtPr`. При записи меняются только правленые, а
//! незнакомые остаются.

use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_i18n::Language;
use ro_opc::ns;
use ro_writer::{CheckBox, Choice, Control, ControlKind, DateField};

use super::{binding, text};
use crate::read::{attribute, is_on};

const WORD14: &str = "http://schemas.microsoft.com/office/word/2010/wordml";

/// Порядок свойств по схеме. Вид элемента стоит последним.
const ORDER: [&str; 11] = [
    "rPr",
    "alias",
    "tag",
    "id",
    "lock",
    "placeholder",
    "temporary",
    "showingPlcHdr",
    "dataBinding",
    "label",
    "tabIndex",
];

/// Настройки элемента. `None` — такой вид модель не правит.
pub(super) fn read(tree: &XmlTree, node: NodeId) -> Option<Control> {
    let Some(properties) = tree.child(node, ns::WORD, "sdtPr") else {
        return Some(Control::default());
    };
    let value = |name: &str| {
        let child = tree.child(properties, ns::WORD, name)?;
        attribute(tree, child, "val")
    };
    let lock = value("lock").unwrap_or_default();
    let is_prompt = tree
        .child(properties, ns::WORD, "showingPlcHdr")
        .is_some_and(|node| is_on(attribute(tree, node, "val").as_deref()));
    let content = tree.child(node, ns::WORD, "sdtContent");
    Some(Control {
        id: 0,
        kind: kind(tree, properties)?,
        title: value("alias").unwrap_or_default(),
        tag: value("tag").unwrap_or_default(),
        prompt: content
            .filter(|_| is_prompt)
            .map(|content| text(tree, content)),
        is_locked: matches!(lock.as_str(), "contentLocked" | "sdtContentLocked"),
        is_fixed: matches!(lock.as_str(), "sdtLocked" | "sdtContentLocked"),
        binding: binding::read(tree, properties),
    })
}

/// Элемент с видом: его имени нет среди общих свойств.
fn kind_node(tree: &XmlTree, properties: NodeId) -> Option<NodeId> {
    tree.elements(properties).find(|node| {
        let name = tree.local_name(*node);
        let is_common = tree.namespace(*node) == ns::WORD && ORDER.contains(&name);
        // Word 2013 хранит вид рамки и вторую связь в своём пространстве.
        !is_common && !["appearance", "color", "dataBinding", "webExtensionLinked"].contains(&name)
    })
}

fn kind(tree: &XmlTree, properties: NodeId) -> Option<ControlKind> {
    let Some(node) = kind_node(tree, properties) else {
        return Some(ControlKind::Rich);
    };
    if tree.namespace(node) != ns::WORD {
        return (tree.local_name(node) == "checkbox")
            .then(|| ControlKind::Check(check(tree, node)));
    }
    Some(match tree.local_name(node) {
        "richText" => ControlKind::Rich,
        "text" => ControlKind::Text,
        name @ ("dropDownList" | "comboBox") => ControlKind::List {
            items: choices(tree, node),
            is_open: name == "comboBox",
        },
        "date" => {
            let pattern = tree.child(node, ns::WORD, "dateFormat");
            let pattern = pattern.and_then(|node| attribute(tree, node, "val"));
            let day = attribute(tree, node, "fullDate");
            ControlKind::Date(DateField {
                pattern: pattern.unwrap_or_else(|| DateField::default().pattern),
                day: day.and_then(|day| day.get(..10).map(str::to_owned)),
            })
        }
        _ => return None,
    })
}

fn check(tree: &XmlTree, node: NodeId) -> CheckBox {
    let value = |name: &str| {
        let child = tree
            .elements(node)
            .find(|own| tree.local_name(*own) == name)?;
        tree.attribute(child, "val").map(|value| value.into_owned())
    };
    let symbol = |name: &str| {
        let code = u32::from_str_radix(&value(name)?, 16).ok()?;
        let symbol = char::from_u32(code).filter(|symbol| !symbol.is_control())?;
        Some(symbol.to_string())
    };
    let usual = CheckBox::default();
    CheckBox {
        is_on: value("checked").is_some_and(|value| is_on(Some(&value))),
        on: symbol("checkedState").unwrap_or(usual.on),
        off: symbol("uncheckedState").unwrap_or(usual.off),
    }
}

fn choices(tree: &XmlTree, node: NodeId) -> Vec<Choice> {
    let items = tree.children_named(node, ns::WORD, "listItem");
    let items = items.filter_map(|item| {
        let text = attribute(tree, item, "displayText").filter(|text| !text.is_empty());
        let value = attribute(tree, item, "value");
        let text = text.or_else(|| value.clone())?;
        Some(Choice {
            value: value.unwrap_or_else(|| text.clone()),
            text,
        })
    });
    items.filter(|item| !item.text.is_empty()).collect()
}

/// Свойства элемента с настройками `wanted`. `known` — элемент файла, из
/// которого берутся остальные.
pub(super) struct Writer<'a> {
    pub tree: &'a XmlTree,
    pub prefix: &'a str,
    pub language: Language,
}

impl Writer<'_> {
    pub fn write(
        &self,
        known: Option<NodeId>,
        wanted: &Control,
        is_empty: bool,
        id: Option<u32>,
    ) -> String {
        let (tree, p) = (self.tree, self.prefix);
        let old = known.and_then(|node| read(tree, node)).unwrap_or_default();
        let properties = known.and_then(|node| tree.child(node, ns::WORD, "sdtPr"));
        let mut parts: Vec<(usize, String)> = Vec::new();
        let rank = |name: &str| ORDER.iter().position(|own| *own == name);
        let kind = properties.and_then(|node| kind_node(tree, node));
        let is_changed = |name: &str| match name {
            "alias" => old.title != wanted.title,
            "tag" => old.tag != wanted.tag,
            "id" => id.is_some(),
            "lock" => (old.is_locked, old.is_fixed) != (wanted.is_locked, wanted.is_fixed),
            "showingPlcHdr" => old.prompt.is_some() != is_empty,
            _ => false,
        };
        for node in properties.into_iter().flat_map(|node| tree.elements(node)) {
            let name = tree.local_name(node);
            let is_word = tree.namespace(node) == ns::WORD;
            if Some(node) == kind || (is_word && is_changed(name)) {
                continue;
            }
            let place = rank(name).filter(|_| is_word).unwrap_or(ORDER.len());
            parts.push((place, tree.raw(node).to_owned()));
        }
        let mut put = |name: &str, value: Option<&str>| {
            if let (Some(place), Some(value)) = (rank(name), value) {
                let value = escape_attribute(value);
                parts.push((place, format!("<{p}{name} {p}val=\"{value}\"/>")));
            }
        };
        let filled = |text: &'_ str| (!text.is_empty()).then(|| text.to_owned());
        let lock = match (wanted.is_locked, wanted.is_fixed) {
            (true, true) => Some("sdtContentLocked"),
            (true, false) => Some("contentLocked"),
            (false, true) => Some("sdtLocked"),
            (false, false) => None,
        };
        if is_changed("alias") {
            put("alias", filled(&wanted.title).as_deref());
        }
        if is_changed("tag") {
            put("tag", filled(&wanted.tag).as_deref());
        }
        if is_changed("lock") {
            put("lock", lock);
        }
        put("id", id.map(|id| id.to_string()).as_deref());
        if is_empty && is_changed("showingPlcHdr") {
            parts.push((7, format!("<{p}showingPlcHdr/>")));
        }
        parts.push((ORDER.len() + 1, self.kind(kind, &old.kind, &wanted.kind)));
        parts.sort_by_key(|(place, _)| *place);
        let parts: String = parts.into_iter().map(|(_, xml)| xml).collect();
        format!("<{p}sdtPr>{parts}</{p}sdtPr>")
    }

    fn kind(&self, node: Option<NodeId>, old: &ControlKind, new: &ControlKind) -> String {
        let (tree, p) = (self.tree, self.prefix);
        if let Some(node) = node.filter(|_| old == new) {
            return tree.raw(node).to_owned();
        }
        match new {
            ControlKind::Rich => String::new(),
            ControlKind::Text => format!("<{p}text/>"),
            ControlKind::Check(own) => self.check(own),
            ControlKind::List { items, is_open } => {
                let name = if *is_open { "comboBox" } else { "dropDownList" };
                let items = items.iter().map(|item| {
                    let (text, value) =
                        (escape_attribute(&item.text), escape_attribute(&item.value));
                    format!("<{p}listItem {p}displayText=\"{text}\" {p}value=\"{value}\"/>")
                });
                let items: String = items.collect();
                format!("<{p}{name}>{items}</{p}{name}>")
            }
            ControlKind::Date(own) => {
                let day = own.day.as_ref().map(|day| {
                    let day = escape_attribute(day);
                    format!(" {p}fullDate=\"{day}T00:00:00Z\"")
                });
                let day = day.unwrap_or_default();
                let pattern = escape_attribute(&own.pattern);
                let pattern = format!("<{p}dateFormat {p}val=\"{pattern}\"/>");
                // Язык, календарь и вид хранения у известной даты прежние.
                let known = node.filter(|_| matches!(old, ControlKind::Date(_)));
                let rest: String = match known {
                    Some(node) => {
                        let rest = tree.elements(node);
                        let rest = rest.filter(|own| tree.local_name(*own) != "dateFormat");
                        rest.map(|own| tree.raw(own)).collect()
                    }
                    None => {
                        let language = self.language.pick("ru-RU", "en-US");
                        format!(
                            "<{p}lid {p}val=\"{language}\"/><{p}storeMappedDataAs {p}val=\"dateTime\"/><{p}calendar {p}val=\"gregorian\"/>"
                        )
                    }
                };
                format!("<{p}date{day}>{pattern}{rest}</{p}date>")
            }
        }
    }

    fn check(&self, own: &CheckBox) -> String {
        let known = self.tree.prefix_for(self.tree.root(), WORD14);
        let known = known.filter(|prefix| !prefix.is_empty());
        let (p, space) = match known {
            Some(prefix) => (prefix, String::new()),
            None => ("w14:".to_owned(), format!(" xmlns:w14=\"{WORD14}\"")),
        };
        let code = |text: &str| text.chars().next().map_or(0x2610, u32::from);
        let state = |name: &str, text: &str| {
            let code = code(text);
            format!("<{p}{name} {p}val=\"{code:04X}\" {p}font=\"MS Gothic\"/>")
        };
        format!(
            "<{p}checkbox{space}><{p}checked {p}val=\"{}\"/>{}{}</{p}checkbox>",
            u8::from(own.is_on),
            state("checkedState", &own.on),
            state("uncheckedState", &own.off),
        )
    }
}
