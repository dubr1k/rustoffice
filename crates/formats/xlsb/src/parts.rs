//! Части книги: какие переводятся, какие копируются и какие остаются в
//! исходном файле.
//!
//! Обход идёт по связям от корня пакета, поэтому части, на которые никто
//! больше не ссылается, в новый файл не попадают.

use std::collections::{BTreeMap, HashMap};

use ro_codecs::Patch;
use ro_codecs::xml::{XmlTree, escape_attribute};
use ro_opc::{Package, ns, relationships_part};

use crate::XlsbError;
use crate::lost::{Loss, Lost};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Book,
    Sheet,
    Chart,
    /// Лист макросов или диалога. Вместо него записывается пустой лист.
    Macro,
    Strings,
    Styles,
    Comments,
    Table,
    Outer,
    Metadata,
    /// Одинаковая в обоих форматах часть.
    Copy,
}

impl Role {
    /// Тип части в XLSX.
    pub fn markup(self) -> Option<&'static str> {
        Some(match self {
            Self::Book => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"
            }
            Self::Sheet | Self::Macro => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"
            }
            Self::Chart => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml"
            }
            Self::Strings => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"
            }
            Self::Styles => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"
            }
            Self::Comments => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml"
            }
            Self::Table => "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml",
            Self::Outer => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml"
            }
            Self::Metadata => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml"
            }
            Self::Copy => return None,
        })
    }

    /// Тип части в XLSB.
    pub fn binary(self) -> Option<&'static str> {
        Some(match self {
            Self::Book => crate::MAIN,
            Self::Sheet | Self::Macro => "application/vnd.ms-excel.worksheet",
            Self::Chart => "application/vnd.ms-excel.chartsheet",
            Self::Strings => "application/vnd.ms-excel.sharedStrings",
            Self::Styles => "application/vnd.ms-excel.styles",
            Self::Comments => "application/vnd.ms-excel.comments",
            Self::Table => "application/vnd.ms-excel.table",
            Self::Outer => "application/vnd.ms-excel.externalLink",
            Self::Metadata => "application/vnd.ms-excel.sheetMetadata",
            Self::Copy => return None,
        })
    }
}

/// Что делать с целью связи: перевести, оставить или сообщить о потере.
fn role(kind: &str, owner: Role) -> Result<Role, Option<Loss>> {
    let is_sheet = matches!(owner, Role::Sheet | Role::Chart | Role::Macro);
    Ok(match kind.rsplit('/').next().unwrap_or_default() {
        "officeDocument" => Role::Book,
        "worksheet" => Role::Sheet,
        "chartsheet" => Role::Chart,
        "dialogsheet" | "xlMacrosheet" | "xlIntlMacrosheet" => Role::Macro,
        "sharedStrings" => Role::Strings,
        "styles" => Role::Styles,
        "comments" => Role::Comments,
        "table" => Role::Table,
        "externalLink" => Role::Outer,
        "sheetMetadata" => Role::Metadata,
        "pivotTable" | "pivotCacheDefinition" | "pivotCacheRecords" => {
            return Err(Some(Loss::Pivot));
        }
        "connections" | "queryTable" | "tableSingleCells" | "xmlMaps" | "powerPivotData" => {
            return Err(Some(Loss::Query));
        }
        "slicer" | "slicerCache" | "timeline" | "timelineCache" => {
            return Err(Some(Loss::Slicer));
        }
        "control" | "ctrlProp" => return Err(Some(Loss::Control)),
        "oleObject" | "package" if is_sheet => return Err(Some(Loss::Control)),
        "rdRichValue" => return Err(Some(Loss::RichValue)),
        name if name.starts_with("rdRichValue") || name.starts_with("richValue") => {
            return Err(None);
        }
        "revisionHeaders" | "usernames" => return Err(Some(Loss::Revisions)),
        "origin" => return Err(Some(Loss::Signature)),
        // Порядок расчёта, быстрый поиск строк и ответы внешних программ
        // Excel строит заново.
        "calcChain" | "xlBinaryIndex" | "volatileDependencies" => return Err(None),
        _ => Role::Copy,
    })
}

/// Есть ли у части двоичная запись, которую программа не знает.
fn is_strange(content_type: &str) -> bool {
    let kind = content_type.strip_prefix("application/vnd.ms-excel.");
    kind.is_some_and(|kind| !kind.ends_with("+xml"))
}

/// Части книги с их ролями.
pub struct Survey<'a> {
    package: &'a Package,
    roles: BTreeMap<String, Role>,
    /// Цель каждой оставленной связи; у внешних её нет.
    links: HashMap<String, HashMap<String, Option<String>>>,
}

impl<'a> Survey<'a> {
    pub fn of(package: &'a Package, lost: &mut Lost) -> Result<Self, XlsbError> {
        let mut survey = Self {
            package,
            roles: BTreeMap::new(),
            links: HashMap::new(),
        };
        let mut waiting = vec![(String::new(), Role::Copy)];
        while let Some((source, owner)) = waiting.pop() {
            let mut links = HashMap::new();
            for relation in package.relationships(&source)? {
                if relation.is_external() {
                    links.insert(relation.id, None);
                    continue;
                }
                let target = relation.target;
                if !package.contains(&target) {
                    continue;
                }
                let role = match role(&relation.kind, owner) {
                    Ok(role) => role,
                    Err(loss) => {
                        if let Some(loss) = loss {
                            lost.add(loss);
                        }
                        continue;
                    }
                };
                if role == Role::Copy {
                    let kind = package.content_type(&target)?.unwrap_or_default();
                    if is_strange(&kind) {
                        lost.add(Loss::Other);
                        continue;
                    }
                }
                if !survey.roles.contains_key(&target) {
                    survey.roles.insert(target.clone(), role);
                    waiting.push((target.clone(), role));
                }
                links.insert(relation.id, Some(target));
            }
            survey.links.insert(source, links);
        }
        Ok(survey)
    }

    pub fn all(&self, role: Role) -> impl Iterator<Item = &str> {
        let parts = self.roles.iter().filter(move |(_, own)| **own == role);
        parts.map(|(name, _)| name.as_str())
    }

    pub fn first(&self, role: Role) -> Option<&str> {
        self.all(role).next()
    }

    /// Часть, на которую ведёт связь.
    pub fn target(&self, source: &str, id: &str) -> Option<&str> {
        self.links.get(source)?.get(id)?.as_deref()
    }

    /// Номера связей, которые остаются в новом файле.
    pub fn relations(&self, source: &str) -> Vec<String> {
        let links = self.links.get(source).into_iter().flatten();
        links.map(|(id, _)| id.clone()).collect()
    }

    /// Цели связей части с этой ролью.
    pub fn targets(&self, source: &str, role: Role) -> Vec<&str> {
        let links = self.links.get(source).into_iter().flatten();
        let targets = links.filter_map(|(_, target)| target.as_deref());
        let mut output: Vec<&str> = targets
            .filter(|target| self.roles.get(*target) == Some(&role))
            .collect();
        output.sort_unstable();
        output
    }

    pub fn forget(&mut self, name: &str) {
        self.roles.remove(name);
        for links in self.links.values_mut() {
            links.retain(|_, target| target.as_deref() != Some(name));
        }
    }

    /// Собирает новый архив из переведённых частей и копий.
    pub fn build(
        &self,
        mut translated: HashMap<String, Vec<u8>>,
        extension: &str,
        content_type: impl Fn(Role) -> Option<&'static str>,
    ) -> Result<Vec<u8>, XlsbError> {
        let rename = |name: &str| match self.roles.get(name) {
            Some(Role::Copy) | None => name.to_owned(),
            Some(_) => renamed(name, extension),
        };
        let mut types = String::new();
        let mut parts = Vec::new();
        parts.extend(self.relations_of("", extension)?);
        for (name, role) in &self.roles {
            let kind = match content_type(*role) {
                Some(kind) => kind.to_owned(),
                None => self.package.content_type(name)?.unwrap_or_default(),
            };
            types.push_str(&format!(
                "<Override PartName=\"/{}\" ContentType=\"{}\"/>",
                escape_attribute(&rename(name)),
                escape_attribute(&kind)
            ));
            let data = match translated.remove(name) {
                Some(data) => data,
                None => self.package.part(name)?.to_vec(),
            };
            parts.push((rename(name), data));
            parts.extend(self.relations_of(name, extension)?);
        }
        let types = format!(
            "{}<Types xmlns=\"{}\"><Default Extension=\"rels\" \
             ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
             <Default Extension=\"xml\" ContentType=\"application/xml\"/>{types}</Types>",
            crate::xml::HEADER,
            ns::CONTENT_TYPES
        );
        parts.insert(0, ("[Content_Types].xml".to_owned(), types.into_bytes()));
        Ok(ro_opc::build_archive(parts)?)
    }

    /// Связи части: без отброшенных и с новыми именами целей.
    fn relations_of(
        &self,
        source: &str,
        extension: &str,
    ) -> Result<Option<(String, Vec<u8>)>, XlsbError> {
        let part = relationships_part(source);
        let Some(links) = self.links.get(source).filter(|links| !links.is_empty()) else {
            return Ok(None);
        };
        let tree = self.package.xml(&part)?;
        let patch = self.relations_patch(&tree, links, extension);
        let text = patch.apply(tree.source()).map_err(|error| {
            XlsbError::Package(ro_opc::OpcError::Patch {
                part: part.as_str().into(),
                error,
            })
        })?;
        let owner = match self.roles.get(source) {
            None | Some(Role::Copy) => source.to_owned(),
            Some(_) => renamed(source, extension),
        };
        Ok(Some((relationships_part(&owner), text.into_bytes())))
    }

    fn relations_patch(
        &self,
        tree: &XmlTree,
        links: &HashMap<String, Option<String>>,
        extension: &str,
    ) -> Patch {
        let mut patch = Patch::new();
        for node in tree.children_named(tree.root(), ns::PACKAGE_RELS, "Relationship") {
            let id = tree.attribute(node, "Id").unwrap_or_default();
            let Some(target) = links.get(id.as_ref()) else {
                patch.delete(tree.span(node));
                continue;
            };
            let role = target.as_ref().and_then(|target| self.roles.get(target));
            let Some(role) = role.filter(|role| **role != Role::Copy) else {
                continue;
            };
            let target = tree.attribute(node, "Target").unwrap_or_default();
            patch.set_attribute(tree, node, "Target", Some(&renamed(&target, extension)));
            if *role == Role::Macro {
                let kind = format!("{}/worksheet", ns::REL);
                patch.set_attribute(tree, node, "Type", Some(&kind));
            }
        }
        patch
    }
}

fn renamed(name: &str, extension: &str) -> String {
    let (stem, _) = name.rsplit_once('.').unwrap_or((name, ""));
    format!("{stem}.{extension}")
}
