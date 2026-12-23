use std::sync::Arc;

use ro_codecs::Limits;
use ro_i18n::Language;
use ro_opc::{Package, PackageTraits};
use ro_slides::Presentation;

use crate::read::{self, Opened};
use crate::{PptxError, blank, write};

/// Открытый файл и презентация в том виде, в каком она была прочитана.
pub struct PptxFile {
    pub(crate) package: Package,
    pub(crate) origin: Presentation,
    pub(crate) parts: Vec<String>,
    traits: PackageTraits,
}

impl PptxFile {
    pub fn open(
        bytes: impl Into<Arc<[u8]>>,
        limits: Limits,
    ) -> Result<(Self, Presentation), PptxError> {
        let package = Package::open(bytes, limits)?;
        let main = package.main_part()?;
        let kind = package.content_type(&main)?.unwrap_or_default();
        if !kind.contains("presentationml") && !kind.contains("ms-powerpoint") {
            return Err(PptxError::NotPresentation(kind));
        }
        let Opened {
            presentation,
            parts,
        } = read::read(&package, &main)?;
        let file = Self {
            traits: package.traits()?,
            origin: presentation.clone(),
            package,
            parts,
        };
        Ok((file, presentation))
    }

    /// Новая презентация с титульным слайдом и слайдом с текстом.
    pub fn blank(language: Language) -> Result<(Self, Presentation), PptxError> {
        let package = blank::package(language, blank::SIZE)?;
        Self::open(package.to_bytes()?, Limits::default())
    }

    /// Исходный пакет без правок.
    pub fn package(&self) -> &Package {
        &self.package
    }

    /// Макросы, подпись и внешние ссылки файла.
    pub fn traits(&self) -> &PackageTraits {
        &self.traits
    }

    /// Данные рисунка по имени ресурса из модели.
    pub fn resource(&self, name: &str) -> Option<&[u8]> {
        self.package.part(name).ok()
    }

    /// Записывает презентацию и проверяет, что она читается так же.
    pub fn write(&self, presentation: &Presentation) -> Result<Vec<u8>, PptxError> {
        let mut saved = write::save(self, presentation)?;
        ro_properties_format::write(&mut saved.package, &presentation.properties)?;
        let main = saved.package.main_part()?;
        ro_vba::to_package(&mut saved.package, &main, presentation.macros.as_deref())?;
        let bytes = saved.package.to_bytes()?;
        // Правка, которая не дошла до файла, — тоже ошибка записи.
        let is_edited = presentation.slides != self.origin.slides
            || presentation.masters != self.origin.masters
            || presentation.layouts != self.origin.layouts
            || presentation.sections != self.origin.sections
            || presentation.macros != self.origin.macros
            || presentation.custom_shows != self.origin.custom_shows
            || presentation.show_options != self.origin.show_options
            || presentation.properties != self.origin.properties;
        if is_edited {
            let (_, actual) = Self::open(bytes.clone(), *self.package.limits())?;
            write::verify((presentation, &self.origin), &actual, &saved.layouts)?;
        }
        Ok(bytes)
    }
}
