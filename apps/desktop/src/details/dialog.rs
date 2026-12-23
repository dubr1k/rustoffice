//! Вид окна свойств.

use egui::{
    Button, Context, Grid, Id, Key, Label, Modal, Modifiers, RichText, ScrollArea, TextEdit, Ui,
};
use ro_documents::local_time;
use ro_i18n::{Language, tr};
use ro_properties::Property;
use ro_view_kit::Kit;

use super::{Details, Section, Wish};

const WIDTH: f32 = 460.0;
const HEIGHT: f32 = 380.0;

/// Понятное имя сведения о программе. Незнакомое показывается как в файле.
fn technical_name(name: &str, language: Language) -> &str {
    match name {
        "Application" | "Creator" => language.pick("Программа", "Application"),
        "AppVersion" => language.pick("Версия программы", "Application version"),
        "Producer" => language.pick("Чем записан", "Producer"),
        "Template" => language.pick("Шаблон", "Template"),
        "TotalTime" => language.pick("Минут правки", "Editing minutes"),
        "HyperlinkBase" => language.pick("Основа ссылок", "Link base"),
        "revision" => language.pick("Сохранений", "Revision"),
        "lastPrinted" => language.pick("Напечатан", "Last printed"),
        "contentStatus" => language.pick("Состояние", "Status"),
        "version" => language.pick("Версия", "Version"),
        "identifier" => language.pick("Номер", "Identifier"),
        "xmpMM" => language.pick("История файла", "File history"),
        other => other,
    }
}

impl Details {
    /// `None` — окно остаётся открытым.
    pub(super) fn show(&mut self, ctx: &Context, kit: &Kit) -> Option<Wish> {
        let language = kit.language;
        let mut wish = None;
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(18.0);
        let modal = Modal::new(Id::unique("details")).frame(frame);
        let shown = modal.show(ctx, |ui| {
            ui.set_width(WIDTH.min(ctx.content_rect().width() - 60.0));
            let title = &self.title;
            let title = tr!(language, "Свойства «{title}»", "Properties of “{title}”");
            ui.add(Label::new(RichText::new(title).size(17.0).strong()).truncate());
            ui.add_space(8.0);
            self.sections(ui, language);
            ui.separator();
            let height = HEIGHT.min(ctx.content_rect().height() - 220.0).max(120.0);
            ScrollArea::vertical()
                .id_salt(self.section as u8)
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| match self.section {
                    Section::Properties => self.properties(ui, kit),
                    Section::Statistics => self.statistics(ui, language),
                    Section::Hidden => self.hidden(ui, kit),
                });
            ui.add_space(12.0);
            ui.horizontal(|ui| wish = self.buttons(ui, language));
        });
        let escape = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        if wish.is_none() && (escape || shown.should_close()) {
            wish = Some(Wish::Close);
        }
        wish
    }

    fn sections(&mut self, ui: &mut Ui, language: Language) {
        ui.horizontal(|ui| {
            let mut tab = |section: Section, name: &str| {
                ui.selectable_value(&mut self.section, section, name);
            };
            if !self.draft.is_empty() {
                tab(Section::Properties, language.pick("Сведения", "Details"));
            }
            tab(
                Section::Statistics,
                language.pick("Статистика", "Statistics"),
            );
            tab(
                Section::Hidden,
                language.pick("Скрытые данные", "Hidden data"),
            );
        });
    }

    fn buttons(&self, ui: &mut Ui, language: Language) -> Option<Wish> {
        let mut wish = None;
        let can_edit = self.read_only.is_none();
        match self.section {
            Section::Hidden => {
                let button = Button::new(language.pick("Удалить отмеченное", "Remove selected"));
                let is_ready = can_edit && self.examined.is_some() && !self.chosen.is_empty();
                if ui.add_enabled(is_ready, button).clicked() {
                    wish = Some(Wish::Clean);
                }
            }
            _ if !self.draft.is_empty() => {
                let is_changed = can_edit && self.wanted() != self.known;
                let button = Button::new(language.pick("Применить", "Apply"));
                if ui.add_enabled(is_changed, button).clicked() {
                    wish = Some(Wish::Apply);
                }
            }
            _ => {}
        }
        if ui.button(language.pick("Закрыть", "Close")).clicked() {
            wish = Some(Wish::Close);
        }
        wish
    }

    fn properties(&mut self, ui: &mut Ui, kit: &Kit) {
        let language = kit.language;
        if let Some(reason) = self.read_only {
            let reason = crate::dialogs::sentence(reason.get(language));
            ui.label(RichText::new(reason).color(kit.colors.weak));
        }
        let can_edit = self.read_only.is_none();
        let grid = Grid::new("details-texts")
            .num_columns(2)
            .spacing([12.0, 8.0]);
        grid.show(ui, |ui| {
            for (property, value) in &mut self.draft {
                let label = ui.label(property.name().get(language));
                let field = match property {
                    Property::Description => TextEdit::multiline(value).desired_rows(3),
                    _ => ro_view_kit::singleline(value),
                };
                let field = field.desired_width(280.0);
                ui.add_enabled(can_edit, field).labelled_by(label.id);
                ui.end_row();
            }
        });
        let time = |stamp: &str| match stamp.contains('T') {
            true => local_time(stamp, ro_host::utc_offset_minutes()),
            false => stamp.to_owned(),
        };
        let dates = (time(&self.known.created), time(&self.known.modified));
        let mut facts: Vec<(&str, &str)> = Vec::new();
        for (name, value) in [
            (language.pick("Создан", "Created"), &dates.0),
            (language.pick("Изменён", "Modified"), &dates.1),
        ] {
            if !value.is_empty() {
                facts.push((name, value));
            }
        }
        let technical = self.known.technical.iter();
        facts.extend(
            technical.map(|(name, value)| (technical_name(name, language), value.as_str())),
        );
        let custom = self.known.custom.iter();
        facts.extend(custom.map(|(name, value)| (name.as_str(), value.as_str())));
        if facts.is_empty() {
            return;
        }
        ui.add_space(8.0);
        ui.separator();
        rows(ui, "details-facts", facts.into_iter());
    }

    fn statistics(&self, ui: &mut Ui, language: Language) {
        let Some(found) = &self.examined else {
            ui.spinner();
            return;
        };
        let counts: Vec<(&str, String)> = found
            .counts
            .iter()
            .map(|count| (count.name.get(language), count.value.to_string()))
            .collect();
        let counts = counts.iter().map(|(name, value)| (*name, value.as_str()));
        rows(ui, "details-counts", counts);
    }

    fn hidden(&mut self, ui: &mut Ui, kit: &Kit) {
        let language = kit.language;
        let Some(found) = &self.examined else {
            ui.spinner();
            return;
        };
        if found.findings.is_empty() && found.rest.is_empty() {
            ui.label(language.pick("Скрытых данных не найдено.", "No hidden data found."));
            return;
        }
        for finding in &found.findings {
            let trace = finding.trace;
            let (name, count) = (trace.name().get(language), finding.count);
            let mut is_on = self.chosen.contains(&trace);
            let check = ui.add_enabled(
                self.read_only.is_none(),
                egui::Checkbox::new(&mut is_on, format!("{name}: {count}")),
            );
            if check.changed() {
                match is_on {
                    true => self.chosen.push(trace),
                    false => self.chosen.retain(|known| *known != trace),
                }
            }
            if let Some(effect) = trace.effect() {
                let effect = RichText::new(effect.get(language)).small();
                ui.indent(trace.id(), |ui| ui.label(effect.color(kit.colors.weak)));
            }
        }
        if !found.rest.is_empty() {
            ui.add_space(8.0);
            let title = language.pick(
                "Останется в файле, программа этого не удаляет:",
                "Stays in the file, the program does not remove it:",
            );
            ui.label(title);
            for rest in &found.rest {
                let name = rest.name.get(language);
                ui.label(match rest.count {
                    Some(count) => format!("• {name}: {count}"),
                    None => format!("• {name}"),
                });
            }
        }
    }
}

/// Пары «название — значение». Значение можно выделить и скопировать.
fn rows<'a>(ui: &mut Ui, id: &str, all: impl Iterator<Item = (&'a str, &'a str)>) {
    let grid = Grid::new(id).num_columns(2).spacing([12.0, 6.0]);
    grid.show(ui, |ui| {
        for (name, value) in all {
            ui.label(name);
            ui.add(Label::new(value).selectable(true).wrap());
            ui.end_row();
        }
    });
}
