//! Размеры в панели Writer. Поля ввода работают в пунктах, модель — в твипах.
use super::super::grid;
use crate::borders::BorderGrid;
use crate::request::Request;
use crate::toolbar::stepper::{CONTROL_WIDTH, FIELD_WIDTH};
use egui::{ComboBox, DragValue, RichText, Ui};
use ro_i18n::Language;
use ro_shell::Action;
use ro_view_kit::{Icon, illustrated};
use ro_writer::{
    Axis, LayoutEdit as E, LineSpacing as L, ParagraphFormat, TabKind, TabLeader, TabStop, Table,
    WriterSession,
};

pub(super) fn send(out: &mut Vec<Request>, edit: E) {
    out.push(Request::Commit(Action::Layout(edit)));
}

pub(super) fn field(
    ui: &mut Ui,
    lang: Language,
    label: &str,
    value: i32,
    minimum: i32,
    unit: i32,
) -> Option<i32> {
    number_field(ui, lang, label, value, minimum, unit, None)
}

struct GapMenu {
    inherited: bool,
    automatic: bool,
    /// true включает «авто», false возвращает наследование.
    selected: Option<bool>,
}

fn number_field(
    ui: &mut Ui,
    lang: Language,
    label: &str,
    value: i32,
    minimum: i32,
    unit: i32,
    mut menu: Option<&mut GapMenu>,
) -> Option<i32> {
    let automatic = menu.as_ref().is_some_and(|m| m.automatic);
    let inherited = menu.as_ref().is_some_and(|m| m.inherited);
    ui.label(RichText::new(label).weak());
    let mut n = f64::from(value) / f64::from(unit);
    let factor = f64::from(unit);
    let suffix = if unit == 20 {
        lang.pick(" пт", " pt")
    } else {
        " ×"
    };
    let mut preset = None;
    let r = ui
        .horizontal(|ui| {
            crate::toolbar::stepper::joined(ui, |ui| {
                let r = ui.add_sized(
                    [FIELD_WIDTH, 28.],
                    DragValue::new(&mut n)
                        .min_size(egui::vec2(FIELD_WIDTH, 28.))
                        .speed(1.0 / factor)
                        .range(f64::from(minimum) / factor..=31680.0 / factor)
                        .update_while_editing(false)
                        .max_decimals(3)
                        .custom_formatter(move |v, _| {
                            if automatic && (v * factor).round() as i32 == value {
                                return lang.pick("Авто", "Auto").to_owned();
                            }
                            let text = format!("{v:.3}");
                            let text = text.trim_end_matches('0').trim_end_matches('.');
                            format!(
                                "{}{suffix}",
                                lang.pick(text.replace('.', ","), text.to_string())
                            )
                        })
                        .custom_parser(|s| {
                            s.split_whitespace().next()?.replace(',', ".").parse().ok()
                        }),
                );
                let r = r.accessible_name(label);
                let choices = format!("{} · {label}", lang.pick("Варианты", "Presets"));
                let arrow = crate::toolbar::typeface::dropdown(ui, &choices);
                egui::Popup::menu(&arrow).show(|ui| {
                    if let Some(menu) = menu.as_mut() {
                        for (choice, title, checked) in [
                            (false, lang.pick("Наследовать", "Inherit"), inherited),
                            (true, lang.pick("Авто", "Auto"), automatic && !inherited),
                        ] {
                            if ui.selectable_label(checked, title).clicked() {
                                if !checked {
                                    menu.selected = Some(choice);
                                }
                                ui.close();
                            }
                        }
                        ui.separator();
                    }
                    let options: &[i32] = if unit == 240 {
                        &[240, 276, 288, 300, 360, 480, 600, 720]
                    } else if minimum < 0 {
                        &[-720, -360, 0, 180, 360, 540, 720, 1080, 1440]
                    } else {
                        &[
                            0, 60, 120, 160, 200, 240, 280, 360, 480, 720, 1080, 1440, 2160, 2880,
                            4320,
                        ]
                    };
                    for &v in options.iter().filter(|&&v| v >= minimum) {
                        let text = crate::toolbar::fraction(f64::from(v) / factor, lang);
                        if ui
                            .selectable_label(
                                !automatic && !inherited && v == value,
                                format!("{text}{suffix}"),
                            )
                            .clicked()
                        {
                            preset = Some(v);
                            ui.close();
                        }
                    }
                });
                let labels = [
                    format!("{} · {label}", lang.pick("Увеличить", "Increase")),
                    format!("{} · {label}", lang.pick("Уменьшить", "Decrease")),
                ];
                if let Some(sign) = crate::toolbar::stepper::buttons(ui, [&labels[0], &labels[1]]) {
                    let step = if unit == 240 { 12 } else { unit };
                    preset =
                        Some(((n * factor).round() as i32 + sign * step).clamp(minimum, 31680));
                }
                r
            })
        })
        .inner;
    ui.end_row();
    if let Some(v) = preset {
        return (v != value || automatic || inherited).then_some(v);
    }
    let next = (n * factor).round() as i32;
    (next != value && (r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged())))
        .then_some(next)
}

/// Кнопки строк и столбцов у курсора.
fn table_lines(ui: &mut Ui, l: Language, session: &WriterSession, out: &mut Vec<Request>) {
    let (doc, s) = (session.model(), session.selection());
    let sides = [
        (
            Axis::Rows,
            (Icon::RowAbove, l.pick("Строка выше", "Row above")),
            (Icon::RowBelow, l.pick("Строка ниже", "Row below")),
            (Icon::DeleteRow, l.pick("Удалить строку", "Delete row")),
        ),
        (
            Axis::Columns,
            (Icon::ColumnLeft, l.pick("Столбец слева", "Column left")),
            (Icon::ColumnRight, l.pick("Столбец справа", "Column right")),
            (
                Icon::DeleteColumn,
                l.pick("Удалить столбец", "Delete column"),
            ),
        ),
    ];
    for (axis, before, after, (remove_icon, remove)) in sides {
        let Some((table, _, count)) = doc.selected_lines(s, axis) else {
            continue;
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding.x = 5.;
            ui.spacing_mut().item_spacing.x = 5.;
            for ((icon, label), is_after) in [(before, false), (after, true)] {
                if ui.add(illustrated(icon, label)).clicked() {
                    send(out, E::InsertLine(axis, is_after));
                }
            }
            let is_spare = count < doc.tables[table].count(axis);
            if ui
                .add_enabled(is_spare, illustrated(remove_icon, remove))
                .clicked()
            {
                send(out, E::RemoveLine(axis));
            }
        });
    }
}

/// Повтор строк заголовка на каждой странице таблицы.
fn heading_rows(ui: &mut Ui, l: Language, table: &Table, count: u32, out: &mut Vec<Request>) {
    let known = table.heading_rows();
    let mut repeats = known > 0;
    let label = l.pick("Повторять строки заголовка", "Repeat header rows");
    if ui.checkbox(&mut repeats, label).changed() {
        send(out, E::HeadingRows(repeats));
    }
    if known == 0 {
        ui.weak(match count {
            1 => l
                .pick("Повторится первая строка", "The first row will repeat")
                .to_owned(),
            _ => format!(
                "{}: {count}",
                l.pick("Повторятся первые строки", "First rows to repeat")
            ),
        });
    } else if known != count
        && ui
            .button(l.pick("Заголовок до этой строки", "Header up to this row"))
            .clicked()
    {
        send(out, E::HeadingRows(true));
    }
}

/// Объединение выделенных ячеек и обратное действие.
fn table_cells(ui: &mut Ui, l: Language, session: &WriterSession, out: &mut Vec<Request>) {
    let (doc, s) = (session.model(), session.selection());
    let choices = [
        (
            E::MergeCells,
            Icon::Merge,
            l.pick("Объединить ячейки", "Merge cells"),
            doc.can_merge_cells(s),
        ),
        (
            E::SplitCell,
            Icon::SplitCell,
            l.pick("Разделить ячейку", "Split cell"),
            doc.can_split_cell(s),
        ),
    ];
    ui.horizontal_wrapped(|ui| {
        for (edit, icon, label, is_on) in choices {
            if ui.add_enabled(is_on, illustrated(icon, label)).clicked() {
                send(out, edit);
            }
        }
    });
}

pub(super) fn sizes(ui: &mut Ui, l: Language, session: &WriterSession, out: &mut Vec<Request>) {
    let (doc, s) = (session.model(), session.selection());
    let (width, lines) = (doc.column_width(s), doc.selected_lines(s, Axis::Rows));
    let is_removable = doc.removable_table(s).is_some();
    let heading = doc.heading_spot(s);
    if width.is_some() || heading.is_some() || is_removable {
        super::heading(ui, l.pick("Таблица", "Table"));
    }
    if let Some((number, ..)) = lines {
        ui.label(l.pick("Выравнивание в ячейках", "Cell alignment"));
        super::alignment::show(ui, l, session, out);
        ui.add_space(6.);
        table_lines(ui, l, session, out);
        table_cells(ui, l, session, out);
        let table = &doc.tables[number];
        if table.can_set_borders() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().button_padding.x = 5.;
                for (visible, grid, label) in [
                    (true, BorderGrid::All, l.pick("Все границы", "All borders")),
                    (false, BorderGrid::Clear, l.pick("Нет границ", "No borders")),
                ] {
                    let active = table.borders.visible() == Some(visible);
                    if grid.selectable(ui, label, active).clicked() && !active {
                        send(out, E::TableBorders(visible));
                    }
                }
            });
            super::borders::show(ui, l, table, out);
        } else {
            ui.weak(l.pick("Особые границы защищены", "Custom borders are protected"));
        }
    }
    if let Some((table, count)) = heading {
        heading_rows(ui, l, &doc.tables[table], count, out);
    }
    if is_removable
        && ui
            .add(illustrated(
                Icon::DeleteTable,
                l.pick("Удалить таблицу", "Delete table"),
            ))
            .clicked()
    {
        send(out, E::RemoveTable);
    }
    if let Some(width) = width {
        grid(ui, "table-width", |ui| {
            if let Some(n) = field(
                ui,
                l,
                l.pick("Ширина столбца", "Column width"),
                width as i32,
                200,
                20,
            ) {
                send(out, E::ColumnWidth(n));
            }
        });
        ui.weak(l.pick(
            "Ширина таблицы сохранится за счёт соседнего столбца.",
            "The adjacent column adjusts to keep the table width.",
        ));
    }
    super::picture::show(ui, l, session, out);
}

/// Интервалы, отступы и позиции табуляции абзаца.
pub(super) fn paragraph(
    ui: &mut Ui,
    l: Language,
    f: &ParagraphFormat,
    own: &ParagraphFormat,
    out: &mut Vec<Request>,
) {
    spacing(ui, l, f, own, &mut |edit| send(out, edit));
    tabs(ui, l, f, out);
}

fn tabs(ui: &mut Ui, l: Language, f: &ParagraphFormat, out: &mut Vec<Request>) {
    let label = l.pick("Табуляция", "Tab stop");
    let stops: Vec<TabStop> = f.stops().collect();
    for &stop in &stops {
        if let Some(n) = field(ui, l, label, stop.at, 0, 20) {
            send(out, E::MoveTab(stop.at, n));
        }
        let mut next = stop;
        ComboBox::from_id_salt(("tab-kind", stop.at))
            .selected_text(stop.kind.title().get(l))
            .width(100.0)
            .show_ui(ui, |ui| {
                for kind in TabKind::CHOICES {
                    ui.selectable_value(&mut next.kind, kind, kind.title().get(l));
                }
            })
            .response
            .accessible_name(l.pick("Выравнивание табуляции", "Tab stop alignment"));
        ComboBox::from_id_salt(("tab-leader", stop.at))
            .selected_text(stop.leader.title().get(l))
            .width(100.0)
            .show_ui(ui, |ui| {
                for leader in TabLeader::ALL {
                    ui.selectable_value(&mut next.leader, leader, leader.title().get(l));
                }
            })
            .response
            .accessible_name(l.pick("Заполнитель табуляции", "Tab leader"));
        ui.end_row();
        if next != stop {
            send(out, E::SetTab(next));
        }
    }
    if stops.len() < ParagraphFormat::MAX_TABS {
        let add = if stops.is_empty() {
            label
        } else {
            l.pick("Добавить позицию", "Add tab stop")
        };
        if let Some(n) = field(ui, l, add, 0, 0, 20)
            && n > 0
        {
            send(out, E::MoveTab(0, n));
        }
    }
}

/// Интервалы и отступы абзаца или стиля.
pub(super) fn spacing(
    ui: &mut Ui,
    l: Language,
    f: &ParagraphFormat,
    own: &ParagraphFormat,
    out: &mut dyn FnMut(E),
) {
    for before in [true, false] {
        let (label, direct, flag, value, auto) = if before {
            (
                l.pick("Интервал до", "Space before"),
                own.space_before,
                own.auto_before,
                f.space_before,
                f.auto_before,
            )
        } else {
            (
                l.pick("Интервал после", "Space after"),
                own.space_after,
                own.auto_after,
                f.space_after,
                f.auto_after,
            )
        };
        let mut mode = GapMenu {
            inherited: direct.is_none() && flag.is_none(),
            automatic: auto == Some(true),
            selected: None,
        };
        let n = number_field(ui, l, label, value.unwrap_or(0), 0, 20, Some(&mut mode));
        match (before, mode.selected, n) {
            (true, Some(true), _) => out(E::AutoBefore),
            (false, Some(true), _) => out(E::AutoAfter),
            (true, Some(false), _) => out(E::InheritBefore),
            (false, Some(false), _) => out(E::InheritAfter),
            (true, None, Some(n)) => out(E::Before(n)),
            (false, None, Some(n)) => out(E::After(n)),
            _ => {}
        }
    }
    type Field = (&'static str, Option<i32>, i32, fn(i32) -> E);
    let fields: [Field; 3] = [
        (
            l.pick("Отступ слева", "Left indent"),
            f.indent_start,
            -31680,
            E::Left,
        ),
        (
            l.pick("Отступ справа", "Right indent"),
            f.indent_end,
            -31680,
            E::Right,
        ),
        (
            l.pick("Первая строка", "First line"),
            f.indent_first,
            -31680,
            E::First,
        ),
    ];
    for (name, value, min, make) in fields {
        if let Some(n) = field(ui, l, name, value.unwrap_or(0), min, 20) {
            out(make(n));
        }
    }
    let labels = [
        l.pick("Множитель", "Multiple"),
        l.pick("Точно", "Exactly"),
        l.pick("Минимум", "At least"),
    ];
    let (mode, value) = match f.line.unwrap_or(L::Multiple(240)) {
        L::Multiple(n) => (0, n),
        L::Exact(n) => (1, n),
        L::AtLeast(n) => (2, n),
    };
    ui.label(l.pick("Межстрочный", "Line spacing"));
    let mut selected = mode;
    ComboBox::from_id_salt("spacing")
        .width(CONTROL_WIDTH)
        .selected_text(labels[mode])
        .show_ui(ui, |ui| {
            for (i, name) in labels.iter().enumerate() {
                ui.selectable_value(&mut selected, i, *name);
            }
        })
        .response
        .accessible_name(l.pick("Межстрочный интервал", "Line spacing"));
    ui.end_row();
    let amount = field(
        ui,
        l,
        l.pick("Значение", "Value"),
        value,
        1,
        if mode == 0 { 240 } else { 20 },
    );
    if selected != mode || amount.is_some() {
        let n = amount.unwrap_or(if (selected == 0) == (mode == 0) {
            value
        } else {
            240
        });
        out(E::Line(
            [L::Multiple(n), L::Exact(n), L::AtLeast(n)][selected],
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_stage::{Stage, click, key, text};

    #[test]
    fn paragraph_value_accepts_keyboard_and_presets() {
        let mut stage = Stage::new(480., 480.);
        let mut value = 240;
        let mut send = |stage: &mut Stage, events| {
            for events in [events, vec![], vec![]] {
                stage.frame(events, |ui| {
                    grid(ui, "test-spacing", |ui| {
                        if let Some(next) = field(ui, Language::Russian, "Значение", value, 1, 240)
                        {
                            value = next;
                        }
                    });
                });
            }
            value
        };
        send(&mut stage, vec![]);
        let at = stage.find("1 ×").unwrap().center();
        send(&mut stage, click(at.x, at.y));
        send(&mut stage, text("1,35"));
        assert_eq!(
            send(&mut stage, key(egui::Key::Enter, egui::Modifiers::NONE)),
            324
        );
        let arrow = stage.find("▾").unwrap().center();
        send(&mut stage, click(arrow.x, arrow.y));
        let at = stage.find("1,5 ×").unwrap().center();
        assert_eq!(send(&mut stage, click(at.x, at.y)), 360);
    }
}
