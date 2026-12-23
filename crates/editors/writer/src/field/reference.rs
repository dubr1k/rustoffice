//! Перекрёстные ссылки на заголовки, подписи, пункты списков и закладки.

use ro_i18n::Phrase;

use super::anchor::Anchors;
use super::caption::number_of;
use super::{block, refresh};
use crate::{Document, EditError, OBJECT, ParagraphId, Place, Selection, WriterTransaction};

/// На что ведёт ссылка.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReferenceTarget {
    Paragraph(ParagraphId),
    Bookmark(String),
}

/// Что показывает ссылка.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReferenceView {
    /// Текст заголовка, подписи или закладки.
    #[default]
    Text,
    /// Слово и номер подписи: «Рисунок 2».
    Label,
    /// Только номер.
    Number,
    Page,
}

impl ReferenceView {
    pub const ALL: [Self; 4] = [Self::Text, Self::Label, Self::Number, Self::Page];

    pub fn title(self) -> Phrase {
        match self {
            Self::Text => Phrase::new("Текст целиком", "Entire text"),
            Self::Label => Phrase::new("Слово и номер", "Label and number"),
            Self::Number => Phrase::new("Только номер", "Number only"),
            Self::Page => Phrase::new("Номер страницы", "Page number"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceKind {
    Heading,
    Caption,
    /// Пункт нумерованного списка.
    Item,
    Bookmark,
}

/// Место документа, на которое можно сослаться.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferencePlace {
    pub kind: PlaceKind,
    pub target: ReferenceTarget,
    pub text: String,
}

impl PlaceKind {
    /// Есть ли у такого места, что показать.
    pub fn allows(self, view: ReferenceView) -> bool {
        match view {
            ReferenceView::Text | ReferenceView::Page => true,
            ReferenceView::Label => self == Self::Caption,
            ReferenceView::Number => self != Self::Bookmark,
        }
    }
}

const NOTHING: Phrase = Phrase::new(
    "У этого места нет такого номера или текста",
    "This place has no such number or text",
);

impl Document {
    /// Места для ссылок в порядке документа, закладки в конце.
    pub fn reference_places(&self) -> Vec<ReferencePlace> {
        let blocks = block::blocks(self);
        let paragraphs = self.paragraphs().iter().enumerate();
        let outside = paragraphs
            .filter(|(index, own)| {
                !own.is_empty() && blocks.iter().all(|block| !block.contains(*index))
            })
            .map(|(_, own)| own);
        let own = outside.filter_map(|paragraph| {
            let mark = paragraph.list.as_ref().map(|mark| mark.label.as_str());
            let mark = mark.filter(|mark| mark.contains(char::is_alphanumeric));
            let kind = if self.heading_level(paragraph).is_some() {
                PlaceKind::Heading
            } else if number_of(&paragraph.content).is_some() {
                PlaceKind::Caption
            } else {
                mark.map(|_| PlaceKind::Item)?
            };
            let text = paragraph.content.line();
            let text = match mark {
                Some(mark) => format!("{mark} {}", text.trim()),
                None => text.trim().to_owned(),
            };
            (!text.is_empty()).then_some(ReferencePlace {
                kind,
                target: ReferenceTarget::Paragraph(paragraph.id),
                text,
            })
        });
        let bookmarks = self.bookmarks().into_iter();
        let bookmarks = bookmarks
            .filter(|own| !own.is_hidden())
            .map(|own| ReferencePlace {
                kind: PlaceKind::Bookmark,
                text: own.name.to_string(),
                target: ReferenceTarget::Bookmark(own.name.to_string()),
            });
        own.chain(bookmarks).collect()
    }

    /// Заменяет выделение ссылкой, которая обновляется вместе с целью.
    pub fn insert_reference(
        &self,
        selection: &Selection,
        target: &ReferenceTarget,
        view: ReferenceView,
    ) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        let mut model = self.clone();
        let mut steps = Vec::new();
        let (name, is_listed) = match target {
            ReferenceTarget::Bookmark(name) => {
                if !PlaceKind::Bookmark.allows(view) {
                    return Err(EditError::Structure(NOTHING));
                }
                let known = self.bookmark(name).ok_or(EditError::NoBookmark)?;
                (known.name, false)
            }
            ReferenceTarget::Paragraph(id) => {
                let paragraph = self.paragraph(*id)?;
                let content = &paragraph.content;
                let number = number_of(content).map(|(at, _)| at..at + OBJECT.len_utf8());
                let whole = 0..content.len();
                let (range, is_listed) = match (view, number, &paragraph.list) {
                    (ReferenceView::Label, Some(number), _) => (0..number.end, false),
                    (ReferenceView::Number, _, Some(_)) => (whole, true),
                    (ReferenceView::Number, Some(number), None) => (number, false),
                    (ReferenceView::Text | ReferenceView::Page, ..) => (whole, false),
                    _ => return Err(EditError::Structure(NOTHING)),
                };
                if range.is_empty() || (content.line().trim().is_empty() && !is_listed) {
                    return Err(EditError::Structure(NOTHING));
                }
                let mut anchors = Anchors::new(self, "_Ref");
                let (name, marks) = anchors.range(self, *id, range)?;
                refresh::apply(&mut model, &marks)?;
                steps.extend(marks);
                (name, is_listed)
            }
        };
        let code = match view {
            ReferenceView::Page => format!("PAGEREF {name} \\h"),
            _ if is_listed => format!("REF {name} \\r \\h"),
            _ => format!("REF {name} \\h"),
        };
        let edit = model.insert_field(selection, &code)?;
        steps.extend(edit.operations);
        let label = Phrase::new("Перекрёстная ссылка", "Cross-reference");
        let output = WriterTransaction::new(label, steps);
        Ok(match edit.selection {
            Some(place) => output.select(place),
            None => output,
        })
    }

    /// Можно ли поставить в этом месте оглавление или указатель.
    pub fn can_insert_block(&self, selection: &Selection) -> bool {
        let (start, _) = self.ordered(selection);
        let paragraph = self.paragraph(start.paragraph);
        self.open_band().is_none() && paragraph.is_ok_and(|own| own.place == Place::Body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Caption, Position, WriterSession};

    #[test]
    fn a_reference_keeps_the_number_of_its_caption() {
        let mut session = WriterSession::new(Document::from_lines(["Снимок", "Смотри "]));
        let picture = Selection::caret(Position::new(ParagraphId(0), 0));
        let caption = |text: &str| Caption {
            label: "Рисунок".into(),
            text: text.into(),
            is_above: false,
        };
        let edit = session.model().insert_caption(&picture, &caption("Дом"));
        session.commit(edit.unwrap()).unwrap();
        let place = session.model().reference_places().remove(0);
        assert_eq!(
            (place.kind, place.text.as_str()),
            (PlaceKind::Caption, "Рисунок 1 — Дом")
        );
        let end = Selection::caret(Position::new(ParagraphId(1), "Смотри ".len()));
        let edit = session
            .model()
            .insert_reference(&end, &place.target, ReferenceView::Label);
        session.commit(edit.unwrap()).unwrap();
        let line = |session: &WriterSession| {
            let last = session.model().paragraphs().last().unwrap();
            last.content.line()
        };
        assert_eq!(line(&session), "Смотри Рисунок 1");
        let edit = session.model().insert_caption(&picture, &caption("Сад"));
        session.commit(edit.unwrap()).unwrap();
        assert_eq!(line(&session), "Смотри Рисунок 2");
    }
}
