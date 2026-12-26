use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use hayro_interpret::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use ro_codecs::{CodecError, Limits};
use ro_i18n::Phrase;
use ro_pdf::{Document, Import, Page, PageSource, Signature};

use crate::syntax::Trailer;
use crate::{PdfError, read, write};

/// Открытый файл и документ в том виде, в каком он был прочитан.
pub struct PdfFile {
    pub(crate) bytes: Arc<[u8]>,
    pub(crate) pdf: Pdf,
    pub(crate) origin: Document,
    limits: Limits,
    signatures: Vec<Signature>,
    notices: Vec<Phrase>,
    /// Файл на диске, если он открыт по паролю. `bytes` тогда без шифра.
    locked: Option<Arc<[u8]>>,
}

fn load(bytes: &Arc<[u8]>, password: &str) -> Result<Pdf, PdfError> {
    let pdf = Pdf::new_with_password(Arc::new(Arc::clone(bytes)), password);
    pdf.map_err(|error| match error {
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) => PdfError::Password,
        LoadPdfError::Decryption(_) => PdfError::malformed("unsupported encryption"),
        LoadPdfError::Invalid => PdfError::malformed("invalid structure"),
    })
}

impl PdfFile {
    /// Открывает файл по паролю. Менять его нельзя: записанная копия осталась
    /// бы без защиты.
    pub fn open_with(
        bytes: impl Into<Arc<[u8]>>,
        limits: Limits,
        password: &str,
    ) -> Result<(Self, Document), PdfError> {
        let bytes = bytes.into();
        let (plain, signatures) = guarded(|| {
            let pdf = load(&bytes, password)?;
            let trailer = Trailer::read(&bytes);
            // Подписи относятся к байтам файла, а не к расшифрованной копии.
            let signatures = read::read(&pdf, &bytes, trailer.as_ref())?.signatures;
            Ok((write::plain(&pdf, &bytes)?, signatures))
        })?;
        let (mut file, mut document) = Self::open(plain, limits)?;
        document.read_only = Some(read::ENCRYPTED);
        file.origin.read_only = document.read_only;
        file.signatures = signatures;
        file.locked = Some(bytes);
        Ok((file, document))
    }

    /// Открыт ли файл по паролю.
    pub fn is_locked(&self) -> bool {
        self.locked.is_some()
    }

    pub fn open(bytes: impl Into<Arc<[u8]>>, limits: Limits) -> Result<(Self, Document), PdfError> {
        let bytes = bytes.into();
        if bytes.len() as u64 > limits.max_file_bytes {
            return Err(PdfError::Codec(CodecError::Limit {
                what: Phrase::new("размер файла", "file size"),
                limit: limits.max_file_bytes,
            }));
        }
        guarded(|| {
            let pdf = load(&bytes, "")?;
            let trailer = Trailer::read(&bytes);
            let read::Opened {
                document,
                signatures,
                notices,
            } = read::read(&pdf, &bytes, trailer.as_ref())?;
            let file = Self {
                bytes: Arc::clone(&bytes),
                origin: document.clone(),
                pdf,
                limits,
                signatures,
                notices,
                locked: None,
            };
            Ok((file, document))
        })
    }

    /// Содержимое без пароля. Его получает отрисовка страниц.
    pub fn bytes(&self) -> &Arc<[u8]> {
        &self.bytes
    }

    /// Копирует текущие страницы с их правками, сохраняя исходные объекты PDF.
    pub fn duplicate_pages(
        &self,
        document: &Document,
        selected: &[usize],
    ) -> Result<ro_pdf::PdfTransaction, ro_pdf::EditError> {
        if let Some(reason) = self.origin.read_only.or(document.read_only) {
            return Err(ro_pdf::EditError::ReadOnly(reason));
        }
        document.duplicate_pages(selected, &self.bytes, &self.origin.pages)
    }

    /// Подписи этого файла. Правки документа на них ещё не повлияли.
    pub fn signatures(&self) -> &[Signature] {
        &self.signatures
    }

    /// Что сохраняется, но не показывается или не действует.
    pub fn notices(&self) -> &[Phrase] {
        &self.notices
    }

    /// Страницы для вставки в другой документ. Защищённый файл их не отдаёт.
    pub fn into_import(self, document: Document) -> Result<Import, PdfError> {
        match document.read_only {
            Some(reason) => Err(PdfError::Unsupported(reason)),
            // Не убираем поля: их наличие проверяется на выбранных страницах.
            None => Ok(Import {
                bytes: self.bytes,
                pages: document.pages,
            }),
        }
    }

    /// Файл для отрисовки: страницы на прежних местах, пометки — из документа.
    /// `import` выбирает вставленный файл вместо открытого.
    pub fn marked(
        &self,
        document: &Document,
        import: Option<&Arc<Import>>,
    ) -> Result<Option<Vec<u8>>, PdfError> {
        guarded(|| write::marked(self, document, import))
    }

    /// Запишутся ли правки строк и изображений этой страницы. Причина отказа
    /// нужна до того, как правка войдёт в документ.
    pub fn check(&self, page: &Page) -> Result<(), PdfError> {
        if !page.has_content_edits() {
            return Ok(());
        }
        let import = match &page.source {
            PageSource::Import(import, _) => Some(import),
            _ => None,
        };
        let document = Document {
            pages: vec![page.clone()],
            fields: self.origin.fields.clone(),
            ..Document::default()
        };
        self.marked(&document, import).map(drop)
    }

    /// Отдельная копия сохранённого файла с рисунками пометок в содержимом страниц.
    /// Ссылки и элементы форм остаются интерактивными.
    pub fn flattened(&self) -> Result<Vec<u8>, PdfError> {
        guarded(|| {
            if let Some(reason) = self.origin.read_only {
                return Err(PdfError::Unsupported(reason));
            }
            if self.origin.is_signed {
                return Err(PdfError::Unsupported(Phrase::new(
                    "сведение пометок нарушит электронную подпись",
                    "flattening would invalidate the digital signature",
                )));
            }
            let Some(bytes) = write::flatten(self)? else {
                return Ok(self.bytes.to_vec());
            };
            let (_, actual) = Self::open(bytes.clone(), self.limits)?;
            write::verify_flattened(self, &actual)?;
            Ok(bytes)
        })
    }

    /// Готовит копию с новыми границами листов. Номера с нуля.
    /// Обрезка скрывает область за рамкой, но оставляет данные в файле.
    pub fn reframe(&self, changes: &[(usize, write::PageFrame)]) -> Result<Vec<u8>, PdfError> {
        guarded(|| write::reframe(self, changes, self.limits))
    }

    /// Записывает правки и проверяет, что файл читается так же.
    pub fn write(&self, document: &Document) -> Result<Vec<u8>, PdfError> {
        guarded(|| {
            let Some(bytes) = write::save(self, document)? else {
                return Ok(self.locked.as_ref().unwrap_or(&self.bytes).to_vec());
            };
            let (_, actual) = Self::open(bytes.clone(), self.limits)?;
            write::verify(document, &actual)?;
            if !document.redacts {
                return Ok(bytes);
            }
            let Some(bytes) = write::redact(&bytes, document.whiteout)? else {
                return Ok(bytes);
            };
            let (_, redacted) = Self::open(bytes.clone(), self.limits)?;
            write::verify_rest(&actual, &redacted)?;
            Ok(bytes)
        })
    }
}

/// Сбой разборщика на повреждённом файле становится ошибкой, а не падением.
pub(crate) fn guarded<T>(action: impl FnOnce() -> Result<T, PdfError>) -> Result<T, PdfError> {
    catch_unwind(AssertUnwindSafe(action))
        .unwrap_or_else(|_| Err(PdfError::malformed("the parser failed on this file")))
}
