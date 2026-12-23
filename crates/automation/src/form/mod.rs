//! Формы VBA: окна с элементами, которые открывает код.
//!
//! Здесь живёт состояние форм. Рисует их окно программы: оно получает вид
//! целиком и присылает действия. Файл с формой при этом не меняется.

mod act;
mod items;
mod list;
mod members;
mod pane;
mod thing;

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

use ro_basic::value::{Foreign, Object, Value};
use ro_basic::{Event, Fault, Given, Locale, News};
use ro_macros::{ControlKind, Project};

use crate::suite::{Suite, Switches};
use act::Step;
pub use pane::{Act, Deed, Item, Pane, Shown};
use thing::{Handle, Place, Verdict};

pub(crate) struct Forms {
    project: Arc<Project>,
    locale: Locale,
    /// Номер окна — место в списке, поэтому закрытые остаются.
    panes: Vec<Pane>,
    /// Показанные окна снизу вверх.
    order: Vec<usize>,
    /// Шаги действий. Действие в форме, которую открыл обработчик, начинает
    /// свою очередь: прежняя ждёт его конца.
    levels: Vec<VecDeque<Step>>,
    /// События, которые вызвал сам код.
    news: VecDeque<News>,
    /// Элемент, который пользователь изменил и ещё не покинул.
    touched: Option<(usize, usize)>,
    seen: u64,
    is_changed: bool,
    /// Свойства, которые программа хранит, но не показывает.
    switches: HashMap<(usize, Option<usize>), Switches>,
}

/// Объект библиотеки форм, а не документа.
pub(crate) fn is_own(object: &Rc<dyn Foreign>) -> bool {
    handle(object).is_some() || verdict(object).is_some()
}

fn handle(object: &Rc<dyn Foreign>) -> Option<&Handle> {
    let own: &dyn std::any::Any = &**object;
    own.downcast_ref()
}

fn verdict(object: &Rc<dyn Foreign>) -> Option<&Verdict> {
    let own: &dyn std::any::Any = &**object;
    own.downcast_ref()
}

impl Forms {
    pub fn new(project: Arc<Project>, locale: Locale) -> Self {
        Self {
            project,
            locale,
            panes: Vec::new(),
            order: Vec::new(),
            levels: Vec::new(),
            news: VecDeque::new(),
            touched: None,
            seen: 0,
            is_changed: false,
            switches: HashMap::new(),
        }
    }

    /// Новое окно формы. Списки и значения из ячеек встают сразу.
    pub fn create(
        &mut self,
        name: &str,
        suite: &mut dyn Suite,
    ) -> Result<Option<Rc<dyn Foreign>>, Fault> {
        let form = self.project.module(name).and_then(|own| own.form.as_ref());
        let Some(form) = form else {
            return Ok(None);
        };
        let pane = self.panes.len();
        self.panes.push(Pane::new(name, form));
        for at in 0..self.panes[pane].items.len() {
            self.fill(pane, at, suite)?;
        }
        Ok(Some(self.window(pane)))
    }

    /// Есть ли у окна такой элемент или свойство.
    pub fn has_member(&self, face: &Rc<dyn Foreign>, name: &str) -> bool {
        let pane = handle(face).and_then(|own| self.panes.get(own.pane));
        let has_item = pane.is_some_and(|own| own.find(name).is_some());
        has_item || members::is_known(name)
    }

    pub fn is_shown(&self, face: &Rc<dyn Foreign>) -> bool {
        let pane = handle(face).and_then(|own| self.panes.get(own.pane));
        pane.is_some_and(|own| own.is_shown)
    }

    pub fn has_shown(&self) -> bool {
        self.panes.iter().any(|own| own.is_shown)
    }

    /// Вид открытых форм, если он изменился с прошлого раза.
    pub fn changes(&mut self) -> Option<Arc<Shown>> {
        if !std::mem::take(&mut self.is_changed) {
            return None;
        }
        let shown = self.order.iter().filter(|own| self.panes[**own].is_shown);
        Some(Arc::new(Shown {
            panes: shown.map(|own| (*own, self.panes[*own].clone())).collect(),
            seen: self.seen,
        }))
    }

    pub fn attend(&mut self, deed: Deed) {
        self.act(deed);
    }

    /// Следующее событие последнего действия.
    pub fn acted(&mut self, suite: &mut dyn Suite) -> Result<Option<News>, Fault> {
        loop {
            let Some(level) = self.levels.last_mut() else {
                return Ok(None);
            };
            match level.pop_front() {
                None => {
                    self.levels.pop();
                    return Ok(None);
                }
                Some(Step::News(own)) => return Ok(Some(own)),
                Some(Step::Gate(own)) => {
                    if own.number() != 0 {
                        level.clear();
                        // Окно могло уже показать ввод в другом элементе.
                        self.is_changed = true;
                    }
                }
                Some(Step::Focus(pane, at)) => {
                    self.panes[pane].focus = at;
                    self.touched = None;
                    self.is_changed = true;
                }
                Some(Step::Store(pane, at)) => self.store(pane, at, suite)?,
                Some(Step::Set(pane, at, change)) => {
                    self.is_changed = true;
                    let steps = self.apply(pane, at, change);
                    if let Some(level) = self.levels.last_mut() {
                        for step in steps.into_iter().rev() {
                            level.push_front(step);
                        }
                    }
                }
            }
        }
    }

    /// Обработчик действия закончился ошибкой: остальное действие пропадает.
    pub fn dismiss(&mut self) {
        self.levels.pop();
    }

    /// Событие, которое вызвал код.
    pub fn news(&mut self) -> Option<News> {
        self.news.pop_front()
    }

    fn notify(&mut self, event: Event) {
        self.news.push_back(News::Event(event));
    }

    pub fn call(
        &mut self,
        object: &Rc<dyn Foreign>,
        member: &str,
        given: &[Given],
        suite: &mut dyn Suite,
    ) -> Result<Value, Fault> {
        if let Some(own) = verdict(object) {
            return match member {
                "" | "value" => Ok(own.get()),
                _ => Err(Fault::MEMBER.about(member)),
            };
        }
        let own = handle(object).ok_or(Fault::TYPE)?.clone();
        match own.place {
            Place::Window => self.of_window(own.pane, member, given),
            Place::Controls(parent) => self.of_controls(own.pane, parent, member, given),
            Place::Item(at) => self.of_item((own.pane, at), member, given, suite),
            Place::Pages(at) => self.of_pages(own.pane, at, member, given),
            Place::Tabs(at) => self.of_tabs(own.pane, at, member, given),
            Place::Tab(at, index) => self.of_tab(own.pane, at, index, member),
            Place::Font(at) => self.of_font(own.pane, at, member),
        }
    }

    pub fn set(
        &mut self,
        object: &Rc<dyn Foreign>,
        member: &str,
        given: &[Given],
        value: &Value,
        suite: &mut dyn Suite,
    ) -> Result<(), Fault> {
        if let Some(own) = verdict(object) {
            return match member {
                "" | "value" => {
                    own.set(value.clone());
                    Ok(())
                }
                _ => Err(Fault::MEMBER.about(member)),
            };
        }
        let own = handle(object).ok_or(Fault::TYPE)?.clone();
        // Значением может быть диапазон: берётся то, что в нём.
        let value = &plain(value, suite)?;
        self.is_changed = true;
        match own.place {
            Place::Window => self.set_window(own.pane, member, value),
            Place::Item(at) => self.set_item((own.pane, at), member, given, value, suite),
            Place::Tab(at, index) => self.set_tab(own.pane, at, index, member, value),
            Place::Font(at) => self.set_font(own.pane, at, member, value),
            Place::Controls(_) | Place::Pages(_) | Place::Tabs(_) => {
                Err(Fault::MEMBER.about(member))
            }
        }
    }

    pub fn items(&self, object: &Rc<dyn Foreign>) -> Result<Vec<Value>, Fault> {
        let own = handle(object).ok_or(Fault::MEMBER)?;
        let pane = &self.panes[own.pane];
        match own.place {
            Place::Controls(parent) => Ok(self
                .within(own.pane, parent)
                .into_iter()
                .map(|at| self.value(own.pane, Place::Item(at)))
                .collect()),
            Place::Pages(at) => {
                let pages = pane.inside(Some(at)).map(|(page, _)| page);
                Ok(pages
                    .map(|page| self.value(own.pane, Place::Item(page)))
                    .collect())
            }
            Place::Tabs(at) => {
                let count = pane.items[at].control.tabs.len();
                Ok((0..count)
                    .map(|index| self.value(own.pane, Place::Tab(at, index)))
                    .collect())
            }
            _ => Err(Fault::MEMBER),
        }
    }

    /// Элементы окна вместе с вложенными, как их перечисляет `Controls`.
    fn within(&self, pane: usize, parent: Option<usize>) -> Vec<usize> {
        let own = &self.panes[pane];
        let is_inside = |mut at: usize| {
            loop {
                match own.items[at].parent {
                    own if own == parent => return true,
                    Some(next) if next < at => at = next,
                    _ => return false,
                }
            }
        };
        let all = own.items.iter().enumerate();
        // Страницы набора в `Controls` не входят.
        let all = all.filter(|(_, own)| !own.is_gone && own.control.kind != ControlKind::Page);
        let all = all.map(|(at, _)| at);
        all.filter(|at| is_inside(*at)).collect()
    }

    fn handle(&self, pane: usize, place: Place) -> Handle {
        let class = match place {
            Place::Window => "UserForm",
            Place::Controls(_) => "Controls",
            Place::Item(at) => self.panes[pane].items[at].control.kind.id(),
            Place::Pages(_) => "Pages",
            Place::Tabs(_) => "Tabs",
            Place::Tab(..) => "Tab",
            Place::Font(_) => "NewFont",
        };
        Handle { pane, place, class }
    }

    fn value(&self, pane: usize, place: Place) -> Value {
        Value::object(self.handle(pane, place))
    }
}

/// Значение вместо объекта документа.
fn plain(value: &Value, suite: &mut dyn Suite) -> Result<Value, Fault> {
    match value {
        Value::Object(Object::Foreign(own)) if !is_own(own) => suite.call(own, "value", &[]),
        other => Ok(other.clone()),
    }
}
