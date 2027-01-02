//! Отбор групп сводной по условию: подпись, итог, первые и последние.

use egui::{ComboBox, RichText, Ui};
use ro_i18n::Language;
use ro_sheets::{
    PivotEdit, PivotField, PivotPeriod, PivotRule, PivotSource, PivotTable, PivotTest, PivotTop,
    Workbook,
};
use ro_view_kit::Kit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Kind {
    #[default]
    None,
    Label,
    Period,
    Value,
    Top,
    Bottom,
}

impl Kind {
    const ALL: [Self; 6] = [
        Self::None,
        Self::Label,
        Self::Period,
        Self::Value,
        Self::Top,
        Self::Bottom,
    ];

    fn title(self, language: Language) -> &'static str {
        match self {
            Self::None => language.pick("Без условия", "No condition"),
            Self::Label => language.pick("По подписи", "By label"),
            Self::Period => language.pick("По времени", "By period"),
            Self::Value => language.pick("По итогу", "By total"),
            Self::Top => language.pick("Первые", "Top"),
            Self::Bottom => language.pick("Последние", "Bottom"),
        }
    }
}

/// Условие, которое сейчас набирают.
#[derive(Default)]
pub(super) struct Draft {
    kind: Kind,
    test: Option<PivotTest>,
    period: Option<PivotPeriod>,
    unit: PivotTop,
    value: usize,
    first: String,
    second: String,
    is_wrong: bool,
}

fn day(serial: f64, language: Language) -> String {
    let date = ro_calc::datetime::from_serial(serial);
    date.map_or_else(String::new, |own| match language {
        Language::Russian => format!("{:02}.{:02}.{}", own.day, own.month, own.year),
        Language::English => format!("{}-{:02}-{:02}", own.year, own.month, own.day),
    })
}

impl Draft {
    pub fn of(rule: Option<&PivotRule>, language: Language) -> Self {
        let number = |own: f64| own.to_string().replace('.', language.pick(",", "."));
        let mut output = Self::default();
        match rule {
            None => {}
            Some(PivotRule::Label {
                test,
                first,
                second,
            }) => {
                (output.kind, output.test) = (Kind::Label, Some(*test));
                (output.first, output.second) = (first.clone(), second.clone());
            }
            Some(PivotRule::Date {
                test,
                first,
                second,
            }) => {
                (output.kind, output.test) = (Kind::Label, Some(*test));
                output.first = day(*first, language);
                if test.has_second() {
                    output.second = day(*second, language);
                }
            }
            Some(PivotRule::Period(period)) => {
                (output.kind, output.period) = (Kind::Period, Some(*period));
            }
            Some(PivotRule::Value {
                value,
                test,
                first,
                second,
            }) => {
                (output.kind, output.test) = (Kind::Value, Some(*test));
                (output.value, output.first) = (*value, number(*first));
                if test.has_second() {
                    output.second = number(*second);
                }
            }
            Some(PivotRule::Top {
                value,
                count,
                unit,
                is_bottom,
            }) => {
                output.kind = if *is_bottom { Kind::Bottom } else { Kind::Top };
                (output.value, output.unit) = (*value, *unit);
                output.first = number(*count);
            }
        }
        output
    }

    /// Готовое условие. `Err` — поля заполнены не так.
    fn rule(
        &self,
        book: &Workbook,
        field: &PivotField,
        language: Language,
    ) -> Result<Option<PivotRule>, ()> {
        let number = |text: &str| {
            let text = text.trim().replace([' ', '\u{a0}'], "").replace(',', ".");
            text.parse::<f64>().map_err(|_| ())
        };
        let test = self.test.unwrap_or(PivotTest::Equal);
        let second = |read: &dyn Fn(&str) -> Result<f64, ()>| match test.has_second() {
            true => read(&self.second),
            false => Ok(0.0),
        };
        Ok(Some(match self.kind {
            Kind::None => return Ok(None),
            Kind::Label if field.is_date && !test.is_textual() => {
                let day = |text: &str| book.date_in(text.trim(), language).ok_or(());
                PivotRule::Date {
                    test,
                    first: day(&self.first)?,
                    second: second(&day)?,
                }
            }
            Kind::Label => PivotRule::Label {
                test,
                first: match self.first.trim() {
                    "" => return Err(()),
                    text => text.to_owned(),
                },
                second: match test.has_second() {
                    true => self.second.trim().to_owned(),
                    false => String::new(),
                },
            },
            Kind::Period => PivotRule::Period(self.period.ok_or(())?),
            Kind::Value => PivotRule::Value {
                value: self.value,
                test,
                first: number(&self.first)?,
                second: second(&number)?,
            },
            Kind::Top | Kind::Bottom => PivotRule::Top {
                value: self.value,
                count: number(&self.first)?,
                unit: self.unit,
                is_bottom: self.kind == Kind::Bottom,
            },
        }))
    }
}

/// Отрезок времени. Кнопка не нужна: выбор сразу отбирает группы.
fn period(
    ui: &mut Ui,
    language: Language,
    field: &PivotField,
    index: usize,
    draft: &mut Draft,
    edits: &mut Vec<PivotEdit>,
) {
    let known = draft.period;
    let shown = match known {
        Some(own) => own.title(language),
        None => language
            .pick("Выберите время", "Choose a period")
            .to_owned(),
    };
    ComboBox::from_id_salt("pivot rule period")
        .selected_text(shown)
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for own in PivotPeriod::all() {
                ui.selectable_value(&mut draft.period, Some(own), own.title(language));
            }
        });
    let rule = draft.period.map(PivotRule::Period);
    if draft.period != known && field.rule != rule {
        edits.push(PivotEdit::Rule { field: index, rule });
    }
}

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    (book, own): (&Workbook, &PivotTable),
    index: usize,
    draft: &mut Draft,
    edits: &mut Vec<PivotEdit>,
) {
    let language = kit.language;
    let field = &own.fields[index];
    if own.source == PivotSource::Model {
        return;
    }
    let label = ui.label(language.pick("Условие отбора", "Filter condition"));
    let list = ComboBox::from_id_salt("pivot rule")
        .selected_text(draft.kind.title(language))
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for kind in Kind::ALL {
                let is_shown = match kind {
                    Kind::None | Kind::Label => true,
                    Kind::Period => field.is_date,
                    _ => !own.values.is_empty(),
                };
                if is_shown {
                    ui.selectable_value(&mut draft.kind, kind, kind.title(language));
                }
            }
        });
    list.response.labelled_by(label.id);
    if draft.kind == Kind::None {
        if field.rule.is_some() {
            edits.push(PivotEdit::Rule {
                field: index,
                rule: None,
            });
        }
        return;
    }
    if draft.kind == Kind::Period {
        period(ui, language, field, index, draft, edits);
        return;
    }
    let by_total = draft.kind != Kind::Label;
    if by_total && own.values.len() > 1 {
        let name = |at: usize| own.values.get(at).map_or("", |own| own.name.as_str());
        ComboBox::from_id_salt("pivot rule value")
            .selected_text(name(draft.value))
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                for at in 0..own.values.len() {
                    ui.selectable_value(&mut draft.value, at, name(at));
                }
            });
    }
    let is_top = matches!(draft.kind, Kind::Top | Kind::Bottom);
    let mut has_second = false;
    if !is_top {
        let known = draft.test.unwrap_or(PivotTest::Equal);
        // Итог сравнивают только как число.
        let mut test = match by_total && known.is_textual() {
            true => PivotTest::Equal,
            false => known,
        };
        ComboBox::from_id_salt("pivot rule test")
            .selected_text(test.title().get(language))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for own in PivotTest::ALL {
                    if !by_total || !own.is_textual() {
                        ui.selectable_value(&mut test, own, own.title().get(language));
                    }
                }
            });
        draft.test = Some(test);
        has_second = test.has_second();
    }
    let hint = match (draft.kind, field.is_date) {
        (Kind::Label, true) => language.pick("01.05.2026", "2026-05-01"),
        (Kind::Label, false) => language.pick("Текст подписи", "Label text"),
        _ => language.pick("Число", "Number"),
    };
    let bound = |ui: &mut Ui, text: &mut String, width: f32| {
        ui.add(
            ro_view_kit::singleline(text)
                .hint_text(hint)
                .desired_width(width),
        )
        .labelled_by(label.id);
    };
    if is_top {
        ui.horizontal(|ui| {
            bound(ui, &mut draft.first, 70.0);
            ComboBox::from_id_salt("pivot rule unit")
                .selected_text(draft.unit.title().get(language))
                .show_ui(ui, |ui| {
                    for unit in PivotTop::ALL {
                        ui.selectable_value(&mut draft.unit, unit, unit.title().get(language));
                    }
                });
        });
    } else {
        bound(ui, &mut draft.first, f32::INFINITY);
        if has_second {
            bound(ui, &mut draft.second, f32::INFINITY);
        }
    }
    let title = language.pick("Отобрать группы", "Filter the groups");
    if ui.button(title).clicked() {
        match draft.rule(book, field, language) {
            Ok(rule) => {
                draft.is_wrong = false;
                edits.push(PivotEdit::Rule { field: index, rule });
            }
            Err(()) => draft.is_wrong = true,
        }
    }
    if draft.is_wrong {
        let text = language.pick(
            "Заполните условие: нужны текст, число или дата.",
            "Fill in the condition: a text, a number or a date is needed.",
        );
        ui.label(RichText::new(text).color(kit.colors.error));
    }
}
