//! Правка презентации в окне: кнопки, меню, миниатюры и буфер обмена.

use egui::{Event, Key, Modifiers};
use ro_documents::{DocumentKind, OpenDocument};
use ro_slides::{Presentation, Selection};

use crate::desk::{COMMAND, Desk, file, folder};

fn deck(desk: &Desk) -> &Presentation {
    let OpenDocument::Slides(opened) = desk.document() else {
        panic!("активна не презентация");
    };
    opened.session.model()
}

fn selection(desk: &Desk) -> &Selection {
    let OpenDocument::Slides(opened) = desk.document() else {
        panic!("активна не презентация");
    };
    opened.session.selection()
}

#[test]
fn slide_status_switches_panels_and_preserves_each_zoom() {
    let root = folder("slides-view-switches");
    let path = file(&root, DocumentKind::Slides, "views.pptx");
    let mut desk = Desk::new(&root.join("state"), vec![path]);
    desk.choose("Заметки к слайду");
    assert!(!desk.sees("Заметки"));
    desk.choose("Заметки к слайду");
    assert!(desk.sees("Заметки"));
    desk.choose("Примечания к слайду");
    assert!(desk.sees("Новое примечание"));
    desk.choose("Примечания к слайду");
    assert!(!desk.sees("Новое примечание"));
    let scale = |factor| {
        vec![
            Event::PointerMoved(egui::pos2(640., 400.)),
            Event::Zoom(factor),
        ]
    };
    desk.send(scale(1.5));
    assert!(desk.sees("150 %"));
    desk.choose("Сортировщик слайдов");
    assert!(desk.sees("100 %"));
    assert!(
        !desk
            .stage
            .accessibility()
            .unwrap()
            .nodes
            .iter()
            .any(|(_, node)| {
                matches!(
                    node.label(),
                    Some("Заметки к слайду" | "Примечания к слайду")
                )
            })
    );
    desk.send(scale(0.75));
    assert!(desk.sees("75 %"));
    desk.choose("Обычный режим");
    assert!(desk.sees("150 %"));
    desk.choose("Сортировщик слайдов");
    assert!(desk.sees("75 %"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert!(desk.sees("150 %"));
    assert!(!desk.document().is_dirty());
}

#[test]
fn slide_comments_restore_the_inspector_unless_a_tab_was_chosen() {
    let root = folder("slides-comments-inspector");
    let path = file(&root, DocumentKind::Slides, "inspector.pptx");
    let mut desk = Desk::new(&root.join("state"), vec![path]);
    let comments = "Примечания к слайду";
    let slide = "Пропускать при показе";
    desk.click_on("Слайд");
    assert!(desk.sees(slide));
    desk.choose(comments);
    assert!(desk.sees("Новое примечание"));
    desk.choose(comments);
    assert!(desk.sees(slide));

    desk.choose("Закрыть инспектор");
    desk.choose(comments);
    assert!(desk.sees("Новое примечание"));
    desk.choose(comments);
    assert!(!desk.app.window().panels.inspector);

    // Вручную выбранная вкладка остаётся открытой после следующего просмотра.
    desk.choose(comments);
    desk.click_on("Слайд");
    assert!(desk.sees(slide));
    desk.choose(comments);
    desk.choose(comments);
    assert!(desk.sees(slide));
    assert!(!desk.document().is_dirty());
}

#[test]
fn reading_controls_navigate_and_return_to_the_last_slide() {
    let root = folder("slides-window-reading");
    let path = file(&root, DocumentKind::Slides, "read.pptx");
    let mut desk = Desk::new(&root.join("state"), vec![path]);
    let second = deck(&desk).slides[1].id;
    desk.choose("Режим чтения");
    assert!(desk.sees("Завершить чтение"));
    desk.choose("Вперёд по показу");
    assert!(desk.sees("Слайд 2 из"));
    desk.choose("Назад по показу");
    assert!(desk.sees("Слайд 1 из"));
    desk.press(Key::ArrowRight, Modifiers::NONE);
    desk.click_on("Завершить чтение");
    assert_eq!(selection(&desk).slide, second);
    desk.choose("Слайд-шоу с текущего слайда");
    assert!(!desk.sees("Завершить чтение") && !desk.sees("100 %"));
    desk.press(Key::Escape, Modifiers::NONE);
    assert_eq!(selection(&desk).slide, second);
    assert!(desk.sees("100 %"));
    assert!(!desk.document().is_dirty());
}

#[test]
fn slide_is_built_with_buttons_and_copied_to_another_file() {
    let folder = folder("slides-building");
    let files = ["a.pptx", "b.pptx"].map(|name| file(&folder, DocumentKind::Slides, name));
    let mut desk = Desk::new(&folder.join("state"), files.to_vec());
    desk.click_on("a.pptx");
    let count = deck(&desk).slides.len();
    desk.press(Key::M, COMMAND);
    assert_eq!(deck(&desk).slides.len(), count + 1);
    // Фигура из галереи, набор сразу после вставки.
    desk.choose("Вставить фигуру");
    desk.choose("Сердце");
    desk.send(vec![Event::Text("Люблю".into())]);
    let own = selection(&desk).clone();
    let shape = deck(&desk).shape(own.slide, own.shape.unwrap()).unwrap();
    assert_eq!(shape.geometry.name(), Some("heart"));
    assert_eq!(shape.plain_text(), "Люблю");
    desk.press(Key::Escape, Modifiers::NONE);
    let text = desk.copy(Event::Copy);
    assert_eq!(text, "Люблю");
    // В другой презентации появляется фигура, а не надпись с её текстом.
    desk.click_on("b.pptx");
    desk.send(vec![Event::Paste(text)]);
    let own = selection(&desk).clone();
    let shape = deck(&desk).shape(own.slide, own.shape.unwrap()).unwrap();
    assert_eq!(shape.geometry.name(), Some("heart"));
    // Другой текст вставляется надписью.
    desk.press(Key::Escape, Modifiers::NONE);
    desk.send(vec![Event::Paste("просто текст".into())]);
    let own = selection(&desk).clone();
    let shape = deck(&desk).shape(own.slide, own.shape.unwrap()).unwrap();
    assert!(shape.is_text_box);
}

#[test]
fn single_shape_has_no_gaps_for_unavailable_arrangement_groups() {
    let root = folder("slides-single-arrangement");
    let path = file(&root, DocumentKind::Slides, "a.pptx");
    let mut desk = Desk::new(&root.join("state"), vec![path]);
    desk.choose("Вставить надпись");
    desk.choose("Расположение");
    desk.send(Vec::new());
    let y = |name| {
        desk.stage
            .find(name)
            .unwrap_or_else(|| panic!("нет строки «{name}»"))
            .center()
            .y
    };
    let left = y("Выровнять фигуры по левому краю");
    let step = y("Выровнять фигуры по центру") - left;
    let gap = y("Текст в фигуре") - y("Выровнять фигуры по нижнему краю");
    // У одной надписи нет распределения и группировки. Перед подменю
    // остаётся один разделитель независимо от высоты строки темы.
    assert!(!desk.sees("Разгруппировать"));
    assert!(
        gap > step && gap < 1.8 * step,
        "интервал {gap}, строка {step}"
    );
}

#[test]
fn slide_is_cut_and_pasted_from_the_strip() {
    let folder = folder("slides-cutting");
    let path = file(&folder, DocumentKind::Slides, "a.pptx");
    let mut desk = Desk::new(&folder.join("state"), vec![path]);
    desk.press(Key::M, COMMAND);
    let before: Vec<_> = deck(&desk).slides.iter().map(|slide| slide.id).collect();
    desk.choose("Слайд 2");
    let text = desk.copy(Event::Cut);
    assert_eq!(deck(&desk).slides.len(), before.len() - 1);
    desk.send(vec![Event::Paste(text)]);
    assert_eq!(deck(&desk).slides.len(), before.len());
    desk.press(Key::A, COMMAND);
    let slide = deck(&desk).slide(selection(&desk).slide).unwrap();
    assert_eq!(selection(&desk).all().len(), slide.shapes.len());
    assert!(slide.shapes.len() > 1);
}

#[test]
fn slides_are_sorted_into_sections_in_the_window() {
    let folder = folder("slides-sorting");
    let path = file(&folder, DocumentKind::Slides, "a.pptx");
    let mut desk = Desk::new(&folder.join("state"), vec![path.clone()]);
    let start = deck(&desk).clone();
    let last = start.slides[1].id;
    desk.choose("Сортировщик слайдов");
    // Те же миниатюры слева не повторяются.
    let names = |desk: &mut Desk| -> Vec<String> {
        desk.send(Vec::new());
        let tree = desk.stage.accessibility().expect("нет дерева AccessKit");
        let nodes = tree.nodes.iter();
        nodes
            .filter_map(|(_, node)| node.label().map(str::to_owned))
            .collect()
    };
    let seen = names(&mut desk);
    let slides = seen.iter().filter(|name| name.starts_with("Слайд 1."));
    assert_eq!(slides.count(), 1, "{seen:?}");
    desk.press(Key::ArrowRight, Modifiers::NONE);
    assert_eq!(selection(&desk).slide, last);
    // Новая секция сразу получает название.
    desk.open_commands();
    desk.send(vec![Event::Text("новая секция".into())]);
    desk.press(Key::Enter, Modifiers::NONE);
    desk.send(vec![Event::Text("Итоги".into())]);
    // Сохранение забирает набранное из поля.
    desk.press(Key::S, COMMAND);
    desk.wait("запись файла", |desk| {
        !desk.document().is_dirty()
    });
    let show = |deck: &Presentation| -> Vec<(String, usize)> {
        let all = deck.sections.iter();
        all.map(|known| (known.name.clone(), known.count)).collect()
    };
    let expected = [("Секция по умолчанию".into(), 1), ("Итоги".into(), 1)];
    assert_eq!(show(deck(&desk)), expected);
    let bytes = std::fs::read(&path).unwrap();
    let saved = OpenDocument::open(bytes.as_slice(), &crate::desk::options()).unwrap();
    let OpenDocument::Slides(saved) = saved else {
        panic!("записана не презентация");
    };
    assert_eq!(show(saved.session.model()), expected);
    let seen = names(&mut desk);
    let heading = "Секция 2. Итоги, слайдов: 1";
    assert!(seen.iter().any(|name| name == heading), "{seen:?}");
    // В свёрнутой секции остаётся заголовок, нажатие Delete не удаляет слайд.
    desk.choose("Свернуть секцию «Итоги»");
    let seen = names(&mut desk);
    assert!(seen.iter().any(|name| name == heading));
    assert!(!seen.iter().any(|name| name.starts_with("Слайд 2.")));
    desk.press(Key::Delete, Modifiers::NONE);
    desk.press(Key::Space, Modifiers::NONE);
    assert!(
        names(&mut desk)
            .iter()
            .any(|name| name.starts_with("Слайд 2."))
    );
    assert!(!desk.document().is_dirty());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    // Escape закрывает меню секции, а не сортировщик.
    let place = desk.stage.find("Итоги").expect("нет заголовка").center();
    let button = |pressed| Event::PointerButton {
        pos: place,
        button: egui::PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    desk.send(vec![
        Event::PointerMoved(place),
        button(true),
        button(false),
    ]);
    assert!(desk.sees("Секция выше"));
    desk.press(Key::Escape, Modifiers::NONE);
    assert!(!desk.sees("Секция выше") && desk.sees("Итоги"));
    // После сохранения и меню клавиатура остаётся у сетки.
    desk.press(Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(selection(&desk).slide, start.slides[0].id);
    desk.press(Key::Delete, Modifiers::NONE);
    assert_eq!(deck(&desk).slides.len(), 1);
    for _ in 0..3 {
        desk.press(Key::Z, COMMAND);
    }
    assert_eq!(deck(&desk), &start);
    desk.press(Key::Enter, Modifiers::NONE);
    assert!(
        !names(&mut desk)
            .iter()
            .any(|name| name.starts_with("Сортировщик слайдов. "))
    );
}

#[test]
fn select_all_in_sorter_targets_slides_instead_of_shapes() {
    let folder = folder("slides-multiple");
    let path = file(&folder, DocumentKind::Slides, "a.pptx");
    let mut desk = Desk::new(&folder.join("state"), vec![path]);
    let start = deck(&desk).clone();
    assert!(start.slides.len() > 1);
    desk.choose("Сортировщик слайдов");
    desk.press(Key::A, COMMAND);
    assert!(selection(&desk).shape.is_none());
    desk.press(Key::Delete, Modifiers::NONE);
    assert!(deck(&desk).slides.is_empty());
    desk.press(Key::Z, COMMAND);
    assert_eq!(deck(&desk), &start);
}

#[test]
fn copy_and_cut_selected_slides_in_the_window() {
    let folder = folder("slides-copy-group");
    let path = file(&folder, DocumentKind::Slides, "a.pptx");
    let mut desk = Desk::new(&folder.join("state"), vec![path.clone()]);
    let start = deck(&desk).clone();
    desk.choose("Сортировщик слайдов");
    desk.press(Key::A, COMMAND);
    let text = desk.copy(Event::Copy);
    assert_eq!(deck(&desk), &start);
    desk.send(vec![Event::Paste(text)]);
    assert_eq!(deck(&desk).slides.len(), 2 * start.slides.len());
    desk.press(Key::S, COMMAND);
    desk.wait("запись файла", |desk| {
        !desk.document().is_dirty()
    });
    let bytes = std::fs::read(path).unwrap();
    let OpenDocument::Slides(saved) =
        OpenDocument::open(bytes.as_slice(), &crate::desk::options()).unwrap()
    else {
        panic!("нет презентации")
    };
    assert_eq!(saved.session.model().slides.len(), 2 * start.slides.len());
    desk.press(Key::Z, COMMAND);
    assert_eq!(deck(&desk), &start);
    desk.press(Key::A, COMMAND);
    let text = desk.copy(Event::Cut);
    assert!(deck(&desk).slides.is_empty());
    desk.send(vec![Event::Paste(text)]);
    assert_eq!(deck(&desk).slides.len(), start.slides.len());
    desk.press(Key::Z, COMMAND);
    assert!(deck(&desk).slides.is_empty());
    desk.press(Key::Z, COMMAND);
    assert_eq!(deck(&desk), &start);
}

#[test]
fn copy_section_from_heading_to_another_presentation() {
    let folder = folder("slides-copy-section");
    let files = ["a.pptx", "b.pptx"].map(|name| file(&folder, DocumentKind::Slides, name));
    let mut desk = Desk::new(&folder.join("state"), files.to_vec());
    desk.click_on("a.pptx");
    desk.choose("Сортировщик слайдов");
    desk.open_commands();
    desk.send(vec![Event::Text("новая секция".into())]);
    desk.press(Key::Enter, Modifiers::NONE);
    desk.send(vec![Event::Text("Обзор".into())]);
    desk.press(Key::Enter, Modifiers::NONE);
    let place = desk.stage.find("Обзор").unwrap().center();
    let button = |pressed| Event::PointerButton {
        pos: place,
        button: egui::PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    desk.send(vec![
        Event::PointerMoved(place),
        button(true),
        button(false),
    ]);
    let pos = desk.stage.find("Копировать секцию").unwrap().center();
    desk.stage
        .frame(ro_stage::click(pos.x, pos.y), |ui| desk.app.show(ui));
    let copied = desk.stage.copied().unwrap();
    desk.send(Vec::new());
    desk.click_on("b.pptx");
    let before = deck(&desk).clone();
    desk.send(vec![Event::Paste(copied)]);
    let show = |d: &Presentation| {
        d.sections
            .iter()
            .map(|s| (s.name.clone(), s.count))
            .collect::<Vec<_>>()
    };
    let expected = [
        ("Секция по умолчанию".into(), 1),
        ("Обзор".into(), 2),
        ("Секция по умолчанию".into(), 1),
    ];
    assert_eq!(show(deck(&desk)), expected);
    desk.press(Key::S, COMMAND);
    desk.wait("запись файла", |desk| {
        !desk.document().is_dirty()
    });
    let bytes = std::fs::read(&files[1]).unwrap();
    let OpenDocument::Slides(saved) =
        OpenDocument::open(bytes.as_slice(), &crate::desk::options()).unwrap()
    else {
        panic!("нет презентации")
    };
    assert_eq!(show(saved.session.model()), expected);
    desk.press(Key::Z, COMMAND);
    assert_eq!(deck(&desk), &before);
}

#[test]
fn ribbon_shape_format_popover_keeps_nested_pickers_open_and_edits_style() {
    let root = folder("slides-ribbon-shape-format");
    let state = root.join("state");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(
        state.join("settings.json"),
        r#"{"interface":"ribbon","inspector":false}"#,
    )
    .unwrap();
    let path = file(&root, DocumentKind::Slides, "format.pptx");
    let mut desk = Desk::new(&state, vec![path]);

    desk.click_on("Вставка");
    desk.click_on("Фигуры ▾");
    desk.choose("Прямоугольник");
    assert!(desk.sees("Формат фигуры"));

    desk.click_on("Контур и эффекты ▾");
    assert!(desk.sees("Вид") && desk.sees("Эффекты"));

    // Выбор другой формы во вложенном меню не закрывает «Контур и эффекты».
    desk.click_on("Прямоугольник");
    desk.choose("Сердце");
    let own = selection(&desk).clone();
    let shape = deck(&desk).shape(own.slide, own.shape.unwrap()).unwrap();
    assert_eq!(shape.geometry.name(), Some("heart"));
    assert!(desk.sees("Эффекты"));

    // Снятие заливки во вложенной палитре не закрывает панель.
    desk.choose("Заливка:");
    desk.click_on("Без заливки");
    let shape = deck(&desk).shape(own.slide, own.shape.unwrap()).unwrap();
    assert_eq!(shape.look.fill, ro_slides::shapes::Fill::None);
    assert!(desk.sees("Эффекты"));

    // Вложенный ComboBox «Штрих» меняет линию и оставляет панель открытой.
    desk.click_on("Сплошной");
    desk.click_on("Точки");
    let shape = deck(&desk).shape(own.slide, own.shape.unwrap()).unwrap();
    assert_eq!(shape.look.line.dash, ro_slides::shapes::Dash::SystemDot);
    assert!(desk.sees("Эффекты"));

    // Флажок «Тень -> Показывать» работает внутри панели.
    desk.click_on("Показывать");
    let shape = deck(&desk).shape(own.slide, own.shape.unwrap()).unwrap();
    assert!(shape.look.effects.shadow.is_some());
    assert!(desk.sees("Эффекты"));

    desk.press(Key::Escape, Modifiers::NONE);
    assert!(!desk.sees("Мягкие края"));
}

#[test]
fn ribbon_animation_tab_adds_effects_keeps_nested_menus_open_and_opens_pane() {
    let root = folder("slides-ribbon-animation");
    let state = root.join("state");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(
        state.join("settings.json"),
        r#"{"interface":"ribbon","inspector":false}"#,
    )
    .unwrap();
    let path = file(&root, DocumentKind::Slides, "anim.pptx");
    let mut desk = Desk::new(&state, vec![path]);

    desk.click_on("Вставка");
    desk.click_on("Фигуры ▾");
    desk.choose("Прямоугольник");
    assert!(selection(&desk).shape.is_some());

    desk.click_on("Анимация");
    assert!(desk.sees("Возникновение") && desk.sees("Область анимации"));

    // Прямая кнопка эффекта на ленте сразу добавляет анимацию.
    desk.click_on("Выцветание");
    let slide_id = selection(&desk).slide;
    assert_eq!(deck(&desk).slide(slide_id).unwrap().effects.len(), 1);

    // Всплывающая панель «Добавить анимацию ▾» не закрывается при выборе из подменю.
    desk.click_on("Добавить анимацию ▾");
    assert!(desk.sees("Добавить эффект") && desk.sees("Проверить"));
    desk.click_on("Добавить эффект");
    desk.click_on("Выделение");
    desk.click_on("Вращение");
    assert_eq!(deck(&desk).slide(slide_id).unwrap().effects.len(), 2);
    assert!(desk.sees("Проверить"));

    // Раскрываем первый эффект и меняем «Начало» через вложенный ComboBox.
    desk.choose("1  Выцветание:");
    desk.click_on("По щелчку");
    desk.click_on("После предыдущего");
    assert_eq!(
        deck(&desk).slide(slide_id).unwrap().effects[0].start,
        ro_slides::Start::After
    );
    assert!(desk.sees("Проверить"));

    // «Проверить» закрывает панель, чтобы не загораживать предпросмотр на слайде.
    desk.click_on("Проверить");
    assert!(!desk.sees("Добавить эффект"));

    // «Область анимации» открывает инспектор сразу на вкладке «Анимация».
    desk.click_on("Область анимации");
    assert!(desk.app.window().panels.inspector);
    assert!(desk.sees("Добавить эффект"));
}

#[test]
fn ribbon_popovers_in_writer_and_sheets_keep_nested_controls_open() {
    let root = folder("ribbon-writer-sheets-popovers");
    let state = root.join("state");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(
        state.join("settings.json"),
        r#"{"interface":"ribbon","inspector":false}"#,
    )
    .unwrap();
    let writer = file(&root, DocumentKind::Writer, "doc.docx");
    let sheets = file(&root, DocumentKind::Sheets, "book.xlsx");
    let mut desk = Desk::new(&state, vec![writer, sheets]);

    // Активна книга Sheets: проверяем ComboBox «Бумага» и флажки «Печать ▾» на ленте.
    desk.click_on("Разметка страницы");
    desk.click_on("Параметры страницы ▾");
    assert!(desk.sees("Бумага") && desk.sees("Альбомная"));
    desk.click_on("A4");
    desk.click_on("A3");
    assert!(desk.sees("Альбомная"));
    let OpenDocument::Sheets(opened) = desk.document() else {
        panic!("ожидалась книга Sheets");
    };
    let sheet_id = opened.session.selection().sheet;
    let a3 = ro_sheets::Paper::ALL
        .iter()
        .find(|p| p.name == "A3")
        .unwrap()
        .code;
    assert_eq!(
        opened.session.model().layout(sheet_id).unwrap().print.paper,
        a3
    );

    desk.click_on("Печать ▾");
    desk.click_on("Печатать сетку");
    let OpenDocument::Sheets(opened) = desk.document() else {
        panic!("ожидалась книга Sheets");
    };
    assert!(
        opened
            .session
            .model()
            .layout(sheet_id)
            .unwrap()
            .print
            .has_grid
    );

    // Переключаемся на Writer: проверяем вложенное меню поля «Сверху» на вкладке «Макет».
    desk.click_on("doc.docx");
    desk.click_on("Макет");
    desk.click_on("Поля и размер ▾");
    assert!(desk.sees("Альбомная"));
    desk.choose("Варианты · Сверху");
    desk.click_on("36 пт");
    assert!(desk.sees("Альбомная"));
    let OpenDocument::Writer(opened) = desk.document() else {
        panic!("ожидался документ Writer");
    };
    let paragraph = opened.session.selection().head.paragraph;
    assert_eq!(
        opened.session.model().section_at(paragraph).page.margin_top,
        720
    );
}

#[test]
fn copy_chart_slide_to_another_presentation() {
    let folder = folder("slides-copy-chart");
    let source = folder.join("P01.pptx");
    std::fs::write(
        &source,
        include_bytes!("../../../../fixtures/synthetic/P01.pptx"),
    )
    .unwrap();
    let target = file(&folder, DocumentKind::Slides, "b.pptx");
    let mut desk = Desk::new(&folder.join("state"), vec![source, target.clone()]);
    desk.click_on("P01.pptx");
    desk.choose("Сортировщик слайдов");
    desk.press(Key::ArrowRight, Modifiers::NONE);
    let chart = |deck: &Presentation| {
        deck.slides[1]
            .shapes
            .iter()
            .find_map(|shape| shape.chart_source.clone())
            .unwrap()
    };
    let expected = chart(deck(&desk));
    assert!(expected.workbook.is_some());
    let text = desk.copy(Event::Copy);
    desk.click_on("b.pptx");
    let before = deck(&desk).clone();
    desk.send(vec![Event::Paste(text)]);
    assert_eq!(deck(&desk).slides.len(), before.slides.len() + 1);
    assert_eq!(chart(deck(&desk)), expected);
    desk.press(Key::S, COMMAND);
    desk.wait("запись файла", |desk| {
        !desk.document().is_dirty()
    });
    let bytes = std::fs::read(&target).unwrap();
    let OpenDocument::Slides(saved) =
        OpenDocument::open(bytes.as_slice(), &crate::desk::options()).unwrap()
    else {
        panic!("нет презентации")
    };
    assert_eq!(chart(saved.session.model()), expected);
    desk.press(Key::Z, COMMAND);
    assert_eq!(deck(&desk), &before);
}

#[test]
fn design_gallery_changes_existing_slides_or_creates_a_separate_deck() {
    let root = folder("slides-design-gallery");
    let path = file(&root, DocumentKind::Slides, "source.pptx");
    let mut desk = Desk::new(&root.join("state"), vec![path]);
    let before = deck(&desk).clone();
    desk.choose("Оформление слайдов");
    assert!(desk.sees("Новая презентация по шаблону"));
    desk.click_on("Лес");
    assert_eq!(deck(&desk).masters[0].theme.name, "Forest");
    desk.press(Key::Z, COMMAND);
    assert_eq!(deck(&desk), &before);
    desk.choose("Оформление слайдов");
    desk.click_on("Орбита");
    desk.wait("открытие шаблона", |desk| {
        desk.app.window().tabs().len() == 2
    });
    assert_eq!(deck(&desk).slides.len(), 4);
    assert_eq!(deck(&desk).masters[0].theme.name, "Night");
    desk.click_on("source.pptx");
    assert_eq!(deck(&desk), &before);
}

#[test]
fn ribbon_galleries_open_from_their_editor_tabs() {
    for (kind, name, section, button, item, expected) in [
        (
            DocumentKind::Slides,
            "design.pptx",
            "Конструктор",
            "Шаблоны ▾",
            "Атлас",
            "Новая презентация по шаблону",
        ),
        (
            DocumentKind::Sheets,
            "functions.xlsx",
            "Формулы",
            "Логические ▾",
            "ЕСЛИ",
            "Вставить функцию",
        ),
    ] {
        let root = folder(name);
        let state = root.join("state");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(
            state.join("settings.json"),
            r#"{"interface":"ribbon","inspector":false}"#,
        )
        .unwrap();
        let path = file(&root, kind, name);
        let mut desk = Desk::new(&state, vec![path]);
        desk.click_on(section);
        desk.click_on(button);
        assert!(desk.sees(expected));
        desk.click_on(item);
        if kind == DocumentKind::Sheets {
            assert!(desk.sees("=ЕСЛИ("));
        } else {
            desk.wait("открытие шаблона", |desk| {
                desk.app.window().tabs().len() == 2
            });
            assert_eq!(deck(&desk).masters[0].theme.name, "Forest");
        }
    }
}
