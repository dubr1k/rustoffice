//! Окно статистики не меняет ни документ, ни выделение.
use egui::{Align, Button, Context, Frame, Id, Key, Layout, Modal, Modifiers, RichText, Ui, vec2};
use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_shell::TabId;
use ro_writer::TextStatistics;

use super::{Scope, selected};
use crate::{app::App, views::View};

pub(crate) struct Dialog {
    tab: TabId,
    layout: Option<(Scope, usize, usize)>,
}

impl App {
    pub(crate) fn open_word_count(&mut self) {
        if let Some(tab) = self.window.active()
            && matches!(tab.document, OpenDocument::Writer(_))
        {
            self.word_count = Some(Dialog {
                tab: tab.id(),
                layout: None,
            });
        }
    }

    pub(crate) fn show_word_count(&mut self, ctx: &Context) {
        let Some(dialog) = &mut self.word_count else {
            return;
        };
        let (Some(OpenDocument::Writer(opened)), Some(View::Writer(view))) = (
            self.window
                .active()
                .filter(|t| t.id() == dialog.tab)
                .map(|t| &t.document),
            self.views.get(&dialog.tab),
        ) else {
            self.word_count = None;
            return;
        };
        let l = self.shared.kit.language;
        let notes = &mut self.shared.settings.writer_counts.include_notes;
        let (view, session) = view.statistics_source(&opened.session);
        let scope = Scope::new(session, selected(session), *notes);
        let totals = scope.totals(ctx, session);
        let (pages, lines) = match dialog.layout {
            Some((known, pages, lines)) if scope == known => (pages, lines),
            _ => {
                let (pages, lines) = view.count_layout_with_notes(scope.selection, *notes);
                dialog.layout = Some((scope, pages, lines));
                (pages, lines)
            }
        };
        let frame = Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::symmetric(19, 13));
        let shown = Modal::new(Id::unique("word-count")).frame(frame).show(ctx, |ui| {
            ui.set_width(341.0_f32.min(ctx.content_rect().width() - 60.));
            ui.spacing_mut().item_spacing.y = 4.;
            ui.label(RichText::new(l.pick("Статистика", "Word Count")).strong().size(17.));
            ui.separator();
            ui.add_space(4.);
            ui.label(l.pick("Статистика:", "Statistics:"));
            rows(ui, l, totals, pages, lines);
            ui.add_space(4.);
            ui.checkbox(notes, l.pick("Включая колонтитулы", "Include textboxes, footnotes and endnotes"))
                .on_hover_text(l.pick(
                    "Учитывать текст надписей, обычных и концевых сносок. Повторяющийся текст верхнего и нижнего полей не учитывается.",
                    "Include text boxes, footnotes and endnotes. Repeated headers and footers are excluded.",
                ));
            ui.add_space(6.);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_sized([92., 26.], Button::new(l.pick("Закрыть", "Close"))).clicked()
            }).inner
        });
        let close = ctx.input_mut(|input| {
            input.consume_key(Modifiers::NONE, Key::Escape)
                || input.consume_key(Modifiers::NONE, Key::Enter)
        });
        if close || shown.should_close() || shown.inner {
            self.word_count = None;
            self.wants_focus = true;
        }
    }
}

fn rows(ui: &mut Ui, l: Language, totals: TextStatistics, pages: usize, lines: usize) {
    let stats = [
        (l.pick("Страницы", "Pages"), pages),
        (l.pick("Слов", "Words"), totals.words),
        (
            l.pick("Знаков (без пробелов)", "Characters (no spaces)"),
            totals.characters_no_spaces,
        ),
        (
            l.pick("Знаков (с пробелами)", "Characters (with spaces)"),
            totals.characters,
        ),
        (l.pick("Абзацев", "Paragraphs"), totals.paragraphs),
        (l.pick("Строк", "Lines"), lines),
    ];
    Frame::NONE
        .fill(ui.visuals().extreme_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .inner_margin(8.)
        .show(ui, |ui| {
            ui.set_min_size(vec2(ui.available_width(), 136.));
            let label_width = ui.available_width() - 82.;
            ui.spacing_mut().item_spacing.y = 1.;
            ui.spacing_mut().interact_size.y = 18.;
            for (name, value) in stats {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(label_width, 18.),
                        Layout::right_to_left(Align::Center),
                        |ui| ui.label(name),
                    );
                    ui.label(value.to_string());
                });
            }
        });
}
