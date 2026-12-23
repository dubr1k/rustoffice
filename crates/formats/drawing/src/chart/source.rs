//! Диаграмма вместе с вложенной книгой, стилем и палитрой: чтение из пакета и
//! запись новой копии.

use std::{collections::HashMap, sync::Arc};

use ro_charts::{ChartAppearance, ChartSource};
use ro_codecs::Limits;
use ro_opc::{OpcError, Package, ns};

const CHART: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
const BOOK: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

struct StylePart {
    relations: [&'static str; 2],
    content_type: &'static str,
    name: &'static str,
    root: &'static str,
}

const STYLE: StylePart = StylePart {
    relations: [
        "http://schemas.microsoft.com/office/2011/relationships/chartStyle",
        "http://schemas.microsoft.com/office/2012/relationships/chartStyle",
    ],
    content_type: "application/vnd.ms-office.chartstyle+xml",
    name: "style",
    root: "chartStyle",
};

const COLORS: StylePart = StylePart {
    relations: [
        "http://schemas.microsoft.com/office/2011/relationships/chartColorStyle",
        "http://schemas.microsoft.com/office/2012/relationships/chartColorStyle",
    ],
    content_type: "application/vnd.ms-office.chartcolorstyle+xml",
    name: "colors",
    root: "colorStyle",
};

/// Исходные данные диаграмм пакета. Повторные ссылки не должны приводить к
/// повторной распаковке книг.
pub struct Sources<'a> {
    package: &'a Package,
    assets: Assets,
    known: HashMap<String, Option<Arc<ChartSource>>>,
}

impl<'a> Sources<'a> {
    pub fn new(package: &'a Package) -> Self {
        Self {
            package,
            assets: Assets {
                limits: *package.limits(),
                books: HashMap::new(),
                styles: HashMap::new(),
                colors: HashMap::new(),
            },
            known: HashMap::new(),
        }
    }

    /// Непереносимая диаграмма остаётся доступной в исходном документе.
    pub fn get(&mut self, part: &str) -> Option<Arc<ChartSource>> {
        if let Some(known) = self.known.get(part) {
            return known.clone();
        }
        let source = load(self.package, part, &mut self.assets).map(Arc::new);
        self.known.insert(part.to_owned(), source.clone());
        source
    }
}

/// Каждая вставка получает отдельную редактируемую диаграмму и книгу. `folder`
/// — папка документа в пакете: `ppt` или `word`.
pub fn store(
    package: &mut Package,
    folder: &str,
    source: &ChartSource,
) -> Result<String, OpcError> {
    let name = package.free_name(&format!("{folder}/charts/chart"), "xml");
    package.add_part(&name, CHART, source.content.clone())?;
    if let Some((id, data)) = &source.workbook {
        let start = format!("{folder}/embeddings/Microsoft_Excel_Sheet");
        let book = package.free_name(&start, "xlsx");
        package.add_part(&book, BOOK, data.clone())?;
        package.restore_relationship(&name, id, &format!("{}/package", ns::REL), &book, false)?;
    }
    for (kind, item) in [(STYLE, &source.style), (COLORS, &source.colors)] {
        if let Some(item) = item {
            let part = package.free_name(&format!("{folder}/charts/{}", kind.name), "xml");
            package.add_part(&part, kind.content_type, item.content.clone())?;
            package.restore_relationship(&name, &item.id, &item.relation, &part, false)?;
        }
    }
    Ok(name)
}

fn load(package: &Package, part: &str, assets: &mut Assets) -> Option<ChartSource> {
    let tree = package.xml(part).ok()?;
    let root = tree.root();
    if package.content_type(part).ok()?? != CHART || !tree.is(root, ns::CHART, "chartSpace") {
        return None;
    }
    let data = tree.child(root, ns::CHART, "externalData");
    let id = data.and_then(|node| tree.attribute_ns(node, ns::REL, "id"));
    for node in std::iter::once(root).chain(tree.descendants(root)) {
        for attr in tree.attributes(node) {
            if attr.namespace == ns::REL && (Some(node) != data || attr.local != "id") {
                return None;
            }
        }
    }
    let mut result = ChartSource {
        content: package.part(part).ok()?.into(),
        workbook: None,
        style: None,
        colors: None,
    };
    // У стиля и палитры неявные связи. Их нет среди атрибутов диаграммы.
    let links = package.relationships(part).ok()?;
    for (index, link) in links.iter().enumerate() {
        if link.is_external()
            || link.id.is_empty()
            || links[..index].iter().any(|other| other.id == link.id)
        {
            return None;
        }
        let kind = link.kind.as_str();
        if kind == format!("{}/package", ns::REL) && id.as_deref() == Some(&link.id) {
            let bytes = assets
                .books
                .entry(link.target.clone())
                .or_insert_with(|| workbook(package, &link.target, &mut assets.limits));
            result.workbook = Some((link.id.clone(), bytes.clone()?));
            continue;
        }
        let (slot, cache, expected) = if STYLE.relations.contains(&kind) {
            (&mut result.style, &mut assets.styles, STYLE)
        } else if COLORS.relations.contains(&kind) {
            (&mut result.colors, &mut assets.colors, COLORS)
        } else {
            return None;
        };
        if slot.is_some() {
            return None;
        }
        let bytes = cache
            .entry(link.target.clone())
            .or_insert_with(|| appearance(package, &link.target, expected));
        *slot = Some(ChartAppearance {
            id: link.id.clone(),
            relation: link.kind.clone(),
            content: bytes.clone()?,
        });
    }
    (data.is_some() == result.workbook.is_some()).then_some(result)
}

type Loaded = HashMap<String, Option<Arc<[u8]>>>;

struct Assets {
    limits: Limits,
    books: Loaded,
    styles: Loaded,
    colors: Loaded,
}

/// Стиль с зависимостями (например, заливкой из файла) не самодостаточен.
fn appearance(package: &Package, part: &str, expected: StylePart) -> Option<Arc<[u8]>> {
    const NS: &str = "http://schemas.microsoft.com/office/drawing/2012/chartStyle";
    if package.content_type(part).ok()?? != expected.content_type
        || !package.relationships(part).ok()?.is_empty()
    {
        return None;
    }
    let tree = package.xml(part).ok()?;
    let root = tree.root();
    if !tree.is(root, NS, expected.root) {
        return None;
    }
    for node in std::iter::once(root).chain(tree.descendants(root)) {
        if tree
            .attributes(node)
            .iter()
            .any(|attr| attr.namespace == ns::REL)
        {
            return None;
        }
    }
    Some(package.part(part).ok()?.into())
}

/// Один бюджет на все вложенные книги. Если архив оборвался, неизвестно,
/// сколько уже распаковано, поэтому другие книги дальше не распаковываем.
fn workbook(package: &Package, part: &str, limits: &mut Limits) -> Option<Arc<[u8]>> {
    if package.content_type(part).ok()?? != BOOK || !package.relationships(part).ok()?.is_empty() {
        return None;
    }
    let bytes: Arc<[u8]> = package.part(part).ok()?.into();
    let Ok(book) = Package::open(bytes.clone(), *limits) else {
        limits.max_total_bytes = 0;
        return None;
    };
    for name in book.part_names() {
        limits.max_total_bytes -= book.part(name).ok()?.len() as u64;
        limits.max_parts -= 1;
    }
    let main = book.main_part().ok()?;
    let traits = book.traits().ok()?;
    if traits.has_macros
        || traits.has_active_content
        || !traits.external_targets.is_empty()
        || book.content_type(&main).ok()?? != format!("{BOOK}.main+xml")
    {
        return None;
    }
    let tree = book.xml(&main).ok()?;
    tree.is(tree.root(), ns::SHEET, "workbook").then_some(bytes)
}
