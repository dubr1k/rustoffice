//! Вопросы к тексту PDF. Кнопки изменяют только задание текущей вкладки.
//! Область и подключение выбирает пользователь в основной панели помощника.

use std::sync::Arc;

use egui::Ui;
use ro_ai_context::{Context, Prompt};
use ro_ai_proposals::prompt;
use ro_documents::DocumentKind;
use ro_i18n::{Language, tr};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Task {
    Translate,
    Search,
    Keywords,
    Points,
}

#[derive(Default)]
pub(super) struct Reading {
    task: Option<Task>,
    topic: String,
    target: Option<Language>,
}

impl Reading {
    pub fn active(&self) -> bool {
        self.task.is_some()
    }

    pub fn close(&mut self) {
        self.task = None;
    }

    /// Для отбора страниц учитываем тему пользователя, без служебных слов
    /// задания и без текста прежнего вопроса.
    pub fn query<'a>(&'a self, regular: &'a str) -> &'a str {
        match self.task {
            Some(Task::Search) => self.topic.trim(),
            Some(_) => "",
            None => regular,
        }
    }

    pub fn buttons(&mut self, ui: &mut Ui, l: Language) {
        for (task, name) in [
            (Task::Translate, l.pick("Перевести", "Translate")),
            (Task::Search, l.pick("Поиск по смыслу", "Search by meaning")),
            (Task::Keywords, l.pick("Ключевые слова", "Keywords")),
            (Task::Points, l.pick("Тезисы", "Key points")),
        ] {
            let selected = self.task == Some(task);
            if ui.selectable_label(selected, name).clicked() {
                self.task = (!selected).then_some(task);
            }
        }
        if self.active()
            && ui
                .button(l.pick("Свой вопрос", "Custom question"))
                .clicked()
        {
            self.close();
        }
    }

    /// Показывает точную инструкцию перед отправкой. Пустую тему не отправляем.
    pub fn configure(&mut self, ui: &mut Ui, l: Language) -> bool {
        match self.task {
            Some(Task::Translate) => {
                let target = self.target.get_or_insert(l);
                ui.horizontal_wrapped(|ui| {
                    ui.label(l.pick("Перевести на", "Translate into"));
                    for language in Language::ALL {
                        ui.selectable_value(target, language, language.native_name());
                    }
                });
            }
            Some(Task::Search) => {
                let label = ui.label(l.pick("Что найти по смыслу", "Search topic"));
                let field = ro_view_kit::singleline(&mut self.topic)
                    .desired_width(f32::INFINITY)
                    .hint_text(l.pick("Например, условия возврата", "For example, refund terms"))
                    .char_limit(512);
                ui.add(field).labelled_by(label.id);
            }
            _ => {}
        }
        let Some(instruction) = self.instruction(l) else {
            return false;
        };
        ui.label(instruction);
        true
    }

    fn instruction(&self, l: Language) -> Option<String> {
        let task = match self.task? {
            Task::Translate => {
                let target = self.target.unwrap_or(l).pick(
                    l.pick("русский", "Russian"),
                    l.pick("английский", "English"),
                );
                tr!(l,
                    "Переведи весь показанный фрагмент на {target}. Сохрани абзацы, имена, числа и единицы измерения. После каждого абзаца укажи адрес оригинала в квадратных скобках.",
                    "Translate the entire preview into {target}. Preserve paragraphs, names, numbers and units. Cite the original address in square brackets after each paragraph."
                )
            }
            Task::Search => {
                let topic = self.topic.trim();
                if topic.is_empty() { return None; }
                tr!(l,
                    "Найди в показанном фрагменте места по теме «{topic}», включая синонимы и близкие формулировки. Для каждого совпадения дай короткую цитату, точный адрес источника в квадратных скобках и объясни связь. Если совпадений нет, скажи об этом.",
                    "Find passages about “{topic}” in the preview, including synonyms and related wording. For each match give a short quote, the exact source address in square brackets and explain the connection. Say if there are no matches."
                )
            }
            Task::Keywords => l.pick(
                "Выбери до десяти ключевых слов и терминов только из показанного фрагмента. Для каждого укажи адрес примера в квадратных скобках. Не повторяй разные формы одного слова.",
                "List up to ten keywords and terms from the preview only. Cite one example address in square brackets for each. Avoid duplicate word forms."
            ).to_owned(),
            Task::Points => l.pick(
                "Сформулируй до пяти основных тезисов по показанному фрагменту. Сохрани оговорки и числа. Каждый тезис начни с новой строки и закончи адресом источника в квадратных скобках.",
                "Give up to five key points from the preview. Keep qualifications and figures. Put each point on a separate line and end it with the source address in square brackets."
            ).to_owned(),
        };
        Some(task)
    }

    /// Копия показанного контекста запрещает правки в схеме и при разборе
    /// ответа. Обычная проверка OCR продолжает использовать исходный снимок.
    pub fn request(&self, context: &mut Arc<Context>, l: Language) -> Option<Prompt> {
        if context.kind != DocumentKind::Pdf {
            return None;
        }
        let instruction = self.instruction(l)?;
        let language = match self.task {
            Some(Task::Translate) => self.target.unwrap_or(l),
            _ => l,
        };
        Arc::make_mut(context).is_editable = false;
        Some(prompt(context, &instruction, language))
    }
}
