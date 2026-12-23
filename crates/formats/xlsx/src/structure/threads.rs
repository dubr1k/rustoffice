//! Обсуждения скопированного листа. Номера обсуждений в книге не повторяются.

use ro_opc::Package;

use crate::read::comments::{parts, thread_nodes};
use crate::{XlsxError, guid};

pub(super) fn renumber(package: &mut Package, sheet: &str) -> Result<(), XlsxError> {
    let mut names = Vec::new();
    for part in parts(package, sheet, "threadedComment")? {
        let tree = package.xml(&part)?;
        for node in thread_nodes(&tree) {
            let Some(id) = tree.attribute(node, "id") else {
                continue;
            };
            let taken: Vec<String> = names
                .iter()
                .map(|(_, new): &(_, String)| new.clone())
                .collect();
            let new = guid::free(&format!("{part}/{id}"), &taken);
            names.push((id.into_owned(), new));
        }
    }
    if names.is_empty() {
        return Ok(());
    }
    // Те же номера стоят в ответах и в заглушках для старых версий.
    for kind in ["threadedComment", "comments"] {
        for part in parts(package, sheet, kind)? {
            let tree = package.xml(&part)?;
            let mut text = tree.source().to_owned();
            for (old, new) in &names {
                text = text.replace(old.as_str(), new);
            }
            package.replace(&part, text.into_bytes())?;
        }
    }
    Ok(())
}
