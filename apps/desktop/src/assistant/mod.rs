//! Помощник справа от документа.
//!
//! У каждой вкладки свой разговор: вопрос, ожидание и предложение. Ответ
//! приходит только в ту вкладку, из которой спросили. Панель рисует и просит,
//! запросы и правки выполняет `work`.

mod compose;
mod connect;
mod local;
mod reading;
mod review;
mod work;

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Align, Layout, RichText, ScrollArea, Spinner, Ui};
use ro_ai_context::{Chosen, Context, ContextError, Pages};
use ro_ai_proposals::Proposal;
use ro_commands::selected;
use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::tr;
use ro_session::{DocumentId, Revision};
use ro_shell::{Tab, TabId};
use ro_tasks::Cancel;
use ro_view_kit::Kit;

pub use connect::Connection;
pub(crate) use review::consequences;

use crate::request::Request;
use crate::views::View;

/// Нажатие в панели помощника.
#[derive(Debug, Clone)]
pub enum Step {
    /// Подключить службу из формы или отключить.
    Connect(Option<Connection>),
    /// Найти работающие службы на этом компьютере.
    Discover,
    /// Отправить фрагмент и задание.
    Ask,
    /// Прочитать весь PDF, чтобы выбирать страницы под вопрос.
    Index,
    /// Показать место, на которое ссылается ответ.
    Show(String),
    /// Попросить модель исправить правки с замечаниями.
    Repair,
    Stop,
    Accept,
    ConfirmWord(ro_shell::Target, [usize; 3], String),
    Refuse,
    /// Проверить предложение после изменения документа или выбора правок.
    Check,
}

impl From<Step> for Request {
    fn from(step: Step) -> Self {
        Self::Assistant(step)
    }
}

/// Что происходит с последним запросом вкладки.
#[derive(Default)]
enum Stage {
    #[default]
    Compose,
    Waiting {
        /// Номер запроса: запоздавший ответ на остановленный не подойдёт.
        number: u64,
        cancel: Cancel,
        started: f64,
    },
    Ready(Box<Proposal>),
    Failed(String),
}

/// Разговор одной вкладки.
#[derive(Default)]
pub(crate) struct Talk {
    instruction: String,
    reading: reading::Reading,
    stage: Stage,
    /// Предложение проверили заново, и оно изменилось.
    is_updated: bool,
    /// Спрашивать обо всём PDF, а не о видимой странице.
    wants_all: bool,
}

/// Фрагмент, который уйдёт модели. Собирается заново после правок и смены
/// выделения.
struct Preview {
    key: (DocumentId, Revision, Vec<String>),
    context: Result<Arc<Context>, ContextError>,
    text: String,
}

#[derive(Default)]
pub struct Assistant {
    talks: HashMap<TabId, Talk>,
    preview: Option<Preview>,
    /// Слова всех страниц PDF, о котором спрашивают.
    index: Option<Arc<Pages>>,
    is_indexing: bool,
    form: connect::Form,
    next: u64,
    pub(crate) ranges: crate::inspector::cells::transform::Panel,
    words: local::Review,
}

impl Assistant {
    /// Останавливает запрос закрытой вкладки и забывает разговор.
    pub fn forget(&mut self, id: TabId) {
        self.words = local::Review::default();
        self.ranges = Default::default();
        if let Some(talk) = self.talks.remove(&id) {
            talk.stop();
        }
    }

    /// Отдаёт разговор вместе с вкладкой другому окну. Ответ на отправленный
    /// запрос пришёл бы в прежнее, поэтому запрос останавливается.
    pub(crate) fn release(&mut self, id: TabId) -> Option<Talk> {
        let mut talk = self.talks.remove(&id)?;
        if matches!(talk.stage, Stage::Waiting { .. }) {
            talk.stop();
            talk.stage = Stage::Compose;
        }
        Some(talk)
    }

    pub(crate) fn accept(&mut self, id: TabId, talk: Talk) {
        self.talks.insert(id, talk);
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        tab: &Tab,
        view: Option<&View>,
        connection: Option<&Connection>,
        output: &mut Vec<Request>,
    ) {
        let language = kit.language;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(8.0);
                let title = RichText::new(language.pick("Помощник", "Assistant")).strong();
                if tab.document.read_only().is_none() {
                    match &tab.document {
                        OpenDocument::Sheets(opened) => {
                            ui.strong(language.pick(
                                "Локально · выделенный диапазон",
                                "On device · selected range",
                            ));
                            self.ranges
                                .show_local(ui, language, &opened.session, output);
                            ui.separator();
                        }
                        OpenDocument::Pdf(opened) => {
                            let page = view
                                .and_then(View::pdf)
                                .map_or(opened.session.selection().page, |v| {
                                    v.current_page().saturating_sub(1)
                                });
                            ui.collapsing(
                                language.pick("Локально · сверить OCR", "On device · review OCR"),
                                |ui| {
                                    self.words.show(
                                        ui,
                                        language,
                                        tab.target(),
                                        &opened.session,
                                        page,
                                        output,
                                    );
                                },
                            );
                            ui.separator();
                        }
                        _ => {}
                    }
                }
                if self.form.is_needed(connection) {
                    ui.label(title);
                    self.form.show(ui, kit, connection, output);
                    return;
                }
                let Some(connection) = connection else { return };
                ui.horizontal(|ui| {
                    ui.label(title);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        self.form.change(ui, language);
                    });
                });
                connect::summary(ui, kit, connection);
                ui.add_space(6.0);
                let chosen = self.whole(tab, output);
                self.refresh_preview(&tab.document, view, chosen.as_ref());
                let talk = self.talks.entry(tab.id()).or_default();
                match &mut talk.stage {
                    Stage::Waiting {
                        cancel, started, ..
                    } => waiting(ui, kit, cancel, *started, output),
                    Stage::Ready(proposal) => {
                        let is_updated = talk.is_updated;
                        // Внешней службе данные уходят только по кнопке с её адресом.
                        let host = connection.is_external;
                        let host = host.then(|| compose::host(&connection.address));
                        let document = &tab.document;
                        review::show(ui, kit, proposal, document, is_updated, host, output);
                    }
                    Stage::Compose | Stage::Failed(_) => {
                        if let Stage::Failed(reason) = &talk.stage {
                            let reason = RichText::new(reason).color(kit.colors.error);
                            ui.add(egui::Label::new(reason).wrap());
                            ui.add_space(6.0);
                        }
                        let kind = tab.document.kind();
                        let mut reach = compose::Reach {
                            wants_all: &mut talk.wants_all,
                            chosen: chosen.as_ref(),
                        };
                        if kind == DocumentKind::Pdf {
                            let previous = *reach.wants_all;
                            reach.show(ui, language, is_selected(&tab.document));
                            if *reach.wants_all != previous {
                                // Сначала обновляем предпросмотр для новой области.
                                ui.ctx().request_repaint();
                                return;
                            }
                        }
                        // Пока документ читается, фрагмента ещё нет.
                        if !talk.wants_all || chosen.is_some() {
                            let preview = self.preview.as_ref();
                            compose::show(ui, kit, kind, talk, preview, connection, output);
                        }
                    }
                }
                ui.add_space(12.0);
            });
    }

    /// Страницы под вопрос, если спрашивают обо всём PDF. Словарь страниц
    /// собирается в фоне и живёт до следующей правки.
    fn whole(&mut self, tab: &Tab, output: &mut Vec<Request>) -> Option<Chosen> {
        let talk = self.talks.get(&tab.id())?;
        if !talk.wants_all || tab.document.kind() != DocumentKind::Pdf {
            return None;
        }
        match self
            .index
            .as_ref()
            .filter(|known| known.is_current(&tab.document))
        {
            Some(known) => Some(known.choose(talk.reading.query(&talk.instruction))),
            None => {
                let is_asking = matches!(talk.stage, Stage::Compose | Stage::Failed(_));
                if is_asking && !self.is_indexing {
                    output.push(Step::Index.into());
                }
                None
            }
        }
    }

    /// Чтение ограничено пределом фрагмента, поэтому кадр не задерживает.
    fn refresh_preview(
        &mut self,
        document: &OpenDocument,
        view: Option<&View>,
        chosen: Option<&Chosen>,
    ) {
        let scope = chosen.map_or_else(|| scope(document, view), Chosen::scope);
        let key = (document.id(), document.revision(), scope);
        if self.preview.as_ref().is_some_and(|known| known.key == key) {
            return;
        }
        let context = Context::of(document, key.2.clone()).map(Arc::new);
        let text = context.as_ref().map(|known| known.text());
        self.preview = Some(Preview {
            key,
            text: text.unwrap_or_default(),
            context,
        });
    }
}

impl Talk {
    fn stop(&self) {
        if let Stage::Waiting { cancel, .. } = &self.stage {
            cancel.cancel();
        }
    }
}

fn is_selected(document: &OpenDocument) -> bool {
    let OpenDocument::Pdf(opened) = document else {
        return false;
    };
    let selection = opened.session.selection();
    selection.extent > 0
        || selection.region.is_some()
        || selection.part.is_some()
        || selection.annotation.is_some()
}

/// Без выделения в PDF спрашивают о странице, которая видна на экране.
pub(crate) fn scope(document: &OpenDocument, view: Option<&View>) -> Vec<String> {
    if let (OpenDocument::Pdf(opened), Some(view)) = (document, view.and_then(View::pdf))
        && !is_selected(document)
    {
        let count = opened.session.model().pages.len();
        return vec![view.current_page().min(count).to_string()];
    }
    selected(document)
}

fn waiting(ui: &mut Ui, kit: &Kit, cancel: &Cancel, started: f64, output: &mut Vec<Request>) {
    let language = kit.language;
    let passed = (ui.input(|input| input.time) - started).max(0.0) as u64;
    ui.horizontal(|ui| {
        ui.add(Spinner::new().size(16.0));
        ui.label(tr!(
            language,
            "Модель отвечает, {passed} с",
            "The model is answering, {passed} s"
        ));
    });
    ui.add(
        egui::Label::new(
            RichText::new(language.pick(
                "Документ можно править дальше.",
                "You can keep editing the document.",
            ))
            .weak(),
        )
        .wrap(),
    );
    let stop = egui::Button::new(language.pick("Остановить", "Stop"));
    if ui.add_enabled(!cancel.is_cancelled(), stop).clicked() {
        output.push(Step::Stop.into());
    }
}
