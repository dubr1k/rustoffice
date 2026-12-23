//! RTF читается так, как его видит Word, и возвращается без потерь.

use ro_manuscript::{
    Align, Block, Manuscript, Marker, Merge, NoteKind, Paragraph, Piece, RevisionKind, TextLook,
    Underline,
};

fn paragraph(manuscript: &Manuscript, index: usize) -> &Paragraph {
    let paragraphs = manuscript.blocks.iter().filter_map(|block| match block {
        Block::Paragraph(paragraph) => Some(paragraph),
        Block::Table(_) => None,
    });
    paragraphs.into_iter().nth(index).unwrap()
}

const SAMPLE: &str = r#"{\rtf1\ansi\ansicpg1251\deff0{\fonttbl{\f0\fcharset204 Times New Roman;}{\f1\fcharset2 Symbol;}}
{\colortbl;\red255\green0\blue0;}
{\stylesheet{\s0\fs24 Normal;}{\s1\b\fs32\outlinelevel0\sbasedon0\snext0 heading 1;}}
{\*\listtable{\list{\listlevel\levelnfc0\levelstartat3{\leveltext\'02\'00.;}{\levelnumbers\'01;}\fi-360\li720}\listid7}}
{\*\listoverridetable{\listoverride\listid7\listoverridecount0\ls1}}
{\info{\title \'ce\'f2\'f7\'b8\'f2}}{\*\userprops{\propname \'ce\'f2\'e4\'e5\'eb}\proptype30{\staticval A & B}{\propname No}\proptype3{\staticval 17}}\paperw11906\paperh16838
\pard\plain\s1\b\fs32 \'c3\'eb\'e0\'e2\'e0 {\b0\cf1 1}\par
\pard\plain\ls1\ilvl0\fi-360\li720\qc \u1087?\u1091?\u1085?\u1082?\u1090?{\ul\deleted  x}\par
\pard\plain {\field{\*\fldinst HYPERLINK "https://example.org"}{\fldrslt site}}{\footnote\ftnalt\pard\plain note}{\field{\*\fldinst DDEAUTO cmd}{\fldrslt 5}}\par
\trowd\trgaph108\trleft0\clvmgf\cellx2000\cellx4000\pard\intbl a\cell b\cell\row
\trowd\trgaph108\trleft0\clvmrg\cellx2000\clmgf\cellx3000\clmrg\cellx4000\pard\intbl\cell c\cell\cell\row
\pard\plain end}"#;

fn sample() -> Manuscript {
    ro_rtf::read(SAMPLE.as_bytes()).unwrap().0
}

#[test]
fn a_document_from_word_is_read() {
    let manuscript = sample();
    let heading = paragraph(&manuscript, 0);
    assert_eq!(heading.text(), "Глава 1");
    assert_eq!(manuscript.heading(heading), Some(1));
    // Оформление стиля в тексте не повторяется, отмена остаётся.
    let looks: Vec<&TextLook> = heading
        .pieces
        .iter()
        .filter_map(|piece| match piece {
            Piece::Text(_, look) => Some(look),
            _ => None,
        })
        .collect();
    assert!(looks[0].is_empty());
    assert_eq!(
        (looks[1].bold, looks[1].color),
        (Some(false), Some([255, 0, 0]))
    );

    let item = paragraph(&manuscript, 1);
    assert_eq!(
        (item.text().as_str(), item.look.align),
        ("пункт", Some(Align::Center))
    );
    let level = &manuscript.lists[item.look.list.unwrap().0].levels[0];
    assert_eq!(
        (level.marker, level.start, level.text.as_str()),
        (Marker::Decimal, 3, "%1.")
    );

    let custom = [("Отдел", "A & B"), ("No", "17")];
    let custom = custom.map(|(name, value)| (name.to_owned(), value.to_owned()));
    assert_eq!(manuscript.properties.custom, custom);

    let link = paragraph(&manuscript, 2);
    assert!(matches!(&link.pieces[0], Piece::Link(target, _) if target == "https://example.org"));
    assert_eq!(manuscript.notes[0].kind, NoteKind::Endnote);

    let table = manuscript.blocks.iter().find_map(|block| match block {
        Block::Table(table) => Some(table),
        Block::Paragraph(_) => None,
    });
    let table = table.unwrap();
    assert_eq!(table.widths, [2000, 1000, 1000]);
    assert_eq!(table.rows[0].cells[1].columns, 2);
    assert_eq!(table.rows[1].cells[0].merge, Merge::Below);
    assert_eq!(table.rows[1].cells[1].columns, 2);
    assert_eq!(paragraph(&manuscript, 3).text(), "end");
}

#[test]
fn a_written_document_is_the_same() {
    let manuscript = sample();
    let (bytes, notices) = ro_rtf::write(&manuscript).unwrap();
    assert_eq!(notices.len(), 1, "поле DDE записано текстом");
    assert!(bytes.is_ascii());
    let (again, _) = ro_rtf::read(&bytes).unwrap();
    let texts = |manuscript: &Manuscript| -> Vec<String> {
        (0..4)
            .map(|index| paragraph(manuscript, index).text())
            .collect()
    };
    assert_eq!(texts(&again), texts(&manuscript));
    let item = paragraph(&again, 1);
    let deleted = item.pieces.iter().find_map(|piece| match piece {
        Piece::Text(_, look) if look.is_deleted() => Some(look),
        _ => None,
    });
    let deleted = deleted.unwrap();
    assert_eq!(deleted.underline, Some(Underline::Single));
    assert_eq!(
        deleted.revision.as_ref().unwrap().kind,
        RevisionKind::Deleted
    );
    assert_eq!(again.properties, manuscript.properties);
}

#[test]
fn damaged_files_do_not_break_reading() {
    assert!(ro_rtf::read(b"text").is_err());
    assert!(ro_rtf::read(&[b"{\\rtf1".as_slice(), &[b'{'; 5000]].concat()).is_err());
    for text in [
        "{\\rtf1 a\\cell\\row\\nestrow}}}}b",
        "{\\rtf1{\\field{\\fldrslt x}\\par}\\sect\\sect",
        "{\\rtf1{\\pict\\pngblip zz}{\\footnote{\\footnote",
        "{\\rtf1\\u55357\\'",
        "{\\rtf1\\trowd\\cellx-5\\cellx-9\\intbl a\\cell b\\cell c\\cell\\row",
    ] {
        ro_rtf::read(text.as_bytes()).unwrap();
    }
}

/// Пробел после управляющих слов не становится текстом, когда слов нет.
#[test]
fn text_without_any_look_gets_no_extra_spaces() {
    let mut own = Paragraph::default();
    let bold = TextLook {
        bold: Some(true),
        ..TextLook::default()
    };
    own.push("До ", &TextLook::default());
    own.push("жирный", &bold);
    own.push(" после", &TextLook::default());
    let manuscript = Manuscript {
        blocks: vec![Block::Paragraph(own)],
        ..Manuscript::default()
    };
    let (bytes, _) = ro_rtf::write(&manuscript).unwrap();
    let (again, _) = ro_rtf::read(&bytes).unwrap();
    assert_eq!(paragraph(&again, 0).text(), "До жирный после");
}
