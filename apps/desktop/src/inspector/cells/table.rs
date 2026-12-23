//! Таблица Excel, в которой стоит активная ячейка.

use egui::{ComboBox, RichText, Sense, Ui, vec2};
use ro_i18n::Language;
use ro_session::{DocumentId, Revision};
use ro_sheets::{
    ColumnTotal, SheetTable, SheetsSession, TableEdit, TablePlace, TableStyle, TotalKind, Workbook,
};
use ro_shell::actions::CellAction;
use ro_view_kit::{Kit, rgb};

use crate::inspector::heading;
use crate::request::Request;

/// Подпись флажка, его состояние и правка.
type Flag = (&'static str, bool, fn(bool) -> TableEdit);

#[derive(Default)]
pub struct Panel {
    key: Option<(DocumentId, Revision, String)>,
    name: String,
    area: String,
}

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    panel: &mut Panel,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let (book, cell) = (session.model(), session.selection().key());
    let Some(own) = book.table_at(cell) else {
        return;
    };
    let key = (session.id(), session.revision(), own.table.name.clone());
    if panel.key.as_ref() != Some(&key) {
        panel.name.clone_from(&own.table.name);
        panel.area = own.table.range.to_string();
        panel.key = Some(key);
    }
    let known = own.table.name.clone();
    let mut run = |edit: TableEdit| {
        let action = CellAction::Table(known.clone(), edit);
        output.push(Request::Commit(action.into()));
    };
    heading(ui, language.pick("Таблица", "Table"));
    let title = language.pick("Имя таблицы", "Table name");
    if field(ui, title, &mut panel.name) && panel.name.trim() != own.table.name {
        run(TableEdit::Rename(panel.name.trim().to_owned()));
    }
    if !own.look.is_linked {
        let title = language.pick("Область таблицы", "Table range");
        let is_done = field(ui, title, &mut panel.area);
        let found = book.parse_range(panel.area.trim(), cell.sheet);
        let found = found.filter(|(sheet, _)| *sheet == cell.sheet);
        match found {
            Some((_, range)) if is_done && range != own.table.range => {
                run(TableEdit::Resize(range));
            }
            Some(_) => {}
            None => {
                let text = language.pick(
                    "Нужен диапазон, например A1:D20.",
                    "Enter a range such as A1:D20.",
                );
                ui.label(RichText::new(text).color(kit.colors.warning));
            }
        }
    }
    let look = &own.look;
    let flags: [Flag; 5] = [
        (
            language.pick("Строка итогов", "Totals row"),
            own.table.has_totals,
            TableEdit::Totals,
        ),
        (
            language.pick("Чередовать строки", "Banded rows"),
            look.banded_rows,
            TableEdit::BandedRows,
        ),
        (
            language.pick("Чередовать столбцы", "Banded columns"),
            look.banded_columns,
            TableEdit::BandedColumns,
        ),
        (
            language.pick("Выделить первый столбец", "Highlight first column"),
            look.first_column,
            TableEdit::FirstColumn,
        ),
        (
            language.pick("Выделить последний столбец", "Highlight last column"),
            look.last_column,
            TableEdit::LastColumn,
        ),
    ];
    for (index, (title, mut is_on, edit)) in flags.into_iter().enumerate() {
        let is_free = index > 0 || !look.is_linked;
        let toggle = ui.add_enabled(is_free, egui::Checkbox::new(&mut is_on, title));
        if toggle.changed() {
            run(edit(is_on));
        }
    }
    if own.table.has_totals
        && let Some(edit) = total(ui, language, book, &own, cell.cell.column)
    {
        run(edit);
    }
    if let Some(edit) = style(ui, language, book, &own) {
        run(edit);
    }
    let button = egui::Button::new(language.pick("Преобразовать в диапазон", "Convert to range"));
    let hint = language.pick(
        "Данные и вид останутся, ссылки на таблицу станут обычными адресами.",
        "Data and look stay, references to the table become ordinary addresses.",
    );
    let button = ui.add_enabled(!look.is_linked, button).on_hover_text(hint);
    if button.clicked() {
        run(TableEdit::ToRange);
    }
}

/// Поле с подписью. Возвращает `true`, когда набор закончен.
fn field(ui: &mut Ui, title: &str, text: &mut String) -> bool {
    let label = ui.label(title);
    let field = ui.add(ro_view_kit::singleline(text).desired_width(f32::INFINITY));
    field.labelled_by(label.id).lost_focus()
}

fn total(
    ui: &mut Ui,
    language: Language,
    book: &Workbook,
    own: &SheetTable,
    column: u32,
) -> Option<TableEdit> {
    let index = column.checked_sub(own.table.range.start.column)? as usize;
    let title = &own.table.columns.get(index)?.name;
    let known = book.column_total(&own.table, index);
    let none = language.pick("Нет", "None");
    let shown = match &known {
        ColumnTotal::Empty => none.to_owned(),
        ColumnTotal::Kind(kind) => kind.title().get(language).to_owned(),
        ColumnTotal::Label(text) => text.clone(),
        ColumnTotal::Custom(_) => language.pick("Своя формула", "Custom formula").to_owned(),
    };
    let label = ui.label(match language {
        Language::Russian => format!("Итог столбца «{title}»"),
        Language::English => format!("Total for “{title}”"),
    });
    let mut output = None;
    let list = ComboBox::from_id_salt("table total")
        .selected_text(shown)
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            let is_empty = known == ColumnTotal::Empty;
            if ui.selectable_label(is_empty, none).clicked() && !is_empty {
                output = Some(None);
            }
            for kind in TotalKind::ALL {
                let is_on = known == ColumnTotal::Kind(kind);
                let title = kind.title().get(language);
                if ui.selectable_label(is_on, title).clicked() && !is_on {
                    output = Some(Some(kind));
                }
            }
        });
    list.response.labelled_by(label.id);
    output.map(|kind| TableEdit::Total { column, kind })
}

fn style(ui: &mut Ui, language: Language, book: &Workbook, own: &SheetTable) -> Option<TableEdit> {
    let current = own.look.style.as_deref();
    let known = current.and_then(TableStyle::parse);
    let none = language.pick("Без стиля", "No style");
    let shown = match (known, current) {
        (Some(style), _) => style.title(language),
        // Собственный стиль книги остаётся, но выбрать его заново нельзя.
        (None, Some(name)) => name.to_owned(),
        (None, None) => none.to_owned(),
    };
    let label = ui.label(language.pick("Стиль", "Style"));
    let mut output = None;
    let list = ComboBox::from_id_salt("table style")
        .selected_text(shown)
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            if ui.selectable_label(current.is_none(), none).clicked() && current.is_some() {
                output = Some(None);
            }
            for style in TableStyle::all() {
                ui.horizontal(|ui| {
                    swatch(ui, book, style);
                    let is_on = known == Some(style);
                    let title = style.title(language);
                    if ui.selectable_label(is_on, title).clicked() && !is_on {
                        output = Some(Some(style.name()));
                    }
                });
            }
        });
    list.response.labelled_by(label.id);
    output.map(TableEdit::Style)
}

/// Заголовок и две строки стиля.
fn swatch(ui: &mut Ui, book: &Workbook, style: TableStyle) {
    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 15.0), Sense::hover());
    let places = [
        TablePlace {
            is_header: true,
            is_top: true,
            ..TablePlace::default()
        },
        TablePlace {
            is_striped: true,
            ..TablePlace::default()
        },
        TablePlace::default(),
    ];
    let paper = book.theme.light;
    let mut row = rect;
    row.set_height(rect.height() / 3.0);
    for place in places {
        let format = style.format(&book.theme, &place);
        let color = format.fill.unwrap_or(paper);
        ui.painter().rect_filled(row, 0.0, rgb(color));
        if let Some(line) = format.borders.iter().flatten().next() {
            let color = rgb(line.color.unwrap_or(book.theme.dark));
            ui.painter().hline(
                row.x_range(),
                row.bottom() - 0.5,
                egui::Stroke::new(1.0, color),
            );
        }
        row = row.translate(vec2(0.0, row.height()));
    }
}
