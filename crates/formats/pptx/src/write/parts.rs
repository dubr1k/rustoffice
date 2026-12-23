//! Части пакета: изображения, отношения и копии диаграмм.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ro_codecs::Patch;
use ro_codecs::xml::{Attribute, XmlTree};
use ro_drawing::diagram::{self, Ids};
use ro_opc::{Package, ns};
use ro_slides::figures::Diagram;
use ro_slides::{Frame, Media};

use crate::PptxError;

/// Частей в одной копии. Дальше копия пользуется частями оригинала.
const LIMIT: usize = 200;
const KIND: &str = "application/vnd.openxmlformats-officedocument";

/// Пакет, в который переносятся правки.
pub(super) struct Parts<'a> {
    pub package: Package,
    /// Файл до правки. Копии берутся из него: слайд, с которого копируют, к
    /// этому времени может быть уже изменён.
    pub origin: &'a Package,
    /// Части, доступные до правки.
    before: BTreeSet<String>,
    media: &'a BTreeMap<String, Media>,
    /// Куда записан добавленный файл.
    placed: HashMap<String, String>,
}

/// Уже скопированные части одной копии. Без них часть, на которую ссылаются
/// много раз, копировалась бы столько же.
type Copied = HashMap<String, String>;

pub(super) fn content_type(extension: &str) -> &'static str {
    match extension {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "emf" => "image/x-emf",
        "wmf" => "image/x-wmf",
        "mp4" => "video/mp4",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "wma" => "audio/x-ms-wma",
        "m4v" => "video/x-m4v",
        "mov" => "video/quicktime",
        "avi" => "video/x-msvideo",
        "wmv" => "video/x-ms-wmv",
        "webm" => "video/webm",
        _ => "application/octet-stream",
    }
}

pub(super) fn relation(kind: &str) -> String {
    match kind.starts_with("http") {
        true => kind.to_owned(),
        false => format!("{}/{kind}", ns::REL),
    }
}

impl<'a> Parts<'a> {
    pub fn new(origin: &'a Package, media: &'a BTreeMap<String, Media>) -> Result<Self, PptxError> {
        Ok(Self {
            before: origin.reachable()?,
            package: origin.clone(),
            origin,
            media,
            placed: HashMap::new(),
        })
    }

    pub fn finish(mut self) -> Result<Package, PptxError> {
        self.package.sweep(&self.before)?;
        Ok(self.package)
    }

    /// Свободное имя вида `ppt/slides/slide7.xml`.
    pub fn free(&self, start: &str, extension: &str) -> String {
        self.package.free_name(start, extension)
    }

    pub fn add(&mut self, start: &str, kind: &str, body: String) -> Result<String, PptxError> {
        let name = self.free(start, "xml");
        let kind = format!("{KIND}.{kind}+xml");
        self.package.add_part(&name, &kind, body.into_bytes())?;
        Ok(name)
    }

    /// Каждая вставка получает отдельную редактируемую диаграмму и книгу.
    pub fn chart(&mut self, source: &ro_slides::ChartSource) -> Result<String, PptxError> {
        Ok(ro_drawing::chart::store(&mut self.package, "ppt", source)?)
    }

    /// Части новой схемы SmartArt.
    pub fn diagram(&mut self, owner: &str, own: &Diagram, frame: Frame) -> Result<Ids, PptxError> {
        let size = (frame.width, frame.height);
        let ids = diagram::create(&mut self.package, (owner, "ppt"), own, size)?;
        ids.ok_or(PptxError::MissingMedia)
    }

    /// Правленая схема получает свои части. Ненужные уберёт общая чистка.
    pub fn change_diagram(
        &mut self,
        owner: &str,
        ids: &Ids,
        own: &Diagram,
        [before, after]: [Frame; 2],
    ) -> Result<Ids, PptxError> {
        let sizes = [before, after].map(|frame| Some((frame.width, frame.height)));
        let next = diagram::change(&mut self.package, (owner, "ppt"), ids, own, sizes)?;
        next.ok_or(PptxError::MissingMedia)
    }

    /// Убирает отношения схемы, которую больше не показывает ни один объект.
    pub fn forget_diagram(&mut self, owner: &str, ids: &Ids, next: &Ids) -> Result<(), PptxError> {
        for id in diagram::outdated(&self.package, owner, ids, Some(next))? {
            self.package.remove_relationship(owner, &id)?;
        }
        Ok(())
    }

    /// Часть с изображением: из файла или только что добавленная.
    pub fn picture(&mut self, resource: &str) -> Result<Option<String>, PptxError> {
        if self.package.contains(resource) {
            return Ok(Some(resource.to_owned()));
        }
        if let Some(known) = self.placed.get(resource) {
            return Ok(Some(known.clone()));
        }
        let Some(media) = self.media.get(resource) else {
            return Ok(None);
        };
        let extension = media.extension;
        let start = match content_type(extension).starts_with("image/") {
            true => "ppt/media/image",
            false => "ppt/media/media",
        };
        let name = self.free(start, extension);
        self.package
            .add_media(&name, content_type(extension), media.bytes.clone())?;
        self.placed.insert(resource.to_owned(), name.clone());
        Ok(Some(name))
    }

    /// Отношение части к цели. Уже известное используется повторно.
    pub fn relate(&mut self, source: &str, kind: &str, target: &str) -> Result<String, PptxError> {
        let known = self.package.relationships(source)?;
        let known = known
            .into_iter()
            .find(|known| !known.is_external() && known.is_kind(kind) && known.target == target);
        match known {
            Some(known) => Ok(known.id),
            None => {
                let kind = relation(kind);
                Ok(self.package.add_relationship(source, &kind, target)?)
            }
        }
    }

    /// Убирает отношение, которым больше не пользуются.
    pub fn forget(&mut self, source: &str, id: &str) -> Result<(), PptxError> {
        let known = self.package.relationships(source)?;
        if known.iter().any(|known| known.id == id) {
            self.package.remove_relationship(source, id)?;
        }
        Ok(())
    }

    /// Отношение части к адресу вне презентации.
    pub fn relate_external(
        &mut self,
        source: &str,
        kind: &str,
        target: &str,
    ) -> Result<String, PptxError> {
        let mut known = self.package.relationships(source)?.into_iter();
        let known = known
            .find(|known| known.is_external() && known.is_kind(kind) && known.target == target);
        match known {
            Some(known) => Ok(known.id),
            None => Ok(self.package.add_external(source, &relation(kind), target)?),
        }
    }

    /// Переносит отношение на другую часть. Диаграмма при этом копируется со
    /// всем, на что ссылается: правка одной не должна менять другую.
    pub fn adopt(&mut self, from: &str, id: &str, to: &str) -> Result<Option<String>, PptxError> {
        let origin = self.origin;
        let known = origin.relationships(from)?;
        let Some(known) = known.into_iter().find(|known| known.id == id) else {
            return Ok(None);
        };
        let is_kept =
            known.is_external() || is_shared(&known.kind) || !origin.contains(&known.target);
        if is_kept {
            return Ok(self.package.carry_relationship(origin, from, id, to)?);
        }
        let copy = self.copy(&known.target, &mut Copied::new(), &[])?;
        if known.is_kind("diagramData") {
            self.adopt_drawing(from, &copy, to)?;
        }
        let id = self.package.add_relationship(to, &known.kind, &copy)?;
        Ok(Some(id))
    }

    /// Копия слайда с теми же идентификаторами отношений. Заметки и примечания
    /// переносятся отдельно.
    pub fn copy_slide(&mut self, part: &str) -> Result<String, PptxError> {
        self.copy(part, &mut Copied::new(), &["notesSlide", "comments"])
    }

    /// Копия заметок. С новым слайдом её связывает вызывающий.
    pub fn copy_notes(&mut self, part: &str) -> Result<String, PptxError> {
        self.copy(part, &mut Copied::new(), &["slide"])
    }

    /// Готовый рисунок SmartArt. Данные ссылаются на него номером отношения
    /// слайда, поэтому номер в копии меняется вместе с отношением.
    fn adopt_drawing(&mut self, from: &str, data: &str, to: &str) -> Result<(), PptxError> {
        let Ok(tree) = self.package.xml(data) else {
            return Ok(());
        };
        let Some(attribute) = drawing_id(&tree) else {
            return Ok(());
        };
        let Some(id) = self.adopt(from, &attribute.value, to)? else {
            return Ok(());
        };
        let mut patch = Patch::new();
        patch.replace(attribute.value_range, id);
        self.package.patch(data, patch)?;
        Ok(())
    }

    /// Копия части вместе с её собственными частями. Имена отношений в копии
    /// остаются прежними, поэтому XML не меняется.
    fn copy(
        &mut self,
        part: &str,
        copied: &mut Copied,
        skipped: &[&str],
    ) -> Result<String, PptxError> {
        if let Some(known) = copied.get(part) {
            return Ok(known.clone());
        }
        let (stem, extension) = part.rsplit_once('.').unwrap_or((part, "bin"));
        let start = stem.trim_end_matches(|c: char| c.is_ascii_digit());
        let name = self.free(start, extension);
        let origin = self.origin;
        let bytes = origin.part(part)?.to_vec();
        let kind = origin.content_type(part)?.unwrap_or_default();
        self.package.add_part(&name, &kind, bytes)?;
        copied.insert(part.to_owned(), name.clone());
        for known in origin.relationships(part)? {
            if skipped.iter().any(|kind| known.is_kind(kind)) {
                continue;
            }
            let is_kept = known.is_external()
                || is_shared(&known.kind)
                || !origin.contains(&known.target)
                || copied.len() >= LIMIT;
            if is_kept {
                self.package
                    .repeat_relationship(origin, part, &known.id, &name)?;
                continue;
            }
            let target = self.copy(&known.target, copied, &[])?;
            self.package
                .restore_relationship(&name, &known.id, &known.kind, &target, false)?;
        }
        Ok(name)
    }
}

/// Номер отношения слайда, под которым лежит готовый рисунок SmartArt.
pub(super) fn drawing_id(data: &XmlTree) -> Option<Attribute<'_>> {
    let mut nodes = data.descendants(data.root());
    let node = nodes.find(|node| data.local_name(*node) == "dataModelExt")?;
    let mut known = data.attributes(node).into_iter();
    known.find(|own| own.local == "relId" && !own.value.is_empty())
}

/// Части, которыми слайды пользуются вместе.
fn is_shared(kind: &str) -> bool {
    let kind = kind.rsplit('/').next().unwrap_or(kind);
    matches!(
        kind,
        "image"
            | "slide"
            | "slideLayout"
            | "slideMaster"
            | "theme"
            | "hyperlink"
            | "audio"
            | "video"
            | "media"
            | "font"
            | "notesMaster"
    )
}
