//! Связь диаграммы со сводной таблицей книги.

use ro_codecs::xml::{XmlTree, escape_text};
use ro_codecs::{Limits, Patch};
use ro_i18n::Phrase;
use ro_opc::ns;

use super::write::BROKEN;

/// Имя сводной, как его хранит файл: `[Книга.xlsx]Отчёт!По городам`.
pub fn pivot_source(tree: &XmlTree) -> Option<String> {
    let source = tree.child(tree.root(), ns::CHART, "pivotSource")?;
    Some(tree.text(tree.child(source, ns::CHART, "name")?))
}

/// Связывает диаграмму со сводной `Отчёт!По городам` или убирает связь. Имя
/// книги, записанное раньше, остаётся. `None` — менять нечего.
pub fn link_pivot(
    bytes: &[u8],
    pivot: Option<&str>,
    limits: &Limits,
) -> Result<Option<Vec<u8>>, Phrase> {
    let tree = XmlTree::parse("chart", bytes, limits).map_err(|_| BROKEN)?;
    let root = tree.root();
    let known = pivot_source(&tree);
    let book = known.as_deref().and_then(|text| {
        let end = text.rfind(']')?;
        Some(&text[..=end])
    });
    let wanted = pivot.map(|pivot| format!("{}{pivot}", book.unwrap_or("[Book.xlsx]")));
    if known == wanted {
        return Ok(None);
    }
    let node = tree.child(root, ns::CHART, "pivotSource");
    let c = tree.prefix(root);
    let mut patch = Patch::new();
    match (node, wanted) {
        (Some(node), Some(text)) => {
            let name = tree.child(node, ns::CHART, "name").ok_or(BROKEN)?;
            let text = escape_text(&text);
            patch.replace(tree.span(name), format!("<{c}name>{text}</{c}name>"));
        }
        (Some(node), None) => {
            patch.delete(tree.span(node));
            // Оформление сводной диаграммы без неё ничего не значит.
            let chart = tree.child(root, ns::CHART, "chart");
            let formats = chart.and_then(|chart| tree.child(chart, ns::CHART, "pivotFmts"));
            if let Some(formats) = formats {
                patch.delete(tree.span(formats));
            }
        }
        (None, Some(text)) => {
            // Схема требует ссылку перед защитой и самой диаграммой.
            let next = tree
                .elements(root)
                .find(|node| ["protection", "chart"].contains(&tree.local_name(*node)));
            let at = tree.span(next.ok_or(BROKEN)?).start;
            let text = escape_text(&text);
            patch.insert(
                at,
                format!(
                    "<{c}pivotSource><{c}name>{text}</{c}name><{c}fmtId val=\"0\"/></{c}pivotSource>"
                ),
            );
        }
        (None, None) => return Ok(None),
    }
    let output = patch.apply(tree.source()).map_err(|_| BROKEN)?;
    Ok(Some(output.into_bytes()))
}
