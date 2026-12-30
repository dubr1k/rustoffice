//! Вопросы, без ответа на которые нельзя продолжить, и короткие сообщения.

use std::path::PathBuf;
use std::time::Duration;

use egui::{Id, Key, Modal, Modifiers, RichText, Ui};
use ro_i18n::{Language, tr};
use ro_shell::{TabId, Window};
use ro_view_kit::{Icon, Kit, icon_button};

use crate::passwords::{self, Closed};
use crate::present::Takes;

#[derive(Debug, Clone, PartialEq)]
pub enum Question {
    /// Вкладка закрывается, а правки не сохранены.
    Close(TabId),
    /// Программа закрывается, несколько документов не сохранены.
    Quit,
    /// Запись сделает подпись документа недействительной.
    Signed(TabId),
    /// Записать поверх файла не удалось.
    NotSaved(TabId, String),
    Link(String),
    /// Страницы выбраны в системном диалоге, в документ пока не вставлены.
    Pages(Box<crate::pages::Selection>),
    /// Включить ли микрофон для записи показа.
    RecordShow,
    /// Сохранить ли время слайдов и голос после репетиции.
    Takes(TabId, Box<Takes>),
    /// Стереть файл своего шаблона.
    DeleteTemplate(PathBuf),
    DiscardDraft(Box<ro_storage::Draft>),
    /// Записать ли копию без отмеченного содержимого. Строки называют места,
    /// где тот же текст останется.
    Redact(TabId, Vec<String>),
    /// Закрывается вкладка или вся программа, а часть набранного не может войти
    /// в документ. Строки называют, что пропадёт.
    Unfinished(Option<TabId>, Vec<String>),
    /// Пароль файла или черновика.
    Unlock {
        closed: Closed,
        is_wrong: bool,
    },
    /// Новый пароль документа.
    Protect(TabId),
    /// Разрешить ли макросам этого документа работать.
    RunMacro(crate::macros::Launch),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Save,
    SaveCopy,
    WhiteCopy,
    Drop,
    Open,
    CopyLink,
    Cancel,
    Password(String),
}

fn is_locked(tab: &ro_shell::Tab) -> bool {
    tab.document.password().is_some()
}

/// Показывает вопрос. `None` — ответа ещё нет.
pub fn ask(ui: &mut Ui, kit: &Kit, window: &Window, question: &mut Question) -> Option<Answer> {
    let language = kit.language;
    let name = |id: &TabId| window.tab(*id).map_or("", |tab| tab.name.as_str());
    if let Question::Pages(selection) = question {
        return selection.show(ui, language);
    }
    let question = &*question;
    let (title, text) = match question {
        Question::Pages(_) => return None,
        Question::Close(id) => (
            tr!(language, "Сохранить «{}»?", "Save “{}”?", name(id)),
            language
                .pick(
                    "Несохранённые правки пропадут.",
                    "Unsaved changes will be lost.",
                )
                .to_owned(),
        ),
        Question::Unlock { closed, is_wrong } => {
            let name = match closed {
                Closed::File(path) => path.file_name().unwrap_or_default().to_string_lossy(),
                Closed::Draft(draft) => draft.title.as_str().into(),
            };
            let text = match is_wrong {
                true => language.pick(
                    "Пароль не подошёл. Проверьте раскладку и регистр.",
                    "The password is wrong. Check the keyboard layout and case.",
                ),
                false => language.pick(
                    "Без пароля документ не открыть. Программа помнит его, пока открыто окно.",
                    "The document needs a password. The program remembers it while the window is open.",
                ),
            };
            (
                tr!(language, "«{name}» защищён паролем", "“{name}” is password-protected"),
                text.to_owned(),
            )
        }
        Question::Protect(id) => (
            tr!(language, "Пароль для «{}»", "Password for “{}”", name(id)),
            passwords::warning(language).to_owned(),
        ),
        Question::Quit => {
            let names = window.tabs().iter();
            let names = names.filter(|tab| tab.document.is_dirty());
            let names: Vec<_> = names.map(|tab| format!("• {}", tab.name)).collect();
            (
                language
                    .pick("Сохранить документы?", "Save the documents?")
                    .to_owned(),
                names.join("\n"),
            )
        }
        Question::Signed(id) => (
            tr!(language, "«{}» подписан", "“{}” is signed", name(id)),
            language
                .pick(
                    "После сохранения подпись перестанет подтверждать содержимое. Подписанный файл останется прежним, если сохранить копию.",
                    "After saving, the signature will no longer cover the content. Save a copy to keep the signed file as it is.",
                )
                .to_owned(),
        ),
        Question::NotSaved(id, reason) => (
            tr!(language, "«{}» не сохранён", "“{}” was not saved", name(id)),
            sentence(reason),
        ),
        Question::Link(address) => (
            language
                .pick("Открыть ссылку в браузере?", "Open the link in a browser?")
                .to_owned(),
            address.clone(),
        ),
        Question::RecordShow => (
            language
                .pick("Включить микрофон?", "Turn on the microphone?")
                .to_owned(),
            language
                .pick(
                    "Показ начнётся с первого слайда. Голос записывается до конца показа, не дольше часа, и остаётся на этом компьютере. На паузе он не сохраняется. После показа программа спросит, добавить ли запись в презентацию.",
                    "The show starts from the first slide. Your voice is recorded until the show ends, for up to one hour, and stays on this computer. Speech during a pause is not kept. After the show you decide whether to add the recording to the deck.",
                )
                .to_owned(),
        ),
        Question::Takes(_, takes) => {
            let total: f64 = takes.timings.iter().map(|own| f64::from(own.time)).sum();
            let total = ro_slides_view::spoken(total);
            (
                tr!(
                    language,
                    "Показ занял {total}. Сохранить запись?",
                    "The show took {total}. Keep the recording?"
                ),
                match takes.voices.len() {
                    0 => language
                        .pick(
                            "Слайды и шаги анимации будут сменяться сами в том же темпе. Прежнее время этих слайдов заменится.",
                            "Slides and animation steps will advance by themselves at the same pace. Earlier timings of these slides will be replaced.",
                        )
                        .to_owned(),
                    count => tr!(
                        language,
                        "Слайды будут сменяться сами в том же темпе. Слайдов с голосом: {count}. Прежние время и голос этих слайдов заменятся.",
                        "Slides will advance by themselves at the same pace. Slides with your voice: {count}. Earlier timings and narrations of these slides will be replaced."
                    ),
                },
            )
        }
        Question::Redact(_, places) => {
            let mut text = language
                .pick(
                    "Текст, рисунки и пометки под отметками исчезнут из новой копии, восстановить их по ней нельзя. Вместе с ними удалится разметка для программ чтения с экрана, а подпись перестанет действовать. Открытый документ останется прежним.",
                    "Text, pictures and annotations under the marks will be gone from the new copy and cannot be restored from it. The markup for screen readers is removed too, and a signature becomes invalid. The open document stays as it is.",
                )
                .to_owned();
            if !places.is_empty() {
                let places: Vec<_> = places.iter().map(|place| format!("• {place}")).collect();
                let places = places.join("\n");
                text.push_str(&tr!(
                    language,
                    "\n\nТот же текст останется в других местах:\n{places}",
                    "\n\nThe same text will remain in other places:\n{places}"
                ));
            }
            (
                language
                    .pick(
                        "Удалить отмеченное безвозвратно?",
                        "Permanently remove the marked content?",
                    )
                    .to_owned(),
                text,
            )
        }
        Question::RunMacro(launch) => (
            tr!(
                language,
                "Запустить макрос {}?",
                "Run macro {}?",
                launch.name()
            ),
            tr!(
                language,
                "Код из «{}» изменит этот документ. К файлам, сети и другим программам он доступа не получит, а все его правки отменяются одним шагом. Запускайте, только если доверяете автору. До закрытия вкладки программа больше не спросит, а макросы, которые отвечают на события документа, начнут работать сами.",
                "The code from “{}” will change this document. It has no access to files, the network or other programs, and all its changes can be undone in one step. Run it only if you trust the author. The program will not ask again until the tab is closed, and macros that respond to document events will run by themselves.",
                name(&launch.tab)
            ),
        ),
        Question::DiscardDraft(draft) => {
            let name=&draft.title;
            (tr!(language,"Удалить черновик «{name}»?","Delete the draft of “{name}”?"),
             language.pick("Несохранённые изменения пропадут. Исходный файл останется без изменений.", "Unsaved changes will be lost. The original file will stay unchanged.").to_owned())
        }
        Question::DeleteTemplate(path) => {
            let name = crate::templates::title(path);
            (
                tr!(
                    language,
                    "Удалить шаблон «{name}»?",
                    "Delete template “{name}”?"
                ),
                language
                    .pick(
                        "Файл шаблона будет стёрт. Документы, созданные по нему, останутся.",
                        "The template file will be erased. Documents created from it stay.",
                    )
                    .to_owned(),
            )
        }
        Question::Unfinished(_, lines) => {
            let lines: Vec<_> = lines.iter().map(|line| format!("• {line}")).collect();
            let list = lines.join("\n");
            (
                language
                    .pick(
                        "Закрыть без недописанного?",
                        "Close without the unfinished text?",
                    )
                    .to_owned(),
                tr!(
                    language,
                    "В документ это не вошло и пропадёт:\n{list}",
                    "This is not in the document yet and will be lost:\n{list}"
                ),
            )
        }
    };
    let buttons: &[(Answer, &str, &str)] = match question {
        Question::Close(_) | Question::Quit => &[
            (Answer::Save, "Сохранить", "Save"),
            (Answer::Drop, "Не сохранять", "Don’t save"),
            (Answer::Cancel, "Отмена", "Cancel"),
        ],
        Question::Pages(_) => return None,
        Question::RecordShow => &[
            (Answer::Open, "Начать запись", "Start recording"),
            (Answer::Cancel, "Отмена", "Cancel"),
        ],
        Question::Takes(..) => &[
            (Answer::Save, "Сохранить", "Keep"),
            (Answer::Cancel, "Не сохранять", "Don’t keep"),
        ],
        Question::Signed(_) => &[
            (Answer::SaveCopy, "Сохранить копию…", "Save a copy…"),
            (Answer::Save, "Сохранить", "Save"),
            (Answer::Cancel, "Отмена", "Cancel"),
        ],
        Question::Redact(..) => &[
            (Answer::Cancel, "Отмена", "Cancel"),
            (Answer::WhiteCopy, "Белая заливка…", "White fill…"),
            (Answer::SaveCopy, "Обычная заливка…", "Default fill…"),
        ],
        Question::NotSaved(..) => &[
            (Answer::SaveCopy, "Сохранить копию…", "Save a copy…"),
            (Answer::Cancel, "Закрыть", "Close"),
        ],
        Question::Unfinished(..) => &[
            (Answer::Cancel, "Вернуться", "Go back"),
            (Answer::Drop, "Закрыть", "Close"),
        ],
        Question::RunMacro(_) => &[
            (Answer::Cancel, "Отмена", "Cancel"),
            (Answer::Open, "Запустить", "Run"),
        ],
        Question::DiscardDraft(_) => &[
            (Answer::Cancel, "Отмена", "Cancel"),
            (Answer::Drop, "Удалить черновик", "Delete draft"),
        ],
        Question::DeleteTemplate(_) => &[
            (Answer::Cancel, "Отмена", "Cancel"),
            (Answer::Drop, "Удалить", "Delete"),
        ],
        Question::Unlock { .. } => &[
            (Answer::Password(String::new()), "Открыть", "Open"),
            (Answer::Cancel, "Отмена", "Cancel"),
        ],
        Question::Protect(id) if window.tab(*id).is_some_and(is_locked) => &[
            (
                Answer::Password(String::new()),
                "Сменить пароль",
                "Change password",
            ),
            (Answer::Drop, "Снять пароль", "Remove password"),
            (Answer::Cancel, "Отмена", "Cancel"),
        ],
        Question::Protect(_) => &[
            (
                Answer::Password(String::new()),
                "Поставить пароль",
                "Set password",
            ),
            (Answer::Cancel, "Отмена", "Cancel"),
        ],
        Question::Link(_) => &[
            (Answer::Open, "Открыть", "Open"),
            (Answer::CopyLink, "Скопировать адрес", "Copy address"),
            (Answer::Cancel, "Отмена", "Cancel"),
        ],
    };
    let mut answer = None;
    let frame = egui::Frame::popup(ui.style()).inner_margin(18.0);
    let modal = Modal::new(Id::unique("question")).frame(frame);
    let shown = modal.show(ui.ctx(), |ui| {
        ui.set_max_width(440.0);
        ui.label(RichText::new(&title).size(17.0).strong());
        ui.add_space(6.0);
        ui.add(egui::Label::new(&text).wrap());
        let entry = match question {
            Question::Unlock { .. } => Some(false),
            Question::Protect(_) => Some(true),
            _ => None,
        };
        let entry = entry.map(|is_new| {
            ui.add_space(10.0);
            passwords::fields(ui, kit, is_new)
        });
        if let Some(entry) = &entry
            && entry.is_entered
        {
            answer = entry.password.clone().map(Answer::Password);
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            for (index, (choice, russian, english)) in buttons.iter().cloned().enumerate() {
                let button = egui::Button::new(language.pick(russian, english));
                let choice = match (choice, &entry) {
                    (Answer::Password(_), Some(entry)) => {
                        entry.password.clone().map(Answer::Password)
                    }
                    (choice, _) => Some(choice),
                };
                let button = ui.add_enabled(choice.is_some(), button);
                let is_fresh = ui.memory(|memory| memory.focused().is_none());
                if index == 0 && is_fresh && entry.is_none() {
                    button.request_focus();
                }
                if button.clicked() {
                    answer = choice;
                }
            }
        });
    });
    let escape = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    if answer.is_none() && (escape || shown.should_close()) {
        answer = Some(Answer::Cancel);
    }
    if answer.is_some() {
        passwords::forget(ui.ctx());
    }
    answer
}

/// Сообщение внизу окна. Ошибка остаётся, пока её не закроют.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub text: String,
    pub is_error: bool,
    /// Отказ правке. Следующая удачная правка его снимает.
    pub is_refusal: bool,
    /// Время кадра, после которого сообщение исчезает.
    pub until: Option<f64>,
}

impl Notice {
    /// Не истекло ли время показа. Заодно назначает кадр, в котором оно истечёт.
    pub fn is_fresh(&self, ctx: &egui::Context) -> bool {
        let Some(until) = self.until else {
            return true;
        };
        let left = until - ctx.input(|input| input.time);
        if left <= 0.0 {
            return false;
        }
        ctx.request_repaint_after(Duration::from_secs_f64(left));
        true
    }
}

/// `false` — сообщение закрыто.
pub fn notice(ui: &mut Ui, kit: &Kit, notice: &Notice) -> bool {
    let mut is_open = true;
    let (icon, color) = match notice.is_error {
        true => (Icon::Warning, kit.colors.error),
        false => (Icon::Check, kit.colors.success),
    };
    ui.horizontal(|ui| {
        let (mark, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
        ro_view_kit::paint_icon(ui.painter(), mark, icon, color);
        let width = ui.available_width() - 40.0;
        ui.allocate_ui(egui::vec2(width, 20.0), |ui| {
            ui.set_width(width);
            ui.add(egui::Label::new(&notice.text).wrap());
        });
        let title = kit.language.pick("Закрыть сообщение", "Dismiss");
        is_open = !icon_button(ui, Icon::Close, title, true).clicked();
    });
    is_open
}

/// Первая буква прописная, в конце точка: причины хранятся без них.
pub fn sentence(reason: &str) -> String {
    let mut symbols = reason.trim().chars();
    let first = symbols.next().into_iter().flat_map(char::to_uppercase);
    let mut text: String = first.chain(symbols).collect();
    if !text.ends_with(['.', '!', '?', '…']) {
        text.push('.');
    }
    text
}

/// Текст неожиданной остановки фоновой работы.
pub fn broken(language: Language, work: &str) -> String {
    tr!(
        language,
        "Внутренняя ошибка, действие «{work}» не выполнено. Документы не изменились.",
        "Internal error: “{work}” was not completed. The documents are unchanged."
    )
}

#[cfg(test)]
mod tests {
    use super::sentence;

    #[test]
    fn reasons_become_sentences() {
        assert_eq!(sentence("файл изменён"), "Файл изменён.");
        assert_eq!(sentence("Готово!"), "Готово!");
        assert_eq!(sentence("ошибка\n"), "Ошибка.");
    }
}
