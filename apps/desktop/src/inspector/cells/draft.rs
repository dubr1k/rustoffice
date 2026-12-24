//! Поля одного правила условного форматирования до подтверждения.

use crate::buttons::pill;
use egui::{ComboBox, DragValue, RichText, Ui, vec2};
use ro_calc::{Range, SheetId};
use ro_i18n::Language;
use ro_session::DocumentId;
use ro_sheets::{
    Bound, BoundKind, Comparison, Condition, ConditionalRule, DataBar, EditError, IconLook,
    IconRule, IconSet, Period, RuleFormat, ScaleStop, TextMatch, operand, operand_text,
    rule_formula,
};
use ro_sheets_view::paint_icon;
use ro_view_kit::{Kit, rgb};

use crate::swatches;

const RED: [u8; 3] = [0xF8, 0x69, 0x6B];
const YELLOW: [u8; 3] = [0xFF, 0xEB, 0x84];
const GREEN: [u8; 3] = [0x63, 0xBE, 0x7B];
const BLUE: [u8; 3] = [0x63, 0x8E, 0xC6];

/// Готовые сочетания заливки и текста, как в меню Excel.
const PRESETS: [([u8; 3], [u8; 3]); 3] = [
    ([0xFF, 0xC7, 0xCE], [0x9C, 0x00, 0x06]),
    ([0xFF, 0xEB, 0x9C], [0x9C, 0x57, 0x00]),
    ([0xC6, 0xEF, 0xCE], [0x00, 0x61, 0x00]),
];

pub(super) enum Step {
    Edit,
    Save,
    Cancel,
}

pub(super) struct Draft {
    /// Документ и лист, на котором начали правило.
    pub home: (DocumentId, SheetId),
    /// Номер изменяемого правила. `None` у нового.
    pub index: Option<usize>,
    rule: ConditionalRule,
    area: String,
    /// Границы и формулы условия в том виде, в каком их набирают.
    texts: Vec<String>,
}

/// Виды условий по порядку списка.
fn choices() -> Vec<Condition> {
    use Comparison::{
        Between, Equal, Greater, GreaterOrEqual, Less, LessOrEqual, NotBetween, NotEqual,
    };
    let comparisons = [
        Greater,
        Less,
        GreaterOrEqual,
        LessOrEqual,
        Equal,
        NotEqual,
        Between,
        NotBetween,
    ];
    let mut output: Vec<Condition> = comparisons
        .into_iter()
        .map(|comparison| Condition::Compare {
            comparison,
            first: String::new(),
            second: comparison.is_pair().then(String::new),
        })
        .collect();
    let texts = [
        TextMatch::Contains,
        TextMatch::Lacks,
        TextMatch::Begins,
        TextMatch::Ends,
    ];
    output.extend(texts.into_iter().map(|kind| Condition::Text {
        kind,
        text: String::new(),
    }));
    output.push(Condition::Period(Period::Today));
    output.extend([false, true].map(|is_unique| Condition::Repeated { is_unique }));
    output.extend([false, true].map(|is_bottom| Condition::Top {
        count: 10,
        is_percent: false,
        is_bottom,
    }));
    output.extend([false, true].map(|is_below| Condition::Average {
        is_below,
        includes_equal: false,
        deviations: 0,
    }));
    output.extend([true, false].map(Condition::Blank));
    output.extend([true, false].map(Condition::Error));
    output.push(Condition::Formula(String::new()));
    output.push(Condition::Scale(vec![
        stop(BoundKind::Least, "", RED),
        stop(BoundKind::Percentile, "50", YELLOW),
        stop(BoundKind::Greatest, "", GREEN),
    ]));
    output.push(Condition::Bar(DataBar::new(BLUE)));
    output.push(Condition::Icons(IconRule::new(IconSet::Lights3)));
    output
}

fn stop(kind: BoundKind, value: &str, color: [u8; 3]) -> ScaleStop {
    ScaleStop {
        bound: Bound::new(kind, value),
        color,
    }
}

/// Название вида условия без его значений.
fn title(condition: &Condition, l: Language) -> &'static str {
    match condition {
        Condition::Compare { comparison, .. } => comparison.title().get(l),
        Condition::Text { kind, .. } => kind.title().get(l),
        Condition::Formula(_) => l.pick("Формула", "Formula"),
        Condition::Blank(true) => l.pick("Пустые ячейки", "Blank cells"),
        Condition::Blank(false) => l.pick("Заполненные ячейки", "Cells with content"),
        Condition::Error(true) => l.pick("Ошибки", "Errors"),
        Condition::Error(false) => l.pick("Без ошибок", "No errors"),
        Condition::Repeated { is_unique: false } => l.pick("Повторяющиеся", "Duplicates"),
        Condition::Repeated { is_unique: true } => l.pick("Уникальные", "Unique values"),
        Condition::Top {
            is_bottom: false, ..
        } => l.pick("Наибольшие", "Top values"),
        Condition::Top { .. } => l.pick("Наименьшие", "Bottom values"),
        Condition::Average {
            is_below: false, ..
        } => l.pick("Выше среднего", "Above average"),
        Condition::Average { .. } => l.pick("Ниже среднего", "Below average"),
        Condition::Period(_) => l.pick("Дата", "Date"),
        Condition::Scale(_) => l.pick("Цветовая шкала", "Color scale"),
        Condition::Bar(_) => l.pick("Гистограмма", "Data bars"),
        Condition::Icons(_) => l.pick("Значки", "Icons"),
        Condition::Foreign(_) => l.pick("Неизвестное", "Unknown"),
    }
}

fn texts(condition: &Condition, l: Language) -> Vec<String> {
    let show = |text: &String| match text.is_empty() {
        true => String::new(),
        false => operand_text(text, l),
    };
    match condition {
        Condition::Compare { first, second, .. } => {
            [first].into_iter().chain(second).map(show).collect()
        }
        Condition::Formula(text) => vec![show(text)],
        _ => {
            let bounds = condition.bounds().into_iter();
            bounds.map(|bound| show(&bound.value)).collect()
        }
    }
}

impl Draft {
    pub fn new(home: (DocumentId, SheetId), area: Range) -> Self {
        let condition = Condition::Compare {
            comparison: Comparison::Greater,
            first: String::new(),
            second: None,
        };
        let mut rule = ConditionalRule::new(vec![area], condition);
        let (fill, color) = PRESETS[0];
        rule.format.fill = Some(fill);
        rule.format.color = Some(color);
        Self {
            home,
            index: None,
            area: rule.area(),
            rule,
            texts: vec![String::new()],
        }
    }

    pub fn edit(
        home: (DocumentId, SheetId),
        index: usize,
        rule: &ConditionalRule,
        l: Language,
    ) -> Self {
        Self {
            home,
            index: Some(index),
            area: rule.area(),
            texts: texts(&rule.condition, l),
            rule: rule.clone(),
        }
    }

    /// Готовое правило. `today` нужен датам без года.
    pub fn build(&self, l: Language, today: f64) -> Result<ConditionalRule, EditError> {
        let parts = self.area.split([',', ';', ' ']);
        let parts = parts.filter(|part| !part.is_empty());
        let ranges: Option<Vec<Range>> = parts
            .map(|part| Range::parse(&part.to_uppercase()))
            .collect();
        let ranges = ranges.unwrap_or_default();
        let mut rule = self.rule.clone();
        // Новая область сдвигает формулы, а набранное относится уже к ней.
        if ranges != rule.ranges {
            rule = rule.on(ranges);
        }
        let before = texts(&self.rule.condition, l);
        let set = |index: usize, slot: &mut String, is_formula: bool| {
            let text = self.texts.get(index).map_or("", String::as_str);
            // Нетронутая формула уже сдвинута вместе с областью.
            if !text.is_empty() && before.get(index).is_some_and(|known| known == text) {
                return Ok(());
            }
            *slot = match is_formula {
                true => rule_formula(text, l)?,
                false => operand(text, l, today)?,
            };
            Ok::<(), EditError>(())
        };
        match &mut rule.condition {
            Condition::Compare { first, second, .. } => {
                set(0, first, false)?;
                if let Some(second) = second {
                    set(1, second, false)?;
                }
            }
            Condition::Formula(text) => set(0, text, true)?,
            condition => {
                for (index, bound) in condition.bounds_mut().into_iter().enumerate() {
                    match bound.has_value() {
                        true => set(index, &mut bound.value, false)?,
                        false => bound.value.clear(),
                    }
                }
            }
        }
        if !rule.condition.has_format() {
            rule.format = RuleFormat::default();
            rule.stops = false;
        }
        Ok(rule)
    }

    pub fn show(&mut self, ui: &mut Ui, kit: &Kit) -> Step {
        let l = kit.language;
        ui.label(RichText::new(l.pick("Область", "Applies to")).weak());
        ui.add(ro_view_kit::singleline(&mut self.area).desired_width(f32::INFINITY));
        ui.label(RichText::new(l.pick("Условие", "Condition")).weak());
        let current = title(&self.rule.condition, l);
        ComboBox::from_id_salt("rule kind")
            .width(ui.available_width() - 8.0)
            .selected_text(current)
            .show_ui(ui, |ui| {
                for choice in choices() {
                    let name = title(&choice, l);
                    if ui.selectable_label(name == current, name).clicked() && name != current {
                        self.switch(choice, l);
                    }
                }
            });
        self.condition(ui, l);
        if self.rule.condition.has_format() {
            self.format(ui, l);
            let label = l.pick("Не проверять правила ниже", "Stop if true");
            ui.checkbox(&mut self.rule.stops, label);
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

    /// Меняет вид условия. Уже набранные границы сравнения остаются.
    fn switch(&mut self, next: Condition, l: Language) {
        let is_compare = |condition: &Condition| matches!(condition, Condition::Compare { .. });
        let keeps = is_compare(&next) && is_compare(&self.rule.condition);
        let text = match (&self.rule.condition, &next) {
            (Condition::Text { text, .. }, Condition::Text { .. }) => Some(text.clone()),
            _ => None,
        };
        let fresh = texts(&next, l);
        match keeps {
            true => self.texts.resize(fresh.len(), String::new()),
            false => self.texts = fresh,
        }
        self.rule.condition = next;
        if let (Condition::Text { text: slot, .. }, Some(text)) = (&mut self.rule.condition, text) {
            *slot = text;
        }
    }

    fn condition(&mut self, ui: &mut Ui, l: Language) {
        let texts = &mut self.texts;
        let mut input = |ui: &mut Ui, index: usize, hint: &str| {
            if let Some(text) = texts.get_mut(index) {
                let edit = ro_view_kit::singleline(text).hint_text(hint);
                ui.add(edit.desired_width(f32::INFINITY));
            }
        };
        match &mut self.rule.condition {
            Condition::Compare { second, .. } => {
                let hint = l.pick("число, дата, текст или =A1", "number, date, text or =A1");
                input(ui, 0, hint);
                if second.is_some() {
                    ui.label(l.pick("и", "and"));
                    input(ui, 1, hint);
                }
            }
            Condition::Formula(_) => {
                input(ui, 0, l.pick("=ОСТАТ(СТРОКА();2)=0", "=MOD(ROW(),2)=0"));
                ui.small(l.pick(
                    "Адреса — как для первой ячейки области",
                    "Write addresses as for the first cell of the area",
                ));
            }
            Condition::Text { text, .. } => {
                ui.add(ro_view_kit::singleline(text).desired_width(f32::INFINITY));
            }
            Condition::Period(period) => {
                ComboBox::from_id_salt("rule period")
                    .selected_text(period.title().get(l))
                    .show_ui(ui, |ui| {
                        for choice in Period::ALL {
                            ui.selectable_value(period, choice, choice.title().get(l));
                        }
                    });
            }
            Condition::Top {
                count, is_percent, ..
            } => {
                ui.horizontal(|ui| {
                    let limit = if *is_percent { 100 } else { 1000 };
                    ui.add(DragValue::new(count).range(1..=limit));
                    ui.checkbox(is_percent, l.pick("процентов", "percent"));
                });
            }
            Condition::Average {
                includes_equal,
                deviations,
                ..
            } => {
                let label = l.pick("Включая равные", "Including equal");
                ui.checkbox(includes_equal, label);
                ui.horizontal(|ui| {
                    ui.label(l.pick("Стандартных отклонений", "Standard deviations"));
                    ui.add(DragValue::new(deviations).range(0..=3));
                });
            }
            Condition::Scale(stops) => scale(ui, l, stops, texts),
            Condition::Bar(bar) => data_bar(ui, l, bar, texts),
            Condition::Icons(icons) => icon_set(ui, l, icons, texts),
            Condition::Repeated { .. }
            | Condition::Blank(_)
            | Condition::Error(_)
            | Condition::Foreign(_) => {}
        }
    }

    fn format(&mut self, ui: &mut Ui, l: Language) {
        let format = &mut self.rule.format;
        ui.label(RichText::new(l.pick("Оформление", "Format")).weak());
        ui.horizontal_wrapped(|ui| {
            for (fill, color) in PRESETS {
                let sample = RichText::new(l.pick("Аа", "Aa")).color(rgb(color));
                let button = egui::Button::new(sample).fill(rgb(fill));
                if ui.add(button).clicked() {
                    (format.fill, format.color) = (Some(fill), Some(color));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            optional(ui, l, l.pick("Заливка", "Fill"), &mut format.fill);
            optional(ui, l, l.pick("Текст", "Text"), &mut format.color);
        });
        ui.horizontal_wrapped(|ui| {
            for (name, value) in [
                (l.pick("Ж", "B"), &mut format.bold),
                (l.pick("К", "I"), &mut format.italic),
                (l.pick("Ч", "U"), &mut format.underline),
                (l.pick("З", "S"), &mut format.strike),
            ] {
                let is_on = *value == Some(true);
                if ui.selectable_label(is_on, name).clicked() {
                    *value = (!is_on).then_some(true);
                }
            }
        });
    }
}

/// Цвет, который можно и не задавать.
fn optional(ui: &mut Ui, l: Language, name: &str, color: &mut Option<[u8; 3]>) {
    let mut text = RichText::new(format!("■ {name}"));
    if let Some(color) = *color {
        text = text.color(rgb(color));
    }
    ui.menu_button(text, |ui| {
        if let Some(picked) = swatches::plain(ui, l, 4) {
            *color = Some(picked);
            ui.close();
        }
        if ui.button(l.pick("Не менять", "Keep")).clicked() {
            *color = None;
            ui.close();
        }
    });
}

fn required(ui: &mut Ui, l: Language, color: &mut [u8; 3]) {
    ui.menu_button(RichText::new("■").color(rgb(*color)), |ui| {
        if let Some(picked) = swatches::plain(ui, l, 4) {
            *color = picked;
            ui.close();
        }
    })
    .response
    .on_hover_text(l.pick("Цвет", "Color"));
}

fn bound_name(kind: BoundKind, l: Language) -> &'static str {
    match kind {
        BoundKind::Automatic => l.pick("Авто", "Automatic"),
        BoundKind::Least => l.pick("Минимум", "Minimum"),
        BoundKind::Greatest => l.pick("Максимум", "Maximum"),
        BoundKind::Number => l.pick("Число", "Number"),
        BoundKind::Percent => l.pick("Процент", "Percent"),
        BoundKind::Percentile => l.pick("Процентиль", "Percentile"),
        BoundKind::Formula => l.pick("Формула", "Formula"),
    }
}

/// Вид границы и её значение.
fn bound(
    ui: &mut Ui,
    l: Language,
    id: usize,
    bound: &mut Bound,
    kinds: &[BoundKind],
    text: &mut String,
) {
    ComboBox::from_id_salt(("rule bound", id))
        .width(96.0)
        .selected_text(bound_name(bound.kind, l))
        .show_ui(ui, |ui| {
            for kind in kinds {
                ui.selectable_value(&mut bound.kind, *kind, bound_name(*kind, l));
            }
        });
    if bound.has_value() {
        ui.add(ro_view_kit::singleline(text).desired_width(64.0));
    }
}

const VALUES: [BoundKind; 4] = [
    BoundKind::Number,
    BoundKind::Percent,
    BoundKind::Percentile,
    BoundKind::Formula,
];

fn with_values(first: &[BoundKind]) -> Vec<BoundKind> {
    first.iter().chain(&VALUES).copied().collect()
}

fn scale(ui: &mut Ui, l: Language, stops: &mut Vec<ScaleStop>, texts: &mut Vec<String>) {
    let mut has_middle = stops.len() == 3;
    let label = l.pick("Три цвета", "Three colors");
    if ui.checkbox(&mut has_middle, label).changed() {
        match has_middle {
            true => {
                stops.insert(1, stop(BoundKind::Percentile, "50", YELLOW));
                texts.insert(1, "50".to_owned());
            }
            false => {
                stops.remove(1);
                texts.remove(1);
            }
        }
    }
    let kinds = with_values(&[BoundKind::Least, BoundKind::Greatest]);
    for (index, (stop, text)) in stops.iter_mut().zip(texts).enumerate() {
        ui.horizontal(|ui| {
            required(ui, l, &mut stop.color);
            bound(ui, l, index, &mut stop.bound, &kinds, text);
        });
    }
}

fn data_bar(ui: &mut Ui, l: Language, bar: &mut DataBar, texts: &mut [String]) {
    ui.horizontal(|ui| {
        ui.label(l.pick("Цвет", "Color"));
        required(ui, l, &mut bar.color);
        ui.label(l.pick("Отрицательные", "Negative"));
        let mut negative = bar.negative.unwrap_or(bar.color);
        let before = negative;
        required(ui, l, &mut negative);
        if negative != before {
            bar.negative = Some(negative);
        }
    });
    let label = l.pick("Сплошная заливка", "Solid fill");
    ui.checkbox(&mut bar.is_solid, label);
    let label = l.pick("Скрыть числа", "Hide numbers");
    ui.checkbox(&mut bar.hides_value, label);
    let ends = [
        (l.pick("От", "From"), &mut bar.low, BoundKind::Least),
        (l.pick("До", "To"), &mut bar.high, BoundKind::Greatest),
    ];
    for (index, ((name, end, edge), text)) in ends.into_iter().zip(texts).enumerate() {
        let kinds = with_values(&[BoundKind::Automatic, edge]);
        ui.horizontal(|ui| {
            ui.label(name);
            bound(ui, l, index, end, &kinds, text);
        });
    }
}

fn icon_set(ui: &mut Ui, l: Language, icons: &mut IconRule, texts: &mut Vec<String>) {
    let row = |ui: &mut Ui, set: IconSet| {
        let side = 14.0;
        let size = vec2((side + 4.0) * set.count() as f32, side);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        for index in 0..set.count() {
            let left = rect.left() + (side + 4.0) * index as f32;
            let place = egui::pos2(left, rect.top());
            let place = egui::Rect::from_min_size(place, vec2(side, side));
            paint_icon(ui.painter(), place, IconLook { set, index });
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, set.name())
        });
        response
    };
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.menu_button(l.pick("Набор", "Set"), |ui| {
            for set in IconSet::ALL {
                if row(ui, *set).clicked() {
                    picked = Some(*set);
                    ui.close();
                }
            }
        });
        row(ui, icons.set);
    });
    if let Some(set) = picked.filter(|set| *set != icons.set) {
        // Свои границы остаются, пока значков столько же.
        if set.count() != icons.set.count() {
            let fresh = IconRule::new(set);
            icons.bounds = fresh.bounds;
            *texts = icons
                .bounds
                .iter()
                .map(|(bound, _)| bound.value.clone())
                .collect();
        }
        icons.set = set;
    }
    let label = l.pick("Обратный порядок", "Reverse order");
    ui.checkbox(&mut icons.is_reversed, label);
    let label = l.pick("Скрыть числа", "Hide numbers");
    ui.checkbox(&mut icons.hides_value, label);
    // Первый значок получает всё, что ниже второй границы.
    let rows = icons.bounds.iter_mut().zip(texts).enumerate().skip(1);
    for (index, ((limit, includes), text)) in rows {
        ui.horizontal(|ui| {
            let sign = if *includes { "≥" } else { ">" };
            if ui.add(pill(sign)).clicked() {
                *includes = !*includes;
            }
            bound(ui, l, index, limit, &VALUES, text);
        });
    }
}
