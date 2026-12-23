//! Документы Writer, Sheets и Slides в форматах других программ.

use std::sync::Arc;

use ro_calc::{Environment, TextPlatform};
use ro_codecs::Limits;
use ro_i18n::{Language, Phrase};
use ro_macros::Project;
use ro_manuscript::RevisionKind;
use ro_opc::Package;
use ro_pptx::PptxFile;
use ro_writer::ReviewView;

use crate::{ExportError, Exported, Format, Order, Outcome, Source};

/// Проект VBA, который можно перенести. Об остальных говорит замечание.
fn macros<'a>(
    source: &'a Source,
    is_kept: bool,
    notes: &mut Vec<Phrase>,
) -> Option<&'a Arc<Project>> {
    let project = source.document.macros()?;
    let is_damaged = project.is_damaged || project.modules.iter().any(|own| own.is_damaged);
    if is_kept && !is_damaged {
        return Some(project);
    }
    notes.push(match is_kept {
        true => Phrase::new(
            "Проект VBA повреждён и не перенесён",
            "The VBA project is damaged and was not carried over",
        ),
        false => Phrase::new(
            "Макросы не перенесены: в этом формате им нет места",
            "Macros were not carried over, this format has no place for them",
        ),
    });
    None
}

/// Переносит то, что записалось бы в DOCX: так экспорт видит все правки и
/// оформление, которого нет в модели окна.
pub(crate) fn text(source: &Source, order: &Order) -> Result<Outcome, ExportError> {
    let bytes = source.document.write()?;
    let package = Package::open(bytes, Limits::default()).map_err(ExportError::Package)?;
    let (mut manuscript, mut notes) =
        ro_manuscript_docx::read(&package).map_err(ExportError::Package)?;
    // На странице у формул своя разметка, в остальных форматах — запись LaTeX.
    if order.format != Format::Html && manuscript.flatten_equations() {
        notes.push(Phrase::new(
            "Уравнения записаны строкой в нотации LaTeX",
            "Equations were written as text in LaTeX notation",
        ));
    }
    let (bytes, more): (Vec<u8>, Vec<Phrase>) = match order.format {
        // Документы для правки: исправления рецензентов в них остаются.
        Format::Rtf => ro_rtf::write(&manuscript).map_err(ExportError::Rtf)?,
        Format::Odt => {
            ro_odt::write(&manuscript, &Limits::default()).map_err(ExportError::OpenDocument)?
        }
        Format::Doc => {
            let macros = macros(source, true, &mut notes);
            ro_doc::write(&manuscript, macros, &Limits::default()).map_err(ExportError::Doc)?
        }
        _ => {
            match order.review {
                ReviewView::Markup => {}
                ReviewView::Final => manuscript.keep(RevisionKind::Inserted),
                ReviewView::Original => manuscript.keep(RevisionKind::Deleted),
            }
            let (page, more) = ro_html::page(&manuscript, &source.title, order.language)
                .map_err(ExportError::Page)?;
            (page.into_bytes(), more)
        }
    };
    if order.format != Format::Doc {
        macros(source, false, &mut notes);
    }
    notes.extend(more);
    Ok(Outcome {
        files: vec![Exported { page: None, bytes }],
        notes,
        ..Outcome::default()
    })
}

/// Книга в OpenDocument или в одном из двоичных видов. Источник — то, что записалось бы в XLSX.
pub(crate) fn workbook(
    source: &Source,
    format: Format,
    environment: Environment,
) -> Result<Outcome, ExportError> {
    let limits = Limits::default();
    let bytes = source.document.write()?;
    let mut lost = Vec::new();
    let macros = macros(source, format != Format::Ods, &mut lost);
    let (bytes, mut notes) = if format == Format::Xlsb {
        let package = Package::open(bytes, limits).map_err(ExportError::Package)?;
        ro_xlsb::from_xlsx(&package, &environment).map_err(ExportError::Binary)?
    } else {
        let addin_language = match environment.platform {
            TextPlatform::Mac => environment.language,
            TextPlatform::Windows => Language::English,
        };
        let ledger = ro_ledger::read(bytes, &limits, environment).map_err(ExportError::Workbook)?;
        match format {
            Format::Xls => {
                ro_xls::write(&ledger, macros, addin_language, &limits).map_err(ExportError::Xls)?
            }
            _ => ro_ods::write(&ledger, &limits).map_err(ExportError::OpenDocument)?,
        }
    };
    notes.extend(lost);
    Ok(Outcome {
        files: vec![Exported { page: None, bytes }],
        notes,
        ..Outcome::default()
    })
}

/// Презентация в OpenDocument или PowerPoint 97–2003. Источник — то, что записалось бы в PPTX.
pub(crate) fn slides(source: &Source, format: Format) -> Result<Outcome, ExportError> {
    let limits = Limits::default();
    let bytes = source.document.write()?;
    let (file, mut deck) = PptxFile::open(bytes, limits).map_err(ExportError::Presentation)?;
    let mut lost = Vec::new();
    deck.macros = macros(source, format == Format::Ppt, &mut lost).cloned();
    let resource = |name: &str| file.resource(name).map(<[u8]>::to_vec);
    let (bytes, mut notes) = match format {
        Format::Ppt => ro_ppt::write(&deck, &resource, &limits).map_err(ExportError::Ppt)?,
        _ => ro_odp::write(&deck, &resource, &limits).map_err(ExportError::OpenDocument)?,
    };
    notes.extend(lost);
    Ok(Outcome {
        files: vec![Exported { page: None, bytes }],
        notes,
        ..Outcome::default()
    })
}
