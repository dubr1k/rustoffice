//! Полное описание одного выпуска и отдельный краткий список версий.
use egui::{Align, Frame, Layout, RichText, Ui};
use ro_view_kit::Kit;

use super::{Updates, release::REPO};

pub(crate) enum Page {
    Latest,
    History,
}

impl Updates {
    pub(super) fn changelog(&mut self, ui: &mut Ui, kit: &mut Kit, page: &mut Page) {
        let l = kit.language;
        let journal = self.notes.journal(l);
        let colors = kit.colors;
        let latest = l.pick("Что нового", "What’s new");
        let history = l.pick("История выпусков", "Release history");
        ui.add_space(6.);
        ui.horizontal(|ui| {
            let (title, action) = match page {
                Page::Latest => (latest, history),
                Page::History => (history, latest),
            };
            ui.label(RichText::new(title).size(17.).strong());
            if matches!(page, Page::Latest) {
                Frame::NONE
                    .fill(colors.accent.gamma_multiply(0.12))
                    .corner_radius(6.)
                    .inner_margin(egui::Margin::symmetric(7, 3))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(&journal.version)
                                .color(colors.accent)
                                .strong(),
                        );
                    });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(action).clicked() {
                    *page = match page {
                        Page::Latest => Page::History,
                        Page::History => Page::Latest,
                    };
                }
            });
        });
        Frame::NONE
            .fill(colors.surface)
            .stroke((1., colors.border))
            .corner_radius(10.)
            .inner_margin(16.)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                match page {
                    Page::Latest if journal.blocks.is_empty() => {
                        ui.weak(l.pick("Нет описания выпуска.", "No release notes available."));
                    }
                    Page::Latest => {
                        if let Some(url) = ro_markdown_view::read_only(ui, kit, &journal.blocks)
                            && url.starts_with("https://github.com/dubr1k/rustoffice/")
                        {
                            let _ = ro_host::open_link(&url);
                        }
                    }
                    Page::History => {
                        for (index, (version, summary)) in journal.history.iter().enumerate() {
                            if index > 0 {
                                ui.separator();
                            }
                            ui.horizontal_top(|ui| {
                                let link = ui
                                    .link(RichText::new(version).color(colors.accent))
                                    .on_hover_text(l.pick(
                                        "Открыть выпуск на GitHub",
                                        "Open release on GitHub",
                                    ));
                                if link.clicked() {
                                    let _ = ro_host::open_link(&format!("{REPO}/tag/v{version}"));
                                }
                                ui.add_space((48. - link.rect.width()).max(0.));
                                ui.add(egui::Label::new(summary).wrap());
                            });
                        }
                    }
                }
            });
    }
}
