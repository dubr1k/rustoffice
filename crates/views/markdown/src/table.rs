//! Ячейку выбирают в нарисованной таблице. Черновик живёт до явного
//! применения, при смене ревизии устаревшие координаты не записываются.
use crate::preview::Parsed;
use egui::{Key, Modal, Rect, Sense, Stroke, Ui};
use ro_i18n::{Localize, Phrase, tr};
use ro_markdown::{CellAlignment, EditError, GfmEdit, GfmTable, MarkdownSession};
use ro_session::{DocumentId, Revision};
use ro_view_kit::{Icon, Kit, illustrated};

#[derive(Clone, Copy)]
pub(crate) struct Cell {
    pub start: usize,
    pub row: usize,
    pub column: usize,
}
impl Cell {
    pub fn interact(self, ui: &mut Ui, area: Rect, kit: &Kit) -> bool {
        let Self { start, row, column } = self;
        let id = ui.scope_id().with(("GFM", start, row, column));
        let button = ui.interact(area, id, Sense::click());
        let title = tr!(
            kit.language,
            "Ячейка {row}, столбец {column}",
            "Cell in row {row}, column {column}"
        );
        button
            .widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, &title));
        if button.has_focus() || button.hovered() {
            ui.painter().rect_stroke(
                area,
                1.,
                Stroke::new(1.5, kit.colors.focus),
                egui::StrokeKind::Inside,
            );
        }
        button
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    }

    fn table<'a>(
        self,
        session: &'a MarkdownSession,
        parsed: &Parsed,
    ) -> Result<GfmTable<'a>, EditError> {
        let text = session.model().text();
        if parsed.text != text {
            return Err(stale());
        }
        let block = parsed
            .blocks
            .iter()
            .find(|block| block.range.start == self.start)
            .ok_or_else(stale)?;
        GfmTable::from_block(text, block)
    }
}

fn stale() -> EditError {
    EditError::InvalidText(Phrase::new(
        "Дождитесь обновления и выберите таблицу верхнего уровня ещё раз.",
        "Wait for the preview and reselect a top-level table.",
    ))
}

pub(crate) struct Dialog {
    cell: Cell,
    stamp: (DocumentId, Revision),
    original: String,
    text: String,
    focus: bool,
    problem: Option<String>,
}

impl Dialog {
    pub fn open(session: &MarkdownSession, parsed: &Parsed, cell: Cell) -> Result<Self, EditError> {
        let text = cell
            .table(session, parsed)?
            .cell(cell.row, cell.column)?
            .to_owned();
        Ok(Self {
            stamp: (session.id(), session.revision()),
            cell,
            text: text.clone(),
            original: text,
            focus: true,
            problem: None,
        })
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &mut MarkdownSession,
        parsed: &Parsed,
    ) -> bool {
        let l = kit.language;
        let mut action = None;
        let mut close = false;
        let Cell { row, column, .. } = self.cell;
        let modal = Modal::new(ui.scope_id().with("GFM edit"));
        let shown = modal.show(ui.ctx(), |ui| {
            ui.set_width(416.0_f32.min((ui.ctx().content_rect().width() - 60.).max(100.)));
            ui.strong(tr!(
                l,
                "Строка {row}, столбец {column}",
                "Row {row}, column {column}"
            ));
            let edit = ui.add(ro_view_kit::singleline(&mut self.text));
            if self.focus {
                edit.request_focus();
                self.focus = false;
            }
            let enter = edit.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            ui.add_enabled_ui(self.original == self.text, |ui| {
                ui.label(l.pick("Выравнивание столбца", "Column alignment"));
                ui.horizontal_wrapped(|ui| {
                    if ui.button(l.pick("Авто", "Auto")).clicked() {
                        action = Some(GfmEdit::Align {
                            column,
                            alignment: CellAlignment::None,
                        });
                    }
                    for (icon, title, alignment) in [
                        (
                            Icon::AlignStart,
                            l.pick("Слева", "Left"),
                            CellAlignment::Left,
                        ),
                        (
                            Icon::AlignCenter,
                            l.pick("По центру", "Center"),
                            CellAlignment::Center,
                        ),
                        (
                            Icon::AlignEnd,
                            l.pick("Справа", "Right"),
                            CellAlignment::Right,
                        ),
                    ] {
                        if ui.add(illustrated(icon, title)).clicked() {
                            action = Some(GfmEdit::Align { column, alignment });
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(l.pick("Строка", "Row"));
                    if row > 1
                        && ui
                            .add(illustrated(Icon::RowAbove, l.pick("+ выше", "+ above")))
                            .clicked()
                    {
                        action = Some(GfmEdit::InsertRow { row, before: true });
                    }
                    if ui
                        .add(illustrated(Icon::RowBelow, l.pick("+ ниже", "+ below")))
                        .clicked()
                    {
                        action = Some(GfmEdit::InsertRow { row, before: false });
                    }
                    if row > 1
                        && ui
                            .add(illustrated(
                                Icon::DeleteRow,
                                l.pick("Удалить строку", "Delete row"),
                            ))
                            .clicked()
                    {
                        action = Some(GfmEdit::DeleteRow { row });
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(l.pick("Столбец", "Column"));
                    if ui
                        .add(illustrated(Icon::ColumnLeft, l.pick("+ слева", "+ left")))
                        .clicked()
                    {
                        action = Some(GfmEdit::InsertColumn {
                            column,
                            before: true,
                        });
                    }
                    if ui
                        .add(illustrated(
                            Icon::ColumnRight,
                            l.pick("+ справа", "+ right"),
                        ))
                        .clicked()
                    {
                        action = Some(GfmEdit::InsertColumn {
                            column,
                            before: false,
                        });
                    }
                    if ui
                        .add(illustrated(
                            Icon::DeleteColumn,
                            l.pick("Удалить столбец", "Delete column"),
                        ))
                        .clicked()
                    {
                        action = Some(GfmEdit::DeleteColumn { column });
                    }
                });
            });
            if let Some(error) = &self.problem {
                ui.colored_label(kit.colors.warning, error);
            }
            ui.horizontal(|ui| {
                if ui.button(l.pick("Применить", "Apply")).clicked() || enter {
                    if self.original == self.text {
                        close = true;
                    } else {
                        action = Some(GfmEdit::Cell {
                            row,
                            column,
                            text: self.text.clone(),
                        });
                    }
                }
                close |= ui.button(l.pick("Отмена", "Cancel")).clicked();
            });
        });
        if let Some(action) = action {
            let result = if self.stamp == (session.id(), session.revision()) {
                self.cell
                    .table(session, parsed)
                    .and_then(|table| table.edit(action))
                    .and_then(|tx| session.commit(tx))
            } else {
                Err(stale())
            };
            match result {
                Ok(()) => return true,
                Err(error) => self.problem = Some(error.localize(l)),
            }
            return false;
        }
        close || shown.should_close()
    }
}
