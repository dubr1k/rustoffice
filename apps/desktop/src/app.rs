//! Состояние приложения и порядок одного кадра.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use egui::{Context, Id, Ui, ViewportCommand};
use ro_documents::{OpenOptions, spreadsheet_now};
use ro_i18n::{Language, Localize, Phrase};
use ro_pdf::{OcrLayer, PagePlace};
use ro_shell::{Panels, Recovery, TabId, Target, Theme, Window};
use ro_storage::Versions;
use ro_view_kit::{Colors, apply};

use crate::assistant::Assistant;
use crate::clipboard::Board;
use crate::composition::Composition;
use crate::dialogs::{Notice, Question};
use crate::finder::Finder;
use crate::inspector::Inspector;
use crate::jobs::{Jobs, Report};
use crate::palette::Palette;
use crate::present::Present;
use crate::proofer::Proofer;
use crate::shared::Shared;
use crate::side::Side;
use crate::views::View;
use crate::windows::{Errand, Neighbour};

/// Как часто несохранённые правки попадают в черновик, секунд.
const DRAFT_EVERY: f64 = 5.0;
/// Сколько секунд видно сообщение об успехе.
const NOTICE: f64 = 5.0;

/// Границы работы окна для измерителя. Показ кадра выполняет eframe.
#[derive(Clone, Copy)]
pub enum FramePhase {
    Prepare,
    Draw,
    Apply,
}

/// С чем запускается окно.
pub struct Start {
    /// Папка настроек и черновиков. Без неё они не сохраняются.
    pub folder: Option<PathBuf>,
    /// Язык системы.
    pub language: Language,
    pub files: Vec<PathBuf>,
    /// Обмен оформлением с другими программами через буфер обмена системы.
    /// Испытания обходятся без него: буфер у всех окон общий.
    pub has_system_clipboard: bool,
}

/// Откуда программа получает команды и файлы помимо своих окон.
pub(crate) struct Reception {
    #[cfg(target_os = "macos")]
    native: Option<ro_macos::Controls>,
    #[cfg(target_os = "macos")]
    open_documents: Option<ro_macos::OpenDocuments>,
    #[cfg(not(target_os = "macos"))]
    incoming: Option<crate::instance::Listener>,
}

pub struct App {
    #[cfg(target_os = "macos")]
    pub(crate) native: Option<ro_macos::Controls>,
    #[cfg(target_os = "macos")]
    pub(crate) open_documents: Option<ro_macos::OpenDocuments>,
    /// Файлы от повторных запусков программы.
    #[cfg(not(target_os = "macos"))]
    pub(crate) incoming: Option<crate::instance::Listener>,
    /// Размер окна уже сверен с размером экрана.
    #[cfg(not(target_os = "macos"))]
    is_fitted: bool,
    /// Панель инструментов показывает система.
    #[cfg(target_os = "macos")]
    pub(crate) has_system_bar: bool,
    pub(crate) window: Window,
    pub(crate) views: HashMap<TabId, View>,
    pub(crate) jobs: Jobs,
    /// Общее для всех окон. Настоящее оно только во время кадра этого окна.
    pub(crate) shared: Shared,
    /// Остальные окна программы.
    pub(crate) neighbours: Vec<Neighbour>,
    /// Просьбы, которым нужны другие окна.
    pub(crate) errands: Vec<Errand>,
    pub(crate) folder: Option<PathBuf>,
    pub(crate) recovery: Option<Arc<Recovery>>,
    pub(crate) recovering: Option<crate::recovery::Batch>,
    /// Прежние версии документов.
    pub(crate) versions: Option<Versions>,
    pub(crate) side: Side,
    pub(crate) papers: crate::papers::Papers,
    pub(crate) typesetting: crate::typesetting::Typesetting,
    pub(crate) inspector: Inspector,
    pub(crate) assistant: Assistant,
    pub(crate) agents: crate::agents::Agents,
    pub(crate) coediting: crate::coediting::Coediting,
    pub(crate) macros: crate::macros::Macros,
    pub(crate) review_settings: Option<crate::review::Settings>,
    pub(crate) updates_page: Option<crate::updates::Page>,
    pub(crate) palette: Option<Palette>,
    pub(crate) finder: Option<Finder>,
    pub(crate) proofer: Option<Proofer>,
    pub(crate) question: Option<Question>,
    /// Пароли, которые пользователь назвал в этом окне.
    pub(crate) passwords: Vec<ro_documents::Password>,
    /// Что открывается с только что названным паролем.
    pub(crate) unlocking: Option<crate::passwords::Closed>,
    pub(crate) printing: Option<crate::printing::Printing>,
    pub(crate) details: Option<crate::details::Details>,
    pub(crate) word_count: Option<crate::word_count::Dialog>,
    pub(crate) history: Option<crate::history::History>,
    pub(crate) notice: Option<Notice>,
    pub(crate) present: Option<Present>,
    pub(crate) pdf_show: Option<crate::pdf_show::Reading>,
    /// Предыдущий кадр открытых PDF. После очистки недавних файлов
    /// неподвижная страница не должна снова попадать на диск.
    pub(crate) pdf_views: HashMap<TabId, crate::library::Reading>,
    /// Файлы, которые ждут открытия. Вкладки встают в этом же порядке.
    pub(crate) queue: VecDeque<PathBuf>,
    /// Место, которое нужно показать, когда откроется файл из ссылки.
    pub(crate) landing: Option<(PathBuf, String)>,
    pub(crate) is_opening: bool,
    /// Пока файлы открывались, пользователь продолжил набор. Новые вкладки
    /// встают рядом и не забирают клавиатуру.
    pub(crate) is_typing_on: bool,
    /// Документы, которые сейчас записываются. Следующая запись ждёт конца
    /// этой: ей нужен новый отпечаток файла.
    pub(crate) writing: Vec<TabId>,
    /// Распознанный текст, который ждёт проверки.
    pub(crate) recognized: VecDeque<(Target, PagePlace, OcrLayer)>,
    /// Документы, которые просили сохранить ещё раз во время записи.
    pub(crate) save_again: Vec<TabId>,
    /// Команды, которые ждут текст из поля ввода.
    pub(crate) settling: crate::settle::Settling,
    /// Вкладки, которые закроются после успешной записи.
    pub(crate) closing: Vec<TabId>,
    pub(crate) is_quitting: bool,
    /// Пользователь решил закрыть окно, вопросов больше нет.
    pub(crate) can_quit: bool,
    /// Закрывается вся программа, пора спросить о правках.
    pub(crate) wants_leave: bool,
    /// Передать фокус документу в следующем кадре.
    pub(crate) wants_focus: bool,
    /// Передать фокус документу, если его никто не занял.
    pub(crate) offers_focus: bool,
    /// Область документа в прошлом кадре.
    pub(crate) document: Option<Id>,
    composition: Composition,
    /// Панели в том виде, в каком они попали в настройки.
    panels: Panels,
    colors: Option<(Colors, Option<[u8; 3]>)>,
    title: String,
    /// Время кадра, в котором черновики записывались в последний раз.
    drafted: f64,
}

impl App {
    pub fn new(ctx: &Context, start: Start) -> Self {
        let folder = start.folder;
        let mut shared = Shared::load(ctx, folder.as_deref(), start.language);
        if !start.has_system_clipboard {
            shared.board = Board::without_system();
        }
        let mut window = Window::new(shared.kit.language);
        window.theme = shared.settings.theme();
        window.panels.outline = shared.settings.outline;
        window.panels.inspector = shared.settings.inspector;
        #[cfg(target_os = "macos")]
        ctx.add_plugin(crate::macos::Trackpad::default());
        // Масштабом документа управляет программа, а не egui.
        ctx.options_mut(|options| {
            options.zoom_with_keyboard = false;
            // Столько ждут второй щелчок Windows и macOS. egui ждёт 0,3 с, и
            // неспешный двойной щелчок не выделял слово.
            options.input_options.max_double_click_delay = 0.5;
        });
        let recovery = folder.as_deref().map(|folder| folder.join("drafts"));
        let recovery = recovery.map(|folder| Recovery::open(&folder));
        // Без истории программа работает как прежде: о сбое сообщит сохранение.
        let versions = folder.as_deref().map(|folder| folder.join("versions"));
        let versions = versions.and_then(|folder| Versions::open(&folder).ok());
        let mut notice = None;
        let recovery = match recovery {
            Some(Err(error)) => {
                let text = crate::dialogs::sentence(&error.localize(shared.kit.language));
                notice = Some(Notice {
                    text,
                    is_error: true,
                    is_refusal: false,
                    until: None,
                });
                None
            }
            other => other.and_then(Result::ok).map(Arc::new),
        };
        shared.drafts = recovery.as_ref().map(|all| all.found()).unwrap_or_default();
        Self {
            folder,
            recovery,
            versions,
            notice,
            queue: start.files.into(),
            ..Self::empty(Jobs::new(ctx.clone()), window, shared)
        }
    }

    /// Ещё одно окно программы. `number` отличает его вкладки от вкладок
    /// остальных окон.
    pub(crate) fn sibling(&self, number: u64) -> Self {
        let mut window = Window::new(self.window.language).numbered(number);
        window.theme = self.window.theme;
        window.panels.outline = self.shared.settings.outline;
        window.panels.inspector = self.shared.settings.inspector;
        let jobs = self.jobs.another();
        let shared = Shared::absent(jobs.context(), window.language);
        Self {
            folder: self.folder.clone(),
            recovery: self.recovery.clone(),
            versions: self.versions.clone(),
            ..Self::empty(jobs, window, shared)
        }
    }

    fn empty(jobs: Jobs, window: Window, shared: Shared) -> Self {
        Self {
            #[cfg(target_os = "macos")]
            native: None,
            #[cfg(target_os = "macos")]
            open_documents: None,
            #[cfg(not(target_os = "macos"))]
            incoming: None,
            #[cfg(not(target_os = "macos"))]
            is_fitted: false,
            #[cfg(target_os = "macos")]
            has_system_bar: false,
            panels: window.panels,
            window,
            views: HashMap::new(),
            jobs,
            shared,
            neighbours: Vec::new(),
            errands: Vec::new(),
            folder: None,
            recovery: None,
            recovering: None,
            versions: None,
            side: Side::default(),
            papers: crate::papers::Papers::default(),
            typesetting: crate::typesetting::Typesetting::default(),
            coediting: crate::coediting::Coediting::default(),
            macros: crate::macros::Macros::default(),
            inspector: Inspector::default(),
            assistant: Assistant::default(),
            agents: crate::agents::Agents::default(),
            review_settings: None,
            updates_page: None,
            palette: None,
            finder: None,
            proofer: None,
            question: None,
            passwords: Vec::new(),
            unlocking: None,
            printing: None,
            details: None,
            word_count: None,
            history: None,
            notice: None,
            present: None,
            pdf_show: None,
            pdf_views: HashMap::new(),
            queue: VecDeque::new(),
            landing: None,
            is_opening: false,
            settling: crate::settle::Settling::default(),
            closing: Vec::new(),
            is_quitting: false,
            can_quit: false,
            wants_leave: false,
            wants_focus: false,
            offers_focus: false,
            is_typing_on: false,
            writing: Vec::new(),
            save_again: Vec::new(),
            recognized: VecDeque::new(),
            document: None,
            composition: Composition::default(),
            colors: None,
            title: String::new(),
            drafted: 0.0,
        }
    }

    /// Окно занимает место главного. У того своё название и своя рамка.
    pub(crate) fn move_to_main(&mut self) {
        self.title.clear();
        self.colors = None;
        #[cfg(not(target_os = "macos"))]
        {
            self.is_fitted = true;
        }
    }

    /// Вкладки и их документы.
    pub fn window(&self) -> &Window {
        &self.window
    }

    /// Подключаем системные элементы только к живому окну.
    pub fn new_native(
        context: &eframe::CreationContext<'_>,
        start: Start,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let app = Self::new(&context.egui_ctx, start);
        #[cfg(target_os = "macos")]
        {
            let mut app = app;
            let ctx = context.egui_ctx.clone();
            app.native = Some(ro_macos::attach(context, &app.window, move || {
                ctx.request_repaint()
            })?);
            Ok(app)
        }
        #[cfg(not(target_os = "macos"))]
        Ok(app)
    }

    /// Один кадр.
    pub fn show(&mut self, ui: &mut Ui) {
        self.show_observed(ui, |_| {});
    }

    /// Сообщает о начале каждой фазы без чтения часов в обычной сборке.
    pub fn show_observed(&mut self, ui: &mut Ui, mut enter: impl FnMut(FramePhase)) {
        enter(FramePhase::Prepare);
        let ctx = ui.ctx().clone();
        #[cfg(target_os = "macos")]
        self.system_commands(&ctx);
        #[cfg(not(target_os = "macos"))]
        {
            self.is_fitted = self.is_fitted || crate::fit::check(&ctx);
            self.take_incoming(&ctx);
        }
        self.poll_updates(&ctx);
        self.check_agent_runs();
        self.window.interface = ro_shell::Interface::from_id(&self.shared.settings.interface);
        self.window.editor_tint = self.shared.settings.editor_tint;
        self.window.formatting_marks = self.shared.settings.formatting_marks;
        self.shared.kit.fonts.update(&ctx);
        self.recolor(&ctx);
        self.hold_keys(&ctx);
        self.notice_typing(&ctx);
        for report in self.shared.jobs.finished() {
            self.stored(&ctx, report);
        }
        for report in self.jobs.finished() {
            self.submit_report(&ctx, report);
        }
        self.coedit(&ctx);
        self.check_offers(&ctx);
        self.open_next(&ctx);
        self.save_drafts(&ctx);
        if std::mem::take(&mut self.wants_leave) {
            self.quit_later();
            ctx.request_repaint();
        }
        self.watch_closing(&ctx);
        if self.is_presenting() {
            enter(FramePhase::Draw);
            if self.pdf_show.is_some() {
                self.show_pdf(ui);
                self.remember_files();
            } else {
                self.show_slides(ui);
            }
            enter(FramePhase::Apply);
            #[cfg(target_os = "macos")]
            self.sync_controls(&ctx);
            return;
        }
        let mut requests = Vec::new();
        // Пока открыт вопрос, клавиши принадлежат ему.
        if !self.is_asking() {
            self.drop_files(dropped(&ctx));
            self.take_keys(&ctx);
            if self.palette.is_none() {
                self.clipboard(&ctx);
            }
        }
        let target = self.window.active().map(ro_shell::Tab::target);
        let cancelled = self.composition.route(&ctx, target);
        if let Some(id) = cancelled
            && let Some(view) = self.views.get_mut(&id)
        {
            view.cancel_composition();
        }
        self.prepare_proof(&ctx);
        let active = self.window.active_id();
        self.window.is_shared = active.is_some_and(|id| self.agents.is_open(id));
        self.window.is_recording = active.is_some_and(|id| self.macros.is_recording(id));
        self.search();
        self.proofread();
        self.watch_papers(&ctx);
        self.typeset();
        enter(FramePhase::Draw);
        self.shared.kit.code = self.shared.settings.code_style(self.window.tints_panels());
        self.draw(ui, &mut requests);
        self.shared.settings.remember_code(self.shared.kit.code);
        self.remember_pdf_view(None);
        enter(FramePhase::Apply);
        if cancelled.is_some() {
            ctx.output_mut(|output| {
                if let Some(ime) = &mut output.ime {
                    ime.should_interrupt_composition = true;
                }
            });
        }
        for request in requests {
            self.submit(&ctx, request);
            // Панели нарисованы до правки, поэтому кадр повторяется.
            ctx.request_repaint();
        }
        self.run_held(&ctx);
        self.watch_events(&ctx);
        self.next_review();
        self.remember(&ctx);
        self.remember_files();
        self.remember_words();
        self.name_window(&ctx);
        #[cfg(target_os = "macos")]
        self.sync_controls(&ctx);
    }

    /// Отдаёт системные команды и файлы окну, в которое перешёл
    /// пользователь.
    pub(crate) fn leave_reception(&mut self) -> Reception {
        Reception {
            #[cfg(target_os = "macos")]
            native: self.native.take(),
            #[cfg(target_os = "macos")]
            open_documents: self.open_documents.take(),
            #[cfg(not(target_os = "macos"))]
            incoming: self.incoming.take(),
        }
    }

    pub(crate) fn take_reception(&mut self, reception: Reception) {
        #[cfg(target_os = "macos")]
        {
            self.native = reception.native;
            self.open_documents = reception.open_documents;
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.incoming = reception.incoming;
        }
    }

    /// Принимает файлы следующих запусков программы.
    #[cfg(not(target_os = "macos"))]
    pub fn with_incoming(mut self, ctx: &Context, listener: crate::instance::Listener) -> Self {
        let ctx = ctx.clone();
        listener.on_receive(move || ctx.request_repaint());
        self.incoming = Some(listener);
        self
    }

    /// Файлы от повторного запуска встают в общую очередь, окно выходит
    /// вперёд. Пока открыт вопрос или показ, они ждут.
    #[cfg(not(target_os = "macos"))]
    fn take_incoming(&mut self, ctx: &Context) {
        let Some(listener) = &self.incoming else {
            return;
        };
        // Закрывающееся окно отказывает: следующий запуск откроет своё окно,
        // а не отдаст файлы окну, которое вот-вот исчезнет.
        listener.set_accepting(!self.is_quitting);
        if self.is_asking() || self.is_presenting() || self.is_quitting {
            return;
        }
        let arrived = listener.pending();
        if arrived.is_empty() {
            return;
        }
        self.enqueue(arrived.into_iter().flatten().collect());
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    /// Открыто ли окно, которому принадлежат клавиши.
    pub(crate) fn is_asking(&self) -> bool {
        self.question.is_some()
            || self.printing.is_some()
            || self.details.is_some()
            || self.updates_page.is_some()
            || self.review_settings.is_some()
            || self.word_count.is_some()
            || self
                .history
                .as_ref()
                .is_some_and(crate::history::History::is_modal)
            || self.coediting.is_asking()
            || self.macros.is_running()
    }

    /// Настройки разбора для новых и открываемых документов.
    pub(crate) fn options(&self) -> OpenOptions {
        let mut options = OpenOptions::default();
        let now = spreadsheet_now(ro_host::utc_offset_minutes());
        options.environment.language = self.window.language;
        options.environment.now = now;
        options.environment.seed = now.to_bits();
        options.passwords.clone_from(&self.passwords);
        options
    }

    pub(crate) fn say(&mut self, ctx: &Context, text: String) {
        let now = ctx.input(|input| input.time);
        self.notice = Some(Notice {
            text,
            is_error: false,
            is_refusal: false,
            until: Some(now + NOTICE),
        });
    }

    pub(crate) fn complain(&mut self, reason: &str) {
        self.notice = Some(Notice {
            text: crate::dialogs::sentence(reason),
            is_error: true,
            is_refusal: false,
            until: None,
        });
    }

    /// Показывает отказ правке или снимает прежний, если правка удалась.
    /// Остальные ошибки, например о записи файла, ждут пользователя.
    pub(crate) fn answer_edit(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => self.notice = self.notice.take().filter(|known| !known.is_refusal),
            Err(reason) => {
                self.complain(&reason);
                if let Some(notice) = &mut self.notice {
                    notice.is_refusal = true;
                }
            }
        }
    }

    /// Записывает настройки в фоне, если они изменились.
    fn remember(&mut self, ctx: &Context) {
        self.shared.settings.theme = self.window.theme.id().to_owned();
        // У каждого окна свои панели. Запоминается последнее изменение.
        let panels = self.window.panels;
        if panels.outline != self.panels.outline {
            self.shared.settings.outline = panels.outline;
        }
        if panels.inspector != self.panels.inspector {
            self.shared.settings.inspector = panels.inspector;
        }
        self.panels = panels;
        let Some(folder) = self.folder.clone() else {
            return;
        };
        // После сбоя настройки записываются снова, но не чаще раза в пять
        // секунд: постоянная ошибка не должна занимать каждый кадр.
        if let Some(at) = self.shared.store_again_at {
            let now = ctx.input(|input| input.time);
            if now < at {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(at - now));
                return;
            }
            self.shared.store_again_at = None;
        }
        if self.shared.is_storing || self.shared.stored.as_ref() == Some(&self.shared.settings) {
            return;
        }
        self.shared.stored = Some(self.shared.settings.clone());
        self.shared.is_storing = true;
        let (settings, language) = (self.shared.settings.clone(), self.window.language);
        self.shared.jobs.start(
            Phrase::new("Настройки", "Settings"),
            None,
            move || Report::Settings(settings.save(&folder, language)),
        );
    }

    /// Вкладка и её вид. Вид создаётся при первом показе.
    pub(crate) fn view(&mut self, id: TabId) -> Option<&mut View> {
        let document = &self.window.tab(id)?.document;
        Some(self.views.entry(id).or_insert_with(|| View::new(document)))
    }

    fn recolor(&mut self, ctx: &Context) {
        let is_dark = ctx.system_theme() == Some(egui::Theme::Dark);
        let colors = Colors::of(self.window.theme, is_dark);
        #[cfg(target_os = "macos")]
        let accent = ro_macos::accent_color();
        #[cfg(not(target_os = "macos"))]
        let accent = None;
        if self.colors != Some((colors, accent)) {
            self.colors = Some((colors, accent));
            let colors = accent.map_or(colors, |rgb| colors.with_accent(rgb));
            self.shared.kit.colors = colors;
            apply(ctx, &colors);
            // Рамка окна следует за выбранной темой.
            let theme = match self.window.theme {
                Theme::System => egui::SystemTheme::SystemDefault,
                _ if colors.is_dark => egui::SystemTheme::Dark,
                _ => egui::SystemTheme::Light,
            };
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(theme));
        }
    }

    fn save_drafts(&mut self, ctx: &Context) {
        let Some(recovery) = &self.recovery else {
            return;
        };
        if self.window.has_unsaved() {
            ctx.request_repaint_after(Duration::from_secs_f64(DRAFT_EVERY));
        }
        let now = ctx.input(|input| input.time);
        if now - self.drafted < DRAFT_EVERY {
            return;
        }
        self.drafted = now;
        let ids: Vec<TabId> = self.window.tabs().iter().map(ro_shell::Tab::id).collect();
        let language = self.window.language;
        for id in ids {
            let job = self.window.tab_mut(id).and_then(|tab| recovery.plan(tab));
            let Some(job) = job else { continue };
            let recovery = Arc::clone(recovery);
            self.jobs
                .start(Phrase::new("Черновик", "Draft"), None, move || {
                    Report::Drafted(recovery.write(job, language))
                });
        }
    }

    fn name_window(&mut self, ctx: &Context) {
        let name = self.window.active().map(|tab| {
            let mark = if tab.document.is_dirty() { "• " } else { "" };
            format!("{mark}{} — RustOffice", tab.name)
        });
        let title = name.unwrap_or_else(|| "RustOffice".to_owned());
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        crate::landmarks::window(ctx, &self.title);
    }
}

fn dropped(ctx: &Context) -> Vec<PathBuf> {
    ctx.input(|input| {
        let files = input.raw.dropped_files.iter();
        files.map(|file| file.path().to_owned()).collect()
    })
}
