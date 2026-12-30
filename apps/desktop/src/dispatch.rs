//! Выполнение просьб панелей и команд каталога.

use egui::Context;
use ro_automation::Occasion;
use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::{Language, Localize, tr};
use ro_shell::find::Needle;
use ro_shell::{Action, Command, Panel, Theme, actions, blank, find, jump, spelling};

use crate::app::App;
use crate::dialogs::{Answer, Question, broken};
use crate::finder::Finder;
use crate::jobs::Report;
use crate::macros::After;
use crate::palette::Palette;
use crate::passwords::Closed;
use crate::present::Opening;
use crate::proofer::Proofer;
use crate::request::Request;
use crate::status::zoom_step;
use crate::views::View;
use crate::windows::Errand;

impl App {
    pub(crate) fn perform(&mut self, ctx: &Context, request: Request) {
        match request {
            Request::ReplacePicture(fit) => self.pick_image(Some(fit)),
            Request::PdfImage(task) => self.pdf_image(task),
            Request::InsertStamp(target, page, id) => {
                let language = self.window.language;
                let result = self.shared.stamps.insert(
                    &mut self.window,
                    target,
                    page,
                    id,
                    language,
                    &self.shared.settings.author,
                );
                self.answer_edit(result);
                self.wants_focus = true;
            }
            Request::ProcessPdf(action, pages) => {
                self.export_order(ro_shell::ExportFormat::Pdf, Some((action, pages)))
            }
            Request::RecognizePages => self.recognize_pages(true),
            Request::Command(command) => self.run(ctx, command),
            Request::Scrub(action, key) => {
                let language = self.window.language;
                if let Some(tab) = self.window.active_mut() {
                    let result =
                        actions::run_grouped(&mut tab.document, &action, language, Some(key));
                    self.answer_edit(result);
                    self.offers_focus = true;
                }
            }
            Request::Commit(action) => {
                let result = self.window.run_as(&action, &self.shared.settings.author);
                if result.is_ok()
                    && matches!(action, Action::MarkDimension(..))
                    && let Some(id) = self.window.active_id()
                    && let Some(view) = self.views.get_mut(&id).and_then(View::pdf_mut)
                {
                    // После успешного нанесения можно сразу измерять дальше
                    // с прежней калибровкой. При ошибке точки остаются.
                    view.measurement.clear();
                }
                self.answer_edit(result);
                self.offers_focus = true;
            }
            Request::Code(change) => self.change_code(&change),
            Request::Activate(id) => {
                self.window.activate(id);
                self.wants_focus = true;
            }
            Request::CloseTab(id) => self.close(ctx, id),
            Request::MoveTab(id, to) => self.ask_to_move(id, to),
            Request::Move(id, place) => self.window.reorder(id, place),
            Request::Zoom(zoom) => self.zoom(|_| zoom),
            Request::ReadSlides => self.start_show(ctx, Opening::Reading),
            Request::ReadPdfWindow => self.read_pdf_window(ctx),
            Request::WriterFit { width } => {
                if let Some(id) = self.window.active_id()
                    && let Some(View::Writer(v)) = self.views.get_mut(&id)
                {
                    if v.fits_width() == Some(width) {
                        v.clear_fit();
                    } else {
                        v.fit_page(width);
                    }
                    self.wants_focus = true;
                }
            }
            Request::FitCells | Request::FormulaBar => {
                if let Some(id) = self.window.active_id()
                    && let Some(View::Sheets(v)) = self.views.get_mut(&id)
                {
                    if matches!(request, Request::FormulaBar) {
                        v.hide_formula_bar = !v.hide_formula_bar;
                    } else {
                        v.fit_selection();
                    }
                    self.wants_focus = true;
                }
            }
            Request::MarkdownMode(mode) => {
                if let Some(id) = self.window.active_id()
                    && let Some(View::Markdown(view)) = self.views.get_mut(&id)
                {
                    view.mode = mode;
                    self.wants_focus = true;
                }
            }
            Request::LatexMode(mode) => {
                if let Some(id) = self.window.active_id()
                    && let Some(View::Latex(view, _)) = self.views.get_mut(&id)
                {
                    view.mode = mode;
                    self.wants_focus = true;
                }
            }
            Request::ToggleSlideNotes => self.toggle_slide_notes(),
            Request::ToggleSlideComments => self.toggle_slide_comments(),
            Request::OpenMotion => {
                let already = self.window.panels.shows(Panel::Inspector)
                    && self
                        .window
                        .active_id()
                        .and_then(|id| self.views.get(&id))
                        .is_some_and(|v| matches!(v, View::Slides(s) if s.shows_steps));
                if already {
                    self.window.panels.toggle(Panel::Inspector);
                } else {
                    self.window.panels.show_inspector();
                    self.inspector.open_motion();
                }
                self.wants_focus = true;
            }
            Request::FitPdf(_)
            | Request::PreviousPdfView
            | Request::Magnifier
            | Request::ComparePages => {
                if let Some(tab) = self.window.active_mut()
                    && let Some(view) = self.views.get_mut(&tab.id()).and_then(View::pdf_mut)
                {
                    match request {
                        Request::FitPdf(mode) => {
                            view.set_fit_mode((view.fit_mode() != Some(mode)).then_some(mode))
                        }
                        Request::PreviousPdfView => {
                            if let Some(zoom) = view.previous_view() {
                                tab.set_zoom(zoom);
                            }
                        }
                        Request::Magnifier => view.magnifier = !view.magnifier,
                        Request::ComparePages => view.toggle_split(),
                        _ => {}
                    }
                    self.wants_focus = true;
                    ctx.request_repaint();
                }
            }
            Request::WriterPage(at) => {
                if let Some(tab) = self.window.active_mut()
                    && let OpenDocument::Writer(opened) = &mut tab.document
                {
                    let at = opened.session.model().clamp(at);
                    opened.session.select(ro_writer::Selection::caret(at));
                    self.wants_focus = true;
                }
            }
            Request::Jump(place) => {
                if let Some(tab) = self.window.active_mut() {
                    jump(&mut tab.document, place);
                }
                self.wants_focus = true;
            }
            Request::ShowPaper(file, at) => self.show_paper(file, at),
            Request::FollowName(at) => self.follow_name(at),
            Request::FollowPage(file, at) => self.follow_page(file, at),
            Request::ShowSlide(slide) => {
                if let Some(tab) = self.window.active_mut()
                    && let OpenDocument::Slides(opened) = &mut tab.document
                {
                    let selection = ro_slides::Selection::slide(slide);
                    if *opened.session.selection() != selection {
                        opened.session.select(selection);
                    }
                }
                // Стрелки и Delete дальше относятся к слайдам.
                self.wants_focus = true;
            }
            Request::ShowPages(pages) => {
                if let Some(tab) = self.window.active_mut()
                    && let OpenDocument::Pdf(opened) = &mut tab.document
                {
                    let last = opened.session.model().pages.len().saturating_sub(1);
                    let pages = pages.start.min(last)..pages.end.min(last + 1);
                    opened.session.select(ro_pdf::Selection::of_pages(pages));
                }
                self.wants_focus = true;
            }
            Request::PickAnnotation(document, page, id) => {
                if let Some(tab) = self.window.active_mut()
                    && let Some(view) = self.views.get_mut(&tab.id()).and_then(View::pdf_mut)
                    && let OpenDocument::Pdf(opened) = &mut tab.document
                    && opened.session.id() == document
                    && let Some(sheet) = opened.session.model().pages.get(page)
                    && let Some(mark) = sheet.annotations.iter().find(|mark| mark.id == id)
                {
                    if view.pen.is_some() {
                        view.toggle_pen();
                    }
                    // Явный переход возвращает к пометке и после ручной прокрутки.
                    // Пустые страницы имеют общее происхождение, их различает номер.
                    let point = ro_pdf::Point {
                        x: mark.rect.x,
                        y: mark.rect.y,
                    };
                    let place = ro_pdf::Destination::new(sheet, Some(point));
                    if opened
                        .session
                        .model()
                        .locate(&place)
                        .is_some_and(|(at, _)| at == page)
                    {
                        view.go_to(&mut opened.session, &place);
                    }
                    opened.session.select(ro_pdf::Selection {
                        page,
                        annotation: Some(id),
                        ..Default::default()
                    });
                    self.wants_focus = true;
                }
            }
            Request::StartShow(id) => self.start_show(ctx, Opening::Custom(id)),
            Request::GoTo(target) => self.go_to(ctx, target),
            Request::GoBack => {
                if let Some(tab) = self.window.active_mut()
                    && let Some(view) = self.views.get_mut(&tab.id()).and_then(View::pdf_mut)
                    && let OpenDocument::Pdf(opened) = &mut tab.document
                {
                    view.go_back(&mut opened.session);
                }
                self.wants_focus = true;
            }
            Request::PickShape(slide, shape) => {
                if let Some(tab) = self.window.active_mut()
                    && let OpenDocument::Slides(opened) = &mut tab.document
                {
                    let selection = ro_slides::Selection::shape(slide, shape);
                    opened.session.select(selection);
                }
            }
            Request::PlayTrack(slide, shape) => {
                if let Some(tab) = self.window.active_id() {
                    self.play_recording(ctx, tab, slide, shape);
                }
            }
            Request::PlaySlide(slide) => {
                crate::popover::close(ctx);
                if let Some(tab) = self.window.active()
                    && let OpenDocument::Slides(opened) = &tab.document
                    && let Some(View::Slides(view)) = self.views.get_mut(&tab.id())
                {
                    view.play(opened.session.model(), slide);
                }
            }
            Request::TraceRoute(slide, shapes) => {
                crate::popover::close(ctx);
                if let Some(tab) = self.window.active()
                    && let Some(View::Slides(view)) = self.views.get_mut(&tab.id())
                {
                    view.trace(slide, shapes);
                }
            }
            Request::CopySection(section) => {
                let language = self.window.language;
                if let Some(tab) = self.window.active()
                    && let OpenDocument::Slides(opened) = &tab.document
                    && let Some(range) = opened.session.model().section_range(section)
                    && let Some(clip) =
                        actions::copy_selection(&tab.document, Some(&range.collect()), language)
                {
                    self.shared.board.put(ctx, clip);
                }
                self.wants_focus = true;
            }
            Request::RenameSection(section) => self.rename_section(Some(section)),
            Request::Select(place) => {
                if let Some(tab) = self.window.active_mut() {
                    find::select(&mut tab.document, &place);
                }
            }
            Request::Replace {
                places,
                needle,
                with,
            } => self.replace(ctx, &places, Needle::Text(&needle), &with),
            Request::Correct { places, word, with } => {
                self.replace(ctx, &places, Needle::Word(&word), &with);
            }
            Request::SkipWord(word) => self.shared.kit.proof.skip(&word),
            Request::LearnWord(word) => self.shared.kit.proof.learn(&word),
            Request::ForgetWord(word) => self.shared.kit.proof.unlearn(&word),
            Request::OpenFile(path) => self.enqueue(vec![path]),
            Request::Library(edit) => self.edit_library(&edit),
            Request::Create(origin) => self.create_from(origin, None),
            Request::DeleteTemplate(path) => self.ask(ctx, Question::DeleteTemplate(path)),
            Request::PickRecipients => self.pick_recipients(),
            Request::ReadRecipients(id, path, sheet) => self.read_recipients(id, path, sheet),
            Request::RunMacro(launch) => self.ask_to_run(ctx, launch),
            Request::AllowMacros(id) => self.allow_macros(ctx, id),
            Request::CellDoubled(id, key) => {
                let occasion = Occasion::DoubleClicked(key.sheet, key.cell);
                if !self.announce(ctx, id, occasion, After::Enter(id)) {
                    self.go_on(ctx, After::Enter(id), "", false);
                }
            }
            Request::SeekGoal(goal) => self.seek_goal(goal),
            Request::ReportScenarios(sheet, results) => self.report_scenarios(sheet, results),
            Request::PreviewRange(query) => self.preview_range(*query),
            Request::ApplyRange(target, edit) => self.sheet_edited(&target, Ok(edit)),
            Request::SendOut(recipients, is_pdf) => self.send_out(recipients, is_pdf),
            Request::UseBook(request) => self.use_book(request),
            Request::Reread(table) => self.reread(table),
            Request::Restore(ids) => self.recover_selected(ctx, ids),
            Request::Discard(draft) => self.ask(ctx, Question::DiscardDraft(Box::new(draft))),
            Request::AcceptOcr(page, layer) => self.accept_text(page, layer),
            Request::Stop(index) => {
                let job = self.jobs.running().get(index);
                if let Some(cancel) = job.and_then(|job| job.cancel.as_ref()) {
                    cancel.cancel();
                }
            }
            Request::OpenLink(address) => self.open_link(ctx, address),
            Request::Assistant(step) => self.assist(ctx, step),
            Request::NewPresentation(source, brief) => {
                if self.window.active_id() != Some(source) {
                    return;
                }
                if let Some(template) = brief.template {
                    self.create_from(crate::templates::Origin::Ready(template), Some(brief));
                } else if let Some(id) = self.create(DocumentKind::Slides) {
                    self.agents.prepare_presentation(id, brief);
                }
            }
            Request::LaunchAgent(tab, agent) => self.launch_agent(ctx, tab, *agent),
            Request::StopAgent(tab) => self.stop_agent(tab),
            Request::Agent(verdict) => self.judge(ctx, verdict),
            Request::FocusDocument => self.wants_focus = true,
            Request::ReadPdf { spread } => self.read_pdf(ctx, spread),
        }
    }

    pub(crate) fn run(&mut self, ctx: &Context, command: Command) {
        if command == Command::Edit(Action::SelectAll)
            && let Some(tab) = self.window.active_mut()
            && let Some(View::Slides(view)) = self.views.get_mut(&tab.id())
            && view.is_sorting()
            && let OpenDocument::Slides(opened) = &mut tab.document
        {
            view.select_visible_slides(&mut opened.session);
            self.wants_focus = true;
            return;
        }
        if !command.is_available(self.window.active().map(|tab| &tab.document)) {
            return;
        }
        match command {
            Command::New(kind) => {
                self.create(kind);
            }
            Command::Open => self.pick_files(),
            Command::Save => self.save_active(ctx),
            Command::SaveAs => {
                if let Some(id) = self.window.active_id() {
                    self.settle(id);
                    self.pick_place(ctx, id);
                }
            }
            Command::SaveAsTemplate => {
                if let Some(id) = self.window.active_id() {
                    self.settle(id);
                    self.save_template(id);
                }
            }
            Command::Export(format) => self.export_as(format),
            Command::Print => {
                let id = self.window.active_id();
                if !id.is_some_and(|id| self.announce(ctx, id, Occasion::Print, After::Print)) {
                    self.start_printing();
                }
            }
            Command::Properties => self.show_properties(),
            Command::Versions => self.show_history(),
            Command::EditJournal => self.show_journal(),
            Command::ReviewSettings => {
                self.review_settings =
                    Some(crate::review::Settings::new(&self.shared.settings.author))
            }
            Command::ReviewTools => {
                let panels = &mut self.window.panels;
                panels.review = !panels.review || panels.focus;
                panels.focus = false;
                if !panels.review {
                    panels.discussion = false;
                }
                self.wants_focus = true;
            }
            Command::Discussion => {
                let panels = &mut self.window.panels;
                panels.discussion = !panels.discussion || panels.focus;
                panels.versions = false;
                panels.focus = false;
                self.wants_focus = true;
            }
            Command::Coedit => self.show_coediting(),
            Command::JoinCoediting => self.ask_invite(),
            Command::Password => {
                if let Some(id) = self.window.active_id() {
                    self.ask(ctx, Question::Protect(id));
                }
            }
            Command::JoinFile(kind) => self.join_file(kind),
            Command::Close => {
                if let Some(id) = self.window.active_id() {
                    self.close(ctx, id);
                }
            }
            Command::NewWindow => self.errands.push(Errand::Open),
            Command::MoveTab => {
                if let Some(id) = self.window.active_id() {
                    self.ask_to_move(id, None);
                }
            }
            Command::Quit if !self.neighbours.is_empty() => self.errands.push(Errand::Quit),
            Command::CloseWindow | Command::Quit => {
                if self.may_quit(ctx) {
                    self.quit(ctx);
                }
            }
            Command::NextTab => self.cycle(1),
            Command::PreviousTab => self.cycle(-1),
            Command::Copy => drop(self.copy(ctx)),
            Command::Cut => self.cut(ctx),
            Command::Paste => self.request_paste(ctx, false),
            Command::PastePlain => self.request_paste(ctx, true),
            Command::Find => {
                self.proofer = None;
                self.finder.get_or_insert_with(Finder::default).focus();
            }
            Command::WordCount => self.open_word_count(),
            Command::Spelling => {
                self.finder = None;
                self.proofer = Some(Proofer::default());
            }
            Command::FollowName => self.follow_caret(),
            Command::ShowPages => self.toggle_pages(),
            Command::MarkMistakes => self.shared.settings.marks_mistakes ^= true,
            Command::Palette => {
                crate::popover::close(ctx);
                self.palette = match self.palette {
                    Some(_) => None,
                    None => Some(Palette::default()),
                }
            }
            Command::ZoomIn => self.zoom(|zoom| zoom_step(zoom, true)),
            Command::ZoomOut => self.zoom(|zoom| zoom_step(zoom, false)),
            Command::ZoomReset => self.zoom(|_| 1.0),
            Command::Toggle(panel) => self.toggle(ctx, panel),
            Command::ShareWithAgents => self.share_with_agents(ctx),
            Command::RecordMacro => self.record_macro(ctx),
            Command::Focus => {
                self.window.panels.focus =
                    self.window.active_id().is_some() && !self.window.panels.focus;
                if self.window.panels.focus {
                    self.finder = None;
                    self.proofer = None;
                }
                self.wants_focus = true;
            }
            Command::Interface(mode) => {
                self.window.interface = mode;
                self.shared.settings.interface = mode.id().to_owned();
            }
            Command::FormattingMarks => {
                self.shared.settings.formatting_marks ^= true;
                self.window.formatting_marks = self.shared.settings.formatting_marks;
                self.wants_focus = true;
            }
            Command::Theme(theme) => self.set_theme(theme),
            Command::Updates => self.updates_page = Some(crate::updates::Page::Latest),
            Command::EditorTint => {
                self.shared.settings.editor_tint ^= true;
                self.window.editor_tint = self.shared.settings.editor_tint;
            }
            Command::Language(language) => self.set_language(language),
            Command::StartShow => self.start_show(ctx, Opening::First),
            Command::StartShowHere => self.start_show(ctx, Opening::Current),
            Command::Rehearse => self.start_show(ctx, Opening::Rehearsal),
            Command::RecordShow => self.ask(ctx, Question::RecordShow),
            Command::SetUpShow => {
                self.window.panels.show_inspector();
                self.inspector.set_up_show();
            }
            Command::StartPresenter => self.start_show(ctx, Opening::Presenter),
            Command::Pen => self.toggle_pen(),
            Command::EditPage => self.toggle_content(),
            Command::Redact => self.ask_redact(ctx),
            Command::Recognize => self.recognize(),
            Command::RecognizeAll => self.recognize_pages(false),
            Command::InsertPages => self.pick_pages(),
            Command::ExtractPages => self.extract_pages(),
            Command::SplitPages => self.split_pages(),
            Command::InsertImage => self.pick_image(None),
            Command::ReplaceImage => self.pick_image(Some(Default::default())),
            Command::InsertRecording => self.pick_recording(),
            Command::EditLink => {
                self.window.panels.show_inspector();
                let active = self.window.active();
                let is_book =
                    active.is_some_and(|tab| matches!(tab.document, OpenDocument::Sheets(_)));
                self.inspector.edit_link(is_book);
            }
            Command::EditBookmark => {
                self.window.panels.show_inspector();
                self.inspector.edit_bookmark();
            }
            Command::EditReference => {
                self.window.panels.show_inspector();
                self.inspector.edit_reference();
            }
            Command::EditIndex => {
                self.window.panels.show_inspector();
                self.inspector.edit_index();
            }
            Command::EditSources => {
                self.window.panels.show_inspector();
                self.inspector.edit_sources();
            }
            Command::EditMailing => {
                self.window.panels.show_inspector();
                self.inspector.edit_mailing();
            }
            Command::EditProtection => {
                self.window.panels.show_inspector();
                self.inspector.edit_protection();
            }
            Command::EditNote(kind) => {
                self.window.panels.show_inspector();
                self.inspector.edit_note(kind);
            }
            Command::InsertEquation => {
                self.window.panels.show_inspector();
                if let Some(tab) = self.window.active() {
                    self.inspector.insert_equation(tab.document.id());
                }
            }
            Command::NewStyle => {
                self.window.panels.show_inspector();
                self.inspector.new_style();
            }
            Command::AddComment => {
                self.window.panels.discussion = true;
                self.window.panels.versions = false;
                self.window.panels.focus = false;
                if let Some(tab) = self.window.active() {
                    self.inspector.add_comment(tab.document.id());
                    self.wants_focus = false;
                }
            }
            Command::Review(kind) => self.review(kind),
            Command::WhatIf => {
                self.window.panels.show_inspector();
                self.inspector.what_if();
            }
            Command::ExternalData => {
                self.window.panels.show_inspector();
                self.inspector.external_data();
            }
            Command::ProtectSheet => {
                self.window.panels.show_inspector();
                self.inspector.protect_sheet();
            }
            Command::FilterRule => {
                self.window.panels.show_inspector();
                self.inspector.filter_rule();
            }
            Command::RenameSheet => self.sheet_input(false),
            Command::FilterCalendar => self.sheet_input(true),
            Command::Edit(Action::Sort { descending }) => self.sort(ctx, descending),
            Command::Edit(Action::Fields(edit)) => self.edit_fields(edit),
            Command::RenameSection => self.rename_section(None),
            Command::SortSlides => self.sort_slides(),
            Command::EditMaster => self.edit_master(),
            Command::Edit(action) => {
                self.edit(&action);
                // Новой секции сразу дают название. Видно его в сортировщике.
                if action == Action::from(actions::SlideAction::AddSection) {
                    self.rename_section(None);
                }
                // Новую надпись сразу набирают, поле для неё — на панели.
                if action == Action::Annotate(ro_pdf::AnnotationKind::Note)
                    && self.window.panels.review
                {
                    self.window.panels.versions = false;
                    self.window.panels.discussion = true;
                    self.inspector.write_text();
                    self.wants_focus = false;
                } else if action == Action::Annotate(ro_pdf::AnnotationKind::TextBox) {
                    self.window.panels.show_inspector();
                    self.inspector.write_text();
                    self.wants_focus = false;
                }
            }
        }
    }

    /// Начинает или заканчивает правку содержимого страницы PDF.
    fn toggle_content(&mut self) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let view = self.views.get_mut(&tab.id()).and_then(View::pdf_mut);
        if let (Some(view), OpenDocument::Pdf(opened)) = (view, &tab.document) {
            view.toggle_content(&opened.session);
            if view.is_editing_content() {
                self.window.panels.show_inspector();
            }
        }
        self.wants_focus = true;
    }

    /// Берёт или откладывает перо. Его цвет и толщина — на панели свойств.
    fn toggle_pen(&mut self) {
        let id = self.window.active_id();
        let view = id.and_then(|id| self.views.get_mut(&id));
        if let Some(view) = view.and_then(View::pdf_mut) {
            view.toggle_pen();
            if view.pen.is_some() {
                self.window.panels.show_inspector();
            }
        }
        self.wants_focus = true;
    }

    /// Область выбирает программа, поэтому окно называет её адрес.
    fn sort(&mut self, ctx: &Context, descending: bool) {
        let language = self.window.language;
        let summary = self
            .window
            .active()
            .and_then(|tab| actions::sort_summary(&tab.document, descending, language));
        let result = self.window.run(&Action::Sort { descending });
        let summary = summary.filter(|_| result.is_ok());
        self.answer_edit(result);
        if let Some(text) = summary {
            self.say(ctx, text);
        }
        self.wants_focus = true;
    }

    pub(crate) fn edit(&mut self, action: &Action) {
        self.show_markup_for(action);
        let old_transition = self.window.active().and_then(|tab| match &tab.document {
            OpenDocument::Slides(opened) => opened
                .session
                .model()
                .slide(opened.session.selection().slide)
                .ok()
                .and_then(|s| s.transition.as_ref().and_then(|t| t.kind)),
            _ => None,
        });
        let result = self.window.run_as(action, &self.shared.settings.author);
        let previews_slide = result.is_ok()
            && match action {
                Action::Slide(actions::SlideAction::AddEffect(..)) => true,
                Action::Slide(actions::SlideAction::Transition(Some(next), false)) => {
                    next.kind.is_some() && next.kind != old_transition
                }
                _ => false,
            };
        if previews_slide
            && let Some(tab) = self.window.active()
            && let OpenDocument::Slides(opened) = &tab.document
            && let slide = opened.session.selection().slide
            && !slide.is_page()
            && let Some(View::Slides(view)) = self.views.get_mut(&tab.id())
        {
            view.play(opened.session.model(), slide);
        }
        self.answer_edit(result);
        self.wants_focus = true;
    }

    fn sort_slides(&mut self) {
        let Some(tab) = self.window.active_mut() else {
            return;
        };
        if let (Some(View::Slides(view)), OpenDocument::Slides(opened)) =
            (self.views.get_mut(&tab.id()), &mut tab.document)
        {
            view.set_sorting(!view.is_sorting(), &mut opened.session);
            self.wants_focus = true;
        }
    }

    /// Переходит от слайда к его макету и обратно.
    fn edit_master(&mut self) {
        let Some(tab) = self.window.active_mut() else {
            return;
        };
        if let (Some(View::Slides(view)), OpenDocument::Slides(opened)) =
            (self.views.get_mut(&tab.id()), &mut tab.document)
        {
            let session = &mut opened.session;
            view.set_sorting(false, session);
            let next = session.model().counterpart(session.selection().slide);
            session.select(next.map(ro_slides::Selection::slide).unwrap_or_default());
            self.wants_focus = true;
        }
    }

    /// Название правят в заголовке секции, поэтому клавиатура остаётся у него.
    fn rename_section(&mut self, section: Option<usize>) {
        let Some(tab) = self.window.active_mut() else {
            return;
        };
        if let (Some(View::Slides(view)), OpenDocument::Slides(opened)) =
            (self.views.get_mut(&tab.id()), &mut tab.document)
        {
            view.rename_section(section, &mut opened.session);
            self.wants_focus = !view.is_renaming();
        }
    }

    /// Поле ввода открывается на вкладке листа, поэтому клавиатура остаётся у неё.
    fn sheet_input(&mut self, calendar: bool) {
        let Some(tab) = self.window.active() else {
            return;
        };
        if let (Some(View::Sheets(view)), OpenDocument::Sheets(opened)) =
            (self.views.get_mut(&tab.id()), &tab.document)
        {
            if calendar {
                view.filter_calendar(&opened.session);
            } else {
                view.rename_sheet(&opened.session);
            }
            self.wants_focus = false;
        }
    }

    fn create(&mut self, kind: DocumentKind) -> Option<ro_shell::TabId> {
        match blank(kind, &self.options()) {
            Ok((name, document)) => {
                let id = self.window.open(name, None, document);
                self.wants_focus = true;
                Some(id)
            }
            Err(reason) => {
                self.complain(&reason);
                None
            }
        }
    }

    fn cycle(&mut self, step: isize) {
        self.window.cycle(step);
        self.wants_focus = true;
    }

    fn zoom(&mut self, change: impl Fn(f32) -> f32) {
        self.zoom_at(change, None);
    }

    pub(crate) fn zoom_at(&mut self, change: impl Fn(f32) -> f32, cursor: Option<egui::Pos2>) {
        if let Some(tab) = self.window.active_mut() {
            if let Some(View::Slides(slides)) = self.views.get_mut(&tab.id())
                && slides.is_sorting()
            {
                slides.set_sorter_zoom(change(slides.sorter_zoom()));
                return;
            }
            if let Some(view) = self.views.get_mut(&tab.id()) {
                let fit = match &*view {
                    View::Pdf(v, _) => v.fitted_zoom(),
                    View::Writer(v) => v.fitted_zoom(),
                    View::Sheets(v) => v.fitted_zoom(),
                    _ => None,
                };
                let current = fit.unwrap_or(tab.zoom());
                let next = change(current);
                // Подгонка может выйти за пределы ручного масштаба. Жест
                // уменьшения не должен увеличивать лист до нижнего предела.
                if (current < 0.25 && next <= current) || (current > 4. && next >= current) {
                    return;
                }
                match view {
                    View::Pdf(v, _) => v.manual_zoom(cursor),
                    View::Writer(v) => v.clear_fit(),
                    View::Sheets(v) => v.clear_fit(),
                    _ => {}
                }
                tab.set_zoom(next);
                return;
            }
            tab.set_zoom(change(tab.zoom()));
        }
    }

    /// Выделение и фокус документа при показе панели не меняются.
    fn toggle(&mut self, ctx: &egui::Context, panel: Panel) {
        let panels = &mut self.window.panels;
        // На узком экране явный вызов навигации должен раскрывать её с первого нажатия.
        if panel == Panel::Outline && !crate::side::visible(*panels, ctx.content_rect().width()) {
            if crate::side::narrow(ctx.content_rect().width()) {
                panels.inspector = false;
                panels.assistant = false;
                panels.versions = false;
            }
            panels.focus = false;
            panels.outline = true;
        } else {
            panels.toggle(panel);
        }
        self.wants_focus = true;
    }

    fn set_theme(&mut self, theme: Theme) {
        self.window.theme = theme;
    }

    fn set_language(&mut self, language: Language) {
        self.window.language = language;
        self.shared.kit.language = language;
        self.shared.settings.language = Some(language.tag().to_owned());
    }

    /// Поиск идёт в фоне по снимку документа.
    pub(crate) fn search(&mut self) {
        let (Some(finder), Some(tab)) = (&mut self.finder, self.window.active()) else {
            return;
        };
        let Some((target, query)) = finder.wanted(tab) else {
            return;
        };
        let (document, language) = (tab.document.clone(), self.window.language);
        let title = ro_i18n::Phrase::new("Поиск", "Search");
        self.jobs.start(title, None, move || {
            let places = find::find(&document, &query, language);
            Report::Found(target, query, places)
        });
    }

    /// Проверка правописания идёт в фоне по снимку документа.
    pub(crate) fn proofread(&mut self) {
        let (Some(proofer), Some(tab)) = (&mut self.proofer, self.window.active()) else {
            return;
        };
        let proof = &self.shared.kit.proof;
        let Some(key) = proofer.wanted(tab, proof.version) else {
            return;
        };
        let (document, accepted) = (tab.document.clone(), proof.accepted());
        let title = ro_i18n::Phrase::new("Правописание", "Spelling");
        self.jobs.start(title, None, move || {
            let issue = match &document {
                ro_documents::OpenDocument::Markdown(opened) => {
                    ro_markdown::code::first_issue(opened.session.model())
                }
                _ => None,
            };
            Report::Misspelled(key, spelling::mistakes(&document, &accepted), issue)
        });
    }

    fn replace(&mut self, ctx: &Context, places: &[find::Match], needle: Needle<'_>, with: &str) {
        let language = self.window.language;
        let Some(tab) = self.window.active_mut() else {
            return;
        };
        match find::replace(&mut tab.document, places, needle, with, language) {
            Ok(count) if places.len() > 1 => {
                let text = tr!(language, "Замен: {count}.", "Replacements: {count}.");
                self.say(ctx, text);
            }
            Ok(_) => {}
            Err(reason) => self.complain(&reason),
        }
    }

    pub(crate) fn answer(&mut self, ctx: &Context, question: Question, answer: Answer) {
        match (question, answer) {
            (Question::Close(id), Answer::Save) => {
                self.closing.push(id);
                self.save_next(ctx);
            }
            (Question::Close(id), Answer::Drop) => self.forget(id),
            (Question::Unfinished(Some(id), _), Answer::Drop) => {
                self.abandon(id);
                self.close(ctx, id);
            }
            (Question::Unfinished(None, _), Answer::Drop) => {
                let ids: Vec<_> = self.window.tabs().iter().map(ro_shell::Tab::id).collect();
                ids.into_iter().for_each(|id| self.abandon(id));
                if self.may_quit(ctx) {
                    self.quit(ctx);
                }
            }
            (Question::Quit, Answer::Save) => {
                self.is_quitting = true;
                let tabs = self.window.tabs().iter();
                let tabs = tabs.filter(|tab| tab.document.is_dirty());
                self.closing = tabs.map(ro_shell::Tab::id).collect();
                self.save_next(ctx);
            }
            (Question::Quit, Answer::Drop) => {
                let ids: Vec<_> = self.window.tabs().iter().map(ro_shell::Tab::id).collect();
                ids.into_iter().for_each(|id| self.forget(id));
                self.quit(ctx);
            }
            (Question::Signed(id), Answer::Save) => self.save(ctx, id, true),
            (Question::Signed(id) | Question::NotSaved(id, _), Answer::SaveCopy) => {
                self.pick_place(ctx, id);
            }
            (Question::Link(address), Answer::Open) => {
                if ro_host::open_link(&address).is_err() {
                    let language = self.window.language;
                    self.complain(language.pick(
                        "не удалось открыть ссылку в браузере",
                        "could not open the link in a browser",
                    ));
                }
            }
            (Question::Unlock { closed, .. }, Answer::Password(password)) => {
                self.unlock(closed, &password);
            }
            (Question::Unlock { .. }, _) => self.landing = None,
            (Question::Protect(id), Answer::Password(password)) => {
                self.protect(ctx, id, Some(&password));
            }
            (Question::Protect(id), Answer::Drop) => self.protect(ctx, id, None),
            (Question::Protect(_), _) => {}
            (Question::Pages(choice), Answer::Open) => self.place_pages(*choice),
            (Question::Pages(_), _) => {}
            (Question::RecordShow, Answer::Open) => self.start_show(ctx, Opening::Recording),
            (Question::Takes(tab, takes), Answer::Save) => self.keep_takes(tab, *takes),
            (Question::Redact(tab, _), Answer::SaveCopy) => self.redact(tab, false),
            (Question::Redact(tab, _), Answer::WhiteCopy) => self.redact(tab, true),
            (Question::RecordShow | Question::Takes(..) | Question::Redact(..), _) => {}
            (Question::RunMacro(launch), Answer::Open) => self.trust_and_run(ctx, launch),
            (Question::RunMacro(_), _) => {}
            (Question::DiscardDraft(draft), Answer::Drop) => self.discard_draft(&draft),
            (Question::DeleteTemplate(path), Answer::Drop) => self.delete_template(&path),
            (Question::Link(address), Answer::CopyLink) => ctx.copy_text(address),
            // Отмена останавливает и закрытие программы.
            _ => self.keep_open(),
        }
    }

    pub(crate) fn receive(&mut self, ctx: &Context, report: Report) {
        let language = self.window.language;
        match report {
            Report::Picked(paths) => self.enqueue(paths),
            Report::Place(id, Some(path)) => self.save_copy(id, path),
            Report::Place(_, None) => self.keep_open(),
            Report::Opened(path, result) => self.opened(ctx, path, result),
            Report::Reread(target, result) => self.read_again(&target, result),
            Report::Note(result) => self.note_found(result),
            Report::Saved(id, result) => self.saved(ctx, id, result),
            Report::Drafted(Ok((id, revision))) => {
                if let Some(tab) = self.window.tab_mut(id) {
                    tab.drafted(revision);
                }
            }
            Report::Drafted(Err(reason)) => self.complain(&reason),
            Report::Settings(_) | Report::Library(_) | Report::Words(_) => self.stored(ctx, report),
            Report::Template(result, brief) => self.created(result, brief),
            Report::TemplateSaved(result) => self.template_saved(ctx, result),
            Report::Restored(draft, result) => {
                self.is_opening = false;
                match result {
                    Ok(restored) => {
                        let (name, document) = *restored;
                        let id = self.place(name, None, document);
                        if let Some(tab) = self.window.tab_mut(id) {
                            tab.attach_draft(&draft);
                        }
                        self.shared.drafts.retain(|other| other.id != draft.id);
                        self.unlocking = None;
                    }
                    Err(refusal) => self.refused(ctx, Closed::Draft(draft), refusal),
                }
            }
            Report::Scanned(target, scanned) => self.scanned(ctx, &target, *scanned),
            Report::Recognized(target, page, result) => self.recognized(ctx, target, page, result),
            Report::Pages(target, at, result) => self.choose_pages(ctx, target, at, result),
            Report::Fields(target, result) => self.fields_ready(&target, result),
            Report::Sought(target, goal, result) => self.goal_found(ctx, &target, goal, result),
            Report::SheetEdit(target, result) => self.sheet_edited(&target, result),
            Report::RangeReady(ready) if ready.is_local() => self.assistant.ranges.receive(*ready),
            Report::RangeReady(ready) => self.inspector.range_ready(*ready),
            Report::Ran(done) => self.macro_done(ctx, *done),
            Report::Recorded(tab, written) => self.macro_recorded(ctx, tab, written.as_deref()),
            Report::Joined(result) => self.joined(result),
            Report::Coediting(outcome) => self.coediting_ready(ctx, *outcome),
            Report::Recipients(result) => self.recipients_ready(result),
            Report::Exported(Ok(text)) => self.say(ctx, text),
            Report::Exported(Err(reason)) => self.complain(&reason),
            Report::Printing(outcome) => self.printing_report(ctx, outcome),
            Report::Examined(found) => self.examined(*found),
            Report::History(outcome) => self.history_report(ctx, outcome),
            Report::Image(spot, result) => self.place_image(spot, result),
            Report::PdfImage(ready) => self.pdf_image_ready(ctx, *ready),
            Report::Recording(cue, result) => self.place_recording(&cue, result),
            Report::Answered(id, number, result) => self.answered(ctx, id, number, result),
            Report::Offered(id, arrival) => self.offered(ctx, id, *arrival),
            Report::Served => {}
            Report::Services(found) => self.assistant.services(found),
            Report::Indexed(pages) => self.assistant.indexed(pages),
            Report::Found(target, query, places) => {
                let finder = self.finder.as_mut();
                let next = finder.and_then(|finder| finder.found(target, query, places));
                // Пока правят размер или ячейку, выделение не уходит из-под поля.
                let is_searching = self
                    .finder
                    .as_ref()
                    .is_some_and(|finder| finder.is_used(ctx));
                let next = next.filter(|_| is_searching || !ctx.text_edit_focused());
                if let (Some(place), Some(tab)) = (next, self.window.active_mut())
                    && tab.target() == target
                {
                    find::select(&mut tab.document, &place);
                }
            }
            Report::Misspelled(key, mistakes, issue) => {
                let proofer = self.proofer.as_mut();
                let next = proofer.and_then(|proofer| proofer.found(key, mistakes, issue));
                if let (Some(mistake), Some(tab)) = (next, self.window.active_mut())
                    && tab.target() == key.0
                {
                    find::select(&mut tab.document, &mistake.place);
                }
            }
            Report::Papers(read) => {
                let (key, read) = *read;
                self.papers_read(key, read);
            }
            Report::Typeset(built) => {
                let (key, built) = *built;
                self.typeset_done(key, built);
            }
            Report::Outline(key, items, cost) => self.side.receive(key, items, cost),
            Report::Broken(title) => {
                self.complain(&broken(language, title.get(language)));
                // Остановиться могло и открытие файла: очередь идёт дальше.
                self.is_opening = false;
                // Какая запись остановилась, неизвестно. Следующей она мешать не
                // должна.
                self.writing.clear();
                self.macro_lost(title);
                self.inspector.range_job_failed(title);
                self.assistant.ranges.job_failed(title);
                self.save_again.clear();
                self.assistant.recover(language);
                self.keep_open();
            }
        }
    }

    /// Итог записи настроек или списка файлов.
    pub(crate) fn stored(&mut self, ctx: &Context, report: Report) {
        let result = match report {
            Report::Settings(result) => {
                self.shared.is_storing = false;
                if result.is_err() {
                    // Запись повторится: сбой бывает временным, например файл
                    // настроек держит антивирус.
                    self.shared.stored = None;
                    self.shared.store_again_at = Some(ctx.input(|input| input.time) + 5.0);
                }
                result
            }
            Report::Library(result) => {
                self.shared.is_storing_files = false;
                result
            }
            Report::Words(result) => {
                self.shared.is_storing_words = false;
                result
            }
            Report::Broken(title) => {
                // Какая запись остановилась, неизвестно.
                self.shared.is_storing = false;
                self.shared.is_storing_files = false;
                self.shared.is_storing_words = false;
                let language = self.window.language;
                Err(broken(language, title.get(language)))
            }
            _ => Ok(()),
        };
        if let Err(reason) = result {
            self.complain(&reason);
        }
    }

    /// Переход внутри файла выполняется сразу, адрес в сети — после вопроса.
    fn go_to(&mut self, ctx: &Context, target: ro_pdf::LinkTarget) {
        let place = match target {
            ro_pdf::LinkTarget::Place(place) => place,
            ro_pdf::LinkTarget::Web(address) => return self.ask(ctx, Question::Link(address)),
            ro_pdf::LinkTarget::Blocked => {
                return self.complain(crate::views::blocked(self.shared.kit.language));
            }
        };
        if let Some(tab) = self.window.active_mut()
            && let Some(view) = self.views.get_mut(&tab.id()).and_then(View::pdf_mut)
            && let OpenDocument::Pdf(opened) = &mut tab.document
        {
            view.go_to(&mut opened.session, &place);
        }
        self.wants_focus = true;
    }

    pub(crate) fn accept_text(&mut self, page: usize, layer: ro_pdf::OcrLayer) {
        let language = self.window.language;
        let Some(tab) = self.window.active_mut() else {
            return;
        };
        let OpenDocument::Pdf(opened) = &mut tab.document else {
            return;
        };
        let edit = opened.session.model().accept_ocr(page, layer);
        let result = edit.and_then(|edit| opened.session.commit(edit));
        if let Err(error) = result {
            self.complain(&error.localize(language));
        }
    }
}
