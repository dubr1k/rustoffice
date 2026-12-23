//! Список авторов обсуждений книги. Автор с тем же именем используется повторно.

use ro_codecs::Patch;
use ro_codecs::xml::escape_attribute;
use ro_opc::Package;

use super::{HEAD, append, free_part};
use crate::{XlsxError, guid};

const RELATION: &str = "http://schemas.microsoft.com/office/2017/10/relationships/person";
const TYPE: &str = "application/vnd.ms-excel.person+xml";
pub(super) const NAMESPACE: &str =
    "http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments";

pub(super) struct People<'a> {
    main: &'a str,
    known: Vec<(String, String)>,
    /// Сколько авторов уже записано в части.
    written: usize,
}

impl<'a> People<'a> {
    pub fn open(package: &Package, main: &'a str) -> Result<Self, XlsxError> {
        let known: Vec<_> = crate::read::comments::people(package, main)?
            .into_iter()
            .collect();
        Ok(Self {
            main,
            written: known.len(),
            known,
        })
    }

    pub fn id(&mut self, name: &str) -> String {
        if let Some((id, _)) = self.known.iter().find(|(_, known)| known == name) {
            return id.clone();
        }
        let taken: Vec<String> = self.known.iter().map(|(id, _)| id.clone()).collect();
        let id = guid::free(&format!("person/{name}"), &taken);
        self.known.push((id.clone(), name.to_owned()));
        id
    }

    pub fn finish(self, package: &mut Package) -> Result<(), XlsxError> {
        if self.known.len() == self.written {
            return Ok(());
        }
        let known = package.related(self.main, "person")?;
        let part = match known.filter(|part| package.contains(part)) {
            Some(part) => part,
            None => {
                let usual = "xl/persons/person.xml".to_owned();
                let part = match package.contains(&usual) {
                    true => free_part(package, "xl/persons/person", "xml"),
                    false => usual,
                };
                let body = format!("{HEAD}<personList xmlns=\"{NAMESPACE}\"/>");
                package.add_part(&part, TYPE, body.into_bytes())?;
                package.add_relationship(self.main, RELATION, &part)?;
                part
            }
        };
        let tree = package.xml(&part)?;
        let p = tree.prefix(tree.root());
        let added = self.known[self.written..].iter().map(|(id, name)| {
            let name = escape_attribute(name);
            // Так Excel записывает автора без учётной записи.
            format!("<{p}person displayName=\"{name}\" id=\"{id}\" userId=\"{name}\" providerId=\"None\"/>")
        });
        let added: String = added.collect();
        let mut patch = Patch::new();
        append(&tree, tree.root(), &added, &mut patch);
        package.patch(&part, patch)?;
        Ok(())
    }
}
