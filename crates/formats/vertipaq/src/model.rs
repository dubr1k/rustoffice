//! Описание модели: таблицы, столбцы, связи, меры и показатели.

use std::collections::HashSet;
use std::sync::Arc;

use ro_codecs::Limits;
use ro_codecs::xml::{NodeId, XmlTree};

use crate::Fault;
use crate::archive::{Archive, local, text};
use crate::column::{self, Encoding, Kind, Segment, Value};
use crate::dictionary;

/// Больше строк в одной таблице не читается.
const MAX_ROWS: usize = 20_000_000;
/// Служебный столбец с номером строки.
const ROW_NUMBER: &str = "RowNumber";

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub name: String,
    pub kind: Kind,
    pub is_hidden: bool,
    /// Формула DAX вычисляемого столбца. Значения тоже хранятся в модели.
    pub formula: Option<String>,
    /// Имя столбца, по которому идёт порядок значений.
    pub sort_by: Option<String>,
    /// Имя, под которым столбец записан в файлах.
    key: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub name: String,
    pub is_hidden: bool,
    pub columns: Vec<Column>,
    id: String,
}

/// Связь «многие к одному»: таблица и столбец с каждой стороны.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relation {
    pub from: (String, String),
    pub to: (String, String),
    pub is_active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Measure {
    pub table: String,
    pub name: String,
    pub formula: String,
    /// Числовой формат Excel. Пусто — общий.
    pub format: String,
}

/// Показатель: мера и меры с её целью и статусом.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Kpi {
    pub measure: String,
    pub goal: String,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct PowerPivot {
    archive: Archive,
    pub tables: Vec<Table>,
    pub relations: Vec<Relation>,
    pub measures: Vec<Measure>,
    pub kpis: Vec<Kpi>,
}

/// Связь, пока вместо имён известны внутренние номера.
struct Link {
    id: String,
    ends: [(String, String); 2],
}

fn elements<'t>(
    tree: &'t XmlTree,
    node: Option<NodeId>,
    name: &'t str,
) -> impl Iterator<Item = NodeId> + 't {
    node.into_iter()
        .flat_map(move |node| tree.elements(node))
        .filter(move |own| tree.local_name(*own) == name)
}

fn first(tree: &XmlTree, name: &str) -> Option<NodeId> {
    tree.descendants(tree.root())
        .find(|own| tree.local_name(*own) == name)
}

fn kind(name: &str) -> Kind {
    match name {
        "Integer" | "BigInt" | "UnsignedInt" | "UnsignedBigInt" | "SmallInt" | "TinyInt" => {
            Kind::Whole
        }
        "Double" | "Single" => Kind::Real,
        "Date" => Kind::Date,
        "Boolean" => Kind::Logical,
        "Currency" => Kind::Currency,
        _ => Kind::Text,
    }
}

impl PowerPivot {
    /// Читает описание. Данные столбцов распаковываются отдельно.
    pub fn open(data: Arc<[u8]>, limits: Limits) -> Result<Self, Fault> {
        let archive = Archive::open(data, limits)?;
        let find = |end: &str| {
            let names: Vec<String> = archive
                .names()
                .filter(|name| name.ends_with(end))
                .map(str::to_owned)
                .collect();
            names
        };
        let cube = find(".cub.xml");
        let cube = archive.xml(cube.first().ok_or(Fault::Broken("no cube"))?)?;
        let mut tables = Vec::new();
        let mut links = Vec::new();
        for name in find(".dim.xml") {
            let tree = archive.xml(&name)?;
            let Some(root) = first(&tree, "Dimension") else {
                continue;
            };
            tables.push(table(&tree, root));
            links.extend(links_of(&tree, root));
        }
        // Имена и порядок для пользователя задаёт куб.
        let root = first(&cube, "Cube").ok_or(Fault::Broken("no cube"))?;
        let order: Vec<(String, String, bool)> =
            elements(&cube, local(&cube, root, "Dimensions"), "Dimension")
                .map(|own| {
                    let is_hidden = text(&cube, own, "Visible") == "false";
                    (
                        text(&cube, own, "DimensionID"),
                        text(&cube, own, "Name"),
                        is_hidden,
                    )
                })
                .collect();
        for own in &mut tables {
            if let Some((_, name, is_hidden)) = order.iter().find(|(id, ..)| *id == own.id) {
                own.name.clone_from(name);
                own.is_hidden = *is_hidden;
            }
        }
        tables.sort_by_key(|own| order.iter().position(|(id, ..)| *id == own.id));

        // Действующие связи перечислены в группах мер.
        let mut active = HashSet::new();
        for name in find(".det.xml") {
            let tree = archive.xml(&name)?;
            for node in tree.descendants(tree.root()) {
                if tree.local_name(node) == "RelationshipID" {
                    active.insert(tree.text(node));
                }
            }
        }
        let relations = links
            .iter()
            .filter_map(|own| {
                let end = |(table, column): &(String, String)| {
                    let table = tables.iter().find(|known| known.id == *table)?;
                    let column = table.columns.iter().find(|known| known.key == *column)?;
                    Some((table.name.clone(), column.name.clone()))
                };
                Some(Relation {
                    from: end(&own.ends[0])?,
                    to: end(&own.ends[1])?,
                    is_active: active.contains(&own.id),
                })
            })
            .collect();

        let (mut measures, mut kpis) = (Vec::new(), Vec::new());
        for name in find(".scr.xml") {
            let tree = archive.xml(&name)?;
            for node in tree.descendants(tree.root()) {
                if tree.local_name(node) == "Command" {
                    script(&text(&tree, node, "Text"), &mut measures, &mut kpis);
                }
            }
            for node in tree.descendants(tree.root()) {
                if tree.local_name(node) != "CalculationProperty" {
                    continue;
                }
                let name = text(&tree, node, "CalculationReference");
                let format = text(&tree, node, "FormatString");
                let format = format.trim().trim_matches('\'');
                let Some((name, _)) = bracketed(&name) else {
                    continue;
                };
                if let Some(own) = measures.iter_mut().find(|own| own.name == name) {
                    format.clone_into(&mut own.format);
                }
            }
        }
        Ok(Self {
            archive,
            tables,
            relations,
            measures,
            kpis,
        })
    }

    /// Значения столбцов таблицы в порядке [`Table::columns`].
    pub fn read(&self, table: &str) -> Result<Vec<Vec<Value>>, Fault> {
        let own = self.tables.iter().find(|own| own.name == table);
        let own = own.ok_or_else(|| Fault::Unknown(table.to_owned()))?;
        // Индексы и связи лежат рядом под именами с `$`.
        let start = format!("{}.", own.id);
        let name = self.archive.names().find(|name| {
            name.strip_prefix(&start)
                .and_then(|rest| rest.strip_suffix(".tbl.xml"))
                .is_some_and(|rest| rest.bytes().all(|own| own.is_ascii_digit()))
        });
        let tree = self
            .archive
            .xml(name.ok_or(Fault::Broken("no table data"))?)?;
        let stored: Vec<NodeId> = tree
            .descendants(tree.root())
            .filter(|node| {
                tree.attribute(*node, "class")
                    .is_some_and(|class| class == "XMRawColumn")
            })
            .collect();
        let mut output = Vec::new();
        for column in &own.columns {
            let node = stored
                .iter()
                .find(|node| tree.attribute(**node, "name").as_deref() == Some(&*column.key));
            let node = *node.ok_or(Fault::Broken("no column data"))?;
            output.push(self.column(&tree, node, column.kind)?);
        }
        let rows = output.first().map_or(0, Vec::len);
        if output.iter().any(|own| own.len() != rows) {
            return Err(Fault::Broken("columns of different length"));
        }
        Ok(output)
    }

    fn column(&self, tree: &XmlTree, node: NodeId, kind: Kind) -> Result<Vec<Value>, Fault> {
        let segments = segments(tree, node);
        let (mut encoding, mut file) = (None, None);
        for own in objects(tree, node, "DataObjects", "DataObject") {
            let class = tree.attribute(own, "class").unwrap_or_default();
            let name = tree.attribute(own, "name").unwrap_or_default();
            if class.starts_with("XMHashDataDictionary") {
                encoding = Some(Encoding::Dictionary(name.into_owned()));
            } else if class.starts_with("XMValueDataDictionary") {
                let number = |name: &str| property(tree, own, name);
                let magnitude = number("Magnitude").filter(|own| *own != 0.0);
                encoding = Some(Encoding::Formula {
                    base: number("BaseId").unwrap_or(0.0),
                    magnitude: magnitude.unwrap_or(1.0),
                });
            } else if class == "XMRawColumnPartitionDataObject" {
                file = Some(name.into_owned());
            }
        }
        // Число строк записано в описании, верить ему на слово нельзя.
        let rows = segments
            .iter()
            .try_fold(0usize, |all, own| all.checked_add(own.rows))
            .filter(|rows| *rows <= MAX_ROWS)
            .ok_or(Fault::TooLarge)?;
        if rows == 0 {
            return Ok(Vec::new());
        }
        let (Some(encoding), Some(file)) = (encoding, file) else {
            // Совсем пустой столбец данных не хранит.
            return Ok(vec![Value::Blank; rows]);
        };
        let ids = column::ids(&self.archive.file(&file)?, &segments)?;
        let entries = match &encoding {
            Encoding::Dictionary(name) => Some(dictionary::read(&self.archive.file(name)?)?),
            Encoding::Formula { .. } => None,
        };
        column::values(&ids, &segments, &encoding, entries.as_ref(), kind)
    }
}

/// Объекты `XMObject` внутри списка: `Members/Member`, `DataObjects/DataObject`.
fn objects<'t>(
    tree: &'t XmlTree,
    node: NodeId,
    list: &str,
    item: &'t str,
) -> impl Iterator<Item = NodeId> + 't {
    elements(tree, local(tree, node, list), item)
        .filter_map(move |own| local(tree, own, "XMObject"))
}

fn member(tree: &XmlTree, node: NodeId, name: &str) -> Option<NodeId> {
    elements(tree, local(tree, node, "Members"), "Member")
        .find(|own| text(tree, *own, "Name") == name)
        .and_then(|own| local(tree, own, "XMObject"))
}

fn property(tree: &XmlTree, node: NodeId, name: &str) -> Option<f64> {
    let own = local(tree, node, "Properties")?;
    text(tree, own, name).trim().parse().ok()
}

fn segments(tree: &XmlTree, column: NodeId) -> Vec<Segment> {
    let lists = elements(tree, local(tree, column, "Collections"), "Collection");
    let list = lists
        .filter(|own| text(tree, *own, "Name") == "Segments")
        .flat_map(|own| {
            let inner = local(tree, own, "XMObjects").unwrap_or(own);
            elements(tree, Some(inner), "XMObject")
        });
    list.map(|node| {
        let count = |node: Option<NodeId>, name: &str| {
            let own = node.and_then(|node| property(tree, node, name));
            own.map_or(0, |own| own as usize)
        };
        let part = member(tree, node, "SubSegment");
        let packing = part.and_then(|own| member(tree, own, "CompressionInfo"));
        let class = packing.and_then(|own| tree.attribute(own, "class"));
        let width = class
            .as_deref()
            .and_then(|own| own.rsplit_once('<')?.1.split('>').next()?.parse().ok());
        let stats = member(tree, node, "ColumnSegmentStats");
        let has_blanks = stats
            .and_then(|own| local(tree, own, "Properties"))
            .is_some_and(|own| text(tree, own, "HasNulls") == "true");
        Segment {
            rows: count(Some(node), "Records"),
            packed: count(part, "Records"),
            width: width.unwrap_or(0),
            is_serial: class.as_deref() == Some("XM123CompressionInfo"),
            least: count(packing, "Min") as u32,
            has_blanks,
        }
    })
    .collect()
}

/// Порядок столбца ссылается на другой столбец номером. Ссылка на себя и на
/// неизвестный столбец порядка не меняет.
fn named_order(mut columns: Vec<Column>) -> Vec<Column> {
    let known: Vec<(String, String)> = columns
        .iter()
        .map(|own| (own.key.clone(), own.name.clone()))
        .collect();
    for own in &mut columns {
        own.sort_by = own.sort_by.take().and_then(|key| {
            let found = known.iter().find(|(id, _)| *id == key && *id != own.key);
            found.map(|(_, name)| name.clone())
        });
    }
    columns
}

fn table(tree: &XmlTree, node: NodeId) -> Table {
    let list = elements(tree, local(tree, node, "Attributes"), "Attribute");
    let columns = list
        .filter_map(|own| {
            let (name, key) = (text(tree, own, "Name"), text(tree, own, "ID"));
            if key == ROW_NUMBER {
                return None;
            }
            let column =
                local(tree, own, "KeyColumns").and_then(|own| local(tree, own, "KeyColumn"));
            let formula = column
                .and_then(|own| local(tree, own, "Source"))
                .map(|own| text(tree, own, "Expression"))
                .filter(|own| !own.is_empty());
            // Тип вычисляемого столбца записан отдельно.
            let stated = column.map_or_else(String::new, |own| text(tree, own, "DataType"));
            let inferred = text(tree, own, "InferredDatatype");
            let stated = if inferred.is_empty() {
                stated
            } else {
                inferred
            };
            Some(Column {
                name,
                kind: kind(&stated),
                is_hidden: text(tree, own, "AttributeHierarchyVisible") == "false",
                formula,
                // Здесь ещё номер столбца, имя подставляется ниже.
                sort_by: text(tree, own, "OrderBy")
                    .starts_with("Attribute")
                    .then(|| text(tree, own, "OrderByAttributeID"))
                    .filter(|own| !own.is_empty()),
                key,
            })
        })
        .collect();
    let columns = named_order(columns);
    Table {
        name: text(tree, node, "Name"),
        is_hidden: false,
        columns,
        id: text(tree, node, "ID"),
    }
}

fn links_of(tree: &XmlTree, node: NodeId) -> Vec<Link> {
    let end = |own: NodeId, name: &str| {
        let own = local(tree, own, name)?;
        let column =
            local(tree, own, "Attributes").and_then(|own| local(tree, own, "Attribute"))?;
        Some((
            text(tree, own, "DimensionID"),
            text(tree, column, "AttributeID"),
        ))
    };
    elements(tree, local(tree, node, "Relationships"), "Relationship")
        .filter_map(|own| {
            Some(Link {
                id: text(tree, own, "ID"),
                ends: [
                    end(own, "FromRelationshipEnd")?,
                    end(own, "ToRelationshipEnd")?,
                ],
            })
        })
        .collect()
}

/// Имя в квадратных скобках и то, что после него.
fn bracketed(text: &str) -> Option<(String, &str)> {
    let start = text.find('[')? + 1;
    let mut output = String::new();
    let mut letters = text[start..].char_indices().peekable();
    while let Some((at, letter)) = letters.next() {
        if letter != ']' {
            output.push(letter);
        } else if letters.next_if(|(_, next)| *next == ']').is_some() {
            output.push(']');
        } else {
            return Some((output, &text[start + at + 1..]));
        }
    }
    None
}

/// Инструкции сценария. Точка с запятой внутри строки, имени и комментария
/// инструкцию не заканчивает.
fn statements(text: &str) -> Vec<&str> {
    let (mut output, mut start) = (Vec::new(), 0);
    let mut closing: Option<&str> = None;
    let mut at = 0;
    while let Some(letter) = text[at..].chars().next() {
        let rest = &text[at..];
        if let Some(end) = closing {
            if rest.starts_with(end) {
                closing = None;
                at += end.len();
                continue;
            }
        } else {
            closing = match letter {
                '"' => Some("\""),
                '\'' => Some("'"),
                '[' => Some("]"),
                '-' if rest.starts_with("--") => Some("\n"),
                '/' if rest.starts_with("//") => Some("\n"),
                '/' if rest.starts_with("/*") => Some("*/"),
                _ => None,
            };
            if letter == ';' {
                output.push(&text[start..at]);
                start = at + 1;
            }
        }
        at += letter.len_utf8();
    }
    output.push(&text[start..]);
    output
}

/// Инструкция без комментариев и пробелов перед ней.
fn body(mut text: &str) -> &str {
    loop {
        text = text.trim_start();
        let rest = if text.starts_with("--") || text.starts_with("//") {
            text.split_once('\n')
        } else if text.starts_with("/*") {
            text.split_once("*/")
        } else {
            return text;
        };
        text = rest.map_or("", |(_, rest)| rest);
    }
}

/// Мера без имени модели впереди. Его пишет Excel, когда сам создаёт меру для
/// поля, которое перенесли в значения сводной: `[Model].'Range'[Sum of Price]`.
fn after_model(text: &str) -> &str {
    let text = text.trim_start();
    let rest = bracketed(text).filter(|_| text.starts_with('['));
    rest.and_then(|(_, rest)| rest.trim_start().strip_prefix('.'))
        .map_or(text, str::trim_start)
}

fn script(text: &str, measures: &mut Vec<Measure>, kpis: &mut Vec<Kpi>) {
    for own in statements(text) {
        let own = body(own);
        if let Some(rest) = own.strip_prefix("CREATE MEASURE") {
            let rest = after_model(rest);
            let Some((name, tail)) = bracketed(rest) else {
                continue;
            };
            let Some(formula) = tail.trim_start().strip_prefix('=') else {
                continue;
            };
            let table = rest.split('[').next().unwrap_or_default().trim();
            let table = table
                .strip_prefix('\'')
                .and_then(|own| own.strip_suffix('\''))
                .map_or_else(|| table.to_owned(), |own| own.replace("''", "'"));
            measures.push(Measure {
                table,
                name,
                formula: formula.trim().to_owned(),
                format: String::new(),
            });
        } else if let Some(rest) = own.strip_prefix("CREATE KPI") {
            let after = |word: &str| {
                let (_, rest) = rest.split_once(word)?;
                bracketed(rest).map(|(name, _)| name)
            };
            if let Some(measure) = after(" AS ") {
                kpis.push(Kpi {
                    measure,
                    goal: after("GOAL =").unwrap_or_default(),
                    status: after("STATUS =").unwrap_or_default(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_split_outside_of_quotes() {
        let text = "-- note; it's\nCREATE MEASURE 'It''s'[A]]B]=\"x;y\" & [c;d]; /* ; */\n\
                    CREATE MEASURE T[E] = 1;\n\
                    CREATE KPI CURRENTCUBE.[E] AS Measures.[E], GOAL = Measures.[G], \
                    STATUS = Measures.[S], STATUS_GRAPHIC = 'x';";
        let (mut measures, mut kpis) = (Vec::new(), Vec::new());
        script(text, &mut measures, &mut kpis);
        let all: Vec<(&str, &str, &str)> = measures
            .iter()
            .map(|own| (&*own.table, &*own.name, &*own.formula))
            .collect();
        assert_eq!(all, [("It's", "A]B", "\"x;y\" & [c;d]"), ("T", "E", "1")]);
        assert_eq!(
            (&*kpis[0].measure, &*kpis[0].goal, &*kpis[0].status),
            ("E", "G", "S")
        );
    }

    /// Запись порядка взята из описания формата: образца с ней в проекте нет.
    #[test]
    fn a_column_is_sorted_by_another_one() {
        let attribute = |id: &str, name: &str, order: &str| {
            format!("<Attribute><ID>{id}</ID><Name>{name}</Name>{order}</Attribute>")
        };
        let by = |id: &str| {
            format!("<OrderBy>AttributeKey</OrderBy><OrderByAttributeID>{id}</OrderByAttributeID>")
        };
        let xml = format!(
            "<Dimension><ID>d</ID><Name>Дни</Name><Attributes>{}{}{}</Attributes></Dimension>",
            attribute("m1", "Месяц", &by("n1")),
            attribute("n1", "Номер", "<OrderBy>Key</OrderBy>"),
            attribute("x1", "Год", &by("x1")),
        );
        let tree = XmlTree::parse("model", xml.as_bytes(), &Limits::default()).unwrap();
        let table = table(&tree, tree.root());
        let order: Vec<Option<&str>> = table
            .columns
            .iter()
            .map(|own| own.sort_by.as_deref())
            .collect();
        assert_eq!(order, [Some("Номер"), None, None]);
    }

    #[test]
    fn measures_made_by_excel_are_read() {
        let text = "-- Excel measure command (do not modify manually) --\n\n\
                    CREATE MEASURE [Model].'Range'[Sum of Price]=SUM('Range'[Price]);\n\
                    CREATE MEASURE [Model] . T[All]=1;\nCREATE MEASURE T[A.B]=2;";
        let (mut measures, mut kpis) = (Vec::new(), Vec::new());
        script(text, &mut measures, &mut kpis);
        let all: Vec<(&str, &str, &str)> = measures
            .iter()
            .map(|own| (&*own.table, &*own.name, &*own.formula))
            .collect();
        let wanted = [
            ("Range", "Sum of Price", "SUM('Range'[Price])"),
            ("T", "All", "1"),
            ("T", "A.B", "2"),
        ];
        assert_eq!(all, wanted);
    }
}
