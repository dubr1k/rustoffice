//! Веб-служба OData: список таблиц, страницы ответа и типы столбцов из её
//! описания `$metadata`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ro_codecs::Limits;
use ro_codecs::xml::{NodeId, XmlTree};

use super::data::named;
use super::{Arguments, Row, json, option, wrong_type};
use crate::eval::{Eval, contained};
use crate::fault::{Fault, Later};
use crate::host::WebRequest;
use crate::kind::{Base, Kind};
use crate::table::{Names, Row as Line, Table};
use crate::value::{Cell, Record, Value};

/// Больше страниц одного ответа запрос не читает.
const MAX_PAGES: usize = 10_000;

pub(super) const TABLE: &[Row] = &[("OData.Feed", 1, 3, |e, a| {
    let mut request = WebRequest {
        url: a.text(0)?.trim().to_owned(),
        ..WebRequest::default()
    };
    let mut headers = vec![a.at(1).clone()];
    headers.extend(option(a.at(2), "Headers")?.cloned());
    for own in headers {
        if let Value::Record(own) = own {
            for (name, cell) in own.fields() {
                let text = super::convert::to_text(&cell.clone()?, e.culture)?;
                request.headers.push((name.to_string(), text));
            }
        }
    }
    if let Some(query @ Value::Record(_)) = option(a.at(2), "Query")? {
        let build = super::find("Uri.BuildQueryString").unwrap_or_default();
        if let Value::Text(text) = e.call(&build, std::slice::from_ref(query))? {
            let sign = if request.url.contains('?') { '&' } else { '?' };
            request.url.push(sign);
            request.url.push_str(&text);
        }
    }
    let has = |name: &str| {
        let mut headers = request.headers.iter();
        headers.any(|(own, _)| own.eq_ignore_ascii_case(name))
    };
    if !has("Accept") {
        let kind = "application/json;odata.metadata=minimal;q=1.0,application/json;q=0.9";
        request.headers.push(("Accept".to_owned(), kind.to_owned()));
    }
    read(e, &request)
})];

/// Читает ответ службы. Вид ответа виден по его полям.
pub(crate) fn read(eval: &mut Eval<'_>, request: &WebRequest) -> Cell {
    let first = answer(eval, request)?;
    // Вторая версия OData кладёт всё в поле `d`.
    let first = match first.get("d") {
        Some(Ok(Value::Record(own))) => own.clone(),
        Some(Ok(own @ Value::List(_))) => Record::new(vec![("results".into(), Ok(own.clone()))])?,
        _ => first,
    };
    let context = text_of(&first, &["@odata.context", "odata.metadata"]);
    let items = match list_of(&first) {
        Some(items) => items,
        None => {
            return match first.get("value") {
                Some(own)
                    if first
                        .fields()
                        .all(|(name, _)| is_note(name) || &**name == "value") =>
                {
                    own.clone()
                }
                _ => Ok(Value::Record(cleaned(&first)?)),
            };
        }
    };
    let is_service = context.as_deref().is_none_or(|own| !own.contains('#'));
    if is_service && !items.is_empty() && items.iter().all(is_entry) {
        return navigation(request, &items);
    }
    let mut records: Vec<Record> = Vec::new();
    let mut seen = HashSet::from([request.url.clone()]);
    let (mut page, mut items) = (first, items);
    loop {
        for item in items.iter() {
            match item.clone()? {
                Value::Record(own) => records.push(cleaned(&own)?),
                // Список простых значений — один столбец.
                other => records.push(Record::new(vec![("Value".into(), Ok(other))])?),
            }
        }
        eval.tick()?;
        let next = text_of(&page, &["@odata.nextLink", "odata.nextLink", "__next"]);
        let Some(next) = next else {
            break;
        };
        let url = joined(&request.url, &next);
        if !seen.insert(url.clone()) || seen.len() > MAX_PAGES {
            return Err(Fault::source(
                "служба OData повторяет страницы ответа",
                "the OData service repeats its response pages",
            ));
        }
        page = answer(eval, &moved(request, url))?;
        if let Some(Ok(Value::Record(own))) = page.get("d") {
            page = own.clone();
        }
        items = list_of(&page).unwrap_or_default();
    }
    let kinds = match &context {
        Some(context) => described(eval, request, context)?,
        None => Vec::new(),
    };
    table(eval, &records, &kinds).map(Value::Table)
}

fn answer(eval: &mut Eval<'_>, request: &WebRequest) -> Result<Record, Fault> {
    let bytes = eval.host.fetch(request)?;
    match json::parse(&String::from_utf8_lossy(&bytes))? {
        Value::Record(own) => Ok(own),
        other => Err(wrong_type(&other, "record")),
    }
}

fn list_of(own: &Record) -> Option<Arc<[Cell]>> {
    let found = own.get("value").or_else(|| own.get("results"));
    match found {
        Some(Ok(Value::List(items))) => Some(items.clone()),
        _ => None,
    }
}

fn text_of(own: &Record, names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| match own.get(name) {
        Some(Ok(Value::Text(text))) => Some(text.to_string()),
        _ => None,
    })
}

/// Служебные пометки ответа: `@odata.etag`, `Name@odata.type`, `__metadata`.
fn is_note(name: &str) -> bool {
    name.contains('@') || name.starts_with("odata.") || name == "__metadata"
}

/// Запись без пометок. Вложенные списки записей становятся таблицами.
fn cleaned(own: &Record) -> Result<Record, Fault> {
    let mut fields = Vec::with_capacity(own.cells.len());
    for (name, cell) in own.fields().filter(|(name, _)| !is_note(name)) {
        let value = match cell.clone()? {
            Value::Record(inner) => Value::Record(cleaned(&inner)?),
            other => other,
        };
        fields.push((name.clone(), Ok(value)));
    }
    Record::new(fields)
}

/// Строка списка таблиц службы.
fn is_entry(item: &Cell) -> bool {
    matches!(item, Ok(Value::Record(own)) if own.get("name").is_some() && own.get("url").is_some())
}

/// Таблицы службы. Каждая читается, только когда к ней обратятся.
fn navigation(request: &WebRequest, items: &[Cell]) -> Cell {
    let mut rows = Vec::with_capacity(items.len());
    for item in items {
        let Value::Record(own) = item.clone()? else {
            continue;
        };
        let (Some(name), Some(url)) = (text_of(&own, &["name"]), text_of(&own, &["url"])) else {
            continue;
        };
        let kind = text_of(&own, &["kind"]).unwrap_or_else(|| "EntitySet".to_owned());
        if !matches!(kind.as_str(), "EntitySet" | "Singleton") {
            continue;
        }
        let base = request.url.split(['?', '#']).next().unwrap_or_default();
        let base = format!("{}/", base.trim_end_matches('/'));
        let later = Fault::postponed(Later::Feed(moved(request, joined(&base, &url))));
        let signature = if kind == "Singleton" {
            "record"
        } else {
            "table"
        };
        rows.push(Arc::from([
            Ok(Value::text(name)),
            Err(later),
            Ok(Value::text(signature)),
        ]));
    }
    named(&["Name", "Data", "Signature"], rows)
}

/// Запрос к другому адресу службы. На чужой сайт заголовки не уходят: в них
/// бывает ключ доступа.
fn moved(request: &WebRequest, url: String) -> WebRequest {
    let is_same = site(&request.url) == site(&url);
    let headers = request.headers.iter();
    let headers = headers.filter(|(name, _)| is_same || name.eq_ignore_ascii_case("Accept"));
    WebRequest {
        url,
        headers: headers.cloned().collect(),
        content: None,
    }
}

/// Схема и узел адреса.
fn site(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let host = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    format!("{scheme}://{host}").to_lowercase()
}

/// Адрес относительно другого.
fn joined(base: &str, own: &str) -> String {
    if own.contains("://") {
        return own.to_owned();
    }
    let path = base.split(['?', '#']).next().unwrap_or_default();
    let start = path.find("://").map_or(0, |at| at + 3);
    let site = path[start..].find('/').map_or(path.len(), |at| start + at);
    match own.strip_prefix('/') {
        Some(own) => format!("{}/{own}", &path[..site]),
        None => {
            let folder = path[site..]
                .rfind('/')
                .map_or(path, |at| &path[..site + at]);
            format!("{folder}/{own}")
        }
    }
}

/// Типы столбцов из `$metadata`. Без описания столбцы остаются как в JSON.
fn described(
    eval: &mut Eval<'_>,
    request: &WebRequest,
    context: &str,
) -> Result<Vec<(Arc<str>, Base)>, Fault> {
    let Some((address, set)) = context.split_once('#') else {
        return Ok(Vec::new());
    };
    let mut request = moved(request, joined(&request.url, address));
    request
        .headers
        .retain(|(name, _)| !name.eq_ignore_ascii_case("Accept"));
    let Some(bytes) = contained_bytes(eval.host.fetch(&request))? else {
        return Ok(Vec::new());
    };
    let Ok(tree) = XmlTree::parse("$metadata", &bytes, &Limits::default()) else {
        return Ok(Vec::new());
    };
    let set = set.split(['(', '/']).next().unwrap_or_default();
    Ok(properties(&tree, set))
}

/// Описания может и не быть: тогда ответ читается без него.
fn contained_bytes(own: Result<Vec<u8>, Fault>) -> Result<Option<Vec<u8>>, Fault> {
    match own {
        Ok(bytes) => Ok(Some(bytes)),
        Err(fault) if fault.is_final() => Err(fault),
        Err(_) => Ok(None),
    }
}

fn properties(tree: &XmlTree, set: &str) -> Vec<(Arc<str>, Base)> {
    let attribute =
        |node: NodeId, name: &str| tree.attribute(node, name).map(|own| own.into_owned());
    // Имя типа без пространства имён.
    let short = |own: String| match own.rsplit_once('.') {
        Some((_, name)) => name.to_owned(),
        None => own,
    };
    let (mut types, mut wanted) = (HashMap::new(), None);
    for node in tree.descendants(tree.root()) {
        match tree.local_name(node) {
            "EntityType" => {
                types.extend(attribute(node, "Name").map(|name| (name, node)));
            }
            "EntitySet" if attribute(node, "Name").as_deref() == Some(set) => {
                wanted = attribute(node, "EntityType").map(short);
            }
            _ => {}
        }
    }
    let mut output = Vec::new();
    let mut seen = HashSet::new();
    while let Some(name) = wanted.take() {
        let Some(node) = types.get(&name).filter(|_| seen.insert(name.clone())) else {
            break;
        };
        for own in tree.elements(*node) {
            if tree.local_name(own) != "Property" {
                continue;
            }
            let kind = attribute(own, "Type").unwrap_or_default();
            let base = match kind.as_str() {
                "Edm.Byte" | "Edm.SByte" | "Edm.Int16" | "Edm.Int32" | "Edm.Int64" => Base::Integer,
                "Edm.Decimal" | "Edm.Double" | "Edm.Single" => Base::Number,
                "Edm.Boolean" => Base::Logical,
                "Edm.Date" => Base::Date,
                "Edm.DateTime" => Base::DateTime,
                "Edm.DateTimeOffset" => Base::DateTimeZone,
                "Edm.TimeOfDay" => Base::Time,
                "Edm.String" | "Edm.Guid" => Base::Text,
                _ => Base::Any,
            };
            output.extend(attribute(own, "Name").map(|name| (name.into(), base)));
        }
        wanted = attribute(*node, "BaseType").map(short);
    }
    output
}

/// Строки с общими столбцами. Типы переводят текст дат и больших чисел.
fn table(
    eval: &mut Eval<'_>,
    records: &[Record],
    kinds: &[(Arc<str>, Base)],
) -> Result<Table, Fault> {
    let mut names: Vec<Arc<str>> = Vec::new();
    let mut known: HashSet<Arc<str>> = HashSet::new();
    for own in records {
        for (name, _) in own.fields() {
            if known.insert(name.clone()) {
                names.push(name.clone());
            }
        }
    }
    if records.is_empty() {
        names = kinds.iter().map(|(name, _)| name.clone()).collect();
    }
    eval.spend(records.len() * names.len())?;
    let bases: Vec<Base> = names
        .iter()
        .map(|name| {
            let own = kinds.iter().find(|(own, _)| own == name);
            own.map_or(Base::Any, |(_, base)| *base)
        })
        .collect();
    let culture = crate::culture::Culture::find("en-US")?;
    let mut rows: Vec<Line> = Vec::with_capacity(records.len());
    for own in records {
        let mut cells = Vec::with_capacity(names.len());
        for (name, base) in names.iter().zip(&bases) {
            let value = own.get(name).cloned().unwrap_or(Ok(Value::Null))?;
            cells.push(match (&value, base) {
                (Value::Null, _) | (_, Base::Any) => Ok(value),
                _ => contained(super::convert::convert(&value, *base, culture))?,
            });
        }
        rows.push(cells.into());
    }
    let kinds: Arc<[Kind]> = bases.iter().map(|own| Kind::new(*own).nullable()).collect();
    Ok(Table::typed(Names::new(names)?, kinds, rows))
}

#[cfg(test)]
mod tests {
    use super::joined;

    #[test]
    fn addresses_are_joined() {
        for (own, wanted) in [
            ("Items", "https://a.test/svc/Items"),
            ("/x/Items?$skip=2", "https://a.test/x/Items?$skip=2"),
            ("http://b.test/", "http://b.test/"),
        ] {
            assert_eq!(joined("https://a.test/svc/?$top=1", own), wanted);
        }
        assert_eq!(joined("https://a.test", "Items"), "https://a.test/Items");
    }
}
