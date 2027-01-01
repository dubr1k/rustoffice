//! Исправленный документ Office 97–2003 или OpenDocument в новой копии.
//! Редактор хранит импортированную модель. Для обратной записи нужен
//! тот же конвертер, что и при явном экспорте из окна.

use ro_commands::{Change, ErrorCode, items};
use ro_documents::{DocumentKind, Foreign, OpenDocument};
use ro_export::{Format, Order, Source, export};
use ro_i18n::{Phrase, tr};

use super::{Call, Scope};
use crate::Failure;

pub(super) fn output(document: &OpenDocument, extension: &str) -> Option<Format> {
    let origin = document.origin()?.format;
    if !origin.extensions().first()?.eq_ignore_ascii_case(extension) {
        return None;
    }
    Some(match origin {
        Foreign::Doc => Format::Doc,
        Foreign::Xls => Format::Xls,
        Foreign::Ppt => Format::Ppt,
        Foreign::Odt => Format::Odt,
        Foreign::Ods => Format::Ods,
        Foreign::Odp => Format::Odp,
        _ => return None,
    })
}

pub(super) fn copy(
    document: &OpenDocument,
    format: Format,
    scope: Scope,
    call: &Call<'_>,
) -> Result<(Vec<u8>, Vec<Phrase>), Failure> {
    let traits = document.source_traits();
    if document.password().is_some()
        || traits.lost_protection
        || traits.is_signed
        || traits.has_macros
        || traits.has_active_content
        || document.macros().is_some()
    {
        let risk = Phrase::new(
            "Копия может потерять защиту, подпись, макросы или активные объекты. Выберите основной формат редактора и проверьте копию",
            "The copy could lose protection, a signature, macros or active content. Choose the editor's native format and check the copy",
        );
        return Err(Failure::with(ErrorCode::Unsupported, |language| {
            risk.get(language).to_owned()
        }));
    }
    let source = Source::new(document.clone(), None, std::sync::Arc::new(|_, _| None));
    let order = Order::new(format, scope.language);
    let mut result = export(source, &order, call.cancel, &|_, _| {})?;
    if result.files.len() != 1 {
        return Err(mismatch("output"));
    }
    let mut notes = document.notices();
    notes.push(Phrase::new(
        "Копия создана обратным преобразованием. Сверьте оформление и объекты в исходной программе",
        "This copy was converted back to the source format. Check formatting and objects in the original application",
    ));
    notes.append(&mut result.notes);
    if result.has_losses {
        notes.push(super::export::LOSSES);
    }
    let file = result.files.pop().ok_or_else(|| mismatch("output"))?;
    Ok((file.bytes, notes))
}

fn mismatch(at: &str) -> Failure {
    Failure::with(ErrorCode::VerificationFailed, |language| {
        tr!(
            language,
            "Не удалось подтвердить содержимое в копии ({at}). Выберите основной формат редактора",
            "Could not verify the contents in the converted copy ({at}). Use the editor's native format",
        )
    })
}

pub(super) fn verify(
    document: &OpenDocument,
    copy: &OpenDocument,
    changes: &[Change],
    scope: Scope,
) -> Result<(), Failure> {
    if document.origin().map(|o| o.format) != copy.origin().map(|o| o.format) {
        return Err(mismatch("format"));
    }
    // Сверяем итог по адресу, а не промежуточный текст отдельных операций.
    // Удалённые абзацы и структурные операции могут не иметь адреса в копии.
    for change in changes {
        if document.kind() == DocumentKind::Sheets
            && let Some(matches) =
                ro_commands::cell_matches_copy(document, copy, &change.at, scope.language)
        {
            if !matches {
                return Err(mismatch(&change.at));
            }
            continue;
        }
        let Ok(current) = items(document, Some(&change.at), scope.language) else {
            continue;
        };
        let [item] = current.as_slice() else { continue };
        if item.kind == "slide" || item.at != change.at {
            continue;
        }
        let target = change.copy_at.as_deref().unwrap_or(&change.at);
        let found = items(copy, Some(target), scope.language).map_err(|_| mismatch(target))?;
        let [other] = found.as_slice() else {
            return Err(mismatch(target));
        };
        if item.text != other.text {
            return Err(mismatch(target));
        }
    }
    Ok(())
}
