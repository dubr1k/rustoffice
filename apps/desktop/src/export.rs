//! Экспорт активного документа в другой формат.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rfd::AsyncFileDialog;
use ro_documents::DocumentKind;
use ro_export::{Format, Order, ReviewView, Source, export};
use ro_i18n::{Language, Localize, Phrase, tr};
use ro_shell::{ExportFormat, create, store_export};
use ro_tasks::Cancel;

use crate::app::App;
use crate::jobs::{Report, wait};
use crate::views::{View, read_local_picture};

pub(crate) const TITLE: Phrase = Phrase::new("Экспорт", "Export");

fn format_of(format: ExportFormat, kind: DocumentKind) -> Format {
    match format {
        ExportFormat::Pdf => Format::Pdf,
        ExportFormat::FlatPdf => Format::FlatPdf,
        ExportFormat::Archive => Format::PdfA,
        ExportFormat::Images => Format::Png,
        ExportFormat::Jpeg => Format::Jpeg,
        ExportFormat::Txt => Format::Txt,
        ExportFormat::Annotations => Format::Annotations,
        ExportFormat::Web => Format::Html,
        ExportFormat::Word => Format::Docx,
        ExportFormat::Excel => Format::Xlsx,
        ExportFormat::ExcelTable => Format::XlsxTable,
        ExportFormat::PowerPoint => Format::Pptx,
        ExportFormat::PowerPointText => Format::PptxText,
        ExportFormat::Rtf => Format::Rtf,
        ExportFormat::OpenDocument => match kind {
            DocumentKind::Sheets => Format::Ods,
            DocumentKind::Slides => Format::Odp,
            _ => Format::Odt,
        },
        ExportFormat::Binary => Format::Xlsb,
        ExportFormat::Legacy => match kind {
            DocumentKind::Sheets => Format::Xls,
            DocumentKind::Slides => Format::Ppt,
            _ => Format::Doc,
        },
        ExportFormat::Original => match kind {
            DocumentKind::Sheets => Format::Numbers,
            DocumentKind::Slides => Format::Keynote,
            _ => Format::Pages,
        },
        ExportFormat::Csv => Format::Csv,
        ExportFormat::Tsv => Format::Tsv,
    }
}

/// Независимая копия активного документа для экспорта и печати.
pub(crate) struct Material {
    pub source: Source,
    /// Файл документа.
    pub origin: Option<PathBuf>,
    /// Имя без расширения.
    pub stem: String,
    /// Документ выглядит так же, как в окне.
    pub review: ReviewView,
}

impl App {
    pub(crate) fn material(&mut self) -> Option<Material> {
        let id = self.window.active_id()?;
        // Начатая ячейка входит в файл, как при сохранении.
        self.settle(id);
        let tab = self.window.tab(id)?;
        let origin = tab.home().map(|source| source.path.clone());
        let stem = Path::new(&tab.name).file_stem().unwrap_or_default();
        let stem = stem.to_string_lossy().into_owned();
        let mut source = Source::new(
            tab.document.clone(),
            origin.as_deref(),
            Arc::new(read_local_picture),
        );
        source.title.clone_from(&stem);
        if source.document.kind() == DocumentKind::Latex {
            source.papers = self.open_papers();
        }
        let review = match self.views.get(&id) {
            Some(View::Writer(view)) => view.review,
            _ => ReviewView::Final,
        };
        Some(Material {
            source,
            origin,
            stem,
            review,
        })
    }

    /// Спрашивает имя файла и готовит его в стороне от окна.
    pub(crate) fn export_as(&mut self, format: ExportFormat) {
        self.export_order(format, None);
    }

    pub(crate) fn export_order(
        &mut self,
        format: ExportFormat,
        processing: Option<(ro_export::PdfProcess, ro_export::PageChoice)>,
    ) {
        let language = self.window.language;
        let Some(material) = self.material() else {
            return;
        };
        let format = format_of(format, material.source.document.kind());
        let Material {
            source,
            origin,
            stem,
            review,
        } = material;
        let mut order = Order {
            review,
            ..Order::new(format, language)
        };
        let stem = if let Some((action, pages)) = processing {
            order.process = Some(action);
            order.pages = Some(pages);
            tr!(language, "{stem} — копия", "{stem} — copy")
        } else if format == Format::FlatPdf {
            tr!(
                language,
                "{stem} со сведёнными пометками",
                "{stem} flattened"
            )
        } else if format == Format::Annotations {
            tr!(language, "{stem} — пометки", "{stem} — annotations")
        } else if format == Format::XlsxTable {
            tr!(language, "{stem} — таблица", "{stem} — table")
        } else if format == Format::PptxText {
            tr!(language, "{stem} — текст", "{stem} — editable")
        } else {
            stem
        };
        let extension = format.extension();
        let extensions: &[&str] = if format == Format::Jpeg {
            &["jpg", "jpeg"]
        } else {
            std::slice::from_ref(&extension)
        };
        let mut dialog = AsyncFileDialog::new()
            .set_title(TITLE.get(language))
            .set_file_name(format!("{stem}.{extension}"))
            .add_filter(format.name().get(language), extensions);
        if let Some(folder) = origin.as_deref().and_then(Path::parent) {
            dialog = dialog.set_directory(folder);
        }
        let picked = dialog.save_file();
        let cancel = Cancel::new();
        self.jobs.start(TITLE, Some(cancel.clone()), move || {
            let Some(file) = wait(picked) else {
                return Report::Picked(Vec::new());
            };
            let target = named(file.path(), format);
            let done = export(source, &order, &cancel, &|_, _| {});
            let done = done.map_err(|error| error.localize(language));
            if let Ok(outcome) = &done
                && (outcome.before_compression.is_some()
                    || matches!(
                        format,
                        Format::Ppt
                            | Format::Docx
                            | Format::Xlsx
                            | Format::XlsxTable
                            | Format::Pptx
                            | Format::PptxText
                    ))
                && !outcome.notes.is_empty()
                && !cancel.is_cancelled()
            {
                let mut details = outcome
                    .notes
                    .iter()
                    .map(|note| note.get(language))
                    .collect::<Vec<_>>()
                    .join("\n");
                let question = if let Some(before) = outcome.before_compression {
                    let after: usize = outcome.files.iter().map(|file| file.bytes.len()).sum();
                    let message = tr!(
                        language,
                        "Размер PDF до сжатия {before} байт, после {after} байт.",
                        "PDF size before compression {before} bytes, after {after} bytes."
                    );
                    details = format!("{message}\n\n{details}");
                    language.pick(
                        "Сохранить копию с JPEG?",
                        "Save the copy with JPEG compression?",
                    )
                } else if format == Format::Ppt {
                    language.pick(
                        "Записать копию PPT с этими изменениями?",
                        "Write a PPT copy with these changes?",
                    )
                } else {
                    language.pick(
                        "Сохранить копию с этими ограничениями?",
                        "Save a copy with these limitations?",
                    )
                };
                let dialog = rfd::AsyncMessageDialog::new()
                    .set_title(question)
                    .set_description(details)
                    .set_level(rfd::MessageLevel::Warning)
                    .set_buttons(rfd::MessageButtons::OkCancel);
                if wait(dialog.show()) != rfd::MessageDialogResult::Ok {
                    return Report::Picked(Vec::new());
                }
            }
            if cancel.is_cancelled() {
                return Report::Picked(Vec::new());
            }
            Report::Exported(done.and_then(|outcome| {
                let paths = ro_export::paths(&target, &outcome.files);
                write(
                    file.path(),
                    &paths,
                    &outcome.files,
                    origin.as_deref(),
                    language,
                )?;
                let mut text = summary(&paths, outcome.has_losses, language);
                for note in &outcome.notes {
                    text.push_str(&format!(" {}.", note.get(language)));
                }
                if !outcome.remarks.is_empty() {
                    let count = outcome.remarks.len();
                    text.push_str(&tr!(
                        language,
                        " Замечаний сборки: {count}, они видны в инспекторе рядом со страницами.",
                        " Typesetting remarks: {count}, the inspector lists them next to the pages."
                    ));
                }
                Ok(text)
            }))
        });
    }
}

/// Имя с расширением формата: по нему файл откроет нужная программа.
pub(crate) fn named(path: &Path, format: Format) -> PathBuf {
    if format.fits(path) {
        return path.to_owned();
    }
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".");
    name.push(format.extension());
    path.with_file_name(name)
}

fn write(
    picked: &Path,
    paths: &[PathBuf],
    files: &[ro_export::Exported],
    origin: Option<&Path>,
    language: Language,
) -> Result<(), String> {
    if let ([path], [file]) = (paths, files) {
        return store_export(picked, path, &file.bytes, origin, language);
    }
    let mut taken = paths.iter();
    if let Some(path) = taken.find(|path| std::fs::symlink_metadata(path).is_ok()) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        return Err(tr!(
            language,
            "в папке уже есть «{name}», выберите другое имя",
            "the folder already has “{name}”, choose another name"
        ));
    }
    for (index, (path, file)) in paths.iter().zip(files).enumerate() {
        create(path, &file.bytes, origin).map_err(|error| {
            let (count, reason) = (paths.len(), error.localize(language));
            tr!(
                language,
                "записано файлов: {index} из {count}. {reason}",
                "files written: {index} of {count}. {reason}"
            )
        })?;
    }
    Ok(())
}

pub(crate) fn summary(paths: &[PathBuf], has_losses: bool, language: Language) -> String {
    let count = paths.len();
    let first = paths.first().and_then(|path| path.file_name());
    let name = first.unwrap_or_default().to_string_lossy();
    let mut text = match count {
        1 => tr!(
            language,
            "Документ записан в «{name}».",
            "The document is written to “{name}”."
        ),
        _ => tr!(
            language,
            "Страницы записаны, файлов: {count}. Первый — «{name}».",
            "The pages are written, files: {count}. The first is “{name}”."
        ),
    };
    if has_losses {
        text.push(' ');
        text.push_str(language.pick(
            "Часть нарисованного передана неточно, просмотрите файл.",
            "Some of the drawing was not carried over exactly, look through the file.",
        ));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_is_added_once() {
        let named = |name: &str| named(Path::new(name), Format::Pdf);
        assert_eq!(named("отчёт.PDF"), Path::new("отчёт.PDF"));
        assert_eq!(named("отчёт"), Path::new("отчёт.pdf"));
        let archive = super::named(Path::new("отчёт"), Format::PdfA);
        assert_eq!(archive, Path::new("отчёт.pdf"));
        assert_eq!(named("отчёт.v2"), Path::new("отчёт.v2.pdf"));
    }
}
