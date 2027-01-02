//! Фоновая работа окна. Поток интерфейса только принимает готовые отчёты.

use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::pin::pin;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::task::{Context as TaskContext, Poll, Wake, Waker};
use std::thread;
use std::time::Duration;

use ro_ai_local::Found;
use ro_ai_proposals::Proposal;
use ro_documents::OpenDocument;
use ro_i18n::Phrase;
use ro_pdf::{OcrLayer, PagePlace, Picture};
use ro_session::Revision;
use ro_shell::find::Match;
use ro_shell::{Loaded, Refusal, Saved, TabId, Target};
use ro_storage::Draft;
use ro_tasks::Cancel;

use crate::picture::Spot;
use crate::side;

/// Разбор вложенных документов требует больше места, чем даёт система.
const STACK: usize = 32 * 1024 * 1024;

/// Итог фоновой работы.
pub enum Report {
    /// Файлы, выбранные в системном окне.
    Picked(Vec<PathBuf>),
    /// Куда записать копию. `None` — пользователь передумал.
    Place(TabId, Option<PathBuf>),
    /// Файл, к которому вела ссылка заметки, и место в нём.
    Note(Result<crate::notes::Landing, String>),
    Opened(PathBuf, Result<Box<Loaded>, Refusal>),
    /// Чужой файл, прочитанный с другими настройками.
    Reread(Target, Result<Box<Loaded>, String>),
    Saved(TabId, Result<Saved, String>),
    Drafted(Result<(TabId, Revision), String>),
    /// Документ, собранный по шаблону.
    Template(Result<Box<(String, OpenDocument)>, String>),
    /// Название записанного шаблона.
    TemplateSaved(Result<String, String>),
    Restored(Box<Draft>, Result<Box<(String, OpenDocument)>, Refusal>),
    Recognized(Target, PagePlace, Result<OcrLayer, String>),
    /// Прочитаны сканы всего документа.
    Scanned(Target, Box<crate::scanning::Scanned>),
    /// Изображение, выбранное для вставки на страницу.
    Recording(crate::recording::Cue, Result<ro_slides::Recording, String>),
    Image(Spot, Result<Picture, String>),
    PdfImage(Box<crate::clipboard::pdf::Ready>),
    /// Файлы, страницы которых встают на это место документа.
    Pages(Target, usize, Result<Vec<crate::pages::Source>, String>),
    /// Готовая правка полей Writer.
    Fields(Target, Result<Box<ro_writer::WriterTransaction>, String>),
    /// Итог подбора параметра.
    Sought(Target, ro_sheets::Goal, Result<ro_sheets::Found, String>),
    /// Ответ запроса Power Query или модели данных.
    Analyzed(Box<crate::inspector::cells::analysis::Done>),
    /// Готовая правка книги: отчёт по сценариям или данные другой книги.
    SheetEdit(Target, Result<Box<ro_sheets::SheetsTransaction>, String>),
    RangeReady(Box<crate::inspector::cells::transform::Ready>),
    /// Макрос закончил работу: правки, `None` без правок или причина остановки.
    Ran(Box<Result<ro_automation::Outcome, crate::macros::Failed>>),
    /// Код записанных действий. `None` — повторить их не удалось.
    Recorded(TabId, Option<Box<ro_automation::Written>>),
    /// Документ со сравнением или правками двух рецензентов.
    Joined(Result<crate::joining::Joined, String>),
    /// Таблица получателей рассылки.
    Recipients(Result<Box<crate::mailing::Recipients>, String>),
    /// Страницы записаны в другие файлы. Текст сообщает итог.
    Exported(Result<String, String>),
    /// Принтеры и страницы для окна печати.
    Printing(crate::printing::Outcome),
    /// Статистика и скрытые данные для окна свойств.
    Examined(Box<crate::details::Examined>),
    /// Работа окна версий.
    History(crate::history::Outcome),
    Found(Target, String, Vec<Match>),
    /// Ошибки правописания документа.
    Misspelled(
        crate::proofer::Subject,
        Vec<ro_shell::spelling::Mistake>,
        Option<ro_markdown::code::Issue>,
    ),
    Settings(Result<(), String>),
    /// Записан личный словарь.
    Words(Result<(), String>),
    /// Записан список недавних файлов.
    Library(Result<(), String>),
    /// Ответ модели: вкладка, номер запроса и проверенное предложение.
    Answered(TabId, u64, Result<Box<Proposal>, String>),
    /// Предложение внешнего агента для вкладки.
    Offered(TabId, Box<crate::agents::Arrival>),
    /// Документ для совместной работы готов.
    Coediting(Box<crate::coediting::Outcome>),
    /// Агент уже получил ответ.
    Served,
    /// Службы ИИ, которые работают на этом компьютере.
    Services(Vec<Found>),
    /// Слова всех страниц PDF для помощника.
    Indexed(Option<Box<ro_ai_context::Pages>>),
    /// Прочитан проект LaTeX.
    Papers(Box<(crate::papers::Key, crate::papers::Read)>),
    /// Страницы LaTeX собраны.
    Typeset(Box<(crate::papers::Key, crate::typesetting::Built)>),
    Outline(side::Key, side::Items, Duration),
    /// Работа остановилась из-за ошибки в программе.
    Broken(Phrase),
}

pub struct Running {
    id: u64,
    pub title: Phrase,
    /// Работу, которую можно остановить, показывает строка состояния.
    pub cancel: Option<Cancel>,
}

pub struct Jobs {
    ctx: egui::Context,
    sender: Sender<(u64, Report)>,
    receiver: Receiver<(u64, Report)>,
    running: Vec<Running>,
    next: u64,
}

impl Jobs {
    pub fn new(ctx: egui::Context) -> Self {
        let (sender, receiver) = channel();
        Self {
            ctx,
            sender,
            receiver,
            running: Vec::new(),
            next: 0,
        }
    }

    /// Такая же очередь для другого окна.
    pub fn another(&self) -> Self {
        Self::new(self.ctx.clone())
    }

    pub fn context(&self) -> &egui::Context {
        &self.ctx
    }

    pub fn start(
        &mut self,
        title: Phrase,
        cancel: Option<Cancel>,
        work: impl FnOnce() -> Report + Send + 'static,
    ) {
        self.next += 1;
        let id = self.next;
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        let body = move || {
            // Без отчёта окно ждало бы упавшую работу бесконечно.
            let report = catch_unwind(AssertUnwindSafe(work));
            let _ = sender.send((id, report.unwrap_or(Report::Broken(title))));
            ctx.request_repaint();
        };
        let thread = thread::Builder::new().stack_size(STACK);
        match thread.name("rustoffice job".to_owned()).spawn(body) {
            Ok(_) => self.running.push(Running { id, title, cancel }),
            Err(_) => drop(self.sender.send((id, Report::Broken(title)))),
        }
    }

    /// Отчёты, пришедшие с прошлого кадра.
    pub fn finished(&mut self) -> Vec<Report> {
        let done: Vec<(u64, Report)> = self.receiver.try_iter().collect();
        self.running
            .retain(|job| done.iter().all(|(id, _)| *id != job.id));
        done.into_iter().map(|(_, report)| report).collect()
    }

    pub fn running(&self) -> &[Running] {
        &self.running
    }
}

/// Дожидается системного окна выбора файла в своём потоке. Само окно создаёт
/// поток интерфейса: так требует macOS.
pub fn wait<T>(future: impl Future<Output = T>) -> T {
    struct Unpark(thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut TaskContext::from_waker(&waker)) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_job_is_reported() {
        let mut jobs = Jobs::new(egui::Context::default());
        let title = Phrase::new("Проверка", "Check");
        jobs.start(title, None, || panic!("так и задумано"));
        jobs.start(title, None, || Report::Picked(Vec::new()));
        assert_eq!(jobs.running().len(), 2);
        let mut reports = Vec::new();
        while !jobs.running().is_empty() {
            reports.extend(jobs.finished());
            thread::yield_now();
        }
        let broken = reports
            .iter()
            .filter(|report| matches!(report, Report::Broken(_)));
        assert_eq!((broken.count(), reports.len()), (1, 2));
    }

    #[test]
    fn future_is_awaited_in_a_thread() {
        let (sender, receiver) = channel();
        let mut sent = false;
        let future = std::future::poll_fn(move |task| {
            if sent {
                return Poll::Ready(receiver.recv().unwrap());
            }
            sent = true;
            let (waker, sender) = (task.waker().clone(), sender.clone());
            thread::spawn(move || {
                sender.send(5).unwrap();
                waker.wake();
            });
            Poll::Pending
        });
        assert_eq!(wait(future), 5);
    }
}
