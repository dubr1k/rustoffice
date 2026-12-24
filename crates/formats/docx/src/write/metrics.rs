//! Меняем только заданные атрибуты, сохраняя неизвестные свойства.
use super::properties::Properties;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_writer::{LineSpacing, ParagraphFormat, TabKind, TabLeader, TabStop};

pub(crate) fn update(
    tree: &XmlTree,
    node: Option<NodeId>,
    name: &str,
    values: &[(&str, Option<String>)],
) -> String {
    let Some(node) = node else {
        let attrs: String = values
            .iter()
            .filter_map(|(k, v)| v.as_ref().map(|v| format!(" w:{k}=\"{v}\"")))
            .collect();
        return format!("<w:{name} xmlns:w=\"{}\"{attrs}/>", ns::WORD);
    };
    let mut xml = tree.raw(node).to_string();
    let offset = tree.span(node).start;
    let attrs = tree.attributes(node);
    let mut prefix = tree.prefix(node).to_owned();
    let mut added = String::new();
    if prefix.is_empty() {
        let mut i = 0;
        while i < 32 && tree.raw(node).contains(&format!("roW{i}")) {
            i += 1;
        }
        prefix = format!("roW{i}:");
        added = format!(" xmlns:roW{i}=\"{}\"", ns::WORD);
    }
    for (key, value) in values {
        if let Some(value) = value
            && !attrs
                .iter()
                .any(|a| a.namespace == ns::WORD && a.local == *key)
        {
            added.push_str(&format!(" {prefix}{key}=\"{value}\""));
        }
    }
    for a in attrs.iter().rev().filter(|a| a.namespace == ns::WORD) {
        if let Some((_, value)) = values.iter().find(|(k, _)| *k == a.local) {
            if let Some(v) = value {
                xml.replace_range(a.value_range.start - offset..a.value_range.end - offset, v);
            } else {
                xml.replace_range(a.full_range.start - offset..a.full_range.end - offset, "");
            }
        }
    }
    xml.insert_str(1 + tree.qualified_name(node).len(), &added);
    xml
}

impl Properties<'_> {
    pub(super) fn metrics(
        &mut self,
        tree: &XmlTree,
        node: Option<NodeId>,
        a: &ParagraphFormat,
        b: &ParagraphFormat,
    ) {
        let child = |name| node.and_then(|n| tree.child(n, ns::WORD, name));
        let mut spacing = Vec::new();
        for (old, new, was_auto, is_auto, key, lines, auto) in [
            (
                a.space_before,
                b.space_before,
                a.auto_before,
                b.auto_before,
                "before",
                "beforeLines",
                "beforeAutospacing",
            ),
            (
                a.space_after,
                b.space_after,
                a.auto_after,
                b.auto_after,
                "after",
                "afterLines",
                "afterAutospacing",
            ),
        ] {
            if old != new || was_auto != is_auto {
                spacing.extend([
                    (key, new.map(|n| n.to_string())),
                    (lines, None),
                    (auto, is_auto.map(|flag| u8::from(flag).to_string())),
                ]);
            }
        }
        if a.line != b.line {
            let line = b.line.map(|line| match line {
                LineSpacing::Exact(n) => (n, "exact"),
                LineSpacing::AtLeast(n) => (n, "atLeast"),
                LineSpacing::Multiple(n) => (n, "auto"),
            });
            spacing.extend([
                ("line", line.map(|(n, _)| n.to_string())),
                ("lineRule", line.map(|(_, kind)| kind.to_owned())),
            ]);
        }
        if !spacing.is_empty() {
            self.set(
                "spacing",
                update(tree, child("spacing"), "spacing", &spacing),
            );
        }
        let mut ind = Vec::new();
        for (old, new, k, alt, chars, altchars) in [
            (
                a.indent_start,
                b.indent_start,
                "left",
                "start",
                "leftChars",
                "startChars",
            ),
            (
                a.indent_end,
                b.indent_end,
                "right",
                "end",
                "rightChars",
                "endChars",
            ),
        ] {
            if old != new {
                ind.extend([
                    (k, new.map(|n| n.to_string())),
                    (alt, None),
                    (chars, None),
                    (altchars, None),
                ]);
            }
        }
        if a.indent_first != b.indent_first {
            let first = b.indent_first.filter(|n| *n >= 0);
            let hanging = b.indent_first.filter(|n| *n < 0);
            ind.extend([
                ("firstLine", first.map(|n| n.to_string())),
                ("hanging", hanging.map(|n| n.unsigned_abs().to_string())),
                ("firstLineChars", None),
                ("hangingChars", None),
            ]);
        }
        if !ind.is_empty() {
            self.set("ind", update(tree, child("ind"), "ind", &ind));
        }
        if a.tabs != b.tabs {
            if b.tabs.is_empty() {
                self.remove("tabs");
            } else {
                let mut xml = format!(r#"<w:tabs xmlns:w="{}">"#, ns::WORD);
                for stop in &b.tabs {
                    xml.push_str(&tab_stop(stop));
                }
                xml.push_str("</w:tabs>");
                self.set("tabs", xml);
            }
        }
    }
}

fn tab_stop(stop: &TabStop) -> String {
    let kind = match stop.kind {
        TabKind::Left => "left",
        TabKind::Center => "center",
        TabKind::Right => "right",
        TabKind::Decimal => "decimal",
        TabKind::Bar => "bar",
        TabKind::Clear => "clear",
    };
    let leader = match stop.leader {
        TabLeader::None => "",
        TabLeader::Dots => r#" w:leader="dot""#,
        TabLeader::Hyphens => r#" w:leader="hyphen""#,
        TabLeader::Line => r#" w:leader="underscore""#,
        TabLeader::Heavy => r#" w:leader="heavy""#,
        TabLeader::MiddleDots => r#" w:leader="middleDot""#,
    };
    format!(r#"<w:tab w:val="{kind}"{leader} w:pos="{}"/>"#, stop.at)
}
