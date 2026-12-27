//! Полоса правописания: ошибки по порядку, подсказки и личный словарь.

use egui::{Button, Key, Modifiers, Ui};
use ro_i18n::tr;
use ro_markdown::code::Issue;
use ro_shell::find::Match;
use ro_shell::spelling::Mistake;
use ro_shell::{Tab, Target};
use ro_view_kit::{Icon, Kit, icon_button};

use crate::request::Request;

/// Документ с ревизией и набор своих слов, для которых собран список.
pub type Subject = (Target, u64);

/// Подсказок на полосе. Остальные варианты набирают в поле.
const HINTS: usize = 4;

#[derive(Default)]
pub struct Proofer {
    known: Option<Subject>,
    asked: Option<Subject>,
    mistakes: Vec<Mistake>,
    issue: Option<Issue>,
    dictionary: crate::words::Dictionary,
    /// Номер показанной ошибки. После правки на этом месте оказывается
    /// следующая.
    at: usize,
    /// Перейти к ошибке, когда придёт новый список. Пока пользователь сам
    /// правит документ, курсор остаётся у него.
    is_steady: bool,
    /// Полоса только что открыта и ещё не получила клавиатуру.
    is_ready: bool,
    /// Замена, набранная вручную, и слово, для которого её набирают.
    with: (String, String),
}

impl Proofer {
    /// Что нужно проверить в фоне. Одновременно идёт одна проверка.
    pub fn wanted(&mut self, tab: &Tab, version: u64) -> Option<Subject> {
        let key = (tab.target(), version);
        if self.known == Some(key) || self.asked.is_some() {
            return None;
        }
        self.asked = Some(key);
        Some(key)
    }

    /// Принимает ошибки. Возвращает ту, которую нужно показать.
    pub fn found(
        &mut self,
        key: Subject,
        mistakes: Vec<Mistake>,
        issue: Option<Issue>,
    ) -> Option<Mistake> {
        self.asked = None;
        let is_same = |old: &Subject| old.0.tab == key.0.tab;
        if !self.known.as_ref().is_some_and(is_same) {
            self.at = 0;
        }
        self.known = Some(key);
        self.mistakes = mistakes;
        self.issue = issue;
        if self.at >= self.mistakes.len() {
            self.at = 0;
        }
        let is_wanted = !std::mem::replace(&mut self.is_steady, true);
        self.mistakes.get(self.at).filter(|_| is_wanted).cloned()
    }

    /// Правка с полосы: после неё показывается следующая ошибка.
    fn send(&mut self, request: Request, output: &mut Vec<Request>) {
        self.is_steady = false;
        output.push(request);
    }

    fn step(&mut self, step: isize, output: &mut Vec<Request>) {
        let count = self.mistakes.len() as isize;
        if count > 0 {
            self.at = (self.at as isize + step).rem_euclid(count) as usize;
            let place = self.mistakes[self.at].place.clone();
            output.push(Request::Select(place));
        }
    }

    /// `false` — полоса закрыта.
    pub fn show(&mut self, ui: &mut Ui, kit: &Kit, tab: &Tab, output: &mut Vec<Request>) -> bool {
        let language = kit.language;
        let mut is_open = true;
        let is_current = self.known == Some((tab.target(), kit.proof.version));
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(34.0);
            if let Some(Issue {
                line,
                offset,
                expected,
            }) = self.issue.filter(|_| is_current)
            {
                let message = match expected {
                    Some(end) => tr!(
                        language,
                        "Строка {line} · ожидается {end}",
                        "Line {line} · expected {end}"
                    ),
                    None => tr!(
                        language,
                        "Строка {line} · лишняя скобка",
                        "Line {line} · extra bracket"
                    ),
                };
                if ui
                    .button(egui::RichText::new(message).color(kit.colors.error))
                    .clicked()
                {
                    output.push(Request::Select(Match::Source(offset..offset + 1)));
                    output.push(Request::FocusDocument);
                }
                ui.separator();
            }
            match self.mistakes.get(self.at).cloned() {
                _ if !is_current => {
                    ui.spinner();
                    ui.label(language.pick("Проверка…", "Checking…"));
                }
                None if matches!(tab.document, ro_documents::OpenDocument::Pdf(_)) => {
                    ui.label(language.pick(
                        "В доступном тексте ошибок нет. Для сканов требуется распознавание.",
                        "No mistakes in available text. Scans require OCR.",
                    ));
                }
                None => {
                    ui.label(language.pick("Опечаток нет", "No spelling mistakes"));
                }
                Some(mistake) => {
                    self.mistake(ui, kit, tab, &mistake, output);
                }
            }
            ui.toggle_value(
                &mut self.dictionary.visible,
                language.pick("Словарь", "Dictionary"),
            );
            let title = language.pick("Закрыть проверку", "Close the check");
            let escape = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
            if icon_button(ui, Icon::Close, title, true).clicked() || escape {
                output.push(Request::FocusDocument);
                is_open = false;
            }
        });
        if self.dictionary.visible {
            self.dictionary.show(ui, kit, output);
        }
        is_open
    }

    fn mistake(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        tab: &Tab,
        mistake: &Mistake,
        output: &mut Vec<Request>,
    ) {
        let language = kit.language;
        let word = &mistake.word;
        let previous = language.pick("Предыдущая ошибка", "Previous mistake");
        if icon_button(ui, Icon::ChevronUp, previous, true).clicked() {
            self.step(-1, output);
        }
        let next = language.pick("Следующая ошибка", "Next mistake");
        let next = icon_button(ui, Icon::ChevronDown, next, true);
        if !std::mem::replace(&mut self.is_ready, true) {
            next.request_focus();
        }
        if next.clicked() {
            self.step(1, output);
        }
        let (index, count) = (self.at + 1, self.mistakes.len());
        ui.label(tr!(language, "{index} из {count}", "{index} of {count}"));
        ui.colored_label(kit.colors.error, egui::RichText::new(word).strong());
        ui.separator();
        let mut with = None;
        if matches!(mistake.place, ro_shell::find::Match::Page(..))
            || tab.document.read_only().is_some()
        {
            let hints = kit.proof.suggest(word);
            if !hints.is_empty() {
                ui.label(hints[..hints.len().min(HINTS)].join(", "));
            }
            ui.weak(language.pick("Без автозамены", "Suggestions only"));
            ui.separator();
        } else {
            for hint in kit.proof.suggest(word).iter().take(HINTS) {
                if ui.button(hint).clicked() {
                    with = Some(hint.clone());
                }
            }
            if self.with.0 != *word {
                self.with = (word.clone(), word.clone());
            }
            let hint = language.pick("Заменить на", "Replace with");
            let field = ro_view_kit::singleline(&mut self.with.1).desired_width(140.0);
            let field = ui.add(field.hint_text(hint)).accessible_name(hint);
            let is_new = self.with.1 != *word;
            let enter = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            let one = Button::new(language.pick("Заменить", "Replace"));
            if ui.add_enabled(is_new, one).clicked() || (enter && is_new) {
                with = Some(self.with.1.clone());
            }
            // В исходном коде даже обычная строка может быть частью протокола.
            // Каждую замену в таком файле подтверждают отдельно.
            let code = matches!(&tab.document, ro_documents::OpenDocument::Markdown(opened)
                if matches!(opened.session.model().syntax(), ro_markdown::Syntax::Code(lang)
                    if lang != ro_markdown::CodeLanguage::Plain));
            if !code {
                let all = Button::new(language.pick("Заменить все", "Replace all"));
                if ui.add_enabled(is_new, all).clicked() {
                    let same = self.mistakes.iter().filter(|other| other.word == *word);
                    let places = same.map(|other| other.place.clone()).collect();
                    let request = Request::Correct {
                        places,
                        word: word.clone(),
                        with: self.with.1.clone(),
                    };
                    self.send(request, output);
                }
            }
            ui.separator();
        }
        if let Some(with) = with {
            let request = Request::Correct {
                places: vec![mistake.place.clone()],
                word: word.clone(),
                with,
            };
            self.send(request, output);
        }
        if ui.button(language.pick("Пропускать", "Ignore")).clicked() {
            self.send(Request::SkipWord(word.clone()), output);
        }
        if ui
            .button(language.pick("В словарь", "Add to dictionary"))
            .clicked()
        {
            self.send(Request::LearnWord(word.clone()), output);
        }
    }
}
