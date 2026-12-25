//! Итоги фоновой работы приходят посреди набора. Настоящее время записи и
//! открытия тест не угадает, поэтому отчёты он присылает сам.

use std::path::{Path, PathBuf};

use egui::{Event, ImeEvent, Key, Modifiers};
use ro_calc::{Cell, CellKey, Value};
use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::{Language, Phrase};
use ro_shell::{TabId, blank, load};
use ro_stage::{Stage, click, key, text};

use crate::app::{App, Start};
use crate::dialogs::{Answer, Question};
use crate::jobs::Report;

struct Desk {
    stage: Stage,
    app: App,
}

fn report(name: &str) -> PathBuf {
    let folder = "../../fixtures/synthetic/monthly-report/ru";
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(folder);
    path.join(name)
}

impl Desk {
    fn new() -> Self {
        let mut stage = Stage::new(1280.0, 800.0);
        let start = Start {
            folder: None,
            language: Language::Russian,
            files: Vec::new(),
            has_system_clipboard: false,
        };
        let app = App::new(&stage.ctx, start);
        stage.frame(Vec::new(), |_| {});
        Self { stage, app }
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.stage.frame(events, |ui| self.app.show(ui));
    }

    fn send(&mut self, events: Vec<Event>) {
        self.frame(events);
        self.frame(Vec::new());
        self.frame(Vec::new());
    }

    fn click_on(&mut self, label: &str) {
        let found = self.stage.find(label);
        let rect = found.unwrap_or_else(|| panic!("нет «{label}»:\n{}", self.stage.text()));
        self.send(click(rect.center().x, rect.center().y));
    }

    /// Новая книга. Клавиатура у сетки.
    fn book(&mut self) -> TabId {
        let (name, document) = blank(DocumentKind::Sheets, &self.app.options()).unwrap();
        let id = self.app.window.open(name, None, document);
        self.app.wants_focus = true;
        self.send(Vec::new());
        id
    }

    /// Презентация отчёта с выбранным заголовком.
    fn deck(&mut self) -> TabId {
        let path = report("deck.pptx");
        let loaded = load(&path, &self.app.options(), Language::Russian).unwrap();
        let id = self.app.window.open(loaded.name, None, loaded.document);
        self.send(Vec::new());
        self.send(click(615.0, 360.0));
        assert!(self.stage.text().contains("Слева, см"));
        id
    }

    /// Присылает отчёт тем же путём, что и фоновая работа.
    fn report(&mut self, report: Report) {
        let title = Phrase::new("Проверка", "Check");
        self.app.jobs.start(title, None, move || report);
        while !self.app.jobs.running().is_empty() {
            std::thread::yield_now();
            self.frame(Vec::new());
        }
    }

    fn cell(&self, tab: TabId) -> Value {
        let OpenDocument::Sheets(opened) = &self.app.window.tab(tab).unwrap().document else {
            panic!("не Sheets");
        };
        let book = &opened.session.model().book;
        book.value(CellKey::new(book.sheets()[0].id, Cell::default()))
    }

    /// Отступ первой фигуры слева в сотых долях сантиметра.
    fn left(&self, tab: TabId) -> i64 {
        let OpenDocument::Slides(opened) = &self.app.window.tab(tab).unwrap().document else {
            panic!("не Slides");
        };
        let frame = opened.session.model().slides[0].shapes[0].frame;
        (frame.x as f64 / 3600.0).round() as i64
    }
}

const ENTER: (Key, Modifiers) = (Key::Enter, Modifiers::NONE);

#[test]
fn applying_a_preview_after_typing_keeps_the_edit_and_drops_the_report() {
    let mut desk = Desk::new();
    let id = desk.book();
    let tab = desk.app.window.tab(id).unwrap();
    let target = tab.target();
    let OpenDocument::Sheets(opened) = &tab.document else {
        panic!("не Sheets");
    };
    let model = opened.session.model();
    let sheets = model.layouts.len();
    let area = ro_calc::Area::new(
        opened.session.selection().sheet,
        ro_calc::Range::parse("A1:A2").unwrap(),
    );
    let report = model
        .clone()
        .transform_range(area, "Итог", &ro_sheets::Transform::default(), &|| {
            false
        })
        .unwrap();
    desk.send(text("42"));
    desk.send(key(ENTER.0, ENTER.1));
    desk.app.perform(
        &desk.stage.ctx,
        crate::request::Request::ApplyRange(target, Box::new(report.edit)),
    );
    assert_eq!(desk.cell(id), Value::Number(42.0));
    let OpenDocument::Sheets(opened) = &desk.app.window.tab(id).unwrap().document else {
        panic!("не Sheets");
    };
    assert_eq!(opened.session.model().layouts.len(), sheets);
}

#[test]
fn files_being_opened_do_not_interrupt_typing() {
    let mut desk = Desk::new();
    let id = desk.book();
    desk.app
        .enqueue(vec![report("plan.md"), report("report.docx")]);
    let digits = ["1", "2", "3", "4", "5", "6"];
    for digit in digits {
        desk.frame(text(digit));
    }
    let mut count = 0;
    while desk.app.is_opening || !desk.app.queue.is_empty() {
        std::thread::yield_now();
        desk.frame(text("7"));
        count += 1;
    }
    desk.frame(text("8"));
    assert_eq!(desk.app.window.active_id(), Some(id));
    let names: Vec<_> = desk.app.window.tabs().iter().map(|tab| &tab.name).collect();
    assert_eq!(names[1..], ["plan.md", "report.docx"]);
    desk.send(key(ENTER.0, ENTER.1));
    let typed: f64 = format!("123456{}8", "7".repeat(count)).parse().unwrap();
    assert_eq!(desk.cell(id), Value::Number(typed));
    // Файл, который открывают после этого, снова показывается сразу.
    desk.app.enqueue(vec![report("book.xlsx")]);
    while desk.app.is_opening || !desk.app.queue.is_empty() {
        std::thread::yield_now();
        desk.frame(Vec::new());
    }
    assert_eq!(desk.app.window.active().unwrap().name, "book.xlsx");
}

#[test]
fn opened_file_waits_for_a_field_left_in_focus() {
    let mut desk = Desk::new();
    let id = desk.deck();
    desk.click_on("4,233333");
    desk.send(text("5"));
    desk.app.enqueue(vec![report("plan.md")]);
    while desk.app.window.tabs().len() == 1 {
        std::thread::yield_now();
        desk.frame(Vec::new());
    }
    assert_eq!(desk.app.window.active().unwrap().name, "plan.md");
    assert_eq!(desk.left(id), 500);
}

#[test]
fn failed_save_does_not_move_a_number_to_another_document() {
    let mut desk = Desk::new();
    let first = desk.deck();
    let second = desk.deck();
    desk.click_on("4,233333");
    desk.send(text("5"));
    desk.report(Report::Saved(first, Err("диск переполнен".to_owned())));
    desk.send(Vec::new());
    assert!(desk.stage.text().contains("не сохранён"));
    assert_eq!(desk.app.window.active_id(), Some(first));
    assert_eq!((desk.left(first), desk.left(second)), (423, 500));
}

#[test]
fn neighbour_closed_after_saving_does_not_interrupt_a_cell() {
    let mut desk = Desk::new();
    let first = desk.book();
    let second = desk.book();
    desk.send(text("125"));
    desk.app.forget(first);
    desk.frame(text("0"));
    desk.frame(text("0"));
    desk.send(key(ENTER.0, ENTER.1));
    assert_eq!(desk.cell(second), Value::Number(12500.0));
}

#[test]
fn late_search_does_not_move_the_selection_under_a_field() {
    let mut desk = Desk::new();
    let id = desk.deck();
    let target = desk.app.window.tab(id).unwrap().target();
    desk.app.finder = Some(crate::finder::Finder::default());
    desk.send(Vec::new());
    desk.click_on("4,233333");
    desk.send(text("5"));
    let document = &desk.app.window.tab(id).unwrap().document;
    let places = ro_shell::find::find(document, "Март", Language::Russian);
    assert!(!places.is_empty());
    desk.report(Report::Found(target, "Март".to_owned(), places));
    desk.send(key(ENTER.0, ENTER.1));
    assert_eq!(desk.left(id), 500);
}

/// Документ записали, пока окно спрашивало о нём. Ответ «Сохранить» закрывает
/// вкладку, а не ждёт записи, которой не будет.
#[test]
fn answer_after_a_finished_save_closes_the_tab() {
    let mut desk = Desk::new();
    let id = desk.book();
    let ctx = desk.stage.ctx.clone();
    desk.app.answer(&ctx, Question::Close(id), Answer::Save);
    assert!(desk.app.window.tab(id).is_none());
    assert!(desk.app.closing.is_empty());
}

#[test]
fn broken_save_does_not_block_the_next_one() {
    let mut desk = Desk::new();
    let id = desk.book();
    desk.app.writing.push(id);
    desk.app.save_again.push(id);
    let title = Phrase::new("Сохранение", "Saving");
    desk.report(Report::Broken(title));
    assert!(desk.app.writing.is_empty() && desk.app.save_again.is_empty());
}

/// Система сообщает о включении IME при каждой смене фокуса. Это не набор.
#[test]
fn only_real_text_keeps_new_files_aside() {
    let mut desk = Desk::new();
    desk.book();
    desk.app.queue.push_back(report("plan.md"));
    let empty = ImeEvent::Preedit {
        text: String::new(),
        active_range_chars: None,
    };
    desk.frame(vec![Event::Ime(empty)]);
    assert!(!desk.app.is_typing_on);
    desk.app.is_opening = true;
    desk.frame(vec![Event::Ime(ImeEvent::Commit("я".to_owned()))]);
    assert!(desk.app.is_typing_on);
}

/// Распознали две области подряд. Второй результат ждёт решения о первом.
#[test]
fn second_recognition_waits_for_the_corrected_first() {
    let mut desk = Desk::new();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/synthetic/F01.pdf");
    let loaded = load(&path, &desk.app.options(), Language::Russian).unwrap();
    let id = desk.app.window.open(loaded.name, None, loaded.document);
    desk.send(Vec::new());
    let target = desk.app.window.tab(id).unwrap().target();
    let place = ro_pdf::PagePlace {
        source: ro_pdf::PageSource::File(0),
        turns: 0,
    };
    let layer = |text: &str| ro_pdf::OcrLayer {
        words: vec![ro_pdf::OcrWord {
            text: text.to_owned(),
            rect: ro_pdf::Rect::new(10.0, 10.0, 35.0, 12.0),
            confidence: 50.0,
            corrected: false,
            line: 0,
        }],
        region: ro_pdf::Rect::new(0.0, 0.0, 60.0, 30.0),
        language: "rus".to_owned(),
        turns: 0,
    };
    let shown = |desk: &Desk| {
        let review = desk.app.views[&id].pdf().unwrap().review.as_ref();
        review.map(|review| review.layer.words[0].text.clone())
    };
    desk.report(Report::Recognized(
        target,
        place.clone(),
        Ok(layer("первое")),
    ));
    let view = desk.app.view(id).unwrap().pdf_mut().unwrap();
    let word = &mut view.review.as_mut().unwrap().layer.words[0];
    (word.text, word.corrected) = ("исправлено".to_owned(), true);
    desk.report(Report::Recognized(
        target,
        place.clone(),
        Ok(layer("второе")),
    ));
    assert_eq!(shown(&desk).as_deref(), Some("исправлено"));
    desk.click_on("Отказаться");
    desk.send(Vec::new());
    assert_eq!(shown(&desk).as_deref(), Some("второе"));
}

/// Окно закрывается с сохранением двух документов, а первый закрыли без
/// сохранения, пока он записывался.
#[test]
fn tab_closed_while_saving_does_not_stop_the_quit() {
    let name = format!("rustoffice-quit-{}", std::process::id());
    let folder = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut desk = Desk::new();
    let mut open = |name: &str| {
        let path = folder.join(name);
        std::fs::copy(report("plan.md"), &path).unwrap();
        let loaded = load(&path, &desk.app.options(), Language::Russian).unwrap();
        let source = Some(loaded.source);
        let id = desk.app.window.open(loaded.name, source, loaded.document);
        desk.app.wants_focus = true;
        desk.send(Vec::new());
        desk.send(text("правка "));
        assert!(desk.app.window.tab(id).unwrap().document.is_dirty());
        id
    };
    let (first, _) = (open("a.md"), open("b.md"));
    let ctx = desk.stage.ctx.clone();
    desk.app.answer(&ctx, Question::Quit, Answer::Save);
    desk.app.forget(first);
    // Две записи подряд ждут диска. Сразу после сборки он бывает занят
    // секундами, поэтому предел такой же, как у остальных тестов окна.
    let started = std::time::Instant::now();
    while !desk.app.can_quit && started.elapsed().as_secs() < 20 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        desk.frame(Vec::new());
    }
    let running = desk.app.jobs.running().len();
    let shown = desk.stage.text();
    assert!(desk.app.can_quit, "в работе {running}:\n{shown}");
    let saved = std::fs::read_to_string(folder.join("b.md")).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(saved.contains("правка"));
}

#[test]
fn imported_pdf_pages_wait_for_confirmation_and_cancel_leaves_the_file_clean() {
    let mut desk = Desk::new();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/synthetic/F01.pdf");
    let options = desk.app.options();
    let loaded = load(&path, &options, Language::Russian).unwrap();
    let id = desk.app.window.open(loaded.name, None, loaded.document);
    desk.send(Vec::new());
    let target = desk.app.window.tab(id).unwrap().target();
    let source = ro_documents::read_pages(std::fs::read(path).unwrap(), options.limits).unwrap();
    let source = crate::pages::Source::new("source.pdf".into(), source);
    let show = |desk: &mut Desk| {
        desk.report(Report::Pages(target, 1, Ok(vec![source.clone()])));
        desk.send(Vec::new());
    };
    show(&mut desk);
    assert!(
        desk.stage.text().contains("Все страницы (4)"),
        "{}",
        desk.stage.text()
    );
    desk.click_on("Отмена");
    assert!(desk.app.question.is_none());
    assert!(!desk.app.window.tab(id).unwrap().document.is_dirty());
    show(&mut desk);
    desk.click_on("Указать номера");
    desk.send(text("4,1-2"));
    assert!(
        desk.stage.text().contains("Страниц для вставки — 3"),
        "{}",
        desk.stage.text()
    );
    assert!(!desk.app.window.tab(id).unwrap().document.is_dirty());
    desk.click_on("Вставить выбранные");
    let OpenDocument::Pdf(opened) = &mut desk.app.window.tab_mut(id).unwrap().document else {
        unreachable!()
    };
    let session = &mut opened.session;
    assert_eq!(session.selection().pages(), 1..4);
    let pages = &session.model().pages;
    assert_eq!(pages.len(), 7);
    for (page, index) in pages[1..4].iter().zip([3, 0, 1]) {
        assert!(matches!(&page.source, ro_pdf::PageSource::Import(_,at) if *at == index));
    }
    assert!(session.undo());
    assert_eq!(session.model().pages.len(), 4);
}
