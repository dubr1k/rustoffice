//! Выбор установленного агента и явный запуск для одной вкладки.
mod brief;
mod composer;
mod welcome;

use super::{
    activity::Activity,
    run::{Connection, direct},
};
use crate::views::View;
use egui::{
    Align, Align2, FontId, Layout, Popup, Response, RichText, ScrollArea, Sense, Ui, UiBuilder,
    vec2,
};
use ro_host::harness::{self, Harness};
use ro_i18n::Language;
use ro_shell::Tab;
use ro_view_kit::{Icon, Kit, icon_button};
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(super) enum Action {
    Launch(Harness),
    Presentation(super::Presentation),
    Stop,
    Share,
    Close,
}

#[derive(Default, PartialEq)]
pub(super) enum Tray {
    #[default]
    Chat,
    Connection,
    Confirm,
    Presentation(Box<brief::Brief>),
}

#[derive(Default)]
pub(super) struct Chooser {
    pub shown: bool,
    pending: Option<Receiver<Vec<Harness>>>,
    list: Option<Vec<Harness>>,
}

// Всплывающее меню egui начинает с темы окна, а не с темы родительской панели.
fn chat_menu(button: &Response, kit: &Kit) -> Popup<'static> {
    let popup = Popup::menu(button);
    if kit.colors.border == kit.colors.text {
        return popup;
    }
    popup.style(|style: &mut egui::Style| {
        style.visuals = super::chat_visuals();
        egui::menu::menu_style(style);
    })
}

impl Chooser {
    fn refresh(&mut self, ui: &Ui) {
        let ctx = ui.ctx().clone();
        let (send, recv) = mpsc::channel();
        self.pending = Some(recv);
        std::thread::spawn(move || {
            let _ = send.send(harness::discover());
            ctx.request_repaint();
        });
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        preferred: &mut Option<String>,
        connection: Option<Connection>,
        activity: &mut Activity,
        shared: bool,
        tab: &Tab,
        view: Option<&View>,
    ) -> Option<Action> {
        let l = kit.language;
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(list) => {
                    self.list = Some(list);
                    self.pending = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.list = Some(Vec::new());
                    self.pending = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        } else if self.list.is_none() {
            self.refresh(ui);
        }
        let area = ui.available_rect_before_wrap();
        ui.spacing_mut().item_spacing = vec2(6., 6.);
        let busy = activity.run.is_some();
        let list = self.list.as_deref().unwrap_or_default();
        let mut agent = match activity.agent {
            Some(id) => list.iter().find(|a| a.id == id),
            None => {
                let initial = list
                    .iter()
                    .find(|a| Some(a.id) == preferred.as_deref())
                    .or_else(|| list.first());
                activity.agent = initial.map(|a| a.id);
                initial
            }
        };
        let mut action = None;
        let mut refresh = false;
        let header = area.with_max_y(area.top() + 53.).shrink2(vec2(10., 0.));
        let mut head = ui.new_child(
            UiBuilder::new()
                .max_rect(header)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let new = l.pick("Новый чат", "New chat");
        let title = agent
            .filter(|a| activity.chat.belongs_to(a))
            .map_or(new, |a| a.name);
        let (rect, picker) =
            head.allocate_exact_size(vec2((header.width() - 108.).max(80.), 36.), Sense::click());
        picker.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::accesskit::Role::Button,
                !busy,
                l.pick("Выбрать агента", "Choose agent"),
            )
        });
        if picker.hovered() || picker.has_focus() {
            head.painter()
                .rect_filled(rect, 7., head.visuals().widgets.hovered.weak_bg_fill);
        }
        if let Some(agent) = agent {
            super::icons::paint(&head, agent.id, rect.left_center() + vec2(16., 0.));
        } else {
            ro_view_kit::paint_icon(
                head.painter(),
                egui::Rect::from_center_size(rect.left_center() + vec2(16., 0.), vec2(18., 18.)),
                Icon::Assistant,
                head.visuals().text_color(),
            );
        }
        let painter = head
            .painter()
            .with_clip_rect(rect.with_max_x(rect.right() - 20.));
        let text = painter.text(
            rect.left_center() + vec2(39., 0.),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(15.),
            head.visuals().text_color(),
        );
        if !busy {
            let arrow = egui::Rect::from_center_size(
                egui::pos2((text.right() + 13.).min(rect.right() - 8.), rect.center().y),
                vec2(12., 12.),
            );
            ro_view_kit::paint_icon(
                head.painter(),
                arrow,
                Icon::ChevronDown,
                head.visuals().weak_text_color(),
            );
            chat_menu(&picker, kit).show(|ui| {
                ui.set_width((area.width() - 36.).clamp(196., 350.));
                ui.strong(l.pick("Установленные агенты", "Installed agents"));
                ScrollArea::vertical().max_height(388.).show(ui, |ui| {
                    for a in list {
                        if row(ui, a, agent.is_some_and(|current| current.id == a.id)).clicked() {
                            *preferred = Some(a.id.into());
                            activity.agent = Some(a.id);
                            agent = Some(a);
                            if !matches!(activity.tray, Tray::Presentation(_)) {
                                activity.tray = Tray::Chat;
                            }
                            ui.close();
                        }
                    }
                });
                if ui.button(l.pick("Обновить", "Refresh")).clicked() {
                    refresh = true;
                    ui.close();
                }
            });
        }
        head.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(
                ui,
                Icon::Close,
                l.pick("Закрыть помощника", "Close assistant"),
                true,
            )
            .clicked()
            {
                action = Some(Action::Close);
            }
            let menu = icon_button(ui, Icon::Dots, l.pick("Меню чата", "Chat menu"), true);
            chat_menu(&menu, kit).show(|ui| {
                if !busy
                    && agent.is_some()
                    && !matches!(activity.tray, Tray::Presentation(_))
                    && ui
                        .button(l.pick("Создать презентацию", "Create presentation"))
                        .clicked()
                {
                    activity.tray = Tray::Presentation(Box::default());
                    ui.close();
                }
                if ui.button(l.pick("Модели", "Models")).clicked() {
                    self.shown = false;
                    activity.tray = Tray::Chat;
                    ui.close();
                }
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(
                            l.pick("Подключить вручную (MCP)", "Connect manually (MCP)"),
                        ),
                    )
                    .clicked()
                {
                    activity.tray = Tray::Connection;
                    ui.close();
                }
            });
            if icon_button(ui, Icon::Plus, new, !busy).clicked() {
                activity.reset();
            }
        });
        ui.painter().hline(
            area.x_range(),
            header.bottom(),
            ui.visuals().widgets.noninteractive.bg_stroke,
        );
        let mut body = area.shrink2(vec2(12., 0.)).with_min_y(header.bottom() + 6.);
        if shared {
            let mut status = ui.new_child(
                UiBuilder::new()
                    .max_rect(body.with_max_y(body.top() + 28.))
                    .layout(Layout::left_to_right(Align::Center)),
            );
            status.weak(l.pick("Доступ открыт", "Tab shared"));
            status.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .small_button(l.pick("Закрыть доступ", "Revoke access"))
                    .on_hover_text(l.pick(
                        "Остановит чат, очистит историю и отклонит ожидающие правки.",
                        "Stops the chat, clears history and rejects pending edits.",
                    ))
                    .clicked()
                {
                    action = Some(Action::Share);
                }
            });
            body.min.y += 34.;
        }
        let input = ui.make_persistent_id("agent task");
        if activity.tray == Tray::Chat
            && connection.is_some()
            && let Some(agent) = agent
        {
            let bottom = body.bottom() - 12.;
            let top = (bottom - 138.).max(body.top());
            let mut dock = ui.new_child(
                UiBuilder::new()
                    .id_salt("compose")
                    .max_rect(body.with_min_y(top).with_max_y(bottom)),
            );
            if composer::show(&mut dock, kit, activity, tab, view, agent, input) {
                if busy {
                    action = Some(Action::Stop);
                } else if !shared || !direct(agent) || !activity.chat.belongs_to(agent) {
                    activity.tray = Tray::Confirm;
                } else {
                    action = Some(Action::Launch(agent.clone()));
                }
            }
            body.max.y = (top - 8.).max(body.top());
        }
        let mut body_ui = ui.new_child(UiBuilder::new().id_salt("body").max_rect(body));
        body_ui.shrink_clip_rect(body);
        let chat =
            activity.tray == Tray::Chat && agent.is_some_and(|a| activity.chat.belongs_to(a));
        ScrollArea::vertical()
            .id_salt(("messages", chat, std::mem::discriminant(&activity.tray)))
            .auto_shrink([false, false])
            .min_scrolled_height(0.)
            .stick_to_bottom(chat)
            .show(&mut body_ui, |ui| {
                if activity.tray != Tray::Chat {
                    if ui.button(l.pick("Назад в чат", "Back to chat")).clicked() {
                        activity.tray = Tray::Chat;
                        return;
                    }
                    ui.add_space(12.);
                }
                let Some(cx) = connection.as_ref() else {
                    ui.label(l.pick("Не найден сервер MCP", "MCP server unavailable"));
                    return;
                };
                if activity.tray == Tray::Connection || agent.is_none() {
                    if agent.is_none() && self.pending.is_some() {
                        ui.spinner();
                        return;
                    }
                    if agent.is_none() && !list.is_empty() {
                        ui.label(l.pick(
                            "Прежний агент недоступен. Выберите другого в заголовке.",
                            "The previous agent is unavailable. Choose another in the header.",
                        ));
                        return;
                    }
                    if agent.is_none() {
                        ui.label(l.pick(
                            "Установленные агенты не найдены.",
                            "No installed agents found.",
                        ));
                    }
                    let config = cx.config(agent.map_or("", |a| a.id));
                    ui.add(egui::Label::new(RichText::new(&config).monospace().size(12.)).wrap());
                    if ui
                        .button(l.pick("Скопировать настройки", "Copy configuration"))
                        .clicked()
                    {
                        ui.ctx().copy_text(config);
                    }
                    if !shared {
                        notice(ui, l);
                        if ui
                            .button(l.pick("Открыть доступ к вкладке", "Share this tab"))
                            .clicked()
                        {
                            activity.tray = Tray::Chat;
                            action = Some(Action::Share);
                        }
                    }
                    return;
                }
                let agent = agent.unwrap();
                if let Tray::Presentation(brief) = &mut activity.tray {
                    if let Some(presentation) = brief.show(ui, l, agent.id) {
                        activity.tray = Tray::Chat;
                        action = Some(Action::Presentation(presentation));
                    }
                    return;
                }
                if activity.tray == Tray::Confirm {
                    ui.strong(agent.name);
                    if direct(agent)
                        && activity.chat.owner().is_some()
                        && !activity.chat.belongs_to(agent)
                    {
                        ui.label(l.pick(
                            "С другим агентом начнётся новый чат.",
                            "Changing agents starts a new chat.",
                        ));
                    }
                    notice(ui, l);
                    let label = if shared {
                        format!("{} {}", l.pick("Запустить", "Launch"), agent.name)
                    } else {
                        l.pick("Дать доступ и запустить", "Share tab and launch")
                            .to_owned()
                    };
                    if ui.button(label).clicked() {
                        activity.tray = Tray::Chat;
                        action = Some(Action::Launch(agent.clone()));
                    }
                    ui.add(egui::Label::new(&activity.task).wrap().selectable(true));
                    return;
                }
                if !activity.reply.is_empty() {
                    ui.add(egui::Label::new(&activity.reply).wrap().selectable(true));
                }
                if !direct(agent) && !busy {
                    ui.label(l.pick(
                        "Вставьте задание в окно агента после запуска.",
                        "Paste the task into the agent after launch.",
                    ));
                    if ui
                        .add_enabled(
                            !activity.task.trim().is_empty(),
                            egui::Button::new(l.pick("Скопировать задание", "Copy task")),
                        )
                        .clicked()
                    {
                        let focus =
                            super::chat::Focus::new(&tab.document, view, activity.whole_document);
                        ui.ctx()
                            .copy_text(cx.handoff(l, activity.task.trim(), &focus));
                    }
                }
                if !chat && !busy {
                    if welcome::show(ui, kit, tab, &mut activity.task, input, body.height()) {
                        activity.tray = Tray::Presentation(Box::default());
                    }
                } else {
                    activity.chat.show(ui, l, &activity.progress);
                }
                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(l.pick("Агент работает…", "Agent is working…"));
                    });
                }
                activity.show(ui, l);
            });
        if refresh {
            self.refresh(ui);
        }
        ui.advance_cursor_after_rect(area);
        action
    }
}

fn notice(ui: &mut Ui, l: Language) {
    ui.add(egui::Label::new(l.pick(
        "Фокус не ограничивает доступ. Локальные агенты смогут читать всю вкладку с несохранёнными правками. Агент и его провайдер могут сохранять данные. Правки утверждаете вы.",
        "Focus is not an access limit. Local agents can read the entire tab, including unsaved edits. Agents and providers may retain data. You approve edits.",
    )).wrap());
}

fn row(ui: &mut Ui, agent: &Harness, selected: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::accesskit::Role::Button, true, selected, agent.name)
    });
    let vis = ui.style().interact_selectable(&r, selected);
    let p = ui.painter();
    p.rect_filled(rect, 7., vis.weak_bg_fill);
    if r.has_focus() || selected {
        p.rect_stroke(
            rect,
            7.,
            ui.visuals().selection.stroke,
            egui::StrokeKind::Inside,
        );
    }
    super::icons::paint(ui, agent.id, rect.left_center() + vec2(20., 0.));
    p.text(
        rect.left_center() + vec2(42., 0.),
        Align2::LEFT_CENTER,
        agent.name,
        FontId::proportional(14.),
        vis.text_color(),
    );
    if selected {
        let icon = Icon::Check;
        ro_view_kit::paint_icon(
            p,
            egui::Rect::from_center_size(rect.right_center() - vec2(17., 0.), vec2(16., 16.)),
            icon,
            vis.text_color(),
        );
    }
    r.on_hover_text(agent.path.display().to_string())
}

#[cfg(test)]
mod tests;
