//! Продолжение выдачи. Курсор действует только для той же ревизии файла и
//! того же запроса, поэтому порции не смешиваются.

use std::fmt;

use ro_i18n::Phrase;
use ro_storage::Fingerprint;

use crate::Failure;

/// С какого элемента и с какого символа внутри него продолжать.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Position {
    pub item: usize,
    pub offset: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cursor {
    /// Начало отпечатка файла.
    revision: String,
    /// Начало отпечатка параметров запроса.
    query: String,
    pub position: Position,
}

impl Cursor {
    pub fn new(revision: &Fingerprint, query: &[&str], position: Position) -> Self {
        let parts: Vec<&[u8]> = query.iter().map(|part| part.as_bytes()).collect();
        Self {
            revision: revision.to_string()[..16].to_owned(),
            query: Fingerprint::of_parts(&parts).to_string()[..12].to_owned(),
            position,
        }
    }

    /// Разбирает курсор и проверяет, что он получен для этого запроса.
    pub fn resume(
        text: Option<&str>,
        revision: &Fingerprint,
        query: &[&str],
    ) -> Result<Position, Failure> {
        let Some(text) = text else {
            return Ok(Position::default());
        };
        let parts: Vec<&str> = text.split('.').collect();
        let wrong = || Failure::invalid("курсор повреждён", "the cursor is malformed");
        let [known_revision, known_query, item, offset] = parts[..] else {
            return Err(wrong());
        };
        let position = Position {
            item: item.parse().map_err(|_| wrong())?,
            offset: offset.parse().map_err(|_| wrong())?,
        };
        let fresh = Self::new(revision, query, position);
        if fresh.revision != known_revision {
            let message = Phrase::new(
                "файл изменился, начните чтение сначала",
                "the file changed, start reading again",
            );
            return Err(Failure::stale(&message, revision, Vec::new()));
        }
        if fresh.query != known_query {
            return Err(Failure::invalid(
                "курсор получен для другого запроса",
                "the cursor belongs to another request",
            ));
        }
        Ok(position)
    }
}

impl fmt::Display for Cursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Position { item, offset } = self.position;
        write!(f, "{}.{}.{item}.{offset}", self.revision, self.query)
    }
}

#[cfg(test)]
mod tests {
    use ro_commands::ErrorCode;

    use super::*;

    #[test]
    fn cursor_belongs_to_revision_and_request() {
        let (first, second) = (Fingerprint::of(b"1"), Fingerprint::of(b"2"));
        let position = Position { item: 7, offset: 3 };
        let text = Cursor::new(&first, &["read", "A1:B2"], position).to_string();
        let resume = |revision, query: &[&str]| Cursor::resume(Some(&text), revision, query);
        assert_eq!(resume(&first, &["read", "A1:B2"]), Ok(position));
        let changed = resume(&second, &["read", "A1:B2"]).unwrap_err();
        assert_eq!(changed.code, ErrorCode::Conflict);
        assert_eq!(changed.revision, Some(second.to_string()));
        let other = resume(&first, &["read", "A1:B3"]).unwrap_err();
        assert_eq!(other.code, ErrorCode::InvalidRequest);
        assert!(Cursor::resume(Some("мусор"), &first, &[]).is_err());
        assert_eq!(Cursor::resume(None, &first, &[]), Ok(Position::default()));
    }
}
