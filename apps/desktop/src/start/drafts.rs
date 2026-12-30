//! Черновики прошлых запусков. Выбор сохраняется при сворачивании списка.
use crate::request::Request;
use egui::{Align, Layout, RichText, Ui, vec2};
use ro_i18n::tr;
use ro_storage::Draft;
use ro_view_kit::{Kit, paint_icon};
use std::collections::HashSet;

const PREVIEW: usize = 2;

#[derive(Clone, Default)]
struct Selection {
    expanded: bool,
    ids: HashSet<String>,
}

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    drafts: &[Draft],
    busy: bool,
    output: &mut Vec<Request>,
) {
    if drafts.is_empty() {
        return;
    }
    let l = kit.language;
    let id = ui.scope_id().with("recovery");
    let mut state = ui.data(|d| d.get_temp::<Selection>(id)).unwrap_or_default();
    let mut chosen: Vec<_> = drafts
        .iter()
        .filter(|d| state.ids.contains(&d.id))
        .map(|d| d.id.clone())
        .collect();
    state.ids = chosen.iter().cloned().collect();
    let count = drafts.len();
    let narrow = ui.available_width() < 662.;
    let mut actions = |ui: &mut Ui, state: &mut Selection| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if count > PREVIEW {
                super::disclosure(ui, l, &mut state.expanded, count);
            }
            if count > 1 {
                let n = chosen.len();
                let label = if n == 0 {
                    l.pick("Восстановить все", "Recover all").to_owned()
                } else {
                    tr!(l, "Восстановить ({n})", "Recover ({n})")
                };
                if ui
                    .button(label)
                    .on_hover_text(l.pick("Открыть в отдельных вкладках", "Open in separate tabs"))
                    .clicked()
                {
                    let ids = if n == 0 {
                        drafts.iter().map(|d| d.id.clone()).collect()
                    } else {
                        std::mem::take(&mut chosen)
                    };
                    output.push(Request::Restore(ids));
                    state.ids.clear();
                }
            }
        });
    };
    ui.add_space(12.);
    ui.horizontal(|ui| {
        let title = if narrow && count > 1 || ui.available_width() < 345. {
            l.pick("Несохранённые", "Unsaved")
        } else {
            l.pick(
                "Несохранённые документы прошлого запуска",
                "Unsaved documents from the last run",
            )
        };
        ui.label(RichText::new(title).strong().size(15.));
        if count > 1 {
            ui.weak(count.to_string());
        }
        if !narrow && !busy {
            actions(ui, &mut state);
        }
    });
    if busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(l.pick("Восстанавливаем документы…", "Recovering documents…"));
        });
        return;
    }
    if narrow && count > 1 {
        ui.horizontal(|ui| {
            actions(ui, &mut state);
        });
    }
    let mut rows = |ui: &mut Ui, visible: &[Draft]| {
        for draft in visible {
            ui.push_id(&draft.id, |ui| {
                row(ui, kit, draft, count > 1, &mut state.ids, output);
            });
        }
    };
    if state.expanded && count > PREVIEW {
        super::scroll_list(ui, "drafts", |ui| rows(ui, drafts));
    } else {
        rows(ui, &drafts[..count.min(PREVIEW)]);
    }
    ui.data_mut(|d| d.insert_temp(id, state));
}

fn row(
    ui: &mut Ui,
    kit: &Kit,
    draft: &Draft,
    multiple: bool,
    ids: &mut HashSet<String>,
    output: &mut Vec<Request>,
) {
    let l = kit.language;
    let name = &draft.title;
    let stacked = ui.available_width() < 405.;
    let mut title = |ui: &mut Ui| {
        if multiple {
            let mut selected = ids.contains(&draft.id);
            let check = ui.checkbox(&mut selected, "");
            let hint = tr!(l, "Выбрать «{name}»", "Select “{name}”");
            check.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::CheckBox, true, selected, &hint)
            });
            if check.on_hover_text(hint).changed() {
                if selected {
                    ids.insert(draft.id.clone());
                } else {
                    ids.remove(&draft.id);
                }
            }
        }
        let (icon, kind) = super::files::look(std::path::Path::new(name));
        let (r, _) = ui.allocate_exact_size(vec2(19., 19.), egui::Sense::hover());
        paint_icon(ui.painter(), r, icon, kit.colors.kind(kind));
        let age = super::age(draft.saved_at, l);
        let age_visible = ui.available_width() > 286.;
        let label = ui
            .with_layout(Layout::right_to_left(Align::Center), |ui| {
                if age_visible {
                    ui.label(RichText::new(&age).weak().size(13.));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(name.as_str()).truncate())
                })
                .inner
            })
            .inner;
        if draft.source.is_some()
            || !age_visible
            || label
                .intrinsic_size()
                .is_some_and(|size| size.x > label.rect.width())
        {
            label.on_hover_ui(|ui| {
                ui.strong(name);
                ui.label(age);
                if let Some(path) = &draft.source {
                    ui.label(path.display().to_string());
                }
            });
        }
    };
    if stacked {
        ui.horizontal(&mut title);
    }
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(l.pick("Удалить", "Delete")).clicked() {
                output.push(Request::Discard(draft.clone()));
            }
            if ui.button(l.pick("Восстановить", "Recover")).clicked() {
                output.push(Request::Restore(vec![draft.id.clone()]));
            }
            if !stacked {
                ui.with_layout(Layout::left_to_right(Align::Center), title);
            }
        });
    });
}
