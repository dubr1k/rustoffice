//! Вид диаграммы: одинаковые поля для листа, слайда и документа.

use egui::{Checkbox, Color32, ComboBox, RichText, Sense, Ui, vec2};
use ro_i18n::{Language, tr};
use ro_sheets::charts::{Chart, ChartChange, ChartKind, Grouping, Scheme, SeriesChange, Side};
use ro_shell::Action;
use ro_shell::actions::ChartAction;
use ro_view_kit::{Icon, Kit, illustrated, rgb};

use super::heading;
use crate::request::Request;
use crate::swatches;

/// Больше рядов в панели не помещается с пользой.
const MAX_SERIES: usize = 24;

pub(crate) fn kind_icon(kind: ChartKind) -> Icon {
    match kind {
        ChartKind::Column => Icon::Chart,
        ChartKind::Bar => Icon::ChartBars,
        ChartKind::Line => Icon::ChartLine,
        ChartKind::Area => Icon::ChartArea,
        ChartKind::Pie => Icon::ChartPie,
        ChartKind::Scatter => Icon::ChartScatter,
        ChartKind::Bubble => Icon::ChartBubble,
        ChartKind::Radar => Icon::ChartRadar,
        ChartKind::Stock => Icon::ChartStock,
    }
}

pub(crate) fn kind_title(kind: ChartKind, language: Language) -> &'static str {
    match kind {
        ChartKind::Column => language.pick("Столбцы", "Columns"),
        ChartKind::Bar => language.pick("Полосы", "Bars"),
        ChartKind::Line => language.pick("График", "Line"),
        ChartKind::Area => language.pick("Область", "Area"),
        ChartKind::Pie => language.pick("Круговая", "Pie"),
        ChartKind::Scatter => language.pick("Точечная", "Scatter"),
        ChartKind::Bubble => language.pick("Пузырьковая", "Bubble"),
        ChartKind::Radar => language.pick("Лепестковая", "Radar"),
        ChartKind::Stock => language.pick("Биржевая", "Stock"),
    }
}

/// Поля вида. Возвращает правку, если её сделали в этом кадре.
pub(crate) fn show(ui: &mut Ui, kit: &Kit, chart: &Chart) -> Option<ChartChange> {
    let mut found = None;
    let mut set = |change: ChartChange| found = Some(change);
    look(ui, kit, chart, &mut set);
    if chart.kind.has_axes() || chart.kind == ChartKind::Radar {
        axes(ui, kit, chart, &mut set);
    }
    if chart.kind != ChartKind::Pie {
        series(ui, kit, chart, &mut set);
    }
    found
}

pub(super) fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    (id, title): (&str, &str),
    current: T,
    known: impl IntoIterator<Item = T>,
    name: impl Fn(T) -> &'static str,
    icon: Option<fn(T) -> Icon>,
) -> Option<T> {
    let mut picked = None;
    let label = ui.label(title);
    let list = ComboBox::from_id_salt(id)
        .selected_text(name(current))
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for own in known {
                let is_on = own == current;
                let button = match icon {
                    Some(icon) => ui.add(illustrated(icon(own), name(own)).selected(is_on)),
                    None => ui.selectable_label(is_on, name(own)),
                };
                if button.clicked() && !is_on {
                    picked = Some(own);
                }
            }
        });
    list.response.labelled_by(label.id);
    picked
}

/// Поле, которое записывает текст в конце набора.
pub(super) fn settled(ui: &mut Ui, id: &str, title: &str, current: &str) -> Option<String> {
    let id = ui.scope_id().with(id);
    let kept = ui.data(|data| data.get_temp::<String>(id));
    let mut text = kept.unwrap_or_else(|| current.to_owned());
    let label = ui.label(title);
    let field = ro_view_kit::singleline(&mut text)
        .id(id.with("field"))
        .desired_width(f32::INFINITY);
    let field = ui.add(field).labelled_by(label.id);
    if field.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
        return None;
    }
    ui.data_mut(|data| data.remove::<String>(id));
    (field.lost_focus() && text != current).then_some(text)
}

fn look(ui: &mut Ui, kit: &Kit, chart: &Chart, set: &mut impl FnMut(ChartChange)) {
    let l = kit.language;
    let title = l.pick("Вид", "Kind");
    let name = |kind| kind_title(kind, l);
    if let Some(kind) = choice(
        ui,
        ("chart kind", title),
        chart.kind,
        ChartKind::ALL,
        name,
        Some(kind_icon),
    ) {
        set(ChartChange {
            kind: Some(kind),
            ..ChartChange::default()
        });
    }
    if chart.kind.stacks() {
        let title = l.pick("Ряды", "Series layout");
        let all = [Grouping::Clustered, Grouping::Stacked, Grouping::Percent];
        let name = |own| match own {
            Grouping::Clustered => l.pick("Рядом", "Side by side"),
            Grouping::Stacked => l.pick("С накоплением", "Stacked"),
            Grouping::Percent => l.pick("Доли от суммы", "Shares of the total"),
        };
        let current = chart.grouping;
        if let Some(grouping) = choice(ui, ("chart grouping", title), current, all, name, None) {
            set(ChartChange {
                grouping: Some(grouping),
                ..ChartChange::default()
            });
        }
    }
    if chart.kind == ChartKind::Pie {
        let mut is_ring = chart.hole > 0.0;
        if ui
            .checkbox(&mut is_ring, l.pick("Кольцо", "Ring"))
            .changed()
        {
            set(ChartChange {
                hole: Some(if is_ring { 0.5 } else { 0.0 }),
                ..ChartChange::default()
            });
        }
    }
    let title = l.pick("Название", "Title");
    let current = chart.title.as_deref().unwrap_or("");
    if let Some(title) = settled(ui, "chart title", title, current) {
        set(ChartChange {
            title: Some(title),
            ..ChartChange::default()
        });
    }
    let title = l.pick("Легенда", "Legend");
    let sides = [
        None,
        Some(Side::Right),
        Some(Side::Left),
        Some(Side::Top),
        Some(Side::Bottom),
    ];
    let name = |side| match side {
        None => l.pick("Нет", "None"),
        Some(Side::Right) => l.pick("Справа", "Right"),
        Some(Side::Left) => l.pick("Слева", "Left"),
        Some(Side::Top) => l.pick("Сверху", "Top"),
        Some(Side::Bottom) => l.pick("Снизу", "Bottom"),
    };
    if let Some(legend) = choice(ui, ("chart legend", title), chart.legend, sides, name, None) {
        set(ChartChange {
            legend: Some(legend),
            ..ChartChange::default()
        });
    }
    labels(ui, l, chart, set);
    ui.label(l.pick("Цвета", "Colors"));
    ui.horizontal_wrapped(|ui| {
        for scheme in Scheme::ALL {
            if palette(ui, chart, scheme, l) {
                set(ChartChange {
                    scheme: Some(scheme),
                    ..ChartChange::default()
                });
            }
        }
    });
}

fn labels(ui: &mut Ui, l: Language, chart: &Chart, set: &mut impl FnMut(ChartChange)) {
    ui.label(l.pick("Подписи точек", "Point labels"));
    let mut labels = chart.labels;
    let before = labels;
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut labels.value, l.pick("Значение", "Value"));
        if chart.kind == ChartKind::Pie {
            ui.checkbox(&mut labels.percent, l.pick("Доля", "Share"));
        }
        ui.checkbox(&mut labels.category, l.pick("Категория", "Category"));
    });
    if labels != before {
        set(ChartChange {
            labels: Some(labels),
            ..ChartChange::default()
        });
    }
}

/// Полоска палитры из четырёх цветов.
pub(crate) fn palette(ui: &mut Ui, chart: &Chart, scheme: Scheme, l: Language) -> bool {
    let title = match scheme {
        Scheme::Colorful => l.pick("Разные цвета", "Colorful").to_owned(),
        Scheme::Gray => l.pick("Серые тона", "Gray").to_owned(),
        Scheme::Shades(accent) => {
            let number = accent + 1;
            tr!(l, "Оттенки цвета {number}", "Shades of color {number}")
        }
    };
    let (rect, response) = ui.allocate_exact_size(vec2(44.0, 18.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, &title));
    let mut part = rect.shrink(2.0);
    let step = part.width() / 4.0;
    part.set_width(step);
    for index in 0..4 {
        let color = scheme.color(&chart.accents, index, 4);
        ui.painter().rect_filled(part, 0.0, rgb(color));
        part = part.translate(vec2(step, 0.0));
    }
    let is_lit = chart.scheme == scheme || response.hovered() || response.has_focus();
    let color = match is_lit {
        true => ui.visuals().hyperlink_color,
        false => Color32::TRANSPARENT,
    };
    let line = egui::Stroke::new(1.5, color);
    ui.painter()
        .rect_stroke(rect, 2.0, line, egui::StrokeKind::Inside);
    response.on_hover_text(title).clicked()
}

fn axes(ui: &mut Ui, kit: &Kit, chart: &Chart, set: &mut impl FnMut(ChartChange)) {
    let l = kit.language;
    heading(ui, l.pick("Оси", "Axes"));
    if chart.kind.has_axes() {
        let title = match chart.kind.is_numeric() {
            true => l.pick("Название оси X", "X axis title"),
            false => l.pick("Название оси категорий", "Category axis title"),
        };
        let current = chart.across.title.as_deref().unwrap_or("");
        if let Some(text) = settled(ui, "chart across", title, current) {
            set(ChartChange {
                across_title: Some(text),
                ..ChartChange::default()
            });
        }
        let title = l.pick("Название оси значений", "Value axis title");
        let current = chart.up.title.as_deref().unwrap_or("");
        if let Some(text) = settled(ui, "chart up", title, current) {
            set(ChartChange {
                up_title: Some(text),
                ..ChartChange::default()
            });
        }
    }
    if chart.series.iter().any(|own| own.is_secondary) {
        let title = l.pick("Название второй оси", "Second axis title");
        let current = chart.second.title.as_deref().unwrap_or("");
        if let Some(text) = settled(ui, "chart second", title, current) {
            set(ChartChange {
                second_title: Some(text),
                ..ChartChange::default()
            });
        }
    }
    let shown = |value: Option<f64>| value.map_or(String::new(), |value| value.to_string());
    let title = l.pick(
        "Наименьшее значение, пусто — само",
        "Minimum, empty for auto",
    );
    let low = settled(ui, "chart low", title, &shown(chart.up.low));
    if let Some(low) = low.and_then(|text| bound(&text)) {
        set(ChartChange {
            low: Some(low),
            ..ChartChange::default()
        });
    }
    let title = l.pick(
        "Наибольшее значение, пусто — само",
        "Maximum, empty for auto",
    );
    let high = settled(ui, "chart high", title, &shown(chart.up.high));
    if let Some(high) = high.and_then(|text| bound(&text)) {
        set(ChartChange {
            high: Some(high),
            ..ChartChange::default()
        });
    }
    let mut grid = chart.up.grid;
    if ui
        .checkbox(&mut grid, l.pick("Линии сетки", "Grid lines"))
        .changed()
    {
        set(ChartChange {
            grid: Some(grid),
            ..ChartChange::default()
        });
    }
}

/// Граница оси. Не число поле возвращает к прежнему значению.
fn bound(text: &str) -> Option<Option<f64>> {
    let text = text.trim().replace(',', ".");
    match text.is_empty() {
        true => Some(None),
        false => text.parse().ok().map(Some),
    }
}

fn series(ui: &mut Ui, kit: &Kit, chart: &Chart, set: &mut impl FnMut(ChartChange)) {
    let l = kit.language;
    heading(ui, l.pick("Ряды", "Series"));
    let count = chart.series.len();
    for (index, own) in chart.series.iter().enumerate().take(MAX_SERIES) {
        let mut change = SeriesChange {
            index,
            ..SeriesChange::default()
        };
        let before = change.clone();
        ui.push_id(("chart series", index), |ui| {
            let color = own.color.unwrap_or_else(|| {
                let count = chart.shades();
                chart.scheme.color(&chart.accents, index, count)
            });
            let name = match own.title() {
                name if name.trim().is_empty() => {
                    let number = index + 1;
                    tr!(l, "Ряд {number}", "Series {number}")
                }
                name => name,
            };
            ui.horizontal_wrapped(|ui| {
                ui.menu_button(egui::RichText::new("■").color(rgb(color)), |ui| {
                    if let Some(color) = swatches::plain(ui, l, 4) {
                        change.color = Some(color);
                        ui.close();
                    }
                })
                .response
                .on_hover_text(tr!(l, "Цвет ряда «{name}»", "Color of “{name}”"));
                ui.add(egui::Label::new(&name).truncate());
            });
            let kind = chart.kind_of(index);
            if chart.kind.overlays(chart.kind) && count > 1 {
                let all = [ChartKind::Column, ChartKind::Line, ChartKind::Area];
                let title = l.pick("Вид ряда", "Series kind");
                let name = |kind| kind_title(kind, l);
                change.kind = choice(ui, ("series kind", title), kind, all, name, Some(kind_icon));
                let mut is_second = own.is_secondary;
                let others = chart.series.iter().filter(|own| !own.is_secondary).count();
                let can_change = is_second || others > 1;
                let field = Checkbox::new(&mut is_second, l.pick("Вторая ось", "Second axis"));
                // Последний ряд первой оси на вторую не переносят.
                if ui.add_enabled(can_change, field).changed() {
                    change.is_secondary = Some(is_second);
                }
            }
            if matches!(
                kind,
                ChartKind::Line | ChartKind::Scatter | ChartKind::Radar
            ) {
                trace(ui, l, own.trace, kind, &mut change);
            }
        });
        if change != before {
            set(ChartChange {
                series: vec![change],
                ..ChartChange::default()
            });
        }
    }
    if count > MAX_SERIES {
        let rest = count - MAX_SERIES;
        ui.weak(tr!(l, "и ещё {rest}", "and {rest} more"));
    }
}

fn trace(
    ui: &mut Ui,
    l: Language,
    known: ro_sheets::charts::Trace,
    kind: ChartKind,
    change: &mut SeriesChange,
) {
    let mut own = known;
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut own.line, l.pick("Линия", "Line"));
        ui.checkbox(&mut own.marker, l.pick("Точки", "Markers"));
        if kind != ChartKind::Radar {
            ui.checkbox(&mut own.smooth, l.pick("Сгладить", "Smooth"));
        }
    });
    change.has_line = (own.line != known.line).then_some(own.line);
    change.has_markers = (own.marker != known.marker).then_some(own.marker);
    change.is_smooth = (own.smooth != known.smooth).then_some(own.smooth);
}

/// Диаграмма слайда или документа: вид и таблица данных.
pub(super) fn embedded(
    ui: &mut Ui,
    kit: &Kit,
    (chart, has_data): (&Chart, bool),
    output: &mut Vec<Request>,
) {
    heading(ui, kit.language.pick("Диаграмма", "Chart"));
    if !has_data {
        let hint = kit.language.pick(
            "Данные диаграммы связаны с другим файлом, поэтому здесь её вид не меняется.",
            "The chart data is linked to another file, so its look cannot be changed here.",
        );
        ui.add(egui::Label::new(RichText::new(hint).weak()).wrap());
        return;
    }
    let mut commit = |action| output.push(Request::Commit(Action::Chart(action)));
    if let Some(change) = show(ui, kit, chart) {
        commit(ChartAction::Look(Box::new(change)));
    }
    if let Some(table) = super::chart_table::show(ui, kit, chart) {
        commit(ChartAction::Table(table, None));
    }
}
