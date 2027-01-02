use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ro_codecs::xml::XmlTree;
use ro_codecs::{CodecError, Limits, Patch};

use crate::content_types::ContentTypes;
use crate::relationships::{self, Relationship};
use crate::{OpcError, ns, read, write};

/// Открытый пакет. Имена частей хранятся без ведущей косой черты.
#[derive(Debug, Clone)]
pub struct Package {
    pub(crate) original: Arc<[u8]>,
    /// Порядок записей исходного архива.
    pub(crate) order: Vec<String>,
    pub(crate) parts: BTreeMap<String, Arc<[u8]>>,
    /// Части, содержимое которых отличается от исходного архива.
    pub(crate) changed: BTreeMap<String, Change>,
    pub(crate) limits: Limits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    Replaced,
    Added,
    Removed,
}

/// Признаки, о которых пользователь должен знать до сохранения.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackageTraits {
    pub has_macros: bool,
    pub has_signature: bool,
    pub has_active_content: bool,
    /// Цели внешних ссылок. Приложение их никогда не открывает само.
    pub external_targets: Vec<String>,
}

const CONTENT_TYPES_PART: &str = "[Content_Types].xml";

impl Package {
    pub fn open(bytes: impl Into<Arc<[u8]>>, limits: Limits) -> Result<Self, OpcError> {
        read::open(bytes.into(), limits)
    }

    /// Архив другого семейства: OpenDocument или iWork. Части и связи OOXML в нём
    /// не ищутся.
    pub fn open_archive(bytes: impl Into<Arc<[u8]>>, limits: Limits) -> Result<Self, OpcError> {
        read::archive(bytes.into(), limits)
    }

    /// Создаёт пакет из готовых частей. Используется генераторами образцов.
    pub fn from_parts(
        parts: impl IntoIterator<Item = (String, Vec<u8>)>,
        limits: Limits,
    ) -> Result<Self, OpcError> {
        let bytes = write::build(parts)?;
        Self::open(bytes, limits)
    }

    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    pub fn part_names(&self) -> impl Iterator<Item = &str> {
        self.parts.keys().map(String::as_str)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.parts.contains_key(name)
    }

    /// Свободное имя новой части вида `ppt/slides/slide7.xml`.
    pub fn free_name(&self, start: &str, extension: &str) -> String {
        let taken = |name: &str| {
            let mut all = self.part_names();
            all.any(|known| known.eq_ignore_ascii_case(name))
        };
        let mut names = (1..).map(|number| format!("{start}{number}.{extension}"));
        names.find(|name| !taken(name)).unwrap_or_default()
    }

    pub fn part(&self, name: &str) -> Result<&[u8], OpcError> {
        self.parts
            .get(name)
            .map(|bytes| bytes.as_ref())
            .ok_or_else(|| OpcError::MissingPart(name.into()))
    }

    pub fn xml(&self, name: &str) -> Result<XmlTree, OpcError> {
        Ok(XmlTree::parse(name, self.part(name)?, &self.limits)?)
    }

    /// Имена частей, изменённых относительно исходного архива.
    pub fn changed_parts(&self) -> impl Iterator<Item = &str> {
        self.changed.keys().map(String::as_str)
    }

    pub fn content_type(&self, name: &str) -> Result<Option<String>, OpcError> {
        Ok(ContentTypes::read(&self.xml(CONTENT_TYPES_PART)?)?.of(name))
    }

    pub fn relationships(&self, source: &str) -> Result<Vec<Relationship>, OpcError> {
        let part = relationships::part_for(source);
        if !self.contains(&part) {
            return Ok(Vec::new());
        }
        let mut all = relationships::read(&self.xml(&part)?, source)?;
        // OPC не различает регистр имён частей.
        for own in all.iter_mut().filter(|own| !own.is_external()) {
            if !self.contains(&own.target) {
                let mut names = self.part_names();
                let known = names.find(|name| name.eq_ignore_ascii_case(&own.target));
                if let Some(known) = known.map(str::to_owned) {
                    own.target = known;
                }
            }
        }
        Ok(all)
    }

    /// Находит внутреннюю цель отношения по окончанию его типа, например `officeDocument`.
    pub fn related(&self, source: &str, kind: &str) -> Result<Option<String>, OpcError> {
        Ok(self
            .relationships(source)?
            .into_iter()
            .find(|relation| relation.is_kind(kind) && !relation.is_external())
            .map(|relation| relation.target))
    }

    /// Главная часть документа.
    pub fn main_part(&self) -> Result<String, OpcError> {
        self.related("", "officeDocument")?
            .filter(|name| self.contains(name))
            .ok_or_else(|| OpcError::MissingPart("officeDocument".into()))
    }

    pub fn traits(&self) -> Result<PackageTraits, OpcError> {
        let mut traits = PackageTraits::default();
        for name in self.parts.keys() {
            let lower = name.to_ascii_lowercase();
            traits.has_macros |=
                lower.ends_with("vbaproject.bin") || lower.contains("/macrosheets/");
            traits.has_signature |= lower.starts_with("_xmlsignatures/");
            traits.has_active_content |=
                lower.contains("/activex/") || lower.contains("/embeddings/");
            if lower.ends_with(".rels") {
                let source = relationships::source_of(name);
                for relation in relationships::read(&self.xml(name)?, &source)? {
                    if relation.is_external() && !traits.external_targets.contains(&relation.target)
                    {
                        traits.external_targets.push(relation.target);
                    }
                }
            }
        }
        Ok(traits)
    }

    pub fn replace(&mut self, name: &str, bytes: impl Into<Arc<[u8]>>) -> Result<(), OpcError> {
        let bytes = bytes.into();
        let slot = self
            .parts
            .get_mut(name)
            .ok_or_else(|| OpcError::MissingPart(name.into()))?;
        if *slot != bytes {
            *slot = bytes;
            self.changed.entry(name.into()).or_insert(Change::Replaced);
        }
        Ok(())
    }

    /// Применяет точечные замены к текстовой части и проверяет, что XML остался корректным.
    pub fn patch(&mut self, name: &str, patch: Patch) -> Result<(), OpcError> {
        if patch.is_empty() {
            return Ok(());
        }
        let source = std::str::from_utf8(self.part(name)?)
            .map_err(|error| CodecError::malformed(name, error))?;
        let updated = patch.apply(source).map_err(|error| OpcError::Patch {
            part: name.into(),
            error,
        })?;
        XmlTree::parse(name, updated.as_bytes(), &self.limits)?;
        self.replace(name, updated.into_bytes())
    }

    /// Добавляет часть и объявляет её тип.
    pub fn add_part(
        &mut self,
        name: &str,
        content_type: &str,
        bytes: impl Into<Arc<[u8]>>,
    ) -> Result<(), OpcError> {
        read::check_name(name)?;
        if self
            .parts
            .keys()
            .any(|known| known.eq_ignore_ascii_case(name))
        {
            return Err(OpcError::DuplicatePart(name.into()));
        }
        let tree = self.xml(CONTENT_TYPES_PART)?;
        let patch = ContentTypes::read(&tree)?.declare(&tree, name, content_type);
        self.patch(CONTENT_TYPES_PART, patch)?;
        self.insert_new(name, bytes.into());
        Ok(())
    }

    /// Меняет объявленный тип существующей части.
    pub fn set_content_type(&mut self, name: &str, content_type: &str) -> Result<(), OpcError> {
        if !self.contains(name) {
            return Err(OpcError::MissingPart(name.into()));
        }
        let tree = self.xml(CONTENT_TYPES_PART)?;
        self.patch(CONTENT_TYPES_PART, ContentTypes::forget(&tree, name))?;
        let tree = self.xml(CONTENT_TYPES_PART)?;
        let patch = ContentTypes::read(&tree)?.declare(&tree, name, content_type);
        self.patch(CONTENT_TYPES_PART, patch)
    }

    /// Добавляет изображение, звук или видео. Тип объявляется для расширения.
    pub fn add_media(
        &mut self,
        name: &str,
        content_type: &str,
        bytes: impl Into<Arc<[u8]>>,
    ) -> Result<(), OpcError> {
        read::check_name(name)?;
        if self.contains(name) {
            return Err(OpcError::DuplicatePart(name.into()));
        }
        let tree = self.xml(CONTENT_TYPES_PART)?;
        let patch = ContentTypes::read(&tree)?.declare_media(&tree, name, content_type);
        self.patch(CONTENT_TYPES_PART, patch)?;
        self.insert_new(name, bytes.into());
        Ok(())
    }

    /// Копирует часть вместе с её отношениями. Цели отношений остаются прежними.
    pub fn duplicate(&mut self, name: &str, copy: &str) -> Result<(), OpcError> {
        let bytes = Arc::clone(
            self.parts
                .get(name)
                .ok_or_else(|| OpcError::MissingPart(name.into()))?,
        );
        let kind = self.content_type(name)?.unwrap_or_default();
        self.add_part(copy, &kind, bytes)?;
        let source = relationships::part_for(name);
        if !self.contains(&source) {
            return Ok(());
        }
        let source = self.xml(&source)?;
        let part = relationships::part_for(copy);
        self.ensure_relationships(copy);
        for known in self.relationships(name)? {
            // Место внутри цели, например `#Лист!A1`, переходит в копию.
            let Some(known) = relationships::written(&source, &known.id, name, copy) else {
                continue;
            };
            let tree = self.xml(&part)?;
            let patch = relationships::insert(
                &tree,
                &known.id,
                &known.kind,
                &known.target,
                known.is_external(),
            );
            self.patch(&part, patch)?;
        }
        Ok(())
    }

    /// Направляет внутреннее отношение на другую часть.
    pub fn retarget(&mut self, source: &str, id: &str, target: &str) -> Result<(), OpcError> {
        let part = relationships::part_for(source);
        let tree = self.xml(&part)?;
        let target = relationships::relative(source, target);
        self.patch(&part, relationships::redirect(&tree, id, &target))
    }

    /// Убирает отношение источника по идентификатору. Сама часть остаётся.
    pub fn remove_relationship(&mut self, source: &str, id: &str) -> Result<(), OpcError> {
        let part = relationships::part_for(source);
        let tree = self.xml(&part)?;
        self.patch(&part, relationships::drop_id(&tree, id))
    }

    /// Части, до которых можно дойти по отношениям от корня пакета.
    pub fn reachable(&self) -> Result<BTreeSet<String>, OpcError> {
        let mut found = BTreeSet::new();
        let mut waiting = vec![String::new()];
        while let Some(source) = waiting.pop() {
            for known in self.relationships(&source)? {
                if !known.is_external()
                    && self.contains(&known.target)
                    && found.insert(known.target.clone())
                {
                    waiting.push(known.target);
                }
            }
        }
        Ok(found)
    }

    /// Удаляет части, на которые больше никто не ссылается. `before` — части,
    /// доступные до правки: прочие в файле были лишними и раньше, их не трогаем.
    pub fn sweep(&mut self, before: &BTreeSet<String>) -> Result<(), OpcError> {
        let now = self.reachable()?;
        let gone: Vec<String> = before
            .iter()
            .filter(|name| !now.contains(*name) && self.contains(name))
            .cloned()
            .collect();
        for name in gone {
            let types = self.xml(CONTENT_TYPES_PART)?;
            self.patch(CONTENT_TYPES_PART, ContentTypes::forget(&types, &name))?;
            self.discard(&relationships::part_for(&name));
            self.discard(&name);
        }
        Ok(())
    }

    /// Убирает запись архива, который не устроен как OOXML: объявлений типов и
    /// отношений в нём нет.
    pub fn remove_entry(&mut self, name: &str) {
        self.discard(name);
    }

    fn discard(&mut self, name: &str) {
        if self.parts.remove(name).is_none() {
            return;
        }
        match self.changed.get(name) {
            Some(Change::Added) => {
                self.changed.remove(name);
            }
            _ => {
                self.changed.insert(name.into(), Change::Removed);
            }
        }
    }

    fn insert_new(&mut self, name: &str, bytes: Arc<[u8]>) {
        self.parts.insert(name.into(), bytes);
        let change = if self.order.iter().any(|known| known == name) {
            Change::Replaced
        } else {
            Change::Added
        };
        self.changed.insert(name.into(), change);
    }

    /// Удаляет часть, её объявление типа и указывающие на неё отношения источника.
    pub fn remove_part(&mut self, source: &str, name: &str) -> Result<(), OpcError> {
        self.part(name)?;
        let types = self.xml(CONTENT_TYPES_PART)?;
        self.patch(CONTENT_TYPES_PART, ContentTypes::forget(&types, name))?;
        let rels = relationships::part_for(source);
        if self.contains(&rels) {
            let tree = self.xml(&rels)?;
            self.patch(&rels, relationships::forget(&tree, source, name))?;
        }
        self.discard(name);
        Ok(())
    }

    /// Добавляет внутреннее отношение и возвращает его идентификатор.
    pub fn add_relationship(
        &mut self,
        source: &str,
        kind: &str,
        target: &str,
    ) -> Result<String, OpcError> {
        let part = relationships::part_for(source);
        let target = relationships::relative(source, target);
        self.ensure_relationships(source);
        let tree = self.xml(&part)?;
        let (id, patch) = relationships::add(&tree, kind, &target);
        self.patch(&part, patch)?;
        Ok(id)
    }

    /// Добавляет ссылку наружу. Приложение по ней само не переходит.
    pub fn add_external(
        &mut self,
        source: &str,
        kind: &str,
        target: &str,
    ) -> Result<String, OpcError> {
        self.ensure_relationships(source);
        let part = relationships::part_for(source);
        let id = relationships::free_id(&self.xml(&part)?);
        self.restore_relationship(source, &id, kind, target, true)?;
        Ok(id)
    }

    /// Повторяет отношение с известным идентификатором у копии части.
    pub fn restore_relationship(
        &mut self,
        source: &str,
        id: &str,
        kind: &str,
        target: &str,
        is_external: bool,
    ) -> Result<(), OpcError> {
        self.ensure_relationships(source);
        let part = relationships::part_for(source);
        let target = match is_external {
            true => target.to_owned(),
            false => relationships::relative(source, target),
        };
        let tree = self.xml(&part)?;
        let patch = relationships::insert(&tree, id, kind, &target, is_external);
        self.patch(&part, patch)
    }

    /// Повторяет отношение `id` части `from` пакета `source` у части `to` под
    /// тем же номером. Цель остаётся такой, как записана: в ней бывает место
    /// внутри части, а самой части может и не быть.
    pub fn repeat_relationship(
        &mut self,
        source: &Self,
        from: &str,
        id: &str,
        to: &str,
    ) -> Result<(), OpcError> {
        if let Some(known) = source.written(from, id, to)? {
            self.append_written(to, id, &known)?;
        }
        Ok(())
    }

    /// То же под свободным номером. Одинаковое отношение используется повторно.
    /// `None` — у части `from` такого номера нет.
    pub fn carry_relationship(
        &mut self,
        source: &Self,
        from: &str,
        id: &str,
        to: &str,
    ) -> Result<Option<String>, OpcError> {
        let Some(known) = source.written(from, id, to)? else {
            return Ok(None);
        };
        self.ensure_relationships(to);
        let tree = self.xml(&relationships::part_for(to))?;
        if let Some(id) = relationships::find_written(&tree, &known) {
            return Ok(Some(id));
        }
        let id = relationships::free_id(&tree);
        self.append_written(to, &id, &known)?;
        Ok(Some(id))
    }

    fn written(&self, from: &str, id: &str, to: &str) -> Result<Option<Relationship>, OpcError> {
        let part = relationships::part_for(from);
        if !self.contains(&part) {
            return Ok(None);
        }
        Ok(relationships::written(&self.xml(&part)?, id, from, to))
    }

    fn append_written(&mut self, to: &str, id: &str, known: &Relationship) -> Result<(), OpcError> {
        self.ensure_relationships(to);
        let part = relationships::part_for(to);
        let tree = self.xml(&part)?;
        let is_external = known.is_external();
        let patch = relationships::insert(&tree, id, &known.kind, &known.target, is_external);
        self.patch(&part, patch)
    }

    fn ensure_relationships(&mut self, source: &str) {
        let part = relationships::part_for(source);
        if self.contains(&part) {
            return;
        }
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"{}\"/>",
            ns::PACKAGE_RELS
        );
        self.insert_new(&part, Arc::from(body.into_bytes()));
    }

    /// Собирает архив. Без правок возвращает исходные байты.
    pub fn to_bytes(&self) -> Result<Vec<u8>, OpcError> {
        write::save(self)
    }
}
