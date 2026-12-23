//! Значения с полями: акции, география, сущности и числа со своим форматом.
//!
//! Ячейка ссылается на них атрибутом `vm`. Сами данные лежат в `richData`:
//! отдельно значения, отдельно имена и типы их полей.

use std::collections::HashMap;
use std::sync::Arc;

use ro_calc::format::FormatCode;
use ro_calc::{Array, ErrorKind, Rich, Value, ValueFormat};
use ro_codecs::xml::{NodeId, XmlTree};
use ro_i18n::Language;
use ro_opc::{Package, ns};

use super::{number, related};
use crate::XlsxError;
use crate::text::decode;

/// Виды значений, у которых есть собственный текст для показа.
const ENTITIES: &[&str] = &[
    "_entity",
    "_linkedentity",
    "_linkedentitycore",
    "_linkedentity2",
    "_linkedentity2core",
];

/// Поле, где связанная сущность хранит ссылку на свои данные.
const CORE: &str = "%cvi";
/// Формат самого значения, а не одного из полей.
const SELF: &str = "_Self";

#[derive(Default)]
pub(crate) struct RichValues {
    values: Vec<Arc<Rich>>,
    /// Номер значения по `vm`, счёт с единицы.
    cells: Vec<Option<usize>>,
}

struct Structure {
    kind: String,
    /// Имена и типы полей по порядку записи.
    keys: Vec<(String, String)>,
}

impl RichValues {
    pub fn read(
        package: &Package,
        main: &str,
        metadata: Option<&XmlTree>,
    ) -> Result<Self, XlsxError> {
        let (Some(metadata), Some(data), Some(structures)) = (
            metadata,
            related(package, main, "rdRichValue")?,
            related(package, main, "rdRichValueStructure")?,
        ) else {
            return Ok(Self::default());
        };
        let mut builder = Builder {
            structures: read_structures(&structures),
            arrays: Arrays::new(related(package, main, "rdArray")?),
            formats: Formats::read(package, main)?,
            values: Vec::new(),
        };
        for node in named(&data, data.root(), "rv") {
            let value = builder.value(&data, node);
            builder.values.push(Arc::new(value));
        }
        Ok(Self {
            values: builder.values,
            cells: cells(metadata),
        })
    }

    /// Дополнение ячейки с номером `vm` и значением `shown`. Вид, который мы
    /// не знаем, тоже получает номер: по нему запись сохранит данные.
    pub fn of(&self, vm: u32, shown: &Value) -> Arc<Rich> {
        let at = (vm as usize).checked_sub(1);
        let at = at.and_then(|at| self.cells.get(at).copied().flatten());
        let known = at.and_then(|at| self.values.get(at));
        let rich = match known {
            Some(rich) if rich.is_entity() => (**rich).clone(),
            Some(rich) => {
                let own = Rich::primitive(shown.clone()).with_format(rich.format().cloned());
                let fields = rich.fields().iter().cloned();
                let own = own.with_fields(fields);
                own.unwrap_or_else(|_| Rich::primitive(shown.clone()))
            }
            None => Rich::primitive(shown.clone()),
        };
        Arc::new(rich.from_file(vm))
    }
}

/// Номер значения для каждой записи `vm`.
fn cells(metadata: &XmlTree) -> Vec<Option<usize>> {
    let root = metadata.root();
    let types = metadata.child(root, ns::SHEET, "metadataTypes");
    let types = types
        .into_iter()
        .flat_map(|list| named(metadata, list, "metadataType"));
    let own = types
        .map(|node| {
            metadata
                .attribute(node, "name")
                .is_some_and(|name| name == "XLRICHVALUE")
        })
        .position(|found| found);
    let Some(own) = own else {
        return Vec::new();
    };
    let future = named(metadata, root, "futureMetadata")
        .find(|node| metadata.attribute(*node, "name").as_deref() == Some("XLRICHVALUE"));
    let blocks: Vec<Option<usize>> = future
        .into_iter()
        .flat_map(|node| named(metadata, node, "bk"))
        .map(|block| {
            let mut inner = metadata.descendants(block);
            let link = inner.find(|node| metadata.local_name(*node) == "rvb")?;
            number(metadata, link, "i")
        })
        .collect();
    let list = metadata.child(root, ns::SHEET, "valueMetadata");
    list.into_iter()
        .flat_map(|list| named(metadata, list, "bk"))
        .map(|block| {
            let mut records = named(metadata, block, "rc");
            let record = records.find(|node| {
                // Тип записан номером с единицы, значение — с нуля.
                number::<usize>(metadata, *node, "t") == Some(own + 1)
            })?;
            blocks
                .get(number::<usize>(metadata, record, "v")?)
                .copied()?
        })
        .collect()
}

/// Прямые дочерние элементы с именем. Пространства имён у частей `richData`
/// менялись от версии к версии.
fn named<'a>(tree: &'a XmlTree, node: NodeId, name: &'a str) -> impl Iterator<Item = NodeId> + 'a {
    let elements = tree.elements(node);
    elements.filter(move |child| tree.local_name(*child) == name)
}

/// Элементы с именем на любой глубине.
fn deep<'a>(tree: &'a XmlTree, name: &'a str) -> impl Iterator<Item = NodeId> + 'a {
    let all = tree.descendants(tree.root());
    all.filter(move |node| tree.local_name(*node) == name)
}

fn read_structures(tree: &XmlTree) -> Vec<Structure> {
    let text = |node, name| {
        let value = tree.attribute(node, name).unwrap_or_default();
        decode(&value).into_owned()
    };
    deep(tree, "s")
        .map(|node| Structure {
            kind: text(node, "t"),
            keys: named(tree, node, "k")
                .map(|key| (text(key, "n"), text(key, "t")))
                .collect(),
        })
        .collect()
}

struct Builder {
    structures: Vec<Structure>,
    arrays: Arrays,
    formats: Formats,
    /// Значения до текущего. Ссылаться дальше формат запрещает, поэтому
    /// циклов не бывает.
    values: Vec<Arc<Rich>>,
}

impl Builder {
    fn value(&mut self, tree: &XmlTree, node: NodeId) -> Rich {
        let fallback = named(tree, node, "fb").next().map_or(Value::Blank, |node| {
            let kind = tree.attribute(node, "t").unwrap_or("n".into());
            scalar(&kind, &tree.text(node))
        });
        let index = number::<usize>(tree, node, "s");
        let Some(structure) = index.and_then(|index| self.structures.get(index)) else {
            return Rich::primitive(fallback);
        };
        let mut texts = HashMap::new();
        let mut core = None;
        let mut format = None;
        let mut fields = Vec::new();
        for ((name, kind), node) in structure.keys.iter().zip(named(tree, node, "v")) {
            let raw = tree.text(node);
            if name == CORE {
                let at: Option<usize> = raw.trim().parse().ok();
                core = at.and_then(|at| self.values.get(at)).cloned();
            } else if name == "_Format" {
                format = raw.trim().parse::<usize>().ok();
            } else if !name.starts_with(char::is_alphanumeric) {
                texts.insert(name.as_str(), decode(&raw).into_owned());
            } else if kind != "spb" {
                let value = value(kind, &raw, &self.values, &mut self.arrays);
                fields.push((Arc::<str>::from(name.as_str()), value));
            }
        }
        let own = |name: &str| {
            let bag = format?;
            self.formats.of(bag, name)
        };
        for (name, value) in &mut fields {
            if let (Value::Number(_), Some(format)) = (&*value, own(name)) {
                let rich = Rich::primitive(value.clone()).with_format(Some(format));
                *value = Value::Rich(Arc::new(rich));
            }
        }
        let base = if ENTITIES.contains(&structure.kind.as_str()) {
            let text = texts.remove("_DisplayString");
            let inner = core.as_ref().and_then(|core| match core.plain() {
                Value::Text(text) => Some(text.to_string()),
                _ => None,
            });
            let fallback = match &fallback {
                Value::Text(text) => Some(text.to_string()),
                _ => None,
            };
            let text = text.or(inner).or(fallback).unwrap_or_default();
            Rich::entity(text.into())
        } else {
            Rich::primitive(fallback).with_format(own(SELF))
        };
        if let Some(core) = core {
            fields.extend(core.fields().iter().cloned());
        }
        let plain = base.clone();
        base.with_fields(fields).unwrap_or(plain)
    }
}

/// Значение поля. Служебные виды данных полем не становятся.
fn value(kind: &str, raw: &str, known: &[Arc<Rich>], arrays: &mut Arrays) -> Value {
    match kind {
        "r" => {
            let at: Option<usize> = raw.trim().parse().ok();
            let rich = at.and_then(|at| known.get(at));
            rich.map_or(Value::Blank, |rich| match rich.is_entity() {
                true => Value::Rich(Arc::clone(rich)),
                false if rich.fields().is_empty() && rich.format().is_none() => {
                    rich.plain().clone()
                }
                false if rich.plain().is_error() => rich.plain().clone(),
                false => Value::Rich(Arc::clone(rich)),
            })
        }
        "a" => {
            let at: Option<usize> = raw.trim().parse().ok();
            let array = at.and_then(|at| arrays.get(at, known));
            array.map_or(Value::Blank, Value::Array)
        }
        _ => scalar(kind, raw),
    }
}

fn scalar(kind: &str, raw: &str) -> Value {
    match kind {
        "b" => Value::Bool(matches!(raw.trim(), "1" | "true")),
        "e" => Value::Error(ErrorKind::parse(raw.trim()).unwrap_or(ErrorKind::Value)),
        "s" => Value::text(decode(raw)),
        _ => match raw.trim().parse() {
            Ok(value) => Value::number(value),
            Err(_) => Value::Blank,
        },
    }
}

/// Массивы внутри полей. Каждый строится один раз: на него могут ссылаться
/// тысячи значений.
struct Arrays {
    tree: Option<XmlTree>,
    nodes: Vec<NodeId>,
    ready: HashMap<usize, Option<Arc<Array>>>,
}

impl Arrays {
    fn new(tree: Option<XmlTree>) -> Self {
        let nodes = tree
            .as_ref()
            .map(|tree| named(tree, tree.root(), "a").collect());
        Self {
            nodes: nodes.unwrap_or_default(),
            tree,
            ready: HashMap::new(),
        }
    }

    fn get(&mut self, at: usize, known: &[Arc<Rich>]) -> Option<Arc<Array>> {
        if let Some(ready) = self.ready.get(&at) {
            return ready.clone();
        }
        let array = self.build(at, known).map(Arc::new);
        self.ready.insert(at, array.clone());
        array
    }

    fn build(&self, at: usize, known: &[Arc<Rich>]) -> Option<Array> {
        let (tree, node) = (self.tree.as_ref()?, *self.nodes.get(at)?);
        let rows = number::<usize>(tree, node, "r").unwrap_or(1);
        let columns = number::<usize>(tree, node, "c").unwrap_or(1);
        // Массив внутри массива Excel не хранит.
        let mut nested = Self::new(None);
        let cells: Vec<Value> = named(tree, node, "v")
            .map(|item| {
                let kind = tree.attribute(item, "t").unwrap_or("d".into());
                value(&kind, &tree.text(item), known, &mut nested)
            })
            .collect();
        let fits = !cells.is_empty() && rows.checked_mul(columns) == Some(cells.len());
        fits.then(|| Array::new(rows, columns, cells))
    }
}

/// Числовые форматы полей: номер набора свойств и имя поля.
#[derive(Default)]
struct Formats {
    bags: Vec<HashMap<String, usize>>,
    codes: Vec<Option<ValueFormat>>,
}

impl Formats {
    fn read(package: &Package, main: &str) -> Result<Self, XlsxError> {
        let (Some(bags), Some(structures), Some(styles)) = (
            related(package, main, "rdSupportingPropertyBag")?,
            related(package, main, "rdSupportingPropertyBagStructure")?,
            related(package, main, "richStyles")?,
        ) else {
            return Ok(Self::default());
        };
        let structures = read_structures(&structures);
        let bags = deep(&bags, "spb")
            .map(|node| {
                let index = number::<usize>(&bags, node, "s");
                let keys = index.and_then(|index| structures.get(index));
                let keys = keys.into_iter().flat_map(|structure| &structure.keys);
                keys.zip(named(&bags, node, "v"))
                    .filter_map(|((name, _), node)| {
                        Some((name.to_lowercase(), bags.text(node).trim().parse().ok()?))
                    })
                    .collect()
            })
            .collect();
        let formats: Vec<Option<ValueFormat>> = deep(&styles, "dxf")
            .map(|node| {
                let format = named(&styles, node, "numFmt").next()?;
                let code = styles.attribute(format, "formatCode")?;
                let parsed = FormatCode::parse(&code, Language::English);
                Some(ValueFormat::new(&code, parsed))
            })
            .collect();
        let codes = deep(&styles, "rSty")
            .map(|node| {
                let at = number::<usize>(&styles, node, "dxfid")?;
                formats.get(at).cloned().flatten()
            })
            .collect();
        Ok(Self { bags, codes })
    }

    fn of(&self, bag: usize, name: &str) -> Option<ValueFormat> {
        let style = self.bags.get(bag)?.get(&name.to_lowercase())?;
        self.codes.get(*style)?.clone()
    }
}
