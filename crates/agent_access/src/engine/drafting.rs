//! Правки открытой вкладки: проверка без записи и предложение человеку.

use ro_commands::{Edit, Plan, leftovers, plan, warnings};
use ro_documents::OpenDocument;
use ro_storage::Fingerprint;

use super::change::{LABEL, addresses, check_schema, shorten};
use super::checks::{check, require};
use super::recognition::recognize;
use super::source::expect_revision;
use super::{Call, Engine, Scope};
use crate::Failure;
use crate::contract::{
    ChangeRequest, Checked, Decision, PreviewResult, ProposeRequest, ProposeResult,
};
use crate::window::{OpenTab, closed_tab};

/// Проверенное предложение агента. Применить его может только окно.
pub struct Draft {
    pub plan: Plan,
    /// Зачем нужна правка, словами агента.
    pub note: Option<String>,
    path: String,
    revision: String,
    warnings: Vec<String>,
    checked: Vec<Checked>,
    image: Option<crate::contract::PreviewImage>,
    /// Снимки только для человека в окне; в ответы агенту не попадают.
    pub visual: Option<Result<SlideReview, ()>>,
}

/// Один затронутый слайд до и после правок в памяти.
pub struct SlideReview {
    pub before_page: Option<usize>,
    pub after_page: Option<usize>,
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
}

impl Draft {
    /// Переносит план и забывает снимки, если документ уже изменился.
    pub fn follow(&mut self, document: &OpenDocument) -> bool {
        if !self.plan.fits(document) {
            self.visual = None;
        }
        self.plan.follow(document)
    }

    /// Ответ агенту. Длинные перечни сокращаются, как в `preview`.
    pub fn result(&self, decision: Decision) -> ProposeResult {
        let preview = self.preview();
        ProposeResult {
            path: self.path.clone(),
            revision: self.revision.clone(),
            decision,
            changes: preview.changes,
            consequences: preview.consequences,
            changes_truncated: preview.changes_truncated,
            warnings: preview.warnings,
            checked: preview.checked,
        }
    }

    fn preview(&self) -> PreviewResult {
        let mut changes = self.plan.changes.clone();
        let mut consequences = self.plan.consequences.clone();
        let is_truncated = shorten(&mut changes) | shorten(&mut consequences);
        PreviewResult {
            path: Some(self.path.clone()),
            revision: Some(self.revision.clone()),
            changes,
            consequences,
            changes_truncated: is_truncated,
            warnings: self.warnings.clone(),
            image: self.image.clone(),
            checked: self.checked.clone(),
        }
    }
}

/// Отпечаток предложения: тот же ключ с другой правкой — ошибка.
pub fn proposal_mark(request: &ProposeRequest) -> Fingerprint {
    Fingerprint::of(&serde_json::to_vec(request).unwrap_or_default())
}

impl Engine {
    /// Собирает предложение для вкладки, с которой создан движок.
    pub fn draft(&self, request: &ProposeRequest, call: &Call<'_>) -> Result<Draft, Failure> {
        let tab = self.tab(&request.path)?.ok_or_else(closed_tab)?;
        let scope = Scope {
            language: self.settings().language,
        };
        let change = ChangeRequest {
            revision: Some(request.revision.clone()),
            edits: request.edits.clone(),
            before: request.before.clone(),
            expect: request.expect.clone(),
            ..ChangeRequest::default()
        };
        let mut draft = self.sketch(tab, &change, scope, call, true)?;
        draft.note.clone_from(&request.note);
        Ok(draft)
    }

    pub(super) fn preview_tab(
        &self,
        tab: &OpenTab,
        request: &ChangeRequest,
        scope: Scope,
        call: &Call<'_>,
    ) -> Result<PreviewResult, Failure> {
        Ok(self.sketch(tab, request, scope, call, false)?.preview())
    }

    fn sketch(
        &self,
        tab: &OpenTab,
        request: &ChangeRequest,
        scope: Scope,
        call: &Call<'_>,
        visual: bool,
    ) -> Result<Draft, Failure> {
        check_schema(request.schema.as_deref())?;
        if request.revision.is_none() {
            return Err(Failure::invalid(
                "укажите revision из inspect",
                "specify the revision returned by inspect",
            ));
        }
        expect_revision(request.revision.as_deref(), &tab.revision, || {
            addresses(&request.edits)
        })?;
        let document = &*tab.document;
        require(&check(document, request.before.as_deref(), scope)?)?;
        let mut edits: Vec<Edit> = self.load_inputs(&request.edits, scope, call)?.edits;
        recognize(document, &tab.scans(), &mut edits, call, scope.language)?;
        call.cancel.check()?;
        let mut ready = plan(document, &edits, LABEL, scope.language)?;
        // Ожидания относятся к итогу, поэтому правка проходит и на копии.
        let mut copy = document.clone();
        plan(document, &edits, LABEL, scope.language)?.apply(&mut copy)?;
        ready.keep_draft(&mut copy);
        let mut warnings = warnings(&copy, scope.language);
        warnings.extend(leftovers(&copy, scope.language));
        let checked = check(&copy, request.expect.as_deref(), scope)?;
        if visual {
            require(&checked)?;
        }
        let visual = if visual && matches!(document, OpenDocument::Slides(_)) {
            let result = slide_review(self, document, &copy, &ready, scope, call);
            // Ошибка снимка не должна скрывать текст предложения, но отмену
            // самой операции нельзя превращать в ошибку изображения.
            call.cancel.check()?;
            Some(result)
        } else {
            None
        };
        Ok(Draft {
            plan: ready,
            note: None,
            path: tab.address.clone(),
            revision: tab.revision.to_string(),
            warnings,
            image: request
                .render_page
                .map(|page| super::snapshot::preview_image(self, &copy, page, scope, call))
                .transpose()?,
            checked,
            visual,
        })
    }
}

/// Выбираем один затронутый слайд по устойчивому идентификатору или, если
/// порядок не менялся, по номеру. Новый или удалённый слайд есть только с одной стороны.
fn slide_review(
    engine: &Engine,
    before: &OpenDocument,
    after: &OpenDocument,
    plan: &Plan,
    scope: Scope,
    call: &Call<'_>,
) -> Result<SlideReview, ()> {
    let (OpenDocument::Slides(old), OpenDocument::Slides(new)) = (before, after) else {
        return Err(());
    };
    let old = old.session.model();
    let new = new.session.model();
    let same_order = old.slides.len() == new.slides.len()
        && old
            .slides
            .iter()
            .zip(&new.slides)
            .all(|(a, b)| a.id == b.id);
    // Ограничиваем размер растра до начала экспорта, а не только размер PNG.
    let dimensions = |width: i64, height: i64| {
        let width = i128::from(width);
        let height = i128::from(height);
        if width <= 0 || height <= 0 {
            return false;
        }
        let w = (width * 96 + 914_399) / 914_400;
        let h = (height * 96 + 914_399) / 914_400;
        w <= 2048 && h <= 2048 && w * h <= 2 * 1024 * 1024
    };
    if !dimensions(old.width, old.height) || !dimensions(new.width, new.height) {
        return Err(());
    }
    let (before_page, after_page) = plan
        .changes
        .iter()
        .find_map(|change| {
            let address = change.at.split('/').next()?;
            if let Some(number) = address.strip_prefix('#') {
                let page = number.parse::<usize>().ok()?;
                (same_order && page > 0 && page <= old.slides.len())
                    .then_some((Some(page), Some(page)))
            } else {
                let id = address.strip_prefix('s')?.parse::<u32>().ok()?;
                let before = old
                    .slides
                    .iter()
                    .position(|slide| slide.id.0 == id)
                    .map(|i| i + 1);
                let after = new
                    .slides
                    .iter()
                    .position(|slide| slide.id.0 == id)
                    .map(|i| i + 1);
                (before.is_some() || after.is_some()).then_some((before, after))
            }
        })
        .ok_or(())?;
    let before = before_page
        .map(|page| super::snapshot::preview_png(engine, before, page, scope, call, true))
        .transpose()
        .map_err(|_| ())?;
    let after = after_page
        .map(|page| super::snapshot::preview_png(engine, after, page, scope, call, true))
        .transpose()
        .map_err(|_| ())?;
    Ok(SlideReview {
        before_page,
        after_page,
        before,
        after,
    })
}
