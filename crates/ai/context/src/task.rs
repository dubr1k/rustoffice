//! Готовые задания для каждого редактора.

use ro_documents::DocumentKind;
use ro_i18n::Phrase;

/// Задание, которое выбирают кнопкой. Текст можно изменить до отправки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Task {
    pub title: Phrase,
    pub instruction: Phrase,
}

const fn task(
    title: (&'static str, &'static str),
    instruction: (&'static str, &'static str),
) -> Task {
    Task {
        title: Phrase::new(title.0, title.1),
        instruction: Phrase::new(instruction.0, instruction.1),
    }
}

const SHORTEN: Task = task(
    ("Сократить", "Shorten"),
    (
        "Сократи текст примерно вдвое. Сохрани смысл, числа и имена.",
        "Make the text about half as long. Keep the meaning, numbers and names.",
    ),
);
const FIX: Task = task(
    ("Исправить ошибки", "Fix mistakes"),
    (
        "Исправь орфографию и пунктуацию. Остальное не меняй.",
        "Correct spelling and punctuation. Change nothing else.",
    ),
);
const CLARIFY: Task = task(
    ("Сделать понятнее", "Make clearer"),
    (
        "Перепиши текст простыми словами. Сохрани смысл, числа и имена.",
        "Rewrite the text in plain words. Keep the meaning, numbers and names.",
    ),
);
const RECAP: Task = task(
    ("Пересказать", "Summarize"),
    (
        "Перескажи главное в двух-трёх предложениях. Документ не меняй.",
        "Summarize the main points in two or three sentences. Do not change the document.",
    ),
);

static WRITER: [Task; 5] = [
    SHORTEN,
    FIX,
    CLARIFY,
    task(
        ("Дать замечания", "Leave remarks"),
        (
            "Найди неясные места, повторы и утверждения без подтверждения. К каждому оставь короткое примечание. Текст не меняй.",
            "Find unclear passages, repetitions and claims without support. Leave a short comment at each one. Do not change the text.",
        ),
    ),
    RECAP,
];
static SHEETS: [Task; 4] = [
    task(
        ("Объяснить", "Explain"),
        (
            "Объясни, что считают выделенные ячейки. Таблицу не меняй.",
            "Explain what the selected cells calculate. Do not change the sheet.",
        ),
    ),
    task(
        ("Предложить формулы", "Suggest formulas"),
        (
            "Заполни пустые ячейки выделения подходящими формулами по заголовкам и соседним данным.",
            "Fill the empty selected cells with suitable formulas based on the headers and nearby data.",
        ),
    ),
    task(
        ("Проверить формулы", "Check formulas"),
        (
            "Проверь каждую формулу по заголовкам: те ли ячейки она читает и весь ли диапазон. Перечисли сомнительные ячейки с адресами. Таблицу не меняй.",
            "Check every formula against the headers: does it read the right cells and the whole range. List doubtful cells with their addresses. Do not change the sheet.",
        ),
    ),
    task(
        ("Найти ошибки", "Find mistakes"),
        (
            "Найди ошибки в формулах и данных. Предложи исправленные формулы.",
            "Find mistakes in the formulas and data. Suggest corrected formulas.",
        ),
    ),
];
static SLIDES: [Task; 5] = [
    task(
        ("Короче заголовок", "Shorter title"),
        (
            "Сократи заголовок до 3–6 слов. Опусти общие слова «отчёт», «подробный», «анализ», «итоги». Сохрани ключевые детали и даты. Замени текст.",
            "Shorten the title to 3–6 words. Drop generic terms like “report”, “detailed”, “analysis” and “results”. Keep key details and dates. Replace the text.",
        ),
    ),
    task(
        ("План слайда", "Slide outline"),
        (
            "Составь план слайда: заголовок с главной мыслью и три-пять коротких пунктов, каждый с новой строки. Сохрани числа и имена.",
            "Outline the slide: a title with the main idea and three to five short points, each on its own line. Keep numbers and names.",
        ),
    ),
    task(
        ("Разделить слайд", "Split the slide"),
        (
            "Если на слайде больше одной мысли, оставь на нём первую, а для остальных добавь следующие слайды с заголовком и тремя-пятью пунктами. Ничего не выдумывай.",
            "If the slide has more than one idea, keep the first one here and add the next slides for the rest, each with a title and three to five points. Do not invent anything.",
        ),
    ),
    task(
        ("Заметки докладчика", "Speaker notes"),
        (
            "Напиши заметки докладчика к этому слайду: четыре-шесть предложений для устной речи. Слайд не меняй.",
            "Write speaker notes for this slide: four to six sentences meant to be spoken. Do not change the slide.",
        ),
    ),
    FIX,
];
static MARKDOWN: [Task; 4] = [
    task(
        ("Перестроить раздел", "Restructure"),
        (
            "Раздели текст на короткие абзацы и списки с понятными заголовками. Сохрани разметку, ссылки и числа.",
            "Split the text into short paragraphs and lists with clear headings. Keep markup, links and numbers.",
        ),
    ),
    SHORTEN,
    FIX,
    RECAP,
];
static LATEX: [Task; 5] = [
    task(
        ("Перестроить раздел", "Restructure"),
        (
            "Раздели текст на короткие абзацы и списки LaTeX с понятными названиями разделов. Сохрани команды, метки, ссылки и числа.",
            "Split the text into short paragraphs and LaTeX lists with clear section titles. Keep commands, labels, references and numbers.",
        ),
    ),
    task(
        ("Найти ошибку в разметке", "Find a markup error"),
        (
            "Найди ошибки в разметке LaTeX: незакрытые скобки и окружения, неверные команды. Исправь только их, текст не меняй.",
            "Find errors in the LaTeX markup: unclosed brackets and environments, wrong commands. Correct only those and leave the text alone.",
        ),
    ),
    SHORTEN,
    FIX,
    RECAP,
];
static PDF: [Task; 3] = [
    RECAP,
    task(
        ("Найти ответ", "Find the answer"),
        (
            "Ответь на вопрос по документу и укажи страницы: ",
            "Answer the question about the document and name the pages: ",
        ),
    ),
    task(
        ("Проверить распознанное", "Check recognized text"),
        (
            "Проверь сомнительные слова по соседним и исправь явные ошибки распознавания. Числа не исправляй, а перечисли с адресами. Верные слова не трогай.",
            "Check the doubtful words against the words around them and correct clear recognition errors. Do not correct numbers, list them with their addresses. Leave correct words alone.",
        ),
    ),
];

pub fn tasks(kind: DocumentKind) -> &'static [Task] {
    match kind {
        DocumentKind::Writer => &WRITER,
        DocumentKind::Sheets => &SHEETS,
        DocumentKind::Slides => &SLIDES,
        DocumentKind::Markdown => &MARKDOWN,
        DocumentKind::Latex => &LATEX,
        DocumentKind::Pdf => &PDF,
    }
}
