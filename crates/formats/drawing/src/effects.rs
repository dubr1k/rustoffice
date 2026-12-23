//! Эффекты вокруг фигуры из `effectLst` и их запись.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_shapes::{Effects, Glow, Reflection, Shadow};

use crate::look::{Context, color_xml, number, share};

/// Порядок элементов внутри `effectLst`.
const ORDER: [&str; 8] = [
    "blur",
    "fillOverlay",
    "glow",
    "innerShdw",
    "outerShdw",
    "prstShdw",
    "reflection",
    "softEdge",
];

impl Context<'_> {
    /// Эффекты фигуры. `None` — они не заданы.
    pub fn effects(&self, parent: NodeId) -> Option<Effects> {
        let tree = self.tree;
        let list = self.child(parent, "effectLst")?;
        let glow = self.child(list, "glow").and_then(|node| {
            Some(Glow {
                color: self.color_in(node)?,
                radius: number(tree, node, "rad").unwrap_or(0),
            })
        });
        let shadow = self.child(list, "outerShdw").and_then(|node| {
            Some(Shadow {
                color: self.color_in(node)?,
                blur: number(tree, node, "blurRad").unwrap_or(0),
                distance: number(tree, node, "dist").unwrap_or(0),
                angle: number(tree, node, "dir").unwrap_or(0),
                scale: (
                    share(tree, node, "sx").unwrap_or(100_000),
                    share(tree, node, "sy").unwrap_or(100_000),
                ),
            })
        });
        let reflection = self.child(list, "reflection").map(|node| {
            let part = |name, or| share(tree, node, name).unwrap_or(or);
            Reflection {
                blur: number(tree, node, "blurRad").unwrap_or(0),
                distance: number(tree, node, "dist").unwrap_or(0),
                alpha: (part("stA", 100_000), part("endA", 0)),
                stops: (part("stPos", 0), part("endPos", 100_000)),
            }
        });
        let soft = self.child(list, "softEdge");
        Some(Effects {
            shadow,
            glow,
            reflection,
            soft_edge: soft.and_then(|node| number(tree, node, "rad")).unwrap_or(0),
        })
    }
}

/// Записи списка эффектов, которые остаются без изменений: незнакомые
/// программе и те, чьё значение прежнее.
pub fn kept_effects(tree: &XmlTree, list: NodeId, old: &Effects, new: &Effects) -> Vec<String> {
    let is_kept = |name: &str| match name {
        "glow" => old.glow == new.glow,
        "outerShdw" => old.shadow == new.shadow,
        "reflection" => old.reflection == new.reflection,
        "softEdge" => old.soft_edge == new.soft_edge,
        _ => true,
    };
    let kept = tree
        .elements(list)
        .filter(|node| is_kept(tree.local_name(*node)));
    kept.map(|node| tree.raw(node).to_owned()).collect()
}

/// Список эффектов. `kept` — готовые записи из файла, они важнее новых.
pub fn effects_xml(effects: &Effects, kept: &[String], p: &str) -> String {
    let mut parts: Vec<(&str, &str)> = Vec::new();
    let name = |raw: &str| {
        let tag = raw.trim_start_matches('<');
        let end = tag.find(|c: char| c.is_whitespace() || matches!(c, '>' | '/'));
        let tag = &tag[..end.unwrap_or(tag.len())];
        let local = tag.rsplit(':').next().unwrap_or(tag);
        ORDER.into_iter().find(|known| *known == local)
    };
    for raw in kept {
        parts.push((name(raw).unwrap_or(""), raw));
    }
    let own = own_effects(effects, p);
    for (name, xml) in &own {
        if !parts.iter().any(|(known, _)| known == name) {
            parts.push((name, xml));
        }
    }
    let rank = |name: &str| ORDER.iter().position(|known| *known == name);
    parts.sort_by_key(|(name, _)| rank(name).unwrap_or(ORDER.len()));
    let content: String = parts.into_iter().map(|(_, xml)| xml).collect();
    match content.is_empty() {
        true => format!("<{p}effectLst/>"),
        false => format!("<{p}effectLst>{content}</{p}effectLst>"),
    }
}

fn own_effects(effects: &Effects, p: &str) -> Vec<(&'static str, String)> {
    let mut output = Vec::new();
    if let Some(glow) = &effects.glow {
        let color = color_xml(&glow.color, p);
        let xml = format!("<{p}glow rad=\"{}\">{color}</{p}glow>", glow.radius);
        output.push(("glow", xml));
    }
    if let Some(shadow) = &effects.shadow {
        let (sx, sy) = shadow.scale;
        let scale = match (sx, sy) {
            (100_000, 100_000) => String::new(),
            _ => format!(" sx=\"{sx}\" sy=\"{sy}\""),
        };
        let xml = format!(
            "<{p}outerShdw blurRad=\"{}\" dist=\"{}\" dir=\"{}\"{scale} algn=\"ctr\" rotWithShape=\"0\">{}</{p}outerShdw>",
            shadow.blur,
            shadow.distance,
            shadow.angle,
            color_xml(&shadow.color, p)
        );
        output.push(("outerShdw", xml));
    }
    if let Some(own) = &effects.reflection {
        let xml = format!(
            "<{p}reflection blurRad=\"{}\" stA=\"{}\" stPos=\"{}\" endA=\"{}\" endPos=\"{}\" dist=\"{}\" dir=\"5400000\" sy=\"-100000\" algn=\"bl\" rotWithShape=\"0\"/>",
            own.blur, own.alpha.0, own.stops.0, own.alpha.1, own.stops.1, own.distance
        );
        output.push(("reflection", xml));
    }
    if effects.soft_edge > 0 {
        let xml = format!("<{p}softEdge rad=\"{}\"/>", effects.soft_edge);
        output.push(("softEdge", xml));
    }
    output
}
