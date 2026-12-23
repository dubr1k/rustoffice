//! Колонтитулы правятся как текст и записываются в свои части.

use ro_codecs::Limits;
use ro_docx::DocxFile;
use ro_i18n::Language;
use ro_opc::Package;
use ro_writer::{
    BandPlace, Document, LayoutEdit as E, PageNumber, ParagraphId, Position, SectionStart,
    Selection, WriterSession, close_band, open_band,
};

struct Desk {
    file: DocxFile,
    session: WriterSession,
}

impl Desk {
    fn new() -> Self {
        let (file, document) = DocxFile::blank(Language::Russian).unwrap();
        let session = WriterSession::new(document);
        Self { file, session }
    }

    fn caret(&self) -> Selection {
        let first = self.session.model().paragraphs()[0].id;
        Selection::caret(Position::new(first, 0))
    }

    fn edit(&mut self, at: ParagraphId, edit: E) {
        let at = Selection::caret(Position::new(at, 0));
        let edit = self.session.model().layout_edit(&at, &edit).unwrap();
        self.session.commit(edit).unwrap();
    }

    fn typed(&mut self, text: &str) {
        let edit = self.session.model().insert_text(&self.caret(), text);
        self.session.commit(edit.unwrap()).unwrap();
    }

    fn save(&self) -> (Vec<u8>, DocxFile, Document) {
        let bytes = self.file.write(self.session.model()).unwrap();
        let (file, document) = DocxFile::open(bytes.clone(), Limits::default()).unwrap();
        (bytes, file, document)
    }

    fn reopen(&mut self) {
        let (_, file, document) = self.save();
        self.file = file;
        self.session = WriterSession::new(document);
    }
}

fn text(document: &Document, end: Option<ParagraphId>, index: usize) -> String {
    let band = document.band(end, index);
    band.map(|(_, band)| band.text()).unwrap_or_default()
}

#[test]
fn a_footer_with_paragraphs_and_numbers_round_trips() {
    let mut desk = Desk::new();
    desk.typed("Текст");
    let place = BandPlace {
        end: None,
        index: 1,
    };
    open_band(&mut desk.session, place).unwrap();
    desk.typed("Лист \nКонец");
    let after = Position::new(ParagraphId(0), "Лист ".len());
    let edit = desk.session.model();
    let edit = edit.insert_number(&Selection::caret(after), PageNumber::Pages);
    desk.session.commit(edit.unwrap()).unwrap();
    // Открытый колонтитул не мешает записать весь документ.
    let (_, _, saved) = desk.save();
    assert_eq!(saved.paragraphs()[0].text(), "Текст");
    assert_eq!(text(&saved, None, 1), "Лист {PAGES}\nКонец");
    desk.reopen();
    open_band(&mut desk.session, place).unwrap();
    desk.typed("Мой ");
    close_band(&mut desk.session);
    let (_, _, saved) = desk.save();
    assert_eq!(text(&saved, None, 1), "Мой Лист {PAGES}\nКонец");
}

#[test]
fn sections_and_even_pages_get_their_own_parts() {
    let mut desk = Desk::new();
    desk.typed("Раз\nДва");
    let first = desk.session.model().paragraphs()[0].id;
    let last = desk.session.model().paragraphs()[1].id;
    desk.edit(first, E::Section(Some(SectionStart::NextPage)));
    desk.edit(first, E::Band(0, "Общий".into()));
    desk.reopen();
    desk.edit(last, E::OwnBand(0, true));
    desk.edit(last, E::Band(0, "Свой".into()));
    desk.edit(first, E::EvenPages(true));
    desk.edit(first, E::Band(4, "Чётный {PAGE}".into()));
    let (bytes, _, saved) = desk.save();
    assert!(saved.has_even);
    let first = saved.sections().next().unwrap().0;
    assert_eq!(text(&saved, first, 0), "Общий");
    assert_eq!(text(&saved, None, 0), "Свой");
    assert_eq!(text(&saved, None, 4), "Чётный {PAGE}");
    let package = Package::open(bytes, Limits::default()).unwrap();
    let headers = package.part_names().filter(|name| name.contains("header"));
    assert_eq!(headers.count(), 3);
    desk.reopen();
    desk.edit(last, E::OwnBand(0, false));
    desk.edit(last, E::EvenPages(false));
    let (_, _, saved) = desk.save();
    assert_eq!(text(&saved, None, 0), "Общий");
    assert!(!saved.has_even);
}
