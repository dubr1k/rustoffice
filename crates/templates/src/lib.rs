//! Заготовки документов: письмо, отчёт, счёт, презентация и другие.
//!
//! Содержимое лежит в `content` на двух языках. Документ собирается из пустого
//! теми же операциями, что доступны агентам, поэтому окно, CLI и MCP получают
//! одинаковый файл.

mod build;
mod design;
pub use design::{Design, Mark, design};
mod slides;
mod writer;

use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::Phrase;

#[derive(Debug)]
pub struct Template {
    /// Имя для запросов вместе с видом: `writer/letter`.
    pub id: &'static str,
    pub kind: DocumentKind,
    pub title: Phrase,
    pub about: Phrase,
    /// Описание содержимого на русском и английском.
    content: Phrase,
}

macro_rules! template {
    ($id:literal, $kind:ident, $file:literal, $title:expr, $about:expr) => {
        Template {
            id: $id,
            kind: DocumentKind::$kind,
            title: $title,
            about: $about,
            content: Phrase::new(
                include_str!(concat!("../content/ru/", $file)),
                include_str!(concat!("../content/en/", $file)),
            ),
        }
    };
}

static ALL: [Template; 14] = [
    template!(
        "writer/letter",
        Writer,
        "letter.json",
        Phrase::new("Деловое письмо", "Business letter"),
        Phrase::new(
            "Реквизиты, получатель, тема и подпись",
            "Sender, recipient, subject and signature"
        )
    ),
    template!(
        "writer/report",
        Writer,
        "report.json",
        Phrase::new("Отчёт", "Report"),
        Phrase::new(
            "Выводы, таблица показателей и следующие шаги",
            "Summary, a table of figures and next steps"
        )
    ),
    template!(
        "writer/resume",
        Writer,
        "resume.json",
        Phrase::new("Резюме", "Resume"),
        Phrase::new(
            "Опыт, образование и навыки",
            "Experience, education and skills"
        )
    ),
    template!(
        "sheets/budget",
        Sheets,
        "budget.json",
        Phrase::new("Бюджет на месяц", "Monthly budget"),
        Phrase::new(
            "Доходы и расходы, план, факт и остаток",
            "Income and expenses, plan, actual and what is left"
        )
    ),
    template!(
        "sheets/invoice",
        Sheets,
        "invoice.json",
        Phrase::new("Счёт на оплату", "Invoice"),
        Phrase::new(
            "Позиции, налог и сумма к оплате",
            "Items, tax and the total due"
        )
    ),
    template!(
        "sheets/plan",
        Sheets,
        "plan.json",
        Phrase::new("План работ", "Work plan"),
        Phrase::new(
            "Задачи со сроками в рабочих днях и состоянием",
            "Tasks with dates in working days and a status"
        )
    ),
    template!(
        "slides/project",
        Slides,
        "project.json",
        Phrase::new("Предложение проекта", "Project proposal"),
        Phrase::new(
            "Задача, решение, план и нужное решение",
            "Problem, solution, plan and the decision needed"
        )
    ),
    template!(
        "slides/review",
        Slides,
        "review.json",
        Phrase::new("Итоги периода", "Period review"),
        Phrase::new(
            "Главное, показатели и планы",
            "Highlights, figures and plans"
        )
    ),
    template!(
        "slides/studio",
        Slides,
        "studio.json",
        Phrase::new("Студия", "Studio"),
        Phrase::new(
            "Портфолио с яркими геометрическими акцентами",
            "A portfolio with bold geometric accents"
        )
    ),
    template!(
        "slides/orbit",
        Slides,
        "orbit.json",
        Phrase::new("Орбита", "Orbit"),
        Phrase::new(
            "Тёмный фон и светлые акценты для показа продукта",
            "A dark product launch deck with bright accents"
        )
    ),
    template!(
        "slides/atlas",
        Slides,
        "atlas.json",
        Phrase::new("Атлас", "Atlas"),
        Phrase::new(
            "Отчёт с зелёной палитрой и золотыми акцентами",
            "A report in forest green and gold"
        )
    ),
    template!(
        "slides/edition",
        Slides,
        "edition.json",
        Phrase::new("Издание", "Edition"),
        Phrase::new(
            "Лекция на тёплой бумаге с тонкой рамкой",
            "A lecture with fine rules on warm paper"
        )
    ),
    template!(
        "markdown/meeting",
        Markdown,
        "meeting.md",
        Phrase::new("Протокол встречи", "Meeting notes"),
        Phrase::new("Решения и задачи", "Decisions and tasks")
    ),
    template!(
        "markdown/project",
        Markdown,
        "project.md",
        Phrase::new("Описание проекта", "Project readme"),
        Phrase::new(
            "Возможности, запуск и настройки",
            "Features, setup and settings"
        )
    ),
];

/// Все заготовки: по видам документов.
pub fn all() -> &'static [Template] {
    &ALL
}

pub fn find(id: &str) -> Option<&'static Template> {
    ALL.iter().find(|template| template.id == id)
}

impl Template {
    /// Собирает новый документ. Язык берётся из настроек открытия.
    pub fn build(&self, options: &OpenOptions) -> Result<OpenDocument, String> {
        let content = self.content.get(options.environment.language);
        let document = match self.kind {
            DocumentKind::Markdown | DocumentKind::Latex => {
                return build::open(content.as_bytes().to_vec(), options);
            }
            DocumentKind::Sheets => build::sheets(content, options),
            DocumentKind::Slides => slides::build(content, design(self.id), options),
            DocumentKind::Writer => writer::build(content, options),
            DocumentKind::Pdf => Err("PDF".to_owned()),
        }?;
        build::reopened(&document, options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_i18n::Language;

    #[test]
    fn every_template_is_built_in_both_languages() {
        for language in Language::ALL {
            let mut options = OpenOptions::default();
            options.environment.language = language;
            for template in all() {
                let document = template.build(&options);
                let document = document.unwrap_or_else(|error| panic!("{}: {error}", template.id));
                assert_eq!(document.kind(), template.kind, "{}", template.id);
                assert!(!document.is_dirty(), "{}", template.id);
                assert_eq!(find(template.id).map(|found| found.id), Some(template.id));
                let warnings = ro_commands::warnings(&document, language);
                assert!(warnings.is_empty(), "{}: {warnings:?}", template.id);
            }
        }
    }
}
