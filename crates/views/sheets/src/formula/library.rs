//! Общая библиотека для кнопки fx и ленты.
use super::help;
use egui::{Button, Key, Modifiers, RichText, ScrollArea, Ui, vec2};
use ro_calc::{
    catalog::{self, Entry},
    is_implemented,
};
use ro_i18n::Language;

const FREQUENT: &[&str] = &[
    "SUM", "AVERAGE", "IF", "COUNTIF", "SUMIF", "VLOOKUP", "XLOOKUP", "MAX", "MIN", "COUNT",
    "ROUND", "IFERROR", "FILTER", "SUMIFS", "INDEX", "MATCH", "PMT",
];
const PRIMARY: &[&str] = &[
    "financial",
    "logical",
    "text",
    "date",
    "lookup",
    "math",
    "statistical",
];
const CATEGORIES: &[&str] = &[
    "",
    "math",
    "statistical",
    "logical",
    "lookup",
    "date",
    "text",
    "financial",
    "information",
    "engineering",
    "database",
    "compatibility",
    "web",
    "cube",
    "addin",
];

#[derive(Clone, Default)]
struct Browser {
    query: String,
    category: &'static str,
    current: usize,
    filtering: bool,
    results: Option<(Language, std::sync::Arc<[&'static Entry]>)>,
}

fn search(b: &Browser, l: Language) -> Vec<&'static Entry> {
    let needle = b
        .query
        .trim()
        .trim_start_matches('=')
        .to_uppercase()
        .replace('Ё', "Е");
    let mut rows: Vec<_> = catalog::entries()
        .iter()
        .filter(|e| match b.category {
            "" => true,
            "other" => !PRIMARY.contains(&e.category),
            c => c == e.category,
        })
        .filter_map(|e| {
            let local = e.russian.replace('Ё', "Е");
            let rank = if needle.is_empty() {
                FREQUENT
                    .iter()
                    .position(|&n| n == e.name)
                    .unwrap_or(FREQUENT.len())
            } else if local == needle || e.name == needle {
                0
            } else if local.starts_with(&needle) || e.name.starts_with(&needle) {
                1
            } else if local.contains(&needle)
                || e.name.contains(&needle)
                || e.aliases.replace('Ё', "Е").contains(&needle)
            {
                2
            } else if help::about(e, l)
                .to_uppercase()
                .replace('Ё', "Е")
                .contains(&needle)
            {
                3 + FREQUENT
                    .iter()
                    .position(|&n| n == e.name)
                    .unwrap_or(FREQUENT.len())
            } else {
                return None;
            };
            Some((rank, help::name(e, l), e))
        })
        .collect();
    rows.sort_unstable_by_key(|&(rank, name, _)| (rank, name));
    rows.into_iter().map(|(_, _, e)| e).collect()
}

pub fn function_library(
    ui: &mut Ui,
    l: Language,
    category: &'static str,
    reset: bool,
) -> Option<&'static str> {
    let id = ui.scope_id().with(("functions", category));
    let mut b = ui.data(|d| d.get_temp::<Browser>(id)).unwrap_or_default();
    if reset || b.results.is_none() {
        b = Browser {
            category,
            ..Default::default()
        };
    }
    let previous = b.category;
    ui.horizontal(|ui| {
        ui.strong(l.pick("Вставить функцию", "Insert function"));
        if category.is_empty() {
            let arrow = if b.filtering { "▴" } else { "▾" };
            if ui
                .button(format!("{} {arrow}", help::category(b.category, l)))
                .clicked()
            {
                b.filtering = !b.filtering;
            }
        }
    });
    if b.filtering {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            for &c in CATEGORIES {
                if ui
                    .selectable_value(&mut b.category, c, help::category(c, l))
                    .clicked()
                {
                    b.filtering = false;
                }
            }
        });
        ui.separator();
    }
    let down = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
    let up = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
    let input = ui.add(
        ro_view_kit::singleline(&mut b.query)
            .hint_text(l.pick(
                "Найти по названию или описанию",
                "Search by name or description",
            ))
            .desired_width(f32::INFINITY)
            .char_limit(64),
    );
    let changed = input.changed() || reset || previous != b.category;
    if changed {
        b.current = 0;
        input.request_focus();
    }
    let rows = match &b.results {
        Some((lang, rows)) if !changed && *lang == l => rows.clone(),
        _ => {
            let rows: std::sync::Arc<[_]> = search(&b, l).into();
            b.results = Some((l, rows.clone()));
            rows
        }
    };
    let mut result = None;
    if rows.is_empty() {
        ui.label(l.pick("Ничего не найдено", "No matches"));
    } else {
        b.current = b.current.min(rows.len() - 1);
        if down {
            b.current = (b.current + 1).min(rows.len() - 1);
        }
        if up {
            b.current = b.current.saturating_sub(1);
        }
        let height = ui.spacing().interact_size.y.max(25.);
        let step = height + ui.spacing().item_spacing.y;
        let limit = if b.filtering { 112. } else { 238. };
        let size = (ui.ctx().content_rect().height() * 0.32).clamp(92., limit);
        let mut list = ScrollArea::vertical()
            .max_height(size)
            .auto_shrink([false, false]);
        if changed || up || down {
            list = list.vertical_scroll_offset((step * (b.current + 1) as f32 - size).max(0.));
        }
        list.show_rows(ui, height, rows.len(), |ui, range| {
            for i in range {
                let e = rows[i];
                let name = help::name(e, l);
                let tag = if !is_implemented(e.name) {
                    l.pick("Нет расчёта", "Unavailable")
                } else if name != e.name {
                    e.name
                } else {
                    help::category(e.category, l)
                };
                let row = ui.add_sized(
                    vec2(ui.available_width(), height),
                    Button::new(name)
                        .shortcut_text(tag)
                        .selected(i == b.current)
                        .frame_when_inactive(i == b.current)
                        .truncate(),
                );
                if row.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                    b.current = i;
                }
                if row.clicked() {
                    b.current = i;
                    result = Some(name);
                }
            }
        });
        let e = rows[b.current];
        ui.separator();
        ui.label(RichText::new(help::signature(e, l)).strong());
        ui.label(help::about(e, l));
        if let Some(example) = help::example(e, l) {
            ui.monospace(example);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    is_implemented(e.name),
                    Button::new(l.pick("Вставить", "Insert")),
                )
                .clicked()
                || input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
            {
                result = Some(help::name(e, l));
            }
            ui.weak(format!("{} / {}", b.current + 1, rows.len()));
            ui.weak(l.pick(
                "↑ ↓  Выбор    Enter  Вставить",
                "↑ ↓  Select    Enter  Insert",
            ));
        });
        if !is_implemented(e.name) {
            result = None;
        }
    }
    ui.data_mut(|d| d.insert_temp(id, b));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_understands_both_languages_and_descriptions() {
        for (query, wanted) in [
            ("=счетесли", "COUNTIF"),
            ("sumif", "SUMIF"),
            ("платёж", "PMT"),
            ("среднее арифметическое", "AVERAGE"),
        ] {
            let b = Browser {
                query: query.into(),
                ..Default::default()
            };
            assert_eq!(search(&b, Language::Russian)[0].name, wanted);
        }
        for e in catalog::entries() {
            assert!(CATEGORIES.contains(&e.category));
        }
    }
}
