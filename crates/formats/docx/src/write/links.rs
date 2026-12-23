//! Новым гиперссылкам нужны отношения пакета. Одинаковые адреса делят одно.

use std::collections::BTreeMap;

use ro_codecs::xml::{XmlTree, escape_attribute};
use ro_opc::{Package, ns};
use ro_writer::Document;

use crate::DocxError;

/// Открывающие теги `w:hyperlink` по адресу ссылки.
pub(crate) fn prepare(
    package: &mut Package,
    main: &str,
    tree: &XmlTree,
    document: &Document,
) -> Result<BTreeMap<String, String>, DocxError> {
    let prefix = tree.prefix(tree.root()).to_owned();
    let mut output = BTreeMap::new();
    let runs = document
        .paragraphs()
        .iter()
        .flat_map(|paragraph| paragraph.content.runs());
    for link in runs.filter_map(|run| run.format.link.as_ref()) {
        if link.origin.is_some() || output.contains_key(&link.target) {
            continue;
        }
        let open = if let Some(anchor) = link.target.strip_prefix('#') {
            let anchor = escape_attribute(anchor);
            format!("<{prefix}hyperlink {prefix}anchor=\"{anchor}\" {prefix}history=\"1\">")
        } else {
            let kind = format!("{}/hyperlink", ns::REL);
            let id = package.add_external(main, &kind, &link.target)?;
            format!(
                "<{prefix}hyperlink xmlns:r=\"{}\" r:id=\"{id}\" {prefix}history=\"1\">",
                ns::REL
            )
        };
        output.insert(link.target.clone(), open);
    }
    Ok(output)
}
