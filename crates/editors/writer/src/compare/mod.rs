//! Сравнение и объединение документов. Итог — обычные исправления в исходном
//! документе: их принимают и отклоняют по одному.

mod blocks;
mod build;
mod carry;
mod combine;
mod content;
mod pieces;
mod streams;
mod tables;

use ro_comments::Signature;
use ro_i18n::Phrase;

use crate::{BandPlace, Document, EditError, Place, WriterTransaction};
use build::Build;

/// Читает рисунок файла по имени ресурса.
pub type ReadResource<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// Документ и рисунки его файла.
#[derive(Clone, Copy)]
pub struct Compared<'a> {
    pub document: &'a Document,
    pub resource: ReadResource<'a>,
}

/// Что не удалось показать исправлениями.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Losses {
    /// Рисунки, диаграммы и другие объекты, которых не удалось перенести.
    pub objects: usize,
    /// Добавленные и удалённые строки таблиц и таблицы: исправлением отмечен
    /// их текст, но не сами строки.
    pub rows: usize,
    /// Части, которые остались как в исходном документе.
    pub skipped: usize,
}

impl Losses {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Пояснения для пользователя.
    pub fn notes(&self) -> Vec<Phrase> {
        let known = [
            (
                self.objects,
                Phrase::new(
                    "Часть рисунков, диаграмм и других объектов из второго документа не перенесена",
                    "Some pictures, charts and other objects of the second document were not carried over",
                ),
            ),
            (
                self.rows,
                Phrase::new(
                    "У добавленных и удалённых строк таблиц исправлением отмечен только текст. Лишние пустые строки удалите вручную",
                    "Only the text of added and removed table rows is tracked. Delete the empty rows that remain by hand",
                ),
            ),
            (
                self.skipped,
                Phrase::new(
                    "Части с другим строением остались как в первом документе. Сверьте их вручную",
                    "Parts with a different structure were left as in the first document. Check them by hand",
                ),
            ),
        ];
        let known = known.into_iter().filter(|(count, _)| *count > 0);
        known.map(|(_, phrase)| phrase).collect()
    }
}

/// Готовая правка и то, что в неё не вошло.
#[derive(Debug, Clone)]
pub struct Comparison {
    pub edit: WriterTransaction,
    pub losses: Losses,
}

impl Document {
    /// Правка, после которой исправления превращают этот документ в `other`.
    /// Исправления самих документов считаются принятыми.
    pub fn compare(
        own: Compared<'_>,
        other: Compared<'_>,
        reviewer: &Signature,
    ) -> Result<(Document, Comparison), EditError> {
        let base = own.document.whole().without_revisions(true)?;
        let revised = other.document.whole().without_revisions(true)?;
        let own = Compared {
            document: &base,
            ..own
        };
        let other = Compared {
            document: &revised,
            ..other
        };
        let mut build = Build::new(own, other, reviewer.clone());
        build.compare_place(&revised, Place::Body, Place::Body)?;
        for (at, to) in build.shared_bands(&revised) {
            let mut story = revised.clone();
            story.enter_band(to)?;
            build.enter(Some(at))?;
            build.compare_place(&story, Place::Body, Place::Body)?;
        }
        let done = build.finish(Phrase::new("Сравнение документов", "Compare documents"));
        Ok((base, done))
    }

    /// Правка, которая добавляет исправления и примечания другого рецензента
    /// того же документа.
    pub fn combine(
        own: Compared<'_>,
        other: Compared<'_>,
    ) -> Result<(Document, Comparison), EditError> {
        let base = own.document.whole();
        let reviewed = other.document.whole();
        let own = Compared {
            document: &base,
            ..own
        };
        let other = Compared {
            document: &reviewed,
            ..other
        };
        let mut build = Build::new(own, other, Signature::default());
        build.take_comments(&reviewed)?;
        build.combine_place(&reviewed, Place::Body, Place::Body)?;
        for (at, to) in build.shared_bands(&reviewed) {
            let mut story = (*reviewed).clone();
            story.enter_band(to)?;
            build.enter(Some(at))?;
            build.combine_place(&story, Place::Body, Place::Body)?;
        }
        let done = build.finish(Phrase::new("Объединение документов", "Combine documents"));
        Ok((base.into_owned(), done))
    }
}

impl Build<'_> {
    /// Пары колонтитулов, текст которых отличается. Разделов должно быть
    /// поровну, иначе непонятно, что с чем сверять.
    fn shared_bands(&mut self, other: &Document) -> Vec<(BandPlace, BandPlace)> {
        let own: Vec<_> = self.work().sections().map(|(end, _)| end).collect();
        let theirs: Vec<_> = other.sections().map(|(end, _)| end).collect();
        if own.len() != theirs.len() {
            self.losses.skipped += 1;
            return Vec::new();
        }
        let mut output = Vec::new();
        let mut skipped = 0;
        for (end, to) in own.into_iter().zip(theirs) {
            let (section, revised) = (self.work().section(end), other.section(to));
            for index in 0..crate::Band::COUNT {
                match (&section.bands[index], &revised.bands[index]) {
                    (Some(a), Some(b)) if a.is_protected || b.is_protected => skipped += 1,
                    (Some(_), Some(_)) => {
                        let place = |end| BandPlace { end, index };
                        output.push((place(end), place(to)));
                    }
                    (None, None) => {}
                    _ => skipped += 1,
                }
            }
        }
        self.losses.skipped += skipped;
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Position, Selection, WriterSession};

    fn plain(document: &Document) -> Compared<'_> {
        Compared {
            document,
            resource: &|_| None,
        }
    }

    fn lines(document: &Document) -> Vec<String> {
        let paragraphs = document.paragraphs().iter();
        paragraphs.map(|own| own.text().to_owned()).collect()
    }

    fn reviewer(author: &str) -> Signature {
        Signature::new(author, "2026-12-22T10:00:00Z".to_owned())
    }

    fn applied((base, done): (Document, Comparison)) -> Document {
        let mut session = WriterSession::new(base);
        session.commit(done.edit).unwrap();
        session.model().clone()
    }

    #[track_caller]
    fn check(old: &[&str], new: &[&str]) {
        let (old, new) = (
            Document::from_lines(old.iter().copied()),
            Document::from_lines(new.iter().copied()),
        );
        let done = Document::compare(plain(&old), plain(&new), &reviewer("А")).unwrap();
        let marked = applied(done);
        let accepted = marked.without_revisions(true).unwrap();
        assert_eq!(lines(&accepted), lines(&new));
        let rejected = marked.without_revisions(false).unwrap();
        assert_eq!(lines(&rejected), lines(&old));
    }

    #[test]
    fn accepted_changes_give_the_new_text_and_rejected_the_old() {
        check(&["Один"], &["Один"]);
        check(
            &["Срок до 5 мая", "Цена 10"],
            &["Срок до 7 июня", "Цена 10"],
        );
        check(&["А", "Б", "В"], &["А", "В"]);
        check(&["А", "В"], &["А", "Б", "В", "Г"]);
        check(&["А", "Б"], &["А"]);
        check(
            &["Совсем другой текст"],
            &["Ничего похожего здесь нет", "Конец"],
        );
    }

    #[test]
    fn two_reviewers_are_combined() {
        let base = Document::from_lines(["Срок пять дней", "Конец"]);
        let edited = |author: &str, find: &str, with: &str| {
            let mut document = base.clone();
            document.tracks_changes = true;
            document.reviewer = reviewer(author);
            let found = document.find(find).remove(0);
            let edit = document.replace_range(found.paragraph, found.range, with);
            let mut session = WriterSession::new(document);
            session.commit(edit.unwrap()).unwrap();
            session.model().clone()
        };
        let first = edited("А", "пять", "семь");
        let mut second = edited("Б", "дней", "суток");
        let end = Selection::caret(Position::new(second.paragraphs()[1].id, 0));
        let split = second.insert_text(&end, "Штраф\n").unwrap();
        let mut session = WriterSession::new(second);
        session.commit(split).unwrap();
        second = session.model().clone();
        let done = Document::combine(plain(&first), plain(&second)).unwrap();
        assert!(done.1.losses.is_empty());
        let marked = applied(done);
        let accepted = marked.without_revisions(true).unwrap();
        assert_eq!(lines(&accepted), ["Срок семь суток", "Штраф", "Конец"]);
        let rejected = marked.without_revisions(false).unwrap();
        assert_eq!(lines(&rejected), lines(&base));
    }

    #[test]
    fn a_new_row_is_filled_with_tracked_text() {
        let table = |rows: &[[&str; 2]]| {
            let document = Document::from_lines(["", "Итог"]);
            let values: Vec<Vec<String>> = rows
                .iter()
                .map(|row| row.iter().map(|text| (*text).to_owned()).collect())
                .collect();
            let place = Selection::caret(Position::new(document.paragraphs()[0].id, 0));
            let edit = document.insert_table(&place, rows.len() as u32, 2, &values);
            let mut session = WriterSession::new(document);
            session.commit(edit.unwrap()).unwrap();
            session.model().clone()
        };
        let old = table(&[["Имя", "Срок"], ["Ира", "5 мая"]]);
        let new = table(&[["Имя", "Срок"], ["Олег", "3 мая"], ["Ира", "9 мая"]]);
        let done = Document::compare(plain(&old), plain(&new), &reviewer("А")).unwrap();
        assert_eq!(done.1.losses.rows, 1);
        let accepted = applied(done).without_revisions(true).unwrap();
        assert_eq!(accepted.tables[0].rows, 3);
        assert_eq!(lines(&accepted), lines(&new));
    }

    /// Ячейка начинается со вложенной таблицы: внешнюю с ней не путают.
    #[test]
    fn a_nested_table_is_not_taken_for_the_outer_one() {
        let grow = |document: Document, at: usize, values: &[Vec<String>]| {
            let place = Selection::caret(Position::new(document.paragraphs()[at].id, 0));
            let (rows, columns) = (values.len() as u32, values[0].len() as u32);
            let edit = document.insert_table(&place, rows, columns, values);
            let mut session = WriterSession::new(document);
            session.commit(edit.unwrap()).unwrap();
            session.model().clone()
        };
        let sample = |inner: &str, outer: &str| {
            let text = |own: &str| own.to_owned();
            let document = Document::from_lines(["", "Конец"]);
            let document = grow(document, 0, &[vec![text("")], vec![text(outer)]]);
            grow(document, 0, &[vec![text(inner), text("срок")]])
        };
        let (old, new) = (
            sample("пять дней", "Итог один"),
            sample("семь дней", "Итог два"),
        );
        assert_eq!(old.tables.len(), 2);
        let done = Document::compare(plain(&old), plain(&new), &reviewer("А")).unwrap();
        let marked = applied(done);
        assert_eq!(lines(&marked.without_revisions(true).unwrap()), lines(&new));
        assert_eq!(
            lines(&marked.without_revisions(false).unwrap()),
            lines(&old)
        );
    }

    /// Номер ссылки из файла второго документа увёл бы её на чужой адрес.
    #[test]
    fn a_link_of_the_other_file_brings_only_its_address() {
        let old = Document::from_lines(["Начало"]);
        let mut paragraph = crate::Paragraph::new(crate::ParagraphId(0), "");
        let link = crate::Link {
            target: "https://example.org".to_owned(),
            origin: Some(7),
        };
        paragraph.content.push_text(
            "Начало ссылка",
            crate::TextFormat {
                link: Some(link),
                ..Default::default()
            },
        );
        let new = Document::from_paragraphs(vec![paragraph]);
        let done = Document::compare(plain(&old), plain(&new), &reviewer("А")).unwrap();
        let marked = applied(done);
        let runs = marked.paragraphs()[0].content.runs().iter();
        let links: Vec<_> = runs.filter_map(|run| run.format.link.as_ref()).collect();
        assert!(!links.is_empty());
        assert!(links.iter().all(|link| link.origin.is_none()));
    }
}
