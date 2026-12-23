//! Фигуры и надписи листа и документа. У слайда свои операции: его фигуры стоят в
//! координатах слайда.

use ro_documents::DocumentKind::{Sheets, Writer};
use ro_i18n::Phrase;

use super::{AT, Field, FieldType, OperationInfo, field};

const SHAPE: Field = field(
    "shape",
    FieldType::Text,
    false,
    "text, arrow, схема SmartArt list, process, cycle, hierarchy или имя фигуры DrawingML: rect, roundRect, ellipse, rightArrow; обязательно для новой фигуры",
    "text, arrow, a SmartArt diagram list, process, cycle, hierarchy or a DrawingML shape name: rect, roundRect, ellipse, rightArrow; required for a new shape",
);
const TEXT: Field = field(
    "text",
    FieldType::Text,
    false,
    "весь текст внутри, абзацы разделяет перевод строки; у схемы строка — узел, табуляция в начале задаёт уровень",
    "the whole text inside, a line feed separates paragraphs; in a diagram a line is a node and leading tabs set its level",
);
const FILL: Field = field(
    "fill",
    FieldType::Text,
    false,
    "#RRGGBB, цвет темы вроде accent1 или none",
    "#RRGGBB, a theme color such as accent1 or none",
);
const LINE: Field = field(
    "line",
    FieldType::Text,
    false,
    "цвет контура так же, как fill",
    "outline color, written like fill",
);
const LINE_WIDTH: Field = field(
    "line_width",
    FieldType::Number,
    false,
    "толщина контура в пунктах",
    "outline width in points",
);
const DASH: Field = field(
    "dash",
    FieldType::Text,
    false,
    "штрих контура: solid, sysDot, sysDash, dash, dashDot, lgDash",
    "outline dash: solid, sysDot, sysDash, dash, dashDot, lgDash",
);
const ARROWS: Field = field(
    "arrows",
    FieldType::Choice(crate::figure::ARROWS),
    false,
    "наконечники линии",
    "line arrowheads",
);
const SHADOW: Field = field(
    "shadow",
    FieldType::Flag,
    false,
    "мягкая тень",
    "soft shadow",
);
const SIZE: Field = field(
    "size",
    FieldType::Number,
    false,
    "кегль в пунктах",
    "font size in points",
);
const BOLD: Field = field(
    "bold",
    FieldType::Flag,
    false,
    "полужирный текст",
    "bold text",
);
const ITALIC: Field = field("italic", FieldType::Flag, false, "курсив", "italic text");
const UNDERLINE: Field = field(
    "underline",
    FieldType::Flag,
    false,
    "подчёркнутый текст",
    "underlined text",
);
const COLOR: Field = field(
    "color",
    FieldType::Text,
    false,
    "цвет текста: #RRGGBB или цвет темы",
    "text color: #RRGGBB or a theme color",
);
const FONT: Field = field(
    "font",
    FieldType::Text,
    false,
    "имя шрифта, пустая строка возвращает шрифт темы",
    "font name, an empty string restores the theme font",
);
const ALIGN: Field = field(
    "align",
    FieldType::Choice(&["start", "center", "end", "justify"]),
    false,
    "выравнивание текста",
    "text alignment",
);
const VERTICAL: Field = field(
    "vertical",
    FieldType::Choice(&["top", "center", "bottom"]),
    false,
    "положение текста по высоте",
    "vertical position of the text",
);
const ROTATION: Field = field(
    "rotation",
    FieldType::Number,
    false,
    "поворот в градусах по часовой стрелке",
    "rotation in degrees clockwise",
);
const DESCRIPTION: Field = field(
    "description",
    FieldType::Text,
    false,
    "описание для программ чтения с экрана",
    "alternative text for screen readers",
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

const WRAP: Field = field(
    "wrap",
    FieldType::Choice(&["inline", "left", "right", "front", "behind"]),
    false,
    "место в тексте: в строке, с обтеканием у края, перед текстом или за ним",
    "place in the text: in line, wrapped at an edge, in front of the text or behind it",
);
const X: Field = field(
    "x",
    FieldType::Number,
    false,
    "отступ от левого края колонки в пунктах для front и behind",
    "offset from the left edge of the column in points for front and behind",
);
const Y: Field = field(
    "y",
    FieldType::Number,
    false,
    "отступ от начала абзаца в пунктах для front и behind",
    "offset from the top of the paragraph in points for front and behind",
);

/// Поля операции: сначала вид и текст, затем место.
macro_rules! fields {
    ($($place:ident),*) => {
        &[
            AT, SHAPE, TEXT, FILL, LINE, LINE_WIDTH, DASH, ARROWS, SHADOW, SIZE, BOLD, ITALIC,
            UNDERLINE, COLOR, FONT, ALIGN, VERTICAL, ROTATION, DESCRIPTION,
            $($place,)*
        ]
    };
}

pub(super) const OPERATIONS: &[OperationInfo] = &[
    OperationInfo {
        name: "insert_shape",
        kinds: &[Sheets],
        about: Phrase::new(
            "Кладёт на лист фигуру, надпись или стрелку углом на ячейку at.",
            "Puts a shape, a text box or an arrow on a sheet with its corner on the cell at.",
        ),
        fields: fields!(TO, WIDTH, HEIGHT),
        example: Phrase::new(
            r##"{"op":"insert_shape","at":"Итоги!D2","shape":"roundRect","text":"План выполнен","fill":"#1F6FC4","width":160,"height":48}"##,
            r##"{"op":"insert_shape","at":"Totals!D2","shape":"roundRect","text":"On plan","fill":"#1F6FC4","width":160,"height":48}"##,
        ),
    },
    OperationInfo {
        name: "set_shape",
        kinds: &[Sheets],
        about: Phrase::new(
            "Меняет вид, текст, место и размер фигуры с адресом Лист1/shape1. Не указанное остаётся прежним. Удаляет фигуру delete.",
            "Changes the look, text, place and size of a shape named Sheet1/shape1. Omitted properties stay as they are. delete removes the shape.",
        ),
        fields: fields!(TO, WIDTH, HEIGHT),
        example: Phrase::new(
            r#"{"op":"set_shape","at":"Итоги/shape1","text":"Готово","bold":true,"line":"none"}"#,
            r#"{"op":"set_shape","at":"Totals/shape1","text":"Done","bold":true,"line":"none"}"#,
        ),
    },
    OperationInfo {
        name: "insert_shape",
        kinds: &[Writer],
        about: Phrase::new(
            "Ставит фигуру, надпись или стрелку в конец абзаца at, по умолчанию в строку.",
            "Puts a shape, a text box or an arrow at the end of the paragraph at, in line by default.",
        ),
        fields: fields!(WRAP, X, Y, WIDTH, HEIGHT),
        example: Phrase::new(
            r##"{"op":"insert_shape","at":"p2","shape":"text","text":"Черновик","fill":"#FFF4CC","width":160,"height":40}"##,
            r##"{"op":"insert_shape","at":"p2","shape":"text","text":"Draft","fill":"#FFF4CC","width":160,"height":40}"##,
        ),
    },
    OperationInfo {
        name: "set_shape",
        kinds: &[Writer],
        about: Phrase::new(
            "Меняет вид, текст, место и размер фигуры с адресом p2/shape1. Не указанное остаётся прежним. Удаляет фигуру delete с тем же адресом.",
            "Changes the look, text, place and size of a shape named p2/shape1. Omitted properties stay as they are. delete with the same address removes the shape.",
        ),
        fields: fields!(WRAP, X, Y, WIDTH, HEIGHT),
        example: Phrase::new(
            r#"{"op":"set_shape","at":"p2/shape1","text":"Готово","wrap":"front","x":300,"y":0}"#,
            r#"{"op":"set_shape","at":"p2/shape1","text":"Done","wrap":"front","x":300,"y":0}"#,
        ),
    },
];
