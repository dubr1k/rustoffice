//! Закреплённые у левого края счётчики Writer.
use egui::{Button, Ui};
use ro_i18n::{Language, tr};
use ro_shell::{Command, Panel};
use ro_writer::WriterSession;
use ro_writer_view::WriterView;

use super::{Counters, Scope};
use crate::request::Request;

impl Counters {
    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        l: Language,
        session: &WriterSession,
        view: &WriterView,
        available: f32,
        output: &mut Vec<Request>,
    ) {
        let (view, session) = view.statistics_source(session);
        let total = Scope::new(session, None, self.include_notes).totals(ui.ctx(), session);
        let part = self.selection(ui.ctx(), session);
        let (words, chars) = (total.words, total.characters);
        let pages = view.pages().max(1);
        let page = view.current_page(session).min(pages);
        let short = available < 490.;
        let mut items = Vec::with_capacity(3);
        if self.page {
            let full = tr!(l, "Страница {page} из {pages}", "Page {page} of {pages}");
            let label = if short {
                format!("{page}/{pages}")
            } else {
                full.clone()
            };
            let tip = l.pick("Открыть область навигации", "Show navigation pane");
            items.push((
                label,
                format!("{full} · {tip}"),
                Command::Toggle(Panel::Outline),
            ));
        }
        if self.words {
            let name = match part {
                Some(t) => {
                    let n = t.words;
                    if short {
                        tr!(l, "{n}/{words} сл.", "{n}/{words} w.")
                    } else {
                        tr!(l, "Слово {n} из {words}", "{n} of {words} words")
                    }
                }
                None if short => tr!(l, "{words} сл.", "{words} w."),
                None if l == Language::English => ro_shell::word_count(words, l),
                None => format!("Число слов: {words}"),
            };
            let tip = if part.is_some() {
                l.pick(
                    "Число слов в выделенном фрагменте или документе",
                    "Selection and document word count",
                )
            } else {
                l.pick("Число слов в документе", "Document word count")
            };
            items.push((name, hint(l, tip), Command::WordCount));
        }
        if self.characters {
            let name = match part {
                Some(t) => {
                    let n = t.characters;
                    if short {
                        tr!(l, "{n}/{chars} зн.", "{n}/{chars} ch.")
                    } else {
                        tr!(l, "{n} из {chars} зн.", "{n} of {chars} characters")
                    }
                }
                None if short => tr!(l, "{chars} зн.", "{chars} ch."),
                None if chars == 1 => l.pick("1 зн.", "1 character").to_owned(),
                None => tr!(l, "{chars} зн.", "{chars} characters"),
            };
            let tip = l.pick(
                "Число знаков (с пробелами)",
                "Character count (with spaces)",
            );
            items.push((name, hint(l, tip), Command::WordCount));
        }
        if items.is_empty() {
            let name = l.pick("Статистика", "Word Count");
            items.push((name.to_owned(), hint(l, name), Command::WordCount));
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = if short { 2. } else { 5. };
            ui.spacing_mut().button_padding.x = if short { 2. } else { 5. };
            for (index, (label, tip, command)) in items.into_iter().enumerate() {
                if index > 0 {
                    ui.separator();
                }
                let button = ui.add(Button::new(label).frame(false)).on_hover_text(tip);
                if button.clicked() {
                    output.push(command.into());
                }
                button.context_menu(|ui| self.menu(ui, l));
            }
        });
    }

    fn menu(&mut self, ui: &mut Ui, l: Language) {
        ui.strong(l.pick("Настройка строки состояния", "Customize Status Bar"));
        ui.separator();
        ro_view_kit::menu_checkbox(ui, &mut self.page, l.pick("Номер страницы", "Page Number"));
        ro_view_kit::menu_checkbox(ui, &mut self.words, l.pick("Число слов", "Word Count"));
        ro_view_kit::menu_checkbox(
            ui,
            &mut self.characters,
            l.pick(
                "Число знаков (с пробелами)",
                "Character Count (with spaces)",
            ),
        );
    }
}

fn hint(l: Language, name: &str) -> String {
    tr!(
        l,
        "{name}. Щёлкните, чтобы открыть окно «Статистика».",
        "{name}. Click to open the Word Count dialog."
    )
}
