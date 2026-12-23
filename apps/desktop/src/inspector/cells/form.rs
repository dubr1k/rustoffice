//! Поля проверки данных до подтверждения.

use egui::{ComboBox, RichText, TextEdit, Ui};
use ro_calc::{Range, SheetId};
use ro_i18n::Language;
use ro_session::DocumentId;
use ro_sheets::{
    Comparison, Criterion, EditError, Message, Quantity, Severity, Validation, list_source,
    operand_text, rule_formula, validation_limit, validation_limit_text,
};
use ro_view_kit::Kit;

pub(super) enum Step {
    Edit,
    Save,
    Cancel,
}

/// Вид условия без его значений.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    List,
    Limits(Quantity),
    Formula,
    Any,
}

impl Kind {
    fn all() -> impl Iterator<Item = Self> {
        let limits = Quantity::ALL.into_iter().map(Self::Limits);
        [Self::List]
            .into_iter()
            .chain(limits)
            .chain([Self::Formula, Self::Any])
    }

    fn title(self, l: Language) -> &'static str {
        match self {
            Self::List => l.pick("Список", "List"),
            Self::Limits(quantity) => quantity.title().get(l),
            Self::Formula => l.pick("Формула", "Formula"),
            Self::Any => l.pick("Только подсказка", "Prompt only"),
        }
    }
}

pub(super) struct Form {
    /// Документ и лист, на котором начали правило.
    pub home: (DocumentId, SheetId),
    /// Номер изменяемого правила. `None` у нового.
    pub index: Option<usize>,
    own: Validation,
    area: String,
    kind: Kind,
    comparison: Comparison,
    has_arrow: bool,
    /// Границы, источник списка или формула, как их набирают.
    texts: [String; 2],
}

/// Поля условия в том виде, в каком их набирают.
fn texts(criterion: &Criterion, l: Language) -> [String; 2] {
    match criterion {
        Criterion::Limits {
            quantity,
            first,
            second,
            ..
        } => {
            let show = |text: &String| validation_limit_text(text, *quantity, l);
            [show(first), second.as_ref().map(show).unwrap_or_default()]
        }
        Criterion::List { source, .. } => {
            let text = operand_text(source, l);
            let text = match source.starts_with('"') {
                true => text
                    .split(',')
                    .map(str::trim)
                    .collect::<Vec<_>>()
                    .join("\n"),
                false => text,
            };
            [text, String::new()]
        }
        Criterion::Formula(text) => [operand_text(text, l), String::new()],
        Criterion::Any | Criterion::Foreign(_) => Default::default(),
    }
}

impl Form {
    pub fn new(home: (DocumentId, SheetId), area: Range) -> Self {
        let own = Validation::new(vec![area], Criterion::Any);
        Self {
            home,
            index: None,
            area: own.area(),
            own,
            kind: Kind::List,
            comparison: Comparison::Between,
            has_arrow: true,
            texts: Default::default(),
        }
    }

    pub fn edit(home: (DocumentId, SheetId), index: usize, own: &Validation, l: Language) -> Self {
        let mut form = Self {
            index: Some(index),
            texts: texts(&own.criterion, l),
            own: own.clone(),
            area: own.area(),
            ..Self::new(home, Range::cell(own.corner()))
        };
        match &own.criterion {
            Criterion::Limits {
                quantity,
                comparison,
                ..
            } => {
                form.kind = Kind::Limits(*quantity);
                form.comparison = *comparison;
            }
            Criterion::List { has_arrow, .. } => {
                form.kind = Kind::List;
                form.has_arrow = *has_arrow;
            }
            Criterion::Formula(_) => form.kind = Kind::Formula,
            Criterion::Any | Criterion::Foreign(_) => form.kind = Kind::Any,
        }
        form
    }

    /// Готовое правило. `today` нужен датам без года.
    pub fn build(&self, l: Language, today: f64) -> Result<Validation, EditError> {
        let parts = self.area.split([',', ';', ' ']);
        let parts = parts.filter(|part| !part.is_empty());
        let ranges: Option<Vec<Range>> = parts
            .map(|part| Range::parse(&part.to_uppercase()))
            .collect();
        let ranges = ranges.unwrap_or_default();
        let mut own = self.own.clone();
        // Новая область сдвигает формулы, а набранное относится уже к ней.
        if ranges != own.ranges {
            own = own.on(ranges);
        }
        let before = texts(&self.own.criterion, l);
        let known: Vec<String> = own.criterion.formulas().into_iter().cloned().collect();
        let is_same_kind = std::mem::discriminant(&own.criterion)
            == std::mem::discriminant(&match self.kind {
                Kind::List => Criterion::List {
                    source: String::new(),
                    has_arrow: true,
                },
                Kind::Limits(_) => Criterion::Limits {
                    quantity: Quantity::Whole,
                    comparison: self.comparison,
                    first: String::new(),
                    second: None,
                },
                Kind::Formula => Criterion::Formula(String::new()),
                Kind::Any => Criterion::Any,
            });
        // Нетронутая запись уже сдвинута вместе с областью.
        let kept = |index: usize| {
            let is_kept = is_same_kind && before[index] == self.texts[index];
            known.get(index).filter(|_| is_kept).cloned()
        };
        let limit = |index: usize| match kept(index) {
            Some(text) => Ok(text),
            None => validation_limit(&self.texts[index], l, today),
        };
        own.criterion = match self.kind {
            Kind::List => Criterion::List {
                source: match kept(0) {
                    Some(text) => text,
                    None => list_source(&self.texts[0], l)?,
                },
                has_arrow: self.has_arrow,
            },
            Kind::Limits(quantity) => Criterion::Limits {
                quantity,
                comparison: self.comparison,
                first: limit(0)?,
                second: match self.comparison.is_pair() {
                    true => Some(limit(1)?),
                    false => None,
                },
            },
            Kind::Formula => Criterion::Formula(match kept(0) {
                Some(text) => text,
                None => rule_formula(&self.texts[0], l)?,
            }),
            Kind::Any => Criterion::Any,
        };
        Ok(own)
    }

    pub fn show(&mut self, ui: &mut Ui, kit: &Kit) -> Step {
        let l = kit.language;
        ui.label(RichText::new(l.pick("Область", "Applies to")).weak());
        ui.add(ro_view_kit::singleline(&mut self.area).desired_width(f32::INFINITY));
        ui.label(RichText::new(l.pick("Что можно ввести", "Allowed values")).weak());
        ComboBox::from_id_salt("validation kind")
            .width(ui.available_width() - 8.0)
            .selected_text(self.kind.title(l))
            .show_ui(ui, |ui| {
                for kind in Kind::all() {
                    let is_current = kind == self.kind;
                    let clicked = ui.selectable_label(is_current, kind.title(l)).clicked();
                    if clicked && !is_current {
                        let is_limits = |kind: Kind| matches!(kind, Kind::Limits(_));
                        if !(is_limits(kind) && is_limits(self.kind)) {
                            self.texts = Default::default();
                        }
                        self.kind = kind;
                    }
                }
            });
        self.criterion(ui, l);
        if self.kind != Kind::Any {
            let label = l.pick("Можно оставить пустой", "May be left blank");
            ui.checkbox(&mut self.own.skips_blank, label);
        }
        let label = l.pick("Подсказка при выделении", "Prompt when selected");
        ui.checkbox(&mut self.own.shows_prompt, label);
        if self.own.shows_prompt {
            message(ui, "validation prompt", &mut self.own.prompt, l);
        }
        if self.kind != Kind::Any {
            let label = l.pick("Сообщать об ошибке", "Report invalid values");
            ui.checkbox(&mut self.own.shows_alert, label);
        }
        if self.kind != Kind::Any && self.own.shows_alert {
            let severity = &mut self.own.severity;
            ComboBox::from_id_salt("validation severity")
                .selected_text(severity.title().get(l))
                .show_ui(ui, |ui| {
                    for choice in Severity::ALL {
                        ui.selectable_value(severity, choice, choice.title().get(l));
                    }
                });
            message(ui, "validation alert", &mut self.own.alert, l);
        }
        let mut step = Step::Edit;
        ui.horizontal(|ui| {
            let save = match self.index {
                Some(_) => l.pick("Сохранить", "Save"),
                None => l.pick("Добавить", "Add"),
            };
            if ui.button(save).clicked() {
                step = Step::Save;
            }
            if ui.button(l.pick("Отмена", "Cancel")).clicked() {
                step = Step::Cancel;
            }
        });
        step
    }

    fn criterion(&mut self, ui: &mut Ui, l: Language) {
        let [first, second] = &mut self.texts;
        match self.kind {
            Kind::Any => {}
            Kind::List => {
                let hint = l.pick(
                    "Каждый вариант с новой строки или =A1:A5",
                    "One item per line or =A1:A5",
                );
                let field = TextEdit::multiline(first).hint_text(hint);
                ui.add(field.desired_rows(3).desired_width(f32::INFINITY));
                let label = l.pick("Кнопка со списком в ячейке", "Drop-down in the cell");
                ui.checkbox(&mut self.has_arrow, label);
            }
            Kind::Formula => {
                let hint = l.pick("=СЧЁТЕСЛИ(A:A;A1)=1", "=COUNTIF(A:A,A1)=1");
                let field = ro_view_kit::singleline(first).hint_text(hint);
                ui.add(field.desired_width(f32::INFINITY));
                ui.small(l.pick(
                    "Адреса — как для первой ячейки области",
                    "Write addresses as for the first cell of the area",
                ));
            }
            Kind::Limits(quantity) => {
                let comparison = &mut self.comparison;
                ComboBox::from_id_salt("validation comparison")
                    .selected_text(comparison.title().get(l))
                    .show_ui(ui, |ui| {
                        use Comparison::{
                            Between, Equal, Greater, GreaterOrEqual, Less, LessOrEqual, NotBetween,
                            NotEqual,
                        };
                        for choice in [
                            Between,
                            NotBetween,
                            Equal,
                            NotEqual,
                            Greater,
                            Less,
                            GreaterOrEqual,
                            LessOrEqual,
                        ] {
                            ui.selectable_value(comparison, choice, choice.title().get(l));
                        }
                    });
                let hint = match quantity {
                    Quantity::Date => l.pick("дата или =A1", "date or =A1"),
                    Quantity::Time => l.pick("время или =A1", "time or =A1"),
                    _ => l.pick("число или =A1", "number or =A1"),
                };
                let input = |ui: &mut Ui, text: &mut String| {
                    let field = ro_view_kit::singleline(text).hint_text(hint);
                    ui.add(field.desired_width(f32::INFINITY));
                };
                input(ui, first);
                if comparison.is_pair() {
                    ui.label(l.pick("и", "and"));
                    input(ui, second);
                }
            }
        }
    }
}

fn message(ui: &mut Ui, id: &str, message: &mut Message, l: Language) {
    ui.push_id(id, |ui| {
        let title =
            ro_view_kit::singleline(&mut message.title).hint_text(l.pick("Заголовок", "Title"));
        ui.add(title.char_limit(32).desired_width(f32::INFINITY));
        let text = TextEdit::multiline(&mut message.text).hint_text(l.pick("Текст", "Text"));
        ui.add(
            text.char_limit(255)
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
    });
}
