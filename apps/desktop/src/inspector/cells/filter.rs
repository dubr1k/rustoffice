//! Отбор строк: действующие условия и форма условия для столбца.

use crate::buttons::pill;
use egui::{ComboBox, Label, RichText, Ui};
use ro_calc::{Cell, CellKey, SheetId, column_name};
use ro_i18n::{Language, Localize, tr};
use ro_session::DocumentId;
use ro_sheets::{ColumnFilter, EditError, FilterKind, Join, SheetsSession, Workbook};
use ro_shell::Action;
use ro_shell::actions::CellAction;
use ro_view_kit::Kit;

use super::heading;
use crate::request::Request;

#[derive(Default)]
pub struct Panel {
    /// Команда из меню открывает форму при следующем показе.
    pub wants_form: bool,
    form: Option<Form>,
    error: Option<((DocumentId, SheetId), String)>,
}

struct Form {
    home: (DocumentId, SheetId),
    /// Ячейка, с которой начали: её столбец отбирают.
    cell: Cell,
    kinds: [FilterKind; 2],
    texts: [String; 2],
    /// Вторая граница промежутка.
    limit: String,
    join: Option<Join>,
    wants_focus: bool,
}

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    state: &mut Panel,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let (book, active) = (session.model(), session.selection().active);
    let sheet = session.selection().sheet;
    let home = (session.id(), sheet);
    heading(ui, language.pick("Отбор строк", "Row filter"));
    if state.form.as_ref().is_some_and(|form| form.home != home) {
        state.form = None;
    }
    if state.error.as_ref().is_some_and(|(at, _)| *at != home) {
        state.error = None;
    }
    if std::mem::take(&mut state.wants_form) {
        state.form = Some(Form::new(home, book, active, language));
        state.error = None;
    }
    let filter = book.layout(sheet).and_then(|layout| layout.filter.as_ref());
    if let Some(form) = &mut state.form {
        match form.show(ui, kit) {
            Step::Edit => {}
            Step::Cancel => {
                state.form = None;
                state.error = None;
            }
            Step::Apply => {
                let key = CellKey::new(sheet, form.cell);
                let built = form.build(language, book.book.environment.now);
                let built = built.and_then(|own| {
                    book.filter_column(key, Some(own.clone()))?;
                    Ok(own)
                });
                match built {
                    Ok(own) => {
                        send(output, form.cell, Some(own));
                        state.form = None;
                        state.error = None;
                    }
                    Err(error) => state.error = Some((home, error.localize(language))),
                }
            }
        }
    } else {
        for column in filter.iter().flat_map(|filter| filter.columns.keys()) {
            let name = column_name(*column);
            let text = book.column_filter_text(sheet, *column, language);
            ui.add(Label::new(format!("{name} {}", text.unwrap_or_default())).wrap());
            ui.push_id(("filter", column), |ui| {
                let title = language.pick("Убрать", "Remove");
                if ui.add(pill(title)).clicked() {
                    send(output, Cell::new(active.row, *column), None);
                }
            });
        }
        let name = column_name(active.column);
        let title = tr!(
            language,
            "Условие для столбца {name}",
            "Condition for column {name}"
        );
        if ui.button(title).clicked() {
            state.form = Some(Form::new(home, book, active, language));
            state.error = None;
        }
    }
    if let Some((_, text)) = &state.error {
        let text = RichText::new(text).color(kit.colors.error);
        ui.add(Label::new(text).wrap());
    }
}

fn send(output: &mut Vec<Request>, cell: Cell, own: Option<ColumnFilter>) {
    let own = own.map(Box::new);
    output.push(Action::from(CellAction::Filter { cell, own }).into());
}

enum Step {
    Edit,
    Apply,
    Cancel,
}

impl Form {
    fn new(home: (DocumentId, SheetId), book: &Workbook, cell: Cell, language: Language) -> Self {
        let mut form = Self {
            home,
            cell,
            kinds: [FilterKind::Greater, FilterKind::Less],
            texts: Default::default(),
            limit: String::new(),
            join: None,
            wants_focus: true,
        };
        let filter = book
            .layout(home.1)
            .and_then(|layout| layout.filter.as_ref());
        let own = filter.and_then(|filter| filter.columns.get(&cell.column));
        if let Some(own) = own
            && let Some(rules) = own.rules()
        {
            for (index, (kind, value)) in rules.into_iter().take(2).enumerate() {
                form.kinds[index] = kind;
                form.texts[index] = book.filter_operand_text(home.1, cell.column, &value, language);
            }
            if let ColumnFilter::Tests {
                second: Some((join, _)),
                ..
            } = own
            {
                form.join = Some(*join);
            }
        }
        form
    }

    /// `today` нужен датам без года.
    fn build(&self, language: Language, today: f64) -> Result<ColumnFilter, EditError> {
        let [first, second] = self.kinds;
        let own = first.build(&self.texts[0], &self.limit, language, today)?;
        match self.join.filter(|_| first.is_test()) {
            None => Ok(own),
            Some(join) => {
                let second = second.build(&self.texts[1], "", language, today)?;
                Ok(own.clone().joined(join, second).unwrap_or(own))
            }
        }
    }

    fn show(&mut self, ui: &mut Ui, kit: &Kit) -> Step {
        let language = kit.language;
        let name = column_name(self.cell.column);
        ui.label(RichText::new(tr!(language, "Столбец {name}", "Column {name}")).weak());
        let mut entered = false;
        kinds(ui, "filter kind", &mut self.kinds[0], language, |_| true);
        let inputs = self.kinds[0].inputs();
        if inputs > 0 {
            let field = input(ui, &mut self.texts[0]);
            if std::mem::take(&mut self.wants_focus) {
                field.request_focus();
            }
            entered |= is_entered(ui, &field);
        }
        if inputs > 1 {
            ui.label(language.pick("и", "and"));
            let field = input(ui, &mut self.limit);
            entered |= is_entered(ui, &field);
        }
        if self.kinds[0].is_test() {
            ui.horizontal(|ui| {
                let none = language.pick("без второго", "no second");
                ui.selectable_value(&mut self.join, None, none);
                for join in [Join::And, Join::Or] {
                    ui.selectable_value(&mut self.join, Some(join), join.title().get(language));
                }
            });
            if self.join.is_some() {
                let second = &mut self.kinds[1];
                kinds(
                    ui,
                    "second filter kind",
                    second,
                    language,
                    FilterKind::is_test,
                );
                if second.inputs() > 0 {
                    let field = input(ui, &mut self.texts[1]);
                    entered |= is_entered(ui, &field);
                }
            }
        }
        let mut step = if entered { Step::Apply } else { Step::Edit };
        ui.horizontal(|ui| {
            if ui.button(language.pick("Отобрать", "Filter")).clicked() {
                step = Step::Apply;
            }
            if ui.button(language.pick("Отмена", "Cancel")).clicked() {
                step = Step::Cancel;
            }
        });
        step
    }
}

fn input(ui: &mut Ui, text: &mut String) -> egui::Response {
    ui.add(ro_view_kit::singleline(text).desired_width(f32::INFINITY))
}

fn is_entered(ui: &Ui, field: &egui::Response) -> bool {
    field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))
}

fn kinds(
    ui: &mut Ui,
    id: &str,
    chosen: &mut FilterKind,
    language: Language,
    is_listed: fn(FilterKind) -> bool,
) {
    ComboBox::from_id_salt(id)
        .width(ui.available_width() - 8.0)
        .selected_text(chosen.title().get(language))
        .show_ui(ui, |ui| {
            for kind in FilterKind::ALL.into_iter().filter(|kind| is_listed(*kind)) {
                ui.selectable_value(chosen, kind, kind.title().get(language));
            }
        });
}
