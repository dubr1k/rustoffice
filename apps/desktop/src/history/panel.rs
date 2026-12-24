//! Боковая панель работает рядом с документом. Сравнение и подтверждение
//! действий открываются отдельно, когда пользователь выбрал версию.
use std::time::{SystemTime, UNIX_EPOCH};

use egui::{
    Align, Align2, Button, Context, Id, Label, Layout, Modal, Rect, RichText, ScrollArea, Sense,
    Ui, vec2,
};
use ro_documents::local_seconds;
use ro_i18n::{Language, tr};
use ro_shell::{Command, TabId};
use ro_view_kit::{Icon, Kit, icon_button, paint_icon};

use super::{Choice, History, Wish};
use crate::{app::App, request::Request};

impl App {
    pub(crate) fn versions_panel(&mut self, ui: &mut Ui, output: &mut Vec<Request>) {
        let kit = &self.shared.kit;
        let l = kit.language;
        let Some(history) = &mut self.history else {
            return;
        };
        ui.horizontal(|ui| {
            ui.strong(l.pick("История версий", "Version history"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let close = l.pick("Закрыть историю версий", "Close version history");
                if icon_button(ui, Icon::Close, close, true).clicked() {
                    output.push(Command::Versions.into());
                }
            });
        });
        ui.separator();
        let recording = self.shared.settings.keeps_versions;
        let available = self.versions.is_some();
        ScrollArea::vertical()
            .id_salt("timeline")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.);
                ui.add(Label::new(RichText::new(&history.title).strong()).truncate())
                    .on_hover_text(&history.title);
                if history.path.is_none() {
                    ui.label(l.pick(
                        "Сначала сохраните документ. Тогда здесь появятся его версии.",
                        "Save this document first to start its history.",
                    ));
                    if ui
                        .button(l.pick("Сохранить документ…", "Save document…"))
                        .clicked()
                    {
                        output.push(Command::Save.into());
                    }
                } else if !available {
                    ui.label(l.pick(
                        "Хранилище версий недоступно.",
                        "Version storage is unavailable.",
                    ));
                } else {
                    let dirty = history.saved.is_none();
                    ui.colored_label(
                        if dirty {
                            kit.colors.warning
                        } else {
                            kit.colors.success
                        },
                        if dirty {
                            l.pick("Есть несохранённые правки", "Unsaved edits")
                        } else {
                            l.pick("Файл сохранён", "File saved")
                        },
                    );
                    ui.add_space(6.);
                    let save = l.pick("Сохранить версию", "Save version");
                    let button = Button::new(
                        RichText::new(save)
                            .color(ui.visuals().hyperlink_color)
                            .strong(),
                    )
                    .fill(ui.visuals().selection.bg_fill)
                    .min_size(vec2(ui.available_width(), 32.));
                    if ui
                        .add(button)
                        .on_hover_text(l.pick(
                            "Дайте название текущему варианту. Файл на диске не изменится.",
                            "Name your current work without changing the file on disk.",
                        ))
                        .clicked()
                    {
                        history.pending = Some(Wish::Name);
                    }
                    ui.add_space(6.);
                    history.timeline(ui, kit, recording);
                }
                ui.add_space(4.);
                ui.separator();
                if ui
                    .button(l.pick("Правки с открытия", "Edits since opening"))
                    .clicked()
                {
                    history.chosen = Some(Choice::Journal);
                    history.pending = Some(Wish::Expand);
                }
                if ui
                    .button(l.pick("Сравнить с файлом…", "Compare with a file…"))
                    .clicked()
                {
                    history.pending = Some(Wish::PickFile);
                }
                if available {
                    let mut on = recording;
                    let label = l.pick(
                        "Сохранять версии автоматически",
                        "Keep versions automatically",
                    );
                    if ui
                        .checkbox(&mut on, label)
                        .on_hover_text(l.pick(
                            "При сохранении любого документа на этом компьютере.",
                            "When saving any document on this computer.",
                        ))
                        .changed()
                    {
                        history.pending = Some(Wish::Record(on));
                    }
                }
            });
    }
}

impl History {
    pub(crate) fn is_modal(&self) -> bool {
        self.expanded || self.naming || self.confirm.is_some()
    }

    pub(crate) fn follows(&self, id: TabId) -> bool {
        self.tab == id && !self.is_modal()
    }

    fn timeline(&mut self, ui: &mut Ui, kit: &Kit, recording: bool) {
        let l = kit.language;
        let Some(all) = &self.versions else {
            ui.spinner();
            return;
        };
        if all.is_empty() {
            ui.weak(if recording {
                l.pick(
                    "Версий пока нет. Они появятся при сохранении файла.",
                    "No versions yet. Save the file to add one.",
                )
            } else {
                l.pick(
                    "Версий пока нет. Сохраните первую версию с названием.",
                    "No versions yet. Save a named version to start.",
                )
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.named_only, false, l.pick("Все", "All"));
            ui.selectable_value(&mut self.named_only, true, l.pick("С названием", "Named"));
        });
        let offset = ro_host::utc_offset_minutes();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let today = local_seconds(now, offset);
        let current_index = all
            .iter()
            .position(|v| self.saved.as_ref() == Some(&v.revision));
        let mut day = String::new();
        for (index, version) in all.iter().enumerate() {
            if self.named_only && version.name.is_none() {
                continue;
            }
            let stamp = local_seconds(version.saved_at, offset);
            let (date, time) = stamp.split_once(' ').unwrap_or((&stamp, ""));
            if date != day {
                day = date.to_owned();
                ui.add_space(6.);
                ui.weak(if today.starts_with(date) {
                    l.pick("Сегодня", "Today")
                } else {
                    date
                });
            }
            let current = current_index == Some(index);
            let selected = matches!(&self.chosen, Some(Choice::Version(v)) if version == v);
            let title = version.name.as_deref().unwrap_or_else(|| {
                if current {
                    l.pick("Текущая версия", "Current version")
                } else {
                    l.pick("Сохранённая версия", "Saved version")
                }
            });
            let subtitle = if current && version.name.is_some() {
                tr!(l, "{time} · Текущая версия", "{time} · Current version")
            } else {
                let n = all.len() - index;
                tr!(l, "{time} · Версия {n}", "{time} · Version {n}")
            };
            let icon = if version.name.is_some() {
                Icon::Star
            } else if current {
                Icon::Check
            } else {
                Icon::History
            };
            let clicked = ui
                .push_id(index, |ui| row(ui, kit, icon, title, &subtitle, selected))
                .inner;
            if clicked {
                self.chosen = Some(Choice::Version(version.clone()));
            }
            if selected {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(l.pick("Сравнить", "Compare")).clicked() {
                        self.pending = Some(Wish::Expand);
                    }
                    if ui.button(l.pick("Открыть копию", "Open a copy")).clicked() {
                        self.pending = Some(Wish::OpenCopy);
                    }
                    if !self.is_read_only
                        && !current
                        && ui.button(l.pick("Восстановить…", "Restore…")).clicked()
                    {
                        self.pending = Some(Wish::Restore);
                    }
                });
                ui.add_space(5.);
            }
        }
        if day.is_empty() {
            ui.weak(l.pick("Пока нет версий с названием.", "No named versions yet."));
        }
    }

    pub(super) fn name_dialog(&mut self, ctx: &Context, l: Language) -> Option<Wish> {
        let mut accept = false;
        let mut cancel = false;
        let modal = Modal::new(Id::unique("name-version")).show(ctx, |ui| {
            ui.set_width(362_f32.min(ctx.content_rect().width() - 52.));
            ui.heading(l.pick("Сохранить версию", "Save version"));
            ui.add(Label::new(&self.title).truncate());
            ui.add_space(6.);
            let title = l.pick("Название версии", "Version name");
            ui.label(title);
            let hint = l.pick("Например, «До правок»", "e.g. Before edits");
            let field = ro_view_kit::singleline(&mut self.name)
                .hint_text(hint)
                .desired_width(ui.available_width());
            let response = ui.add(field).accessible_name(title);
            if self.name.is_empty()
                && !response.lost_focus()
                && ctx.memory(|m| m.focused().is_none())
            {
                response.request_focus();
            }
            ui.weak(l.pick(
                "Вариант останется в истории на этом компьютере. Сам файл не изменится.",
                "This version stays in local history. The file itself will not change.",
            ));
            ui.add_space(6.);
            ui.horizontal(|ui| {
                let enabled = !self.name.trim().is_empty();
                let button = Button::new(l.pick("Сохранить", "Save"));
                accept = ui.add_enabled(enabled, button).clicked()
                    || enabled
                        && response.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                cancel = ui.button(l.pick("Отмена", "Cancel")).clicked();
            });
        });
        if cancel || modal.should_close() {
            self.naming = false;
            self.name.clear();
            return None;
        }
        accept.then_some(Wish::Keep)
    }
}

fn row(ui: &mut Ui, kit: &Kit, icon: Icon, title: &str, subtitle: &str, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 54.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::accesskit::Role::Button,
            true,
            selected,
            format!("{title}, {subtitle}"),
        )
    });
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let c = kit.colors;
        let mid = rect.left_center() + vec2(19., 0.);
        if selected || response.hovered() || response.has_focus() {
            p.rect_filled(rect, 7., if selected { c.selection } else { c.hover });
        }
        if response.has_focus() {
            p.rect_stroke(
                rect,
                7.,
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        let ink = if selected {
            ui.visuals().hyperlink_color
        } else {
            c.text
        };
        paint_icon(p, Rect::from_center_size(mid, vec2(18., 18.)), icon, ink);
        let labels = p.with_clip_rect(rect.shrink(5.));
        labels.text(
            mid + vec2(18., -10.),
            Align2::LEFT_CENTER,
            title,
            ro_view_kit::control_font(ui, 14.),
            ink,
        );
        labels.text(
            mid + vec2(18., 10.),
            Align2::LEFT_CENTER,
            subtitle,
            ro_view_kit::control_font(ui, 12.),
            c.weak,
        );
    }
    response.on_hover_text(title).clicked()
}
