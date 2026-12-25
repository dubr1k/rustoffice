//! Операции PDF.

use ro_documents::DocumentKind::{Pdf, Writer};
use ro_i18n::Phrase;

use super::{Field, FieldType, OperationInfo, PAGE, RECT, TEXT, field, same};

pub(super) const OPERATIONS: &[OperationInfo] = &[
    OperationInfo {
        name: "annotate",
        kinds: &[Pdf],
        about: Phrase::new(
            "Добавляет на страницу выделение, подчёркивание, зачёркивание, рамку, заметку, видимую надпись или отметку redaction, содержимое под которой удалит redact.",
            "Adds a highlight, underline, strikeout, rectangle, note, visible text or a redaction mark whose content redact removes.",
        ),
        fields: &[
            PAGE,
            field(
                "shape",
                FieldType::Choice(&[
                    "highlight",
                    "rectangle",
                    "note",
                    "underline",
                    "strikeout",
                    "text",
                    "redaction",
                ]),
                true,
                "вид пометки",
                "annotation kind",
            ),
            RECT,
            TEXT,
            AUTHOR,
            COLOR,
            LETTERS,
        ],
        example: Phrase::new(
            r#"{"op":"annotate","page":1,"shape":"highlight","rect":[72,100,200,14],"text":"Проверить"}"#,
            r#"{"op":"annotate","page":1,"shape":"highlight","rect":[72,100,200,14],"text":"Check"}"#,
        ),
    },
    OperationInfo {
        name: "redact",
        kinds: &[Pdf],
        about: Phrase::new(
            "Безвозвратно удаляет из копии текст, рисунки и пометки внутри области и закрашивает её чёрным. Без page и rect удаляет содержимое под всеми отметками redaction.",
            "Permanently removes text, pictures and annotations inside an area from the copy and paints it black. Without page and rect it applies all redaction marks.",
        ),
        fields: &[
            field(
                "page",
                FieldType::Integer,
                false,
                "номер страницы, нужен вместе с rect",
                "page number, needed together with rect",
            ),
            field(
                "rect",
                FieldType::Rect,
                false,
                "область [x, y, ширина, высота] в пунктах от левого верхнего угла",
                "area [x, y, width, height] in points from the top left corner",
            ),
        ],
        example: same(r#"{"op":"redact","page":1,"rect":[72,100,200,14]}"#),
    },
    OperationInfo {
        name: "draw",
        kinds: &[Pdf],
        about: Phrase::new(
            "Рисует на странице плавные линии через точки. Одна точка — кружок.",
            "Draws smooth lines through points on a page. A single point is a dot.",
        ),
        fields: &[
            PAGE,
            field(
                "strokes",
                FieldType::Strokes,
                true,
                "линии, каждая — список точек [x, y] в пунктах от левого верхнего угла",
                "lines, each a list of [x, y] points from the top left corner",
            ),
            field(
                "width",
                FieldType::Number,
                false,
                "толщина в пунктах, по умолчанию 1.5",
                "width in points, 1.5 by default",
            ),
            COLOR,
            field(
                "text",
                FieldType::Text,
                false,
                "описание рисунка",
                "description of the drawing",
            ),
            AUTHOR,
        ],
        example: same(
            r##"{"op":"draw","page":1,"strokes":[[[72,100],[80,110],[100,84]]],"color":"#38761D"}"##,
        ),
    },
    OperationInfo {
        name: "set_annotation",
        kinds: &[Pdf],
        about: Phrase::new(
            "Меняет цвет новой пометки и кегль надписи, сдвигает пометку, меняет её размер и заменяет изображение. Текст меняет set_text, удаляет delete.",
            "Changes the color of a new annotation and the font size of text, moves and resizes an annotation, replaces an image. set_text changes the text, delete removes it.",
        ),
        fields: &[
            field("at", FieldType::Text, true, "пометка a1", "annotation a1"),
            COLOR,
            LETTERS,
            field(
                "rect",
                FieldType::Rect,
                false,
                "новая рамка, изображение вписывается в неё с сохранением пропорций",
                "new frame, an image is fitted into it with its proportions kept",
            ),
            field(
                "image",
                FieldType::Text,
                false,
                "путь к PNG или JPEG вместо прежнего изображения",
                "path to a PNG or JPEG that replaces the image",
            ),
        ],
        example: same(r#"{"op":"set_annotation","at":"a1","rect":[72,100,200,60]}"#),
    },
    OperationInfo {
        name: "set_content",
        kinds: &[Pdf],
        about: Phrase::new(
            "Сдвигает строку или изображение самой страницы, меняет кегль и цвет строки, размер изображения или само изображение. Текст строки меняет set_text, удаляет delete.",
            "Moves a line or an image of the page itself, changes the size and color of a line, the size of an image or the image. set_text changes the text of a line, delete removes it.",
        ),
        fields: &[
            field(
                "at",
                FieldType::Text,
                true,
                "строка 2/5 или изображение 2/i1",
                "line 2/5 or image 2/i1",
            ),
            field(
                "rect",
                FieldType::Rect,
                false,
                "новое место: у строки важен только левый верхний угол, изображение вписывается с сохранением пропорций",
                "new place: only the top left corner matters for a line, an image is fitted with its proportions kept",
            ),
            field(
                "size",
                FieldType::Number,
                false,
                "кегль строки в пунктах",
                "font size of a line in points",
            ),
            field(
                "color",
                FieldType::Text,
                false,
                "цвет строки #RRGGBB",
                "line color as #RRGGBB",
            ),
            field(
                "image",
                FieldType::Text,
                false,
                "путь к PNG или JPEG вместо изображения страницы",
                "path to a PNG or JPEG that replaces the page image",
            ),
        ],
        example: same(r##"{"op":"set_content","at":"1/2","size":14,"color":"#1F4E79"}"##),
    },
    OperationInfo {
        name: "fill_field",
        kinds: &[Writer, Pdf],
        about: Phrase::new(
            "Заполняет поле формы PDF или элемент управления DOCX. Сценарии и вычисления формы не выполняются.",
            "Fills in a PDF form field or a DOCX content control. Scripts and calculations of the form are not run.",
        ),
        fields: &[
            field(
                "at",
                FieldType::Text,
                true,
                "поле f1 или его полное имя, в DOCX — control:1, тег или название",
                "field f1 or its full name, in DOCX control:1, a tag or a title",
            ),
            field(
                "value",
                FieldType::FieldValue,
                true,
                "текст или вариант из options, true и false для флажка, список вариантов, дата вида 2026-12-22 в DOCX. Пустая строка очищает",
                "text or one of options, true or false for a checkbox, a list of options, a date such as 2026-12-22 in DOCX. An empty string clears the field",
            ),
        ],
        example: Phrase::new(
            r#"{"op":"fill_field","at":"f1","value":"Анна Орлова"}"#,
            r#"{"op":"fill_field","at":"f1","value":"Anna Orlova"}"#,
        ),
    },
    OperationInfo {
        name: "recognize",
        kinds: &[Pdf],
        about: Phrase::new(
            "Распознаёт область страницы через установленный Tesseract и добавляет невидимый текстовый слой. Без rect читает все сканы страницы, без page — все сканы документа. Места, где текст уже есть, пропускаются.",
            "Recognizes a page area with an installed Tesseract and adds an invisible text layer. Without rect it reads all scans of the page, without page all scans of the document. Places that already have text are skipped.",
        ),
        fields: &[
            field(
                "page",
                FieldType::Integer,
                false,
                "номер страницы, без него распознаётся весь документ",
                "page number, the whole document is recognized without it",
            ),
            field(
                "rect",
                FieldType::Rect,
                false,
                "область [x, y, ширина, высота] в пунктах от левого верхнего угла",
                "area [x, y, width, height] in points from the top left corner",
            ),
            field(
                "languages",
                FieldType::Text,
                false,
                "языки Tesseract, по умолчанию rus+eng",
                "Tesseract languages, rus+eng by default",
            ),
        ],
        example: same(
            r#"{"op":"recognize","page":1,"rect":[72,100,300,200],"languages":"rus+eng"}"#,
        ),
    },
    OperationInfo {
        name: "add_text_layer",
        kinds: &[Pdf],
        about: Phrase::new(
            "Добавляет невидимый слой из уже проверенных слов с координатами.",
            "Adds an invisible layer made of reviewed words with coordinates.",
        ),
        fields: &[
            PAGE,
            RECT,
            field(
                "language",
                FieldType::Text,
                false,
                "язык текста",
                "text language",
            ),
            field("words", FieldType::Words, true, "слова", "words"),
        ],
        example: Phrase::new(
            r#"{"op":"add_text_layer","page":1,"rect":[72,100,300,40],"language":"rus","words":[{"text":"Счёт","rect":[72,100,40,14]}]}"#,
            r#"{"op":"add_text_layer","page":1,"rect":[72,100,300,40],"language":"rus","words":[{"text":"Invoice","rect":[72,100,40,14]}]}"#,
        ),
    },
    OperationInfo {
        name: "add_page_labels",
        kinds: &[Pdf],
        about: Phrase::new(
            "Ставит видимые колонтитулы на страницах PDF. Номера фиксируются при вставке.",
            "Adds visible PDF headers or footers. Numbers are fixed at insertion.",
        ),
        fields: &[
            PAGES,
            field(
                "top",
                FieldType::Flag,
                false,
                "сверху, по умолчанию снизу",
                "at the top, defaults to bottom",
            ),
            field(
                "numbering",
                FieldType::Choice(&[
                    "decimal",
                    "none",
                    "roman_upper",
                    "roman_lower",
                    "letters_upper",
                    "letters_lower",
                ]),
                false,
                "по умолчанию decimal, none оставляет только текст",
                "decimal by default, none for text alone",
            ),
            field(
                "start",
                FieldType::Integer,
                false,
                "первый номер, по умолчанию 1",
                "first number, default 1",
            ),
            field(
                "digits",
                FieldType::Integer,
                false,
                "ширина десятичного номера с нулями, от 1 до 10",
                "zero-padded decimal width, 1 to 10",
            ),
            field(
                "prefix",
                FieldType::Text,
                false,
                "текст перед номером",
                "text before the number",
            ),
            field(
                "suffix",
                FieldType::Text,
                false,
                "текст после номера",
                "text after the number",
            ),
        ],
        example: same(r#"{"op":"add_page_labels","at":"1:3","prefix":"A-","start":17,"digits":5}"#),
    },
    OperationInfo {
        name: "rotate_page",
        kinds: &[Pdf],
        about: Phrase::new(
            "Поворачивает страницу 2 или страницы 2:4 по часовой стрелке вместе с пометками.",
            "Rotates page 2 or pages 2:4 clockwise together with their annotations.",
        ),
        fields: &[
            PAGES,
            field(
                "degrees",
                FieldType::Integer,
                true,
                "90, 180 или 270",
                "90, 180 or 270",
            ),
        ],
        example: same(r#"{"op":"rotate_page","at":"2","degrees":90}"#),
    },
    OperationInfo {
        name: "move_page",
        kinds: &[Pdf],
        about: Phrase::new(
            "Переставляет страницу или несколько страниц подряд.",
            "Moves a page or several consecutive pages.",
        ),
        fields: &[
            PAGES,
            field(
                "to",
                FieldType::Integer,
                true,
                "номер, который получит первая из них",
                "the number the first of them gets",
            ),
        ],
        example: same(r#"{"op":"move_page","at":"2:3","to":1}"#),
    },
    OperationInfo {
        name: "add_page",
        kinds: &[Pdf],
        about: Phrase::new("Вставляет пустую страницу.", "Inserts a blank page."),
        fields: &[
            TO,
            field(
                "size",
                FieldType::Size,
                false,
                "ширина и высота в пунктах, по умолчанию как у соседней страницы",
                "width and height in points, the size of the page next to it by default",
            ),
        ],
        example: same(r#"{"op":"add_page","to":2,"size":[595,842]}"#),
    },
    OperationInfo {
        name: "import_pages",
        kinds: &[Pdf],
        about: Phrase::new(
            "Вставляет страницы другого файла PDF. Несколько таких операций объединяют файлы.",
            "Inserts pages of another PDF file. Several of these operations merge files.",
        ),
        fields: &[
            field(
                "document",
                FieldType::Text,
                true,
                "путь разрешённого для чтения файла PDF",
                "path to a PDF file allowed for reading",
            ),
            field(
                "source_revision",
                FieldType::Text,
                true,
                "ревизия этого файла из inspect",
                "revision of that file from inspect",
            ),
            field(
                "pages",
                FieldType::Pages,
                false,
                "страницы источника по порядку вставки, по умолчанию все",
                "source pages in the order of insertion, all by default",
            ),
            TO,
        ],
        example: same(
            r#"{"op":"import_pages","document":"/data/source.pdf","source_revision":"REVISION","pages":[1,3],"to":2}"#,
        ),
    },
    OperationInfo {
        name: "keep_pages",
        kinds: &[Pdf],
        about: Phrase::new(
            "Оставляет только названные страницы в названном порядке. Так файл делится на части: один запрос на каждую.",
            "Keeps only the listed pages in the listed order. This splits a file: one request per part.",
        ),
        fields: &[field(
            "pages",
            FieldType::Pages,
            true,
            "номера страниц",
            "page numbers",
        )],
        example: same(r#"{"op":"keep_pages","pages":[1,2]}"#),
    },
    OperationInfo {
        name: "add_bookmark",
        kinds: &[Pdf],
        about: Phrase::new(
            "Добавляет закладку на страницу: внутрь parent, следом за after или в конец списка.",
            "Adds a bookmark to a page: inside parent, right after another one or at the end of the list.",
        ),
        fields: &[
            TEXT,
            PAGE,
            HEIGHT,
            field(
                "after",
                FieldType::Text,
                false,
                "закладка, за которой встанет новая",
                "the bookmark the new one follows",
            ),
            field(
                "parent",
                FieldType::Text,
                false,
                "закладка, внутрь которой встанет новая",
                "the bookmark the new one goes inside",
            ),
        ],
        example: Phrase::new(
            r#"{"op":"add_bookmark","text":"Условия оплаты","page":2,"y":120}"#,
            r#"{"op":"add_bookmark","text":"Payment terms","page":2,"y":120}"#,
        ),
    },
    OperationInfo {
        name: "set_bookmark",
        kinds: &[Pdf],
        about: Phrase::new(
            "Направляет закладку на другое место. Название меняет set_text, удаляет delete.",
            "Points a bookmark to another place. set_text changes the title, delete removes it.",
        ),
        fields: &[BOOKMARK, PAGE, HEIGHT],
        example: same(r#"{"op":"set_bookmark","at":"b1","page":3}"#),
    },
    OperationInfo {
        name: "move_bookmark",
        kinds: &[Pdf],
        about: Phrase::new(
            "Сдвигает закладку вместе с вложенными на одно место.",
            "Moves a bookmark with everything inside it by one place.",
        ),
        fields: &[
            BOOKMARK,
            field(
                "to",
                FieldType::Choice(&["up", "down", "inside", "outside"]),
                true,
                "выше, ниже, внутрь предыдущей или на уровень выше",
                "up, down, inside the previous one or one level out",
            ),
        ],
        example: same(r#"{"op":"move_bookmark","at":"b2","to":"inside"}"#),
    },
];

const AUTHOR: Field = field("author", FieldType::Text, false, "автор", "author");
const COLOR: Field = field(
    "color",
    FieldType::Text,
    false,
    "цвет #RRGGBB",
    "color as #RRGGBB",
);
const LETTERS: Field = field(
    "size",
    FieldType::Number,
    false,
    "кегль надписи от 4 до 144, по умолчанию 12",
    "font size of text from 4 to 144, 12 by default",
);
const BOOKMARK: Field = field("at", FieldType::Text, true, "закладка b1", "bookmark b1");
const HEIGHT: Field = field(
    "y",
    FieldType::Number,
    false,
    "место на странице в пунктах от верхнего края, по умолчанию её начало",
    "place on the page in points from its top edge, the top of the page by default",
);

const PAGES: Field = field(
    "at",
    FieldType::Text,
    true,
    "страница 2 или страницы 2:4",
    "page 2 or pages 2:4",
);
const TO: Field = field(
    "to",
    FieldType::Integer,
    false,
    "номер, который получит первая новая страница, по умолчанию в конец",
    "the number the first new page gets, appended by default",
);
