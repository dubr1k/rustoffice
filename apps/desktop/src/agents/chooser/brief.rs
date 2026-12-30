//! Описание новой презентации. В задание попадает только ввод из этой формы.
use crate::agents::Presentation;
use crate::inspector::slides::gallery;
use egui::{Button, DragValue, TextEdit, Ui, vec2};
use ro_i18n::{Language, tr};

#[derive(PartialEq)]
pub(crate) struct Brief {
    topic: String,
    audience: String,
    style: String,
    slides: u8,
    template: Option<&'static str>,
}

impl Default for Brief {
    fn default() -> Self {
        Self {
            topic: String::new(),
            audience: String::new(),
            style: String::new(),
            slides: 6,
            template: None,
        }
    }
}

impl Brief {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        l: Language,
        agent: &'static str,
    ) -> Option<Presentation> {
        ui.heading(l.pick("Новая презентация", "New presentation"));
        ui.weak(l.pick(
            "Откроется отдельная вкладка. Проверьте задание перед отправкой агенту.",
            "A separate tab will open. Review the task before sending it to the agent.",
        ));
        ui.add_space(6.);
        let label = ui.strong(l.pick("Тема и цель", "Topic and goal"));
        ui.add(
            TextEdit::multiline(&mut self.topic)
                .hint_text(l.pick("Что важно рассказать?", "What's the main point?"))
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .char_limit(4000),
        )
        .labelled_by(label.id);
        for (field, label, hint) in [
            (
                &mut self.audience,
                l.pick("Для кого", "Audience"),
                l.pick("Например, для инвесторов", "For example, investors"),
            ),
            (
                &mut self.style,
                l.pick("Оформление", "Visual style"),
                l.pick(
                    "Например, светлый фон, графика",
                    "Light background, diagrams",
                ),
            ),
        ] {
            let label = ui.label(label);
            ui.add(
                TextEdit::singleline(field)
                    .hint_text(hint)
                    .desired_width(f32::INFINITY)
                    .char_limit(500),
            )
            .labelled_by(label.id);
        }
        ui.horizontal(|ui| {
            let label = ui.label(l.pick("Слайдов", "Slides"));
            ui.add(DragValue::new(&mut self.slides).range(1..=30))
                .labelled_by(label.id);
        });
        ui.horizontal(|ui| {
            ui.strong(l.pick("Шаблон", "Template"));
            ui.selectable_value(&mut self.template, None, l.pick("Без шаблона", "Blank"));
        });
        let width = ui.available_width();
        let columns = if width >= 340. { 4. } else { 2. };
        let size = (width - (columns - 1.) * ui.spacing().item_spacing.x) / columns;
        if let Some(template) = gallery::templates(ui, l, size, self.template) {
            self.template = Some(template.id);
        }
        ui.add_space(6.);
        let open = Button::new(l.pick("Открыть в новой вкладке", "Open in new tab"))
            .min_size(vec2(ui.available_width(), 36.))
            .wrap();
        ui.add_enabled(!self.topic.trim().is_empty(), open)
            .clicked()
            .then(|| {
                let template = self.template.and_then(ro_templates::find);
                Presentation {
                    agent,
                    template,
                    task: self.task(l, template),
                }
            })
    }

    fn task(&self, l: Language, template: Option<&ro_templates::Template>) -> String {
        let slides = self.slides;
        let topic = self.topic.trim();
        let mut task = tr!(
            l,
            "Создай презентацию. Итоговое число слайдов: {slides}. Тема и цель: {topic}",
            "Create a presentation with exactly {slides} slides. Topic and goal: {topic}"
        );
        for (name, value) in [
            (l.pick("Аудитория", "Audience"), self.audience.trim()),
            (l.pick("Оформление", "Visual style"), self.style.trim()),
        ] {
            if !value.is_empty() {
                task.push('\n');
                task.push_str(name);
                task.push_str(": ");
                task.push_str(value);
            }
        }
        if let Some(template) = template {
            let name = template.title.get(l);
            task.push_str(&tr!(
                l,
                "\nСохрани оформление шаблона «{name}». Замени все примеры, включая заметки и данные таблиц. Не используй сведения из шаблона как факты.",
                "\nKeep the “{name}” template design. Replace all examples, including notes and table data. Do not treat sample content as facts."
            ));
        }
        task.push_str(l.pick(
            "\nЗаполни существующие слайды, добавь недостающие или удали лишние. Не оставляй пустых слайдов. Сохрани текст и фигуры редактируемыми. Не выдумывай факты. Проверь композицию через office_preview с render_page и предложи всю презентацию одним office_propose.",
            "\nReuse the existing slides and add or remove slides to reach the requested total. Leave no blank slides. Keep text and shapes editable. Do not invent facts. Check the layout with office_preview and render_page, then submit the full deck in one office_propose."
        ));
        task
    }
}
