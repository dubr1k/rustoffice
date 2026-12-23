//! Чтение DOCX в общее описание документа.

mod body;
mod inline;
mod look;
mod numbering;
mod picture;
mod section;
mod styles;
mod table;

use std::collections::{BTreeSet, HashMap, HashSet};

use ro_codecs::xml::{NodeId, XmlTree};
use ro_i18n::Phrase;
use ro_manuscript::{Comment, Manuscript, Note, NoteKind, ParagraphLook};
use ro_opc::{OpcError, Package, Relationship, ns};

/// Что не переносится в общее описание.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Loss {
    Chart,
    Shape,
    Math,
    Object,
}

impl Loss {
    fn phrase(self) -> Phrase {
        match self {
            Self::Chart => Phrase::new("Диаграммы не перенесены", "Charts were not carried over"),
            Self::Shape => Phrase::new(
                "От фигур и надписей остался только текст",
                "Only the text of shapes and text boxes was kept",
            ),
            Self::Math => Phrase::new(
                "Уравнения записаны обычным текстом",
                "Equations were written as plain text",
            ),
            Self::Object => Phrase::new(
                "Вложенные объекты не перенесены",
                "Embedded objects were not carried over",
            ),
        }
    }
}

/// Часть пакета с её связями.
struct Part {
    tree: XmlTree,
    related: HashMap<String, Relationship>,
}

impl Part {
    fn open(package: &Package, name: &str) -> Result<Self, OpcError> {
        let related = package.relationships(name)?;
        Ok(Self {
            tree: package.xml(name)?,
            related: related
                .into_iter()
                .map(|one| (one.id.clone(), one))
                .collect(),
        })
    }

    /// Дочерний элемент Word.
    fn child(&self, node: NodeId, name: &str) -> Option<NodeId> {
        self.tree.child(node, ns::WORD, name)
    }

    fn value(&self, node: NodeId, name: &str) -> Option<String> {
        let child = self.child(node, name)?;
        self.attribute(child, "val")
    }

    fn attribute(&self, node: NodeId, name: &str) -> Option<String> {
        let value = self.tree.attribute_ns(node, ns::WORD, name)?;
        Some(value.into_owned())
    }

    fn number<T: std::str::FromStr>(&self, node: NodeId, name: &str) -> Option<T> {
        self.attribute(node, name)?.trim().parse().ok()
    }

    /// Переключатель: отсутствие значения означает «включено».
    fn flag(&self, node: NodeId, name: &str) -> Option<bool> {
        let child = self.child(node, name)?;
        let value = self.attribute(child, "val");
        Some(!matches!(
            value.as_deref(),
            Some("0" | "false" | "off" | "none")
        ))
    }

    /// Длина в двадцатых долях пункта. Strict пишет её с единицей.
    fn length(&self, node: NodeId, name: &str) -> Option<i32> {
        let text = self.attribute(node, name)?;
        let text = text.trim();
        let units = [
            ("pt", 20.0),
            ("in", 1440.0),
            ("cm", 566.93),
            ("mm", 56.693),
            ("pc", 240.0),
        ];
        for (unit, scale) in units {
            if let Some(number) = text.strip_suffix(unit) {
                return Some((number.trim().parse::<f64>().ok()? * scale).round() as i32);
            }
        }
        Some(text.parse::<f64>().ok()?.round() as i32)
    }
}

struct Reader<'a> {
    package: &'a Package,
    fonts: look::ThemeFonts,
    tables: HashMap<String, table::TableStyle>,
    /// Вид абзацев по стилю вместе с предками. Без имени — стиль по умолчанию.
    looks: HashMap<Option<String>, ParagraphLook>,
    /// Промежутки «авто» у стилей, так же вместе с предками.
    autos: HashMap<Option<String>, [Option<bool>; 2]>,
    /// Номер списка файла и место в описании.
    lists: HashMap<String, usize>,
    notes: HashMap<(bool, String), usize>,
    comments: HashMap<String, usize>,
    /// Примечания, у которых в тексте есть начало и конец.
    ranged: HashSet<usize>,
    /// Номера открытых закладок и их имена.
    bookmarks: HashMap<String, String>,
    losses: BTreeSet<Loss>,
    depth: usize,
}

/// Читает пакет. Вместе с документом возвращает то, что не перенесено.
pub fn read(package: &Package) -> Result<(Manuscript, Vec<Phrase>), OpcError> {
    let main = package.main_part()?;
    let part = |kind: &str| -> Result<Option<Part>, OpcError> {
        let name = package.related(&main, kind)?;
        let name = name.filter(|name| package.contains(name));
        name.map(|name| Part::open(package, &name)).transpose()
    };
    let mut reader = Reader {
        package,
        fonts: look::ThemeFonts::read(part("theme")?.as_ref()),
        tables: HashMap::new(),
        looks: HashMap::new(),
        autos: HashMap::new(),
        lists: HashMap::new(),
        notes: HashMap::new(),
        comments: HashMap::new(),
        ranged: HashSet::new(),
        bookmarks: HashMap::new(),
        losses: BTreeSet::new(),
        depth: 0,
    };
    let mut manuscript = Manuscript {
        properties: ro_properties_format::read(package),
        ..Manuscript::default()
    };
    if let Some(part) = part("numbering")? {
        reader.numbering(&part, &mut manuscript);
    }
    if let Some(part) = part("styles")? {
        reader.styles(&part, &mut manuscript);
    }
    if let Some(part) = part("settings")? {
        let root = part.tree.root();
        manuscript.has_even = part.flag(root, "evenAndOddHeaders").unwrap_or_default();
        let step = part.child(root, "defaultTabStop");
        manuscript.tab_step = step.and_then(|step| part.length(step, "val"));
    }
    // Сначала места сносок и примечаний, потом текст, который на них ссылается.
    let footnotes = part("footnotes")?;
    let endnotes = part("endnotes")?;
    let comments = part("comments")?;
    let mut places = Vec::new();
    for (part, name, is_end) in [
        (&footnotes, "footnote", false),
        (&endnotes, "endnote", true),
    ] {
        let Some(part) = part else {
            continue;
        };
        for node in part.tree.children_named(part.tree.root(), ns::WORD, name) {
            let is_real = part
                .attribute(node, "type")
                .is_none_or(|kind| kind == "normal");
            if let Some(id) = part.attribute(node, "id").filter(|_| is_real) {
                reader.notes.insert((is_end, id), places.len());
                places.push((part, node, is_end));
            }
        }
    }
    let mut remarks = Vec::new();
    if let Some(part) = &comments {
        for node in part
            .tree
            .children_named(part.tree.root(), ns::WORD, "comment")
        {
            if let Some(id) = part.attribute(node, "id") {
                reader.comments.insert(id, remarks.len());
                remarks.push((part, node));
            }
        }
    }
    let document = Part::open(package, &main)?;
    if let Some(body) = document.child(document.tree.root(), "body") {
        reader.document(&document, body, &mut manuscript)?;
    }
    for (part, node, is_end) in places {
        let mut blocks = reader.blocks(part, node)?;
        ro_manuscript::drop_leading_space(&mut blocks);
        let kind = if is_end {
            NoteKind::Endnote
        } else {
            NoteKind::Footnote
        };
        manuscript.notes.push(Note { kind, blocks });
    }
    for (part, node) in remarks {
        let text = |name: &str| part.attribute(node, name).unwrap_or_default();
        manuscript.comments.push(Comment {
            author: text("author"),
            initials: text("initials"),
            date: text("date"),
            blocks: reader.blocks(part, node)?,
        });
    }
    let losses = reader.losses.into_iter().map(Loss::phrase).collect();
    Ok((manuscript, losses))
}
