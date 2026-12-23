//! Список авторов презентации. Автор с тем же именем используется повторно.

use ro_codecs::Patch;
use ro_codecs::xml::escape_attribute;
use ro_opc::ns;
use ro_slides::free_section_id;

use super::append;
use crate::PptxError;
use crate::read::comments::THREAD;
use crate::read::{number, related};
use crate::write::parts::Parts;

const RELATION: &str = "http://schemas.microsoft.com/office/2018/10/relationships/authors";

struct Author {
    id: String,
    name: String,
    /// Последний номер примечания автора. Есть только в прежнем виде.
    last: u32,
    is_new: bool,
    is_changed: bool,
}

pub(super) struct Authors {
    /// Часть со списком. До первого нового автора её может не быть.
    part: Option<String>,
    main: String,
    is_old: bool,
    known: Vec<Author>,
}

impl Authors {
    pub fn open(parts: &Parts<'_>, main: &str, is_old: bool) -> Result<Self, PptxError> {
        let kind = if is_old { "commentAuthors" } else { "authors" };
        let part = related(&parts.package, main, kind)?;
        let mut known = Vec::new();
        if let Some(part) = &part {
            let tree = parts.package.xml(part)?;
            known.extend(tree.elements(tree.root()).map(|node| {
                let read = |name| tree.attribute(node, name).unwrap_or_default().into_owned();
                Author {
                    id: read("id"),
                    name: read("name"),
                    last: number(&tree, node, "lastIdx").unwrap_or(0),
                    is_new: false,
                    is_changed: false,
                }
            }));
        }
        Ok(Self {
            part,
            main: main.to_owned(),
            is_old,
            known,
        })
    }

    fn find(&mut self, name: &str) -> usize {
        if let Some(at) = self.known.iter().position(|author| author.name == name) {
            return at;
        }
        let id = match self.is_old {
            true => {
                let ids = self.known.iter().filter_map(|own| own.id.parse().ok());
                ids.max()
                    .map_or(0, |id: u32| id.saturating_add(1))
                    .to_string()
            }
            false => {
                let taken: Vec<&str> = self.known.iter().map(|own| own.id.as_str()).collect();
                free_section_id(name, &taken)
            }
        };
        self.known.push(Author {
            id,
            name: name.to_owned(),
            last: 0,
            is_new: true,
            is_changed: false,
        });
        self.known.len() - 1
    }

    pub fn id(&mut self, name: &str) -> String {
        let at = self.find(name);
        self.known[at].id.clone()
    }

    /// Автор и номер его следующего примечания. `used` — наибольший номер,
    /// который уже стоит у этого автора в части.
    pub fn next(&mut self, name: &str, used: impl Fn(&str) -> u32) -> (String, u32) {
        let at = self.find(name);
        let author = &mut self.known[at];
        author.last = author.last.max(used(&author.id)).saturating_add(1);
        author.is_changed = true;
        (author.id.clone(), author.last)
    }

    /// Записывает новых авторов и последние номера.
    pub fn finish(mut self, parts: &mut Parts<'_>) -> Result<(), PptxError> {
        if !self.known.iter().any(|own| own.is_new || own.is_changed) {
            return Ok(());
        }
        let part = match self.part.take() {
            Some(part) => part,
            None => self.create(parts)?,
        };
        let tree = parts.package.xml(&part)?;
        let p = tree.prefix(tree.root()).to_owned();
        let mut patch = Patch::new();
        for (author, node) in self.known.iter().zip(tree.elements(tree.root())) {
            if author.is_changed {
                patch.set_attribute(&tree, node, "lastIdx", Some(&author.last.to_string()));
            }
        }
        let added: String = self
            .known
            .iter()
            .enumerate()
            .filter(|(_, author)| author.is_new)
            .map(|(index, author)| {
                let (id, name) = (&author.id, escape_attribute(&author.name));
                let initials = escape_attribute(&initials(&author.name));
                match self.is_old {
                    true => format!(
                        "<{p}cmAuthor id=\"{id}\" name=\"{name}\" initials=\"{initials}\" lastIdx=\"{}\" clrIdx=\"{index}\"/>",
                        author.last
                    ),
                    // Так PowerPoint записывает автора без учётной записи.
                    false => format!(
                        "<{p}author id=\"{id}\" name=\"{name}\" initials=\"{initials}\" userId=\"{name}\" providerId=\"None\"/>"
                    ),
                }
            })
            .collect();
        if !added.is_empty() {
            append(&tree, tree.root(), &added, &mut patch);
        }
        parts.package.patch(&part, patch)?;
        Ok(())
    }

    fn create(&self, parts: &mut Parts<'_>) -> Result<String, PptxError> {
        const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
        let (name, kind, relation, body) = match self.is_old {
            true => (
                "ppt/commentAuthors",
                "application/vnd.openxmlformats-officedocument.presentationml.commentAuthors+xml",
                "commentAuthors",
                format!("{HEAD}<p:cmAuthorLst xmlns:p=\"{}\"/>", ns::SLIDE),
            ),
            false => (
                "ppt/authors",
                "application/vnd.ms-powerpoint.authors+xml",
                RELATION,
                format!("{HEAD}<p188:authorLst xmlns:p188=\"{THREAD}\"/>"),
            ),
        };
        let usual = format!("{name}.xml");
        let name = match parts.package.contains(&usual) {
            true => parts.free(name, "xml"),
            false => usual,
        };
        parts.package.add_part(&name, kind, body.into_bytes())?;
        parts.relate(&self.main, relation, &name)?;
        Ok(name)
    }
}

fn initials(name: &str) -> String {
    let words = name
        .split_whitespace()
        .filter_map(|word| word.chars().next());
    words.take(3).flat_map(char::to_uppercase).collect()
}
