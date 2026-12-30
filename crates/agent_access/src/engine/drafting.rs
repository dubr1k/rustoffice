//! Правки открытой вкладки: проверка без записи и предложение человеку.

use std::{collections::HashMap, sync::Arc};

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
    /// Сравнение только для человека в окне; в ответы агенту не попадает.
    pub visual: Option<Result<Arc<SlideReviews>, ()>>,
}

/// Две версии презентации и номера страниц в каждой. Растры строятся по запросу.
pub struct SlideReviews {
    before: Arc<OpenDocument>,
    after: OpenDocument,
    pages: Vec<(Option<usize>, Option<usize>)>,
    access: crate::Access,
    scope: Scope,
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
        let image = request
            .render_page
            .map(|page| super::snapshot::preview_image(self, &copy, page, scope, call))
            .transpose()?;
        let visual = (visual && matches!(document, OpenDocument::Slides(_))).then(|| {
            let pages = review_pages(document, &copy)?;
            Ok(Arc::new(SlideReviews {
                before: Arc::clone(&tab.document),
                after: copy,
                pages,
                access: self.settings.access.clone(),
                scope,
            }))
        });
        call.cancel.check()?;
        Ok(Draft {
            plan: ready,
            note: None,
            path: tab.address.clone(),
            revision: tab.revision.to_string(),
            warnings,
            image,
            checked,
            visual,
        })
    }
}

impl SlideReviews {
    pub fn count(&self) -> usize {
        self.pages.len()
    }

    /// Индекс в списке сравнений с нуля, номера страниц в документе с единицы.
    pub fn render(&self, index: usize, cancel: &ro_tasks::Cancel) -> Result<SlideReview, Failure> {
        let &(before_page, after_page) = self
            .pages
            .get(index)
            .ok_or_else(|| Failure::invalid("нет такого сравнения", "no such comparison"))?;
        let render = |document: &OpenDocument, page| {
            cancel.check()?;
            super::snapshot::preview_png(&self.access, document, page, self.scope, cancel, true)
        };
        Ok(SlideReview {
            before_page,
            after_page,
            before: before_page.map(|p| render(&self.before, p)).transpose()?,
            after: after_page.map(|p| render(&self.after, p)).transpose()?,
        })
    }
}

// Сопоставляем итоговые слайды по ID: адрес #2 в середине серии правок
// может обозначать уже не второй слайд исходной презентации.
fn review_pages(
    before: &OpenDocument,
    after: &OpenDocument,
) -> Result<Vec<(Option<usize>, Option<usize>)>, ()> {
    let (OpenDocument::Slides(old), OpenDocument::Slides(new)) = (before, after) else {
        return Err(());
    };
    let old = old.session.model();
    let new = new.session.model();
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
    let positions: HashMap<_, _> = old
        .slides
        .iter()
        .enumerate()
        .map(|(i, slide)| (slide.id, i))
        .collect();
    let mut matched = vec![None; old.slides.len()];
    let mut added = Vec::new();
    let mut rank = 0;
    for (i, slide) in new.slides.iter().enumerate() {
        if let Some(&j) = positions.get(&slide.id) {
            matched[j] = Some((i, rank));
            rank += 1;
        } else {
            added.push((None, Some(i + 1)));
        }
    }
    let resized = (old.width, old.height) != (new.width, new.height);
    let shared_layouts = Arc::ptr_eq(&old.layouts, &new.layouts);
    let mut pages = Vec::new();
    let mut old_rank = 0;
    for (i, target) in matched.into_iter().enumerate() {
        let Some((j, new_rank)) = target else {
            pages.push((Some(i + 1), None));
            continue;
        };
        // Вставка или удаление перед слайдом сами по себе не меняют его.
        let (left, right) = (&old.slides[i], &new.slides[j]);
        // Тема и общие фигуры могут измениться без правок самого слайда.
        if resized
            || old_rank != new_rank
            || left != right
            || (!shared_layouts && old.layout(left) != new.layout(right))
            || match (old.master(left), new.master(right)) {
                (Some(a), Some(b)) => !Arc::ptr_eq(a, b) && a != b,
                (a, b) => a != b,
            }
        {
            pages.push((Some(i + 1), Some(j + 1)));
        }
        old_rank += 1;
    }
    pages.extend(added);
    if pages.is_empty() { Err(()) } else { Ok(pages) }
}
