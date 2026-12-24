//! Цвета фигур: имена темы, карта цветов образца и поправки яркости.

use std::collections::HashMap;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;

use crate::color::with_light;
use crate::{Theme, parse_hex};

/// Тема вместе с картой `clrMap`, по которой `bg1` и `tx1` становятся её
/// настоящими цветами.
#[derive(Debug, Default)]
pub struct Palette {
    pub theme: Theme,
    map: HashMap<String, String>,
}

impl Palette {
    /// `map` — элемент `clrMap` образца.
    pub fn new(theme: Theme, map: Option<(&XmlTree, NodeId)>) -> Self {
        let map = map
            .map(|(tree, node)| {
                tree.attributes(node)
                    .into_iter()
                    .map(|attribute| (attribute.local.to_owned(), attribute.value.into_owned()))
                    .collect()
            })
            .unwrap_or_default();
        Self { theme, map }
    }

    /// Палитра уже прочитанной темы вместе с картой образца.
    pub fn of(theme: &ro_shapes::Theme) -> Self {
        const NAMES: [&str; 12] = [
            "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5",
            "accent6", "hlink", "folHlink",
        ];
        const MAPPED: [&str; 12] = [
            "bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5",
            "accent6", "hlink", "folHlink",
        ];
        let map = MAPPED.iter().filter_map(|name| {
            let row = ro_shapes::Theme::mapped(name)?;
            let target = NAMES.get(usize::from(theme.map[row]))?;
            Some(((*name).to_owned(), (*target).to_owned()))
        });
        let colors = NAMES.iter().copied().zip(theme.colors);
        Self {
            map: map.collect(),
            theme: Theme::with_colors(colors),
        }
    }

    fn named(&self, name: &str) -> Option<[u8; 3]> {
        let standard = match name {
            "bg1" => "lt1",
            "tx1" => "dk1",
            "bg2" => "lt2",
            "tx2" => "dk2",
            other => other,
        };
        self.theme
            .named(self.map.get(name).map_or(standard, String::as_str))
    }

    /// Цвета рядов диаграммы, у которых нет своего. Пусто, если темы нет.
    pub fn accents(&self) -> Vec<[u8; 3]> {
        let names = (1..=6).map(|number| format!("accent{number}"));
        names.filter_map(|name| self.named(&name)).collect()
    }

    /// Цвет сплошной заливки `solidFill` среди дочерних элементов.
    pub fn solid(&self, tree: &XmlTree, parent: NodeId) -> Option<[u8; 3]> {
        self.inside(tree, tree.child(parent, ns::DRAWING, "solidFill")?)
    }

    /// Цвет, записанный внутри элемента. `phClr` без контекста не разрешается.
    pub fn inside(&self, tree: &XmlTree, node: NodeId) -> Option<[u8; 3]> {
        tree.elements(node)
            .find_map(|child| self.color(tree, child))
    }

    pub(crate) fn color(&self, tree: &XmlTree, node: NodeId) -> Option<[u8; 3]> {
        let value = tree.attribute(node, "val");
        let base = match tree.local_name(node) {
            "srgbClr" => parse_hex(&value?)?,
            "sysClr" => parse_hex(&tree.attribute(node, "lastClr")?)?,
            "schemeClr" => self.named(&value?)?,
            "prstClr" => preset(&value?)?,
            _ => return None,
        };
        Some(Self::adjust(tree, node, base))
    }

    pub(crate) fn adjust(tree: &XmlTree, node: NodeId, base: [u8; 3]) -> [u8; 3] {
        tree.elements(node).fold(base, |color, change| {
            let amount = tree
                .attribute(change, "val")
                .and_then(|value| match value.strip_suffix('%') {
                    Some(v) => v.parse::<f64>().ok().map(|n| n / 100.),
                    None => value.parse::<f64>().ok().map(|n| n / 100000.),
                })
                .filter(|n| n.is_finite())
                .unwrap_or(1.0);
            match tree.local_name(change) {
                "lumMod" => with_light(color, |light| light * amount),
                "lumOff" => with_light(color, |light| light + amount),
                "shade" => color.map(|part| (f64::from(part) * amount).round() as u8),
                "tint" => {
                    color.map(|part| (255.0 - (255.0 - f64::from(part)) * amount).round() as u8)
                }
                _ => color,
            }
        })
    }
}

fn preset(name: &str) -> Option<[u8; 3]> {
    Some(match name {
        "black" => [0, 0, 0],
        "white" => [255, 255, 255],
        "red" => [255, 0, 0],
        "green" => [0, 128, 0],
        "lime" => [0, 255, 0],
        "blue" => [0, 0, 255],
        "yellow" => [255, 255, 0],
        "orange" => [255, 165, 0],
        "gray" | "grey" => [128, 128, 128],
        "silver" => [192, 192, 192],
        "navy" => [0, 0, 128],
        "purple" => [128, 0, 128],
        _ => return None,
    })
}
