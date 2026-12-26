//! Быстрый выбор интервалов на верхней панели Writer.
use egui::{Button, Id, Popup, Response, Ui, vec2};
use ro_i18n::Language;
use ro_session::Revision;
use ro_shell::{Action, actions};
use ro_writer::{LayoutEdit, LineSpacing, ParagraphSpacing, Selection, WriterSession};

use super::Tools;
use crate::request::Request;

const MULTIPLES: [(i32, &str, &str); 6] = [
    (240, "1,0", "1.0"),
    (276, "1,15", "1.15"),
    (360, "1,5", "1.5"),
    (480, "2,0", "2.0"),
    (600, "2,5", "2.5"),
    (720, "3,0", "3.0"),
];

impl Tools<'_> {
    pub(super) fn paragraph_menu(&mut self, ui: &mut Ui) {
        let ro_documents::OpenDocument::Writer(opened) = self.document else {
            return;
        };
        let session = &opened.session;
        let l = self.language;
        let enabled = actions::is_available(self.document, &Action::Layout(LayoutEdit::Before(0)));
        let r = button(ui, l, enabled);
        let id = r.id.with(("paragraph-spacing", session.id()));
        let form_id = id.with("details");
        let mut details = ui.data(|d| d.get_temp::<bool>(form_id)).unwrap_or_default();
        if !enabled || !ui.is_rect_visible(r.rect) {
            Popup::close_id(ui.ctx(), id);
            details = false;
        } else if details {
            // Независимое состояние оставляет форму на экране, пока во вложенном
            // списке выбирают единицы или режим наследования.
            details = !r.clicked();
            Popup::from_response(&r)
                .id(form_id)
                .open_bool(&mut details)
                .layout(egui::Layout::top_down(egui::Align::Min))
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| fields(ui, l, session, self.output));
        } else {
            Popup::menu(&r).id(id).show(|ui| {
                if let Some(state) = spacing(ui, id, session) {
                    details = choices(ui, l, state, self.output);
                }
            });
        }
        ui.data_mut(|d| d.insert_temp(form_id, details));
    }
}

/// Не обходим заново большое выделение при каждом движении мыши в меню.
fn spacing(ui: &Ui, id: Id, session: &WriterSession) -> Option<ParagraphSpacing> {
    type Cached = (Revision, Selection, ParagraphSpacing);
    let revision = session.revision();
    let selection = *session.selection();
    if let Some((rev, range, state)) = ui.data(|d| d.get_temp::<Cached>(id))
        && (rev, range) == (revision, selection)
    {
        return Some(state);
    }
    let state = session.model().paragraph_spacing(&selection).ok()?;
    ui.data_mut(|d| d.insert_temp(id, (revision, selection, state)));
    Some(state)
}

fn button(ui: &mut Ui, l: Language, enabled: bool) -> Response {
    let title = l.pick(
        "Интервалы между строками и абзацами",
        "Line and Paragraph Spacing",
    );
    let r = ui
        .add_enabled(
            enabled,
            Button::new("")
                .min_size(vec2(38., 28.))
                .frame_when_inactive(false),
        )
        .on_hover_text(title);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, title));
    let c = r.rect.center();
    let stroke = ui.style().interact(&r).fg_stroke;
    let paint = ui.painter();
    paint.vline(c.x - 11., c.y - 7. ..=c.y + 7., stroke);
    for y in [-7., 7.] {
        for x in [-3., 3.] {
            paint.line_segment([c + vec2(-11., y), c + vec2(-11. + x, y * 0.55)], stroke);
        }
    }
    for y in [-6., 0., 6.] {
        paint.hline(c.x - 5. ..=c.x + 6., c.y + y, stroke);
    }
    for x in [9., 15.] {
        paint.line_segment([c + vec2(x, -1.), c + vec2(12., 2.)], stroke);
    }
    r
}

/// Возвращает true только при переходе к точной настройке.
fn choices(ui: &mut Ui, l: Language, state: ParagraphSpacing, output: &mut Vec<Request>) -> bool {
    ui.set_width(l.pick(322., 230.));
    ui.spacing_mut().interact_size.y = 23.;
    ui.spacing_mut().item_spacing.y = 1.;
    ui.spacing_mut().button_padding.x = 7.;
    for (n, ru, en) in MULTIPLES {
        let line = LineSpacing::Multiple(n);
        let selected = state.line == Some(line);
        if ui.selectable_label(selected, l.pick(ru, en)).clicked() {
            if !selected {
                output.push(Action::Layout(LayoutEdit::Line(line)).into());
            }
            ui.close();
        }
    }
    let more = l.pick(
        "Другие варианты междустрочных интервалов…",
        "Line Spacing Options…",
    );
    if ui.button(more).clicked() {
        ui.close();
        return true;
    }
    ui.separator();
    let before = if state.before {
        l.pick(
            "Удалить интервал перед абзацем",
            "Remove Space Before Paragraph",
        )
    } else {
        l.pick(
            "Добавить интервал перед абзацем",
            "Add Space Before Paragraph",
        )
    };
    let after = if state.after {
        l.pick(
            "Удалить интервал после абзаца",
            "Remove Space After Paragraph",
        )
    } else {
        l.pick(
            "Добавить интервал после абзаца",
            "Add Space After Paragraph",
        )
    };
    for (name, edit) in [
        (before, state.toggle_before()),
        (after, state.toggle_after()),
    ] {
        if ui.button(name).clicked() {
            output.push(Action::Layout(edit).into());
            ui.close();
        }
    }
    false
}

fn fields(ui: &mut Ui, l: Language, session: &WriterSession, output: &mut Vec<Request>) {
    let doc = session.model();
    let Ok(p) = doc.paragraph(session.selection().head.paragraph) else {
        return;
    };
    ui.set_width(242.);
    ui.strong(l.pick("Отступы и интервалы", "Indents and spacing"));
    ui.separator();
    egui::ScrollArea::vertical()
        .max_height(380.0_f32.min(ui.ctx().content_rect().height() - 90.))
        .show(ui, |ui| {
            crate::inspector::text::paragraph_fields(
                ui,
                l,
                &doc.paragraph_format(p),
                &p.format,
                output,
            );
        });
}
