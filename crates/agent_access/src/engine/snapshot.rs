//! Снимок страницы или один растр из PDF без записи файлов.

use ro_codecs::base64;
use ro_commands::{ErrorCode, PdfImage, pdf_image};
use ro_documents::OpenDocument;
use ro_export::{Format, Order, export};
use ro_i18n::tr;

use super::export::review;
use super::source::expect_revision;
use super::{Call, Engine, Scope};
use crate::Failure;
use crate::contract::{SnapshotRequest, SnapshotResult};

/// Текст читается, а изображение остаётся небольшим.
const DEFAULT_DPI: u32 = 96;
const MAX_DPI: u32 = 200;
/// Больше этого клиенты в разговор не принимают.
const MAX_BYTES: usize = 4 << 20;

impl Engine {
    pub(super) fn snapshot(
        &self,
        request: &SnapshotRequest,
        scope: Scope,
        call: &Call<'_>,
    ) -> Result<SnapshotResult, Failure> {
        if request.image.is_some()
            && (request.page.is_some() || request.dpi.is_some() || request.changes.is_some())
        {
            return Err(Failure::invalid(
                "с image нельзя указывать page, dpi или changes",
                "image cannot be combined with page, dpi or changes",
            ));
        }
        let dpi = request.dpi.unwrap_or(DEFAULT_DPI);
        if !(1..=MAX_DPI).contains(&dpi) {
            return Err(Failure::invalid(
                "поле dpi: от 1 до 200",
                "field dpi: 1 to 200",
            ));
        }
        let review = review(request.changes.as_deref())?;
        let source = self.view(&request.path, scope)?;
        expect_revision(request.revision.as_deref(), &source.revision, Vec::new)?;
        let (page, bytes) = if let Some(at) = &request.image {
            extract(&source.document, at, call)?
        } else {
            let page = request.page.unwrap_or(1);
            let own = self.material(&source, source.home.as_deref());
            let order = Order {
                pages: Some(page.to_string().parse()?),
                dpi,
                review,
                ..Order::new(Format::Png, scope.language)
            };
            let outcome = export(own, &order, call.cancel, &|_, _| {})?;
            let [file]: [_; 1] = outcome
                .files
                .try_into()
                .map_err(|_| Failure::invalid("такой страницы нет", "there is no such page"))?;
            (page, file.bytes)
        };
        let size = bytes.len();
        if size > MAX_BYTES {
            return Err(Failure::with(ErrorCode::Unsupported, |language| {
                if request.image.is_some() {
                    return tr!(
                        language,
                        "изображение занимает {size} байт в PNG. Предел 4 МиБ",
                        "the PNG image takes {size} bytes. The limit is 4 MiB"
                    );
                }
                tr!(
                    language,
                    "снимок слишком велик: {size} байт. Уменьшите dpi",
                    "the snapshot is too large: {size} bytes. Lower the dpi"
                )
            }));
        }
        let mut data = String::new();
        base64::encode(&bytes, &mut data);
        Ok(SnapshotResult {
            path: source.path.to_string_lossy().into_owned(),
            revision: source.revision.to_string(),
            image: request.image.clone(),
            page,
            size: size as u64,
            mime_type: "image/png".to_owned(),
            data,
        })
    }
}

fn extract(
    document: &OpenDocument,
    at: &str,
    call: &Call<'_>,
) -> Result<(usize, Vec<u8>), Failure> {
    let OpenDocument::Pdf(opened) = document else {
        return Err(Failure::invalid(
            "поле image применимо только к PDF",
            "image applies only to PDF",
        ));
    };
    let model = opened.session.model();
    let (index, object) = pdf_image(model, at)?;
    let page = &model.pages[index];
    let pixels = match object {
        PdfImage::Content(number) => opened.file.extract_image(page, number),
        PdfImage::Stamp(mark) => opened.file.extract_stamp(page, mark),
    }
    .map_err(|error| Failure::new(ErrorCode::Unsupported, &error))?;
    call.cancel.check()?;
    Ok((index + 1, ro_export::encode_png(&pixels)?))
}

/// Рендерит результат правок в памяти, не создавая файл.
pub(super) fn preview_image(
    engine: &Engine,
    document: &OpenDocument,
    page: usize,
    scope: Scope,
    call: &Call<'_>,
) -> Result<crate::contract::PreviewImage, Failure> {
    let bytes = preview_png(
        &engine.settings.access,
        document,
        page,
        scope,
        call.cancel,
        false,
    )?;
    let mut data = String::new();
    base64::encode(&bytes, &mut data);
    Ok(crate::contract::PreviewImage {
        page,
        mime_type: "image/png".to_owned(),
        size: bytes.len() as u64,
        data,
    })
}

/// Тот же снимок для окна, без лишнего кодирования в base64.
pub(super) fn preview_png(
    access: &crate::Access,
    document: &OpenDocument,
    page: usize,
    scope: Scope,
    cancel: &ro_tasks::Cancel,
    reject_losses: bool,
) -> Result<Vec<u8>, Failure> {
    let OpenDocument::Slides(opened) = document else {
        return Err(Failure::invalid(
            "нужна презентация",
            "a presentation is required",
        ));
    };
    if page == 0 || page > opened.session.model().slides.len() {
        return Err(Failure::invalid(
            "такого слайда нет",
            "there is no such slide",
        ));
    }
    let source = ro_export::Source::new(
        document.clone(),
        None,
        super::export::pictures(access.clone()),
    );
    let order = Order {
        pages: Some(page.to_string().parse()?),
        dpi: DEFAULT_DPI,
        ..Order::new(Format::Png, scope.language)
    };
    let outcome = export(source, &order, cancel, &|_, _| {})?;
    if reject_losses && outcome.has_losses {
        return Err(Failure::invalid(
            "не удалось точно отрисовать слайд",
            "the slide could not be rendered faithfully",
        ));
    }
    let [file]: [_; 1] = outcome
        .files
        .try_into()
        .map_err(|_| Failure::invalid("такого слайда нет", "there is no such slide"))?;
    if file.bytes.len() > MAX_BYTES {
        return Err(Failure::invalid(
            "снимок больше 4 МиБ",
            "snapshot exceeds 4 MiB",
        ));
    }
    Ok(file.bytes)
}
