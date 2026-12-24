//! Вид окна версий.

use egui::{
    Align, Button, Context, Id, Key, Label, Layout, Modal, Modifiers, RichText, ScrollArea, Ui,
    vec2,
};
use ro_i18n::{Language, tr};
use ro_view_kit::Kit;

use super::{Choice, Confirmation, History, Wish, journal, time};

const WIDTH: f32 = 860.0;
const LIST: f32 = 250.0;
const HEIGHT: f32 = 440.0;
/// Отличий больше этого никто не прочитает, остальные показывает счётчик.
const MAX_SHOWN: usize = 300;

impl History {
    /// `None` — окно остаётся открытым и ничего не просит.
    pub(super) fn show(&mut self, ctx: &Context, kit: &Kit, is_recording: bool) -> Option<Wish> {
        let language = kit.language;
        let mut wish = None;
        if self.naming {
            return self.name_dialog(ctx, language);
        }
        if let Some(action) = self.confirm {
            return self.confirmation(ctx, language, action);
        }
        let screen = ctx.content_rect();
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(18.0);
        let modal = Modal::new(Id::unique("versions")).frame(frame);
        let shown = modal.show(ctx, |ui| {
            let width = WIDTH.min(screen.width() - 60.0);
            let height = HEIGHT.min(screen.height() - 230.0).max(120.0);
            ui.set_width(width);
            let title = &self.title;
            let title = tr!(language, "Версии «{title}»", "Versions of “{title}”");
            ui.add(Label::new(RichText::new(title).size(17.0).strong()).truncate());
            ui.add_space(8.0);
            let list = LIST.min(width * 0.4);
            // Черта занимает всю высоту строки, поэтому высота задана заранее.
            let row = Layout::left_to_right(Align::TOP);
            ui.allocate_ui_with_layout(vec2(width, height), row, |ui| {
                ui.allocate_ui(vec2(list, height), |ui| {
                    ui.set_width(list);
                    ui.vertical(|ui| self.list(ui, language, height, &mut wish));
                });
                ui.separator();
                ui.allocate_ui(vec2(ui.available_width(), height), |ui| {
                    ui.vertical(|ui| self.comparison(ui, kit, height, &mut wish));
                });
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| self.keeping(ui, language, is_recording, &mut wish));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| self.buttons(ui, language, &mut wish));
        });
        let escape = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        if wish.is_none() && (escape || shown.should_close()) {
            wish = Some(Wish::Close);
        }
        wish
    }

    fn list(&mut self, ui: &mut Ui, language: Language, height: f32, wish: &mut Option<Wish>) {
        let other = language.pick("Сравнить с файлом…", "Compare with a file…");
        if ui.button(other).clicked() {
            *wish = Some(Wish::PickFile);
        }
        ui.add_space(4.0);
        let Some(versions) = &self.versions else {
            ui.spinner();
            return;
        };
        let area = ScrollArea::vertical().id_salt("versions-list");
        let area = area.max_height(height - 32.0).auto_shrink([false, false]);
        area.show(ui, |ui| {
            let files = self.files.iter().map(|path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                (Choice::File(path.clone()), name.into_owned())
            });
            let saved = versions.iter().map(|version| {
                let time = time(version);
                let mut text = match &version.name {
                    Some(name) if !name.is_empty() => format!("{name}\n{time}"),
                    _ => time,
                };
                if self.saved.as_ref() == Some(&version.revision) {
                    let current = language.pick("Текущая версия", "Current version");
                    text = format!("{current} · {text}");
                }
                (Choice::Version(version.clone()), text)
            });
            let journal = language.pick("Правки с открытия", "Edits since opening");
            let journal = std::iter::once((Choice::Journal, journal.to_owned()));
            for (choice, text) in journal.chain(files).chain(saved) {
                let is_on = self.chosen.as_ref() == Some(&choice);
                let button = Button::selectable(is_on, text).wrap();
                let button = button.min_size(vec2(ui.available_width(), 0.0));
                if ui.add(button).clicked() && !is_on {
                    self.chosen = Some(choice);
                    *wish = Some(Wish::Compare);
                }
            }
            if versions.is_empty() {
                ui.label(match self.path {
                    Some(_) => language.pick(
                        "Версий пока нет. Они появляются при сохранении.",
                        "No versions yet. They appear when you save.",
                    ),
                    None => language.pick(
                        "Сначала сохраните документ: версии относятся к файлу.",
                        "Save the document first: versions belong to a file.",
                    ),
                });
            }
        });
    }

    fn comparison(&mut self, ui: &mut Ui, kit: &Kit, height: f32, wish: &mut Option<Wish>) {
        let language = kit.language;
        let Some(chosen) = &self.chosen else {
            return;
        };
        if let Choice::Version(version) = chosen {
            ui.horizontal_wrapped(|ui| {
                let current = language.pick("С открытым документом", "With the open document");
                let previous = language.pick("С предыдущей версией", "With the previous version");
                let mut is_changed = false;
                for (is_step, name) in [(false, current), (true, previous)] {
                    let available =
                        !is_step || self.versions.as_ref().and_then(|v| v.last()) != Some(version);
                    let picked = ui
                        .add_enabled_ui(available, |ui| {
                            ui.selectable_value(&mut self.is_step, is_step, name)
                        })
                        .inner;
                    is_changed |= picked.changed();
                }
                if is_changed {
                    *wish = Some(Wish::Compare);
                }
            });
            ui.add_space(4.0);
        }
        if *chosen == Choice::Journal {
            return journal::show(ui, kit, (&self.events, &self.names), height);
        }
        let headings = match (chosen, self.is_step) {
            (Choice::Version(_), true) => [
                language.pick("Раньше", "Before"),
                language.pick("В этой версии", "In this version"),
            ],
            (Choice::Version(_), false) => [
                language.pick("В этой версии", "In this version"),
                language.pick("Сейчас", "Now"),
            ],
            (Choice::File(_) | Choice::Journal, _) => [
                language.pick("В файле", "In the file"),
                language.pick("В документе", "In the document"),
            ],
        };
        let found = match &self.found {
            None => {
                ui.spinner();
                return;
            }
            Some(Err(reason)) => {
                let reason = crate::dialogs::sentence(reason);
                ui.colored_label(kit.colors.error, reason);
                return;
            }
            Some(Ok(found)) => found,
        };
        if found.is_empty() {
            ui.label(language.pick(
                "Текст и формулы одинаковы. Оформление не сравнивается.",
                "The text and formulas are the same. Formatting is not compared.",
            ));
            return;
        }
        let area = ScrollArea::vertical().id_salt(("differences", self.number));
        let area = area.max_height(height - 32.0).auto_shrink([false, false]);
        area.show(ui, |ui| {
            let count = found.len();
            ui.strong(tr!(
                language,
                "Изменений в тексте и формулах — {count}",
                "Text and formula changes — {count}"
            ));
            for one in found.iter().take(MAX_SHOWN) {
                ui.weak(&one.at);
                let text = |text: &Option<String>| text.clone().unwrap_or_default();
                let (before, after) = (text(&one.before), text(&one.after));
                crate::difference::show(ui, kit, headings, &before, &after);
                ui.separator();
            }
            let rest = found.len().saturating_sub(MAX_SHOWN);
            if rest > 0 {
                ui.weak(tr!(language, "И ещё {rest}", "And {rest} more"));
            }
        });
    }

    /// Сохранение версии с названием и ведение истории.
    fn keeping(
        &mut self,
        ui: &mut Ui,
        language: Language,
        is_recording: bool,
        wish: &mut Option<Wish>,
    ) {
        let mut is_on = is_recording;
        let title = language.pick("Автоматически при сохранении", "Keep versions on save");
        if ui
            .checkbox(&mut is_on, title)
            .on_hover_text(language.pick(
                "Настройка для всех документов на этом компьютере.",
                "Applies to all documents on this computer.",
            ))
            .changed()
        {
            *wish = Some(Wish::Record(is_on));
        }
        if self.path.is_none() {
            return;
        }
        let hint = language.pick("Например, «До правок»", "e.g. Before edits");
        let field = ro_view_kit::singleline(&mut self.name).desired_width(180.0);
        ui.add(field.hint_text(hint))
            .accessible_name(language.pick("Название версии", "Version name"));
        let button = Button::new(language.pick("Сохранить версию", "Save version"));
        let is_named = !self.name.trim().is_empty();
        if ui.add_enabled(is_named, button).clicked() {
            *wish = Some(Wish::Keep);
        }
    }

    fn buttons(&mut self, ui: &mut Ui, language: Language, wish: &mut Option<Wish>) {
        let is_version = matches!(self.chosen, Some(Choice::Version(_)));
        let copy = Button::new(language.pick("Открыть копию", "Open a copy"));
        if ui.add_enabled(is_version, copy).clicked() {
            *wish = Some(Wish::OpenCopy);
        }
        let restore = Button::new(language.pick("Восстановить…", "Restore…"));
        if ui
            .add_enabled(is_version && !self.is_read_only, restore)
            .clicked()
        {
            self.confirm = Some(Confirmation::Restore);
        }
        ui.menu_button(language.pick("Удалить", "Delete"), |ui| {
            for (enabled, action, label) in [
                (
                    is_version,
                    Confirmation::Remove,
                    language.pick("Эту версию…", "This version…"),
                ),
                (
                    self.path.is_some(),
                    Confirmation::Forget,
                    language.pick("Историю документа…", "Document history…"),
                ),
                (
                    true,
                    Confirmation::ForgetAll,
                    language.pick("Историю всех документов…", "All document histories…"),
                ),
            ] {
                if ui.add_enabled(enabled, Button::new(label)).clicked() {
                    self.confirm = Some(action);
                    ui.close();
                }
            }
        });
        if ui.button(language.pick("Закрыть", "Close")).clicked() {
            *wish = Some(Wish::Close);
        }
    }

    fn confirmation(&mut self, ctx: &Context, l: Language, action: Confirmation) -> Option<Wish> {
        let (question, accept, wish) = match action {
            Confirmation::Restore => (
                l.pick("Восстановить версию?", "Restore this version?"),
                l.pick("Восстановить", "Restore"),
                Wish::Return,
            ),
            Confirmation::Remove => (
                l.pick("Удалить эту версию?", "Delete this version?"),
                l.pick("Удалить версию", "Delete version"),
                Wish::Remove,
            ),
            Confirmation::Forget => (
                l.pick(
                    "Удалить историю документа?",
                    "Delete this document’s history?",
                ),
                l.pick("Удалить историю", "Delete history"),
                Wish::Forget,
            ),
            Confirmation::ForgetAll => (
                l.pick(
                    "Удалить историю всех документов?",
                    "Delete history for all documents?",
                ),
                l.pick("Удалить всю историю", "Delete all history"),
                Wish::ForgetAll,
            ),
        };
        let mut accepted = false;
        let mut cancel = false;
        let shown = Modal::new(Id::unique("confirm-version")).show(ctx, |ui| {
            ui.set_width(400_f32.min(ctx.content_rect().width() - 48.));
            ui.heading(question);
            if !matches!(action, Confirmation::ForgetAll) {
                ui.add(Label::new(&self.title).truncate());
            }
            if matches!(action, Confirmation::Restore | Confirmation::Remove)
                && let Some(Choice::Version(version)) = &self.chosen {
                if let Some(name) = &version.name { ui.add(Label::new(name).wrap()); }
                ui.weak(time(version));
            }
            ui.add_space(6.);
            ui.label(if matches!(action, Confirmation::Restore) {
                l.pick("Текущий вариант останется в истории. Выбранная версия откроется в этой вкладке. Файл изменится, когда вы его сохраните.", "Your current work will stay in history. The selected version will open in this tab. The file changes only when you save.")
            } else {
                l.pick("Удаление нельзя отменить. Сами файлы останутся на диске.", "This cannot be undone. Your files will stay on disk.")
            });
            ui.add_space(8.);
            ui.horizontal_wrapped(|ui| {
                cancel = ui.button(l.pick("Отмена", "Cancel")).clicked();
                accepted = ui.button(accept).clicked();
            });
        });
        if accepted || cancel || shown.should_close() {
            self.confirm = None;
        }
        accepted.then_some(wish)
    }
}
