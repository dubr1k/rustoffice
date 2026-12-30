//! Поле ввода отдаёт текст документу до действия, которому он нужен.
//!
//! Ячейка, кегль, размеры фигуры и запись формулы попадают в документ, когда
//! поле теряет фокус. Сочетание клавиш, системное меню, закрытие окна и итог
//! фоновой работы фокус не меняют. Без этого шага Ctrl+S записал бы файл без
//! набранного, а число ушло бы в документ соседней вкладки.
//!
//! Действие ждёт два кадра. В первом поле дочитывает ввод, который пришёл
//! вместе с командой, и в конце кадра теряет фокус. Во втором оно отдаёт текст
//! своему документу, и в конце кадра действие выполняется. Клавиши, нажатые за
//! это время, придут в следующий кадр: их получит поле или новое место ввода.

#[cfg(test)]
mod tests;

use std::collections::VecDeque;

use egui::{Context, Event, Id};
use ro_shell::Command;

use crate::app::App;
use crate::assistant::Step;
use crate::jobs::Report;
use crate::keys;
use crate::request::Request;
use crate::views::View;

enum Held {
    Request(Box<Request>),
    Report(Report),
}

/// Действия, которые ждут поле, и клавиши, которые ждут действия.
#[derive(Default)]
pub(crate) struct Settling {
    held: VecDeque<Held>,
    /// Фокус уже снят, поле отдаёт текст в этом кадре.
    is_released: bool,
    /// Поле, куда вернуть ввод после сохранения.
    field: Option<Id>,
    /// Сколько ещё кадров откладывать клавиши.
    pause: u8,
    keys: Vec<Event>,
}

/// Действию нужен документ вместе с набранным или оно уводит от поля.
fn needs_text(request: &Request) -> bool {
    match request {
        Request::Command(command) => !matches!(
            command,
            Command::Edit(_)
                | Command::Copy
                | Command::Cut
                | Command::Paste
                | Command::PastePlain
                | Command::ZoomIn
                | Command::ZoomOut
                | Command::ZoomReset
                | Command::NewWindow
                | Command::MarkMistakes
                | Command::Interface(_)
                | Command::FormattingMarks
                | Command::Theme(_)
                | Command::Updates
                | Command::EditorTint
                | Command::Language(_)
        ),
        Request::Activate(_)
        | Request::CloseTab(_)
        | Request::MoveTab(..)
        | Request::Jump(_)
        | Request::ShowPaper(..)
        | Request::FollowPage(..)
        | Request::ShowSlide(_)
        | Request::RenameSection(_)
        | Request::StartShow(_)
        | Request::ReadSlides
        | Request::ToggleSlideNotes
        | Request::ToggleSlideComments
        | Request::OpenMotion
        | Request::Restore(_)
        | Request::Create(_)
        | Request::RunMacro(_)
        | Request::AllowMacros(_)
        | Request::AcceptOcr(..)
        | Request::ReplacePicture(_)
        | Request::PdfImage(_)
        | Request::InsertStamp(..)
        | Request::RecognizePages
        | Request::PreviewRange(_)
        | Request::ApplyRange(..)
        | Request::NewPresentation(..)
        | Request::Agent(crate::agents::Verdict::Accept)
        | Request::Assistant(Step::Accept | Step::ConfirmWord(..)) => true,
        _ => false,
    }
}

/// Есть ли текст, который ещё не вошёл в документ: он в поле или пришёл в этом
/// же кадре.
fn has_text(ctx: &Context) -> bool {
    ctx.text_edit_focused() || ctx.input(|input| input.events.iter().any(keys::is_text))
}

impl App {
    /// Выполняет просьбу. Если набранное ещё в поле, она ждёт [`App::run_held`].
    pub(crate) fn submit(&mut self, ctx: &Context, request: Request) {
        // Порядок сохраняется: за ожидающей просьбой ждут и следующие.
        let waits = !self.settling.held.is_empty();
        if waits || needs_text(&request) && has_text(ctx) {
            self.settling
                .held
                .push_back(Held::Request(Box::new(request)));
        } else {
            self.perform(ctx, request);
        }
    }

    /// Выполняет сочетания клавиш. Набранное перед командой в том же кадре
    /// входит в документ раньше неё, а нажатое после ждёт её итога.
    pub(crate) fn take_keys(&mut self, ctx: &Context) {
        self.macros.take_keys(ctx);
        let needs_text = |command: &Command| needs_text(&Request::Command(command.clone()));
        let taken = keys::take(ctx, needs_text);
        for command in taken.commands {
            // Набранного перед ними не было.
            match self.settling.held.is_empty() {
                true => self.run(ctx, command),
                false => self.submit(ctx, command.into()),
            }
        }
        if let Some(command) = taken.held {
            self.settling
                .held
                .push_back(Held::Request(Box::new(command.into())));
            self.settling.keys.extend(taken.later);
        }
    }

    /// Принимает итог фоновой работы. Если он уводит от поля, поле сначала
    /// отдаёт текст.
    pub(crate) fn submit_report(&mut self, ctx: &Context, report: Report) {
        let waits = !self.settling.held.is_empty() || ctx.text_edit_focused();
        if waits && self.leads_away(&report) {
            self.settling.held.push_back(Held::Report(report));
        } else {
            self.receive(ctx, report);
        }
    }

    /// Сменит ли отчёт вкладку или выделение под полем.
    fn leads_away(&self, report: &Report) -> bool {
        let active = self.window.active_id();
        match report {
            Report::Opened(_, Ok(_)) | Report::Restored(_, Ok(_)) | Report::Template(Ok(_), _) => {
                !self.is_typing_on
            }
            Report::Saved(_, Err(_)) => true,
            Report::Saved(id, Ok(saved)) => {
                let target = self.window.tab(*id).map(ro_shell::Tab::target);
                let is_quiet = active != Some(*id) && target == Some(saved.target);
                self.closing.contains(id)
                    && !(is_quiet && self.closing.len() == 1 && !self.is_quitting)
            }
            // Выделение не должно смениться, пока поле отдаёт текст.
            Report::Found(..) | Report::Misspelled(..) => !self.settling.held.is_empty(),
            Report::Image(spot, Ok(_)) => active == Some(spot.target.tab),
            Report::PdfImage(ready) => ready.changes(active),
            Report::Pages(target, _, Ok(_)) => active == Some(target.tab),
            Report::Recording(cue, Ok(_)) => active == Some(cue.target.tab),
            Report::Recognized(target, _, Ok(_)) | Report::Scanned(target, _) => {
                active == Some(target.tab)
            }
            Report::Fields(target, Ok(_)) => active == Some(target.tab),
            _ => false,
        }
    }

    /// Закрытие окна тоже ждёт поле. `true` — окно пока не закрывается.
    pub(crate) fn quit_waits_for_field(&mut self, ctx: &Context) -> bool {
        let waits = !self.settling.held.is_empty() || has_text(ctx);
        if waits {
            self.quit_later();
        }
        waits
    }

    /// Спросит о закрытии, когда дойдёт очередь: поле отдаст текст или
    /// закончится показ слайдов.
    pub(crate) fn quit_later(&mut self) {
        let is_quit = |held: &Held| matches!(held, Held::Request(command) if matches!(**command, Request::Command(Command::CloseWindow)));
        if !self.settling.held.iter().any(is_quit) {
            let quit = Request::Command(Command::CloseWindow);
            self.settling.held.push_back(Held::Request(Box::new(quit)));
        }
    }

    /// Ждут ли действия своей очереди.
    pub(crate) fn is_holding(&self) -> bool {
        !self.settling.held.is_empty()
    }

    /// Ждёт ли поле возвращения фокуса после сохранения.
    pub(crate) fn is_field_expected(&self) -> bool {
        self.settling.field.is_some()
    }

    /// Откладывает клавиши, пока действие не выполнено и его итог не показан,
    /// а затем возвращает их первыми.
    pub(crate) fn hold_keys(&mut self, ctx: &Context) {
        let settling = &mut self.settling;
        if self.macros.is_running() {
            // Ответ на событие занимает мгновения. Набранное за это время
            // получит документ, а не окно макроса.
            if self.macros.is_quiet() {
                ctx.input_mut(|input| {
                    let typed = input.events.extract_if(.., |event| keys::is_typing(event));
                    settling.keys.extend(typed);
                });
            }
            return;
        }
        if settling.pause == 0 {
            let keys = std::mem::take(&mut settling.keys);
            if !keys.is_empty() {
                ctx.input_mut(|input| drop(input.events.splice(0..0, keys)));
            }
            return;
        }
        settling.pause -= 1;
        ctx.input_mut(|input| {
            let typed = input.events.extract_if(.., |event| keys::is_typing(event));
            settling.keys.extend(typed);
        });
        ctx.request_repaint();
    }

    /// Правки из полей применяются сразу после панелей. Страницу, вкладки и
    /// кнопки в этом кадре обработают позже, поэтому текст попадает в тот
    /// объект и документ, где его набирали.
    pub(crate) fn commit_fields(&mut self, ctx: &Context, output: &mut Vec<Request>) {
        let is_commit =
            |request: &mut Request| matches!(request, Request::Commit(_) | Request::Code(_));
        let commits: Vec<_> = output.extract_if(.., is_commit).collect();
        for request in commits {
            self.perform(ctx, request);
            // Панель нарисована до правки, поэтому кадр повторяется.
            ctx.request_repaint();
        }
    }

    /// Продвигает ожидающие действия в конце кадра.
    pub(crate) fn run_held(&mut self, ctx: &Context) {
        // Пока открыт вопрос, остальные действия ждут ответа.
        if self.settling.held.is_empty() || self.is_asking() {
            return;
        }
        ctx.request_repaint();
        if !self.settling.is_released {
            let field = ctx.memory(|memory| memory.focused());
            if let Some(field) = field.filter(|_| ctx.text_edit_focused()) {
                ctx.memory_mut(|memory| memory.surrender_focus(field));
                // Поле ячейки после записи исчезает, ввод вернётся сетке.
                self.settling.field = (!self.is_entering()).then_some(field);
            }
            self.settling.is_released = true;
            self.settling.pause = 2;
            return;
        }
        self.settling.is_released = false;
        let field = self.settling.field.take();
        while !self.is_asking()
            && let Some(held) = self.settling.held.pop_front()
        {
            match held {
                Held::Request(request) => {
                    let request = *request;
                    let saves = matches!(
                        request,
                        Request::Command(
                            Command::Save
                                | Command::SaveAs
                                | Command::SaveAsTemplate
                                | Command::Export(_)
                        )
                    );
                    self.perform(ctx, request);
                    match saves {
                        true => self.return_to(ctx, field),
                        // Если действие не выбрало место ввода, им станет документ.
                        false => self.offers_focus = true,
                    }
                }
                Held::Report(report) => {
                    let place = self.window.active_id();
                    self.receive(ctx, report);
                    // Набранное для прежней вкладки не должно попасть в новую.
                    if self.window.active_id() != place {
                        self.settling.keys.clear();
                    }
                }
            }
        }
    }

    /// После сохранения набор продолжается там же.
    fn return_to(&mut self, ctx: &Context, field: Option<Id>) {
        let is_free = ctx.memory(|memory| memory.focused().is_none());
        if !is_free || self.is_asking() || self.is_entering() {
            return;
        }
        match field {
            Some(field) => ctx.memory_mut(|memory| memory.request_focus(field)),
            None => self.wants_focus = true,
        }
    }

    /// Идёт ли ввод прямо в документе: в ячейке или в имени листа.
    fn is_entering(&self) -> bool {
        let view = self.window.active_id().and_then(|id| self.views.get(&id));
        view.is_some_and(View::is_entering)
    }
}
