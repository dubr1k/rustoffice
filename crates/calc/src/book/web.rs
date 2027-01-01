//! Ответы, которые вызывающая программа явно передала для этой книги.
//! URL служит только ключом. Вычислитель ничего не загружает.
use super::{Book, BookError, Recalculation};
use std::sync::Arc;

impl Book {
    /// Передаёт текст ответа для WEBSERVICE или отзывает его и пересчитывает
    /// книгу, включая имена и косвенные ссылки. Сам словарь не пишется в файл.
    /// Как и для остальных входов расчёта, результаты могут попасть в ячейки.
    pub fn set_web_response(
        &mut self,
        url: &str,
        body: Option<&str>,
    ) -> Result<Recalculation, BookError> {
        let address = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"));
        if !address.is_some_and(|s| !s.is_empty() && !s.starts_with(['/', '?', '#']))
            || url.chars().any(|c| c.is_whitespace() || c.is_control())
            || url.encode_utf16().take(2049).count() > 2048
            || body.is_some_and(|text| text.encode_utf16().take(32768).count() > 32767)
        {
            return Err(BookError::WebResponse);
        }
        match body {
            Some(text) => {
                self.web.insert(url.to_owned(), Arc::from(text));
            }
            None => {
                self.web.remove(url);
            }
        }
        Ok(self.calculate_all())
    }

    pub(crate) fn web_response(&self, url: &str) -> Option<Arc<str>> {
        self.web.get(url).cloned()
    }
}
