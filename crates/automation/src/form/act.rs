//! Действия пользователя превращаются в события, на которые отвечает код.
//!
//! Одно действие — это очередь шагов: уход из прежнего элемента, приход в
//! новый, перемена значения и щелчок. Обработчик может прервать её на середине.

use std::collections::VecDeque;
use std::rc::Rc;

use ro_basic::value::{Object, Value};
use ro_basic::{Event, News};
use ro_macros::ControlKind;

use super::Forms;
use super::pane::{Act, Deed};
use super::thing::{Handle, Place, Verdict};

/// Больше знаков за раз — это вставка, а не набор.
const MAX_TYPED: usize = 32;

pub(super) enum Step {
    News(News),
    /// Остальное пропадает, если обработчик отказался.
    Gate(Rc<Verdict>),
    Focus(usize, Option<usize>),
    /// Записать связанную ячейку.
    Store(usize, usize),
    Set(usize, usize, Change),
}

/// Новое значение элемента.
pub(super) enum Change {
    /// Начало, набранные знаки после обработчиков и конец текста.
    Typed(String, Vec<Rc<Verdict>>, String),
    Text(String),
    Mark(&'static str),
    Rows(Vec<usize>),
    Position(i32),
}

impl Forms {
    /// Раскладывает действие на шаги. Действие, которое опоздало, пропадает.
    pub(super) fn act(&mut self, deed: Deed) {
        self.seen = deed.number;
        self.is_changed = true;
        self.levels.push(VecDeque::new());
        let is_open = self.panes.get(deed.pane).is_some_and(|own| own.is_shown);
        if !is_open || !self.is_reachable(deed.pane) {
            return;
        }
        let steps = self.steps(deed.pane, deed.act);
        if let Some(level) = self.levels.last_mut() {
            level.extend(steps);
        }
    }

    /// Не закрыта ли форма другой, которая требует ответа раньше.
    fn is_reachable(&self, pane: usize) -> bool {
        let place = |id: usize| self.order.iter().position(|own| *own == id);
        let top = self.order.iter().rposition(|own| {
            let own = &self.panes[*own];
            own.is_shown && own.is_modal
        });
        top.is_none_or(|top| place(pane).is_some_and(|own| own >= top))
    }

    fn steps(&self, pane: usize, act: Act) -> Vec<Step> {
        let own = &self.panes[pane];
        let kind = |at: usize| own.items.get(at).map(|own| own.control.kind);
        let target = match &act {
            Act::Press(at) | Act::DoublePress(at) => *at,
            Act::Type(at, _)
            | Act::Choose(at, _)
            | Act::Turn(at, _)
            | Act::Page(at, _)
            | Act::Focus(at)
            | Act::Key(at, ..) => Some(*at),
            Act::Close => None,
        };
        if target.is_some_and(|at| !own.is_live(at)) {
            return Vec::new();
        }
        // Запертый элемент видно, но значение у него прежнее.
        let is_locked = target.is_some_and(|at| own.items[at].control.is_locked);
        let mut steps = match target {
            Some(at) if !matches!(act, Act::Key(..)) => self.enter(pane, at),
            _ => Vec::new(),
        };
        let event = |at, name, given| Step::News(News::Event(self.event(pane, at, name, given)));
        match act {
            Act::Close => steps.push(Step::News(News::Closing(self.window(pane)))),
            Act::Focus(_) => {}
            Act::Press(at) => match at.and_then(|at| Some((at, kind(at)?))) {
                Some((
                    at,
                    ControlKind::CheckBox | ControlKind::ToggleButton | ControlKind::OptionButton,
                )) if !is_locked => {
                    let is_option = kind(at) == Some(ControlKind::OptionButton);
                    let mark = match own.items[at].is_on() {
                        Some(true) if !is_option => "0",
                        _ => "1",
                    };
                    if own.items[at].control.value != mark {
                        steps.push(Step::Set(pane, at, Change::Mark(mark)));
                    }
                }
                _ => steps.push(event(at, "click", Vec::new())),
            },
            Act::DoublePress(at) => {
                let (_, given) = cancel();
                steps.push(event(at, "dblclick", vec![given]));
            }
            Act::Key(at, code, shift) => {
                let given = vec![key(code).1, Value::Integer(shift as i16)];
                steps.push(event(Some(at), "keydown", given));
            }
            _ if is_locked => {}
            Act::Type(at, text) => self.typed(pane, at, text, &mut steps),
            Act::Choose(at, rows) => {
                let count = own.items[at].rows.len();
                let mut rows: Vec<usize> = rows.into_iter().filter(|row| *row < count).collect();
                rows.sort_unstable();
                rows.dedup();
                if !own.items[at].control.is_multiple {
                    rows.truncate(1);
                }
                if own.items[at].chosen != rows {
                    steps.push(Step::Set(pane, at, Change::Rows(rows)));
                } else {
                    steps.push(event(Some(at), "click", Vec::new()));
                }
            }
            Act::Turn(at, position) => {
                let own = &own.items[at].control;
                if kind(at) == Some(ControlKind::SpinButton) {
                    let name = match position > own.position {
                        true => "spinup",
                        false => "spindown",
                    };
                    steps.push(event(Some(at), name, Vec::new()));
                }
                if position != own.position {
                    steps.push(Step::Set(pane, at, Change::Position(position)));
                }
            }
            Act::Page(at, index) => {
                let position = i32::try_from(index).unwrap_or_default();
                if position != own.items[at].control.position {
                    steps.push(Step::Set(pane, at, Change::Position(position)));
                }
            }
        }
        steps
    }

    /// Уход из прежнего элемента и приход в новый.
    fn enter(&self, pane: usize, to: usize) -> Vec<Step> {
        let own = &self.panes[pane];
        let takes_focus = !matches!(
            own.items[to].control.kind,
            ControlKind::Label | ControlKind::Image | ControlKind::Frame | ControlKind::Unknown
        );
        if own.focus == Some(to) || !takes_focus {
            return Vec::new();
        }
        let mut steps = Vec::new();
        let event = |at, name, given| Step::News(News::Event(self.event(pane, at, name, given)));
        if let Some(from) = own.focus.filter(|from| own.is_live(*from)) {
            if self.touched == Some((pane, from)) {
                let (verdict, given) = cancel();
                steps.push(event(Some(from), "beforeupdate", vec![given]));
                steps.push(Step::Gate(verdict));
                steps.push(Step::Store(pane, from));
                steps.push(event(Some(from), "afterupdate", Vec::new()));
            }
            let (verdict, given) = cancel();
            steps.push(event(Some(from), "exit", vec![given]));
            steps.push(Step::Gate(verdict));
        }
        steps.push(Step::Focus(pane, Some(to)));
        steps.push(event(Some(to), "enter", Vec::new()));
        steps
    }

    /// Набранное проходит через `KeyPress` по знаку.
    fn typed(&self, pane: usize, at: usize, text: String, steps: &mut Vec<Step>) {
        let own = &self.panes[pane].items[at];
        let before = &own.control.value;
        if *before == text || own.control.is_strict {
            return;
        }
        let same = |(one, two): &(char, char)| one == two;
        let head = before.chars().zip(text.chars()).take_while(same).count();
        let (old, new) = (before.chars().count(), text.chars().count());
        let tail = before.chars().rev().zip(text.chars().rev());
        let tail = tail.take(old.min(new) - head).take_while(same).count();
        let typed: Vec<char> = text.chars().skip(head).take(new - head - tail).collect();
        if typed.is_empty() || typed.len() > MAX_TYPED {
            return steps.push(Step::Set(pane, at, Change::Text(text)));
        }
        let mut keys = Vec::new();
        for letter in typed {
            let code = i32::try_from(u32::from(letter)).unwrap_or_default();
            let (verdict, given) = key(code);
            let event = self.event(pane, Some(at), "keypress", vec![given]);
            steps.push(Step::News(News::Event(event)));
            keys.push(verdict);
        }
        let start = text.chars().take(head).collect();
        let end = text.chars().skip(new - tail).collect();
        steps.push(Step::Set(pane, at, Change::Typed(start, keys, end)));
    }

    /// Меняет значение по действию пользователя. Возвращает события.
    pub(super) fn apply(&mut self, pane: usize, at: usize, change: Change) -> Vec<Step> {
        let mut events: Vec<(usize, &'static str, Vec<Value>)> = vec![(at, "change", Vec::new())];
        let rivals = self.panes[pane].rivals(at);
        let own = &mut self.panes[pane].items[at];
        let kind = own.control.kind;
        match change {
            Change::Typed(start, keys, end) => {
                let codes = keys.iter().map(|own| own.number());
                let letters = codes.filter_map(|own| char::from_u32(u32::try_from(own).ok()?));
                // Нулевой код — обработчик знак не пропустил.
                let letters = letters.filter(|own| *own != '\0');
                let text: String = start.chars().chain(letters).chain(end.chars()).collect();
                let text = limited(text, own.control.limit);
                if text == own.control.value {
                    return Vec::new();
                }
                own.write(text);
            }
            Change::Text(text) => {
                let text = limited(text, own.control.limit);
                if text == own.control.value {
                    return Vec::new();
                }
                own.write(text);
            }
            Change::Mark(mark) => {
                own.control.value = mark.to_owned();
                if kind == ControlKind::OptionButton {
                    for other in rivals {
                        self.panes[pane].items[other].control.value = "0".to_owned();
                        events.push((other, "change", Vec::new()));
                    }
                }
                events.push((at, "click", Vec::new()));
            }
            Change::Rows(rows) => {
                match rows.as_slice() {
                    [] | [_] => own.choose(rows.first().copied()),
                    _ => own.chosen = rows,
                }
                if !own.control.is_multiple {
                    events.push((at, "click", Vec::new()));
                }
            }
            Change::Position(position) => {
                own.control.position = match own.control.range {
                    Some([one, two]) => position.clamp(one.min(two), one.max(two)),
                    None => position,
                };
                if matches!(kind, ControlKind::MultiPage | ControlKind::TabStrip) {
                    events.push((at, "click", vec![Value::Long(position)]));
                }
            }
        }
        self.touched = Some((pane, at));
        let events = events.into_iter().map(|(at, name, given)| {
            Step::News(News::Event(self.event(pane, Some(at), name, given)))
        });
        let mut steps: Vec<Step> = events.collect();
        // Флажки и списки отдают значение связанной ячейке сразу.
        if !matches!(kind, ControlKind::TextBox | ControlKind::ComboBox) {
            steps.insert(0, Step::Store(pane, at));
        }
        steps
    }

    pub(super) fn event(
        &self,
        pane: usize,
        at: Option<usize>,
        name: &'static str,
        given: Vec<Value>,
    ) -> Event {
        let owner = self.window(pane);
        let (prefix, source) = match at {
            Some(at) => {
                let own = &self.panes[pane].items[at].control;
                let source = self.handle(pane, Place::Item(at));
                (own.name.to_lowercase(), Rc::new(source) as Rc<_>)
            }
            None => ("userform".to_owned(), Rc::clone(&owner)),
        };
        Event {
            owner,
            prefix,
            source,
            name,
            given,
        }
    }

    pub(super) fn window(&self, pane: usize) -> Rc<dyn ro_basic::value::Foreign> {
        Rc::new(Handle {
            pane,
            place: Place::Window,
            class: "UserForm",
        })
    }
}

fn limited(text: String, limit: u32) -> String {
    match limit {
        0 => text,
        limit => text.chars().take(limit as usize).collect(),
    }
}

fn shared(own: Verdict) -> (Rc<Verdict>, Value) {
    let own = Rc::new(own);
    let given: Rc<dyn ro_basic::value::Foreign> = Rc::clone(&own) as Rc<_>;
    (own, Value::Object(Object::Foreign(given)))
}

fn cancel() -> (Rc<Verdict>, Value) {
    shared(Verdict::cancel())
}

fn key(code: i32) -> (Rc<Verdict>, Value) {
    shared(Verdict::key(code))
}
