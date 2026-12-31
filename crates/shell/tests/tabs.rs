//! UI01: пять вкладок не смешивают команды, выделение, масштаб и историю.

use ro_calc::{Cell, CellKey, Value};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::Language;
use ro_sheets::{Selection, SheetsSession};
use ro_shell::{Action, Line, Lost, TabId, Window, actions, blank, jump, outline};

/// Страница с отметкой «Scan» вместо содержимого.
const PAGE: &str = "%PDF-1.4
1 0 obj
<</Type/Catalog/Pages 2 0 R>>
endobj
2 0 obj
<</Type/Pages/Count 1/Kids[3 0 R]>>
endobj
3 0 obj
<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>
endobj
xref
0 4
0000000000 65535 f\x20
0000000009 00000 n\x20
0000000054 00000 n\x20
0000000105 00000 n\x20
trailer
<</Size 4/Root 1 0 R>>
startxref
170
%%EOF";

fn options() -> OpenOptions {
    let mut options = OpenOptions::default();
    options.environment.language = Language::Russian;
    options
}

fn five() -> (Window, [TabId; 5]) {
    let mut window = Window::new(Language::Russian);
    let mut open = |kind: DocumentKind| {
        let (name, document) = match kind {
            DocumentKind::Pdf => {
                let document = OpenDocument::open(PAGE.as_bytes().to_vec(), &options());
                ("Скан.pdf".to_owned(), document.unwrap())
            }
            kind => blank(kind, &options()).unwrap(),
        };
        window.open(name, None, document)
    };
    let tabs = [
        open(DocumentKind::Writer),
        open(DocumentKind::Sheets),
        open(DocumentKind::Slides),
        open(DocumentKind::Markdown),
        open(DocumentKind::Pdf),
    ];
    (window, tabs)
}

/// По одной правке в каждом редакторе.
fn edit(window: &mut Window, id: TabId) {
    let language = window.language;
    let document = &mut window.tab_mut(id).unwrap().document;
    if let OpenDocument::Slides(opened) = document {
        let slide = opened.session.selection().slide;
        let title = opened.session.model().slide(slide).unwrap().title_shape();
        let title = title.unwrap().id;
        let edit = opened.session.model().set_text((slide, title), "Текст");
        return opened.session.commit(edit.unwrap()).unwrap();
    }
    if let OpenDocument::Pdf(opened) = document {
        let mut selection = *opened.session.selection();
        selection.region = Some(ro_pdf::Rect::new(10.0, 10.0, 50.0, 20.0));
        opened.session.select(selection);
        let kind = ro_pdf::AnnotationKind::Highlight;
        return actions::run(document, &Action::Annotate(kind), language).unwrap();
    }
    actions::paste(document, "Текст", language).unwrap();
}

#[test]
fn reciprocal_pinch_steps_restore_exact_normal_size() {
    let (mut window, tabs) = five();
    let tab = window.tab_mut(tabs[3]).unwrap();
    let step = 1.6f32.powf(1. / 20.);
    for factor in [step, 1. / step] {
        for _ in 0..20 {
            tab.set_zoom(tab.zoom() * factor);
        }
    }
    assert_eq!(tab.zoom(), 1.);
    tab.set_zoom(1.0001);
    assert_eq!(tab.zoom(), 1.0001);
}

#[test]
fn undo_touches_only_the_active_tab() {
    let (mut window, tabs) = five();
    for id in tabs {
        edit(&mut window, id);
    }
    for (index, id) in tabs.iter().enumerate() {
        window
            .tab_mut(*id)
            .unwrap()
            .set_zoom(1.0 + index as f32 / 4.0);
        assert!(window.tab(*id).unwrap().document.is_dirty());
    }
    let sheet = window.tab_mut(tabs[1]).unwrap();
    let OpenDocument::Sheets(opened) = &mut sheet.document else {
        unreachable!()
    };
    let selection = ro_sheets::Selection {
        anchor: Cell::new(4, 2),
        ..*opened.session.selection()
    };
    opened.session.select(selection);

    window.activate(tabs[0]);
    window.run(&Action::Undo).unwrap();
    let dirty = tabs.map(|id| window.tab(id).unwrap().document.is_dirty());
    assert_eq!(dirty, [false, true, true, true, true]);
    let zooms = tabs.map(|id| window.tab(id).unwrap().zoom());
    assert_eq!(zooms, [1.0, 1.25, 1.5, 1.75, 2.0]);
    let OpenDocument::Sheets(opened) = &window.tab(tabs[1]).unwrap().document else {
        unreachable!()
    };
    assert_eq!(*opened.session.selection(), selection);

    // После новой правки повтор прежней недоступен.
    assert!(window.can_run(&Action::Redo));
    edit(&mut window, tabs[0]);
    assert!(!window.can_run(&Action::Redo));
}

#[test]
fn pdf_spelling_selects_text_and_accepted_ocr_without_editing() {
    use ro_pdf::{Caption, OcrLayer, OcrWord, PdfSession, Rect, TextFragment};
    use ro_shell::find::{self, Match, Needle};
    use ro_shell::{Command, spelling};
    use ro_spelling::Own;

    let mut document = OpenDocument::open(PAGE.as_bytes().to_vec(), &options()).unwrap();
    assert!(Command::Spelling.is_available(Some(&document)));
    let OpenDocument::Pdf(opened) = &mut document else {
        unreachable!()
    };
    let line = Rect::new(10., 10., 90., 12.);
    let hidden = Rect::new(10., 40., 90., 12.);
    let scan = Rect::new(25., 70., 45., 12.);
    let mut model = opened.session.model().clone();
    model.pages.push(model.pages[0].clone());
    model.pages[0].text = vec![
        TextFragment {
            text: "привет превет".into(),
            rect: line,
        },
        TextFragment {
            text: "Малоко".into(),
            rect: hidden,
        },
    ];
    opened.session = PdfSession::new(model);
    let edit = opened.session.model().redact(0, hidden, Caption::default());
    opened.session.commit(edit.unwrap()).unwrap();
    let layer = OcrLayer {
        region: scan,
        words: vec![OcrWord {
            text: "recieve".into(),
            rect: scan,
            line: 1,
            corrected: true,
            confidence: 99.,
        }],
        ..Default::default()
    };
    let edit = opened.session.model().accept_ocr(1, layer).unwrap();
    opened.session.commit(edit).unwrap();

    let before = document.revision();
    let found = spelling::mistakes(&document, &Own::default());
    let words: Vec<_> = found.iter().map(|error| error.word.as_str()).collect();
    assert_eq!(words, ["превет", "recieve"]);
    let own = Own::new(["превет".into()]);
    assert_eq!(spelling::mistakes(&document, &own), found[1..]);
    let places: Vec<_> = found.into_iter().map(|error| error.place).collect();
    assert_eq!(places, [Match::Page(0, line), Match::Page(1, scan)]);
    find::select(&mut document, &places[1]);
    assert_eq!(find::selected(&document, &places), Some(1));
    let needle = Needle::Word("recieve");
    let count = find::replace(
        &mut document,
        &places[1..],
        needle,
        "receive",
        Language::English,
    );
    assert_eq!(count.unwrap(), 0);
    assert_eq!(document.revision(), before);
}

#[test]
fn background_result_goes_to_its_document() {
    let (mut window, tabs) = five();
    let target = window.tab(tabs[1]).unwrap().target();
    window.activate(tabs[3]);
    assert_eq!(window.resolve(&target).unwrap().id(), tabs[1]);
    edit(&mut window, tabs[1]);
    assert_eq!(window.resolve(&target).err(), Some(Lost::Outdated));
    let target = window.tab(tabs[1]).unwrap().target();
    window.close(tabs[1]);
    assert_eq!(window.resolve(&target).err(), Some(Lost::Closed));
}

#[test]
fn tabs_open_close_and_move() {
    let (mut window, tabs) = five();
    assert_eq!(window.active_id(), Some(tabs[4]));
    window.cycle(1);
    assert_eq!(window.active_id(), Some(tabs[0]));
    window.cycle(-1);
    assert_eq!(window.active_id(), Some(tabs[4]));
    window.close(tabs[4]);
    assert_eq!(window.active_id(), Some(tabs[3]));
    window.reorder(tabs[3], 0);
    assert_eq!(window.tabs()[0].id(), tabs[3]);
    window.activate(tabs[1]);
    // Новая вкладка появляется рядом с активной.
    let (name, document) = blank(DocumentKind::Markdown, &options()).unwrap();
    let new = window.open(name, None, document);
    let order: Vec<TabId> = window.tabs().iter().map(|tab| tab.id()).collect();
    assert_eq!(order, [tabs[3], tabs[0], tabs[1], new, tabs[2]]);
    for id in order {
        window.close(id);
    }
    assert!(window.active().is_none() && !window.has_unsaved());
    window.cycle(1);
    window.run(&Action::Bold).unwrap();
}

#[test]
fn commands_mean_different_things_in_each_editor() {
    let (mut window, tabs) = five();
    for id in &tabs[..4] {
        edit(&mut window, *id);
        window.activate(*id);
        let before = actions::state(&window.tab(*id).unwrap().document).bold;
        window.run(&Action::Bold).unwrap();
        let after = actions::state(&window.tab(*id).unwrap().document).bold;
        assert_ne!(
            before,
            after,
            "{:?}",
            window.tab(*id).unwrap().document.kind()
        );
    }
    window.activate(tabs[4]);
    assert!(!window.can_run(&Action::Bold));
    assert!(window.run(&Action::Bold).is_err());
    let text = |id: TabId| {
        let document = &window.tab(id).unwrap().document;
        actions::copy(document, Language::Russian)
    };
    assert_eq!(text(tabs[1]).as_deref(), Some("Текст"));
    assert_eq!(text(tabs[3]).as_deref(), Some("Текст"));
}

#[test]
fn outline_leads_to_its_place() {
    let language = Language::Russian;
    let mut window = Window::new(language);
    let (name, mut document) = blank(DocumentKind::Markdown, &options()).unwrap();
    actions::paste(&mut document, "# А\n\nтекст\n\n## Б\n", language).unwrap();
    let id = window.open(name, None, document);
    let document = &mut window.tab_mut(id).unwrap().document;
    let items = outline(document, language);
    assert_eq!((items[0].level, items[1].level), (0, 1));
    assert!(items[1].is_current);
    jump(document, items[0].jump);
    assert!(outline(document, language)[0].is_current);
}

#[test]
fn cells_copied_from_another_program() {
    let (mut window, tabs) = five();
    window.activate(tabs[1]);
    let language = window.language;
    let document = &mut window.tab_mut(tabs[1]).unwrap().document;
    actions::paste(document, "3\t12,5\t=A1*B1\r\n", language).unwrap();
    let OpenDocument::Sheets(opened) = &*document else {
        unreachable!()
    };
    let sheet = opened.session.selection().sheet;
    let value = opened
        .session
        .model()
        .book
        .value(CellKey::new(sheet, Cell::new(0, 2)));
    assert_eq!(value, Value::Number(37.5));
    assert_eq!(opened.session.undo_depth(), 1);
    // Неразборчивая формула отменяет всю вставку.
    assert!(actions::paste(document, "1\t=СУММ(", language).is_err());
    assert_eq!(
        document.undo_label().map(|label| label.get(language)),
        Some("Вставка")
    );
}

#[test]
fn whole_pdf_page_is_selected_from_the_keyboard() {
    let bytes = PAGE.as_bytes().to_vec();
    let mut document = OpenDocument::open(bytes, &options()).unwrap();
    actions::run(&mut document, &Action::SelectAll, Language::Russian).unwrap();
    let OpenDocument::Pdf(opened) = &document else {
        panic!("открыт не PDF");
    };
    let region = opened.session.selection().region;
    assert_eq!(region, Some(opened.session.model().pages[0].bounds()));
    assert!(!document.is_dirty());
}

#[test]
fn recalculation_takes_the_current_time() {
    let mut window = Window::new(Language::Russian);
    let (name, document) = blank(DocumentKind::Sheets, &options()).unwrap();
    let id = window.open(name, None, document);
    let value = |window: &Window| {
        let OpenDocument::Sheets(opened) = &window.tab(id).unwrap().document else {
            panic!("открыта не таблица");
        };
        let book = opened.session.model();
        let key = CellKey::new(book.first_sheet().unwrap(), Cell::default());
        book.book.value(key)
    };
    let OpenDocument::Sheets(opened) = &mut window.tab_mut(id).unwrap().document else {
        panic!("открыта не таблица");
    };
    let book = opened.session.model();
    let key = CellKey::new(book.first_sheet().unwrap(), Cell::default());
    let edit = book.enter(key, "=ТДАТА()", Language::Russian).unwrap();
    opened.session.commit(edit).unwrap();
    // В настройках теста время не задано: книга открыта «в начале времён».
    assert_eq!(value(&window), Value::Number(0.0));
    window.run(&Action::Recalculate).unwrap();
    // 1 января 2026 года и позже.
    assert!(matches!(value(&window), Value::Number(now) if now > 46_023.0));
    let current = value(&window);
    window.run(&Action::Undo).unwrap();
    assert_eq!(value(&window), Value::Number(0.0));
    window.run(&Action::Redo).unwrap();
    assert_eq!(value(&window), current);
}

#[test]
fn rows_and_columns_follow_the_selection() {
    let mut window = Window::new(Language::Russian);
    let (name, document) = blank(DocumentKind::Sheets, &options()).unwrap();
    let id = window.open(name, None, document);
    fn session(window: &mut Window, id: TabId) -> &mut SheetsSession {
        match &mut window.tab_mut(id).unwrap().document {
            OpenDocument::Sheets(opened) => &mut opened.session,
            _ => panic!("открыта не таблица"),
        }
    }
    let sheet = session(&mut window, id).model().first_sheet().unwrap();
    let at = |address: &str| CellKey::new(sheet, Cell::parse(address).unwrap());
    for (address, text) in [("A1", "2"), ("A2", "3"), ("B3", "=СУММ(A1:A2)")] {
        let session = session(&mut window, id);
        let edit = session.model().enter(at(address), text, Language::Russian);
        session.commit(edit.unwrap()).unwrap();
    }
    let select = |window: &mut Window, from: &str, to: &str| {
        let selection = Selection {
            anchor: at(to).cell,
            ..Selection::cell(at(from))
        };
        session(window, id).select(selection);
    };
    let formula = |window: &mut Window, address: &str| {
        let book = &session(window, id).model().book;
        book.formula_text(at(address), Language::Russian)
    };
    select(&mut window, "A2", "A3");
    window.run(&Action::Insert(Line::Rows)).unwrap();
    assert_eq!(formula(&mut window, "B5").unwrap(), "=СУММ(A1:A4)");
    // Новые строки выделены, поэтому их сразу можно убрать.
    window.run(&Action::Remove(Line::Rows)).unwrap();
    select(&mut window, "A1", "A1");
    window.run(&Action::Insert(Line::Columns)).unwrap();
    assert_eq!(formula(&mut window, "C3").unwrap(), "=СУММ(B1:B2)");
    // Выделенный целиком столбец строк не называет.
    select(&mut window, "B1", "B1048576");
    assert!(!window.can_run(&Action::Insert(Line::Rows)));
    assert!(!window.can_run(&Action::Remove(Line::Rows)));
    window.run(&Action::Remove(Line::Columns)).unwrap();
    assert!(formula(&mut window, "B3").unwrap().contains("#ССЫЛКА!"));
    for _ in 0..4 {
        window.run(&Action::Undo).unwrap();
    }
    assert_eq!(formula(&mut window, "B3").unwrap(), "=СУММ(A1:A2)");
}

/// Вкладка из другого окна сохраняет номер, и он не совпадает с местными.
#[test]
fn tab_moves_between_windows_with_its_edits() {
    let mut first = Window::new(Language::Russian);
    let mut second = Window::new(Language::Russian).numbered(1);
    let moving = first.open(
        "a.docx",
        None,
        OpenDocument::blank(DocumentKind::Writer, &options()).unwrap(),
    );
    let own = second.open(
        "b.docx",
        None,
        OpenDocument::blank(DocumentKind::Writer, &options()).unwrap(),
    );
    assert_ne!(moving, own);
    let document = first.tab(moving).unwrap().document.id();
    let tab = first.close(moving).unwrap();
    assert_eq!(second.accept(tab), moving);
    assert!(first.tabs().is_empty());
    assert_eq!(second.active_id(), Some(moving));
    assert_eq!(second.tab(moving).unwrap().document.id(), document);
}
