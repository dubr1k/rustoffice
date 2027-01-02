//! Операции, общие для нескольких редакторов.

use ro_documents::DocumentKind::{Latex, Markdown, Pdf, Sheets, Slides, Writer};
use ro_i18n::Phrase;

use super::{AT, Field, FieldType, OperationInfo, PAGE, TEXT, WHERE, field, same};

const AUTHOR: Field = field(
    "author",
    FieldType::Text,
    false,
    "имя автора, по умолчанию RustOffice",
    "the author name, RustOffice by default",
);

/// Имена `ro_inspection::Trace`.
const TRACES: &[&str] = &[
    "revisions",
    "comments",
    "hidden_sheets",
    "hidden_lines",
    "hidden_slides",
    "notes",
    "outside",
    "remarks",
    "annotations",
    "properties",
];

pub(super) const OPERATIONS: &[OperationInfo] = &[
    OperationInfo {
        name: "replace_text",
        kinds: &[Writer, Slides, Markdown, Latex],
        about: Phrase::new(
            "Заменяет одно вхождение текста и сохраняет его оформление. Если вхождений несколько, нужен at или occurrence.",
            "Replaces one occurrence of text and keeps its formatting. Several occurrences need at or occurrence.",
        ),
        fields: &[
            WHERE,
            field(
                "find",
                FieldType::Text,
                true,
                "искомый текст с учётом регистра",
                "text to find, case sensitive",
            ),
            field("with", FieldType::Text, true, "замена", "the replacement"),
            field(
                "occurrence",
                FieldType::Integer,
                false,
                "номер вхождения с единицы",
                "occurrence number starting from 1",
            ),
        ],
        example: Phrase::new(
            r#"{"op":"replace_text","at":"p3","find":"черновик","with":"отчёт"}"#,
            r#"{"op":"replace_text","at":"p3","find":"draft","with":"report"}"#,
        ),
    },
    OperationInfo {
        name: "set_text",
        kinds: &[Writer, Sheets, Slides, Markdown, Latex, Pdf],
        about: Phrase::new(
            "Заменяет весь текст абзаца, фигуры, примечания, строк, заголовка Markdown, раздела LaTeX, пометки PDF или распознанного слова. В XLSX только текст примечания.",
            "Replaces the whole text of a paragraph, shape, comment, lines, Markdown heading, LaTeX section title, PDF annotation or recognized word. In XLSX only the text of a comment.",
        ),
        fields: &[AT, TEXT],
        example: Phrase::new(
            r#"{"op":"set_text","at":"s256/title","text":"Итоги месяца"}"#,
            r#"{"op":"set_text","at":"s256/title","text":"Monthly results"}"#,
        ),
    },
    OperationInfo {
        name: "insert_after",
        kinds: &[Writer, Markdown, Latex],
        about: Phrase::new(
            "Добавляет абзацы или строки после указанного места. Каждая строка текста — отдельный абзац.",
            "Adds paragraphs or lines after the given place. Every line of text becomes a paragraph.",
        ),
        fields: &[
            AT,
            TEXT,
            field(
                "style",
                FieldType::Text,
                false,
                "стиль абзаца, только для DOCX",
                "paragraph style, DOCX only",
            ),
        ],
        example: Phrase::new(
            r#"{"op":"insert_after","at":"p3","text":"Новый абзац"}"#,
            r#"{"op":"insert_after","at":"p3","text":"New paragraph"}"#,
        ),
    },
    OperationInfo {
        name: "delete",
        kinds: &[Writer, Sheets, Slides, Markdown, Latex, Pdf],
        about: Phrase::new(
            "Удаляет абзацы, таблицу DOCX с адресом t1, примечание, строки Markdown и LaTeX, содержимое ячеек, слайд, фигуру, пометку, ссылку (2/l1) или страницы PDF.",
            "Deletes paragraphs, a DOCX table named t1, a comment, Markdown and LaTeX lines, cell contents, a slide, a shape, a PDF annotation, a PDF link (2/l1) or PDF pages.",
        ),
        fields: &[AT],
        example: same(r#"{"op":"delete","at":"p4"}"#),
    },
    OperationInfo {
        name: "format",
        kinds: &[Writer, Sheets, Slides],
        about: Phrase::new(
            "Меняет оформление текста, абзацев или ячеек. Не указанные свойства сохраняются.",
            "Changes the look of text, paragraphs or cells. Omitted properties stay as they are.",
        ),
        fields: &[
            AT,
            field(
                "find",
                FieldType::Text,
                false,
                "часть текста, только DOCX и PPTX",
                "part of the text, DOCX and PPTX only",
            ),
            field(
                "layout",
                FieldType::Choice(&[
                    "before",
                    "after",
                    "left",
                    "right",
                    "first",
                    "tab",
                    "tabs",
                    "exact",
                    "at_least",
                    "multiple",
                    "column_width",
                    "image_width",
                    "image_height",
                    "image_wrap",
                    "image_crop",
                    "image_correction",
                    "image_rotation",
                    "width",
                    "height",
                    "orientation",
                    "margin_left",
                    "margin_right",
                    "margin_top",
                    "margin_bottom",
                    "columns",
                    "column_gap",
                    "column_widths",
                    "section",
                    "different_first",
                    "start",
                    "header",
                    "footer",
                    "first_header",
                    "first_footer",
                    "different_even",
                    "even_header",
                    "even_footer",
                    "own_header",
                    "own_footer",
                    "own_first_header",
                    "own_first_footer",
                    "own_even_header",
                    "own_even_footer",
                    "header_distance",
                    "footer_distance",
                ]),
                false,
                "Свойство разметки DOCX",
                "DOCX layout property",
            ),
            field(
                "layout_value",
                FieldType::Text,
                false,
                "Значение layout строкой. Длины в пунктах, before и after также принимают auto или inherit, номер страницы {PAGE}, число страниц {PAGES}, tabs — позиции через пробел в виде 72, 200:center или 450:right:dots, none убирает все, image_wrap — inline, left, right, front или behind, image_crop (Writer и Slides) — проценты слева, сверху, справа и снизу или none, image_correction — яркость и контраст в процентах от −100 до 100 или none, image_rotation — 0, 90, 180 или 270, section — next_page, continuous, even_page, odd_page или none, column_widths — ширина:промежуток через пробел, own_footer — true для своего колонтитула раздела или false для общего с предыдущим",
                "String for layout. Lengths in points, before and after also accept auto or inherit, page number {PAGE}, page count {PAGES}, tabs takes space-separated stops such as 72, 200:center or 450:right:dots, none removes all, image_wrap takes inline, left, right, front or behind, image_crop (Writer and Slides) takes percentages from the left, top, right and bottom or none, image_correction takes brightness and contrast percentages from -100 to 100 or none, image_rotation takes 0, 90, 180 or 270, section takes next_page, continuous, even_page, odd_page or none, column_widths takes space-separated width:gap, own_footer takes true for a footer of its own or false to share the previous one",
            ),
            field(
                "keep_next",
                FieldType::Flag,
                false,
                "не отрывать от следующего, только DOCX",
                "keep with next, DOCX only",
            ),
            field(
                "keep_lines",
                FieldType::Flag,
                false,
                "не разрывать абзац, только DOCX",
                "keep lines together, DOCX only",
            ),
            field(
                "page_break_before",
                FieldType::Flag,
                false,
                "с новой страницы, только DOCX",
                "page break before, DOCX only",
            ),
            field(
                "widow_control",
                FieldType::Flag,
                false,
                "запрет висячих строк, только DOCX",
                "widow/orphan control, DOCX only",
            ),
            field("bold", FieldType::Flag, false, "полужирный", "bold"),
            field("italic", FieldType::Flag, false, "курсив", "italic"),
            field(
                "underline",
                FieldType::Flag,
                false,
                "подчёркивание",
                "underline",
            ),
            field(
                "strike",
                FieldType::Flag,
                false,
                "зачёркивание",
                "strikethrough",
            ),
            field(
                "size",
                FieldType::Number,
                false,
                "кегль в пунктах",
                "font size in points",
            ),
            field(
                "font",
                FieldType::Text,
                false,
                "имя шрифта, кроме Markdown, LaTeX и PDF",
                "font name, except Markdown, LaTeX and PDF",
            ),
            field(
                "color",
                FieldType::Text,
                false,
                "цвет текста #RRGGBB, в PPTX также имя цвета темы, например accent1",
                "text color #RRGGBB, in PPTX also a theme color name such as accent1",
            ),
            field(
                "fill",
                FieldType::Text,
                false,
                "заливка ячеек #RRGGBB или none, только XLSX",
                "cell fill #RRGGBB or none, XLSX only",
            ),
            field(
                "align",
                FieldType::Choice(&["start", "center", "end", "justify"]),
                false,
                "выравнивание абзаца целиком или ячеек. justify в DOCX и PPTX",
                "alignment of the whole paragraph or cells. justify in DOCX and PPTX",
            ),
            field(
                "vertical",
                FieldType::Choice(&["top", "center", "bottom"]),
                false,
                "положение текста по высоте ячейки, только XLSX",
                "vertical position of the text in a cell, XLSX only",
            ),
            field(
                "wrap",
                FieldType::Flag,
                false,
                "перенос текста в ячейке, только XLSX",
                "wrap text in a cell, XLSX only",
            ),
            field(
                "indent",
                FieldType::Number,
                false,
                "отступ текста в ячейке, только XLSX",
                "text indent in a cell, XLSX only",
            ),
            field(
                "list",
                FieldType::Choice(&["none", "bullets", "numbers"]),
                false,
                "список, DOCX и PPTX. Другие виды, уровень и нумерацию в DOCX задаёт set_list",
                "list, DOCX and PPTX. Other kinds, the level and numbering in DOCX are set by set_list",
            ),
            field(
                "number_format",
                FieldType::Text,
                false,
                "числовой формат Excel, только XLSX",
                "Excel number format, XLSX only",
            ),
            field(
                "locked",
                FieldType::Flag,
                false,
                "закрыта ли ячейка на защищённом листе, только XLSX",
                "whether a protected sheet locks the cell, XLSX only",
            ),
            field(
                "hide_formula",
                FieldType::Flag,
                false,
                "прячет ли защищённый лист формулу, только XLSX",
                "whether a protected sheet hides the formula, XLSX only",
            ),
        ],
        example: same(r##"{"op":"format","at":"p1","bold":true,"color":"#1F4E79"}"##),
    },
    OperationInfo {
        name: "add_image",
        kinds: &[Slides, Pdf],
        about: Phrase::new(
            "Кладёт на страницу или слайд изображение PNG или JPEG из файла. Пропорции сохраняются.",
            "Places a PNG or JPEG image from a file on a page or slide. Proportions are kept.",
        ),
        fields: &[
            PAGE,
            field(
                "image",
                FieldType::Text,
                true,
                "путь к изображению в разрешённой папке",
                "path to the image in an allowed folder",
            ),
            field(
                "rect",
                FieldType::Rect,
                false,
                "область в пунктах, в которую вписывается изображение. По умолчанию середина страницы",
                "area in points the image is fitted into. The middle of the page by default",
            ),
            field(
                "text",
                FieldType::Text,
                false,
                "описание изображения",
                "description of the image",
            ),
            field("author", FieldType::Text, false, "автор", "author"),
        ],
        example: Phrase::new(
            r#"{"op":"add_image","page":1,"image":"печать.png","rect":[380,640,120,120],"text":"Печать"}"#,
            r#"{"op":"add_image","page":1,"image":"stamp.png","rect":[380,640,120,120],"text":"Stamp"}"#,
        ),
    },
    OperationInfo {
        name: "set_hidden",
        kinds: &[Slides, Sheets],
        about: Phrase::new(
            "Скрывает слайд в показе, лист книги, её строки или столбцы либо возвращает их.",
            "Hides a slide from the show, a workbook sheet or its rows or columns, or brings them back.",
        ),
        fields: &[
            field(
                "at",
                FieldType::Text,
                true,
                "адрес слайда, имя листа, строки Итоги!3:5 или столбцы Итоги!B:C",
                "a slide address, a sheet name, rows Totals!3:5 or columns Totals!B:C",
            ),
            field("hidden", FieldType::Flag, true, "скрыть", "hide"),
        ],
        example: same(r#"{"op":"set_hidden","at":"s257","hidden":true}"#),
    },
    OperationInfo {
        name: "add_comment",
        kinds: &[Writer, Sheets, Slides],
        about: Phrase::new(
            "Добавляет примечание к абзацам DOCX, ячейке, слайду или фигуре. Адрес нового примечания — в ответе. Текст меняет set_text, удаляет delete.",
            "Adds a comment to DOCX paragraphs, a cell, a slide or a shape. The answer holds the address of the new comment. set_text changes its text, delete removes it.",
        ),
        fields: &[
            AT,
            TEXT,
            field(
                "find",
                FieldType::Text,
                false,
                "обсуждаемая часть абзаца, только DOCX",
                "the discussed part of the paragraph, DOCX only",
            ),
            AUTHOR,
        ],
        example: Phrase::new(
            r#"{"op":"add_comment","at":"s256/title","text":"Уточнить период"}"#,
            r#"{"op":"add_comment","at":"s256/title","text":"Clarify the period"}"#,
        ),
    },
    OperationInfo {
        name: "reply_comment",
        kinds: &[Writer, Sheets, Slides],
        about: Phrase::new(
            "Отвечает на примечание с адресом вида c1 в DOCX, Лист1!B2/c1 в XLSX и s256/c1 в PPTX.",
            "Replies to a comment with an address like c1 in DOCX, Sheet1!B2/c1 in XLSX and s256/c1 in PPTX.",
        ),
        fields: &[AT, TEXT, AUTHOR],
        example: Phrase::new(
            r#"{"op":"reply_comment","at":"s256/c1","text":"Исправлено"}"#,
            r#"{"op":"reply_comment","at":"s256/c1","text":"Fixed"}"#,
        ),
    },
    OperationInfo {
        name: "resolve_comment",
        kinds: &[Writer, Sheets, Slides],
        about: Phrase::new(
            "Отмечает обсуждение решённым или открывает его снова. Прежний вид примечаний PPTX и заметки XLSX такой отметки не хранят.",
            "Marks a discussion as resolved or reopens it. The older PPTX comment format and XLSX notes cannot store this mark.",
        ),
        fields: &[
            AT,
            field(
                "resolved",
                FieldType::Flag,
                true,
                "true — решено, false — открыто",
                "true for resolved, false for open",
            ),
        ],
        example: same(r#"{"op":"resolve_comment","at":"s256/c1","resolved":true}"#),
    },
    OperationInfo {
        name: "set_link",
        kinds: &[Writer, Sheets],
        about: Phrase::new(
            "Ставит ссылку на текст абзаца или ячейки книги либо меняет её адрес. Без url ссылка убирается, текст остаётся. Пустая ячейка получает адрес как текст.",
            "Puts a link on paragraph text or on workbook cells, or changes its address. Without url the link is removed and the text stays. An empty cell gets the address as its text.",
        ),
        fields: &[
            AT,
            field(
                "find",
                FieldType::Text,
                false,
                "часть абзаца DOCX, по умолчанию весь абзац",
                "part of a DOCX paragraph, the whole paragraph by default",
            ),
            field(
                "url",
                FieldType::Text,
                false,
                "https://, http://, mailto:, в DOCX #закладка, в XLSX #Лист1!A1 или #имя",
                "https://, http://, mailto:, #bookmark in DOCX, #Sheet1!A1 or #name in XLSX",
            ),
            field(
                "tip",
                FieldType::Text,
                false,
                "подсказка под указателем, только в XLSX",
                "the tip under the pointer, XLSX only",
            ),
        ],
        example: Phrase::new(
            r#"{"op":"set_link","at":"p2","find":"сайт","url":"https://example.org"}"#,
            r#"{"op":"set_link","at":"p2","find":"site","url":"https://example.org"}"#,
        ),
    },
    OperationInfo {
        name: "replace_picture",
        kinds: &[Writer, Slides],
        about: Phrase::new(
            "Заменяет встроенный рисунок, сохраняя рамку и описание.",
            "Replaces an embedded picture, keeping the frame and description.",
        ),
        fields: &[
            AT,
            field(
                "image",
                FieldType::Text,
                true,
                "путь к PNG или JPEG в разрешённой папке",
                "path to PNG or JPEG in an allowed folder",
            ),
            field(
                "occurrence",
                FieldType::Integer,
                false,
                "номер рисунка в абзаце от 1, только Writer",
                "one-based picture index in the paragraph, Writer only",
            ),
            field(
                "fit",
                FieldType::PictureFit,
                false,
                "keep сохраняет обрезку, fit вписывает, fill заполняет рамку",
                "keep retains crop, fit adds padding, fill crops to the frame",
            ),
        ],
        example: Phrase::new(
            r#"{"op":"replace_picture","at":"p1","occurrence":2,"image":"отчёт.png","fit":"fit"}"#,
            r#"{"op":"replace_picture","at":"p1","occurrence":2,"image":"report.png","fit":"fit"}"#,
        ),
    },
    OperationInfo {
        name: "insert_picture",
        kinds: &[Writer, Sheets],
        about: Phrase::new(
            "Вставляет PNG или JPEG в конец абзаца DOCX или углом на ячейку XLSX без изменения пропорций.",
            "Inserts a PNG or JPEG at the end of a DOCX paragraph or with its corner on an XLSX cell, keeping the aspect ratio.",
        ),
        fields: &[
            AT,
            field(
                "image",
                FieldType::Text,
                true,
                "путь к изображению в разрешённой папке",
                "path to an image in an allowed folder",
            ),
            field(
                "text",
                FieldType::Text,
                false,
                "описание рисунка",
                "alternative text",
            ),
        ],
        example: same(r#"{"op":"insert_picture","at":"p1","image":"chart.png","text":"Chart"}"#),
    },
    OperationInfo {
        name: "set_properties",
        kinds: &[Writer, Sheets, Slides, Pdf],
        about: Phrase::new(
            "Меняет сведения о файле. Поля, которых нет в запросе, остаются прежними, пустая строка убирает значение. В PDF есть только title, subject, author и keywords.",
            "Changes the file details. Fields missing from the request stay as they are, an empty string clears the value. PDF has only title, subject, author and keywords.",
        ),
        fields: &[
            field("title", FieldType::Text, false, "название", "title"),
            field("subject", FieldType::Text, false, "тема", "subject"),
            field("author", FieldType::Text, false, "автор", "author"),
            field(
                "keywords",
                FieldType::Text,
                false,
                "ключевые слова",
                "keywords",
            ),
            field(
                "description",
                FieldType::Text,
                false,
                "описание",
                "description",
            ),
            field("category", FieldType::Text, false, "категория", "category"),
            field("manager", FieldType::Text, false, "руководитель", "manager"),
            field("company", FieldType::Text, false, "организация", "company"),
            field(
                "last_author",
                FieldType::Text,
                false,
                "кто изменил последним",
                "who changed the file last",
            ),
        ],
        example: Phrase::new(
            r#"{"op":"set_properties","title":"Отчёт за квартал","author":"Отдел продаж"}"#,
            r#"{"op":"set_properties","title":"Quarterly report","author":"Sales"}"#,
        ),
    },
    OperationInfo {
        name: "remove_hidden",
        kinds: &[Writer, Sheets, Slides, Markdown, Latex, Pdf],
        about: Phrase::new(
            "Удаляет скрытые данные выбранных видов. Что есть в документе, показывает hidden в inspect. revisions принимает все исправления, properties убирает все сведения о файле.",
            "Removes hidden data of the given kinds. hidden in inspect shows what the document has. revisions accepts all tracked changes, properties clears all file details.",
        ),
        fields: &[field(
            "what",
            FieldType::Choices(TRACES),
            true,
            "виды скрытых данных",
            "kinds of hidden data",
        )],
        example: same(r#"{"op":"remove_hidden","what":["properties"]}"#),
    },
];

#[cfg(test)]
mod tests {
    #[test]
    fn hidden_data_kinds_match_the_inspection() {
        let known = ro_inspection::Trace::ALL.iter().map(|trace| trace.id());
        assert!(known.eq(super::TRACES.iter().copied()));
    }
}
