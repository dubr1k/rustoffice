//! Правка, сохранение и закрытие документов.

use std::fs;
use std::time::{Duration, Instant};

use egui::{Event, Key, Modifiers, ViewportCommand};
use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::Language;
use ro_stage::{click, text};

use crate::desk::{COMMAND, Desk, file, folder, options};

#[test]
fn four_editors_are_typed_into_and_saved() {
    let folder = folder("saving");
    let files = vec![
        file(&folder, DocumentKind::Writer, "a.docx"),
        file(&folder, DocumentKind::Sheets, "b.xlsx"),
        file(&folder, DocumentKind::Slides, "c.pptx"),
        file(&folder, DocumentKind::Markdown, "d.md"),
    ];
    let mut desk = Desk::new(&folder.join("state"), files.clone());
    // Вкладки стоят в порядке файлов, активна последняя.
    let names: Vec<_> = desk
        .app
        .window()
        .tabs()
        .iter()
        .map(|tab| &tab.name)
        .collect();
    assert_eq!(names, ["a.docx", "b.xlsx", "c.pptx", "d.md"]);
    for path in &files {
        // С последней вкладки Ctrl+Tab ведёт к первой.
        desk.press(Key::Tab, COMMAND);
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(desk.app.window().active().unwrap().name, name);
        if name.ends_with("pptx") {
            desk.press(Key::Tab, Modifiers::NONE);
            desk.press(Key::Enter, Modifiers::NONE);
        }
        desk.send(text("50"));
        if name.ends_with("xlsx") {
            desk.press(Key::Enter, Modifiers::NONE);
        }
        assert!(desk.document().is_dirty(), "{name}");
        desk.press(Key::S, COMMAND);
        desk.wait("сохранение", |desk| !desk.document().is_dirty());
        assert!(desk.sees(&format!("«{name}» сохранён.")));
    }
    for path in files {
        let document = OpenDocument::open(fs::read(&path).unwrap(), &options()).unwrap();
        let found = ro_shell::find::find(&document, "50", Language::Russian);
        assert_eq!(found.len(), 1, "{}", path.display());
    }
}

#[test]
fn document_search_selects_editable_text_in_each_source_language() {
    let root = folder("search-sources");
    let samples = [
        ("py", "Python", "count = 17"),
        ("rs", "Rust", "const COUNT: u32 = 17;"),
        ("c", "C", "int count = 17;"),
        ("cpp", "C++", "constexpr int count = 17;"),
        ("swift", "Swift", "let count = 17"),
        ("js", "JavaScript", "const count = 17;"),
        ("ts", "TypeScript", "const count: number = 17;"),
        ("java", "Java", "class Demo { int count = 17; }"),
        ("kt", "Kotlin", "val count = 17"),
        ("go", "Go", "package demo\n\nconst count = 17"),
        ("cs", "C#", "int count = 17;"),
        ("sh", "Shell", "count=17"),
        ("sql", "SQL", "SELECT 17 AS count;"),
        ("json", "JSON", r#"{"count": 17}"#),
        ("yaml", "YAML", "count: 17"),
        ("toml", "TOML", "count = 17"),
    ];
    let files = samples.map(|(ext, _, source)| {
        let file = root.join(format!("sample.{ext}"));
        fs::write(&file, source).unwrap();
        file
    });
    let mut desk = Desk::new(&root.join("state"), files.to_vec());
    for (file, (_, language, source)) in files.iter().zip(samples) {
        desk.press(Key::Tab, COMMAND);
        assert!(desk.sees(language), "{language}");
        desk.choose("Найти в документе");
        desk.send(text("17"));
        desk.wait(language, |desk| desk.sees("1 из 1"));
        desk.press(Key::Escape, Modifiers::NONE);
        desk.send(text("42"));
        assert!(desk.document().is_dirty(), "{language}");
        desk.press(Key::S, COMMAND);
        desk.wait(language, |desk| !desk.document().is_dirty());
        assert_eq!(
            fs::read_to_string(file).unwrap(),
            source.replace("17", "42"),
            "{language}"
        );
    }
}

#[test]
fn late_ime_commit_does_not_follow_the_user_into_another_tab() {
    let folder = folder("composition-switch");
    let mut desk = Desk::new(&folder, Vec::new());
    desk.press(Key::N, COMMAND);
    desk.send(vec![Event::Ime(egui::ImeEvent::Preedit {
        text: "ожидание".into(),
        active_range_chars: None,
    })]);
    desk.press(Key::N, COMMAND);
    desk.send(vec![
        Event::Ime(egui::ImeEvent::Preedit {
            text: String::new(),
            active_range_chars: None,
        }),
        Event::Ime(egui::ImeEvent::Commit("чужой текст".into())),
    ]);
    assert!(!desk.document().is_dirty());
    desk.press(Key::Tab, COMMAND);
    assert!(!desk.sees("ожидание"));
    assert!(!desk.document().is_dirty());
    desk.send(text("Новый ввод"));
    assert!(desk.document().is_dirty());
}

#[test]
fn empty_preedit_before_switch_does_not_detach_pending_commit() {
    let mut desk = Desk::new(&folder("composition-delayed"), Vec::new());
    desk.press(Key::N, COMMAND);
    let preedit = |text: &str| {
        Event::Ime(egui::ImeEvent::Preedit {
            text: text.into(),
            active_range_chars: None,
        })
    };
    let commit = |text: &str| Event::Ime(egui::ImeEvent::Commit(text.into()));
    desk.send(vec![preedit("に")]);
    desk.send(vec![preedit("")]);
    desk.press(Key::N, COMMAND);
    desk.send(vec![commit("日")]);
    assert_eq!(desk.writer_text(), "");
    desk.send(vec![preedit("あ"), preedit(""), commit("愛")]);
    assert_eq!(desk.writer_text(), "愛");
    desk.press(Key::Z, COMMAND);
    assert_eq!(desk.writer_text(), "");
}

#[test]
fn composition_cannot_move_from_a_document_to_search() {
    let mut desk = Desk::new(&folder("composition-focus"), Vec::new());
    desk.press(Key::N, COMMAND);
    desk.send(vec![Event::Ime(egui::ImeEvent::Preedit {
        text: "кандидат".into(),
        active_range_chars: None,
    })]);
    desk.press(Key::F, COMMAND);
    desk.send(vec![Event::Ime(egui::ImeEvent::Commit(
        "чужой запрос".into(),
    ))]);
    assert!(!desk.sees("чужой запрос"));
    assert!(!desk.document().is_dirty());
    desk.send(text("новый запрос"));
    assert!(desk.sees("новый запрос"));
}

#[test]
fn emoji_selection_reports_one_character_and_survives_theme_change() {
    let mut desk = Desk::new(&folder("emoji-inspector"), Vec::new());
    desk.press(Key::N, COMMAND);
    desk.send(text("Тест🙂"));
    desk.press(Key::ArrowLeft, Modifiers::SHIFT);
    assert!(desk.sees("1 из 5 зн."));
    assert!(desk.sees("Символов в выделении"));
    desk.open_commands();
    desk.send(text("Тёмная тема"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert_eq!(desk.app.window().theme, ro_shell::Theme::Dark);
    assert!(desk.sees("1 из 5 зн."));
    desk.send(text("!"));
    assert_eq!(desk.writer_text(), "Тест!");
    desk.press(Key::Z, COMMAND);
    assert_eq!(desk.writer_text(), "Тест🙂");
    assert!(desk.sees("1 из 5 зн."));
}

#[test]
fn inspector_preserves_selection() {
    let folder = folder("inspector");
    let mut desk = Desk::new(&folder, Vec::new());
    desk.press(Key::N, COMMAND);
    desk.send(text("Тест"));
    desk.press(Key::Home, Modifiers::SHIFT);
    let selection = |desk: &Desk| match desk.document() {
        OpenDocument::Writer(opened) => *opened.session.selection(),
        _ => panic!("активен не Writer"),
    };
    let before = selection(&desk);
    assert_eq!((before.anchor.offset, before.head.offset), (8, 0));
    assert!(desk.sees("Абзац"));
    desk.press(Key::Num2, COMMAND);
    assert!(!desk.sees("Интервал после"));
    assert_eq!(
        (selection(&desk), desk.writer_text()),
        (before, "Тест".into())
    );
    // Фокус остался в документе: набор заменяет выделение.
    desk.send(text("По"));
    assert_eq!(desk.writer_text(), "По");
    desk.press(Key::Z, COMMAND);
    assert_eq!(
        (selection(&desk), desk.writer_text()),
        (before, "Тест".into())
    );
}

#[test]
fn unsaved_tab_is_closed_only_after_an_answer() {
    let folder = folder("closing");
    let mut desk = Desk::new(&folder, Vec::new());
    desk.press(Key::N, COMMAND);
    desk.send(text("черновик"));
    desk.press(Key::W, COMMAND);
    assert!(desk.sees("Несохранённые правки пропадут."));
    desk.press(Key::Escape, Modifiers::NONE);
    assert_eq!(desk.app.window().tabs().len(), 1);
    // После отмены документ снова принимает ввод.
    desk.send(text("!"));
    assert_eq!(desk.writer_text(), "черновик!");
    desk.press(Key::W, COMMAND);
    desk.click_on("Не сохранять");
    assert!(desk.app.window().tabs().is_empty());
    assert!(desk.sees("Презентация"));
}

#[test]
fn window_stays_open_until_documents_are_saved() {
    let folder = folder("quitting");
    let path = file(&folder, DocumentKind::Markdown, "a.md");
    let mut desk = Desk::new(&folder.join("state"), vec![path.clone()]);
    desk.send(text("итог"));
    desk.stage.is_closing = true;
    desk.stage.frame(Vec::new(), |ui| desk.app.show(ui));
    let commands = desk.stage.commands();
    assert!(commands.contains(&ViewportCommand::CancelClose));
    desk.send(Vec::new());
    assert!(desk.sees("Сохранить документы?"));
    desk.click_on("Сохранить");
    let started = Instant::now();
    while !desk.stage.commands().contains(&ViewportCommand::Close) {
        assert!(started.elapsed() < Duration::from_secs(20), "закрытие");
        desk.stage.frame(Vec::new(), |ui| desk.app.show(ui));
    }
    assert_eq!(fs::read_to_string(path).unwrap(), "итог");
    desk.stage.is_closing = true;
    desk.stage.frame(Vec::new(), |ui| desk.app.show(ui));
    let commands = desk.stage.commands();
    assert!(!commands.contains(&ViewportCommand::CancelClose));
}

#[test]
fn file_changed_outside_is_not_replaced() {
    let folder = folder("conflict");
    let path = file(&folder, DocumentKind::Markdown, "a.md");
    let mut desk = Desk::new(&folder.join("state"), vec![path.clone()]);
    desk.send(text("моё"));
    fs::write(&path, "чужое").unwrap();
    desk.press(Key::S, COMMAND);
    desk.wait("отказ", |desk| desk.sees("«a.md» не сохранён"));
    assert!(desk.sees("Сохранить копию…"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "чужое");
    desk.press(Key::Escape, Modifiers::NONE);
    assert!(desk.document().is_dirty());
}

#[test]
fn draft_survives_a_crash() {
    let folder = folder("drafts");
    let mut desk = Desk::new(&folder, Vec::new());
    desk.press(Key::N, COMMAND);
    desk.send(text("важное"));
    // Карточка `.json` появляется последней, до неё видны временные файлы.
    let has_draft = |_: &Desk| {
        let mut files = fs::read_dir(folder.join("drafts")).unwrap().flatten();
        files.any(|file| file.path().extension().is_some_and(|name| name == "json"))
    };
    desk.wait("черновик", has_draft);
    // Программа исчезла, не закрыв документ.
    drop(desk);
    let mut desk = Desk::new(&folder, Vec::new());
    assert!(desk.sees("Несохранённые документы прошлого запуска"));
    desk.click_on("Восстановить");
    desk.wait("восстановление", |desk| {
        !desk.app.window().tabs().is_empty()
    });
    assert_eq!(desk.writer_text(), "важное");
    let name = &desk.app.window().active().unwrap().name;
    assert_eq!(name, "Без названия (восстановлено).docx");
    desk.send(text("!"));
    let edited = desk.writer_text();
    assert_ne!(edited, "важное");
    desk.press(Key::Z, COMMAND);
    assert_eq!(desk.writer_text(), "важное");
    desk.press(Key::Z, COMMAND | Modifiers::SHIFT);
    assert_eq!(desk.writer_text(), edited);
}

#[test]
fn editor_tint_is_independent_of_theme_and_survives_restart() {
    let folder = folder("editor-tint");
    let settings = folder.join("settings.json");
    fs::write(&settings, r#"{"theme":"dark"}"#).unwrap();
    let mut desk = Desk::new(&folder, Vec::new());
    let toggle = |desk: &mut Desk| {
        desk.open_commands();
        desk.send(text("Цвет окна по редактору"));
        desk.press(Key::Enter, Modifiers::NONE);
    };
    assert!(!desk.app.window().editor_tint);
    toggle(&mut desk);
    desk.wait("цвет окна", |_| {
        fs::read_to_string(&settings).is_ok_and(|s| s.contains(r#""editor_tint": true"#))
    });
    drop(desk);
    let mut desk = Desk::new(&folder, Vec::new());
    desk.press(Key::N, COMMAND);
    assert!(desk.app.window().editor_tint);
    assert_eq!(desk.app.window().theme, ro_shell::Theme::Dark);
    assert!(!desk.document().is_dirty());
    desk.send(text("Тест🙂"));
    desk.press(Key::ArrowLeft, Modifiers::SHIFT);
    toggle(&mut desk);
    desk.wait("обычный цвет окна", |_| {
        fs::read_to_string(&settings).is_ok_and(|s| s.contains(r#""editor_tint": false"#))
    });
    assert!(!desk.app.window().editor_tint);
    assert_eq!(desk.app.window().theme, ro_shell::Theme::Dark);
    desk.send(text("!"));
    assert_eq!(desk.writer_text(), "Тест!");
    desk.press(Key::Z, COMMAND);
    assert_eq!(desk.writer_text(), "Тест🙂");
}

#[test]
fn palette_switches_language_and_theme() {
    let folder = folder("palette");
    let mut desk = Desk::new(&folder, Vec::new());
    desk.open_commands();
    assert!(desk.sees("Новая таблица"));
    desk.send(text("english"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert!(desk.sees("Spreadsheet") && !desk.sees("Таблица"));
    desk.open_commands();
    desk.send(text("dark"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert_eq!(desk.app.window().theme, ro_shell::Theme::Dark);
    let settings = folder.join("settings.json");
    desk.wait("настройки", |_| {
        fs::read_to_string(&settings).is_ok_and(|text| text.contains("dark"))
    });
    drop(desk);
    let desk = Desk::new(&folder, Vec::new());
    assert_eq!(desk.app.window().theme, ro_shell::Theme::Dark);
    assert!(desk.sees("Spreadsheet"));
}

#[test]
fn text_is_found_and_replaced() {
    let folder = folder("finding");
    let mut desk = Desk::new(&folder, Vec::new());
    desk.press(Key::N, COMMAND);
    desk.send(text("раз два раз"));
    desk.press(Key::F, COMMAND);
    desk.send(text("РАЗ"));
    desk.wait("поиск", |desk| desk.sees("1 из 2"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert!(desk.sees("2 из 2"));
    desk.click_on("Заменить на");
    desk.send(text("три"));
    desk.click_on("Заменить все");
    assert_eq!(desk.writer_text(), "три два три");
    assert!(desk.sees("Замен: 2."));
    desk.press(Key::Escape, Modifiers::NONE);
    desk.press(Key::Z, COMMAND);
    assert_eq!(desk.writer_text(), "раз два раз");
}

#[test]
fn clipboard_belongs_to_the_focused_place() {
    let folder = folder("clipboard");
    let mut desk = Desk::new(&folder, Vec::new());
    desk.press(Key::N, COMMAND);
    desk.send(text("слово"));
    desk.press(Key::A, COMMAND);
    desk.stage.frame(vec![Event::Copy], |ui| desk.app.show(ui));
    assert_eq!(desk.stage.copied().as_deref(), Some("слово"));
    desk.send(vec![Event::Paste("другое".to_owned())]);
    assert_eq!(desk.writer_text(), "другое");
    // Открытое поле поиска забирает вставку себе.
    desk.press(Key::F, COMMAND);
    desk.send(vec![Event::Paste("запрос".to_owned())]);
    assert_eq!(desk.writer_text(), "другое");
    assert!(desk.sees("запрос"));
}

#[test]
fn slideshow_takes_the_window_and_returns_it() {
    let folder = folder("slideshow");
    let mut desk = Desk::new(&folder, Vec::new());
    desk.open_commands();
    desk.send(text("презентация"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert_eq!(desk.document().kind(), DocumentKind::Slides);
    assert!(desk.sees("Пропускать при показе"));
    desk.press(Key::F5, Modifiers::NONE);
    assert!(!desk.sees("Пропускать при показе"));
    desk.press(Key::Escape, Modifiers::NONE);
    assert!(desk.sees("Пропускать при показе"));
}

#[test]
fn equation_is_edited_in_the_inspector() {
    let folder = folder("equations");
    let path = folder.join("formulas.docx");
    fs::write(&path, ro_fixtures::equations()).unwrap();
    let mut desk = Desk::new(&folder.join("state"), vec![path.clone()]);
    let labels = |desk: &Desk| -> Vec<String> {
        let OpenDocument::Writer(opened) = desk.document() else {
            panic!("активен не Writer");
        };
        let paragraphs = opened.session.model().paragraphs().iter();
        let objects = paragraphs.flat_map(|paragraph| paragraph.content.objects());
        objects.map(|object| object.label.clone()).collect()
    };
    let before = labels(&desk);
    assert!(!desk.sees("Запись как в LaTeX"));
    // Формула нарисована дробью, щелчок по знаменателю попадает в неё.
    desk.click_on("b");
    assert!(desk.sees("Запись как в LaTeX"));
    // Поле стоит сразу под подписью.
    let into_field = |desk: &mut Desk| {
        let label = desk.stage.find("Запись как в LaTeX").unwrap();
        let (x, y) = (label.left() + 20.0, label.bottom() + 14.0);
        desk.send(ro_stage::click(x, y));
        desk.press(Key::A, COMMAND);
    };
    into_field(&mut desk);
    desk.send(text(r"\frac{a}{"));
    assert!(desk.sees("формула не закончена, не хватает }"));
    assert_eq!(labels(&desk), before);
    desk.send(text("b}"));
    assert!(!desk.sees("не закончена"));
    desk.click_on("Заменить формулу");
    assert_eq!(labels(&desk)[0], r"\frac{a}{b}");
    assert_eq!(labels(&desk)[1..], before[1..]);

    // Щелчок по другой формуле переносит готовую запись в прежнюю.
    into_field(&mut desk);
    desk.send(text("x^2"));
    desk.click_on("∑");
    assert_eq!(labels(&desk)[0], "x^2");
    assert_eq!(labels(&desk)[1..], before[1..]);
    desk.press(Key::Z, COMMAND);
    desk.press(Key::Z, COMMAND);
    assert_eq!(labels(&desk), before);

    // Недописанная запись ждёт, пока курсор ходит по документу и вкладкам.
    desk.click_on("b");
    into_field(&mut desk);
    desk.send(text(r"\sqrt{недописано"));
    desk.click_on("∑");
    assert!(!desk.sees("недописано"));
    desk.press(Key::N, COMMAND);
    desk.press(Key::W, COMMAND);
    desk.click_on("b");
    assert!(desk.sees(r"\sqrt{недописано"));
    assert_eq!(labels(&desk), before);

    // Формулу в рамке показывает, но не даёт менять.
    desk.click_on("E=mc");
    assert!(desk.sees("не умеет записывать"));
    assert!(!desk.sees("Заменить формулу"));
}

/// Экран 1920 × 1080 при масштабе 150 % меньше окна: оно разворачивается один
/// раз. Большому экрану это не нужно.
#[cfg(not(target_os = "macos"))]
#[test]
fn oversized_window_is_maximized_once() {
    use egui::{Rect, ViewportCommand, pos2, vec2};
    let maximized = |desk: &Desk| {
        let commands = desk.stage.commands();
        commands.contains(&ViewportCommand::Maximized(true))
    };
    let place = Rect::from_min_size(pos2(112.0, 104.0), vec2(1296.0, 859.0));
    for (screen, expected) in [(vec2(1280.0, 720.0), true), (vec2(1920.0, 1080.0), false)] {
        let root = folder("window-fit");
        let mut desk = Desk::new(&root, Vec::new());
        desk.stage.monitor = Some((screen, place));
        let mut seen = 0;
        for _ in 0..3 {
            desk.stage.frame(Vec::new(), |ui| desk.app.show(ui));
            seen += usize::from(maximized(&desk));
        }
        assert_eq!(seen, usize::from(expected), "{screen:?}");
    }
}

/// Между щелчками прошло 0,4 с: Windows и macOS считают это двойным щелчком.
#[test]
fn slow_double_click_selects_the_word() {
    let folder = folder("slow-double-click");
    let mut desk = Desk::new(&folder, Vec::new());
    desk.press(Key::N, COMMAND);
    desk.send(text("одно слово"));
    let word = desk.stage.find("одно слово").unwrap();
    let (x, y) = (word.left() + 6.0, word.center().y);
    desk.stage
        .frame(ro_stage::click(x, y), |ui| desk.app.show(ui));
    for _ in 0..3 {
        desk.stage.frame(Vec::new(), |ui| desk.app.show(ui));
    }
    desk.send(ro_stage::click(x, y));
    desk.send(text("Это"));
    assert_eq!(desk.writer_text(), "Это слово");
}

#[test]
fn pagination_checkbox_changes_the_paragraph_and_undo_restores_inheritance() {
    let dir = folder("pagination");
    let path = file(&dir, DocumentKind::Writer, "test.docx");
    let mut desk = Desk::tall(&dir.join("state"), vec![path]);
    let value = |desk: &Desk| {
        let OpenDocument::Writer(doc) = desk.document() else {
            panic!("ожидался DOCX")
        };
        doc.session.model().paragraphs()[0].format.keep_lines
    };
    desk.send(vec![]);
    assert_eq!(value(&desk), None);
    desk.click_on("Не разрывать абзац");
    assert_eq!(value(&desk), Some(true));
    desk.press(Key::Z, COMMAND);
    assert_eq!(value(&desk), None);
}

#[test]
fn writer_layout_panel_and_page_number() {
    let dir = folder("writer-layout-panel");
    let path = file(&dir, DocumentKind::Writer, "style.docx");
    let mut desk = Desk::tall(&dir.join("state"), vec![path]);
    desk.send(vec![]);
    desk.click_on("0 пт");
    desk.send(text("12,5"));
    desk.press(Key::Enter, Modifiers::NONE);
    let OpenDocument::Writer(doc) = desk.document() else {
        panic!()
    };
    assert_eq!(
        doc.session.model().paragraphs()[0].format.space_before,
        Some(250)
    );
    desk.click_on("Колонтитулы");
    for _ in 0..15 {
        desk.send(vec![]);
    }
    // Первым стоит верхний колонтитул: номер добавляется, пока он открыт.
    desk.click_on("Открыть для правки");
    desk.send(vec![]);
    desk.click_on("Номер страницы");
    let OpenDocument::Writer(doc) = desk.document() else {
        panic!()
    };
    assert_eq!(
        doc.session.model().whole().band(None, 0).unwrap().1.text(),
        "{PAGE}"
    );
    desk.press(Key::Z, COMMAND);
    let OpenDocument::Writer(doc) = desk.document() else {
        panic!()
    };
    assert!(doc.session.model().whole().band(None, 0).is_none());
}

#[test]
fn writer_sizes_in_inspector() {
    let dir = folder("writer-sizes");
    let path = dir.join("sizes.docx");
    fs::write(
        &path,
        include_bytes!("../../../../fixtures/synthetic/W01.docx"),
    )
    .unwrap();
    let mut desk = Desk::tall(&dir.join("state"), vec![path]);
    desk.send(vec![]);
    desk.click_on("Показатель");
    desk.send(vec![]);
    desk.click_on("150 пт");
    desk.send(text("180"));
    desk.press(Key::Enter, Modifiers::NONE);
    let OpenDocument::Writer(doc) = desk.document() else {
        panic!()
    };
    assert_eq!(doc.session.model().tables[0].widths, [3600, 2400]);
    desk.press(Key::Z, COMMAND);
    let OpenDocument::Writer(doc) = desk.document() else {
        panic!()
    };
    assert_eq!(doc.session.model().tables[0].widths, [3000, 3000]);
}

#[test]
fn writer_table_lines_in_window() {
    let dir = folder("writer-lines");
    let path = dir.join("lines.docx");
    let bytes = include_bytes!("../../../../fixtures/synthetic/W01.docx");
    fs::write(&path, bytes).unwrap();
    let mut desk = Desk::new(&dir.join("state"), vec![path]);
    let size = |desk: &Desk| {
        let OpenDocument::Writer(doc) = desk.document() else {
            panic!()
        };
        let table = &doc.session.model().tables[0];
        (table.rows, table.columns)
    };
    desk.send(vec![]);
    desk.click_on("Показатель");
    desk.send(vec![]);
    desk.click_on("Строка ниже");
    desk.send(vec![]);
    assert_eq!(size(&desk), (4, 2));
    desk.click_on("Столбец справа");
    desk.send(vec![]);
    assert_eq!(size(&desk), (4, 3));
    desk.click_on("Удалить строку");
    desk.send(vec![]);
    assert_eq!(size(&desk), (3, 3));
    for _ in 0..3 {
        desk.press(Key::Z, COMMAND);
    }
    assert_eq!(size(&desk), (3, 2));
    // Tab в последней ячейке добавляет строку.
    desk.click_on("12,5");
    desk.press(Key::Tab, Modifiers::NONE);
    desk.send(text("новая"));
    assert_eq!(size(&desk), (4, 2));
    let OpenDocument::Writer(doc) = desk.document() else {
        panic!()
    };
    let cell = doc.session.model().cell(0, 3, 0).next().unwrap();
    assert_eq!(cell.visible_text(), "новая");
}

#[test]
fn writer_merges_cells_in_window() {
    let dir = folder("writer-merge");
    let path = dir.join("merge.docx");
    let bytes = include_bytes!("../../../../fixtures/synthetic/W01.docx");
    fs::write(&path, bytes).unwrap();
    let mut desk = Desk::new(&dir.join("state"), vec![path]);
    let spans = |desk: &Desk| {
        let OpenDocument::Writer(doc) = desk.document() else {
            panic!()
        };
        let table = &doc.session.model().tables[0];
        table
            .spans
            .iter()
            .map(|(at, size)| (*at, *size))
            .collect::<Vec<_>>()
    };
    desk.send(vec![]);
    desk.click_on("Показатель");
    // Без выделенных ячеек кнопка недоступна.
    desk.click_on("Объединить ячейки");
    desk.send(vec![]);
    assert_eq!(spans(&desk), []);
    desk.click_on("Показатель");
    desk.press(Key::ArrowDown, Modifiers::SHIFT);
    desk.send(vec![]);
    desk.click_on("Объединить ячейки");
    desk.send(vec![]);
    assert_eq!(spans(&desk), [((0, 0), (2, 1))]);
    // Курсор остался в объединённой ячейке.
    desk.click_on("Разделить ячейку");
    desk.send(vec![]);
    assert_eq!(spans(&desk), []);
    desk.press(Key::Z, COMMAND);
    assert_eq!(spans(&desk), [((0, 0), (2, 1))]);
    desk.press(Key::Z, COMMAND);
    assert_eq!(spans(&desk), []);
    desk.press(Key::Z, COMMAND | Modifiers::SHIFT);
    assert_eq!(spans(&desk), [((0, 0), (2, 1))]);
}

#[test]
fn writer_table_borders_in_window() {
    let dir = folder("writer-borders");
    let path = dir.join("borders.docx");
    fs::write(
        &path,
        include_bytes!("../../../../fixtures/synthetic/W01.docx"),
    )
    .unwrap();
    let mut desk = Desk::tall(&dir.join("state"), vec![path]);
    let borders = |desk: &Desk| {
        let OpenDocument::Writer(doc) = desk.document() else {
            panic!()
        };
        doc.session.model().tables[0].borders.visible()
    };
    desk.send(vec![]);
    desk.click_on("Показатель");
    desk.send(vec![]);
    assert_eq!(borders(&desk), Some(true));
    desk.click_on("0,5 пт");
    desk.send(text("1,125"));
    desk.press(Key::Enter, Modifiers::NONE);
    let OpenDocument::Writer(doc) = desk.document() else {
        panic!()
    };
    assert_eq!(doc.session.model().tables[0].border_styles[0].eighths, 9);
    desk.press(Key::Z, COMMAND);
    desk.send(vec![]);
    desk.choose("Цвет линии");
    desk.send(vec![]);
    desk.choose("Красный");
    desk.send(vec![]);
    let OpenDocument::Writer(doc) = desk.document() else {
        panic!()
    };
    assert_eq!(
        doc.session.model().tables[0].border_styles[0].color,
        Some([192, 0, 0])
    );
    desk.press(Key::Z, COMMAND);
    desk.send(vec![]);
    desk.click_on("Верхняя");
    desk.send(vec![]);
    assert_eq!(borders(&desk), None);
    desk.press(Key::Z, COMMAND);
    assert_eq!(borders(&desk), Some(true));
    desk.click_on("Нет границ");
    desk.send(vec![]);
    assert_eq!(borders(&desk), Some(false));
    desk.choose("Все границы");
    desk.send(vec![]);
    assert_eq!(borders(&desk), Some(true));
    desk.press(Key::Z, COMMAND);
    assert_eq!(borders(&desk), Some(false));
    desk.press(Key::Z, COMMAND);
    assert_eq!(borders(&desk), Some(true));
}

#[test]
fn writer_whole_table_in_window() {
    let dir = folder("writer-table");
    let path = dir.join("table.docx");
    let bytes = include_bytes!("../../../../fixtures/synthetic/W01.docx");
    fs::write(&path, bytes).unwrap();
    let mut desk = Desk::tall(&dir.join("state"), vec![path]);
    let count = |desk: &Desk| {
        let OpenDocument::Writer(doc) = desk.document() else {
            panic!()
        };
        doc.session.model().tables.len()
    };
    desk.send(vec![]);
    desk.click_on("Показатель");
    desk.send(vec![]);
    desk.click_on("Удалить таблицу");
    desk.send(vec![]);
    assert_eq!(count(&desk), 0);
    desk.stage.ctx.enable_accesskit();
    desk.send(vec![]);
    let tree = desk.stage.accessibility().unwrap();
    let bounds = |name: &str| {
        tree.nodes
            .iter()
            .find_map(|(_, node)| {
                node.label()?
                    .starts_with(name)
                    .then(|| node.bounds())
                    .flatten()
            })
            .unwrap_or_else(|| panic!("нет кнопки {name}"))
    };
    let image = bounds("Вставить изображение");
    let table = bounds("Вставить таблицу");
    assert_eq!(image.width(), table.width());
    assert_eq!(image.y0, table.y0);
    assert_eq!(image.y1, table.y1);
    assert!(table.x0 - image.x1 >= 4.);
    desk.choose("Вставить таблицу");
    desk.send(vec![]);
    // Под сеткой подписан размер. Вторая строка и третий столбец над ним.
    let label = desk.stage.find("3 × 3").unwrap();
    let grid = label.left_top() - egui::vec2(0.0, 8.0 * 18.0 + 4.0);
    desk.send(click(grid.x + 2.5 * 18.0, grid.y + 1.5 * 18.0));
    desk.send(text("первая"));
    assert_eq!(count(&desk), 1);
    let OpenDocument::Writer(doc) = desk.document() else {
        panic!()
    };
    let table = &doc.session.model().tables[0];
    assert_eq!((table.rows, table.columns), (2, 3));
    let cell = doc.session.model().cell(0, 0, 0).next().unwrap();
    assert_eq!(cell.visible_text(), "первая");
}

#[test]
fn writer_creates_continuous_break_in_panel() {
    let dir = folder("writer-continuous");
    let path = file(&dir, DocumentKind::Writer, "style.docx");
    let mut desk = Desk::new(&dir.join("state"), vec![path]);
    desk.send(vec![]);
    desk.click_on("Разметка страницы");
    for _ in 0..15 {
        desk.send(vec![]);
    }
    desk.click_on("Непрерывный");
    let OpenDocument::Writer(doc) = desk.document() else {
        panic!()
    };
    let model = doc.session.model();
    let kind = model.break_after(model.paragraphs()[0].id);
    assert_eq!(kind, Some(ro_writer::SectionStart::Continuous));
    desk.press(Key::Z, COMMAND);
    let OpenDocument::Writer(doc) = desk.document() else {
        panic!()
    };
    assert!(doc.session.model().paragraphs()[0].section.is_none());
}

#[test]
fn formatting_marks_and_toolbar_modes_do_not_edit_the_file() {
    let dir = folder("interface");
    let path = file(&dir, DocumentKind::Writer, "signs.docx");
    let before = fs::read(&path).unwrap();
    let mut desk = Desk::new(&dir, vec![path.clone()]);
    assert_eq!(desk.app.window().interface, ro_shell::Interface::Compact);
    desk.press(Key::Num8, COMMAND | Modifiers::SHIFT);
    assert!(desk.app.window().formatting_marks);
    assert!(desk.sees("¶"));
    desk.choose("Показать или скрыть знаки форматирования");
    assert!(!desk.app.window().formatting_marks);
    for (button, name, mode) in [
        (
            "Компактный ▾",
            "Стандартный интерфейс",
            ro_shell::Interface::Standard,
        ),
        (
            "Стандартный ▾",
            "Вкладочный интерфейс",
            ro_shell::Interface::Ribbon,
        ),
    ] {
        desk.click_on(button);
        desk.click_on(name);
        assert_eq!(desk.app.window().interface, mode);
        desk.choose("Показать или скрыть знаки форматирования");
        assert!(!desk.document().is_dirty());
    }
    assert!(desk.sees("Вкладочный ▾"));
    desk.click_on("Ссылки");
    assert!(desk.sees("Вставить ссылку"));
    assert!(desk.sees("Вставить сноску"));
    assert!(desk.sees("Список литературы"));
    desk.click_on("Вставка");
    desk.click_on("Вид");
    desk.choose("Показать или скрыть знаки форматирования");
    assert!(desk.app.window().formatting_marks);
    desk.click_on("Главная");
    desk.wait("вид панели", |_| {
        fs::read_to_string(dir.join("settings.json")).is_ok_and(|settings| {
            let value: serde_json::Value = serde_json::from_str(&settings).unwrap();
            value["interface"] == "ribbon" && value["formatting_marks"] == true
        })
    });
    drop(desk);
    let desk = Desk::new(&dir, vec![path.clone()]);
    assert!(desk.sees("Главная"));
    assert!(desk.app.window().formatting_marks);
    assert_eq!(before, fs::read(path).unwrap());
    assert!(!desk.document().is_dirty());
}

#[test]
fn ribbon_switches_between_workbooks_and_presentations_without_editing() {
    let dir = folder("ribbon-tabs");
    let files = vec![
        file(&dir, DocumentKind::Slides, "slides.pptx"),
        file(&dir, DocumentKind::Sheets, "book.xlsx"),
    ];
    let mut desk = Desk::new(&dir.join("state"), files);
    desk.click_on("Компактный ▾");
    desk.click_on("Вкладочный интерфейс");
    desk.click_on("Формулы");
    assert!(desk.sees("Библиотека функций"));
    desk.click_on("Данные");
    assert!(desk.sees("Получить данные"));
    assert!(!desk.document().is_dirty());
    desk.click_on("slides.pptx");
    desk.click_on("Переходы");
    assert!(desk.sees("Выцветание"));
    desk.click_on("Показ слайдов");
    assert!(desk.sees("С текущего слайда"));
    assert!(!desk.document().is_dirty());
    desk.click_on("book.xlsx");
    assert!(desk.sees("Получить данные"));
}

#[test]
fn writer_alignment_grid_scopes_and_undo() {
    use ro_writer::CellAlign;
    let dir = folder("writer-align-grid");
    let path = dir.join("align.docx");
    fs::write(
        &path,
        include_bytes!("../../../../fixtures/synthetic/W01.docx"),
    )
    .unwrap();
    let mut desk = Desk::tall(&dir.join("state"), vec![path]);
    let align = |desk: &Desk, row, column| {
        let OpenDocument::Writer(doc) = desk.document() else {
            panic!()
        };
        doc.session.model().tables[0].cell_align(row, column)
    };
    desk.send(vec![]);
    desk.click_on("Показатель");
    desk.choose("Снизу справа");
    assert_eq!(align(&desk, 0, 0), CellAlign::Bottom);
    assert_eq!(align(&desk, 1, 1), CellAlign::Top);
    desk.click_on("Вся таблица");
    desk.choose("Посередине по центру");
    assert_eq!(align(&desk, 0, 0), CellAlign::Center);
    assert_eq!(align(&desk, 1, 1), CellAlign::Center);
    desk.press(Key::Z, COMMAND);
    assert_eq!(align(&desk, 0, 0), CellAlign::Bottom);
    assert_eq!(align(&desk, 1, 1), CellAlign::Top);
}

#[test]
fn object_ribbon_switches_chart_type_in_writer_and_slides() {
    for (kind, name) in [
        (DocumentKind::Writer, "chart.docx"),
        (DocumentKind::Slides, "chart.pptx"),
    ] {
        let dir = folder(name);
        let mut desk = Desk::new(&dir.join("state"), vec![file(&dir, kind, name)]);
        desk.press(Key::Num2, COMMAND);
        desk.click_on("Компактный ▾");
        desk.click_on("Вкладочный интерфейс");
        desk.click_on("Вставка");
        desk.choose("Диаграмма ▾");
        desk.click_on("Столбцы");
        desk.click_on("Конструктор диаграмм");
        desk.choose("Изменить тип диаграммы ▾");
        desk.click_on("Круговая");
        let chart_kind = |desk: &Desk| match desk.document() {
            OpenDocument::Writer(doc) => {
                doc.session
                    .model()
                    .chart(doc.session.selection())
                    .unwrap()
                    .look
                    .kind
            }
            OpenDocument::Slides(doc) => {
                let s = doc.session.selection();
                doc.session
                    .model()
                    .shape(s.slide, s.shape.unwrap())
                    .unwrap()
                    .chart
                    .as_ref()
                    .unwrap()
                    .kind
            }
            _ => unreachable!(),
        };
        assert_eq!(chart_kind(&desk), ro_sheets::charts::ChartKind::Pie);
        desk.choose("Изменить данные ▾");
        assert!(desk.sees("Данные диаграммы"));
        desk.click_on("4,3");
        desk.press(Key::A, COMMAND);
        desk.send(vec![Event::Text("7".into())]);
        desk.press(Key::Tab, Modifiers::NONE);
        let table = match desk.document() {
            OpenDocument::Writer(doc) => doc
                .session
                .model()
                .chart(doc.session.selection())
                .unwrap()
                .look
                .table(),
            OpenDocument::Slides(doc) => {
                let s = doc.session.selection();
                doc.session
                    .model()
                    .shape(s.slide, s.shape.unwrap())
                    .unwrap()
                    .chart
                    .as_ref()
                    .unwrap()
                    .table()
            }
            _ => unreachable!(),
        };
        assert_eq!(table[1][1], ro_slides::charts::DataCell::Number(7.0));
        desk.press(Key::Escape, Modifiers::NONE);
        desk.press(Key::Z, COMMAND);
        desk.press(Key::Z, COMMAND);
        assert_eq!(chart_kind(&desk), ro_sheets::charts::ChartKind::Column);
        desk.click_on("Главная");
        assert!(desk.sees("Конструктор диаграмм"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn object_ribbon_picture_crop_reset_and_rotation() {
    let dir = folder("ribbon-photo");
    let path = dir.join("photo.docx");
    let mut document = OpenDocument::blank(DocumentKind::Writer, &options()).unwrap();
    let OpenDocument::Writer(own) = &mut document else {
        unreachable!()
    };
    let png: &[u8] = include_bytes!("../../../../tools/fixtures/assets/picture.png");
    let tx = own
        .session
        .model()
        .insert_picture(
            own.session.selection().head,
            png.into(),
            (240, 120),
            1,
            "Photo",
        )
        .unwrap();
    own.session.commit(tx).unwrap();
    fs::write(&path, document.write().unwrap()).unwrap();
    let mut desk = Desk::new(&dir.join("state"), vec![path]);
    desk.press(Key::Num2, COMMAND);
    desk.click_on("Компактный ▾");
    desk.click_on("Вкладочный интерфейс");
    desk.choose("Обрезать ▾");
    desk.click_on("10 %");
    let look = |desk: &Desk| {
        let OpenDocument::Writer(doc) = desk.document() else {
            unreachable!()
        };
        doc.session
            .model()
            .picture_look(doc.session.selection())
            .unwrap()
    };
    assert_eq!(look(&desk).crop, [10000; 4]);
    desk.click_on("Показать целиком");
    assert_eq!(look(&desk).crop, [0; 4]);
    desk.press(Key::Escape, Modifiers::NONE);
    desk.choose("Повернуть вправо");
    assert_eq!(look(&desk).rotation, 5400000);
    desk.press(Key::Z, COMMAND);
    assert_eq!(look(&desk).rotation, 0);
    fs::remove_dir_all(dir).unwrap();
}
