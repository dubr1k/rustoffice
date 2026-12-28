//! Всплывающие панели с полями, флажками и вложенными списками.
//!
//! Обычное `egui::Popup::menu` рассчитано на плоский список команд: оно снимает
//! рамки кнопок и флажков через `menu_style` и занимает единственный слот
//! `Memory::popups`, поэтому любой вложенный `ComboBox` или палитра цветов
//! сразу закрывает родительскую панель. Здесь состояние открытой панели хранится
//! отдельно от `Memory::popups`, стиль элементов остаётся панельным, а дочерние
//! меню и списки поднимаются поверх панели.

use egui::{
    Align, Context, Frame, Id, Key, Layout, Margin, Modifiers, Order, Popup, PopupCloseBehavior,
    PopupKind, Response, Ui,
};

#[derive(Clone, Copy)]
struct ActivePopover {
    id: Id,
    last_pass: u64,
    had_child: bool,
}

fn slot() -> Id {
    Id::unique("ro-active-popover")
}

fn current(ctx: &Context) -> Option<ActivePopover> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<ActivePopover>(slot()))
        .filter(|active| active.last_pass + 1 >= pass)
}

/// Открыта ли сейчас какая-либо всплывающая панель с полями.
pub(crate) fn is_any_open(ctx: &Context) -> bool {
    current(ctx).is_some()
}

/// Открыта ли всплывающая панель с данным идентификатором.
pub(crate) fn is_open(ctx: &Context, id: Id) -> bool {
    current(ctx).is_some_and(|active| active.id == id)
}

/// Открывает указанную панель, закрывая прежнюю и открытые подменю.
pub(crate) fn open(ctx: &Context, id: Id) {
    Popup::close_all(ctx);
    let last_pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        d.insert_temp(
            slot(),
            ActivePopover {
                id,
                last_pass,
                had_child: false,
            },
        );
    });
}

/// Закрывает активную всплывающую панель и её дочерние меню.
pub(crate) fn close(ctx: &Context) {
    Popup::close_all(ctx);
    ctx.data_mut(|d| d.remove::<ActivePopover>(slot()));
}

/// Показывает всплывающую панель, переключаемую нажатием на `button`.
pub(crate) fn show<R>(
    ui: &mut Ui,
    button: &Response,
    width: Option<f32>,
    body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let id = Popup::default_response_id(button);
    show_id(ui, button, id, width, body)
}

/// То же с явно заданным идентификатором панели.
pub(crate) fn show_id<R>(
    ui: &mut Ui,
    button: &Response,
    id: Id,
    width: Option<f32>,
    body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let ctx = ui.ctx();
    let active = current(ctx).filter(|active| active.id == id);
    let was_open = active.is_some();
    let press_id = id.with("ro-popover-press-while-open");
    if !button.enabled() {
        if was_open {
            ctx.data_mut(|d| d.remove::<bool>(press_id));
            close(ctx);
        }
        return None;
    }
    if button.clicked() {
        ctx.data_mut(|d| d.remove::<bool>(press_id));
        if was_open {
            close(ctx);
            return None;
        }
        open(ctx, id);
    } else if !was_open {
        return None;
    }

    let had_child_popup = active.is_some_and(|a| a.had_child);
    let (any_pressed, any_click, interact_pos, escape_pressed) = ctx.input(|i| {
        (
            i.pointer.any_pressed(),
            i.pointer.any_click(),
            i.pointer.interact_pos(),
            i.key_pressed(Key::Escape),
        )
    });
    let press_started_while_open = if !was_open {
        ctx.data_mut(|d| d.remove::<bool>(press_id));
        false
    } else if any_pressed {
        ctx.data_mut(|d| d.insert_temp(press_id, true));
        true
    } else {
        ctx.data(|d| d.get_temp::<bool>(press_id)).unwrap_or(false)
    };
    let before_layers = ctx.memory(|m| m.areas().visible_layer_ids());
    let mut dummy_open = true;

    let frame = Frame::popup(ui.style())
        .fill(ui.visuals().panel_fill)
        .inner_margin(Margin::symmetric(10, 8));
    // Вложенный ComboBox или Popup::menu может открыться в этом же кадре прямо
    // поверх точки клика, из-за чего штатный CloseOnClickOutside в egui считает
    // клик «внешним» по layer_id_at(pos) и закрывает панель. Проверяем геометрию
    // самой панели и наличие дочернего меню с прошлого кадра явно.
    let mut popup = Popup::from_response(button)
        .id(id)
        .kind(PopupKind::Popup)
        .open_bool(&mut dummy_open)
        .frame(frame)
        .layout(Layout::top_down(Align::Min))
        .close_behavior(PopupCloseBehavior::IgnoreClicks);
    if let Some(w) = width {
        popup = popup.width(w);
    }

    let mut popover_layer = None;
    let shown = popup.show(|ui| {
        popover_layer = Some(ui.layer_id());
        if let Some(w) = width {
            ui.set_width(w);
        }
        body(ui)
    });

    // Клик внутри панели поднимает её Area в конец Order::Foreground после того,
    // как вложенный ComboBox или Popup::menu уже создал свой слой. Возвращаем
    // все дочерние слои Foreground поверх панели в исходном порядке.
    if let Some(parent) = popover_layer {
        let children: Vec<_> = ctx.memory(|m| {
            m.layer_ids()
                .filter(|layer| {
                    layer.order == Order::Foreground
                        && *layer != parent
                        && (m.areas().is_visible(layer) || !before_layers.contains(layer))
                })
                .collect()
        });
        for child in children {
            ctx.move_to_top(child);
        }
    }

    let explicit_close = shown
        .as_ref()
        .is_some_and(|inner| inner.response.should_close() && !escape_pressed);
    let clicked_outside = !had_child_popup
        && press_started_while_open
        && any_click
        && shown.as_ref().is_some_and(|inner| {
            interact_pos
                .is_some_and(|pos| !inner.response.rect.contains(pos) && !button.rect.contains(pos))
        });
    let closed_by_escape = escape_pressed && !had_child_popup;
    let should_close = explicit_close || clicked_outside || closed_by_escape;

    if !should_close {
        let last_pass = ctx.cumulative_pass_nr();
        let had_child = Popup::is_any_open(ctx);
        ctx.data_mut(|d| {
            d.insert_temp(
                slot(),
                ActivePopover {
                    id,
                    last_pass,
                    had_child,
                },
            );
        });
    } else {
        ctx.data_mut(|d| d.remove::<bool>(press_id));
        if closed_by_escape {
            ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Escape);
            });
        }
        // Не вызываем Popup::close_all, если клик пришёлся в кнопку обычного
        // Popup::menu на панели команд и только что открыл его.
        ctx.data_mut(|d| {
            if d.get_temp::<ActivePopover>(slot())
                .is_some_and(|active| active.id == id)
            {
                d.remove::<ActivePopover>(slot());
            }
        });
    }

    shown.map(|inner| inner.inner)
}
