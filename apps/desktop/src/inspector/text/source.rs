//! Источники литературы: список, карточка и вставка ссылки.

use egui::{Button, ComboBox, Grid, RichText, ScrollArea, Ui};
use ro_i18n::Language;
use ro_session::{DocumentId, Revision};
use ro_shell::{Action, Command};
use ro_view_kit::Kit;
use ro_writer::{
    Authors, FieldEdit, Source, SourceEdit, SourceField, SourceKind, SourceStyle, WriterSession,
};

use crate::inspector::heading;
use crate::request::Request;

#[derive(Default)]
pub struct Editor {
    /// Команда открыла панель в этом документе.
    open: Option<DocumentId>,
    is_wanted: bool,
    warnings: Vec<String>,
    key: Option<(DocumentId, Revision)>,
    /// Имя выбранного источника.
    chosen: Option<String>,
    pages: String,
    card: Option<Card>,
}

/// Открытая карточка нового или известного источника.
struct Card {
    source: Source,
    authors: String,
}

impl Card {
    fn new(source: Source) -> Self {
        Self {
            authors: source.authors.to_string(),
            source,
        }
    }
}

impl Editor {
    pub fn open(&mut self) {
        self.is_wanted = true;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &WriterSession,
        output: &mut Vec<Request>,
    ) {
        let (language, document) = (kit.language, session.model());
        let was_wanted = std::mem::take(&mut self.is_wanted);
        if was_wanted {
            self.open = Some(session.id());
        }
        if self.open != Some(session.id()) || document.open_band().is_some() {
            return;
        }
        let key = (session.id(), session.revision());
        if self.key != Some(key) {
            if self.key.is_some_and(|(id, _)| id != session.id()) {
                self.card = None;
                self.pages.clear();
            }
            let chosen = self.chosen.as_deref();
            let is_known = chosen.is_some_and(|tag| document.sources.find(tag).is_some());
            self.chosen = self.chosen.take().filter(|_| is_known);
            self.key = Some(key);
            self.warnings = document.citation_warnings(language);
        }
        heading(ui, language.pick("Источники", "Sources"));
        if !self.warnings.is_empty() {
            ui.collapsing(
                language.pick("Ссылки без обновления", "Citations kept unchanged"),
                |ui| {
                    for place in &self.warnings {
                        ui.label(place);
                    }
                },
            );
        }
        if was_wanted {
            ui.scroll_to_cursor(None);
        }
        let mut commit = |edit| output.push(Command::Edit(Action::Fields(edit)).into());
        if let Some(card) = &mut self.card {
            match form(ui, language, card) {
                Some(Answer::Save) => {
                    let mut source = card.source.clone();
                    source.authors = Authors::parse(&card.authors);
                    if source.tag.is_empty() {
                        source.tag = document.sources.free_tag(&source);
                    }
                    self.chosen = Some(source.tag.clone());
                    self.card = None;
                    commit(FieldEdit::Sources(SourceEdit::Put(Box::new(source))));
                }
                Some(Answer::Cancel) => self.card = None,
                None => {}
            }
            return;
        }
        self.list(ui, kit, session);
        let chosen = self.chosen.as_deref();
        let chosen = chosen.and_then(|tag| document.sources.find(tag));
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(language.pick("Новый источник…", "New source…"))
                .clicked()
            {
                self.pages.clear();
                self.card = Some(Card::new(Source::default()));
            }
            let change = Button::new(language.pick("Изменить…", "Edit…"));
            if let Some(source) = chosen
                && ui.add(change).clicked()
            {
                self.card = Some(Card::new(source.clone()));
            }
            let remove = Button::new(language.pick("Удалить", "Delete"));
            if let Some(source) = chosen
                && ui.add(remove).clicked()
            {
                commit(FieldEdit::Sources(SourceEdit::Remove(source.tag.clone())));
            }
        });
        if let Some(source) = chosen {
            ui.horizontal_wrapped(|ui| {
                let pages = ro_view_kit::singleline(&mut self.pages)
                    .hint_text(language.pick("Страницы", "Pages"))
                    .desired_width(90.0);
                ui.add(pages).widget_info(|| {
                    let name = language.pick("Страницы в ссылке", "Pages in the citation");
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, name)
                });
                let cite = language.pick("Вставить ссылку", "Insert citation");
                if ui.button(cite).clicked() {
                    let pages = std::mem::take(&mut self.pages);
                    commit(FieldEdit::Citation(source.tag.clone(), pages));
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (kind, title) in [
                    (
                        ro_writer::NoteKind::Footnote,
                        language.pick("В сноску", "As footnote"),
                    ),
                    (
                        ro_writer::NoteKind::Endnote,
                        language.pick("В концевую сноску", "As endnote"),
                    ),
                ] {
                    if ui.button(title).clicked() {
                        commit(FieldEdit::CitationNote(
                            kind,
                            source.tag.clone(),
                            std::mem::take(&mut self.pages),
                        ));
                    }
                }
            });
        }
        let style = document.sources.style(language);
        ComboBox::from_id_salt("citation style")
            .selected_text(style.title().get(language))
            .show_ui(ui, |ui| {
                for own in SourceStyle::CHOICES {
                    let line = ui.selectable_label(own == style, own.title().get(language));
                    if line.clicked() && own != style {
                        commit(FieldEdit::Sources(SourceEdit::Style(own)));
                    }
                }
            });
        let mut cited_only = document.sources.cited_only;
        if ui
            .checkbox(
                &mut cited_only,
                language.pick("Только процитированные источники", "Only cited sources"),
            )
            .changed()
        {
            commit(FieldEdit::Sources(SourceEdit::CitedOnly(cited_only)));
        }
        ui.weak(language.pick(
            "Список вставляется перед текущим абзацем. Учитываются ссылки в тексте и сносках.",
            "The list goes before the current paragraph. Citations in text and notes count.",
        ));
        ui.horizontal_wrapped(|ui| {
            let list = Button::new(language.pick("Список литературы", "Bibliography"));
            let can_block = document.can_insert_block(session.selection());
            if ui.add_enabled(can_block, list).clicked() {
                commit(FieldEdit::Bibliography);
            }
            if ui
                .button(language.pick("Обновить поля", "Update fields"))
                .clicked()
            {
                commit(FieldEdit::Refresh);
            }
            if ui.button(language.pick("Закрыть", "Close")).clicked() {
                self.open = None;
            }
        });
    }

    fn list(&mut self, ui: &mut Ui, kit: &Kit, session: &WriterSession) {
        let sources = &session.model().sources;
        if sources.items.is_empty() {
            let text = kit
                .language
                .pick("Источников пока нет.", "There are no sources yet.");
            ui.label(RichText::new(text).color(kit.colors.weak));
            return;
        }
        ScrollArea::vertical()
            .id_salt("sources")
            .max_height(160.0)
            .show(ui, |ui| {
                for source in &sources.items {
                    let is_on = self.chosen.as_ref() == Some(&source.tag);
                    let line = ui.selectable_label(is_on, source.caption());
                    if line.on_hover_text(&source.tag).clicked() {
                        self.pages.clear();
                        self.chosen = Some(source.tag.clone());
                    }
                }
            });
    }
}

enum Answer {
    Save,
    Cancel,
}

fn form(ui: &mut Ui, language: Language, card: &mut Card) -> Option<Answer> {
    let source = &mut card.source;
    ComboBox::from_id_salt("source kind")
        .selected_text(source.kind.title().get(language))
        .show_ui(ui, |ui| {
            for kind in SourceKind::ALL {
                ui.selectable_value(&mut source.kind, kind, kind.title().get(language));
            }
        });
    Grid::new("source card").num_columns(2).show(ui, |ui| {
        let hint = language.pick("Иванов И. И.; Петров, Пётр", "Smith, John; Jones, Ann");
        line(
            ui,
            language.pick("Авторы", "Authors"),
            hint,
            &mut card.authors,
        );
        for field in SourceField::ALL {
            let is_shown = field != SourceField::Container || source.kind.has_container();
            if !is_shown {
                continue;
            }
            let hint = match field {
                SourceField::Accessed => "2026-12-22",
                _ => "",
            };
            let value = source.values.entry(field).or_default();
            line(ui, field.title().get(language), hint, value);
        }
    });
    let title = source.values.get(&SourceField::Title);
    let is_named = title.is_some_and(|title| !title.trim().is_empty());
    let is_ready = is_named || !card.authors.trim().is_empty();
    let mut answer = None;
    ui.horizontal(|ui| {
        let save = Button::new(language.pick("Сохранить", "Save"));
        if ui.add_enabled(is_ready, save).clicked() {
            answer = Some(Answer::Save);
        }
        if ui.button(language.pick("Отмена", "Cancel")).clicked() {
            answer = Some(Answer::Cancel);
        }
    });
    answer
}

fn line(ui: &mut Ui, title: &str, hint: &str, value: &mut String) {
    ui.label(title);
    let field = ro_view_kit::singleline(value)
        .hint_text(hint)
        .desired_width(f32::INFINITY);
    ui.add(field)
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, title));
    ui.end_row();
}
