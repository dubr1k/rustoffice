//! Снимок страницы: агент видит вёрстку, не создавая файлов.

use ro_codecs::base64;
use ro_commands::ErrorCode;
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
        let dpi = request.dpi.unwrap_or(DEFAULT_DPI);
        if !(1..=MAX_DPI).contains(&dpi) {
            return Err(Failure::invalid(
                "поле dpi: от 1 до 200",
                "field dpi: 1 to 200",
            ));
        }
        let page = request.page.unwrap_or(1);
        let review = review(request.changes.as_deref())?;
        let source = self.view(&request.path, scope)?;
        expect_revision(request.revision.as_deref(), &source.revision, Vec::new)?;
        let own = self.material(&source, source.home.as_deref());
        let order = Order {
            pages: Some(page.to_string().parse()?),
            dpi,
            review,
            ..Order::new(Format::Png, scope.language)
        };
        let outcome = export(own, &order, call.cancel, &|_, _| {})?;
        let [file] = &outcome.files[..] else {
            return Err(Failure::invalid(
                "такой страницы нет",
                "there is no such page",
            ));
        };
        let size = file.bytes.len();
        if size > MAX_BYTES {
            return Err(Failure::with(ErrorCode::Unsupported, |language| {
                tr!(
                    language,
                    "снимок слишком велик: {size} байт. Уменьшите dpi",
                    "the snapshot is too large: {size} bytes. Lower the dpi"
                )
            }));
        }
        let mut data = String::new();
        base64::encode(&file.bytes, &mut data);
        Ok(SnapshotResult {
            path: source.path.to_string_lossy().into_owned(),
            revision: source.revision.to_string(),
            page,
            size: size as u64,
            mime_type: "image/png".to_owned(),
            data,
        })
    }
}
