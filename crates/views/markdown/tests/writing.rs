//! Набор исходника и действия в предпросмотре в окне без экрана.

use egui::{Event, ImeEvent, Key, Modifiers};
use ro_i18n::Language;
use ro_markdown::{MarkdownSession, Selection, Source};
use ro_markdown_view::{MarkdownView, Mode};
use ro_stage::{Stage, click, click_with, drag, key, press, release, text};
use ro_view_kit::Kit;

const NONE: Modifiers = Modifiers::NONE;

struct Desk {
    stage: Stage,
    kit: Kit,
    view: MarkdownView,
    session: MarkdownSession,
    link: Option<String>,
}

impl Desk {
    fn new(source: &str, mode: Mode) -> Self {
        let mut desk = Self {
            stage: Stage::new(1000.0, 600.0),
            kit: Kit::new(Language::Russian),
            view: MarkdownView::new(mode),
            session: MarkdownSession::new(Source::new(source)),
            link: None,
        };
        desk.send(Vec::new());
        if mode != Mode::Preview {
            desk.send(click(200.0, 580.0));
        }
        desk
    }

    fn send(&mut self, events: Vec<Event>) {
        for events in [events, Vec::new()] {
            let (kit, view, session) = (&mut self.kit, &mut self.view, &mut self.session);
            let link = &mut self.link;
            self.stage.frame(events, |ui| {
                let shown = view.show(ui, kit, session, 1.0, true, None);
                assert_eq!(shown.error, None);
                *link = shown.link.or(link.take());
            });
        }
    }

    fn type_in(&mut self, value: &str) {
        for symbol in value.chars() {
            match symbol {
                '\n' => self.send(key(Key::Enter, NONE)),
                symbol => self.send(text(&symbol.to_string())),
            }
        }
    }

    fn source(&self) -> &str {
        self.session.model().text()
    }

    fn head(&self) -> usize {
        self.session.selection().head
    }
}

#[test]
fn typed_list_appears_in_the_preview() {
    let mut desk = Desk::new("", Mode::Split);
    desk.type_in("# План\n- раз\nдва\n\nконец");
    assert_eq!(desk.source(), "# План\n- раз\n- два\nконец");
    assert!(desk.stage.text().contains("План"));
    for _ in 0..2 {
        desk.session.undo();
    }
    assert_eq!(desk.source(), "# План\n- раз\n- два\n- ");
    desk.send(desk.stage.delete_word());
    assert!(desk.source().ends_with("- два\n"), "{}", desk.source());
}

#[test]
fn windows_line_endings_are_kept() {
    let mut desk = Desk::new("раз\r\nдва\r\n", Mode::Source);
    desk.session.select(Selection::caret(6));
    desk.type_in("\nполтора");
    assert_eq!(desk.source(), "раз\r\nполтора\r\nдва\r\n");
    desk.send(key(Key::Delete, NONE));
    assert_eq!(desk.source(), "раз\r\nполторадва\r\n");
    desk.send(key(Key::ArrowLeft, Modifiers::SHIFT));
    desk.send(key(Key::Home, Modifiers::SHIFT));
    desk.send(key(Key::Backspace, NONE));
    assert_eq!(desk.source(), "раз\r\nдва\r\n");
    desk.send(key(Key::ArrowLeft, NONE));
    assert_eq!(desk.head(), 6);
    desk.send(key(Key::ArrowRight, NONE));
    assert_eq!(desk.head(), 8);
}

#[test]
fn caret_moves_by_rows_and_keeps_the_column() {
    let mut desk = Desk::new("длинная строка\nдва\nещё одна строка\n", Mode::Source);
    let column = "длинная ст".len();
    desk.session.select(Selection::caret(column));
    desk.send(key(Key::ArrowDown, NONE));
    assert_eq!(desk.head(), "длинная строка\nдва".len());
    desk.send(key(Key::ArrowDown, NONE));
    assert_eq!(desk.head(), "длинная строка\nдва\nещё одна с".len());
    desk.send(key(Key::ArrowUp, NONE));
    desk.send(key(Key::ArrowUp, NONE));
    assert_eq!(desk.head(), column);
    desk.send(key(Key::End, Modifiers::CTRL));
    assert_eq!(desk.head(), desk.source().len());
}

#[test]
fn pointer_selects_text_and_composition_replaces_it() {
    let mut desk = Desk::new("одно слово", Mode::Source);
    let line = desk.stage.find("одно слово").unwrap();
    let y = line.center().y;
    desk.send(press(line.left() + 1.0, y));
    desk.send(drag(line.center().x, y));
    desk.send(drag(line.right() + 30.0, y));
    desk.send(release(line.right() + 30.0, y));
    assert_eq!(desk.session.selection().range(), 0..desk.source().len());
    let before = *desk.session.selection();
    desk.send(vec![Event::Ime(ImeEvent::Preedit {
        text: "ни".into(),
        active_range_chars: None,
    })]);
    assert_eq!(desk.source(), "одно слово");
    desk.send(vec![Event::Ime(ImeEvent::Commit("你".into()))]);
    assert_eq!(desk.source(), "你");
    assert!(desk.session.undo());
    assert_eq!(desk.source(), "одно слово");
    assert_eq!(*desk.session.selection(), before);
    assert!(!desk.session.undo());
    desk.send(click_with(line.left(), y, Modifiers::SHIFT));
    assert_eq!(desk.session.selection().range(), 0..0);
    let preedit = Event::Ime(ImeEvent::Preedit {
        text: "ни".to_owned(),
        active_range_chars: None,
    });
    desk.send(vec![preedit]);
    assert_eq!(desk.source(), "одно слово");
    desk.send(vec![Event::Ime(ImeEvent::Commit("你".to_owned()))]);
    assert_eq!(desk.source(), "你одно слово");
}

#[test]
fn task_is_marked_in_the_preview() {
    let mut desk = Desk::new("- [ ] Сверить отчёт\n- [x] Скан\n", Mode::Preview);
    let line = desk.stage.find("Сверить отчёт").unwrap();
    desk.send(click(line.left() - 15.0, line.center().y));
    assert_eq!(desk.source(), "- [x] Сверить отчёт\n- [x] Скан\n");
    desk.session.undo();
    assert_eq!(desk.source(), "- [ ] Сверить отчёт\n- [x] Скан\n");
}

#[test]
fn link_is_reported_only_after_a_click() {
    let source = "Смотри [сайт](https://example.com) и ![схема](https://example.com/a.png)\n\n\
        | а | б |\n|---|--:|\n| 1 | <b>2</b> |\n";
    let mut desk = Desk::new(source, Mode::Preview);
    assert_eq!(desk.link, None);
    assert!(desk.stage.text().contains("[рисунок: схема]"));
    assert!(desk.stage.text().contains("<b>"));
    let link = desk.stage.find("сайт").unwrap().center();
    desk.send(click(link.x, link.y));
    assert_eq!(desk.link.as_deref(), Some("https://example.com"));
}

#[test]
#[ignore = "замер задержки ввода в release на крупных файлах"]
fn large_markdown_typing_latency() {
    for mib in [1, 4, 20] {
        let unit = "> - [ ] Сверить **данные** и `code`\n\n";
        let size = mib << 20;
        let mut source = unit.repeat(size / unit.len());
        source.push_str(&" ".repeat(size - source.len()));
        let started = std::time::Instant::now();
        let mut desk = Desk::new(&source, Mode::Source);
        let open = started.elapsed();
        desk.send(key(Key::Home, Modifiers::CTRL));
        assert_eq!(desk.head(), 0);
        let mut elapsed = Vec::new();
        for _ in 0..60 {
            let started = std::time::Instant::now();
            desk.type_in("я");
            elapsed.push(started.elapsed());
        }
        assert_eq!(
            desk.source().strip_prefix(&"я".repeat(60)),
            Some(source.as_str())
        );
        elapsed.sort();
        eprintln!(
            "{mib} MiB open={open:?} p50={:?} p95={:?}",
            elapsed[29], elapsed[56]
        );
    }
}

#[test]
fn enter_respects_quoted_tasks_and_literal_blocks() {
    for (before, after) in [
        ("> > 9) [X] Да", "> > 9) [X] Да\n> > 10) [ ] "),
        (">   - [ ] ", ">   "),
        ("> > ", "> "),
        ("~~~md\n- [x] пример", "~~~md\n- [x] пример\n"),
        ("---\n- элемент", "---\n- элемент\n"),
        ("> ```md\r\n> - пример", "> ```md\r\n> - пример\r\n> "),
    ] {
        let mut desk = Desk::new(before, Mode::Source);
        desk.session.select(Selection::caret(before.len()));
        desk.type_in("\n");
        assert_eq!(desk.source(), after);
        assert!(desk.session.undo());
        assert_eq!(desk.source(), before);
    }
}

#[test]
fn long_document_opens_at_once_and_jumps_to_the_end() {
    let source: String = (0..60_000)
        .map(|line| format!("Строка {line}\n\n"))
        .collect();
    let started = std::time::Instant::now();
    let mut desk = Desk::new(&source, Mode::Split);
    desk.send(key(Key::End, Modifiers::CTRL));
    assert_eq!(desk.head(), source.len());
    // Прокрутка плавная, поэтому занимает несколько кадров.
    (0..10).for_each(|_| desk.send(Vec::new()));
    assert!(desk.stage.text().contains("Строка 59999"));
    desk.type_in("ещё");
    assert!(desk.source().ends_with("ещё"));
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

#[test]
fn formula_is_drawn_and_unknown_notation_stays_text() {
    let find = |source: &str, parts: &[&str]| {
        let desk = Desk::new(source, Mode::Preview);
        let places: Vec<_> = parts.iter().map(|part| desk.stage.find(part)).collect();
        (desk.stage.text(), places)
    };
    let (text, places) = find("до $\\frac{7}{9}$ после", &["до \u{F0000} после", "7", "9"]);
    assert!(!text.contains("frac"), "{text}");
    let [Some(line), Some(top), Some(bottom)] = places[..] else {
        panic!("{text}");
    };
    // Числитель над знаменателем, черта дроби идёт посередине строки.
    assert!(top.bottom() <= bottom.top());
    assert!((top.bottom()..bottom.top()).contains(&line.center().y));
    assert!(line.left() < top.left() && top.right() < line.right());

    // Формула между `$$` стоит отдельной строкой посередине.
    let (_, places) = find("до $$7$$ после", &["до ", "7", "после"]);
    let [Some(before), Some(apart), Some(after)] = places[..] else {
        panic!("{places:?}");
    };
    assert!(before.bottom() <= apart.top() && apart.bottom() <= after.top());
    assert!(apart.left() > before.right());
    assert!((after.left() - before.left()).abs() < 2.0);

    // Неизвестная команда не пропадает: показана вся запись.
    let (text, _) = find("$\\frac{7}{\\foo}$", &[]);
    assert!(text.contains("\\frac{7}{\\foo}"), "{text}");
}

#[test]
fn table_cell_opens_in_preview_and_accepts_alignment() {
    let source = "| А | Сумма |\n|---|---|\n| 3 | 4 |";
    for mode in [Mode::Preview, Mode::Visual] {
        let mut desk = Desk::new(&format!("Вводная\n\n{source}\n\nКонец"), mode);
        let point = desk.stage.find("Сумма").unwrap().center();
        desk.send(click(point.x, point.y));
        let button = desk.stage.find("Справа").unwrap().center();
        desk.send(click(button.x, button.y));
        assert!(desk.source().contains("|---|---:|"));
        assert!(desk.session.undo());
        assert!(desk.source().contains(source));
    }
}

#[test]
fn cell_dialog_centers_the_value_in_the_field() {
    let source = "| А | Сумма |\n|---|---|\n| 3 | 106 |";
    let mut desk = Desk::new(source, Mode::Preview);
    desk.stage.ctx.enable_accesskit();
    ro_view_kit::apply(&desk.stage.ctx, &desk.kit.colors);
    desk.send(Vec::new());
    let point = desk.stage.find("Сумма").unwrap().center();
    desk.send(click(point.x, point.y));
    desk.send(key(Key::A, Modifiers::COMMAND));
    desk.send(text("107"));
    let tree = desk.stage.accessibility().unwrap();
    let field = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == egui::accesskit::Role::TextInput)
        .unwrap()
        .1
        .bounds()
        .unwrap();
    let shape = desk.stage.text_shape("107").unwrap();
    let line = shape.galley.rect.translate(shape.pos.to_vec2());
    assert!(
        (f64::from(line.center().y) - (field.y0 + field.y1) / 2.).abs() <= 1.,
        "{line:?} in {field:?}"
    );
}

#[test]
fn pinch_keeps_the_line_or_preview_block_at_the_pointer() {
    let source = (0..100).map(|i| format!("Line{i}\n\n")).collect::<String>();
    for mode in [Mode::Source, Mode::Visual, Mode::Preview] {
        let mut desk = Desk::new(&source, mode);
        desk.send(vec![]);
        let at = desk.stage.find("Line8").unwrap().center();
        for events in [
            vec![Event::PointerMoved(at), Event::Zoom(1.5)],
            vec![],
            vec![],
        ] {
            desk.stage.frame(events, |ui| {
                desk.view
                    .show(ui, &mut desk.kit, &mut desk.session, 1.5, true, None);
            });
        }
        let line = desk.stage.find("Line8").unwrap();
        assert!(
            (line.center().y - at.y).abs() < 5.,
            "{mode:?} {line:?} {at:?}"
        );
    }
}

#[test]
fn pinch_in_top_padding_returns_to_first_line() {
    let source = (0..100).map(|i| format!("Line{i}\n\n")).collect::<String>();
    for mode in [Mode::Source, Mode::Visual, Mode::Preview] {
        let mut desk = Desk::new(&source, mode);
        desk.send(vec![]);
        let before = desk.stage.find("Line0").unwrap().top();
        for (zoom, factor) in [(2., 2.), (1., 0.5)] {
            let at = egui::pos2(100., 5.);
            for events in [vec![Event::PointerMoved(at), Event::Zoom(factor)], vec![]] {
                desk.stage.frame(events, |ui| {
                    desk.view
                        .show(ui, &mut desk.kit, &mut desk.session, zoom, true, None);
                });
            }
        }
        let after = desk.stage.find("Line0").unwrap().top();
        assert!((before - after).abs() <= 1., "{mode:?} {before} {after}");
    }
}
