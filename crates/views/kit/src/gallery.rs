//! Галерея готовых фигур.

use egui::epaint::PathStroke;
use egui::{Color32, Grid, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use ro_i18n::{Language, Phrase};
use ro_shapes::{Geometry, Segment};

const SIDE: f32 = 30.0;
const COLUMNS: usize = 9;

type Item = (&'static str, Phrase);

const fn p(name: &'static str, russian: &'static str, english: &'static str) -> Item {
    (name, Phrase::new(russian, english))
}

const LINES: [Item; 3] = [
    p("line", "Линия", "Line"),
    p("bentConnector3", "Ломаная", "Elbow connector"),
    p("curvedConnector3", "Кривая", "Curved connector"),
];

const BASIC: [Item; 27] = [
    p("rect", "Прямоугольник", "Rectangle"),
    p(
        "roundRect",
        "Скруглённый прямоугольник",
        "Rounded rectangle",
    ),
    p("snip1Rect", "Прямоугольник со срезом", "Snipped rectangle"),
    p("ellipse", "Овал", "Oval"),
    p("triangle", "Треугольник", "Triangle"),
    p("rtTriangle", "Прямоугольный треугольник", "Right triangle"),
    p("parallelogram", "Параллелограмм", "Parallelogram"),
    p("trapezoid", "Трапеция", "Trapezoid"),
    p("diamond", "Ромб", "Diamond"),
    p("pentagon", "Пятиугольник", "Pentagon"),
    p("hexagon", "Шестиугольник", "Hexagon"),
    p("octagon", "Восьмиугольник", "Octagon"),
    p("pie", "Сектор", "Pie"),
    p("chord", "Сегмент", "Chord"),
    p("blockArc", "Дуга", "Block arc"),
    p("donut", "Кольцо", "Donut"),
    p("frame", "Рамка", "Frame"),
    p("plus", "Крест", "Cross"),
    p("cube", "Куб", "Cube"),
    p("can", "Цилиндр", "Cylinder"),
    p("foldedCorner", "Загнутый угол", "Folded corner"),
    p("heart", "Сердце", "Heart"),
    p("lightningBolt", "Молния", "Lightning bolt"),
    p("sun", "Солнце", "Sun"),
    p("moon", "Луна", "Moon"),
    p("cloud", "Облако", "Cloud"),
    p("teardrop", "Капля", "Teardrop"),
];

const ARROWS: [Item; 12] = [
    p("rightArrow", "Стрелка вправо", "Right arrow"),
    p("leftArrow", "Стрелка влево", "Left arrow"),
    p("upArrow", "Стрелка вверх", "Up arrow"),
    p("downArrow", "Стрелка вниз", "Down arrow"),
    p(
        "leftRightArrow",
        "Стрелка влево и вправо",
        "Left-right arrow",
    ),
    p("upDownArrow", "Стрелка вверх и вниз", "Up-down arrow"),
    p("bentArrow", "Изогнутая стрелка", "Bent arrow"),
    p("uturnArrow", "Разворот", "U-turn arrow"),
    p("circularArrow", "Круговая стрелка", "Circular arrow"),
    p("notchedRightArrow", "Стрелка с вырезом", "Notched arrow"),
    p("homePlate", "Указатель", "Pentagon arrow"),
    p("chevron", "Шеврон", "Chevron"),
];

const FLOW: [Item; 9] = [
    p("flowChartProcess", "Процесс", "Process"),
    p("flowChartDecision", "Решение", "Decision"),
    p("flowChartInputOutput", "Данные", "Data"),
    p("flowChartTerminator", "Начало и конец", "Terminator"),
    p("flowChartDocument", "Документ", "Document"),
    p(
        "flowChartPredefinedProcess",
        "Типовой процесс",
        "Predefined process",
    ),
    p("flowChartManualInput", "Ручной ввод", "Manual input"),
    p("flowChartConnector", "Узел", "Connector"),
    p("flowChartMagneticDisk", "Хранилище", "Magnetic disk"),
];

const STARS: [Item; 9] = [
    p("star4", "Звезда, 4 луча", "4-point star"),
    p("star5", "Звезда, 5 лучей", "5-point star"),
    p("star8", "Звезда, 8 лучей", "8-point star"),
    p("star16", "Звезда, 16 лучей", "16-point star"),
    p("irregularSeal1", "Вспышка", "Explosion"),
    p("ribbon2", "Лента", "Ribbon"),
    p("horizontalScroll", "Свиток", "Scroll"),
    p("wave", "Волна", "Wave"),
    p("gear6", "Шестерня", "Gear"),
];

const CALLOUTS: [Item; 4] = [
    p("wedgeRectCallout", "Выноска", "Rectangular callout"),
    p(
        "wedgeRoundRectCallout",
        "Скруглённая выноска",
        "Rounded callout",
    ),
    p("wedgeEllipseCallout", "Овальная выноска", "Oval callout"),
    p("cloudCallout", "Выноска-облако", "Cloud callout"),
];

const GROUPS: [(Phrase, &[Item]); 6] = [
    (Phrase::new("Линии", "Lines"), &LINES),
    (Phrase::new("Фигуры", "Shapes"), &BASIC),
    (Phrase::new("Стрелки", "Arrows"), &ARROWS),
    (Phrase::new("Блок-схема", "Flowchart"), &FLOW),
    (Phrase::new("Звёзды и ленты", "Stars and ribbons"), &STARS),
    (Phrase::new("Выноски", "Callouts"), &CALLOUTS),
];

/// Название готовой фигуры. У редких имён его нет.
pub fn shape_name(name: &str, language: Language) -> Option<&'static str> {
    let mut all = GROUPS.iter().flat_map(|(_, items)| items.iter());
    let found = all.find(|(known, _)| *known == name);
    found.map(|(_, title)| title.get(language))
}

/// Показывает галерею. Возвращает имя выбранной фигуры. Линии предлагаются
/// только для новой фигуры: заменить ими форму с текстом нельзя.
pub fn shape_gallery(
    ui: &mut Ui,
    language: Language,
    current: Option<&str>,
    with_lines: bool,
) -> Option<&'static str> {
    let mut picked = None;
    let skipped = if with_lines { 0 } else { 1 };
    for (title, items) in GROUPS.iter().skip(skipped) {
        ui.label(RichText::new(title.get(language)).small().weak());
        let grid = Grid::new(title.english).spacing([2.0, 2.0]);
        grid.show(ui, |ui| {
            for (index, (name, title)) in items.iter().enumerate() {
                let is_on = current == Some(name);
                if item(ui, name, title.get(language), is_on) {
                    picked = Some(*name);
                }
                if index % COLUMNS == COLUMNS - 1 {
                    ui.end_row();
                }
            }
        });
        ui.add_space(4.0);
    }
    picked
}

fn item(ui: &mut Ui, name: &str, title: &str, is_on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(SIDE, SIDE), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::accesskit::Role::Button, true, is_on, title)
    });
    let visuals = ui.style().interact_selectable(&response, is_on);
    if is_on || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 4.0, visuals.weak_bg_fill);
    }
    paint(
        ui.painter(),
        rect.shrink(6.0),
        name,
        visuals.fg_stroke.color,
    );
    response.on_hover_text(title).clicked()
}

/// Контур фигуры в прямоугольнике.
fn paint(painter: &Painter, rect: Rect, name: &str, color: Color32) {
    let size = rect.size();
    let outline = Geometry::preset(name).outline(f64::from(size.x), f64::from(size.y));
    let at = |x: f64, y: f64| rect.min + vec2(x as f32, y as f32);
    let stroke = PathStroke::from(Stroke::new(1.2, color));
    for figure in outline.figures.iter().filter(|figure| figure.is_stroked) {
        let mut line: Vec<Pos2> = Vec::new();
        let flush = |line: &mut Vec<Pos2>, is_closed: bool| {
            let mut points = std::mem::take(line);
            // Совпавшие точки дают на стыке длинный «ус».
            points.dedup_by(|a, b| a.distance(*b) < 0.4);
            if is_closed && points.len() > 2 && points[0].distance(points[points.len() - 1]) < 0.4 {
                points.pop();
            }
            if points.len() > 1 {
                painter.add(match is_closed {
                    true => Shape::closed_line(points, stroke.clone()),
                    false => Shape::line(points, stroke.clone()),
                });
            }
        };
        for segment in &figure.segments {
            match *segment {
                Segment::Move(x, y) => {
                    flush(&mut line, false);
                    line.push(at(x, y));
                }
                Segment::Line(x, y) => line.push(at(x, y)),
                Segment::Cubic([a, b, c, d, x, y]) => {
                    let from = line.last().copied().unwrap_or(pos2(0.0, 0.0));
                    let ends = [from, at(a, b), at(c, d), at(x, y)];
                    line.extend((1..=8).map(|step| curve(ends, step as f32 / 8.0)));
                }
                Segment::Close => flush(&mut line, true),
            }
        }
        flush(&mut line, false);
    }
}

fn curve([a, b, c, d]: [Pos2; 4], t: f32) -> Pos2 {
    let free = 1.0 - t;
    let sum = a.to_vec2() * free.powi(3)
        + b.to_vec2() * (3.0 * free * free * t)
        + c.to_vec2() * (3.0 * free * t * t)
        + d.to_vec2() * t.powi(3);
    sum.to_pos2()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_of_the_gallery_is_known() {
        let known = ro_shapes::preset_names();
        for (name, _) in GROUPS.iter().flat_map(|(_, items)| items.iter()) {
            assert!(known.contains(name), "{name}");
        }
    }
}
