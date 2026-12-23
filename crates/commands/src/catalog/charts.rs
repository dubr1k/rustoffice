//! Диаграммы. Вид задают одни и те же поля, данные и место у каждого формата
//! свои, поэтому описаний несколько.

use ro_documents::DocumentKind::{Sheets, Slides, Writer};
use ro_i18n::Phrase;

use super::{AT, Field, FieldType, OperationInfo, field};

const SERIES_IN: Field = field(
    "series_in",
    FieldType::Choice(crate::chart::SERIES_IN),
    false,
    "как лежат ряды: по столбцам или по строкам, без него рядов меньше, чем точек",
    "whether each column or each row is a series, by default there are fewer series than points",
);
const KIND: Field = field(
    "kind",
    FieldType::Choice(crate::chart::KIND),
    false,
    "вид диаграммы: у scatter и bubble первый ряд ячеек — X, у stock три или четыре ряда цен",
    "chart kind: scatter and bubble take X from the first series of cells, stock needs three or four price series",
);
const GROUPING: Field = field(
    "grouping",
    FieldType::Choice(crate::chart::GROUPING),
    false,
    "рядом, накоплением или долями для column, bar, line и area",
    "side by side, stacked or shares for column, bar, line and area",
);
const HOLE: Field = field(
    "hole",
    FieldType::Number,
    false,
    "отверстие pie в процентах радиуса, 0 убирает его",
    "pie hole as a percentage of the radius, 0 removes it",
);
const TITLE: Field = field(
    "title",
    FieldType::Text,
    false,
    "название, пустая строка убирает его",
    "title, an empty string removes it",
);
const LEGEND: Field = field(
    "legend",
    FieldType::Choice(crate::chart::LEGEND),
    false,
    "место легенды",
    "legend position",
);
const LABELS: Field = field(
    "labels",
    FieldType::Choices(crate::chart::LABELS),
    false,
    "что подписать у точек: percent только у pie, none убирает подписи",
    "what to print next to the points: percent only for pie, none removes the labels",
);
const PALETTE: Field = field(
    "palette",
    FieldType::Choice(crate::chart::PALETTE),
    false,
    "цвета темы, оттенки одного из них или серые тона",
    "theme colors, shades of one of them or gray",
);
const X_TITLE: Field = field(
    "x_title",
    FieldType::Text,
    false,
    "название оси категорий или X",
    "title of the category or X axis",
);
const Y_TITLE: Field = field(
    "y_title",
    FieldType::Text,
    false,
    "название оси значений",
    "title of the value axis",
);
const SECOND_TITLE: Field = field(
    "second_title",
    FieldType::Text,
    false,
    "название второй оси значений",
    "title of the second value axis",
);
const GRID: Field = field(
    "grid",
    FieldType::Flag,
    false,
    "линии сетки оси значений",
    "grid lines of the value axis",
);
const LOW: Field = field(
    "low",
    FieldType::Number,
    false,
    "нижняя граница оси значений",
    "lower bound of the value axis",
);
const HIGH: Field = field(
    "high",
    FieldType::Number,
    false,
    "верхняя граница оси значений",
    "upper bound of the value axis",
);
const AUTO_BOUNDS: Field = field(
    "auto_bounds",
    FieldType::Flag,
    false,
    "true подбирает границы оси по данным",
    "true fits the axis bounds to the data",
);
const SERIES: Field = field(
    "series",
    FieldType::ChartSeries,
    false,
    "вид отдельных рядов по номерам с единицы",
    "looks of single series, numbered from 1",
);
const TO: Field = field(
    "to",
    FieldType::Text,
    false,
    "ячейка под левым верхним углом",
    "the cell under the top left corner",
);
const WIDTH: Field = field(
    "width",
    FieldType::Number,
    false,
    "ширина в пунктах, вместе с height",
    "width in points, together with height",
);
const HEIGHT: Field = field(
    "height",
    FieldType::Number,
    false,
    "высота в пунктах, вместе с width",
    "height in points, together with width",
);
const RECT: Field = field(
    "rect",
    FieldType::Rect,
    false,
    "x, y, ширина и высота в пунктах, по умолчанию середина слайда",
    "x, y, width and height in points, the middle of the slide by default",
);
const RANGE: Field = field(
    "data",
    FieldType::ChartData,
    false,
    "диапазон с заголовками, обязателен для новой диаграммы, одна ячейка означает область вокруг неё",
    "a range with headings, required for a new chart, a single cell stands for the area around it",
);
const ROWS: Field = field(
    "data",
    FieldType::ChartData,
    false,
    "вся таблица строками: сверху названия рядов, слева категории, обязательна для новой диаграммы",
    "the whole table as rows: series names on top, categories on the left, required for a new chart",
);

/// Поля операции: сначала данные, затем вид, затем место.
macro_rules! fields {
    ($data:ident $(, $place:ident)*) => {
        &[
            AT, $data, SERIES_IN, KIND, GROUPING, HOLE, TITLE, LEGEND, LABELS, PALETTE, X_TITLE, Y_TITLE, SECOND_TITLE, GRID, LOW, HIGH, AUTO_BOUNDS, SERIES,
            $($place,)*
        ]
    };
}

pub(super) const OPERATIONS: &[OperationInfo] = &[
    OperationInfo {
        name: "insert_chart",
        kinds: &[Sheets],
        about: Phrase::new(
            "Строит диаграмму по ячейкам и ставит её углом на ячейку at. Первая строка и первый столбец с текстом становятся названиями рядов и категориями.",
            "Draws a chart from cells with its corner on the cell at. A first row and a first column of text become series names and categories.",
        ),
        fields: fields!(RANGE, TO, WIDTH, HEIGHT),
        example: Phrase::new(
            r#"{"op":"insert_chart","at":"Итоги!D2","data":"Итоги!A1:B5","kind":"column","title":"Продажи"}"#,
            r#"{"op":"insert_chart","at":"Totals!D2","data":"Totals!A1:B5","kind":"column","title":"Sales"}"#,
        ),
    },
    OperationInfo {
        name: "set_chart",
        kinds: &[Sheets],
        about: Phrase::new(
            "Меняет данные, вид, место и размер диаграммы с адресом Лист1/chart1. Не указанное остаётся прежним. Удаляет диаграмму delete.",
            "Changes the data, looks, place and size of a chart named Sheet1/chart1. Omitted properties stay as they are. delete removes the chart.",
        ),
        fields: fields!(RANGE, TO, WIDTH, HEIGHT),
        example: Phrase::new(
            r##"{"op":"set_chart","at":"Итоги/chart1","kind":"line","legend":"bottom","series":[{"index":1,"color":"#1F6FC4"}]}"##,
            r##"{"op":"set_chart","at":"Totals/chart1","kind":"line","legend":"bottom","series":[{"index":1,"color":"#1F6FC4"}]}"##,
        ),
    },
    OperationInfo {
        name: "insert_chart",
        kinds: &[Slides],
        about: Phrase::new(
            "Ставит на слайд диаграмму со вложенной книгой данных.",
            "Puts a chart with an embedded data workbook on a slide.",
        ),
        fields: fields!(ROWS, RECT),
        example: Phrase::new(
            r#"{"op":"insert_chart","at":"s257","kind":"column","data":[["","План","Факт"],["Январь",10,12.5],["Февраль",20,18]]}"#,
            r#"{"op":"insert_chart","at":"s257","kind":"column","data":[["","Plan","Actual"],["January",10,12.5],["February",20,18]]}"#,
        ),
    },
    OperationInfo {
        name: "set_chart",
        kinds: &[Slides],
        about: Phrase::new(
            "Меняет вид диаграммы и её данные вместе со вложенной книгой. Место меняет set_frame. Не указанное остаётся прежним.",
            "Changes the looks of a chart and its data together with the embedded workbook. set_frame moves it. Omitted properties stay as they are.",
        ),
        fields: fields!(ROWS),
        example: Phrase::new(
            r##"{"op":"set_chart","at":"s257/o4","kind":"line","legend":"bottom","series":[{"index":1,"color":"#1F6FC4"}]}"##,
            r##"{"op":"set_chart","at":"s257/o4","kind":"line","legend":"bottom","series":[{"index":1,"color":"#1F6FC4"}]}"##,
        ),
    },
    OperationInfo {
        name: "insert_chart",
        kinds: &[Writer],
        about: Phrase::new(
            "Ставит в конец абзаца диаграмму со вложенной книгой данных. Без width и height она занимает ширину текста, но не больше 432 пунктов.",
            "Puts a chart with an embedded data workbook at the end of a paragraph. Without width and height it takes the text width, up to 432 points.",
        ),
        fields: fields!(ROWS, WIDTH, HEIGHT),
        example: Phrase::new(
            r#"{"op":"insert_chart","at":"p1","kind":"column","data":[["","План","Факт"],["Январь",10,12.5],["Февраль",20,18]]}"#,
            r#"{"op":"insert_chart","at":"p1","kind":"column","data":[["","Plan","Actual"],["January",10,12.5],["February",20,18]]}"#,
        ),
    },
    OperationInfo {
        name: "set_chart",
        kinds: &[Writer],
        about: Phrase::new(
            "Меняет вид, размер и данные единственной диаграммы абзаца вместе со вложенной книгой. Обтекание задаёт set_layout. Не указанное остаётся прежним.",
            "Changes the looks, size and data of the only chart in a paragraph together with the embedded workbook. set_layout sets the wrapping. Omitted properties stay as they are.",
        ),
        fields: fields!(ROWS, WIDTH, HEIGHT),
        example: Phrase::new(
            r##"{"op":"set_chart","at":"p1","kind":"line","legend":"bottom","series":[{"index":1,"color":"#1F6FC4"}]}"##,
            r##"{"op":"set_chart","at":"p1","kind":"line","legend":"bottom","series":[{"index":1,"color":"#1F6FC4"}]}"##,
        ),
    },
];
