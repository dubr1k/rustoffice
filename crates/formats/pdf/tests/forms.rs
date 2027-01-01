//! Поля формы читаются, заполняются и дописываются к файлу.

use std::fmt::Write;

use ro_codecs::Limits;
use ro_pdf::{Document, EditError, FieldKind, PdfSession};
use ro_pdf_format::PdfFile;

fn sample() -> Vec<u8> {
    sample_with("", "")
}

/// Форма со свойством `form` и полем имени, у которого есть `value`.
fn sample_with(form: &str, value: &str) -> Vec<u8> {
    sample_with_choice(form, value, "/Ff 131072/Opt[[(m)(Moscow)][(k)(Kazan)]]")
}

fn sample_with_choice(form: &str, value: &str, choice: &str) -> Vec<u8> {
    let look = "<</Type/XObject/Subtype/Form/BBox[0 0 10 10]/Length 0>>\nstream\n\nendstream";
    let button = "/Subtype/Widget/AP<</N<</Off 11 0 R";
    let objects = [
        format!(
            "<</Type/Catalog/Pages 2 0 R/AcroForm<<{form}/DA(/Helv 0 Tf 0 g)/Fields[4 0 R 6 0 R 7 0 R 10 0 R]>>>>"
        ),
        "<</Type/Pages/Count 1/Kids[3 0 R]>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Annots[5 0 R 6 0 R 8 0 R 9 0 R 10 0 R]>>"
            .into(),
        "<</T(person)/Kids[5 0 R]>>".into(),
        format!(
            "<</T(name)/Parent 4 0 R/FT/Tx/MaxLen 12{value}/Subtype/Widget/Rect[20 300 200 320]/MK<</BC[0]/BG[1 1 0.8]>>/Ff 2>>"
        ),
        format!("<</T(agree)/FT/Btn/Rect[20 260 30 270]{button}/Yes 11 0 R>>>>/AS/Off/V/Off>>"),
        "<</T(size)/FT/Btn/Ff 49152/Kids[8 0 R 9 0 R]>>".into(),
        format!("<</Parent 7 0 R/Rect[20 230 30 240]{button}/#D0#9C 11 0 R>>>>/AS/Off>>"),
        format!("<</Parent 7 0 R/Rect[40 230 50 240]{button}/L 11 0 R>>>>/AS/Off>>"),
        format!("<</T(city)/FT/Ch{choice}/Subtype/Widget/Rect[20 200 120 216]>>"),
        look.into(),
    ];
    let mut output = String::from("%PDF-1.5\n");
    let size = objects.len() + 1;
    let mut table = format!("xref\n0 {size}\n0000000000 65535 f \n");
    for (index, body) in objects.iter().enumerate() {
        writeln!(table, "{:010} 00000 n ", output.len()).unwrap();
        write!(output, "{} 0 obj\n{body}\nendobj\n", index + 1).unwrap();
    }
    let start = output.len();
    let trailer = format!("trailer\n<</Size {size}/Root 1 0 R>>\nstartxref");
    write!(output, "{table}{trailer}\n{start}\n%%EOF").unwrap();
    output.into_bytes()
}

fn open(bytes: &[u8]) -> (PdfFile, Document) {
    PdfFile::open(bytes, Limits::default()).unwrap()
}

fn fill(session: &mut PdfSession, name: &str, value: &str) {
    let mut fields = session.model().fields.iter();
    let id = fields.find(|field| field.name == name).unwrap().id;
    let edit = session.model().fill_field(id, vec![value.into()]).unwrap();
    session.commit(edit).unwrap();
}

#[test]
fn values_and_looks_are_appended() {
    let source = sample();
    let (file, document) = open(&source);
    assert_eq!(document.fields.len(), 4);
    assert_eq!(document.fields[0].name, "person.name");
    assert!(document.fields[0].is_required);
    assert_eq!(document.pages[0].widgets.len(), 5);
    let before = document.clone();
    let mut session = PdfSession::new(document);
    fill(&mut session, "person.name", "Анна");
    fill(&mut session, "agree", "Yes");
    fill(&mut session, "size", "М");
    // Вариант можно назвать подписью.
    fill(&mut session, "city", "Kazan");
    let saved = file.write(session.model()).unwrap();
    assert!(saved.starts_with(&source));
    let (_, again) = open(&saved);
    let values: Vec<String> = again
        .fields
        .iter()
        .map(|field| field.value.join(","))
        .collect();
    assert_eq!(values, ["Анна", "Yes", "М", "k"]);
    while session.undo() {}
    assert_eq!(session.model(), &before);
    assert_eq!(file.write(session.model()).unwrap(), source);
}

/// С флагом просмотрщик рисует поля сам, и русских букв в них не видно.
#[test]
fn viewers_show_the_written_looks() {
    let save = |value: &str, name: &str, wanted: &str| {
        let (file, document) = open(&sample_with("/NeedAppearances true", value));
        let mut session = PdfSession::new(document);
        fill(&mut session, name, wanted);
        let saved = file.write(session.model()).unwrap();
        String::from_utf8_lossy(&saved).into_owned()
    };
    let has_flag = |saved: &str| !saved.contains("/NeedAppearances false");
    assert!(!has_flag(&save("", "person.name", "Анна")));
    assert!(!has_flag(&save("/V(Anna)", "person.name", "Анна")));
    // Рисунка для прежнего значения нет, его покажет только сам просмотрщик.
    assert!(has_flag(&save("/V(Anna)", "agree", "Yes")));
}

#[test]
fn filling_text_keeps_rollover_and_pressed_appearances() {
    use hayro_interpret::hayro_syntax::{
        Pdf,
        object::{Dict, ObjectIdentifier, Stream},
    };
    let source = sample_with("", "/AP<</N 11 0 R/R 11 0 R/D 11 0 R>>");
    let (file, doc) = open(&source);
    let other = doc.fields[1..].to_vec();
    let mut session = PdfSession::new(doc);
    fill(&mut session, "person.name", "Мария");
    let saved = file.write(session.model()).unwrap();
    assert!(saved.starts_with(&source));
    let (_, after) = open(&saved);
    assert_eq!(after.fields[0].text(), "Мария");
    assert_eq!(after.fields[1..], other);
    let pdf = Pdf::new(std::sync::Arc::new(saved)).unwrap();
    let field = pdf
        .xref()
        .get::<Dict<'_>>(ObjectIdentifier::new(5, 0))
        .unwrap();
    let looks = field.get::<Dict<'_>>("AP").unwrap();
    for mode in ["R", "D"] {
        assert!(looks.get::<Stream<'_>>(mode).is_some(), "{mode}");
    }
    let current = looks.get::<Stream<'_>>("N").unwrap();
    assert!(!current.decoded_data().unwrap().is_empty());
}

#[test]
fn wrong_values_are_refused() {
    let (_, document) = open(&sample());
    let [name, agree, _, city] = document.fields.as_slice() else {
        panic!("{:?}", document.fields);
    };
    assert!(matches!(
        name.kind,
        FieldKind::Text {
            limit: Some(12),
            ..
        }
    ));
    let fill = |field: &ro_pdf::Field, value: &str| {
        document.fill_field(field.id, vec![value.to_owned()]).err()
    };
    assert_eq!(
        fill(name, "длиннее двенадцати"),
        Some(EditError::LongField(12))
    );
    assert_eq!(fill(name, "a\nb"), Some(EditError::OneLineField));
    assert_eq!(
        fill(agree, "No"),
        Some(EditError::UnknownOption("No".into()))
    );
    assert_eq!(
        fill(city, "Omsk"),
        Some(EditError::UnknownOption("Omsk".into()))
    );
}

#[test]
fn importing_a_form_page_is_refused_before_any_fields_are_lost() {
    let (file, doc) = open(&sample());
    assert!(matches!(
        file.duplicate_pages(&doc, &[0]),
        Err(EditError::ImportForm(1))
    ));
    let source = file.into_import(doc).unwrap();
    assert_eq!(source.pages[0].widgets.len(), 5);
    assert!(matches!(
        source.check_pages(&[0]),
        Err(EditError::ImportForm(1))
    ));
    let (_, destination) = open(&sample());
    let edit = destination.import_pages(0, &[(source.into(), vec![0])]);
    assert!(matches!(edit, Err(EditError::ImportForm(1))));
    assert_eq!(destination.fields.len(), 4);
    assert_eq!(destination.pages.len(), 1);
}

#[test]
fn multiselect_indices_survive_when_a_producer_omits_the_value_array() {
    let source = sample_with_choice("", "", "/Ff 2097152/I[0 1]/Opt[[(m)(M)][(k)(K)]]");
    let (file, doc) = open(&source);
    assert_eq!(doc.fields[3].value, ["m", "k"]);
    assert_eq!(doc.fields[3].text(), "M, K");
    let mut session = PdfSession::new(doc);
    fill(&mut session, "person.name", "Анна");
    let first = file.write(session.model()).unwrap();
    assert_eq!(open(&first).1.fields[3].value, ["m", "k"]);
    fill(&mut session, "city", "K");
    assert!(session.undo());
    assert_eq!(session.model().fields[3].value, ["m", "k"]);
    assert!(session.redo());
    let saved = file.write(session.model()).unwrap();
    assert_eq!(open(&saved).1.fields[3].value, ["k"]);
}

#[test]
fn choice_respects_explicit_values_and_does_not_guess_bad_indices() {
    let read = |indices: &str| {
        let options = format!("/Opt[(A)(B)(C)]{indices}");
        open(&sample_with_choice("", "", &options)).1.fields[3]
            .value
            .clone()
    };
    assert_eq!(read("/I[1]"), ["B"]);
    assert_eq!(read("/V(C)/I[0]"), ["C"]);
    for bad in [
        "/V()/I[0]",
        "/I[0 1]",
        "/I[-1]",
        "/I[3]",
        "/Ff 2097152/I[0 (bad) 1]",
        "/Ff 2097152/I[2 0]",
        "/Ff 2097152/I[1 1]",
    ] {
        assert!(read(bad).is_empty(), "{bad}");
    }
    let source = sample_with_choice("", "", "/Opt[42(A)(B)]/I[1]");
    assert!(open(&source).1.fields[3].value.is_empty());
}

#[test]
fn ambiguous_index_only_selection_stays_read_only_with_a_notice() {
    for value in [
        "/Opt[[(A)(Start)][(A)(End)]]/I[1]",
        "/Opt[42(A)(B)]/I[1]",
        "/Opt[(A)(B)]/I[9]",
    ] {
        let bytes = sample_with_choice("", "", value);
        let (file, doc) = open(&bytes);
        let choice = &doc.fields[3];
        assert!(choice.locked.is_some(), "{value}");
        assert!(!file.notices().is_empty());
        assert!(doc.fill_field(choice.id, vec!["A".into()]).is_err());
        let mut session = PdfSession::new(doc);
        fill(&mut session, "person.name", "Иван");
        let copy = file.write(session.model()).unwrap();
        assert!(copy.starts_with(&bytes));
        assert!(open(&copy).1.fields[3].locked.is_some());
    }
}
