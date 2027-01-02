use std::sync::Arc;

use ro_calc::{DefinedName, Environment, SheetId};
use ro_codecs::Limits;
use ro_i18n::{Language, Phrase};
use ro_opc::{Package, PackageTraits};
use ro_sheets::{StructureChange, Workbook};

use crate::read::{self, LoadedFormulas, Opened, SheetPart};
use crate::{XlsxError, blank, structure, write};

/// Открытый файл: исходный пакет и то, что нужно для сравнения при записи.
pub struct XlsxFile {
    pub(crate) package: Package,
    pub(crate) main: String,
    pub(crate) sheets: Vec<SheetPart>,
    pub(crate) formulas: LoadedFormulas,
    pub(crate) names: Vec<DefinedName>,
    /// Сколько форматов описано в исходном файле.
    pub(crate) formats: usize,
    traits: PackageTraits,
    notices: Vec<Phrase>,
}

impl XlsxFile {
    /// Открывает книгу. Формулы не пересчитываются: видны сохранённые значения.
    pub fn open(
        bytes: impl Into<Arc<[u8]>>,
        limits: Limits,
        environment: Environment,
    ) -> Result<(Self, Workbook), XlsxError> {
        Self::open_as(bytes, limits, environment, &[])
    }

    /// Открывает книгу, листы которой по порядку получают заданные номера.
    fn open_as(
        bytes: impl Into<Arc<[u8]>>,
        limits: Limits,
        environment: Environment,
        ids: &[SheetId],
    ) -> Result<(Self, Workbook), XlsxError> {
        let package = Package::open(bytes, limits)?;
        let main = package.main_part()?;
        let kind = package.content_type(&main)?.unwrap_or_default();
        if kind.contains("sheet.binary") {
            return Err(XlsxError::Unsupported(Phrase::new(
                "двоичная книга XLSB",
                "binary XLSB workbooks",
            )));
        }
        if !kind.contains("spreadsheetml") && !kind.contains("ms-excel") {
            return Err(XlsxError::NotWorkbook(kind));
        }
        // Повреждённая связь не мешает открыть книгу: она останется как есть.
        let clean = crate::external::links::detached(&package, &main);
        let package = clean.ok().flatten().unwrap_or(package);
        let Opened {
            mut workbook,
            sheets,
            formulas,
            notices,
        } = read::read(&package, &main, environment, ids)?;
        workbook.refresh_charts();
        let file = Self {
            traits: package.traits()?,
            names: workbook.book.names().to_vec(),
            formats: workbook.formats.len(),
            package,
            main,
            sheets,
            formulas,
            notices,
        };
        Ok((file, workbook))
    }

    pub fn blank(environment: Environment) -> Result<(Self, Workbook), XlsxError> {
        let language: Language = environment.language;
        let package = blank::package(language)?;
        Self::open(package.to_bytes()?, Limits::default(), environment)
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

    /// Данные рисунка по имени из модели.
    pub fn resource(&self, name: &str) -> Option<&[u8]> {
        self.package.part(name).ok()
    }

    /// Записывает книгу и проверяет, что она читается так же.
    pub fn write(&self, workbook: &Workbook) -> Result<Vec<u8>, XlsxError> {
        let changes = workbook.structure();
        let bytes = match structure::is_needed(&self.package, &self.sheets, changes)? {
            false => write::save(self, workbook)?,
            true => write::save(&self.restructured(workbook, changes)?, workbook)?,
        };
        if bytes.as_slice() != self.package.to_bytes()?.as_slice() {
            let (_, actual) = self.reopen(bytes.clone(), workbook)?;
            write::verify(workbook, &actual)?;
        }
        Ok(bytes)
    }

    /// Исходный файл, в котором уже сдвинуты строки и столбцы и переименованы
    /// листы. Дальше он сравнивается с книгой как обычно.
    fn restructured(
        &self,
        workbook: &Workbook,
        changes: &[StructureChange],
    ) -> Result<Self, XlsxError> {
        let (package, sheets) =
            structure::transform(&self.package, &self.main, &self.sheets, changes)?;
        let (mut file, _) = self.reopen(package.to_bytes()?, workbook)?;
        // Снять отбор и вставить строку можно за один шаг. Промежуточный
        // файл хранит прежние hidden, поэтому заново сверяем их с моделью.
        for (old, part) in sheets.iter().zip(&mut file.sheets) {
            part.rewrite_filter = old.filter.is_some() && part.filter.is_none();
        }
        Ok(file)
    }

    fn reopen(&self, bytes: Vec<u8>, workbook: &Workbook) -> Result<(Self, Workbook), XlsxError> {
        let limits = *self.package.limits();
        let ids: Vec<SheetId> = workbook.layouts.iter().map(|layout| layout.id).collect();
        Self::open_as(bytes, limits, workbook.book.environment.clone(), &ids)
    }
}
