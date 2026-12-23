//! Временная выборка из выделения. Не меняет ячейки и не интерпретирует M.
use egui::{ComboBox, Ui};
use ro_calc::{Cell, CellKey};
use ro_i18n::Language;
use ro_session::Revision;
use ro_sheets::{Selection, SheetsSession};
use std::collections::BTreeMap;

const ROWS: u32 = 100;
const COLUMNS: u32 = 12;

#[derive(Default)]
pub(super) struct Panel {
    key: Option<(Selection, Revision, Language)>,
    sample: Option<Sample>,
}

struct Sample {
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
    visible: Vec<bool>,
    filter: String,
    group: Option<usize>,
}

impl Panel {
    pub fn show(&mut self, ui: &mut Ui, lang: Language, session: &SheetsSession) {
        let selection = *session.selection();
        let key = (selection, session.revision(), lang);
        if self.key != Some(key) {
            *self = Self::default();
        }
        let range = selection.range();
        let title = lang.pick("Предпросмотр диапазона", "Range preview");
        egui::CollapsingHeader::new(title)
            .id_salt("range_preview")
            .show(ui, |ui| {
                if range.rows() < 2 || range.columns() > COLUMNS {
                    ui.label(lang.pick(
                        "Выделите заголовки и строки данных, до 12 столбцов.",
                        "Select headers and data rows, up to 12 columns.",
                    ));
                    return;
                }
                let n = range.rows() - 1;
                let shown = n.min(ROWS);
                ui.label(format!(
                    "{range} · {} {shown} / {n}",
                    lang.pick("Первые строки:", "First rows:")
                ));
                if self.key.is_none() {
                    self.key = Some(key);
                    self.sample = Sample::read(shown, range.columns(), |r, c| {
                        let cell = Cell::new(range.start.row + r, range.start.column + c);
                        session
                            .model()
                            .shown(CellKey::new(selection.sheet, cell), lang)
                            .text
                    });
                }
                if let Some(sample) = &mut self.sample {
                    sample.show(ui, lang);
                } else {
                    ui.label(lang.pick(
                        "В выборке есть значение длиннее 512 байт. Уменьшите диапазон.",
                        "A sample value exceeds 512 bytes. Select a smaller range.",
                    ));
                }
            });
    }
}

impl Sample {
    fn read(count: u32, width: u32, mut get: impl FnMut(u32, u32) -> String) -> Option<Self> {
        let mut row = |r| {
            (0..width)
                .map(|c| {
                    let value = get(r, c);
                    (value.len() <= 512).then_some(value)
                })
                .collect::<Option<Vec<_>>>()
        };
        Some(Self {
            headers: row(0)?,
            rows: (1..=count).map(row).collect::<Option<_>>()?,
            visible: vec![true; width as usize],
            filter: String::new(),
            group: None,
        })
    }

    fn matches(&self) -> Vec<&[String]> {
        let needle = self.filter.to_lowercase();
        self.rows
            .iter()
            .filter(|row| {
                row.iter()
                    .zip(&self.visible)
                    .any(|(s, on)| *on && (needle.is_empty() || s.to_lowercase().contains(&needle)))
            })
            .map(Vec::as_slice)
            .collect()
    }

    fn show(&mut self, ui: &mut Ui, lang: Language) {
        let names: Vec<_> = self
            .headers
            .iter()
            .enumerate()
            .map(|(i, h)| format!("{} · {}", i + 1, h.chars().take(24).collect::<String>()))
            .collect();
        ui.collapsing(lang.pick("Столбцы", "Columns"), |ui| {
            for (i, name) in names.iter().enumerate() {
                if ui.checkbox(&mut self.visible[i], name).changed() && self.group == Some(i) {
                    self.group = None;
                }
            }
        });
        if !self.visible.contains(&true) {
            ui.label(lang.pick(
                "Выберите хотя бы один столбец.",
                "Select at least one column.",
            ));
            return;
        }
        let filter = ui.add(
            ro_view_kit::singleline(&mut self.filter)
                .hint_text(lang.pick("Поиск по видимым столбцам", "Search visible columns"))
                .char_limit(128)
                .desired_width(f32::INFINITY),
        );
        let all = lang.pick("Без группировки", "No grouping");
        ui.label(lang.pick("Группировать по", "Group by"));
        let old_group = self.group;
        ComboBox::from_id_salt("group_by")
            .selected_text(self.group.map_or(all, |i| names[i].as_str()))
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.group, None, all);
                for (i, name) in names.iter().enumerate() {
                    if self.visible[i] {
                        ui.selectable_value(&mut self.group, Some(i), name);
                    }
                }
            });
        let rows = self.matches();
        ui.label(format!(
            "{} {}",
            lang.pick("Совпадений в выборке:", "Sample matches:"),
            rows.len()
        ));
        let mut scroll = egui::ScrollArea::both()
            .id_salt("sample")
            .min_scrolled_height(190.)
            .max_height(190.)
            .auto_shrink([false, true]);
        if filter.changed() || old_group != self.group {
            scroll = scroll.scroll_offset(egui::Vec2::ZERO);
        }
        scroll.show(ui, |ui| {
            egui::Grid::new(("preview_rows", self.group.is_some()))
                .striped(true)
                .max_col_width(180.)
                .show(ui, |ui| {
                    if let Some(i) = self.group {
                        ui.strong(&names[i]);
                        ui.strong(lang.pick("Строк", "Rows"));
                        ui.end_row();
                        for (value, count) in groups(&rows, i) {
                            ui.label(if value.is_empty() {
                                lang.pick("(пусто)", "(empty)")
                            } else {
                                value
                            });
                            ui.label(count.to_string());
                            ui.end_row();
                        }
                    } else {
                        for (i, name) in names.iter().enumerate() {
                            if self.visible[i] {
                                ui.strong(name);
                            }
                        }
                        ui.end_row();
                        for row in rows {
                            for (value, on) in row.iter().zip(&self.visible) {
                                if *on {
                                    ui.label(value);
                                }
                            }
                            ui.end_row();
                        }
                    }
                });
        });
        ui.weak(lang.pick(
            "По отображаемому тексту, включая скрытые строки. Книга не меняется.",
            "Uses displayed text, including hidden rows. Workbook unchanged.",
        ));
    }
}

fn groups<'a>(rows: &[&'a [String]], i: usize) -> BTreeMap<&'a str, usize> {
    let mut result = BTreeMap::new();
    for row in rows {
        *result.entry(row[i].as_str()).or_default() += 1;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_filters_visible_fields_before_grouping() {
        let data = [["City", "Note"], ["Омск", ""], ["Омск", "a"], ["", "Омск"]];
        let mut s = Sample::read(3, 2, |r, c| data[r as usize][c as usize].into()).unwrap();
        s.filter = "ОМ".into();
        assert_eq!(
            groups(&s.matches(), 0),
            BTreeMap::from([("", 1), ("Омск", 2)])
        );
        s.visible[1] = false;
        assert_eq!(groups(&s.matches(), 0), BTreeMap::from([("Омск", 2)]));
    }
    #[test]
    fn large_cells_are_never_silently_truncated() {
        assert!(Sample::read(1, 1, |_, _| "a".repeat(513)).is_none());
    }
}
