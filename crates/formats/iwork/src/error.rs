use ro_codecs::CodecError;
use ro_i18n::{Language, Localize};

#[derive(Debug, Clone, PartialEq)]
pub enum IworkError {
    Damaged,
    /// Архив не прочитан: повреждён или больше разрешённого.
    Archive(CodecError),
    /// Документ сохранён до 2013 года: содержимое записано по-другому.
    Old,
    /// Документ открывается только с паролем.
    Locked,
    /// Нельзя надёжно сопоставить элементы с исходными.
    Structure,
    /// Ячейка вне таблицы либо закрыта объединением.
    CellRange,
    /// Правка не помещается в поддерживаемую часть документа.
    UnsupportedEdit,
    /// Менялись переходы, время показа или анимация слайда Keynote.
    KeynotePlayback,
    /// Записанный файл прочитался не так, как ожидалось.
    Unverified,
    /// Это не документ Pages, Numbers или Keynote.
    Unknown,
}

impl Localize for IworkError {
    fn localize(&self, language: Language) -> String {
        let text = match self {
            Self::Archive(error) => return error.localize(language),
            Self::Damaged => language.pick(
                "документ iWork повреждён",
                "the iWork document is damaged",
            ),
            Self::Old => language.pick(
                "документ сохранён в iWork 2009 года или старше, и снимка страниц в нём нет",
                "the document was saved by iWork ’09 or earlier and has no page preview",
            ),
            Self::Locked => language.pick(
                "документ iWork защищён паролем: снимите пароль в Pages, Numbers или Keynote",
                "the iWork document is protected with a password: remove it in Pages, Numbers or Keynote",
            ),
            Self::Structure => language.pick(
                "состав, порядок или имена элементов изменились. Сохраните документ в DOCX, книгу в XLSX или презентацию в PPTX",
                "the items, their order or names have changed. Save the document as DOCX, the workbook as XLSX or the presentation as PPTX",
            ),
            Self::CellRange => language.pick(
                "ячейка находится вне исходной таблицы или закрыта объединением. Сохраните изменения в DOCX, XLSX или PPTX",
                "a cell is outside the original table or covered by a merged cell. Save the changes as DOCX, XLSX or PPTX",
            ),
            Self::KeynotePlayback => language.pick(
                "изменения переходов, времени показа или анимации нельзя записать в копию Keynote. Сохраните презентацию в PPTX",
                "changes to transitions, slide timings or animations cannot be written to a Keynote copy. Save the presentation as PPTX",
            ),
            Self::UnsupportedEdit => language.pick(
                "не все правки можно записать в исходные объекты iWork. Сохраните документ в DOCX, книгу в XLSX или презентацию в PPTX",
                "some edits cannot be written to the original iWork objects. Save the document as DOCX, the workbook as XLSX or the presentation as PPTX",
            ),
            Self::Unverified => language.pick(
                "проверка готового файла iWork не прошла, поэтому он не создан",
                "the finished iWork file failed its check, so it was not created",
            ),
            Self::Unknown => language.pick(
                "в архиве нет документа Pages, Numbers или Keynote",
                "the archive contains no Pages, Numbers or Keynote document",
            ),
        };
        text.to_owned()
    }
}

impl std::fmt::Display for IworkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.localize(Language::English))
    }
}

impl std::error::Error for IworkError {}
