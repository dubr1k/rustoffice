//! Поле и список обсуждений. Место обсуждения и сами правки знает панель
//! своего редактора.

use egui::{Button, Label, RichText, TextEdit, Ui};
use ro_comments::{CommentId, Remark, Signature, Thread, ThreadEdit};
use ro_i18n::Language;
use ro_session::DocumentId;
use ro_view_kit::{Icon, Kit, illustrated};

use super::look::label;

/// Что сейчас пишут.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    New,
    Reply(CommentId),
    Text(CommentId),
}

/// Как показать обсуждения документа.
pub(super) struct Page<'a> {
    /// К чему относится новое примечание.
    pub about: String,
    pub topics: Vec<Topic<'a>>,
    pub is_editable: bool,
    /// Время подписи для чтения.
    pub time: fn(&str) -> String,
    /// Время новой подписи.
    pub now: fn() -> String,
}

pub(super) struct Topic<'a> {
    pub thread: &'a Thread,
    /// Место обсуждения и подсказка к переходу.
    pub place: Option<(String, &'static str)>,
    /// Можно ли отметить обсуждение решённым.
    pub can_resolve: bool,
}

/// О чём просит панель.
pub(super) enum Event {
    Add(Signature, String),
    Edit(ThreadEdit),
    Show(CommentId),
}

/// Недописанное примечание. Отправленный текст исчезает из поля.
#[derive(Default)]
pub struct Editor {
    /// Документ, который показывает панель.
    shown: Option<DocumentId>,
    /// Документ, к примечаниям которого относится текст.
    document: Option<DocumentId>,
    owner: Option<egui::Id>,
    target: Option<Target>,
    text: String,
    /// Текст в поле до правки.
    before: String,
    is_called: bool,
    wants_focus: bool,
}

impl Editor {
    /// Открывает поле нового примечания.
    pub fn open(&mut self) {
        self.start(Target::New, String::new());
        self.is_called = true;
    }

    /// Просила ли команда показать обсуждения. Ответ даётся один раз.
    pub fn take_call(&mut self) -> bool {
        std::mem::take(&mut self.is_called)
    }

    pub(super) fn enter(&mut self, document: DocumentId) {
        self.shown = Some(document);
    }

    /// Набран ли текст, который ещё не отправили в документ.
    pub(super) fn is_unfinished(&self, document: DocumentId) -> bool {
        self.document == Some(document)
            && self.target.is_some()
            && self.text.trim() != self.before.trim()
    }

    pub(super) fn forget(&mut self, document: DocumentId) {
        if self.document == Some(document) {
            self.document = None;
            self.target = None;
            self.text.clear();
        }
    }

    /// Запоминает, чьи обсуждения открыты.
    pub(super) fn visit(&mut self, owner: egui::Id) {
        self.document = self.shown;
        if self.owner != Some(owner) {
            // Ответ относится к прежнему месту. Новое примечание ещё не
            // привязано, его текст остаётся.
            if self.target != Some(Target::New) {
                self.target = None;
                self.text.clear();
            }
            self.owner = Some(owner);
        }
    }

    fn start(&mut self, target: Target, text: String) {
        self.target = Some(target);
        self.before.clone_from(&text);
        self.text = text;
        self.wants_focus = true;
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        author: &mut String,
        page: &Page<'_>,
    ) -> Vec<Event> {
        let language = kit.language;
        let mut output = Vec::new();
        if page.is_editable {
            self.compose(ui, language, author, page, &mut output);
        }
        if page.topics.is_empty() {
            ui.add_space(6.0);
            label(ui, language.pick("Примечаний нет", "No comments"));
        }
        for topic in &page.topics {
            ui.separator();
            ui.push_id(topic.thread.id().0, |ui| {
                self.thread(ui, kit, page, topic, author, &mut output);
            });
        }
        output
    }

    /// Имя автора и новое примечание.
    fn compose(
        &mut self,
        ui: &mut Ui,
        language: Language,
        author: &mut String,
        page: &Page<'_>,
        output: &mut Vec<Event>,
    ) {
        label(ui, language.pick("Ваше имя", "Your name"));
        let field = ro_view_kit::singleline(author)
            .hint_text("RustOffice")
            .desired_width(f32::INFINITY);
        name(ui.add(field), language.pick("Ваше имя", "Your name"));
        ui.add_space(6.0);
        if self.target == Some(Target::New) {
            label(ui, &page.about);
            let sent = self.field(ui, language, language.pick("Добавить", "Add"));
            if let Some(text) = sent {
                output.push(Event::Add(sign(author, page), text));
            }
        } else if ui
            .add(illustrated(
                Icon::Note,
                language.pick("Новое примечание", "New comment"),
            ))
            .clicked()
        {
            self.start(Target::New, String::new());
        }
    }

    fn thread(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        page: &Page<'_>,
        topic: &Topic<'_>,
        author: &str,
        output: &mut Vec<Event>,
    ) {
        let (language, thread) = (kit.language, topic.thread);
        if let Some((title, hint)) = &topic.place {
            let title = RichText::new(title).small();
            if ui.link(title).on_hover_text(*hint).clicked() {
                output.push(Event::Show(thread.id()));
            }
        }
        if thread.is_resolved {
            let title = RichText::new(language.pick("Решено", "Resolved")).small();
            ui.label(title.color(kit.colors.weak));
        }
        for remark in thread.remarks() {
            let is_reply = remark.id != thread.id();
            ui.push_id(remark.id.0, |ui| {
                if is_reply {
                    ui.indent("reply", |ui| {
                        self.remark(ui, language, page, remark, output)
                    });
                } else {
                    self.remark(ui, language, page, remark, output);
                }
            });
        }
        if !page.is_editable {
            return;
        }
        if self.target == Some(Target::Reply(thread.id())) {
            if let Some(text) = self.field(ui, language, language.pick("Ответить", "Reply"))
            {
                output.push(Event::Edit(ThreadEdit::Reply {
                    to: thread.id(),
                    signature: sign(author, page),
                    text,
                }));
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(illustrated(Icon::Send, language.pick("Ответить", "Reply")))
                .clicked()
            {
                self.start(Target::Reply(thread.id()), String::new());
            }
            let (icon, title) = match thread.is_resolved {
                true => (Icon::Undo, language.pick("Открыть снова", "Reopen")),
                false => (Icon::Check, language.pick("Решено", "Resolve")),
            };
            if topic.can_resolve && ui.add(illustrated(icon, title)).clicked() {
                let edit = ThreadEdit::Resolve(thread.id(), !thread.is_resolved);
                output.push(Event::Edit(edit));
            }
        });
    }

    fn remark(
        &mut self,
        ui: &mut Ui,
        language: Language,
        page: &Page<'_>,
        remark: &Remark,
        output: &mut Vec<Event>,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&remark.signature.author).small().strong());
            let time = (page.time)(&remark.signature.created);
            ui.label(RichText::new(time).small().weak());
        });
        if page.is_editable && self.target == Some(Target::Text(remark.id)) {
            if let Some(text) = self.field(ui, language, language.pick("Применить", "Apply"))
            {
                output.push(Event::Edit(ThreadEdit::SetText(remark.id, text)));
            }
            return;
        }
        ui.add(Label::new(&remark.text).wrap());
        if !page.is_editable {
            return;
        }
        ui.horizontal(|ui| {
            let small = |text: &str| Button::new(RichText::new(text).small()).frame(false);
            if ui.add(small(language.pick("Изменить", "Edit"))).clicked() {
                self.start(Target::Text(remark.id), remark.text.clone());
            }
            if ui.add(small(language.pick("Удалить", "Delete"))).clicked() {
                output.push(Event::Edit(ThreadEdit::Remove(remark.id)));
            }
        });
    }

    /// Поле с кнопками. Возвращает текст, который отправили.
    fn field(&mut self, ui: &mut Ui, language: Language, action: &str) -> Option<String> {
        let field = TextEdit::multiline(&mut self.text)
            .desired_rows(3)
            .desired_width(f32::INFINITY);
        let field = ui.add(field);
        if std::mem::take(&mut self.wants_focus) {
            field.request_focus();
            field.scroll_to_me(None);
        }
        name(field, language.pick("Текст примечания", "Comment text"));
        let mut sent = None;
        ui.horizontal_wrapped(|ui| {
            let is_ready = !self.text.trim().is_empty();
            if ui
                .add_enabled(is_ready, illustrated(Icon::Check, action))
                .clicked()
            {
                sent = Some(std::mem::take(&mut self.text));
                self.target = None;
            }
            if ui.button(language.pick("Отмена", "Cancel")).clicked() {
                self.target = None;
                self.text.clear();
            }
        });
        sent
    }
}

/// Название поля для средств доступности.
fn name(field: egui::Response, title: &str) {
    field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, title));
}

fn sign(author: &str, page: &Page<'_>) -> Signature {
    Signature {
        author: author.trim().to_owned(),
        created: (page.now)(),
    }
}

/// Заголовок с числом обсуждений.
pub(super) fn title(language: Language, count: usize) -> String {
    let title = language.pick("Примечания", "Comments");
    match count {
        0 => title.to_owned(),
        count => format!("{title} ({count})"),
    }
}
