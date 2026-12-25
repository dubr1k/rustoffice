//! Файлы, вкладки, буфер обмена и история правок.

use ro_documents::DocumentKind;

use super::{Command, Entry, ExportFormat, Keys, entry, p};
use crate::actions::Action;

pub(super) const ENTRIES: &[Entry] = &[
    entry(
        Command::New(DocumentKind::Writer),
        p("Новый документ", "New document"),
        p(
            "создать docx word текст writer",
            "create docx word text writer",
        ),
        Some(Keys::primary("N")),
    ),
    entry(
        Command::New(DocumentKind::Sheets),
        p("Новая таблица", "New spreadsheet"),
        p(
            "создать xlsx excel книга sheets",
            "create xlsx excel workbook sheets",
        ),
        None,
    ),
    entry(
        Command::New(DocumentKind::Slides),
        p("Новая презентация", "New presentation"),
        p(
            "создать pptx powerpoint слайды slides",
            "create pptx powerpoint slides",
        ),
        None,
    ),
    entry(
        Command::New(DocumentKind::Markdown),
        p("Новый Markdown", "New Markdown"),
        p("создать md заметка", "create md note"),
        None,
    ),
    entry(
        Command::New(DocumentKind::Latex),
        p("Новый LaTeX", "New LaTeX"),
        p("создать tex статья", "create tex article paper"),
        None,
    ),
    entry(
        Command::Open,
        p("Открыть…", "Open…"),
        p("файл", "file"),
        Some(Keys::primary("O")),
    ),
    entry(
        Command::Save,
        p("Сохранить", "Save"),
        p("записать", "write"),
        Some(Keys::primary("S")),
    ),
    entry(
        Command::SaveAs,
        p("Сохранить копию…", "Save a copy…"),
        p("сохранить как экспорт", "save as export"),
        Some(Keys::primary("S").shift()),
    ),
    entry(
        Command::SaveAsTemplate,
        p("Сохранить как шаблон", "Save as a template"),
        p("заготовка образец dotx xltx potx", "dotx xltx potx reuse"),
        None,
    ),
    entry(
        Command::Print,
        p("Печать…", "Print…"),
        p(
            "принтер предпросмотр распечатать раздатка",
            "printer preview handout",
        ),
        Some(Keys::primary("P")),
    ),
    entry(
        Command::Properties,
        p("Свойства документа…", "Document properties…"),
        p(
            "автор название статистика слова знаки скрытые данные метаданные очистить инспектор",
            "author title statistics word count hidden data metadata clean inspect",
        ),
        None,
    ),
    entry(
        Command::Password,
        p("Пароль на открытие…", "Password to open…"),
        p(
            "зашифровать защитить снять шифрование",
            "encrypt protect remove encryption",
        ),
        None,
    ),
    entry(
        Command::Versions,
        p("История версий…", "Version history…"),
        p(
            "версии и сравнение вернуть восстановить прежний отличия сравнить файл",
            "versions and comparison restore previous differences compare file",
        ),
        None,
    ),
    entry(
        Command::Coedit,
        p("Совместная работа…", "Co-editing…"),
        p(
            "участники сеть приглашение вместе править поделиться",
            "participants network invite together share collaborate",
        ),
        None,
    ),
    entry(
        Command::JoinCoediting,
        p("Войти по приглашению…", "Join with an invitation…"),
        p(
            "совместная работа код присоединиться чужой документ",
            "co-editing code join shared document",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::Pdf),
        p("Экспорт в PDF…", "Export to PDF…"),
        p("сохранить пдф печать страницы", "save pdf print pages"),
        None,
    ),
    entry(
        Command::Export(ExportFormat::Archive),
        p("Экспорт в PDF/A…", "Export to PDF/A…"),
        p(
            "сохранить пдф архив долгое хранение стандарт",
            "save pdf archive long term standard",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::Images),
        p("Экспорт страниц в PNG…", "Export pages to PNG…"),
        p(
            "сохранить изображения картинки слайды",
            "save images pictures slides",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::FlatPdf),
        p(
            "Копия PDF со сведёнными пометками…",
            "PDF copy with flattened annotations…",
        ),
        p(
            "сохранить включить рисунки пометки штампы в страницу для печати",
            "save embed pictures annotations stamps on the page for printing",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::Jpeg),
        p("Экспорт страниц в JPEG…", "Export pages to JPEG…"),
        p(
            "сохранить PDF изображения картинки JPG",
            "save PDF images pictures JPG",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::Txt),
        p("Экспорт текста PDF в TXT…", "Export PDF text to TXT…"),
        p(
            "сохранить извлечь текст OCR UTF-8",
            "save extract text OCR UTF-8",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::Annotations),
        p(
            "Отчёт о пометках PDF в TXT…",
            "PDF annotation report in TXT…",
        ),
        p(
            "экспорт замечания комментарии авторы страницы список",
            "export comments notes authors pages list",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::Web),
        p("Экспорт в HTML…", "Export to HTML…"),
        p(
            "сохранить веб страница сайт браузер",
            "save web page site browser",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::Word),
        p("Экспорт в Word…", "Export to Word…"),
        p("сохранить docx ворд документ", "save docx document"),
        None,
    ),
    entry(
        Command::Export(ExportFormat::Excel),
        p("Экспорт в Excel…", "Export to Excel…"),
        p(
            "сохранить xlsx PDF листы таблицы столбцы",
            "save xlsx PDF sheets tables columns",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::ExcelTable),
        p("Таблица Excel с числами…", "Excel table with numbers…"),
        p(
            "сохранить xlsx PDF строки столбцы цены суммы фильтр",
            "export save xlsx PDF rows columns prices sum filter",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::PowerPoint),
        p("Экспорт в PowerPoint…", "Export to PowerPoint…"),
        p(
            "сохранить pptx PDF слайды презентация",
            "save pptx PDF slides presentation",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::PowerPointText),
        p(
            "PowerPoint с редактируемым текстом…",
            "PowerPoint with editable text…",
        ),
        p(
            "экспорт сохранить pptx PDF слайды надписи правка презентация",
            "export save pptx PDF slides text boxes presentation",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::Rtf),
        p("Экспорт в RTF…", "Export to RTF…"),
        p("сохранить документ ртф", "save rich text document"),
        None,
    ),
    entry(
        Command::Export(ExportFormat::OpenDocument),
        p("Экспорт в OpenDocument…", "Export to OpenDocument…"),
        p(
            "сохранить odt ods odp либреофис опендокумент",
            "save odt ods odp libreoffice open document",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::Binary),
        p("Экспорт в XLSB…", "Export to XLSB…"),
        p(
            "сохранить двоичная книга excel большая таблица",
            "save binary workbook excel large spreadsheet",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::Legacy),
        p("Экспорт в Office 97–2003…", "Export to Office 97–2003…"),
        p(
            "сохранить doc xls ppt старый формат word excel powerpoint 2003",
            "save doc xls ppt old legacy format word excel powerpoint 2003",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::Original),
        p(
            "Экспорт в исходный формат iWork…",
            "Export to the original iWork format…",
        ),
        p(
            "сохранить pages numbers keynote key эпл правки",
            "save pages numbers keynote key apple edits",
        ),
        None,
    ),
    entry(
        Command::Export(ExportFormat::Csv),
        p("Экспорт в CSV…", "Export to CSV…"),
        p("сохранить таблица текст данные", "save table text data"),
        None,
    ),
    entry(
        Command::Export(ExportFormat::Tsv),
        p("Экспорт в TSV…", "Export to TSV…"),
        p(
            "сохранить таблица текст табуляция данные",
            "save table text tab data",
        ),
        None,
    ),
    entry(
        Command::Close,
        p("Закрыть вкладку", "Close tab"),
        p("", ""),
        Some(Keys::primary("W")),
    ),
    entry(
        Command::NewWindow,
        p("Новое окно", "New window"),
        p("ещё второе рядом", "another second side"),
        Some(Keys::primary("N").shift()),
    ),
    entry(
        Command::MoveTab,
        p("Перенести вкладку в новое окно", "Move tab to a new window"),
        p("отделить вынести рядом", "detach separate tear off"),
        None,
    ),
    entry(
        Command::CloseWindow,
        p("Закрыть окно", "Close window"),
        p("вместе с вкладками", "with its tabs"),
        Some(Keys::primary("W").shift()),
    ),
    entry(
        Command::NextTab,
        p("Следующая вкладка", "Next tab"),
        p("переключить", "switch"),
        Some(Keys::primary("Tab")),
    ),
    entry(
        Command::PreviousTab,
        p("Предыдущая вкладка", "Previous tab"),
        p("переключить", "switch"),
        Some(Keys::primary("Tab").shift()),
    ),
    entry(
        Command::Edit(Action::Undo),
        p("Отменить", "Undo"),
        p("назад вернуть", "back revert"),
        Some(Keys::primary("Z")),
    ),
    entry(
        Command::Edit(Action::Redo),
        p("Повторить", "Redo"),
        p("вперёд", "again"),
        Some(Keys::primary("Z").shift()),
    ),
    entry(
        Command::Cut,
        p("Вырезать", "Cut"),
        p("буфер", "clipboard"),
        Some(Keys::primary("X")),
    ),
    entry(
        Command::Copy,
        p("Копировать", "Copy"),
        p("буфер", "clipboard"),
        Some(Keys::primary("C")),
    ),
    entry(
        Command::Paste,
        p("Вставить", "Paste"),
        p("буфер", "clipboard"),
        Some(Keys::primary("V")),
    ),
    entry(
        Command::PastePlain,
        p("Вставить без оформления", "Paste without formatting"),
        p("буфер текст", "clipboard plain text"),
        Some(Keys::primary("V").shift()),
    ),
    entry(
        Command::Edit(Action::SelectAll),
        p("Выделить всё", "Select all"),
        p("", ""),
        Some(Keys::primary("A")),
    ),
    entry(
        Command::Edit(Action::Delete),
        p("Удалить", "Delete"),
        p("очистить убрать", "clear remove"),
        None,
    ),
    entry(
        Command::Find,
        p("Найти и заменить", "Find and replace"),
        p("поиск замена", "search"),
        Some(Keys::primary("F")),
    ),
    entry(
        Command::Spelling,
        p("Правописание", "Spelling"),
        p(
            "проверить ошибки орфография опечатки словарь",
            "check mistakes typos dictionary proofing",
        ),
        Some(Keys::plain("F7")),
    ),
    entry(
        Command::InsertImage,
        p("Вставить изображение…", "Insert image…"),
        p(
            "картинка фото печать подпись",
            "picture photo stamp signature",
        ),
        None,
    ),
];
