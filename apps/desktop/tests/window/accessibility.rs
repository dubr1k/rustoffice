//! Семантика кадра egui до передачи системному адаптеру.

use super::desk::{COMMAND, Desk, folder};
use egui::accesskit::{Action, ActionRequest, Node, Role, Toggled, TreeUpdate};
use egui::{Event, Key, Modifiers};
use ro_stage::text;
use std::{fs, path::Path};

const FILES: [&str; 5] = [
    "report.docx",
    "book.xlsx",
    "deck.pptx",
    "plan.md",
    "invoice.pdf",
];

fn open_report(name: &str) -> Desk {
    report_at(name, 1280., 800.)
}

fn report_at(name: &str, width: f32, height: f32) -> Desk {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/synthetic/monthly-report/ru");
    let root = folder(name);
    let files = FILES.map(|name| {
        let path = root.join(name);
        fs::copy(source.join(name), &path).unwrap();
        path
    });
    let mut desk = Desk::sized(width, height, &root.join("state"), files.into());
    desk.stage.ctx.enable_accesskit();
    desk.send(Vec::new());
    desk
}

fn tree(desk: &Desk) -> &TreeUpdate {
    desk.stage.accessibility().expect("нет дерева AccessKit")
}

fn has(desk: &Desk, role: Role, label: &str) -> bool {
    tree(desk)
        .nodes
        .iter()
        .any(|(_, node)| node.role() == role && node.label() == Some(label))
}

fn focus(desk: &Desk) -> &Node {
    let tree = tree(desk);
    &tree
        .nodes
        .iter()
        .find(|(id, _)| *id == tree.focus)
        .unwrap()
        .1
}

fn act(desk: &mut Desk, role: Role, name: &str, action: Action) {
    let tree = tree(desk);
    let (id, node) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == role && n.label() == Some(name))
        .unwrap_or_else(|| panic!("нет элемента {name}"));
    assert!(node.supports_action(action));
    let event = ActionRequest {
        action,
        target_tree: tree.tree_id,
        target_node: *id,
        data: None,
    };
    desk.send(vec![Event::AccessKitActionRequest(event)]);
}

#[test]
fn tabs_activate_the_named_editor_and_preserve_the_document() {
    let mut desk = open_report("accessible-tabs");
    for (name, label) in FILES.into_iter().zip([
        "Текст документа",
        "Данные!A1",
        "Слайд 1.",
        "Исходник, строка 1",
        "Страница 1 из 1",
    ]) {
        act(&mut desk, Role::Tab, name, Action::Click);
        assert_eq!(desk.app.window().active().unwrap().name, name);
        assert!(
            focus(&desk).label().is_some_and(|s| s.starts_with(label)),
            "{name}"
        );
        let mut tabs = 0;
        for (_, node) in &tree(&desk).nodes {
            if node.role() == Role::Tab {
                tabs += 1;
                // В egui 0.38 доступное значение выбранной вкладки задаётся через Toggled.
                let on = node.label() == Some(name);
                assert_eq!(
                    node.toggled(),
                    Some(if on { Toggled::True } else { Toggled::False })
                );
            }
        }
        assert_eq!(tabs, FILES.len());
        assert!(!desk.document().is_dirty());
    }
}

/// Orca и Экранный диктор называют окно и области по этим узлам. Раньше окно было
/// безымянным, панели — пустыми контейнерами, а ручки ширины подписаны по-английски.
#[test]
fn window_regions_and_splitters_have_names() {
    let mut desk = open_report("accessible-regions");
    for (language, names) in [
        (
            "Русский",
            [
                "Вкладки",
                "Панель инструментов",
                "Строка состояния",
                "Навигация по документу",
                "Инспектор",
                "Документ",
                "Ширина левой панели",
                "Ширина инспектора",
            ],
        ),
        (
            "English",
            [
                "Tabs",
                "Toolbar",
                "Status bar",
                "Document navigation",
                "Inspector",
                "Document",
                "Side panel width",
                "Inspector width",
            ],
        ),
    ] {
        let roles = [
            Role::TabList,
            Role::Toolbar,
            Role::Status,
            Role::Navigation,
            Role::Complementary,
            Role::Main,
            Role::Splitter,
            Role::Splitter,
        ];
        for (role, name) in roles.into_iter().zip(names) {
            assert!(has(&desk, role, name), "{language}: {role:?} «{name}»");
        }
        assert!(!has(&desk, Role::Splitter, "Resize panel"), "{language}");
        let tab = desk.app.window().active().unwrap().name.clone();
        let tree = tree(&desk);
        let root = tree.tree.as_ref().unwrap().root;
        let window = tree.nodes.iter().find(|(id, _)| *id == root).unwrap();
        assert_eq!(
            window.1.label(),
            Some(format!("{tab} — RustOffice").as_str())
        );
        // Переключаем язык так же, как в проверке поиска.
        desk.open_commands();
        desk.send(text("english"));
        desk.press(Key::Enter, Modifiers::NONE);
    }
    assert!(!desk.document().is_dirty());
}

#[test]
fn find_and_replace_keep_their_names_when_filled() {
    let mut desk = open_report("accessible-search");
    for (find, replace) in [("Найти", "Заменить на"), ("Find", "Replace with")] {
        act(&mut desk, Role::Tab, FILES[0], Action::Click);
        desk.press(Key::F, COMMAND);
        assert_eq!(focus(&desk).label(), Some(find));
        desk.send(text("Март"));
        assert_eq!(focus(&desk).label(), Some(find));
        act(&mut desk, Role::TextInput, replace, Action::Focus);
        desk.send(text("Апрель"));
        assert_eq!(focus(&desk).label(), Some(replace));
        desk.choose(if find == "Найти" {
            "Найти в документе"
        } else {
            "Find in document"
        });
        assert_eq!(focus(&desk).label(), Some(find));
        assert!(desk.sees("Апрель"));
        desk.press(Key::Escape, Modifiers::NONE);
        assert!(!desk.document().is_dirty());
        if find == "Найти" {
            desk.open_commands();
            desk.send(text("english"));
            desk.press(Key::Enter, Modifiers::NONE);
        }
    }
}

#[test]
fn command_query_has_a_name_while_typing() {
    let mut desk = open_report("accessible-commands");
    desk.open_commands();
    desk.send(text("англ"));
    assert_eq!(focus(&desk).label(), Some("Найти команду"));
}

#[test]
fn narrow_code_tab_keeps_command_palette_and_document_search_separate() {
    let root = folder("search-python");
    let file = root.join("sample.py");
    let original = "def double(completed):\r\n    return completed * 2\r\n";
    fs::write(&file, original).unwrap();
    let mut desk = Desk::sized(560., 500., &root.join("state"), vec![file.clone()]);
    desk.choose("Палитра команд");
    assert_eq!(focus(&desk).label(), Some("Найти команду"));
    desk.press(Key::Escape, Modifiers::NONE);
    desk.choose("Найти в документе");
    assert_eq!(focus(&desk).label(), Some("Найти"));
    // Быстрый ввод может доставить несколько отдельных букв в одном кадре.
    let query = "completed";
    desk.send(
        query
            .chars()
            .map(|ch| Event::Text(ch.to_string()))
            .collect(),
    );
    assert_eq!(focus(&desk).value(), Some(query));
    desk.wait("поиск в коде", |desk| desk.sees("1 из 2"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert!(desk.sees("2 из 2"));
    assert!(!desk.document().is_dirty());
    act(&mut desk, Role::TextInput, "Заменить на", Action::Focus);
    desk.send(text("number"));
    desk.click_on("Заменить все");
    desk.press(Key::Escape, Modifiers::NONE);
    assert!(desk.document().is_dirty());
    desk.press(Key::S, COMMAND);
    desk.wait("сохранение кода", |desk| {
        !desk.document().is_dirty()
    });
    assert_eq!(
        fs::read_to_string(file).unwrap(),
        original.replace(query, "number")
    );
}

#[test]
fn focus_keeps_the_cell_address_during_a_change() {
    let mut desk = open_report("accessible-cell");
    act(&mut desk, Role::Tab, FILES[1], Action::Click);
    desk.press(Key::F2, Modifiers::NONE);
    assert_eq!(focus(&desk).label(), Some("Данные!A1"));
    desk.press(Key::Escape, Modifiers::NONE);
    assert!(!desk.document().is_dirty());
}

#[test]
fn keyboard_changes_the_sidebar_in_all_editors() {
    let mut desk = open_report("accessible-outline");
    let name = "Размер текста левой панели, 16 пт";
    act(&mut desk, Role::Button, name, Action::Focus);
    assert_eq!(focus(&desk).label(), Some(name));
    desk.press(Key::Enter, Modifiers::NONE);
    assert!(desk.sees("Размер текста левой панели"));
    for _ in 0..7 {
        if focus(&desk).label() == Some("20 пт") {
            break;
        }
        desk.press(Key::ArrowDown, Modifiers::NONE);
    }
    assert_eq!(focus(&desk).label(), Some("20 пт"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert!(!desk.sees("Размер текста левой панели"));
    let entries = [
        "Отчёт за март",
        "Данные",
        "1",
        "План закрытия месяца",
        "Страница 1",
    ];
    for (name, entry) in FILES.into_iter().zip(entries) {
        act(&mut desk, Role::Tab, name, Action::Click);
        let shape = desk
            .stage
            .text_shape(entry)
            .unwrap_or_else(|| panic!("{name} · {entry}"));
        assert!(shape.pos.x < 220.0, "{name}");
        assert_eq!(
            shape.galley.job.sections[0].format.font_id.size, 20.0,
            "{name}"
        );
        assert!(tree(&desk).nodes.iter().any(|(_, n)| {
            n.role() == Role::Button && n.label() == Some("Размер текста левой панели, 20 пт")
        }));
        assert!(!desk.document().is_dirty(), "{name}");
    }
}

#[test]
fn palette_results_are_named_actions() {
    let mut desk = open_report("accessible-command-results");
    desk.open_commands();
    desk.send(text("светл"));
    act(&mut desk, Role::Button, "Светлая тема", Action::Click);
    assert_eq!(desk.app.window().theme, ro_shell::Theme::Light);
    assert!(!desk.document().is_dirty());
}

#[test]
fn single_line_hint_and_value_share_the_vertical_center() {
    for colors in [ro_view_kit::Colors::light(), ro_view_kit::Colors::dark()] {
        let mut stage = ro_stage::Stage::new(420., 180.);
        ro_view_kit::apply(&stage.ctx, &colors);
        let hint = "все или 1-3, 5";
        for height in [28., 40.] {
            for value in ["", "1-3, 5"] {
                let mut text = value.to_owned();
                let mut rect = egui::Rect::NOTHING;
                stage.frame(vec![], |ui| {
                    let field = ro_view_kit::singleline(&mut text)
                        .hint_text(hint)
                        .min_size(egui::vec2(130., height));
                    rect = ui.add(field).rect;
                });
                let shape = stage
                    .text_shape(if value.is_empty() { hint } else { value })
                    .unwrap();
                let line = shape.galley.rect.translate(shape.pos.to_vec2());
                assert!(
                    (line.center().y - rect.center().y).abs() <= 1.,
                    "{line:?} in {rect:?}"
                );
                assert!(line.left() - rect.left() < 12.);
            }
        }
    }
}

#[test]
fn editable_font_fields_preserve_selection_and_cancel() {
    let mut desk = open_report("editable-font");
    desk.click_on("report.docx");
    desk.press(Key::A, COMMAND);
    let original = desk.writer_text();
    act(&mut desk, Role::TextInput, "Кегль", Action::Focus);
    desk.send(text("17,5"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert_eq!(ro_shell::actions::state(desk.document()).size, Some(17.5));
    assert_eq!(desk.writer_text(), original);
    act(&mut desk, Role::TextInput, "Шрифт", Action::Focus);
    desk.send(text("missing-xyz"));
    desk.press(Key::Escape, Modifiers::NONE);
    assert_eq!(desk.writer_text(), original);
    assert_eq!(ro_shell::actions::state(desk.document()).size, Some(17.5));
}

#[test]
fn ribbon_centers_short_rows_and_keeps_group_titles_level() {
    let mut desk = report_at("ribbon-alignment", 1920., 1080.);
    desk.click_on("Компактный ▾");
    desk.click_on("Вкладочный интерфейс");
    for tab in FILES {
        act(&mut desk, Role::Tab, tab, Action::Click);
        let title = desk.stage.find("Редактирование").unwrap();
        let clipboard = desk.stage.find("Буфер обмена").unwrap();
        let find = desk.stage.find("Найти").unwrap();
        assert!(
            (title.center().y - clipboard.center().y).abs() <= 1.,
            "{tab}"
        );
        if tab != "book.xlsx" {
            assert!(
                (title.center().x - find.center().x).abs() <= 1.,
                "{tab}: {title:?} {find:?}"
            );
        }
        let paste = desk.stage.find("Вставить").unwrap();
        assert!((paste.center().y - find.center().y).abs() <= 1., "{tab}");
        assert!(!desk.document().is_dirty());
    }
}

#[test]
fn pdf_ocr_is_visible_in_each_interface_and_outside_home() {
    let mut desk = report_at("pdf-ocr-modes", 560., 540.);
    act(&mut desk, Role::Tab, "invoice.pdf", Action::Click);
    for mode in ["Компактный", "Стандартный", "Вкладочный", "Вид"]
    {
        match mode {
            "Компактный" => (),
            "Вид" => desk.click_on("Вид"),
            _ => {
                desk.click_on(if mode == "Стандартный" {
                    "Компактный ▾"
                } else {
                    "Стандартный ▾"
                });
                desk.click_on(&format!("{mode} интерфейс"));
            }
        }
        let ocr = desk.stage.find("OCR").unwrap_or_else(|| panic!("{mode}"));
        assert!(ocr.left() >= 0. && ocr.right() <= 560., "{mode} {ocr:?}");
        {
            let center = |label: &str| {
                let b = tree(&desk)
                    .nodes
                    .iter()
                    .find(|(_, n)| n.label() == Some(label))
                    .unwrap()
                    .1
                    .bounds()
                    .unwrap();
                (b.y0 + b.y1) * 0.5
            };
            let ocr_y = center("OCR — распознавание текста");
            let mark_y = center("Линейка");
            assert!(ocr_y > 500., "{mode} {ocr_y}");
            assert!((ocr_y - mark_y).abs() <= 0.5, "{mode}: {ocr_y} / {mark_y}");
        }
        desk.click_on("OCR");
        assert!(desk.sees("Распознать область"), "{mode}");
        assert!(desk.sees("Распознать весь документ"), "{mode}");
        desk.press(Key::Escape, Modifiers::NONE);
        assert!(!desk.sees("Распознать область"));
        assert!(!desk.document().is_dirty());
    }
    for tab in &FILES[..4] {
        act(&mut desk, Role::Tab, tab, Action::Click);
        assert!(desk.stage.find("OCR").is_none(), "{tab}");
    }
}

#[test]
fn ribbon_font_fields_keep_room_for_typing() {
    let mut desk = open_report("font-width");
    desk.click_on("Компактный ▾");
    desk.click_on("Вкладочный интерфейс");
    for tab in ["report.docx", "book.xlsx", "deck.pptx"] {
        desk.click_on(tab);
        for (label, min) in [("Шрифт", 128.), ("Кегль", 46.)] {
            let field = tree(&desk)
                .nodes
                .iter()
                .find(|(_, n)| n.role() == Role::TextInput && n.label() == Some(label))
                .unwrap_or_else(|| panic!("{tab} {label}"));
            let rect = field.1.bounds().unwrap();
            assert!(rect.x1 - rect.x0 >= min, "{tab} {label} {rect:?}");
        }
    }
}

#[test]
fn screen_ruler_stays_in_its_tab_and_does_not_edit() {
    let mut desk = open_report("screen-ruler");
    for tab in ["book.xlsx", "deck.pptx", "plan.md", "invoice.pdf"] {
        desk.click_on(tab);
        assert!(!desk.stage.text().contains(" px"));
        desk.click_on("Линейка");
        assert!(desk.stage.text().contains(" px"), "{tab}");
        assert!(!desk.document().is_dirty());
    }
    desk.click_on("book.xlsx");
    assert!(desk.stage.text().contains(" px"));
    desk.click_on("Линейка");
    assert!(!desk.stage.text().contains(" px"));
}

#[test]
fn typing_a_paragraph_style_preserves_document_text() {
    let mut desk = open_report("typed-paragraph-style");
    desk.click_on("report.docx");
    desk.click_on("Компактный ▾");
    desk.click_on("Вкладочный интерфейс");
    let before = desk.writer_text();
    act(&mut desk, Role::TextInput, "Стиль абзаца", Action::Focus);
    desk.send(text("заголовок 2"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert_eq!(ro_shell::actions::state(desk.document()).heading, 2);
    assert_eq!(desk.writer_text(), before);
}

#[test]
fn narrow_toolbar_reaches_commands_and_restores_the_first_page() {
    let root = folder("narrow-tools");
    let file = super::desk::file(&root, ro_documents::DocumentKind::Writer, "short.docx");
    let mut desk = Desk::sized(560., 520., &root.join("state"), vec![file]);
    desk.stage.ctx.enable_accesskit();
    desk.send(vec![]);
    // На Mac подмена встроенного шрифта системным меняет ширину ленты.
    // Дожидаемся её до замера и прокрутки, пока меню ещё закрыто.
    #[cfg(target_os = "macos")]
    desk.wait(
        "системный шрифт интерфейса",
        |desk| {
            desk.stage
                .ctx
                .fonts(|fonts| fonts.definitions().font_data.contains_key("interface"))
        },
    );
    let left = |desk: &Desk| {
        tree(desk)
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::TextInput && n.label() == Some("Шрифт"))
            .unwrap()
            .1
            .bounds()
            .unwrap()
            .x0
    };
    let before = left(&desk);
    desk.choose("Следующие команды");
    assert!(left(&desk) < before - 50.);
    desk.choose("Предыдущие команды");
    assert!((left(&desk) - before).abs() < 2.);
    desk.click_on("Компактный ▾");
    desk.click_on("Вкладочный интерфейс");
    desk.choose("Следующие команды");
    desk.choose("Предыдущие команды");
    desk.choose("Следующие команды");
    // У инспектора ниже края окна есть одноимённая кнопка. Порядок
    // узлов AccessKit не определяет, какая из них находится на экране.
    let click_visible = |desk: &mut Desk, label: &str| {
        let tree = tree(desk);
        let mut buttons = tree.nodes.iter().filter(|(_, node)| {
            node.role() == Role::Button
                && node.label() == Some(label)
                && node.supports_action(Action::Click)
                && node
                    .bounds()
                    .is_some_and(|r| r.x0 >= 0. && r.x1 <= 560. && r.y0 >= 0. && r.y1 <= 520.)
        });
        let (id, _) = buttons
            .next()
            .unwrap_or_else(|| panic!("не видно «{label}»"));
        assert!(buttons.next().is_none(), "две видимые кнопки «{label}»");
        desk.send(vec![Event::AccessKitActionRequest(ActionRequest {
            action: Action::Click,
            target_tree: tree.tree_id,
            target_node: *id,
            data: None,
        })]);
    };
    click_visible(&mut desk, "Интервалы между строками и абзацами");
    click_visible(&mut desk, "Другие варианты междустрочных интервалов…");
    assert!(desk.sees("Межстрочный"));
    click_visible(&mut desk, "Варианты · Значение");
    assert!(desk.sees("1,5 ×"));
    assert!(!desk.document().is_dirty());
}

#[test]
fn search_fields_do_not_overlap_on_open_or_while_typing() {
    for width in [560., 728., 935., 936., 1280., 1440.] {
        let root = folder(&format!("find-layout-{width}"));
        let file = super::desk::file(&root, ro_documents::DocumentKind::Writer, "test.docx");
        let mut desk = Desk::sized(width, 560., &root.join("state"), vec![file]);
        desk.stage.ctx.enable_accesskit();
        desk.press(Key::F, COMMAND);
        let find = bounds(&desk, "Найти");
        let replace = bounds(&desk, "Заменить на");
        let previous = bounds(&desk, "Предыдущее совпадение");
        let next = bounds(&desk, "Следующее совпадение");
        let close = bounds(&desk, "Закрыть поиск");
        assert!(find.x1 <= previous.x0 && previous.x1 <= next.x0);
        assert!(
            next.y1 <= replace.y0 || next.x1 <= replace.x0,
            "{width} {find:?} {next:?} {replace:?}"
        );
        assert!(replace.x1 <= bounds(&desk, "Заменить").x0);
        assert!(bounds(&desk, "Заменить все").x1 <= close.x0 && close.x1 <= f64::from(width));
        desk.send(text("тест"));
        desk.wait("поиск", |desk| desk.sees("Не найдено"));
        assert_eq!(bounds(&desk, "Заменить на"), replace);
        assert_eq!(bounds(&desk, "Закрыть поиск"), close);
        desk.tap((replace.x0 + 12.) as f32, (replace.y0 + 12.) as f32);
        assert_eq!(focus(&desk).label(), Some("Заменить на"));
        desk.tap((find.x0 + 12.) as f32, (find.y0 + 12.) as f32);
        assert_eq!(focus(&desk).label(), Some("Найти"));
        assert!(!desk.document().is_dirty());
    }
}

#[test]
fn narrow_window_keeps_spelling_actions_in_reach() {
    let root = folder("narrow-proof");
    let file = root.join("test.md");
    fs::write(&file, "опечтка").unwrap();
    let mut desk = Desk::sized(560., 400., &root.join("state"), vec![file]);
    desk.stage.ctx.enable_accesskit();
    desk.press(Key::F7, Modifiers::NONE);
    desk.wait("орфография", |desk| desk.sees("Пропускать"));
    for label in [
        "Заменить на",
        "Заменить",
        "Заменить все",
        "Пропускать",
        "В словарь",
        "Закрыть проверку",
    ] {
        let b = bounds(&desk, label);
        assert!(b.x0 >= 0. && b.x1 <= 560. && b.y1 <= 365., "{label} {b:?}");
    }
    desk.choose("Закрыть проверку");
    assert!(!desk.document().is_dirty());
}

#[test]
fn narrow_print_preview_keeps_page_number_and_actions_visible() {
    let root = folder("narrow-print");
    let file = super::desk::file(&root, ro_documents::DocumentKind::Slides, "test.pptx");
    let mut desk = Desk::sized(560., 400., &root.join("state"), vec![file]);
    desk.stage.ctx.enable_accesskit();
    desk.press(Key::P, COMMAND);
    desk.wait("предпросмотр", |desk| {
        desk.sees("Страница 1 из 2")
    });
    for label in [
        "Печать «test»",
        "Страница 1 из 2",
        "Дальше",
        "Сохранить в PDF…",
        "Отмена",
    ] {
        let shape = desk.stage.text_shape(label).unwrap();
        let b = shape.visual_bounding_rect();
        assert!(
            b.left() >= 0. && b.right() <= 560. && b.top() >= 0. && b.bottom() <= 400.,
            "{label} {b:?}"
        );
        assert!(!shape.galley.elided, "{label}");
    }
    let page = desk.stage.find("Страница 1 из 2").unwrap();
    assert!(bounds(&desk, "Дальше").y1 <= f64::from(page.top()));
    desk.click_on("Дальше");
    desk.wait("вторая страница", |desk| {
        desk.sees("Страница 2 из 2")
    });
    desk.click_on("Отмена");
    assert!(!desk.document().is_dirty());
}

#[test]
fn narrow_window_keeps_search_and_zoom_inside_and_panels_can_close() {
    let root = folder("narrow-search");
    let file = super::desk::file(&root, ro_documents::DocumentKind::Writer, "short.docx");
    let mut desk = Desk::sized(560., 560., &root.join("state"), vec![file]);
    desk.stage.ctx.enable_accesskit();
    desk.send(vec![]);
    desk.choose("Закрыть инспектор");
    desk.press(Key::F, COMMAND);
    let bounds = |name: &str| {
        let n = tree(&desk)
            .nodes
            .iter()
            .find(|(_, n)| n.label().is_some_and(|s| s.starts_with(name)))
            .unwrap_or_else(|| panic!("{name}"));
        let rect = n.1.bounds().unwrap();
        assert!(
            rect.x0 >= 0. && rect.x1 <= 560. && rect.y1 <= 560.,
            "{name} {rect:?}"
        );
        rect
    };
    bounds("Закрыть поиск");
    bounds("Заменить все");
    bounds("100 %");
    assert!(bounds("Заменить на").y0 > bounds("Найти").y0);
    desk.choose("Закрыть поиск");
    assert!(!desk.document().is_dirty());
}

#[test]
fn navigation_and_zoom_fit_five_editors_at_different_widths() {
    for (width, height) in [(560., 400.), (900., 620.), (1440., 900.)] {
        let mut desk = report_at(&format!("responsive-{width}"), width, height);
        for (old, new) in [
            ("Компактный ▾", "Стандартный интерфейс"),
            ("Стандартный ▾", "Вкладочный интерфейс"),
            ("Вкладочный ▾", "Компактный интерфейс"),
        ] {
            desk.click_on(old);
            desk.click_on(new);
            for name in FILES {
                act(&mut desk, Role::Tab, name, Action::Click);
                let mut zoom = false;
                let mut fit = false;
                for (_, node) in &tree(&desk).nodes {
                    let Some(label) = node.label() else { continue };
                    if !matches!(
                        label,
                        "Предыдущие команды"
                            | "Следующие команды"
                            | "100 %"
                            | "Страница целиком"
                            | "По ширине страницы"
                            | "Вписать выделенный диапазон"
                            | "Вписать слайд в окно"
                            | "Слайд-шоу с текущего слайда"
                            | "Вид презентации"
                            | "Предыдущий вид"
                            | "Закрыть инспектор"
                    ) {
                        continue;
                    }
                    let b = node.bounds().unwrap();
                    assert!(
                        b.x0 >= 0.
                            && b.x1 <= f64::from(width) + 1.
                            && b.y1 <= f64::from(height) + 1.,
                        "{width}, {new}, {name}, {label}, {b:?}"
                    );
                    zoom |= label == "100 %";
                    fit |= label == "Страница целиком";
                }
                assert!(zoom, "{width} {name}");
                assert_eq!(
                    fit,
                    matches!(name, "invoice.pdf" | "report.docx"),
                    "{width} {new} {name}"
                );
                let shortcut = if desk.stage.ctx.os().is_mac() {
                    "⌘F"
                } else {
                    "Ctrl+F"
                };
                let search = bounds(&desk, &format!("Найти в документе ({shortcut})"));
                assert!(search.x0 >= bounds(&desk, "Создать").x1 && search.x1 <= f64::from(width));
                desk.tap((search.x0 + 14.) as f32, (search.y0 + 14.) as f32);
                let find = focus(&desk);
                assert_eq!(find.label(), Some("Найти"), "{width} {new} {name}");
                let find = find.bounds().unwrap();
                let next = bounds(&desk, "Следующее совпадение");
                let close = bounds(&desk, "Закрыть поиск");
                assert!(find.x1 <= next.x0 && close.x1 <= f64::from(width));
                if name == "invoice.pdf" {
                    assert!(next.x1 <= close.x0);
                    assert!(!has(&desk, Role::TextInput, "Заменить на"));
                } else {
                    let replace = bounds(&desk, "Заменить на");
                    assert!(
                        next.y1 <= replace.y0 || next.x1 <= replace.x0,
                        "{width} {new} {name}"
                    );
                    assert!(replace.x1 <= close.x0);
                }
                desk.press(Key::Escape, Modifiers::NONE);
                assert!(!desk.document().is_dirty());
            }
        }
    }
}

#[test]
fn font_steps_follow_focus_and_scrub_is_one_edit() {
    let mut desk = open_report("font-steps");
    desk.click_on("report.docx");
    desk.press(Key::A, COMMAND);
    let original = desk.writer_text();
    let size = |d: &Desk| ro_shell::actions::state(d.document()).size;
    act(&mut desk, Role::TextInput, "Кегль", Action::Focus);
    desk.send(text("17,5"));
    desk.press(Key::Enter, Modifiers::NONE);
    act(&mut desk, Role::TextInput, "Кегль", Action::Focus);
    for expected in [18.5, 19.5] {
        desk.press(Key::ArrowUp, Modifiers::NONE);
        assert_eq!(size(&desk), Some(expected));
    }
    desk.press(Key::Escape, Modifiers::NONE);
    act(&mut desk, Role::Button, "Уменьшить кегль", Action::Click);
    assert_eq!(size(&desk), Some(18.5));
    let rect = tree(&desk)
        .nodes
        .iter()
        // Одноимённая кнопка инспектора расположена ниже и работает по щелчку.
        .filter(|(_, n)| n.label() == Some("Увеличить кегль"))
        .filter_map(|(_, n)| n.bounds())
        .min_by(|a, b| a.y0.total_cmp(&b.y0))
        .unwrap();
    let origin = egui::pos2(
        (rect.x0 + rect.x1) as f32 / 2.,
        (rect.y0 + rect.y1) as f32 / 2.,
    );
    let button = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    desk.send(vec![Event::PointerMoved(origin), button(origin, true)]);
    let at = |x| origin + egui::vec2(x, 0.);
    desk.send(vec![Event::PointerMoved(at(13.))]);
    assert_eq!(size(&desk), Some(20.5));
    desk.send(vec![Event::PointerMoved(at(25.))]);
    assert_eq!(size(&desk), Some(22.5));
    desk.send(vec![button(at(25.), false)]);
    desk.press(Key::Z, COMMAND);
    assert_eq!(size(&desk), Some(18.5));
    assert_eq!(desk.writer_text(), original);
}

#[test]
fn slide_font_step_retains_all_selected_shapes() {
    let mut desk = open_report("slide-font-step");
    desk.click_on("deck.pptx");
    desk.click_on("Компактный ▾");
    desk.click_on("Вкладочный интерфейс");
    desk.press(Key::A, COMMAND);
    let selected = |d: &Desk| {
        let ro_documents::OpenDocument::Slides(doc) = d.document() else {
            panic!()
        };
        let s = doc.session.selection();
        s.all()
            .into_iter()
            .map(|id| {
                let shape = doc.session.model().shape(s.slide, id).unwrap();
                (id, shape.text.clone())
            })
            .collect::<Vec<_>>()
    };
    let before = selected(&desk);
    assert!(before.len() >= 2);
    let initial = ro_shell::actions::state(desk.document()).size.unwrap();
    for step in [1., 2.] {
        act(&mut desk, Role::Button, "Увеличить кегль", Action::Click);
        let after = selected(&desk);
        assert_eq!(after.len(), before.len());
        let mut count = 0;
        for (_, text) in after {
            for run in text
                .into_iter()
                .flatten()
                .flat_map(|p| p.runs)
                .filter(|r| !r.text.is_empty())
            {
                assert_eq!(
                    run.style.centipoints,
                    Some(((initial + step) * 100.).round() as u32)
                );
                count += 1;
            }
        }
        assert!(count >= 2);
    }
    desk.press(Key::Z, COMMAND);
    desk.press(Key::Z, COMMAND);
    assert_eq!(selected(&desk), before);
}

#[test]
fn paragraph_controls_join_the_field_list_and_arrows() {
    let mut desk = open_report("paragraph-controls");
    desk.click_on("report.docx");
    desk.click_on("Компактный ▾");
    desk.click_on("Вкладочный интерфейс");
    desk.choose("Интервалы между строками и абзацами");
    desk.choose("Другие варианты междустрочных интервалов");
    let nodes = &tree(&desk).nodes;
    // Проверяем отдельно всплывающую панель и инспектор с такими же подписями.
    for inspector in [false, true] {
        let button = |title: &str| {
            let mut places: Vec<_> = nodes
                .iter()
                .filter(|(_, n)| n.role() == Role::Button && n.label() == Some(title))
                .filter_map(|(_, n)| n.bounds())
                .collect();
            places.sort_by(|a, b| a.x0.total_cmp(&b.x0));
            assert_eq!(places.len(), 2, "{title}");
            places[usize::from(inspector)]
        };
        let mut right = None;
        for label in [
            "Интервал до",
            "Интервал после",
            "Отступ слева",
            "Отступ справа",
            "Первая строка",
            "Значение",
        ] {
            let list = button(&format!("Варианты · {label}"));
            let up = button(&format!("Увеличить · {label}"));
            let down = button(&format!("Уменьшить · {label}"));
            let field = nodes
                .iter()
                .filter(|(_, n)| n.role() == Role::SpinButton && n.label() == Some(label))
                .filter_map(|(_, n)| n.bounds())
                .find(|r| (r.y0 - list.y0).abs() < 1. && (r.x1 - list.x0).abs() < 1.);
            assert!(field.is_some(), "{label} {list:?}");
            assert!((list.x1 - up.x0).abs() < 1. && (list.y0 - up.y0).abs() < 1.);
            assert!((up.y1 - down.y0).abs() < 1. && (list.y1 - down.y1).abs() < 1.);
            assert!((up.x1 - *right.get_or_insert(up.x1)).abs() < 1.);
        }
    }
}

fn bounds(desk: &Desk, name: &str) -> egui::accesskit::Rect {
    tree(desk)
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some(name))
        .unwrap_or_else(|| panic!("{name}"))
        .1
        .bounds()
        .unwrap()
}

#[test]
fn draft_actions_align_with_the_open_file_button() {
    let state = folder("draft-alignment");
    let drafts = ro_storage::Drafts::open(&state.join("drafts")).unwrap();
    for (id, title) in [("a", "Отчёт за декабрь ".repeat(8)), ("b", "Plan".into())] {
        let draft = ro_storage::Draft {
            id: id.into(),
            source: None,
            source_revision: None,
            title: format!("{title}.md"),
            extension: "md".into(),
            revision: String::new(),
            saved_at: 0,
        };
        drafts.save(draft, b"example").unwrap();
    }
    for (settings, open, recover, delete) in [
        (
            r#"{"language":"ru","theme":"dark"}"#,
            "Открыть файл…",
            "Восстановить",
            "Удалить",
        ),
        (
            r#"{"language":"en","theme":"light"}"#,
            "Open file…",
            "Recover",
            "Delete",
        ),
    ] {
        fs::write(state.join("settings.json"), settings).unwrap();
        for width in [1280., 560., 360.] {
            let mut desk = Desk::sized(width, 1200., &state, Vec::new());
            desk.stage.ctx.enable_accesskit();
            desk.send(Vec::new());
            let rows = |prefix: &str| {
                let mut rects: Vec<_> = tree(&desk)
                    .nodes
                    .iter()
                    .filter_map(|(_, node)| {
                        let text = node.label().or_else(|| node.value())?;
                        let matched = if prefix == recover || prefix == delete {
                            text == prefix
                        } else {
                            text.starts_with(prefix)
                        };
                        matched.then(|| node.bounds().unwrap())
                    })
                    .collect();
                rects.sort_by(|a, b| a.y0.total_cmp(&b.y0));
                rects
            };
            let open = rows(open)[0];
            assert!(
                open.x0 >= 0. && open.x1 <= f64::from(width),
                "{width}: {open:?}"
            );
            let recover = rows(recover);
            let delete = rows(delete);
            assert_eq!((recover.len(), delete.len()), (2, 2));
            for (recover, delete) in recover.iter().zip(delete) {
                assert!(
                    (delete.x1 - open.x1).abs() <= 1.,
                    "{width}: {delete:?} {open:?}"
                );
                assert!(recover.x0 >= open.x0 - 1. && recover.x1 < delete.x0);
                assert!((recover.y0 - delete.y0).abs() <= 1.);
            }
            let title = rows("Отчёт за декабрь")[0];
            assert!(title.x1 < recover[0].x0 || title.y1 < recover[0].y0);
        }
    }
}

#[test]
fn headers_tabs_and_zoom_are_centered_in_all_editors() {
    let mut desk = open_report("editor-centering");
    for name in FILES {
        act(&mut desk, Role::Tab, name, Action::Click);
        let size = bounds(&desk, "Размер текста левой панели, 16 пт");
        let close = bounds(&desk, "Закрыть инспектор");
        assert!(
            (size.y0 - close.y0).abs() <= 1.,
            "{name} {size:?} {close:?}"
        );
        for label in [name, "100 %"] {
            let frame = bounds(&desk, label);
            let shape = desk.stage.text_shape(label).unwrap();
            let line = shape.galley.rect.translate(shape.pos.to_vec2());
            assert!(
                (f64::from(line.center().y) - (frame.y0 + frame.y1) / 2.).abs() <= 1.,
                "{label} {line:?} in {frame:?}"
            );
        }
    }
}

#[test]
fn navigation_controls_have_even_vertical_gaps() {
    let mut desk = open_report("navigation-centering");
    act(&mut desk, Role::Tab, "invoice.pdf", Action::Click);
    // В кратком списке надпись занимает всю строку, в миниатюрах она под страницей.
    act(&mut desk, Role::Button, "Кратко", Action::Click);
    let size = bounds(&desk, "Размер текста левой панели, 16 пт");
    let tabs = bounds(&desk, "Страницы");
    let page = bounds(&desk, "Страница 1");
    let top = tabs.y0 - size.y1;
    let bottom = page.y0 - tabs.y1;
    assert!(
        top > 0. && (top - bottom).abs() <= 1.,
        "{size:?} {tabs:?} {page:?}"
    );
    for name in ["Страницы", "Закладки", "Страница 1"] {
        let rect = bounds(&desk, name);
        let ink = desk.stage.find(name).unwrap();
        assert!(
            (f64::from(ink.center().y) - (rect.y0 + rect.y1) / 2.).abs() <= 1.,
            "{name} {ink:?} in {rect:?}"
        );
    }
}

#[test]
fn document_zoom_round_trip_preserves_selection_in_five_editors() {
    use ro_documents::OpenDocument;

    let mut desk = report_at("document-zoom", 1920., 1080.);
    for name in FILES {
        act(&mut desk, Role::Tab, name, Action::Click);
        assert_eq!(desk.app.window().active().unwrap().name, name);
        if matches!(
            desk.document(),
            OpenDocument::Writer(_) | OpenDocument::Markdown(_)
        ) {
            desk.press(Key::ArrowRight, Modifiers::SHIFT);
        }
        let original = desk.document().clone();
        let target = desk.app.window().active().unwrap().target();
        for zoom in [1.1, 1.375, 2., 4., 1.25, 0.875, 0.67, 0.5, 0.25, 1.] {
            let current = desk.app.window().active().unwrap().zoom();
            desk.send(vec![
                Event::PointerMoved(egui::pos2(960., 540.)),
                Event::Zoom(zoom / current),
            ]);
            let tab = desk.app.window().active().unwrap();
            assert!(
                (tab.zoom() - zoom).abs() < 0.0001,
                "{name} {zoom} → {}",
                tab.zoom()
            );
            assert_eq!(tab.target(), target);
            assert!(!desk.document().is_dirty());
            macro_rules! same_selection {
                ($($kind:ident),+) => {
                    match (&original, desk.document()) {
                        $((OpenDocument::$kind(a), OpenDocument::$kind(b)) =>
                            assert_eq!(a.session.selection(), b.session.selection(), "{name} {zoom}"),)+
                        _ => panic!("{name}"),
                    }
                };
            }
            same_selection!(Writer, Sheets, Slides, Markdown, Pdf);
        }
        assert!(desk.stage.find("100 %").is_some());
    }
}

#[test]
fn cell_border_buttons_leave_room_around_the_caption() {
    let mut desk = open_report("cell-border-padding");
    act(&mut desk, Role::Tab, "book.xlsx", Action::Click);
    for label in ["Внешние", "Внутренние"] {
        let frame = bounds(&desk, label);
        let ink = desk.stage.find(label).unwrap();
        let top = f64::from(ink.top()) - frame.y0;
        let bottom = frame.y1 - f64::from(ink.bottom());
        assert!(
            top.min(bottom) >= 4. && (top - bottom).abs() <= 2.,
            "{label} {ink:?} in {frame:?}"
        );
        assert!(
            f64::from(ink.left()) - frame.x0 >= 6. && frame.x1 - f64::from(ink.right()) >= 6.,
            "{label} {ink:?} in {frame:?}"
        );
    }
}

#[test]
fn button_text_stays_centered_without_moving_document_text() {
    use egui::{Align2, Color32, FontId, pos2};
    use ro_view_kit::Colors;
    let mut stage = ro_stage::Stage::new(420., 260.);
    let draw_document = |ui: &egui::Ui| {
        ui.painter().text(
            pos2(20., 180.),
            Align2::LEFT_TOP,
            "Документ",
            FontId::proportional(16.),
            Color32::BLACK,
        );
    };
    stage.frame(vec![], |ui| draw_document(ui));
    let original = stage.find("Документ").unwrap();
    for colors in [Colors::light(), Colors::dark(), Colors::contrast()] {
        ro_view_kit::apply(&stage.ctx, &colors);
        for height in [28., 40.] {
            let mut buttons = Vec::new();
            stage.frame(vec![], |ui| {
                draw_document(ui);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = height;
                    buttons.push(("Авто", ui.button("Авто").rect));
                    buttons.push(("По центру", ui.button("По центру").rect));
                    buttons.push(("Страницы", ui.selectable_label(true, "Страницы").rect));
                    buttons.push(("Закладки", ui.selectable_label(false, "Закладки").rect));
                });
            });
            assert_eq!(stage.find("Документ"), Some(original));
            for (name, frame) in buttons {
                let ink = stage.find(name).unwrap();
                assert!(
                    (ink.center().y - frame.center().y).abs() <= 1.,
                    "{name} {ink:?} in {frame:?}"
                );
            }
        }
    }
}

#[test]
fn focus_hides_editor_chrome_and_restores_inspector_choice() {
    let mut desk = open_report("focus-all");
    for name in FILES {
        act(&mut desk, Role::Tab, name, Action::Click);
        desk.choose("Скрыть инспектор");
        assert!(!desk.app.window().panels.inspector);
        desk.choose("Режим фокусировки");
        desk.send(vec![]);
        assert!(desk.app.window().panels.focus);
        assert!(
            !tree(&desk)
                .nodes
                .iter()
                .any(|(_, n)| n.role() == Role::Tab && n.label() == Some(name))
        );
        desk.press(Key::Escape, Modifiers::NONE);
        assert!(!desk.app.window().panels.focus, "{name}");
        desk.choose("Показать инспектор");
        assert!(desk.app.window().panels.inspector);
    }
}

#[test]
fn markdown_modes_are_named_and_show_the_active_view_in_each_interface() {
    let mut desk = open_report("markdown-modes");
    act(&mut desk, Role::Tab, "plan.md", Action::Click);
    for switch in [
        None,
        Some(("Компактный", "Стандартный")),
        Some(("Стандартный", "Вкладочный")),
    ] {
        if let Some((old, new)) = switch {
            desk.click_on(&format!("{old} ▾"));
            desk.click_on(&format!("{new} интерфейс"));
        }
        let modes = ["Правка", "Просмотр", "Рядом", "Исходник"];
        for mode in modes {
            act(&mut desk, Role::Button, mode, Action::Click);
            desk.send(vec![]);
            for name in modes {
                assert!(
                    tree(&desk).nodes.iter().any(|(_, n)| {
                        n.role() == Role::Button
                            && n.label() == Some(name)
                            && n.toggled()
                                == Some(if mode == name {
                                    Toggled::True
                                } else {
                                    Toggled::False
                                })
                    }),
                    "{mode} / {name}"
                );
            }
            let editor = tree(&desk)
                .nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Документ, строка 1"));
            assert_eq!(editor, mode == "Правка");
            assert!(!desk.document().is_dirty());
        }
    }
}

#[test]
fn history_follows_the_active_tab_and_preserves_the_inspector_choice() {
    let mut desk = report_at("history-all", 860., 640.);
    for toggle in [
        None,
        Some(("Компактный", "Стандартный")),
        Some(("Стандартный", "Вкладочный")),
    ] {
        if let Some((old, new)) = toggle {
            desk.click_on(&format!("{old} ▾"));
            desk.click_on(&format!("{new} интерфейс"));
        }
        desk.choose("История версий");
        for file in FILES {
            act(&mut desk, Role::Tab, file, Action::Click);
            desk.send(vec![]);
            assert!(desk.app.window().panels.versions);
            let nodes = &tree(&desk).nodes;
            assert!(nodes.iter().any(
                |(_, n)| n.role() == Role::Complementary && n.label() == Some("История версий")
            ));
            assert!(
                nodes
                    .iter()
                    .any(|(_, n)| n.role() == Role::Label && n.label().or(n.value()) == Some(file)),
                "{file}"
            );
            assert!(desk.sees("Сохранить версию"));
            assert!(!desk.sees("Инспектор"));
            assert!(!desk.document().is_dirty());
        }
        desk.choose("Режим фокусировки");
        assert!(!desk.sees("Сохранить версию"));
        desk.press(Key::Escape, Modifiers::NONE);
        assert!(desk.sees("Сохранить версию"));
        desk.choose("Закрыть историю версий");
        assert!(desk.sees("Инспектор"));
    }
    desk.choose("Скрыть инспектор");
    desk.choose("История версий");
    desk.choose("Закрыть историю версий");
    assert!(!desk.app.window().panels.inspector);
}

#[test]
fn navigation_can_switch_hide_and_reopen_in_every_editor() {
    let mut desk = open_report("nav-all-modes");
    let selected = |d: &Desk, label: &str| {
        tree(d)
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some(label) && node.toggled() == Some(Toggled::True))
    };
    for name in FILES {
        act(&mut desk, Role::Tab, name, Action::Click);
        let thumbnails = matches!(name, "deck.pptx" | "invoice.pdf");
        let (initial, next) = if thumbnails {
            ("Миниатюры", "Кратко")
        } else {
            ("Кратко", "Миниатюры")
        };
        assert!(selected(&desk, initial), "{name}");
        act(&mut desk, Role::Button, next, Action::Click);
        assert!(selected(&desk, next), "{name}");
        act(
            &mut desk,
            Role::Button,
            "Скрыть левую панель",
            Action::Click,
        );
        assert!(!selected(&desk, next), "{name}");
        act(
            &mut desk,
            Role::Button,
            "Показать левую панель",
            Action::Click,
        );
        assert!(selected(&desk, next), "{name}");
        assert!(!desk.document().is_dirty());
    }
    act(&mut desk, Role::Tab, "report.docx", Action::Click);
    assert!(selected(&desk, "Миниатюры"));
    assert!(desk.sees("Страница 1"));
}

#[test]
fn navigation_opens_from_a_narrow_window_and_resizes_in_both_directions() {
    let mut desk = report_at("nav-narrow", 750., 660.);
    act(&mut desk, Role::Tab, "invoice.pdf", Action::Click);
    act(
        &mut desk,
        Role::Button,
        "Показать левую панель",
        Action::Click,
    );
    let edge = |d: &Desk| {
        let handle = bounds(d, "Ширина левой панели");
        ((handle.x0 + handle.x1) * 0.5) as f32
    };
    for to in [342., 180.] {
        let from = edge(&desk) - 1.;
        desk.send(ro_stage::press(from, 340.));
        desk.send(ro_stage::drag(to, 340.));
        desk.send(ro_stage::release(to, 340.));
        assert!(
            (edge(&desk) - to).abs() < 4.,
            "from={from} to={to} actual={}",
            edge(&desk)
        );
    }
    assert!(desk.sees("Страница 1"));
    assert!(!desk.document().is_dirty());
}

#[test]
fn pdf_captions_are_centered_under_portrait_and_landscape_thumbnails() {
    let root = folder("pdf-caption");
    let mut desk = super::fields::open(&root, vec![super::fields::copy(&root, "captions.pdf")]);
    let check = |desk: &Desk, label: &str| {
        let frame = bounds(desk, label);
        let text = desk.stage.text_shape(label).unwrap();
        let line = text.galley.rect.translate(text.pos.to_vec2());
        assert!(
            (f64::from(line.center().x) - (frame.x0 + frame.x1) * 0.5).abs() <= 1.,
            "{label} {line:?} in {frame:?}"
        );
    };
    check(&desk, "Страница 1");
    check(&desk, "Страница 2");
    desk.send(ro_stage::press(219., 340.));
    desk.send(ro_stage::drag(272., 340.));
    desk.send(ro_stage::release(272., 340.));
    assert!(bounds(&desk, "Страница 1").x1 > 250.);
    check(&desk, "Страница 1");
    desk.choose("Страница целиком");
    desk.press(Key::End, Modifiers::NONE);
    desk.wait("последняя миниатюра", |d| {
        d.sees("Страница 4 из 4")
    });
    check(&desk, "Страница 4");
    desk.click_on("Страница 3");
    desk.wait("переход по подписи", |d| {
        d.sees("Страница 3 из 4")
    });
    check(&desk, "Страница 3");
}

#[test]
fn pdf_thumbnail_has_its_own_texture_and_remembers_the_sidebar() {
    let root = folder("nav-preview");
    let file = root.join("sample.pdf");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/synthetic/F01.pdf"),
        &file,
    )
    .unwrap();
    let mut desk = Desk::new(&root, vec![file.clone()]);
    desk.stage.ctx.enable_accesskit();
    desk.wait("миниатюра и страница", |d| {
        let images = d.stage.pictures();
        images.iter().any(|(id, rect)| {
            rect.right() < 220.
                && rect.width() > 90.
                && images
                    .iter()
                    .any(|(full, b)| id != full && b.width() > 400.)
        })
    });
    let zoom = desk.app.window().active().unwrap().zoom();
    desk.click_on("Закладки");
    act(&mut desk, Role::Button, "Миниатюры", Action::Click);
    assert!(desk.sees("Страница 1"));
    act(&mut desk, Role::Button, "Кратко", Action::Click);
    assert!(
        !desk
            .stage
            .pictures()
            .iter()
            .any(|(_, r)| r.right() < 220. && r.width() > 90.)
    );
    desk.send(ro_stage::press(219., 340.));
    desk.send(ro_stage::drag(320., 340.));
    desk.send(ro_stage::release(320., 340.));
    assert_eq!(desk.app.window().active().unwrap().zoom(), zoom);
    desk.wait("настройки навигации", |_| {
        let bytes = fs::read(root.join("settings.json")).unwrap_or_default();
        let data = serde_json::from_slice::<serde_json::Value>(&bytes).unwrap_or_default();
        data["thumbnails"]["pdf"] == false && data["outline_width"].as_u64().unwrap_or(0) > 300
    });
    drop(desk);
    let mut desk = Desk::new(&root, vec![file]);
    desk.stage.ctx.enable_accesskit();
    desk.send(vec![]);
    let row = bounds(&desk, "Страница 1");
    assert!(row.x1 > 290. && row.y1 - row.y0 < 50., "{row:?}");
    assert!(!desk.document().is_dirty());
}

#[test]
fn sidebar_width_menu_does_not_require_dragging() {
    let mut desk = open_report("nav-width-menu");
    for (name, width) in [
        ("Шире", 268.),
        ("Уже", 220.),
        ("Уже", 172.),
        ("Обычная", 220.),
    ] {
        desk.click_on("Aa");
        desk.click_on(name);
        let b = bounds(&desk, "Ширина левой панели");
        assert!(((b.x1 + b.x0) / 2. - width).abs() < 2., "{name} {b:?}");
        assert!(!desk.document().is_dirty());
    }
}

#[test]
fn code_spelling_distinguishes_variables_and_dictionary_persists_between_windows() {
    let root = folder("code-proof");
    let file = root.join("test.py");
    fs::write(&file, "превет = 1\nprint(превет] #превет").unwrap();
    let state = root.join("state");
    let saved = || fs::read_to_string(state.join("words.json")).unwrap_or_default();
    let mut desk = Desk::new(&state, vec![file.clone()]);
    desk.stage.ctx.enable_accesskit();
    desk.press(Key::F7, Modifiers::NONE);
    desk.wait("проверка кода", |d| d.sees("Пропускать"));
    assert!(desk.sees("1 из 1"));
    assert!(!desk.sees("Заменить все"));
    desk.choose("Строка 2 · ожидается )");
    let ro_documents::OpenDocument::Markdown(opened) = desk.document() else {
        unreachable!()
    };
    assert_eq!(
        &opened.session.model().text()[opened.session.selection().range()],
        "]"
    );
    desk.choose("В словарь");
    desk.wait("запись слова", |d| {
        d.sees("Опечаток нет") && saved().contains("превет")
    });
    assert!(!desk.document().is_dirty());
    drop(desk);

    let mut desk = Desk::new(&state, vec![file]);
    desk.stage.ctx.enable_accesskit();
    desk.press(Key::F7, Modifiers::NONE);
    desk.wait("чтение словаря", |d| d.sees("Опечаток нет"));
    desk.choose("Словарь");
    desk.choose("Убрать «превет»");
    desk.wait("повторная проверка", |d| {
        d.sees("Пропускать") && saved().trim() == "[]"
    });
    desk.choose("Пропускать");
    desk.wait("временный пропуск", |d| {
        d.sees("Опечаток нет")
    });
    assert!(!desk.document().is_dirty());
    assert_eq!(saved().trim(), "[]");
}

#[test]
fn zoom_slider_drag_reaches_both_limits_in_all_editors() {
    let mut desk = open_report("zoom-slider-drag");
    for name in FILES {
        act(&mut desk, Role::Tab, name, Action::Click);
        let slider = tree(&desk)
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Slider && n.label() == Some("Масштаб документа"))
            .unwrap_or_else(|| panic!("нет ползунка в {name}"))
            .1
            .bounds()
            .unwrap();
        let x = ((slider.x0 + slider.x1) * 0.5) as f32;
        let y = ((slider.y0 + slider.y1) * 0.5) as f32;
        desk.send(ro_stage::press(x, y));
        for (pos, expected) in [
            (slider.x0 as f32 - 15., 0.25),
            (slider.x1 as f32 + 15., 4.),
            (x, 1.),
        ] {
            desk.send(ro_stage::drag(pos, y));
            let bounds = tree(&desk)
                .nodes
                .iter()
                .find(|(_, n)| n.role() == Role::Slider && n.label() == Some("Масштаб документа"))
                .unwrap()
                .1
                .bounds()
                .unwrap();
            assert_eq!(slider, bounds, "{name} slider moved at {expected}");
            let zoom = desk.app.window().active().unwrap().zoom();
            assert!(
                (zoom - expected).abs() < 0.01,
                "{name}: {slider:?}, {zoom} != {expected}"
            );
        }
        desk.send(ro_stage::release(x, y));
        assert!(!desk.document().is_dirty());
    }
}

#[test]
fn ribbon_and_panel_have_distinct_names_and_editor_controls_are_labelled() {
    let mut desk = report_at("labels-in-review", 1540., 1040.);
    desk.click_on("Компактный ▾");
    desk.click_on("Вкладочный интерфейс");
    assert!(has(&desk, Role::Button, "Рецензирование"));
    desk.choose("Панель рецензирования");
    assert!(desk.app.window().panels.review);
    for file in FILES {
        act(&mut desk, Role::Tab, file, Action::Click);
        for (_, node) in &tree(&desk).nodes {
            if matches!(
                node.role(),
                Role::ComboBox | Role::SpinButton | Role::Slider
            ) {
                assert!(
                    node.label().is_some_and(|s| !s.is_empty()) || !node.labelled_by().is_empty(),
                    "{file} {:?} {:?}",
                    node.role(),
                    node.value()
                );
            }
        }
        assert!(!desk.document().is_dirty());
    }
}

#[test]
fn review_controls_fit_and_author_can_cancel_at_all_widths() {
    for (width, height) in [(560., 440.), (900., 650.), (1440., 900.)] {
        let mut desk = report_at(&format!("responsive-review-{width}"), width, height);
        // Одноимённые команды в прокручиваемом инспекторе не относятся к панели.
        if desk.app.window().panels.shows(ro_shell::Panel::Inspector) {
            desk.choose("Скрыть инспектор");
        }
        desk.choose("Рецензирование");
        for name in FILES {
            act(&mut desk, Role::Tab, name, Action::Click);
            let mut found = false;
            for (_, node) in &tree(&desk).nodes {
                let Some(label) = node.label() else { continue };
                if !matches!(
                    label,
                    "Настройки рецензирования"
                        | "Рецензирование"
                        | "Новое примечание"
                        | "Обсуждения"
                        | "Записывать исправления"
                        | "Правки с открытия"
                        | "Пометки"
                        | "Отклонить"
                        | "Принять"
                        | "Заметка"
                        | "По ширине страницы"
                ) {
                    continue;
                }
                let b = node.bounds().unwrap();
                found |= label == "Настройки рецензирования";
                assert!(
                    b.x0 >= 0.
                        && b.y0 >= 0.
                        && b.x1 <= width as f64
                        && b.y1 <= height as f64
                        && b.x1 > b.x0
                        && b.y1 > b.y0,
                    "{label} {name} {width} {b:?}"
                );
            }
            assert!(found, "нет настроек в {name}");
            desk.choose("Настройки рецензирования");
            desk.send(text("Проба"));
            desk.press(Key::Escape, Modifiers::NONE);
            assert!(!desk.sees("Проба"));
            assert!(!desk.document().is_dirty());
        }
        desk.choose("Рецензирование");
        assert!(!desk.sees("Автор · RustOffice"));
    }
}

#[test]
fn zoom_slider_exposes_and_accepts_percentages() {
    use egui::accesskit::ActionData;
    let mut desk = open_report("zoom-slider-percent");
    act(&mut desk, Role::Tab, FILES[0], Action::Click);
    let tree = tree(&desk);
    let (id, slider) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Slider && n.label() == Some("Масштаб документа"))
        .unwrap();
    assert_eq!(
        (slider.min_numeric_value(), slider.max_numeric_value()),
        (Some(25.), Some(400.))
    );
    assert_eq!(slider.numeric_value(), Some(100.));
    let event = ActionRequest {
        action: Action::SetValue,
        target_tree: tree.tree_id,
        target_node: *id,
        data: Some(ActionData::NumericValue(150.)),
    };
    desk.send(vec![Event::AccessKitActionRequest(event)]);
    assert_eq!(desk.app.window().active().unwrap().zoom(), 1.5);
    assert!(!desk.document().is_dirty());
}

#[test]
fn chart_data_fields_keep_addresses_during_keyboard_edits() {
    use ro_documents::DocumentKind;
    use ro_i18n::Language;

    for (editor, name) in [
        (DocumentKind::Writer, "chart.docx"),
        (DocumentKind::Slides, "chart.pptx"),
    ] {
        for language in Language::ALL {
            let root = folder(&format!("accessible-{name}-{}", language.tag()));
            let file = super::desk::file(&root, editor, name);
            let settings = serde_json::json!({"language": language.tag(), "interface": "ribbon"});
            fs::write(root.join("settings.json"), settings.to_string()).unwrap();
            let mut desk = Desk::tall(&root, vec![file]);
            desk.click_on(language.pick("Вставка", "Insert"));
            desk.choose(language.pick("Диаграмма ▾", "Chart ▾"));
            desk.click_on(language.pick("Столбцы", "Columns"));
            desk.click_on(language.pick("Конструктор диаграмм", "Chart Design"));
            desk.choose(language.pick("Изменить данные ▾", "Edit Data ▾"));

            let first = language.pick(
                "Данные диаграммы. Строка 2, столбец 2",
                "Chart data. Row 2, column 2",
            );
            let second = language.pick(
                "Данные диаграммы. Строка 2, столбец 3",
                "Chart data. Row 2, column 3",
            );
            let inspector = format!("{} {first}", language.pick("Инспектор.", "Inspector."));
            for label in [first, &inspector, second] {
                let mut fields = tree(&desk)
                    .nodes
                    .iter()
                    .filter(|(_, n)| n.role() == Role::TextInput && n.label() == Some(label));
                let (_, field) = fields.next().unwrap_or_else(|| panic!("{name} · {label}"));
                assert!(field.supports_action(Action::Focus));
                assert!(field.placeholder().is_none_or(str::is_empty));
                assert!(fields.next().is_none(), "{name} · {label}");
            }
            act(&mut desk, Role::TextInput, first, Action::Focus);
            assert_eq!(focus(&desk).label(), Some(first));
            assert_eq!(focus(&desk).value(), Some(language.pick("4,3", "4.3")));
            desk.press(Key::A, COMMAND);
            desk.send(text("7"));
            assert_eq!(focus(&desk).label(), Some(first));
            assert_eq!(focus(&desk).value(), Some("7"));
            desk.press(Key::Tab, Modifiers::NONE);
            assert_eq!(focus(&desk).label(), Some(second));
            assert_eq!(focus(&desk).value(), Some(language.pick("2,4", "2.4")));
            desk.press(Key::Tab, Modifiers::SHIFT);
            assert_eq!(focus(&desk).label(), Some(first));
            assert_eq!(focus(&desk).value(), Some("7"));

            // Программа чтения с экрана может изменить соседнее поле без перехода в него.
            let third = language.pick(
                "Данные диаграммы. Строка 2, столбец 4",
                "Chart data. Row 2, column 4",
            );
            let change = |label: &str, value: &str| {
                let (id, field) = tree(&desk)
                    .nodes
                    .iter()
                    .find(|(_, n)| n.label() == Some(label))
                    .unwrap();
                assert!(field.supports_action(Action::SetValue));
                Event::AccessKitActionRequest(ActionRequest {
                    action: Action::SetValue,
                    target_tree: tree(&desk).tree_id,
                    target_node: *id,
                    data: Some(egui::accesskit::ActionData::Value(value.into())),
                })
            };
            let value = language.pick("8,5", "8.5");
            desk.send(vec![change(second, value), change(third, "9")]);
            assert_eq!(focus(&desk).label(), Some(first));
            desk.press(Key::Tab, Modifiers::NONE);
            assert_eq!(focus(&desk).label(), Some(second));
            assert_eq!(focus(&desk).value(), Some(value));
            desk.press(Key::Escape, Modifiers::NONE);
            act(&mut desk, Role::TextInput, &inspector, Action::Focus);
            assert_eq!(focus(&desk).value(), Some("7"));
            desk.press(Key::Tab, Modifiers::NONE);
            assert_eq!(focus(&desk).value(), Some(value));
            desk.press(Key::Tab, Modifiers::NONE);
            assert_eq!(focus(&desk).value(), Some("9"));
            desk.press(Key::Tab, Modifiers::NONE);
            let extra = language.pick(
                "Инспектор. Данные диаграммы. Строка 2, столбец 5",
                "Inspector. Chart data. Row 2, column 5",
            );
            assert_eq!(focus(&desk).label(), Some(extra));
            assert_eq!(focus(&desk).value(), Some(""));
            let area = focus(&desk).bounds().unwrap();
            assert!(area.x0 >= 0. && area.x1 <= 1280., "{name} · {area:?}");
        }
    }
}
