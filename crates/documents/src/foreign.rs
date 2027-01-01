//! Файлы других форматов. Они читаются в документ редактора и дальше живут как
//! новый файл Office: исходник не меняется, сохранение спрашивает место.

use std::sync::Arc;

use ro_calc::Environment;
use ro_delimited::Dialect;
use ro_docx::DocxFile;
use ro_i18n::{Language, Phrase, tr};
use ro_ledger::Ledger;
use ro_manuscript::Manuscript;
use ro_odf::OdfFile;
use ro_opc::Package;
use ro_pptx::PptxFile;
use ro_slides::Presentation;
use ro_xlsx::XlsxFile;

use crate::document::Opened;
use crate::{DocumentError, DocumentKind, OpenDocument, OpenOptions, flavor, iwork};

/// Формат, который программа читает, но не хранит как свой.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Foreign {
    Csv,
    Tsv,
    Rtf,
    Html,
    Odt,
    Ods,
    Odp,
    /// Документ Word 97–2003.
    Doc,
    /// Презентация PowerPoint 97–2003.
    Ppt,
    /// Книга Excel 97–2003.
    Xls,
    /// Книга Excel в двоичном виде.
    Xlsb,
    /// Надстройка Excel: книга с макросами. Они не запускаются.
    Xlam,
    Pages,
    Numbers,
    Keynote,
    /// Документ OOXML в варианте ISO Strict. Виден по содержимому.
    Strict(DocumentKind),
}

/// Откуда взялся документ.
#[derive(Debug, Clone, PartialEq)]
pub struct Origin {
    pub format: Foreign,
    /// Как прочитана таблица в тексте.
    pub dialect: Option<Dialect>,
    /// Что из файла не перенесено.
    pub notices: Vec<Phrase>,
    /// Исходный файл, если правки записываются в его копию.
    pub(crate) source: Option<Arc<[u8]>>,
    /// Признаки исходника до преобразования в рабочий OOXML.
    pub(crate) original: crate::Traits,
}

impl Foreign {
    /// Форматы со своими расширениями.
    pub const ALL: [Self; 15] = [
        Self::Csv,
        Self::Tsv,
        Self::Rtf,
        Self::Html,
        Self::Odt,
        Self::Ods,
        Self::Odp,
        Self::Doc,
        Self::Ppt,
        Self::Xls,
        Self::Xlsb,
        Self::Xlam,
        Self::Pages,
        Self::Numbers,
        Self::Keynote,
    ];

    pub fn kind(self) -> DocumentKind {
        match self {
            Self::Csv
            | Self::Tsv
            | Self::Ods
            | Self::Xls
            | Self::Xlsb
            | Self::Xlam
            | Self::Numbers => DocumentKind::Sheets,
            Self::Rtf | Self::Html | Self::Odt | Self::Doc | Self::Pages => DocumentKind::Writer,
            Self::Odp | Self::Ppt | Self::Keynote => DocumentKind::Slides,
            Self::Strict(kind) => kind,
        }
    }

    pub fn name(self) -> Phrase {
        match self {
            Self::Csv => Phrase::new("Таблица CSV", "CSV table"),
            Self::Tsv => Phrase::new("Таблица TSV", "TSV table"),
            Self::Rtf => Phrase::new("Документ RTF", "RTF document"),
            Self::Html => Phrase::new("Веб-страница", "Web page"),
            Self::Odt => Phrase::new("Текст OpenDocument", "OpenDocument text"),
            Self::Ods => Phrase::new("Таблица OpenDocument", "OpenDocument spreadsheet"),
            Self::Odp => Phrase::new("Презентация OpenDocument", "OpenDocument presentation"),
            Self::Doc => Phrase::new("Документ Word 97–2003", "Word 97–2003 document"),
            Self::Ppt => Phrase::new(
                "Презентация PowerPoint 97–2003",
                "PowerPoint 97–2003 presentation",
            ),
            Self::Xls => Phrase::new("Книга Excel 97–2003", "Excel 97–2003 workbook"),
            Self::Xlsb => Phrase::new("Двоичная книга Excel", "Excel binary workbook"),
            Self::Xlam => Phrase::new("Надстройка Excel", "Excel add-in"),
            Self::Pages => Phrase::new("Документ Pages", "Pages document"),
            Self::Numbers => Phrase::new("Таблица Numbers", "Numbers spreadsheet"),
            Self::Keynote => Phrase::new("Презентация Keynote", "Keynote presentation"),
            Self::Strict(_) => Phrase::new("Файл Office ISO Strict", "Office ISO Strict file"),
        }
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Csv => &["csv"],
            Self::Tsv => &["tsv", "tab"],
            Self::Rtf => &["rtf"],
            Self::Html => &["html", "htm", "xhtml"],
            Self::Odt => &["odt", "ott", "fodt"],
            Self::Ods => &["ods", "ots", "fods"],
            Self::Odp => &["odp", "otp", "fodp"],
            Self::Doc => &["doc", "dot"],
            Self::Ppt => &["ppt", "pps", "pot"],
            Self::Xls => &["xls", "xlt", "xla"],
            Self::Xlsb => &["xlsb"],
            Self::Xlam => &["xlam"],
            Self::Pages => &["pages", "template"],
            Self::Numbers => &["numbers", "nmbtemplate"],
            Self::Keynote => &["key", "kth"],
            Self::Strict(_) => &[],
        }
    }

    /// Формат файла. RTF и OpenDocument видны по содержимому, а RTF часто лежит
    /// под чужим расширением `.doc`. Остальные от текста не отличить.
    pub(crate) fn of(bytes: &[u8], extension: &str) -> Option<Self> {
        if ro_rtf::is_rtf(bytes) {
            return Some(Self::Rtf);
        }
        if let Some(family) = ro_odf::Family::sniff(bytes) {
            return Some(match family {
                ro_odf::Family::Text => Self::Odt,
                ro_odf::Family::Table => Self::Ods,
                ro_odf::Family::Slides => Self::Odp,
            });
        }
        let is_plain = |format: &Self| matches!(format, Self::Csv | Self::Tsv | Self::Html);
        Self::of_extension(extension).filter(is_plain)
    }

    /// Формат по расширению файла.
    pub fn of_extension(extension: &str) -> Option<Self> {
        let is_known = |format: &Self| {
            let mut own = format.extensions().iter();
            own.any(|own| own.eq_ignore_ascii_case(extension))
        };
        Self::ALL.into_iter().find(is_known)
    }
}

impl Origin {
    fn new(format: Foreign, notices: Vec<Phrase>) -> Self {
        Self {
            format,
            dialect: None,
            notices,
            source: None,
            original: crate::Traits::default(),
        }
    }

    /// Одной строкой: что это за файл и что с ним сделано.
    pub fn describe(&self, language: Language) -> String {
        let name = self.format.name().get(language);
        let mut text = tr!(
            language,
            "{name}: содержимое прочитано в новый документ, исходный файл не меняется.",
            "{name}: the content is read into a new document, the source file is not changed."
        );
        if let Some(dialect) = &self.dialect {
            let charset = dialect.charset.name();
            let delimiter = delimiter_name(dialect.delimiter, language);
            text.push_str(&tr!(
                language,
                " Кодировка {charset}, разделитель — {delimiter}.",
                " Encoding {charset}, delimiter: {delimiter}."
            ));
            if dialect.has_damage {
                text.push_str(language.pick(
                    " Часть знаков не подошла к кодировке и заменена на «�».",
                    " Some characters did not fit the encoding and were replaced with “�”.",
                ));
            }
        }
        text
    }
}

/// Название разделителя для людей.
pub fn delimiter_name(delimiter: char, language: Language) -> String {
    match delimiter {
        '\t' => language.pick("табуляция", "tab").to_owned(),
        ';' => language.pick("точка с запятой", "semicolon").to_owned(),
        ',' => language.pick("запятая", "comma").to_owned(),
        '|' => language
            .pick("вертикальная черта", "vertical bar")
            .to_owned(),
        ' ' => language.pick("пробел", "space").to_owned(),
        other => format!("«{other}»"),
    }
}

/// Читает файл другого формата.
pub(crate) fn read(
    format: Foreign,
    bytes: &[u8],
    options: &OpenOptions,
) -> Result<OpenDocument, DocumentError> {
    if bytes.len() as u64 > options.limits.max_file_bytes {
        return Err(DocumentError::too_large(options.limits.max_file_bytes));
    }
    match format {
        Foreign::Csv | Foreign::Tsv => table(format, bytes, options),
        Foreign::Rtf => {
            let read = ro_rtf::read(bytes).map_err(|error| DocumentError::of(&error))?;
            text(format, read, None, options)
        }
        Foreign::Html => text(format, ro_html::read_page(bytes), None, options),
        Foreign::Odt | Foreign::Ods | Foreign::Odp => {
            let failed = |error: ro_odf::OdfError| DocumentError::of(&error);
            let file = OdfFile::open(bytes, options.limits).map_err(failed)?;
            let mut document = match file.family {
                ro_odf::Family::Text => {
                    text(format, ro_odt::read(&file).map_err(failed)?, None, options)
                }
                ro_odf::Family::Table => {
                    workbook(format, ro_ods::read(&file).map_err(failed)?, None, options)
                }
                ro_odf::Family::Slides => {
                    slides(format, ro_odp::read(&file).map_err(failed)?, None, options)
                }
            }?;
            document.remember_source_traits(crate::Traits {
                has_macros: file.has_macros(),
                is_signed: file.has_signature(),
                ..Default::default()
            });
            Ok(document)
        }
        Foreign::Pages | Foreign::Numbers | Foreign::Keynote => iwork::read(bytes, options),
        // Старый файл узнаётся по содержимому составного файла.
        Foreign::Doc | Foreign::Ppt | Foreign::Xls => OpenDocument::open(bytes, options),
        Foreign::Xlsb => {
            let package = Package::open(bytes, options.limits)?;
            let read = ro_xlsb::to_xlsx(&package).map_err(|error| DocumentError::of(&error))?;
            converted(format, read, options)
        }
        Foreign::Xlam => {
            let mut package = Package::open(bytes, options.limits)?;
            let main = package.main_part()?;
            package.set_content_type(&main, flavor::BOOK_WITH_MACROS)?;
            converted(format, (package.to_bytes()?, Vec::new()), options)
        }
        // Редакторы знают один вариант OOXML, поэтому строгий переводится в
        // обычный.
        Foreign::Strict(_) => {
            let package = Package::open(bytes, options.limits)?;
            converted(format, (ro_strict::relaxed(&package)?, Vec::new()), options)
        }
    }
}

/// Проект VBA прежнего файла. В модель его кладут отдельно, уже после
/// перевода, и с нею он попадает в новый файл.
pub(crate) type Macros = Option<Arc<ro_macros::Project>>;

/// Повреждённый проект в новом файле приняли бы за порчу всего документа.
fn whole(macros: Macros, notices: &mut Vec<Phrase>) -> Macros {
    let macros = macros?;
    if macros.is_damaged || macros.modules.iter().any(|own| own.is_damaged) {
        notices.push(Phrase::new(
            "Проект VBA повреждён и не перенесён",
            "The VBA project is damaged and was not carried over",
        ));
        return None;
    }
    Some(macros)
}

/// Книга проходит через файл XLSX и дальше открывается как обычная.
pub(crate) fn workbook(
    format: Foreign,
    (ledger, mut notices): (Ledger, Vec<Phrase>),
    macros: Macros,
    options: &OpenOptions,
) -> Result<OpenDocument, DocumentError> {
    let environment = options.environment.clone();
    let (file, mut workbook) = ro_ledger::open(&ledger, &options.limits, environment)?;
    workbook.macros = whole(macros, &mut notices);
    let origin = Origin::new(format, notices);
    let opened = Opened::boxed((file, workbook)).with_origin(origin);
    Ok(OpenDocument::Sheets(opened))
}

/// Презентация проходит через новый файл PPTX.
pub(crate) fn slides(
    format: Foreign,
    (deck, mut notices): (Presentation, Vec<Phrase>),
    macros: Macros,
    options: &OpenOptions,
) -> Result<OpenDocument, DocumentError> {
    let language = options.environment.language;
    let (file, mut deck) = PptxFile::compose(deck, language, options.limits)?;
    deck.macros = whole(macros, &mut notices);
    let origin = Origin::new(format, notices);
    let opened = Opened::boxed((file, deck)).with_origin(origin);
    Ok(OpenDocument::Slides(opened))
}

/// Текстовый документ проходит через файл DOCX, поэтому открывается тем же
/// путём, что и обычный.
pub(crate) fn text(
    format: Foreign,
    (manuscript, mut notices): (Manuscript, Vec<Phrase>),
    macros: Macros,
    options: &OpenOptions,
) -> Result<OpenDocument, DocumentError> {
    let bytes = ro_manuscript_docx::write(&manuscript, &options.limits)?;
    let (file, mut document) = DocxFile::open(bytes, options.limits)?;
    document.macros = whole(macros, &mut notices);
    let origin = Origin::new(format, notices);
    let opened = Opened::boxed((file, document)).with_origin(origin);
    Ok(OpenDocument::Writer(opened))
}

/// Файл, который уже переведён в обычный документ.
pub(crate) fn converted(
    format: Foreign,
    (bytes, notices): (Vec<u8>, Vec<Phrase>),
    options: &OpenOptions,
) -> Result<OpenDocument, DocumentError> {
    let mut document = OpenDocument::open(bytes, options)?;
    document.set_origin(Origin::new(format, notices));
    Ok(document)
}

fn table(
    format: Foreign,
    bytes: &[u8],
    options: &OpenOptions,
) -> Result<OpenDocument, DocumentError> {
    let environment: Environment = options.environment.clone();
    let language = environment.language;
    let (file, mut workbook) = XlsxFile::blank(environment)?;
    let mut reading = options.table;
    if format == Foreign::Tsv {
        reading.delimiter = reading.delimiter.or(Some('\t'));
    }
    let dialect = ro_delimited::fill(&mut workbook, bytes, reading, language)
        .map_err(|error| DocumentError::of(&error))?;
    let origin = Origin {
        dialect: Some(dialect),
        ..Origin::new(format, Vec::new())
    };
    let opened = Opened::boxed((file, workbook)).with_origin(origin);
    Ok(OpenDocument::Sheets(opened))
}
