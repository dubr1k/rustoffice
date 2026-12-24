//! Открытые формы макроса: рисует их и собирает действия пользователя.
//!
//! Вид формы хранит макрос. Окно показывает свою копию и сразу меняет в ней
//! набранный текст, чтобы ввод не ждал ответа. Новый вид принимается, когда
//! макрос учёл все отправленные действия.

mod keys;
mod lists;
mod widgets;

use crate::buttons::pill;
use std::collections::HashMap;
use std::sync::Arc;

use egui::{Context, Id, Modal, RichText, ScrollArea, Sense, Ui, Visuals, vec2};
use ro_automation::{Act, Deed, Pane, Shown};
use ro_i18n::tr;
use ro_macros::ControlKind;
use ro_view_kit::{Kit, SCREEN_PER_POINT, rgb};

use super::form::{MAX_SIDE, SURFACE};
use widgets::Board;

/// Что видно на экране.
#[derive(Default)]
pub(super) struct Live {
    /// Вид, который прислал макрос последним.
    known: Option<Arc<Shown>>,
    view: Shown,
    /// Номер последнего отправленного действия.
    sent: u64,
    /// Элемент, которому пора отдать ввод.
    wants: Option<(usize, usize)>,
}

/// Итог кадра.
#[derive(Default)]
pub(super) struct Done {
    pub deeds: Vec<Deed>,
    pub is_stopped: bool,
}

fn side(own: f64) -> f32 {
    own.clamp(40.0, MAX_SIDE) as f32 * SCREEN_PER_POINT
}

impl Live {
    /// Принимает новый вид. `false` — открытых форм нет.
    pub fn update(&mut self, shown: Option<Arc<Shown>>) -> bool {
        let Some(shown) = shown else {
            return false;
        };
        let is_new = !(self.known.as_ref()).is_some_and(|own| Arc::ptr_eq(own, &shown));
        let numbers = |own: &Shown| own.panes.iter().map(|own| own.0).collect::<Vec<_>>();
        // Закрытая форма исчезает, даже если макрос учёл ещё не всё.
        let is_other = numbers(&shown) != numbers(&self.view);
        if is_new && (shown.seen >= self.sent || is_other) {
            self.view = Shown::clone(&shown);
            self.known = Some(shown);
            let top = self.view.panes.last();
            self.wants = top.and_then(|(id, pane)| {
                let focus = pane.focus.or_else(|| first(pane))?;
                Some((*id, focus))
            });
        }
        !self.view.panes.is_empty()
    }

    /// Макрос ещё не ответил на отправленное.
    pub fn is_busy(&self) -> bool {
        self.view.seen < self.sent
    }

    /// Рисует формы снизу вверх. `is_covered` — сверху стоит окно сообщения.
    pub fn show(
        &mut self,
        ctx: &Context,
        kit: &Kit,
        name: &str,
        is_waiting: bool,
        is_covered: bool,
    ) -> Done {
        let mut done = Done::default();
        let top = self.view.panes.len().saturating_sub(1);
        let mut acts = Vec::new();
        for (level, (id, pane)) in self.view.panes.iter_mut().enumerate() {
            let is_top = level == top && !is_covered;
            let modal = Modal::new(Id::unique(("macro-form", *id)));
            let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(10.0);
            let shown = modal.frame(frame).show(ctx, |ui| {
                done.is_stopped |= heading(ui, kit, name, is_waiting);
                let mut own = Vec::new();
                let mut ids = HashMap::new();
                window(ui, kit, (*id, pane), &mut own, &mut ids);
                if is_top {
                    self.wants = self.wants.filter(|(known, at)| {
                        // Элемента могло уже не быть.
                        known == id && *at < pane.items.len()
                    });
                    let wanted = self.wants.take().and_then(|(_, at)| ids.get(&at));
                    if let Some(own) = wanted {
                        ui.memory_mut(|memory| memory.request_focus(*own));
                    }
                    keys::take(ui, pane, &ids, &mut own);
                }
                own
            });
            acts.extend(shown.inner.into_iter().map(|act| (*id, act)));
        }
        done.deeds = acts
            .into_iter()
            .map(|(pane, act)| {
                self.sent += 1;
                Deed {
                    number: self.sent,
                    pane,
                    act,
                }
            })
            .collect();
        done
    }
}

/// С какого элемента начинается ввод.
fn first(pane: &Pane) -> Option<usize> {
    let all = pane.items.iter().enumerate();
    let all = all.filter(|(at, own)| {
        let is_input = !matches!(
            own.control.kind,
            ControlKind::Label
                | ControlKind::Image
                | ControlKind::Frame
                | ControlKind::Page
                | ControlKind::Unknown
        );
        is_input && own.parent.is_none() && pane.is_live(*at)
    });
    all.min_by_key(|(_, own)| own.control.tab_index)
        .map(|(at, _)| at)
}

/// Чьё это окно и как остановить макрос: иначе форму можно принять за окно
/// программы.
fn heading(ui: &mut Ui, kit: &Kit, name: &str, is_waiting: bool) -> bool {
    let language = kit.language;
    let row = ui.horizontal(|ui| {
        let text = tr!(language, "Макрос {name}", "Macro {name}");
        ui.label(RichText::new(text).weak().small());
        if is_waiting {
            ui.spinner();
        }
        let stop = language.pick("Остановить", "Stop");
        ui.add(pill(stop)).clicked()
    });
    row.inner
}

fn window(
    ui: &mut Ui,
    kit: &Kit,
    (id, pane): (usize, &mut Pane),
    acts: &mut Vec<Act>,
    ids: &mut HashMap<usize, Id>,
) {
    let size = vec2(side(pane.width), side(pane.height));
    ui.horizontal(|ui| {
        ui.set_width(size.x.max(120.0).min(ui.available_width()));
        ui.label(RichText::new(&pane.caption).strong());
        let close = egui::Layout::right_to_left(egui::Align::Center);
        ui.with_layout(close, |ui| {
            let title = kit.language.pick("Закрыть форму", "Close the form");
            if ro_view_kit::icon_button(ui, ro_view_kit::Icon::Close, title, true).clicked() {
                acts.push(Act::Close);
            }
        });
    });
    let screen = ui.ctx().content_rect().size() - vec2(60.0, 140.0);
    let area = ScrollArea::both()
        .max_width(screen.x.max(120.0))
        .max_height(screen.y.max(120.0));
    area.show(ui, |ui| {
        // Форма рисуется обычными цветами Windows и от темы окна не зависит.
        ui.style_mut().visuals = Visuals::light();
        ui.style_mut().override_font_id =
            Some(ro_view_kit::control_font(ui, 8.25 * SCREEN_PER_POINT));
        ui.spacing_mut().button_padding = vec2(3.0, 0.0);
        ui.spacing_mut().interact_size = vec2(0.0, 0.0);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::CLICK);
        ui.painter()
            .rect_filled(rect, 0.0, pane.background.map_or(SURFACE, rgb));
        if response.double_clicked() {
            acts.push(Act::DoublePress(None));
        } else if response.clicked() {
            acts.push(Act::Press(None));
        }
        let mut board = Board {
            id,
            pane,
            acts,
            ids,
        };
        board.inside(ui, None, rect);
    });
}
