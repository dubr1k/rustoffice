use std::sync::Arc;

use ro_codecs::Limits;
use ro_i18n::{Language, Phrase};
use ro_opc::{Package, PackageTraits};
use ro_writer::Document;

use crate::read::{self, Opened};
use crate::source::Source;
use crate::{DocxError, blank, write};

/// Открытый файл: исходный пакет и карта соответствия модели.
pub struct DocxFile {
    package: Package,
    main: String,
    source: Source,
    traits: PackageTraits,
    notices: Vec<Phrase>,
}

impl DocxFile {
    pub fn open(
        bytes: impl Into<Arc<[u8]>>,
        limits: Limits,
    ) -> Result<(Self, Document), DocxError> {
        let package = Package::open(bytes, limits)?;
        let main = package.main_part()?;
        let kind = package.content_type(&main)?.unwrap_or_default();
        if !kind.contains("wordprocessingml") && !kind.contains("ms-word") {
            return Err(DocxError::NotDocument(kind));
        }
        let Opened {
            document,
            source,
            notices,
        } = read::read(&package, &main)?;
        let traits = package.traits()?;
        let file = Self {
            package,
            main,
            source,
            traits,
            notices,
        };
        Ok((file, document))
    }

    /// Новый пустой документ со стилями на выбранном языке проверки.
    pub fn blank(language: Language) -> Result<(Self, Document), DocxError> {
        let package = blank::package(language)?;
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

    /// Что сохраняется, но не показывается.
    pub fn notices(&self) -> &[Phrase] {
        &self.notices
    }

    /// Данные рисунка по имени ресурса из модели.
    pub fn resource(&self, name: &str) -> Option<&[u8]> {
        self.package.part(name).ok()
    }

    /// Записывает документ и проверяет, что он читается так же.
    pub fn write(&self, document: &Document) -> Result<Vec<u8>, DocxError> {
        // Открытый колонтитул возвращается на своё место.
        let whole = document.whole();
        let document = &*whole;
        if document.unpaired_fields() > 0 {
            return Err(DocxError::Unsupported(Phrase::new(
                "поле без начала или конца",
                "a field without its beginning or end",
            )));
        }
        let mut package = self.package.clone();
        let mut sizes = write::sizing::changes(&self.source, document)?;
        write::pictures::replace(&mut package, &self.main, &self.source, document, &mut sizes)?;
        write::charts::change(&mut package, &self.main, &self.source, document, &mut sizes)?;
        write::shapes::change(&mut package, &self.main, &self.source, document, &mut sizes)?;
        // После изменения длин атрибутов смещения участков текста сдвигаются.
        let resized;
        let source = if sizes.is_empty() {
            &self.source
        } else {
            package.patch(&self.main, sizes)?;
            resized = read::read(&package, &self.main)?.source;
            &resized
        };
        let pictures = write::pictures::prepare(&mut package, &self.main, &source.tree, document)?;
        let links = write::links::prepare(&mut package, &self.main, &source.tree, document)?;
        write::numbering::prepare(&mut package, &self.main, document)?;
        write::styles::prepare(&mut package, &self.main, document)?;
        // Сноски сами добавляют стиль своего знака, поэтому идут следом.
        write::notes::prepare(&mut package, &self.main, document)?;
        let comments = crate::comments::write::prepare(&mut package, &self.main, document)?;
        write::settings::prepare(&mut package, &self.main, document)?;
        let sections = crate::section::prepare(&mut package, &self.main, source, document)?;
        let patch = write::changes(source, document, &pictures, &links, &sections)?;
        package.patch(&self.main, patch)?;
        if !comments.threads.is_empty() || !comments.removed.is_empty() {
            let opened = read::read(&package, &self.main)?;
            let name = &self.main;
            crate::comments::marks::place(&mut package, name, &comments, document, &opened)?;
        }
        crate::controls::place(&mut package, &self.main, document, &self.source)?;
        crate::bookmarks::place(&mut package, &self.main, document, &self.source.paragraphs)?;
        crate::sources::prepare(&mut package, &self.main, document)?;
        ro_properties_format::write(&mut package, &document.properties)?;
        ro_vba::to_package(&mut package, &self.main, document.macros.as_deref())?;
        write::leftovers::sweep(&mut package, &self.package)?;
        let bytes = package.to_bytes()?;
        let (_, actual) = Self::open(bytes.clone(), *self.package.limits())?;
        write::verify(document, &actual)?;
        Ok(bytes)
    }
}
