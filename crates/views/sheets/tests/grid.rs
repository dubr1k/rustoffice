//! Ввод, переходы и указатель в сетке без экрана.

use egui::{Event, Key, Modifiers};
use ro_calc::{Cell, CellKey, Value};
use ro_i18n::Language;
use ro_sheets::{Selection, SheetsSession, Workbook};
use ro_sheets_view::SheetsView;
use ro_stage::{Stage, click, drag, key, press, release, text};
use ro_view_kit::Kit;

const NONE: Modifiers = Modifiers::NONE;

struct Desk {
    stage: Stage,
    kit: Kit,
    view: SheetsView,
    session: SheetsSession,
}

impl Desk {
    fn new(language: Language) -> Self {
        Self::with_book(language, Workbook::with_sheet("Лист1").unwrap())
    }

    fn with_book(language: Language, mut book: Workbook) -> Self {
        book.book.environment.language = language;
        let sheet = book.first_sheet().unwrap();
        let mut session = SheetsSession::new(book);
        session.select(Selection::cell(CellKey::new(sheet, Cell::default())));
        let mut desk = Self {
            stage: Stage::new(900.0, 600.0),
            kit: Kit::new(language),
            view: SheetsView::default(),
            session,
        };
        desk.send(Vec::new());
        let (x, y) = desk.center("A1");
        desk.send(click(x, y));
        desk.send(Vec::new());
        desk
    }

    fn send(&mut self, events: Vec<Event>) -> Option<String> {
        let (kit, view, session) = (&mut self.kit, &mut self.view, &mut self.session);
        let mut error = None;
        self.stage.frame(events, |ui| {
            error = view.show(ui, kit, session, 1.0, true, &|_| None).error;
        });
        // После каждого события окно перерисовывается ещё раз.
        self.stage.frame(Vec::new(), |ui| {
            view.show(ui, kit, session, 1.0, true, &|_| None);
        });
        error
    }

    /// Середина ячейки на экране. Столбцы по 64 точки, строки по 20.
    fn center(&self, address: &str) -> (f32, f32) {
        let cell = Cell::parse(address).unwrap();
        let corner = self
            .stage
            .find("A")
            .map_or(egui::pos2(68.0, 45.0), |rect| rect.center());
        let left = corner.x - 32.0;
        let top = corner.y + 11.0;
        (
            left + cell.column as f32 * 64.0 + 32.0,
            top + cell.row as f32 * 20.0 + 10.0,
        )
    }

    fn click(&mut self, address: &str) {
        let (x, y) = self.center(address);
        self.send(press(x, y));
        self.send(release(x, y));
        self.send(Vec::new());
    }

    fn type_in(&mut self, value: &str) {
        for symbol in value.chars() {
            self.send(text(&symbol.to_string()));
        }
    }

    fn value(&self, address: &str) -> Value {
        let sheet = self.session.selection().sheet;
        let key = CellKey::new(sheet, Cell::parse(address).unwrap());
        self.session.model().book.value(key)
    }

    fn active(&self) -> String {
        self.session.selection().active.to_string()
    }
}

/// Считаем именно линии проверки, а не текст или подсказки словаря.
fn waves(frame: &egui::FullOutput) -> usize {
    frame
        .shapes
        .iter()
        .filter(|shape| {
            if let egui::Shape::Path(path) = &shape.shape
                && let egui::epaint::ColorMode::Solid(color) = &path.stroke.color
            {
                return *color == egui::Color32::from_rgb(0xE0, 0x3E, 0x36);
            }
            false
        })
        .count()
}

fn grid_waves(desk: &mut Desk) -> usize {
    let mut frame = desk.stage.ctx.run_ui(Default::default(), |ui| {
        desk.view
            .show(ui, &mut desk.kit, &mut desk.session, 1.0, true, &|_| None);
    });
    frame.textures_delta.clear();
    waves(&frame)
}

#[test]
fn spelling_marks_only_visible_committed_text_and_never_prints() {
    use std::time::{Duration, Instant};

    let mut book = Workbook::with_sheet("Лист1").unwrap();
    let sheet = book.first_sheet().unwrap();
    let at = |address| CellKey::new(sheet, Cell::parse(address).unwrap());
    for address in ["A1", "A3", "A4", "D1"] {
        book.book
            .set_value(at(address), Value::from("превет"))
            .unwrap();
    }
    book.book.set_hidden_rows(sheet, [2], [3]);
    book.layouts[0].hidden_columns.insert(3);
    book.book.enter_formula(at("B1"), "=A3:A4").unwrap();
    book.book.set_value(at("C1"), Value::Number(1.0)).unwrap();
    book.formats[0].number = ro_sheets::NumberFormat::new(r#"0" teh""#);
    book.book.recalculate();
    assert!(book.shown(at("C1"), Language::Russian).text.contains("teh"));
    assert_eq!(book.book.value(at("B1")), Value::from("превет"));
    assert_eq!(book.book.view(at("B2")).spilled_from, Some(at("B1").cell));
    let mut desk = Desk::with_book(Language::Russian, book);
    let start = Instant::now();
    while !desk.kit.proof.prepare(&desk.stage.ctx) {
        assert!(start.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(10));
    }
    desk.kit.proof.is_on = false;
    assert_eq!(grid_waves(&mut desk), 0);
    desk.kit.proof.is_on = true;
    assert_eq!(grid_waves(&mut desk), 1);

    let mut page = desk.stage.ctx.run_ui(Default::default(), |ui| {
        ro_sheets_view::SheetPages::default().draw(
            ui,
            &mut desk.kit,
            (&mut desk.session, sheet),
            0,
            &Default::default(),
            &|_| None,
        );
    });
    page.textures_delta.clear();
    assert!(
        page.shapes.iter().any(
            |shape| matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text() == "превет")
        )
    );
    assert_eq!(waves(&page), 0);

    desk.view
        .enter(&mut desk.session, Language::Russian)
        .unwrap();
    assert!(desk.view.is_entering());
    assert_eq!(grid_waves(&mut desk), 0);
    desk.send(key(Key::Escape, NONE));
    assert_eq!(grid_waves(&mut desk), 1);
    desk.kit.proof.learn("превет");
    assert_eq!(grid_waves(&mut desk), 0);
}

#[test]
fn rounded_rows_fit_even_when_their_combined_rounding_exceeds_the_margin() {
    let mut desk = Desk::new(Language::Russian);
    let mut selection = *desk.session.selection();
    selection.anchor = Cell::parse("A46").unwrap();
    desk.session.select(selection);
    desk.view.fit_selection();
    desk.send(Vec::new());
    let height = (desk.view.fitted_zoom().unwrap() * 20.).round();
    assert!(height * 46. <= 502. && height >= 10., "{height}");
}

#[test]
fn fit_selection_and_hide_formula_bar_do_not_change_the_sheet() {
    let mut desk = Desk::new(Language::Russian);
    let mut selection = *desk.session.selection();
    selection.active = Cell::parse("M20").unwrap();
    selection.anchor = Cell::parse("T31").unwrap();
    desk.session.select(selection);
    let revision = desk.session.revision();
    desk.view.fit_selection();
    desk.send(Vec::new());
    let zoom = desk.view.fitted_zoom().unwrap();
    assert!(zoom > 1.4);
    assert!(desk.stage.find("T").is_some());
    let top = desk.stage.find("M").unwrap().top();
    desk.view.hide_formula_bar = true;
    desk.send(Vec::new());
    assert!((top - desk.stage.find("M").unwrap().top() - 34.0).abs() <= 1.0);
    assert_eq!(desk.session.selection(), &selection);
    selection.anchor = selection.active;
    desk.session.select(selection);
    desk.send(Vec::new());
    assert!((desk.view.fitted_zoom().unwrap() - zoom).abs() < 0.01);
    desk.view.clear_fit();
    desk.send(Vec::new());
    assert_eq!(desk.view.fitted_zoom(), None);
    assert_eq!(desk.session.revision(), revision);
}

#[test]
fn cancelling_ime_at_a_filled_cell_keeps_the_value_and_history() {
    let mut desk = Desk::new(Language::Russian);
    desk.type_in("42");
    desk.send(key(Key::Enter, NONE));
    desk.click("A1");
    let mark = |text: &str| {
        Event::Ime(egui::ImeEvent::Preedit {
            text: text.into(),
            active_range_chars: None,
        })
    };
    desk.send(vec![mark("е")]);
    desk.send(vec![mark("")]);
    desk.click("B1");
    assert_eq!(desk.value("A1"), Value::Number(42.0));
    assert_eq!(desk.session.undo_depth(), 1);
    desk.send(vec![
        mark("е"),
        mark(""),
        Event::Ime(egui::ImeEvent::Commit("ё".into())),
    ]);
    desk.send(key(Key::Enter, NONE));
    assert_eq!(desk.value("B1"), Value::from("ё"));
    assert!(desk.session.undo());
    assert_eq!(desk.value("A1"), Value::Number(42.0));
    assert_eq!(desk.session.undo_depth(), 1);
}

#[test]
fn values_and_formulas_are_typed_in_russian() {
    let mut desk = Desk::new(Language::Russian);
    desk.type_in("12,5");
    desk.send(key(Key::Enter, NONE));
    assert_eq!(
        (desk.value("A1"), desk.active().as_str()),
        (Value::Number(12.5), "A2")
    );
    desk.type_in("4");
    desk.send(key(Key::Tab, NONE));
    assert_eq!(desk.active(), "B2");
    // Пропущенная скобка дописывается.
    desk.type_in("=СУММ(A1;A2");
    desk.send(key(Key::Enter, NONE));
    assert_eq!(desk.value("B2"), Value::Number(16.5));
    desk.send(key(Key::ArrowUp, NONE));
    assert_eq!(desk.active(), "B2");
    assert!(desk.stage.text().contains("16,5"));
    assert_eq!(desk.send(key(Key::Delete, NONE)), None);
    assert_eq!(desk.value("B2"), Value::Blank);
}

#[test]
fn english_interface_reads_english_formulas() {
    let mut desk = Desk::new(Language::English);
    desk.type_in("=SUM(1.5,2)");
    desk.send(key(Key::Enter, NONE));
    assert_eq!(desk.value("A1"), Value::Number(3.5));
    desk.send(Vec::new());
    assert!(desk.stage.text().contains("3.5"));
}

#[test]
fn rejected_formula_stays_on_screen() {
    let mut desk = Desk::new(Language::Russian);
    desk.type_in("=1+");
    let error = desk.send(key(Key::Enter, NONE));
    assert!(error.is_some());
    desk.send(Vec::new());
    assert_eq!(desk.value("A1"), Value::Blank);
    desk.type_in("2");
    desk.send(key(Key::Enter, NONE));
    assert_eq!(desk.value("A1"), Value::Number(3.0));
    desk.click("B1");
    desk.type_in("лишнее");
    desk.send(key(Key::Escape, NONE));
    assert_eq!(desk.value("B1"), Value::Blank);
}

#[test]
fn clicked_cells_become_references() {
    let mut desk = Desk::new(Language::Russian);
    for number in ["1", "2", "3"] {
        desk.type_in(number);
        desk.send(key(Key::Enter, NONE));
    }
    desk.click("C1");
    desk.type_in("=СУММ(");
    let ((x, y), (_, end)) = (desk.center("A1"), desk.center("A3"));
    desk.send(press(x, y));
    desk.send(drag(x, y + 10.0));
    desk.send(drag(x, end));
    desk.send(release(x, end));
    desk.send(Vec::new());
    desk.type_in(")*2");
    desk.send(key(Key::Enter, NONE));
    assert_eq!(desk.value("C1"), Value::Number(12.0));
    let key = CellKey::new(desk.session.selection().sheet, Cell::new(0, 2));
    let formula = desk
        .session
        .model()
        .book
        .formula_text(key, Language::Russian);
    assert_eq!(formula.as_deref(), Some("=СУММ(A1:A3)*2"));
}

/// После ввода в строке формул клавиатура у сетки, как после ввода в ячейке.
#[test]
fn formula_bar_returns_the_keyboard_to_the_grid() {
    let mut desk = Desk::new(Language::Russian);
    desk.send(press(500.0, 17.0));
    desk.send(release(500.0, 17.0));
    desk.type_in("=2*3");
    assert_eq!(desk.value("A1"), Value::Blank);
    desk.send(key(Key::Enter, NONE));
    assert_eq!(
        (desk.value("A1"), desk.active()),
        (Value::Number(6.0), "A2".into())
    );
    desk.type_in("5");
    desk.send(key(Key::Enter, NONE));
    assert_eq!(
        (desk.value("A2"), desk.active()),
        (Value::Number(5.0), "A3".into())
    );
}

#[test]
fn suggested_function_is_accepted_with_tab() {
    let mut desk = Desk::new(Language::Russian);
    desk.type_in("=СУММЕСЛ");
    desk.send(Vec::new());
    assert!(desk.stage.text().contains("СУММЕСЛИМН"));
    desk.send(key(Key::Tab, NONE));
    desk.send(Vec::new());
    assert!(
        desk.stage.text().contains("=СУММЕСЛИ("),
        "{}",
        desk.stage.text()
    );
    desk.send(key(Key::Escape, NONE));
    assert_eq!(desk.value("A1"), Value::Blank);
}

#[test]
fn keyboard_extends_and_jumps() {
    let mut desk = Desk::new(Language::Russian);
    desk.send(key(Key::ArrowRight, Modifiers::SHIFT));
    desk.send(key(Key::ArrowDown, Modifiers::SHIFT));
    assert_eq!(desk.session.selection().range().to_string(), "A1:B2");
    assert_eq!(desk.active(), "A1");
    desk.send(key(Key::ArrowDown, Modifiers::COMMAND));
    assert_eq!(desk.active(), "A1048576");
    desk.send(Vec::new());
    assert!(desk.stage.text().contains("1048576"));
    desk.send(key(Key::Home, Modifiers::COMMAND));
    assert_eq!(desk.active(), "A1");
    desk.send(key(Key::PageDown, NONE));
    assert!(desk.session.selection().active.row > 15);
}

#[test]
fn handle_copies_the_cell_down() {
    let mut desk = Desk::new(Language::Russian);
    desk.type_in("7");
    desk.send(key(Key::Enter, NONE));
    desk.click("A1");
    let (x, y) = desk.center("A1");
    let (x, y) = (x + 31.0, y + 9.0);
    desk.send(press(x, y));
    desk.send(drag(x, y + 20.0));
    desk.send(drag(x, y + 35.0));
    desk.send(release(x, y + 35.0));
    assert_eq!(desk.value("A3"), Value::Number(7.0));
    assert_eq!(desk.session.selection().range().to_string(), "A1:A3");
    desk.session.undo();
    assert_eq!(desk.value("A3"), Value::Blank);
}

#[test]
fn column_edge_changes_the_width() {
    let mut desk = Desk::new(Language::Russian);
    let (x, _) = desk.center("A1");
    let y = desk.stage.find("A").unwrap().center().y;
    desk.send(press(x + 32.0, y));
    desk.send(drag(x + 60.0, y));
    desk.send(drag(x + 72.0, y));
    desk.send(release(x + 72.0, y));
    let sheet = desk.session.selection().sheet;
    let width = desk.session.model().layout(sheet).unwrap().width(0);
    assert!((width - 78.0).abs() < 1.5, "{width}");
}

#[test]
fn double_click_renames_the_sheet() {
    let mut desk = Desk::new(Language::Russian);
    let name = |desk: &Desk| desk.session.model().book.sheets()[0].name.clone();
    let open = |desk: &mut Desk, title: &str| {
        let tab = desk.stage.find(title).expect("вкладка листа").center();
        desk.send([click(tab.x, tab.y), click(tab.x, tab.y)].concat());
        desk.send(Vec::new());
    };
    // Прежнее имя выделено: набор заменяет его целиком.
    open(&mut desk, "Лист1");
    desk.type_in("Март");
    assert_eq!(desk.send(key(Key::Enter, NONE)), None);
    assert_eq!(name(&desk), "Март");
    // Клавиатура вернулась сетке.
    desk.type_in("5");
    desk.send(key(Key::Enter, NONE));
    assert_eq!(desk.value("A1"), Value::Number(5.0));
    // Негодное имя остаётся в поле, Escape возвращает прежнее.
    open(&mut desk, "Март");
    desk.type_in("a/b");
    let error = desk.send(key(Key::Enter, NONE)).expect("причина отказа");
    assert!(error.contains("a/b"), "{error}");
    assert!(desk.stage.find("a/b").is_some());
    desk.send(key(Key::Escape, NONE));
    assert!(desk.stage.find("a/b").is_none());
    assert_eq!(name(&desk), "Март");
    // Уход из поля записывает имя, отмена возвращает.
    let session = &desk.session;
    desk.view.rename_sheet(session);
    desk.send(Vec::new());
    desk.type_in("Апрель");
    desk.click("B2");
    assert_eq!(name(&desk), "Апрель");
    assert!(desk.session.undo());
    assert_eq!(name(&desk), "Март");
}

#[test]
fn context_menu_aims_at_the_header() {
    let mut desk = Desk::new(Language::Russian);
    let secondary = |x: f32, y: f32| -> Vec<Event> {
        let button = |pressed| Event::PointerButton {
            pos: egui::pos2(x, y),
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: NONE,
        };
        vec![
            Event::PointerMoved(egui::pos2(x, y)),
            button(true),
            button(false),
        ]
    };
    let range = |desk: &Desk| desk.session.selection().range();
    let (x, y) = desk.center("C1");
    desk.send(secondary(x, y - 20.0));
    let column = range(&desk);
    assert_eq!((column.start.column, column.columns()), (2, 1));
    assert_eq!(column.rows(), ro_calc::MAX_ROWS);
    let (x, y) = desk.center("A4");
    desk.send(secondary(x - 45.0, y));
    let row = range(&desk);
    assert_eq!((row.start.row, row.rows()), (3, 1));
    assert_eq!(row.columns(), ro_calc::MAX_COLUMNS);
}

#[test]
fn formula_keeps_last_argument_when_enter_arrives_in_same_frame() {
    let mut desk = Desk::new(Language::Russian);
    desk.type_in("=СУММ(1;");
    let mut events = text("2)");
    events.extend(key(Key::Enter, NONE));
    assert_eq!(desk.send(events), None);
    assert_eq!(desk.value("A1"), Value::Number(3.));
    assert_eq!(desk.active(), "A2");
}

#[test]
fn formula_bar_keeps_last_digit_when_tab_arrives_in_same_frame() {
    let mut desk = Desk::new(Language::Russian);
    desk.send(press(500., 17.));
    desk.send(release(500., 17.));
    desk.type_in("=2*");
    let mut events = text("3");
    events.extend(key(Key::Tab, NONE));
    assert_eq!(desk.send(events), None);
    assert_eq!(desk.value("A1"), Value::Number(6.));
    assert_eq!(desk.active(), "B1");
}

#[test]
fn function_picker_and_pointing_keep_the_destination_until_enter() {
    let mut desk = Desk::new(Language::Russian);
    desk.type_in("7");
    desk.send(key(Key::Enter, NONE));
    desk.click("C1");
    desk.send(click(128., 17.));
    desk.send(Vec::new());
    assert!(
        desk.stage.text().contains("Вставить функцию"),
        "{}",
        desk.stage.text()
    );
    desk.type_in("SUM");
    assert!(
        desk.stage.text().contains("Складывает"),
        "{}",
        desk.stage.text()
    );
    desk.send(key(Key::Enter, NONE));
    assert!(
        desk.stage.text().contains("=СУММ("),
        "{}",
        desk.stage.text()
    );
    desk.click("A1");
    desk.send(key(Key::F4, NONE));
    assert!(desk.stage.text().contains("$A$1"), "{}", desk.stage.text());
    assert_eq!(desk.value("C1"), Value::Blank);
    desk.send(key(Key::Enter, NONE));
    assert_eq!(desk.value("C1"), Value::Number(7.));
}

#[test]
fn point_at_a_range_inside_parentheses_without_losing_the_suffix() {
    let mut desk = Desk::new(Language::English);
    desk.type_in("12");
    desk.send(key(Key::Enter, NONE));
    desk.click("D5");
    desk.type_in("=SUM()+3");
    for _ in 0..3 {
        desk.send(key(Key::ArrowLeft, NONE));
    }
    let ((x, y), (_, end)) = (desk.center("A1"), desk.center("A3"));
    desk.send(press(x, y));
    desk.send(drag(x, end));
    desk.send(release(x, end));
    desk.send(key(Key::F4, NONE));
    assert!(
        desk.stage.text().contains("=SUM($A$1:$A$3)+3"),
        "{}",
        desk.stage.text()
    );
    desk.send(key(Key::Enter, NONE));
    assert_eq!(desk.value("D5"), Value::Number(15.));
}

#[test]
fn next_argument_allows_two_mouse_picks_in_the_same_formula() {
    let mut desk = Desk::new(Language::Russian);
    for (cell, value) in [("A1", "8"), ("B1", "9")] {
        desk.click(cell);
        desk.type_in(value);
        desk.send(key(Key::Enter, NONE));
    }
    desk.click("C1");
    desk.type_in("=СУММ(");
    desk.click("A1");
    let at = desk.stage.find("; Следующий").unwrap().center();
    desk.send(press(at.x, at.y));
    desk.send(release(at.x, at.y));
    desk.click("B1");
    desk.send(key(Key::Enter, NONE));
    assert_eq!(
        desk.value("C1"),
        Value::Number(17.),
        "{}",
        desk.stage.text()
    );
}

#[test]
fn filter_the_function_list_before_inserting() {
    let mut desk = Desk::new(Language::Russian);
    for label in ["fx", "Все функции ▾", "Логика", "ЕСЛИ"] {
        let at = desk
            .stage
            .find(label)
            .unwrap_or_else(|| panic!("{label} — {}", desk.stage.text()))
            .center();
        desk.send(press(at.x, at.y));
        desk.send(release(at.x, at.y));
        desk.send(Vec::new());
    }
    assert!(
        desk.stage.text().contains("=ЕСЛИ("),
        "{}",
        desk.stage.text()
    );
}
