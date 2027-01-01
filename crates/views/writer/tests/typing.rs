//! Набор и движение каретки в окне без экрана.

use egui::{Event, ImeEvent, Key, Modifiers};
use ro_i18n::Language;
use ro_stage::{Stage, click, click_with, drag, key, press, release, text};
use ro_view_kit::Kit;
use ro_writer::{
    Document, Paragraph, ParagraphId, Place, Position, Selection, Style, Table, TextFormat,
    WriterSession,
};
use ro_writer_view::WriterView;

struct Desk {
    stage: Stage,
    kit: Kit,
    view: WriterView,
    session: WriterSession,
}

impl Desk {
    fn new(document: Document) -> Self {
        let mut desk = Self {
            stage: Stage::new(1000.0, 700.0),
            kit: Kit::new(Language::Russian),
            view: WriterView::default(),
            session: WriterSession::new(document),
        };
        desk.caret(0, 0);
        desk.send(Vec::new());
        // Щелчок по странице передаёт фокус документу.
        desk.send(click(500.0, 120.0));
        desk.send(Vec::new());
        desk.caret(0, 0);
        desk
    }

    fn send(&mut self, events: Vec<Event>) {
        let (kit, view, session) = (&mut self.kit, &mut self.view, &mut self.session);
        self.stage.frame(events, |ui| {
            let shown = view.show(ui, kit, session, 1.0, true, &|_| None);
            assert_eq!(shown.error, None);
        });
    }

    fn caret(&mut self, paragraph: u32, offset: usize) {
        let position = Position::new(ParagraphId(paragraph), offset);
        self.session.select(Selection::caret(position));
    }

    fn lines(&self) -> Vec<&str> {
        let paragraphs = self.session.model().paragraphs().iter();
        paragraphs.map(Paragraph::text).collect()
    }

    fn head(&self) -> (u32, usize) {
        let head = self.session.selection().head;
        (head.paragraph.0, head.offset)
    }
}

const NONE: Modifiers = Modifiers::NONE;

#[test]
fn printed_lines_follow_text_and_selection_instead_of_paragraph_numbers() {
    let empty = Desk::new(Document::from_lines([""]));
    assert_eq!(empty.view.count_layout(None), (1, 0));
    let desk = Desk::new(Document::from_paragraphs(vec![
        Paragraph::new(ParagraphId(9), "Я\nДва"),
        Paragraph::new(ParagraphId(3), ""),
        Paragraph::new(ParagraphId(7), "Ещё"),
        Paragraph::new(ParagraphId(4), ""),
    ]));
    assert_eq!(desk.view.count_layout(None), (1, 4));
    let backward = Selection {
        anchor: Position::new(ParagraphId(7), "Е".len()),
        head: Position::new(ParagraphId(9), "Я\n".len()),
    };
    assert_eq!(desk.view.count_layout(Some(backward)), (1, 3));
    let partial = Selection::within(ParagraphId(9), 0.."Я\n".len());
    assert_eq!(desk.view.count_layout(Some(partial)), (1, 1));
    let wrapped = "слово ".repeat(120);
    let desk = Desk::new(Document::from_lines([wrapped.as_str()]));
    let all = Selection::within(ParagraphId(0), 0..wrapped.len());
    assert!(desk.view.count_layout(None).1 > 1);
    assert_eq!(
        desk.view.count_layout(Some(all)),
        desk.view.count_layout(None)
    );
}

fn deleted() -> TextFormat {
    TextFormat {
        revision: Some(ro_writer::RevisionMark {
            id: "1".into(),
            kind: ro_writer::RevisionKind::Deleted,
            author: "Автор".into(),
            created: String::new(),
            beneath: None,
        }),
        ..TextFormat::default()
    }
}

#[test]
fn any_live_reference_counts_the_same_note_once() {
    use ro_writer::{InlineObject, Note, NoteKind, ObjectKind};
    for (object, kind) in [
        (ObjectKind::Footnote, NoteKind::Footnote),
        (ObjectKind::Endnote, NoteKind::Endnote),
    ] {
        let id = ParagraphId(0);
        let mut p = Paragraph::new(id, "");
        let mut parts = Vec::new();
        for format in [TextFormat::default(), deleted(), TextFormat::default()] {
            let from = p.len();
            p.content.push_text("Я", TextFormat::default());
            p.content
                .push_object(InlineObject::new(object, "7"), format);
            parts.push(Selection::within(id, from..p.len()));
        }
        let mut document = Document::from_paragraphs(vec![p]);
        document.notes.push(Note {
            kind,
            id: "7".into(),
            text: "Сноска".into(),
            citation: None,
            citation_frame: None,
            protected_citations: Vec::new(),
            is_protected: false,
        });
        document.renumber();
        let desk = Desk::new(document);
        let count = |part| desk.view.count_layout_with_notes(part, true);
        assert_eq!(count(None), (1, 2));
        assert_eq!(count(Some(parts[0])), (1, 2));
        assert_eq!(count(Some(parts[1])), (1, 1));
        assert_eq!(count(Some(parts[2])), (1, 2));
    }
}

#[test]
fn statistics_use_the_displayed_revision_and_its_selection() {
    use ro_writer::ReviewView;
    let id = ParagraphId(0);
    let mut p = Paragraph::new(id, "");
    p.content.push_text("До\n", deleted());
    p.content.push_text("После", TextFormat::default());
    let selected = Selection::within(id, "До\n".len()..p.len());
    let mut desk = Desk::new(Document::from_paragraphs(vec![p]));
    desk.session.select(selected);
    for (mode, lines, offset) in [
        (ReviewView::Original, 2, "До\n".len()),
        (ReviewView::Final, 1, 0),
    ] {
        desk.view.review = mode;
        let (view, session) = desk.view.statistics_source(&desk.session);
        assert!(std::ptr::eq(view, &desk.view));
        assert!(std::ptr::eq(session, &desk.session));
        desk.send(vec![]);
        let (view, session) = desk.view.statistics_source(&desk.session);
        assert_ne!(session.id(), desk.session.id());
        assert_eq!(view.count_layout(None), (1, lines));
        assert_eq!(session.selection().anchor.offset, offset);
        assert_eq!(session.model().selected_text(session.selection()), "После");
    }
    let edit = desk.session.model().track_changes(true);
    desk.session.commit(edit).unwrap();
    let (view, session) = desk.view.statistics_source(&desk.session);
    assert!(std::ptr::eq(view, &desk.view));
    assert!(std::ptr::eq(session, &desk.session));
}

#[test]
fn fit_page_and_width_keep_the_document_and_manual_zoom() {
    let mut desk = Desk::new(Document::from_lines(["тест"]));
    let original = desk.view.page_size(0).unwrap();
    desk.view.fit_page(false);
    desk.send(Vec::new());
    let page = desk.view.page_size(0).unwrap();
    assert_eq!(desk.view.fits_width(), Some(false));
    assert!((page.y - 644.0).abs() <= 1.0 && page.x <= 964.0);
    let zoom = desk.view.fitted_zoom().unwrap();
    desk.view.fit_page(true);
    desk.send(Vec::new());
    assert_eq!(desk.view.fits_width(), Some(true));
    assert!((desk.view.page_size(0).unwrap().x - 964.0).abs() <= 1.0);
    assert!(desk.view.fitted_zoom().unwrap() > zoom);
    desk.view.clear_fit();
    desk.send(Vec::new());
    assert_eq!(desk.view.fits_width(), None);
    assert_eq!(desk.view.fitted_zoom(), None);
    assert_eq!(desk.view.page_size(0), Some(original));
    assert_eq!(desk.head(), (0, 0));
    assert_eq!(desk.lines(), ["тест"]);
}

#[test]
fn typing_is_undone_by_words() {
    let mut desk = Desk::new(Document::from_lines([""]));
    for letter in ["П", "р", "и", "в", "е", "т", " ", "м", "и", "р"] {
        desk.send(text(letter));
    }
    assert_eq!(desk.lines(), ["Привет мир"]);
    desk.session.undo();
    assert_eq!(desk.lines(), ["Привет "]);
    desk.session.undo();
    assert_eq!(desk.lines(), [""]);
    desk.session.redo();
    desk.session.redo();
    desk.send(key(Key::Enter, NONE));
    desk.send(text("ещё"));
    assert_eq!(desk.lines(), ["Привет мир", "ещё"]);
    desk.send(desk.stage.delete_word());
    assert_eq!(desk.lines(), ["Привет мир", ""]);
    desk.send(key(Key::Backspace, NONE));
    assert_eq!(desk.lines(), ["Привет мир"]);
}

#[test]
fn composition_does_not_remove_the_selected_emoji_before_commit() {
    let mut desk = Desk::new(Document::from_lines(["Я🙂Б"]));
    let selection = Selection::within(ParagraphId(0), 2..6);
    desk.session.select(selection);
    let mark = |text: &str| {
        Event::Ime(ImeEvent::Preedit {
            text: text.to_owned(),
            active_range_chars: None,
        })
    };
    for candidate in ["е", "ё", ""] {
        desk.send(vec![mark(candidate)]);
        assert_eq!(desk.lines(), ["Я🙂Б"]);
        assert_eq!(*desk.session.selection(), selection);
        assert_eq!(desk.session.undo_depth(), 0);
    }
    desk.send(vec![
        mark("е"),
        mark(""),
        Event::Ime(ImeEvent::Commit("ё".into())),
    ]);
    assert_eq!(desk.lines(), ["ЯёБ"]);
    assert!(desk.session.undo());
    assert_eq!(desk.lines(), ["Я🙂Б"]);
    assert_eq!(*desk.session.selection(), selection);
    assert!(!desk.session.undo());
    assert!(desk.session.redo());
    assert_eq!(desk.lines(), ["ЯёБ"]);
}

#[test]
fn ime_commit_does_not_merge_with_the_surrounding_word() {
    let mut desk = Desk::new(Document::from_lines([""]));
    desk.send(text("е"));
    desk.send(vec![Event::Ime(ImeEvent::Commit("ё".into()))]);
    desk.send(text("ж"));
    assert!(desk.session.undo());
    assert_eq!(desk.lines(), ["её"]);
    assert!(desk.session.undo());
    assert_eq!(desk.lines(), ["е"]);
}

#[test]
fn composition_is_written_once_confirmed() {
    let mut desk = Desk::new(Document::from_lines(["кот"]));
    let preedit = |text: &str| {
        vec![Event::Ime(ImeEvent::Preedit {
            text: text.to_owned(),
            active_range_chars: None,
        })]
    };
    desk.send(preedit("ni"));
    assert_eq!(desk.lines(), ["кот"]);
    assert!(desk.stage.text().contains("ni"));
    desk.send(preedit(""));
    assert!(!desk.stage.text().contains("ni"));
    desk.send(vec![Event::Ime(ImeEvent::Commit("你".to_owned()))]);
    assert_eq!(desk.lines(), ["你кот"]);
}

#[test]
fn arrows_keep_the_column() {
    let mut desk = Desk::new(Document::from_lines([
        "длинная строка",
        "да",
        "ещё одна строка",
    ]));
    desk.caret(0, "длинная стр".len());
    desk.send(key(Key::ArrowDown, NONE));
    assert_eq!(desk.head(), (1, "да".len()));
    desk.send(key(Key::ArrowDown, NONE));
    let (paragraph, offset) = desk.head();
    assert_eq!(paragraph, 2);
    assert!(offset >= "ещё одна ".len(), "{offset}");
    desk.send(key(Key::Home, NONE));
    assert_eq!(desk.head(), (2, 0));
    desk.send(key(Key::ArrowUp, Modifiers::SHIFT));
    let selection = *desk.session.selection();
    assert_eq!(selection.anchor.paragraph.0, 2);
    assert_eq!(desk.head(), (1, 0));
    desk.send(key(Key::ArrowRight, NONE));
    assert_eq!(desk.head(), (2, 0));
}

#[test]
fn pointer_places_caret_and_extends() {
    let line = "слово ".repeat(40);
    let mut desk = Desk::new(Document::from_lines([line.as_str(), "второй"]));
    desk.send(click(400.0, 125.0));
    let first = desk.head();
    assert!(first.1 > 0);
    desk.send(click_with(600.0, 125.0, Modifiers::SHIFT));
    assert!(!desk.session.selection().is_caret());
    desk.send(press(300.0, 125.0));
    desk.send(drag(420.0, 130.0));
    desk.send(drag(520.0, 130.0));
    desk.send(release(520.0, 130.0));
    let chosen = desk.session.model().selected_text(desk.session.selection());
    assert!(chosen.contains("слово"), "{chosen:?}");
    desk.send(text("новое"));
    assert!(desk.lines()[0].contains("новое"));
}

#[test]
fn long_text_takes_pages_and_caret_follows() {
    let lines: Vec<String> = (0..200).map(|index| format!("строка {index}")).collect();
    let mut desk = Desk::new(Document::from_lines(lines.iter().map(String::as_str)));
    assert!(desk.view.pages() >= 3);
    desk.send(key(Key::End, Modifiers::CTRL));
    assert_eq!(desk.head().0, 199);
    assert_eq!(desk.view.current_page(&desk.session), desk.view.pages());
    assert_eq!(desk.view.count_layout(None), (desk.view.pages(), 200));
    for _ in 0..30 {
        desk.send(Vec::new());
    }
    assert!(
        desk.stage.find("строка 199").is_some(),
        "the caret is off screen"
    );
    desk.send(key(Key::PageUp, NONE));
    assert!(desk.head().0 < 190);
}

#[test]
fn tab_walks_through_cells() {
    let cell = |id: u32, row, column, text: &str| Paragraph {
        place: Place::Cell {
            table: 0,
            row,
            column,
        },
        ..Paragraph::new(ParagraphId(id), text)
    };
    let mut document = Document::from_paragraphs(vec![
        Paragraph::new(ParagraphId(0), "до"),
        cell(1, 0, 0, "Товар"),
        cell(2, 0, 1, "Цена"),
        cell(3, 1, 0, "Кофе"),
        cell(4, 1, 1, "12,5"),
        Paragraph::new(ParagraphId(5), "после"),
    ]);
    document.tables.push(Table {
        rows: 2,
        columns: 2,
        widths: vec![3000, 3000],
        ..Table::default()
    });
    let mut desk = Desk::new(document);
    assert_eq!(desk.view.count_layout(None), (1, 6));
    desk.caret(1, 0);
    desk.send(key(Key::Tab, NONE));
    assert_eq!(desk.head(), (2, "Цена".len()));
    desk.send(key(Key::ArrowDown, NONE));
    assert_eq!(desk.head().0, 4);
    desk.send(key(Key::ArrowDown, NONE));
    assert_eq!(desk.head().0, 5);
    desk.caret(2, 0);
    desk.send(key(Key::Tab, Modifiers::SHIFT));
    desk.send(text("Имя"));
    assert_eq!(desk.lines()[1], "Имя");
}

#[test]
fn styles_change_the_look() {
    let mut document = Document::from_lines(["Отчёт", "текст"]);
    document.styles.push(Style {
        id: "H1".to_owned(),
        name: "heading 1".to_owned(),
        heading: Some(1),
        text: TextFormat {
            half_points: Some(64),
            ..TextFormat::default()
        },
        ..Style::default()
    });
    let mut desk = Desk::new(document);
    let before = desk.stage.find("Отчёт").unwrap().height();
    desk.caret(0, 0);
    let whole = Selection::within(ParagraphId(0), 0..0);
    let transaction = desk.session.model().set_style(&whole, Some("H1")).unwrap();
    desk.session.commit(transaction).unwrap();
    desk.send(Vec::new());
    assert!(desk.stage.find("Отчёт").unwrap().height() > before * 1.8);
}

#[test]
fn writer_layout_column_navigation_and_ruler() {
    let mut doc = Document::from_lines(["один", "два", "три", "четыре"]);
    let section = &mut doc.last_section;
    section.columns.count = 2;
    section.page.height = 1000;
    section.page.margin_top = 150;
    section.page.margin_bottom = 150;
    let mut desk = Desk::new(doc);
    desk.caret(1, 0);
    desk.send(key(Key::ArrowDown, NONE));
    assert_eq!(desk.head(), (2, 0));
    desk.send(key(Key::ArrowUp, NONE));
    assert_eq!(desk.head(), (1, 0));
    desk.send(click(420.0, 10.0));
    assert_eq!(desk.session.model().paragraphs()[1].format.tabs.len(), 1);
    desk.send(click(390.0, 10.0));
    let tabs = &desk.session.model().paragraphs()[1].format.tabs;
    assert_eq!(tabs.len(), 2);
    assert!(tabs[0].at < tabs[1].at);
    assert!(desk.session.undo());
    assert_eq!(desk.session.model().paragraphs()[1].format.tabs.len(), 1);
    assert!(desk.session.undo());
    assert!(desk.session.model().paragraphs()[1].format.tabs.is_empty());
}

#[test]
fn writer_layout_ruler_drag_is_one_edit() {
    let mut desk = Desk::new(Document::from_lines(["Строка"]));
    let before = desk.session.model().last_section.page;
    let scale = ro_view_kit::SCREEN_PER_POINT;
    let x = ((1000.0 - before.width as f32 * scale / 20.0) / 2.0).round()
        + before.margin_left as f32 * scale / 20.0
        - 10.0;
    desk.send(press(x, 19.0));
    desk.send(drag(x + 16.0, 19.0));
    desk.send(drag(x + 32.0, 19.0));
    desk.send(release(x + 32.0, 19.0));
    let page = |desk: &Desk| desk.session.model().last_section.page;
    assert_eq!(
        page(&desk).margin_left,
        before.margin_left + (32. * 20. / scale).round() as u32
    );
    assert!(desk.session.undo());
    assert_eq!(page(&desk), before);
}

#[test]
fn continuous_sections_keep_pointer_and_arrow_order() {
    use ro_writer::{Columns, Section, SectionStart};
    let mut paragraphs = Vec::new();
    for (n, title) in [
        "Заголовок",
        "Первый",
        "Второй",
        "Третий",
        "Четвёртый",
        "Вывод",
    ]
    .into_iter()
    .enumerate()
    {
        let mut p = Paragraph::new(ParagraphId(n as u32), title);
        let section = Section::default();
        p.section = match n {
            0 => Some(Box::new(section)),
            4 => Some(Box::new(Section {
                start: SectionStart::Continuous,
                columns: Columns {
                    count: 2,
                    ..Columns::default()
                },
                ..section
            })),
            _ => None,
        };
        paragraphs.push(p);
    }
    let mut doc = Document::from_paragraphs(paragraphs);
    doc.last_section.start = SectionStart::Continuous;
    let mut desk = Desk::new(doc);
    assert_eq!(desk.view.pages(), 1);
    let right = desk.stage.find("Третий").unwrap();
    let left = desk.stage.find("Первый").unwrap();
    assert!(right.left() > left.left() + 100.);
    assert!((right.top() - left.top()).abs() < 1.);
    desk.send(click(right.left() + 1., right.center().y));
    assert_eq!(desk.head().0, 3);
    desk.caret(2, 0);
    for expected in [3, 4, 5] {
        desk.send(key(Key::ArrowDown, NONE));
        assert_eq!(desk.head().0, expected);
    }
    desk.send(key(Key::ArrowUp, NONE));
    assert_eq!(desk.head().0, 4);
}

#[test]
fn changing_section_kind_updates_page_count() {
    use ro_writer::{LayoutEdit as E, SectionStart as S};
    let mut desk = Desk::new(Document::from_lines(["Первый", "Второй"]));
    for (start, pages) in [(S::NextPage, 2), (S::Continuous, 1)] {
        let edit = E::Section(Some(start));
        let tx = desk
            .session
            .model()
            .layout_edit(desk.session.selection(), &edit)
            .unwrap();
        desk.session.commit(tx).unwrap();
        desk.send(vec![]);
        assert_eq!(desk.view.pages(), pages);
    }
    assert!(desk.session.undo());
    desk.send(vec![]);
    assert_eq!(desk.view.pages(), 2);
}

#[test]
fn ruler_separates_first_line_from_left_indent_at_zero() {
    for y in [6., 32.] {
        let mut desk = Desk::new(Document::from_lines(["Строка"]));
        let page = desk.session.model().last_section.page;
        let scale = ro_view_kit::SCREEN_PER_POINT;
        let x = ((1000. - page.width as f32 * scale / 20.) / 2.).round()
            + page.margin_left as f32 * scale / 20.
            + 5.;
        desk.send(press(x, y));
        desk.send(drag(x + 24., y));
        desk.send(release(x + 24., y));
        let f = &desk.session.model().paragraphs()[0].format;
        let n = (24. * 20. / scale).round() as i32;
        assert_eq!(
            (f.indent_first.unwrap_or(0), f.indent_start.unwrap_or(0)),
            if y == 6. { (n, 0) } else { (0, n) }
        );
        assert!(f.tabs.is_empty());
        assert_eq!(desk.session.model().last_section.page, page);
        assert!(desk.session.undo());
    }
}

#[test]
fn fast_ruler_drag_is_not_a_text_selection() {
    let mut desk = Desk::new(Document::from_lines(["Строка для проверки выделения"]));
    let before = *desk.session.selection();
    let page = desk.session.model().last_section.page;
    let scale = ro_view_kit::SCREEN_PER_POINT;
    let x = ((1000. - page.width as f32 * scale / 20.) / 2.).round()
        + page.margin_left as f32 * scale / 20.;
    let mut events = press(x, 6.);
    events.extend(drag(x + 30., 6.));
    events.extend(release(x + 60., 6.));
    desk.send(events);
    assert_eq!(*desk.session.selection(), before);
    assert_eq!(
        desk.session.model().paragraphs()[0].format.indent_first,
        Some((60. * 20. / scale).round() as i32)
    );
}

#[test]
fn pinch_keeps_the_same_spot_on_the_sheet() {
    let mut desk = Desk::new(Document::from_lines(["Текст"]));
    desk.send(vec![]);
    let at = egui::pos2(500., 338.);
    for (zoom, events) in [
        (2., vec![Event::PointerMoved(at), Event::Zoom(2.)]),
        (2., vec![]),
    ] {
        desk.stage.frame(events, |ui| {
            let shown = desk
                .view
                .show(ui, &mut desk.kit, &mut desk.session, zoom, true, &|_| None);
            // От верхней линейки до указателя было 300, стало 600.
            let canvas = shown.response.rect;
            assert!((canvas.top() + 38. + 600. - at.y).abs() < 1., "{canvas:?}");
            assert!((canvas.center().x - at.x).abs() < 1., "{canvas:?}");
        });
    }
}

#[test]
fn pinch_in_ruler_does_not_scroll_the_sheet() {
    let mut desk = Desk::new(Document::from_lines(["Текст"]));
    desk.send(vec![]);
    let at = egui::pos2(500., 8.);
    for (zoom, factor) in [(2., 2.), (1., 0.5)] {
        desk.stage
            .frame(vec![Event::PointerMoved(at), Event::Zoom(factor)], |ui| {
                let shown =
                    desk.view
                        .show(ui, &mut desk.kit, &mut desk.session, zoom, true, &|_| None);
                let top = shown.response.rect.top();
                assert!(top.abs() <= 1., "{top}");
            });
    }
}

/// Во время непрерывного щипка не перестраиваем заново все страницы.
/// Когда жест окончен, проверяем точную вёрстку и возврат масштаба.
#[test]
fn pinch_on_large_document_reuses_typesetting_until_release() {
    let source =
        (0..1200).map(|i| format!("Абзац {i} — длинная строка для проверки набора на странице."));
    let lines = source.collect::<Vec<_>>();
    let doc = Document::from_lines(lines.iter().map(String::as_str));
    let mut desk = Desk::new(doc);
    let at = egui::pos2(500., 338.);
    let original = desk.view.page_size(0).unwrap();
    let revision = desk.session.revision();
    assert!(desk.view.pages() > 10);
    for zoom in [1.1, 1.2, 1.3, 1.4] {
        desk.stage
            .frame(vec![Event::PointerMoved(at), Event::Zoom(1.09)], |ui| {
                let shown =
                    desk.view
                        .show(ui, &mut desk.kit, &mut desk.session, zoom, true, &|_| None);
                assert!((shown.response.rect.top() + 38. + 300. * zoom - at.y).abs() < 2.);
                assert!(ui.ctx().output(|o| o.ime.is_some()));
            });
        assert_eq!(
            desk.view.page_size(0),
            Some(original),
            "повторная вёрстка всей книги"
        );
    }
    desk.stage.frame(vec![Event::Text("Я".into())], |ui| {
        desk.view
            .show(ui, &mut desk.kit, &mut desk.session, 1.4, true, &|_| None);
    });
    let updated = desk.view.page_size(0).unwrap();
    assert!((updated.x - original.x * 1.4).abs() < 0.1);
    assert_ne!(desk.session.revision(), revision);
    assert!(desk.session.undo());
    desk.send(Vec::new());
    assert_eq!(desk.view.page_size(0), Some(original));
}

#[test]
fn thumbnails_share_the_gesture_and_quiet_frame_restores_exact_layout() {
    let doc = Document::from_lines(std::iter::repeat_n("Строка на странице", 1000));
    let mut desk = Desk::new(doc);
    let initial = desk.view.page_size(0).unwrap();
    let revision = desk.session.revision();
    let events = || {
        vec![
            Event::PointerMoved(egui::pos2(480., 338.)),
            Event::Zoom(1.5),
        ]
    };
    for (index, input) in [events(), Vec::new(), events(), Vec::new()]
        .into_iter()
        .enumerate()
    {
        if index == 3 {
            desk.view.fit_page(false);
        }
        desk.stage.frame(input, |ui| {
            let zoom = if index < 2 { 1.5 } else { 2.25 };
            desk.view
                .prepare_thumbnails(ui, &mut desk.kit, &desk.session, zoom);
            let result = desk
                .view
                .show(ui, &mut desk.kit, &mut desk.session, zoom, true, &|_| None);
            if index == 3 {
                assert!(result.response.rect.top().abs() < 1.);
            }
        });
        let size = desk.view.page_size(0).unwrap();
        match index {
            0 => assert_eq!(size, initial),
            1 | 2 => assert!((size.x - initial.x * 1.5).abs() < 0.1),
            _ => assert!(size.y < 700.),
        }
        assert_eq!(revision, desk.session.revision());
    }
}
