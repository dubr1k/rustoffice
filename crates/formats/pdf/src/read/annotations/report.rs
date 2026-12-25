//! Видимость исходных пометок для отчёта. В модели документа нет флагов PDF.

use std::collections::BTreeMap;
use std::sync::Arc;

use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::object::{Array, Dict, MaybeRef, Name};
use ro_i18n::Phrase;
use ro_pdf::{Annotation, AnnotationKind, Page, PageSource};

use super::{SERVICE, resolved};
use crate::file::guarded;
use crate::{PdfError, PdfFile};

fn unsafe_mark() -> PdfError {
    PdfError::Unsupported(Phrase::new(
        "Для части пометок нельзя безопасно определить видимость. Выберите другие страницы или проверьте пометки в отдельной копии",
        "The visibility of some annotations cannot be safely determined. Choose different pages or review the annotations in a separate copy",
    ))
}

fn shown(dict: &Dict<'_>) -> Result<bool, PdfError> {
    let flags = if dict.contains_key("F") {
        dict.get::<i32>("F")
            .filter(|flags| *flags >= 0)
            .ok_or_else(unsafe_mark)?
    } else {
        0
    };
    // Invisible, Hidden, NoView и ToggleNoView. Условные слои тоже не
    // переносим в обычный текст, где невозможно воспроизвести их состояние.
    if flags & (1 | 2 | 32 | 256) != 0 || dict.contains_key("OC") {
        return Ok(false);
    }
    for key in ["CA", "ca"] {
        if dict.contains_key(key) {
            let opacity = dict
                .get::<f32>(key)
                .filter(|n| (0.0..=1.0).contains(n))
                .ok_or_else(unsafe_mark)?;
            if opacity == 0.0 {
                return Ok(false);
            }
        }
    }
    // Ответ может относиться к скрытой пометке. У форматированного текста
    // видимая версия RC может отличаться от обычной строки Contents.
    if ["IRT", "RC", "A", "AA"]
        .iter()
        .any(|key| dict.contains_key(*key))
    {
        return Err(unsafe_mark());
    }
    Ok(true)
}

type Visibility = BTreeMap<(u32, u16), bool>;

fn visibility(pdf: &Pdf, index: usize) -> Result<Visibility, PdfError> {
    let page = pdf.pages().get(index).ok_or_else(unsafe_mark)?;
    let raw = page.raw();
    let mut result = Visibility::new();
    if !raw.contains_key("Annots") {
        return Ok(result);
    }
    let list = raw.get::<Array<'_>>("Annots").ok_or_else(unsafe_mark)?;
    let mut entries = resolved(&list);
    for record in list.raw_iter() {
        let dict = entries.next().flatten().ok_or_else(unsafe_mark)?;
        let kind = dict.get::<Name<'_>>("Subtype").ok_or_else(unsafe_mark)?;
        if SERVICE.contains(&kind.as_str()) {
            continue;
        }
        // Встроенную без ссылки пометку нельзя однозначно связать с моделью.
        let MaybeRef::Ref(id) = record else {
            return Err(unsafe_mark());
        };
        let generation = u16::try_from(id.gen_number).map_err(|_| unsafe_mark())?;
        result.insert((id.obj_number, generation), shown(&dict)?);
    }
    Ok(result)
}

impl PdfFile {
    /// Только автор и содержание видимых пометок. Поля формы, ссылки,
    /// скрытые словари и текст под выделениями в отчёт не входят.
    pub fn reportable_annotations<'a>(
        &self,
        page: &'a Page,
    ) -> Result<Vec<&'a Annotation>, PdfError> {
        guarded(|| {
            let (flags, original) = match &page.source {
                PageSource::File(index) => (
                    visibility(&self.pdf, *index)?,
                    self.origin.pages.get(*index),
                ),
                PageSource::Import(import, index) => {
                    let source =
                        Pdf::new(Arc::new(Arc::clone(&import.bytes))).map_err(|_| unsafe_mark())?;
                    (visibility(&source, *index)?, None)
                }
                PageSource::Blank => (Visibility::new(), None),
            };
            let hidden = flags.values().any(|&visible| !visible);
            let origins: BTreeMap<_, _> = original
                .into_iter()
                .flat_map(|source| &source.annotations)
                .filter_map(|mark| Some((mark.id, mark.origin?)))
                .collect();
            let mut marks = Vec::new();
            for mark in &page.annotations {
                if matches!(mark.kind, AnnotationKind::Redaction | AnnotationKind::Other) {
                    return Err(unsafe_mark());
                }
                // У заново отрисованной надписи origin сбрасывается, но её
                // номер в открытом файле сохраняется. При импорте номера
                // назначены заново, неизвестное соответствие небезопасно.
                let origin = mark.origin.or_else(|| origins.get(&mark.id).copied());
                if let Some(id) = origin {
                    if !flags.get(&id).copied().ok_or_else(unsafe_mark)? {
                        continue;
                    }
                } else if original.is_none() && hidden {
                    return Err(unsafe_mark());
                }
                let rect = mark.rect;
                if !rect.is_finite() || rect.width <= 0.0 || rect.height <= 0.0 {
                    return Err(unsafe_mark());
                }
                if rect.x >= 0.0
                    && rect.y >= 0.0
                    && rect.right() <= page.width
                    && rect.bottom() <= page.height
                {
                    marks.push(mark);
                }
            }
            Ok(marks)
        })
    }
}
