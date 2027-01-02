//! Запись запросов обратно в `DataMashup`.

use ro_codecs::base64;
use ro_codecs::xml::{XmlTree, escape_text};
use ro_codecs::{Limits, Patch};
use ro_i18n::Phrase;
use ro_mashup::syntax::{Member, print_section};
use ro_opc::{Package, ns};
use ro_sheets::Query;

use super::{MASHUP, SECTION, all, block, queries};
use crate::XlsxError;

const SEVERAL: Phrase = Phrase::new(
    "запросы книги записаны незнакомым способом, изменить их нельзя",
    "the workbook queries are stored in an unknown way and cannot be changed",
);
const ITEM: &str = "{5B1F7D0A-3E5D-4C55-9C0E-7F1A52D4B6C3}";
const HEADER: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>";
const SPACES: &str = "xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" \
                      xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";
/// Пустой архив: сведения о содержимом книга не кэширует.
const EMPTY_ARCHIVE: [u8; 22] = {
    let mut bytes = [0; 22];
    bytes[0] = b'P';
    bytes[1] = b'K';
    bytes[2] = 5;
    bytes[3] = 6;
    bytes
};

/// Записывает запросы, если они изменились.
pub(crate) fn write(package: &mut Package, main: &str, wanted: &[Query]) -> Result<(), XlsxError> {
    if queries(package, main)? == wanted {
        return Ok(());
    }
    let found = all(package, main)?;
    // Раздел, который не удалось разобрать, заменять нельзя: запросы пропали бы.
    if found
        .iter()
        .any(|own| ro_mashup::syntax::split_section(&own.section).is_err())
    {
        return Err(XlsxError::Unsupported(SEVERAL));
    }
    let members: Vec<Member> = wanted
        .iter()
        .map(|own| Member {
            name: own.name.clone(),
            text: own.text.clone(),
            attributes: own.attributes.clone(),
        })
        .collect();
    let section = print_section(&members);
    let (part, data) = match &found[..] {
        [] => (None, None),
        [one] => (Some(one.part.clone()), Some(&one.data)),
        _ => return Err(XlsxError::Unsupported(SEVERAL)),
    };
    let data = data.map_or_else(
        || fresh(&section, wanted),
        |data| changed(data, &section, wanted, *package.limits()),
    );
    let data = data.ok_or(XlsxError::Unsupported(SEVERAL))?;
    let bytes = encoded(&data);
    match part {
        Some(part) => package.replace(&part, bytes)?,
        None => add(package, main, bytes)?,
    }
    Ok(())
}

/// Часть книги с готовым содержимым.
fn encoded(data: &[u8]) -> Vec<u8> {
    let mut encoded = String::new();
    base64::encode(data, &mut encoded);
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-16\"?>\
         <DataMashup xmlns=\"{MASHUP}\">{encoded}</DataMashup>"
    );
    // Excel хранит эту часть в UTF-16 с меткой порядка байтов.
    std::iter::once(0xFEFF)
        .chain(xml.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn add(package: &mut Package, main: &str, bytes: Vec<u8>) -> Result<(), XlsxError> {
    let name = package.free_name("customXml/item", "xml");
    package.add_part(&name, "application/xml", bytes)?;
    package.add_relationship(main, &format!("{}/customXml", ns::REL), &name)?;
    let xml = format!(
        "{HEADER}<ds:datastoreItem ds:itemID=\"{ITEM}\" \
         xmlns:ds=\"http://schemas.openxmlformats.org/officeDocument/2006/customXml\">\
         <ds:schemaRefs><ds:schemaRef ds:uri=\"{MASHUP}\"/></ds:schemaRefs></ds:datastoreItem>"
    );
    let properties = package.free_name("customXml/itemProps", "xml");
    package.add_part(
        &properties,
        "application/vnd.openxmlformats-officedocument.customXmlProperties+xml",
        xml.into_bytes(),
    )?;
    package.add_relationship(&name, &format!("{}/customXmlProps", ns::REL), &properties)?;
    Ok(())
}

fn push(output: &mut Vec<u8>, block: &[u8]) -> Option<()> {
    output.extend(u32::try_from(block.len()).ok()?.to_le_bytes());
    output.extend_from_slice(block);
    Some(())
}

/// Новый пакет с запросами.
fn fresh(section: &str, queries: &[Query]) -> Option<Vec<u8>> {
    let config = format!(
        "{HEADER}<Package {SPACES} xmlns=\"{MASHUP}\"><Version>2.72.0.0</Version>\
         <MinVersion>1.5.3296.0</MinVersion><Culture>en-US</Culture></Package>"
    );
    let types = format!(
        "{HEADER}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"xml\" ContentType=\"text/xml\"/>\
         <Default Extension=\"m\" ContentType=\"application/x-ms-m\"/></Types>"
    );
    let parts = [
        ("[Content_Types].xml", types.into_bytes()),
        ("Config/Package.xml", config.into_bytes()),
        (SECTION, section.as_bytes().to_vec()),
    ];
    let parts = parts.map(|(name, bytes)| (name.to_owned(), bytes));
    let inner = Package::from_parts(parts, Limits::default()).ok()?;
    let permissions = format!(
        "{HEADER}<PermissionList {SPACES}>\
         <CanEvaluateFuturePackages>false</CanEvaluateFuturePackages>\
         <FirewallEnabled>true</FirewallEnabled></PermissionList>"
    );
    let items: String = queries.iter().map(|own| item(&own.name)).collect();
    let metadata = format!(
        "{HEADER}<LocalPackageMetadataFile {SPACES}><Items><Item><ItemLocation>\
         <ItemType>AllFormulas</ItemType><ItemPath /></ItemLocation><StableEntries /></Item>\
         {items}</Items></LocalPackageMetadataFile>"
    );
    let mut output = vec![0; 4];
    push(&mut output, &inner.to_bytes().ok()?)?;
    push(&mut output, permissions.as_bytes())?;
    push(
        &mut output,
        &described(metadata.as_bytes(), &EMPTY_ARCHIVE)?,
    )?;
    push(&mut output, &[])?;
    Some(output)
}

fn described(xml: &[u8], content: &[u8]) -> Option<Vec<u8>> {
    let mut output = vec![0; 4];
    push(&mut output, xml)?;
    push(&mut output, content)?;
    Some(output)
}

/// Имя запроса внутри сведений: знаки вне ASCII и разделители кодируются.
fn path(name: &str) -> String {
    let mut output = String::from("Section1/");
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            output.push(char::from(byte));
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}

/// Запрос без загрузки на лист. Связь с таблицей хранит описание RustOffice.
fn item(name: &str) -> String {
    format!(
        "<Item><ItemLocation><ItemType>Formula</ItemType><ItemPath>{}</ItemPath></ItemLocation>\
         <StableEntries><Entry Type=\"IsPrivate\" Value=\"l0\" />\
         <Entry Type=\"FillEnabled\" Value=\"l0\" />\
         <Entry Type=\"FillObjectType\" Value=\"sConnectionOnly\" />\
         <Entry Type=\"FillToDataModelEnabled\" Value=\"l0\" /></StableEntries></Item>",
        escape_text(&path(name))
    )
}

/// Заменяет текст запросов. Разрешения остаются прежними, а привязка к
/// пользователю Windows снимается: она относилась к старому тексту.
fn changed(data: &[u8], section: &str, queries: &[Query], limits: Limits) -> Option<Vec<u8>> {
    let (inner, at) = block(data, 4)?;
    let (permissions, at) = block(data, at)?;
    let (metadata, _) = block(data, at)?;
    let mut inner = Package::open(inner.to_vec(), limits).ok()?;
    inner.replace(SECTION, section.as_bytes().to_vec()).ok()?;
    let mut output = data[..4].to_vec();
    push(&mut output, &inner.to_bytes().ok()?)?;
    push(&mut output, permissions)?;
    push(&mut output, &followed(metadata, queries, limits)?)?;
    push(&mut output, &[])?;
    Some(output)
}

/// Сведения о запросах: для новых добавляются, для удалённых убираются.
fn followed(metadata: &[u8], queries: &[Query], limits: Limits) -> Option<Vec<u8>> {
    let (xml, at) = block(metadata, 4)?;
    let content = block(metadata, at).map_or(&EMPTY_ARCHIVE[..], |(content, _)| content);
    let tree = XmlTree::parse("metadata", xml, &limits).ok()?;
    let items = tree.child(tree.root(), "", "Items")?;
    let wanted: Vec<String> = queries.iter().map(|own| path(&own.name)).collect();
    let mut known = Vec::new();
    let mut patch = Patch::new();
    for node in tree.children_named(items, "", "Item") {
        let place = tree.path(node, "", &["ItemLocation", "ItemPath"]);
        let own = place.map(|own| tree.text(own)).unwrap_or_default();
        // Путь шага начинается с пути запроса.
        let mut parts = own.splitn(3, '/');
        let (Some(first), Some(second)) = (parts.next(), parts.next()) else {
            continue;
        };
        let query = format!("{first}/{second}");
        if wanted.contains(&query) {
            known.push(query);
        } else {
            patch.replace(tree.span(node), String::new());
        }
    }
    let added: String = queries
        .iter()
        .filter(|own| !known.contains(&path(&own.name)))
        .map(|own| item(&own.name))
        .collect();
    if !added.is_empty() {
        patch.insert(tree.inner(items)?.end, added);
    }
    let xml = patch.apply(tree.source()).ok()?;
    described(xml.as_bytes(), content)
}

/// Куда загружен запрос: сведения, по которым Excel показывает его загрузку.
pub(crate) struct Fill {
    pub table: String,
    pub columns: Vec<String>,
    pub rows: u32,
}

/// Сведения о загрузке, которые меняются вместе. Остальные записи Excel,
/// например номер запроса и папка, остаются.
const MANAGED: [&str; 15] = [
    "IsPrivate",
    "FillEnabled",
    "FillObjectType",
    "FillToDataModelEnabled",
    "BufferNextRefresh",
    "ResultType",
    "NameUpdatedAfterFill",
    "FillTarget",
    "FilledCompleteResultToWorksheet",
    "AddedToDataModel",
    "FillCount",
    "FillErrorCode",
    "FillErrorCount",
    "FillColumnNames",
    "FillStatus",
];

fn entries(fill: Option<&Fill>) -> String {
    let entry = |kind: &str, value: &str| {
        let value = ro_codecs::xml::escape_attribute(value);
        format!("<Entry Type=\"{kind}\" Value=\"{value}\" />")
    };
    let Some(fill) = fill else {
        return [
            entry("IsPrivate", "l0"),
            entry("FillEnabled", "l0"),
            entry("FillObjectType", "sConnectionOnly"),
            entry("FillToDataModelEnabled", "l0"),
        ]
        .concat();
    };
    let columns = serde_json::to_string(&fill.columns).unwrap_or_default();
    [
        entry("IsPrivate", "l0"),
        entry("FillEnabled", "l1"),
        entry("FillObjectType", "sTable"),
        entry("FillToDataModelEnabled", "l0"),
        entry("BufferNextRefresh", "l1"),
        entry("ResultType", "sTable"),
        entry("NameUpdatedAfterFill", "l0"),
        entry("FillTarget", &format!("s{}", fill.table)),
        entry("FilledCompleteResultToWorksheet", "l1"),
        entry("AddedToDataModel", "l0"),
        entry("FillCount", &format!("l{}", fill.rows)),
        entry("FillErrorCode", "sUnknown"),
        entry("FillErrorCount", "l0"),
        entry("FillColumnNames", &format!("s{columns}")),
        entry("FillStatus", "sComplete"),
    ]
    .concat()
}

/// Записывает, куда загружены запросы. `None` — только подключение. Текст
/// запросов и привязка к пользователю не меняются.
pub(crate) fn describe(
    package: &mut Package,
    main: &str,
    fills: &[(String, Option<Fill>)],
) -> Result<(), XlsxError> {
    if fills.is_empty() {
        return Ok(());
    }
    for found in all(package, main)? {
        if let Some(data) = filled(&found.data, fills, *package.limits()) {
            package.replace(&found.part, encoded(&data))?;
        }
    }
    Ok(())
}

fn filled(data: &[u8], fills: &[(String, Option<Fill>)], limits: Limits) -> Option<Vec<u8>> {
    let (_, at) = block(data, 4)?;
    let (_, start) = block(data, at)?;
    let (metadata, end) = block(data, start)?;
    let (xml, at) = block(metadata, 4)?;
    let content = block(metadata, at).map_or(&EMPTY_ARCHIVE[..], |(content, _)| content);
    let tree = XmlTree::parse("metadata", xml, &limits).ok()?;
    let items = tree.child(tree.root(), "", "Items")?;
    let mut patch = Patch::new();
    for node in tree.children_named(items, "", "Item") {
        let place = tree.path(node, "", &["ItemLocation", "ItemPath"]);
        let own = place.map(|own| tree.text(own)).unwrap_or_default();
        let Some((_, fill)) = fills.iter().find(|(query, _)| path(query) == own) else {
            continue;
        };
        let list = tree.child(node, "", "StableEntries")?;
        let kept: String = tree
            .children_named(list, "", "Entry")
            .filter(|entry| {
                let kind = tree.attribute(*entry, "Type").unwrap_or_default();
                !MANAGED.contains(&&*kind)
            })
            .map(|entry| tree.raw(entry))
            .collect();
        let list = tree.span(list);
        let text = entries(fill.as_ref());
        patch.replace(list, format!("<StableEntries>{kept}{text}</StableEntries>"));
    }
    if patch.is_empty() {
        return None;
    }
    let xml = patch.apply(tree.source()).ok()?;
    let mut output = data[..start].to_vec();
    push(&mut output, &described(xml.as_bytes(), content)?)?;
    output.extend_from_slice(&data[end..]);
    Some(output)
}
