//! Подключения и модель данных. Показывается описание, сами источники не
//! открываются, пароли и ключи в модель не попадают.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Package, ns};
use ro_sheets::{Connection, ConnectionKind, DataModel, DataSources, ModelRelation};

use super::mashup;
use crate::XlsxError;
use crate::read::{flag, number, related};

const X15: &str = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";

/// Слова в имени параметра, после которого идёт секрет.
const SECRETS: [&str; 9] = [
    "password",
    "pwd",
    "secret",
    "token",
    "accountkey",
    "accesskey",
    "apikey",
    "api_key",
    "signature",
];
/// Короткие имена секретов сравниваются целиком.
const SHORT: [&str; 4] = ["key", "sig", "pass", "code"];

pub(crate) fn read(
    package: &Package,
    main: &str,
    tree: &XmlTree,
) -> Result<DataSources, XlsxError> {
    let connections = related(package, main, "connections")?;
    let (definition, loads) = super::analysis::read(package, main)?;
    Ok(DataSources {
        connections: connections.map_or(Vec::new(), |tree| connections_of(&tree)),
        queries: mashup::queries(package, main)?,
        model: model(package, tree),
        stored: super::pivot_data::read(package, main),
        definition,
        loads,
    })
}

fn connections_of(tree: &XmlTree) -> Vec<Connection> {
    let nodes = tree.children_named(tree.root(), ns::SHEET, "connection");
    nodes.map(|node| connection(tree, node)).collect()
}

fn connection(tree: &XmlTree, node: NodeId) -> Connection {
    let text = |node: NodeId, name: &str| {
        let value = tree.attribute(node, name);
        value.unwrap_or_default().into_owned()
    };
    let child = |name: &str| tree.child(node, ns::SHEET, name);
    let kind = match number::<u32>(tree, node, "type") {
        Some(1) => ConnectionKind::Odbc,
        Some(5) => ConnectionKind::OleDb,
        Some(4) => ConnectionKind::Web,
        Some(6) => ConnectionKind::Text,
        Some(100) => ConnectionKind::Model,
        _ => ConnectionKind::Other,
    };
    let (mut source, mut command) = (String::new(), String::new());
    if let Some(own) = child("dbPr") {
        source = text(own, "connection");
        command = text(own, "command");
    } else if let Some(own) = child("webPr") {
        source = text(own, "url");
    } else if let Some(own) = child("textPr") {
        source = text(own, "sourceFile");
    }
    if source.is_empty() {
        source = text(node, "sourceFile");
    }
    Connection {
        name: text(node, "name"),
        description: text(node, "description"),
        kind,
        source: without_secrets(&source),
        command: without_secrets(&command),
        refreshes_on_open: flag(tree, node, "refreshOnLoad").unwrap_or(false),
    }
}

/// Прячет значения параметров с паролями и ключами, а также пароль в адресе.
fn without_secrets(text: &str) -> String {
    let mut output = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = part_end(rest);
        let (part, tail) = rest.split_at(end);
        match part.split_once('=') {
            Some((name, value)) if is_secret(name) && !value.trim().is_empty() => {
                output.push_str(name);
                output.push_str("=***");
            }
            _ => output.push_str(&without_login(part)),
        }
        let separator = tail.chars().next().map_or(0, char::len_utf8);
        output.push_str(&tail[..separator]);
        rest = &tail[separator..];
    }
    output
}

/// Где кончается параметр. Разделитель внутри кавычек к значению относится.
fn part_end(text: &str) -> usize {
    let mut quote = None;
    for (at, c) in text.char_indices() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if matches!(c, '"' | '\'') => quote = Some(c),
            None if matches!(c, ';' | '&' | '?') => return at,
            None => {}
        }
    }
    text.len()
}

fn is_secret(name: &str) -> bool {
    let name = name.trim().trim_start_matches(['"', '\'']);
    let name: String = name.to_lowercase().split_whitespace().collect();
    SECRETS.iter().any(|word| name.contains(word)) || SHORT.contains(&name.as_str())
}

/// `https://user:password@host` без имени и пароля.
fn without_login(text: &str) -> String {
    let Some((scheme, rest)) = text.split_once("://") else {
        return text.to_owned();
    };
    let host = rest.find('/').unwrap_or(rest.len());
    match rest[..host].rfind('@') {
        Some(at) => format!("{scheme}://***{}", &rest[at..]),
        None => text.to_owned(),
    }
}

fn model(package: &Package, tree: &XmlTree) -> Option<DataModel> {
    let node = tree.descendants_named(tree.root(), X15, "dataModel").next();
    let mut names = package.part_names();
    let has_data = names.any(|name| name.to_ascii_lowercase().ends_with("model/item.data"));
    if node.is_none() && !has_data {
        return None;
    }
    let children = |list: &str, item: &'static str| {
        let list = node.and_then(|node| tree.child(node, X15, list));
        let nodes = list.into_iter();
        nodes.flat_map(move |list| tree.children_named(list, X15, item))
    };
    let text = |node: NodeId, name: &str| {
        let value = tree.attribute(node, name);
        value.unwrap_or_default().into_owned()
    };
    Some(DataModel {
        tables: children("modelTables", "modelTable")
            .map(|node| text(node, "name"))
            .collect(),
        relations: children("modelRelationships", "modelRelationship")
            .map(|node| ModelRelation {
                from: (text(node, "fromTable"), text(node, "fromColumn")),
                to: (text(node, "toTable"), text(node, "toColumn")),
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_hidden() {
        let text = "Provider=SQLOLEDB;User ID=sa;Password=\"a;b\";Data Source=db";
        let hidden = "Provider=SQLOLEDB;User ID=sa;Password=***;Data Source=db";
        assert_eq!(without_secrets(text), hidden);
        let text = "https://me:word@example.org/data?id=5&api_key=abc";
        let hidden = "https://***@example.org/data?id=5&api_key=***";
        assert_eq!(without_secrets(text), hidden);
    }
}
