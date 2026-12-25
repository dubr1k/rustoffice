//! Полоса поиска и замены.

use egui::{Context, Id, Key, Modifiers, Ui};
use ro_i18n::{plural, tr};
use ro_shell::find::{Match, selected};
use ro_shell::{Tab, Target};
use ro_view_kit::{Icon, Kit, icon_button};

use crate::request::Request;

#[derive(Default)]
pub struct Finder {
    pub query: String,
    with: String,
    is_ready: bool,
    /// Документ и запрос, для которых собран список.
    known: Option<(Target, String)>,
    /// Запрос, который сейчас выполняется в фоне.
    pub asked: Option<(Target, String)>,
    places: Vec<Match>,
    /// Совпадение, к которому нужно перейти, когда придёт новый список.
    next: Option<usize>,
    /// Поля запроса и замены.
    fields: [Option<Id>; 2],
}

impl Finder {
    /// Переносит фокус в поле поиска, даже если полоса уже открыта.
    pub fn focus(&mut self) {
        self.is_ready = false;
    }

    /// Набирают ли сейчас запрос или замену.
    pub fn is_used(&self, ctx: &Context) -> bool {
        let focused = ctx.memory(|memory| memory.focused());
        focused.is_some() && self.fields.contains(&focused)
    }

    /// Что нужно искать в фоне. Одновременно выполняется один поиск.
    pub fn wanted(&mut self, tab: &Tab) -> Option<(Target, String)> {
        let key = (tab.target(), self.query.clone());
        if self.known.as_ref() == Some(&key) || self.asked.is_some() {
            return None;
        }
        self.asked = Some(key.clone());
        Some(key)
    }

    /// Принимает найденное. Возвращает совпадение, которое нужно показать.
    pub fn found(&mut self, target: Target, query: String, places: Vec<Match>) -> Option<Match> {
        self.asked = None;
        let is_new = self.known.as_ref().is_none_or(|(_, old)| *old != query);
        self.known = Some((target, query));
        self.places = places;
        let next = self.next.take().or(is_new.then_some(0))?;
        self.places.get(next).or(self.places.first()).cloned()
    }

    /// `false` — полоса закрыта.
    pub fn show(&mut self, ui: &mut Ui, kit: &Kit, tab: &Tab, output: &mut Vec<Request>) -> bool {
        let language = kit.language;
        let mut is_open = true;
        let editable = tab.document.read_only().is_none()
            && tab.document.kind() != ro_documents::DocumentKind::Pdf;
        let stacked = editable && ui.available_width() < 920.;
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(34.0);
            let hint = language.pick("Найти", "Find");
            let width = if stacked {
                (ui.available_width() - 280.).clamp(130., 320.)
            } else {
                (ui.available_width() * 0.22).clamp(120., 260.)
            };
            let field = ro_view_kit::singleline(&mut self.query);
            let field = ui
                .add(field.hint_text(hint).desired_width(width))
                .accessible_name(hint);
            self.fields = [Some(field.id), None];
            if !self.is_ready {
                field.request_focus();
                self.is_ready = true;
            }
            let is_current = self
                .known
                .as_ref()
                .is_some_and(|(target, query)| *target == tab.target() && *query == self.query);
            let now = match is_current {
                true => selected(&tab.document, &self.places),
                false => None,
            };
            let enter = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            let is_back = ui.input(|input| input.modifiers.shift);
            if enter {
                field.request_focus();
                self.step(now, if is_back { -1 } else { 1 }, output);
            }
            let has = is_current && !self.places.is_empty();
            let previous = language.pick("Предыдущее совпадение", "Previous match");
            if icon_button(ui, Icon::ChevronUp, previous, has).clicked() {
                self.step(now, -1, output);
            }
            let next = language.pick("Следующее совпадение", "Next match");
            if icon_button(ui, Icon::ChevronDown, next, has).clicked() {
                self.step(now, 1, output);
            }
            let count = self.places.len();
            let status = match (is_current && !self.query.is_empty(), now) {
                (false, _) => String::new(),
                (true, Some(index)) => {
                    let index = index + 1;
                    tr!(language, "{index} из {count}", "{index} of {count}")
                }
                (true, None) if count == 0 => language.pick("Не найдено", "Not found").to_owned(),
                (true, None) => {
                    let russian = ["совпадение", "совпадения", "совпадений"];
                    let word = plural(language, count as u64, russian, ["match", "matches"]);
                    format!("{count} {word}")
                }
            };
            // В строке с переносом пустая подпись возвращает курсор к левому краю.
            // Отводим счётчику постоянное место и на время фонового поиска.
            ui.add_sized([132., 28.], egui::Label::new(status).truncate());
            if editable {
                if stacked {
                    ui.end_row();
                } else {
                    ui.separator();
                }
                let hint = language.pick("Заменить на", "Replace with");
                let field = ro_view_kit::singleline(&mut self.with);
                let field = ui
                    .add(field.hint_text(hint).desired_width(width))
                    .accessible_name(hint);
                self.fields[1] = Some(field.id);
                let one = ui.add_enabled(
                    has && now.is_some(),
                    egui::Button::new(language.pick("Заменить", "Replace")),
                );
                if one.clicked()
                    && let Some(index) = now
                {
                    // После правки на этом месте окажется следующее совпадение.
                    self.next = Some(index);
                    self.replace(vec![self.places[index].clone()], output);
                }
                let all = egui::Button::new(language.pick("Заменить все", "Replace all"));
                if ui.add_enabled(has, all).clicked() {
                    self.replace(self.places.clone(), output);
                }
            }
            let title = language.pick("Закрыть поиск", "Close search");
            let escape = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
            if icon_button(ui, Icon::Close, title, true).clicked() || escape {
                output.push(Request::FocusDocument);
                is_open = false;
            }
        });
        is_open
    }

    fn step(&self, now: Option<usize>, step: isize, output: &mut Vec<Request>) {
        let count = self.places.len() as isize;
        if count == 0 {
            return;
        }
        let next = match now {
            Some(index) => (index as isize + step).rem_euclid(count),
            None => 0,
        };
        output.push(Request::Select(self.places[next as usize].clone()));
    }

    fn replace(&self, places: Vec<Match>, output: &mut Vec<Request>) {
        output.push(Request::Replace {
            places,
            needle: self.query.clone(),
            with: self.with.clone(),
        });
    }
}
