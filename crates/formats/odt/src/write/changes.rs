//! Исправления: описания стоят в начале текста, в строке — их границы.

use ro_codecs::xml::escape_text;
use ro_manuscript::{Revision, RevisionKind};

use super::Writer;

impl Writer<'_> {
    /// Описание исправления. Возвращает его номер.
    pub(super) fn region(&mut self, revision: &Revision, removed: &str) -> String {
        self.region_count += 1;
        let id = format!("ct{}", self.region_count);
        let kind = match revision.kind {
            RevisionKind::Inserted => "insertion",
            RevisionKind::Deleted => "deletion",
        };
        let author = match revision.author.is_empty() {
            true => "Unknown",
            false => &revision.author,
        };
        self.regions += &format!(
            "<text:changed-region xml:id=\"{id}\" text:id=\"{id}\"><text:{kind}><office:change-info>\
             <dc:creator>{}</dc:creator><dc:date>{}</dc:date></office:change-info>",
            escape_text(author),
            moment(&revision.date)
        );
        if revision.kind == RevisionKind::Deleted {
            self.regions += &format!("<text:p>{removed}</text:p>");
        }
        self.regions += &format!("</text:{kind}></text:changed-region>");
        id
    }
}

/// Время без пояса. Дата обязательна, поэтому неизвестная — начало эпохи.
pub(super) fn moment(date: &str) -> &str {
    let is_date = |text: &&str| {
        let symbols = text.bytes();
        symbols.len() == 19
            && text
                .bytes()
                .all(|byte| byte.is_ascii_digit() || b"-:T".contains(&byte))
    };
    date.get(..19)
        .filter(is_date)
        .unwrap_or("1970-01-01T00:00:00")
}
