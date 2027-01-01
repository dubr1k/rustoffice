//! Текст OpenDocument читается так, как его видит LibreOffice, и возвращается
//! без потерь.

use ro_codecs::Limits;
use ro_manuscript::{
    Align, Block, Manuscript, Marker, Merge, Paragraph, Piece, RevisionKind, Script, Start,
    TextLook,
};
use ro_odf::OdfFile;

const NAMES: &str = "xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
    xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" \
    xmlns:t=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
    xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" \
    xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" \
    xmlns:xlink=\"http://www.w3.org/1999/xlink\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
    xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\"";

/// Документ из одного файла. Префикс текста нарочно не обычный.
fn sample() -> Manuscript {
    let text = format!(
        r##"<?xml version="1.0"?><office:document {NAMES} office:mimetype="application/vnd.oasis.opendocument.text">
<office:meta><dc:title>Отчёт</dc:title><meta:user-defined meta:name="Номер" meta:value-type="float">17</meta:user-defined></office:meta>
<office:styles>
<style:default-style style:family="paragraph"><style:text-properties fo:font-size="12pt"/></style:default-style>
<style:style style:name="Standard" style:family="paragraph"/>
<style:style style:name="Heading_20_1" style:display-name="Heading 1" style:family="paragraph" style:parent-style-name="Standard" style:default-outline-level="1"><style:text-properties fo:font-size="150%" fo:font-weight="bold"/></style:style>
</office:styles>
<office:automatic-styles>
<style:style style:name="P1" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:text-align="center" fo:margin-left="1in"><style:tab-stops><style:tab-stop style:position="1in"/></style:tab-stops></style:paragraph-properties><style:text-properties fo:font-style="italic"/></style:style>
<style:style style:name="P2" style:family="paragraph" style:parent-style-name="Standard" style:master-page-name="Wide"/>
<style:style style:name="T1" style:family="text"><style:text-properties style:text-position="super 58%"/></style:style>
<t:list-style style:name="L1"><t:list-level-style-number t:level="1" style:num-format="1" style:num-suffix="."><style:list-level-properties t:space-before="0.25in" t:min-label-width="0.25in"/></t:list-level-style-number></t:list-style>
<style:page-layout style:name="A"><style:page-layout-properties fo:page-width="11in" fo:page-height="8.5in" style:print-orientation="landscape" fo:margin="1in"/><style:header-style><style:header-footer-properties fo:min-height="0.5in"/></style:header-style></style:page-layout>
</office:automatic-styles>
<office:master-styles><style:master-page style:name="Standard" style:page-layout-name="A"/><style:master-page style:name="Wide" style:page-layout-name="A"><style:header><t:p>верх <t:page-number>7</t:page-number></t:p></style:header></style:master-page></office:master-styles>
<office:body><office:text>
<t:tracked-changes><t:changed-region t:id="c1"><t:deletion><office:change-info><dc:creator>А</dc:creator><dc:date>2026-12-22T10:00:00.5</dc:date></office:change-info><t:p>было</t:p></t:deletion></t:changed-region></t:tracked-changes>
<t:h t:style-name="Heading_20_1" t:outline-level="1">Глава</t:h>
<t:p t:style-name="P1">два  пробела<t:s t:c="2"/>и
 строка<t:span t:style-name="T1">2</t:span><t:change t:change-id="c1"/><t:note t:note-class="footnote"><t:note-citation>1</t:note-citation><t:note-body><t:p>сноска</t:p></t:note-body></t:note></t:p>
<t:list t:style-name="L1"><t:list-item><t:p>раз</t:p><t:p>ещё</t:p></t:list-item><t:list-item t:start-value="5"><t:p>пять</t:p></t:list-item></t:list>
<table:table><table:table-column table:number-columns-repeated="3"/>
<table:table-row><table:table-cell table:number-rows-spanned="2" table:number-columns-spanned="2"><t:p>а</t:p></table:table-cell><table:covered-table-cell/><table:table-cell><t:p>б</t:p></table:table-cell></table:table-row>
<table:table-row><table:covered-table-cell table:number-columns-repeated="2"/><table:table-cell><t:p>в</t:p></table:table-cell></table:table-row></table:table>
<t:p t:style-name="P2"><t:a xlink:href="https://example.org">ссылка</t:a></t:p>
</office:text></office:body></office:document>"##
    );
    let file = OdfFile::open(text.into_bytes(), Limits::default()).unwrap();
    ro_odt::read(&file).unwrap().0
}

fn paragraphs(manuscript: &Manuscript) -> Vec<&Paragraph> {
    let blocks = manuscript.blocks.iter().filter_map(|block| match block {
        Block::Paragraph(paragraph) => Some(paragraph),
        Block::Table(_) => None,
    });
    blocks.collect()
}

#[test]
fn unformatted_cell_values_survive_without_running_table_formulas() {
    let text = format!(
        r#"<office:document {NAMES} office:mimetype="application/vnd.oasis.opendocument.text">
        <office:body><office:text><table:table>
        <table:table-row>
        <table:table-cell office:value-type="float" office:value="24.5" table:formula="ooow:10+14.5"/>
        <table:table-cell office:value-type="float" office:value="2" table:formula="ooow:1+1">
            <t:p>2,00</t:p></table:table-cell>
        <table:table-cell office:value-type="date" office:date-value="2027-01-01"/>
        <table:table-cell office:value-type="string" office:string-value="Архив"/>
        <table:table-cell office:value-type="float" office:value="999"><t:p/></table:table-cell>
        <table:table-cell table:formula="ooow:1+1"/>
        </table:table-row></table:table></office:text></office:body></office:document>"#
    );
    let file = OdfFile::open(text.into_bytes(), Limits::default()).unwrap();
    let (document, notices) = ro_odt::read(&file).unwrap();
    assert_eq!(document.texts(), ["24.5", "2,00", "2027-01-01", "Архив"]);
    assert_eq!(notices.len(), 2);
    let (bytes, _) = ro_odt::write(&document, &Limits::default()).unwrap();
    let file = OdfFile::open(bytes, Limits::default()).unwrap();
    let (again, notices) = ro_odt::read(&file).unwrap();
    assert_eq!(document.texts(), again.texts());
    assert!(notices.is_empty());
}

#[test]
fn repeated_rows_are_not_silently_truncated() {
    let rows = |count: &str, columns: &str| {
        let text = format!(
            r#"<office:document {NAMES} office:mimetype="application/vnd.oasis.opendocument.text">
            <office:body><office:text><table:table>
            <table:table-row table:number-rows-repeated="{count}">
            <table:table-cell table:number-columns-repeated="{columns}"><t:p>15</t:p></table:table-cell>
            </table:table-row></table:table></office:text></office:body></office:document>"#
        );
        let file = OdfFile::open(text.into_bytes(), Limits::default()).unwrap();
        ro_odt::read(&file)
    };
    let (document, _) = rows("1001", "1").unwrap();
    assert_eq!(document.texts().len(), 1001);
    for (count, columns) in [
        ("32768", "1"),
        ("1", "64"),
        ("1", "99999999999999999999999999"),
    ] {
        assert!(matches!(
            rows(count, columns),
            Err(ro_odf::OdfError::TooLarge)
        ));
    }
}

#[test]
fn cell_padding_and_its_absence_survive_an_edit_in_another_cell() {
    let text = format!(
        r#"<office:document {NAMES} office:mimetype="application/vnd.oasis.opendocument.text">
        <office:automatic-styles>
        <style:style style:name="A" style:family="table-cell"><style:table-cell-properties fo:padding="5pt"/></style:style>
        <style:style style:name="B" style:family="table-cell"><style:table-cell-properties fo:padding="2pt" fo:padding-top="0pt" fo:padding-left="9pt"/></style:style>
        </office:automatic-styles><office:body><office:text>
        <table:table><table:table-column table:number-columns-repeated="3"/>
        <table:table-row>
        <table:table-cell table:style-name="A"><t:p>Исходный</t:p></table:table-cell>
        <table:table-cell table:style-name="B"><t:p>Контроль</t:p></table:table-cell>
        <table:table-cell><t:p>Без полей</t:p></table:table-cell>
        </table:table-row></table:table></office:text></office:body></office:document>"#
    );
    let file = OdfFile::open(text.into_bytes(), Limits::default()).unwrap();
    let (mut document, _) = ro_odt::read(&file).unwrap();
    let Block::Table(table) = &mut document.blocks[0] else {
        panic!()
    };
    let mut changed = Paragraph::default();
    changed.push("Правка", &TextLook::default());
    table.rows[0].cells[0].blocks = vec![Block::Paragraph(changed)];
    let (bytes, _) = ro_odt::write(&document, &Limits::default()).unwrap();
    let file = OdfFile::open(bytes, Limits::default()).unwrap();
    let (again, _) = ro_odt::read(&file).unwrap();
    let Block::Table(table) = &again.blocks[0] else {
        panic!()
    };
    let cells = &table.rows[0].cells;
    assert_eq!(table.cell_margins(&cells[0]), [100; 4]);
    assert_eq!(table.cell_margins(&cells[1]), [0, 40, 40, 180]);
    assert_eq!(table.cell_margins(&cells[2]), [0; 4]);
    assert_eq!(document.texts(), again.texts());
}

#[test]
fn column_and_row_defaults_apply_only_to_cells_without_a_style() {
    let text = format!(
        r##"<office:document {NAMES} office:mimetype="application/vnd.oasis.opendocument.text">
        <office:automatic-styles>
        <style:style style:name="A" style:family="table-cell"><style:table-cell-properties fo:padding="5pt" fo:background-color="#113355"/></style:style>
        <style:style style:name="B" style:family="table-cell"><style:table-cell-properties fo:padding="2pt" style:vertical-align="bottom"/></style:style>
        </office:automatic-styles><office:body><office:text>
        <table:table>
        <table:table-column table:number-columns-repeated="2" table:default-cell-style-name="A"/>
        <table:table-row><table:table-cell table:number-columns-repeated="2"/></table:table-row>
        <table:table-row table:default-cell-style-name="B">
        <table:table-cell/><table:table-cell table:style-name="A"/>
        </table:table-row></table:table></office:text></office:body></office:document>"##
    );
    let file = OdfFile::open(text.into_bytes(), Limits::default()).unwrap();
    let (document, _) = ro_odt::read(&file).unwrap();
    let (bytes, _) = ro_odt::write(&document, &Limits::default()).unwrap();
    let file = OdfFile::open(bytes, Limits::default()).unwrap();
    let (again, _) = ro_odt::read(&file).unwrap();
    let Block::Table(table) = &again.blocks[0] else {
        panic!()
    };
    for cell in [
        &table.rows[0].cells[0],
        &table.rows[0].cells[1],
        &table.rows[1].cells[1],
    ] {
        assert_eq!(table.cell_margins(cell), [100; 4]);
        assert_eq!(cell.fill, Some([17, 51, 85]));
    }
    let other = &table.rows[1].cells[0];
    assert_eq!(table.cell_margins(other), [40; 4]);
    assert_eq!(other.fill, None);
    assert_eq!(other.align, ro_manuscript::VerticalAlign::Bottom);
}

fn check(manuscript: &Manuscript) {
    let custom = ("Номер".to_owned(), "17".to_owned());
    assert_eq!(manuscript.properties.custom, [custom]);
    let all = paragraphs(manuscript);
    assert_eq!(manuscript.heading(all[0]), Some(1));
    let size = manuscript.text_look(all[0], &TextLook::default());
    assert_eq!((size.half_points, size.bold), (Some(36), Some(true)));

    let second = all[1];
    assert_eq!(second.text(), "два пробела  и строка2");
    assert_eq!(second.look.align, Some(Align::Center));
    // Табуляция в файле отсчитана от отступа.
    assert_eq!(second.look.tabs[0].place, 2880);
    let looks: Vec<(&str, &TextLook)> = second
        .pieces
        .iter()
        .filter_map(|piece| match piece {
            Piece::Text(text, look) => Some((text.as_str(), look)),
            _ => None,
        })
        .collect();
    assert_eq!(looks[0].1.italic, Some(true));
    assert_eq!((looks[1].0, looks[1].1.script), ("2", Some(Script::Above)));
    let revision = looks[2].1.revision.as_ref().unwrap();
    assert_eq!((looks[2].0, revision.kind), ("было", RevisionKind::Deleted));
    assert_eq!(revision.date, "2026-12-22T10:00:00Z");
    assert_eq!(manuscript.notes.len(), 1);

    let (list, level) = all[2].look.list.unwrap();
    let own = &manuscript.lists[list].levels[usize::from(level)];
    assert_eq!((own.marker, own.text.as_str()), (Marker::Decimal, "%1."));
    assert_eq!((own.start_indent, own.first_indent), (720, -360));
    let (other, _) = all[4].look.list.unwrap();
    assert_eq!(manuscript.lists[other].levels[0].start, 5);

    let table = manuscript.blocks.iter().find_map(|block| match block {
        Block::Table(table) => Some(table),
        Block::Paragraph(_) => None,
    });
    let table = table.unwrap();
    let shape = |row: usize| -> Vec<(usize, Merge)> {
        let cells = table.rows[row].cells.iter();
        cells.map(|cell| (cell.columns, cell.merge)).collect()
    };
    assert_eq!(shape(0), [(2, Merge::Start), (1, Merge::None)]);
    assert_eq!(shape(1), [(2, Merge::Below), (1, Merge::None)]);

    assert!(matches!(&all[5].pieces[0], Piece::Link(target, _) if target == "https://example.org"));
    assert_eq!(manuscript.sections.len(), 2);
    let last = &manuscript.sections[1];
    assert_eq!(
        (last.start, last.page.is_landscape),
        (Start::NextPage, true)
    );
    assert_eq!((last.page.header, last.page.top), (1440, 2160));
    assert_eq!(manuscript.band_texts(), ["верх 7"]);
}

#[test]
fn a_document_is_read_and_written() {
    let manuscript = sample();
    check(&manuscript);
    let (bytes, notices) = ro_odt::write(&manuscript, &Limits::default()).unwrap();
    assert!(notices.is_empty());
    // Вид документа лежит в начале архива без сжатия.
    assert_eq!(&bytes[30..38], b"mimetype");
    assert_eq!(&bytes[38..77], b"application/vnd.oasis.opendocument.text");
    let file = OdfFile::open(bytes, Limits::default()).unwrap();
    let (again, notices) = ro_odt::read(&file).unwrap();
    assert!(notices.is_empty());
    check(&again);
    assert_eq!(again.properties, manuscript.properties);
}

#[test]
fn a_page_break_splits_the_paragraph() {
    let mut manuscript = Manuscript::standard();
    let mut paragraph = Paragraph::default();
    paragraph.push("до", &TextLook::default());
    paragraph
        .pieces
        .push(Piece::Break(ro_manuscript::Break::Page));
    paragraph.push("после", &TextLook::default());
    manuscript.blocks.push(Block::Paragraph(paragraph));
    let (bytes, _) = ro_odt::write(&manuscript, &Limits::default()).unwrap();
    let file = OdfFile::open(bytes, Limits::default()).unwrap();
    let (again, _) = ro_odt::read(&file).unwrap();
    let all = paragraphs(&again);
    assert_eq!(
        (all[0].text(), all[1].text()),
        ("до".into(), "после".into())
    );
    assert_eq!(all[1].look.page_break, Some(true));
}

#[test]
fn fractional_line_spacing_survives_an_edit_in_another_paragraph() {
    use ro_manuscript::Leading;
    let mut document = Manuscript::standard();
    let spaces = [1, 239, 259, 277, 278, 360];
    for space in spaces {
        let mut own = Paragraph::default();
        own.look.leading = Some(Leading::Lines(space));
        own.push("Текст", &TextLook::default());
        document.blocks.push(Block::Paragraph(own));
    }
    for _ in 0..2 {
        let (bytes, _) = ro_odt::write(&document, &Limits::default()).unwrap();
        let file = OdfFile::open(bytes, Limits::default()).unwrap();
        document = ro_odt::read(&file).unwrap().0;
        let got: Vec<_> = paragraphs(&document)
            .iter()
            .map(|p| p.look.leading)
            .collect();
        assert_eq!(got, spaces.map(|space| Some(Leading::Lines(space))));
        let Block::Paragraph(first) = &mut document.blocks[0] else {
            panic!()
        };
        first.push(" и правка", &TextLook::default());
    }
}
