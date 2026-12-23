//! Книга OpenDocument читается так, как её видит LibreOffice, и возвращается
//! без потерь.

use std::sync::Arc;

use ro_calc::{Cell, FormulaKind, Range, Value};
use ro_codecs::Limits;
use ro_ledger::{Align, Ledger};
use ro_odf::OdfFile;
use ro_sheets::{Comparison, Condition, Criterion, LinkTarget, SheetVisibility};

const NAMES: &str = "xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
    xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" \
    xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
    xmlns:t=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" \
    xmlns:number=\"urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0\" \
    xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" \
    xmlns:calcext=\"urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0\" \
    xmlns:xlink=\"http://www.w3.org/1999/xlink\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"";

/// Книга из одного файла. Префикс таблиц нарочно не обычный.
fn sample() -> Ledger {
    let text = format!(
        r##"<?xml version="1.0"?><office:document {NAMES} office:mimetype="application/vnd.oasis.opendocument.spreadsheet">
<office:styles>
<style:default-style style:family="table-cell"><style:text-properties fo:font-size="10pt"/></style:default-style>
<style:style style:name="Default" style:family="table-cell"/>
<style:style style:name="Bad" style:family="table-cell" style:parent-style-name="Default"><style:table-cell-properties fo:background-color="#ff0000"/><style:text-properties fo:font-weight="bold"/></style:style>
</office:styles>
<office:automatic-styles>
<number:number-style style:name="N1P0" style:volatile="true"><number:number number:decimal-places="2" number:min-integer-digits="1" number:grouping="true"/></number:number-style>
<number:number-style style:name="N1"><style:text-properties fo:color="#ff0000"/><number:text>-</number:text><number:number number:decimal-places="2" number:min-integer-digits="1" number:grouping="true"/><style:map style:condition="value()&gt;=0" style:apply-style-name="N1P0"/></number:number-style>
<number:date-style style:name="N2"><number:day number:style="long"/><number:text>.</number:text><number:month number:style="long"/><number:text>.</number:text><number:year number:style="long"/></number:date-style>
<style:style style:name="ce1" style:family="table-cell" style:parent-style-name="Default" style:data-style-name="N1"><style:table-cell-properties style:text-align-source="fix" fo:border="0.74pt solid #000000"/><style:paragraph-properties fo:text-align="center"/></style:style>
<style:style style:name="ce2" style:family="table-cell" style:parent-style-name="Default" style:data-style-name="N2"/>
<style:style style:name="ta2" style:family="table"><style:table-properties t:display="false"/></style:style>
<style:style style:name="T1" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>
</office:automatic-styles>
<office:body><office:spreadsheet>
<t:calculation-settings><t:iteration t:status="enable" t:steps="7" t:maximum-difference="0.5"/></t:calculation-settings>
<t:content-validations><t:content-validation t:name="val1" t:condition="of:cell-content-is-whole-number() and cell-content-is-between(1,[.$C$1])" t:base-cell-address="Data.B2"><t:error-message t:title="Нет" t:display="true" t:message-type="warning"><text:p>от 1</text:p></t:error-message></t:content-validation></t:content-validations>
<t:table t:name="Data">
<t:table-column t:number-columns-repeated="3"/>
<t:table-row><t:table-cell t:style-name="ce1" office:value-type="float" office:value="-12.5"><text:p>-12,50</text:p></t:table-cell><t:table-cell t:style-name="ce2" office:value-type="date" office:date-value="2026-12-22"><text:p>22.12.2026</text:p></t:table-cell><t:table-cell office:value-type="float" office:value="7"/></t:table-row>
<t:table-row><t:table-cell office:value-type="string"><text:p>обычный <text:span text:style-name="T1">жирный</text:span></text:p><text:p><text:a xlink:href="https://example.org">два  пробела</text:a></text:p></t:table-cell><t:table-cell t:content-validation-name="val1" t:formula="of:=SUM([.A1:.C1];[$'Скрытый лист'.A1])" office:value-type="float" office:value="46372.5"/><t:table-cell calcext:value-type="error" office:value-type="string" office:string-value="" t:formula="of:=1/0"><text:p>#DIV/0!</text:p></t:table-cell></t:table-row>
<t:table-row t:number-rows-repeated="2" t:visibility="collapse"><t:table-cell/></t:table-row>
<t:table-row><t:table-cell t:number-columns-spanned="2" t:number-rows-spanned="2" t:formula="of:={{1;2|3;4}}" t:number-matrix-columns-spanned="1" t:number-matrix-rows-spanned="1" office:value-type="float" office:value="1"><office:annotation><dc:creator>А</dc:creator><text:p>заметка</text:p></office:annotation></t:table-cell><t:covered-table-cell/></t:table-row>
<t:table-row><t:covered-table-cell t:number-columns-repeated="2"/></t:table-row>
<t:table-row t:number-rows-repeated="1048570"><t:table-cell t:number-columns-repeated="16384"/></t:table-row>
<calcext:conditional-formats><calcext:conditional-format calcext:target-range-address="Data.A1:Data.C1"><calcext:condition calcext:apply-style-name="Bad" calcext:value="&lt;=[.$C$1]" calcext:base-cell-address="Data.A1"/></calcext:conditional-format></calcext:conditional-formats>
</t:table>
<t:table t:name="Скрытый лист" t:style-name="ta2"><t:table-row><t:table-cell office:value-type="boolean" office:boolean-value="true"/></t:table-row></t:table>
<t:named-expressions><t:named-range t:name="Итог" t:base-cell-address="$Data.$A$1" t:cell-range-address="$Data.$B$2"/></t:named-expressions>
</office:spreadsheet></office:body></office:document>"##
    );
    let file = OdfFile::open(text.into_bytes(), Limits::default()).unwrap();
    let (ledger, notices) = ro_ods::read(&file).unwrap();
    assert!(notices.is_empty(), "{notices:?}");
    ledger
}

fn check(ledger: &Ledger) {
    assert_eq!(ledger.iteration, Some((7, 0.5)));
    let sheet = &ledger.sheets[0];
    let entry = |name: &str| &sheet.cells[&Cell::parse(name).unwrap()];
    let look = |name: &str| &ledger.looks[entry(name).look];
    let source = |name: &str| entry(name).formula.as_ref().map(|own| own.source.clone());

    assert_eq!(entry("A1").value, Value::Number(-12.5));
    assert_eq!(look("A1").number, "#,##0.00;[Red]-#,##0.00");
    assert_eq!(look("A1").horizontal, Align::Center);
    assert!(look("A1").edges.sides.iter().all(Option::is_some));
    assert_eq!(entry("B1").value, Value::Number(46_378.0));
    assert_eq!(look("B1").number, "dd\".\"mm\".\"yyyy");

    let text = "обычный жирный\nдва пробела";
    assert_eq!(entry("A2").value, Value::Text(Arc::from(text)));
    assert!(entry("A2").runs.iter().any(|run| {
        run.text == "жирный" && run.font.as_ref().is_some_and(|font| font.bold)
    }));
    let link = &sheet.extras.links[0];
    assert_eq!(link.range, Range::cell(Cell::new(1, 0)));
    assert_eq!(
        link.target,
        LinkTarget::Address("https://example.org".into())
    );

    assert_eq!(
        source("B2").as_deref(),
        Some("SUM(A1:C1,'Скрытый лист'!A1)")
    );
    assert_eq!(source("C2").as_deref(), Some("1/0"));
    assert!(entry("C2").value.is_error());
    let array = entry("A5").formula.as_ref().unwrap();
    assert_eq!(array.source, "{1,2;3,4}");
    assert_eq!(
        array.kind,
        FormulaKind::Array {
            rows: 1,
            columns: 1
        }
    );

    assert!(sheet.rows[&2].is_hidden && sheet.rows[&3].is_hidden);
    assert_eq!(sheet.merged, [Range::parse("A5:B6").unwrap()]);
    assert_eq!(sheet.extras.comments[0].thread.remark.text, "заметка");

    let rule = &sheet.extras.validations[0];
    assert_eq!(rule.ranges, [Range::parse("B2").unwrap()]);
    let Criterion::Limits {
        comparison,
        first,
        second,
        ..
    } = &rule.criterion
    else {
        panic!("другое правило");
    };
    assert_eq!(*comparison, Comparison::Between);
    assert_eq!((first.as_str(), second.as_deref()), ("1", Some("$C$1")));
    assert_eq!(rule.alert.text, "от 1");

    let rule = &sheet.extras.rules[0];
    assert!(matches!(
        &rule.condition,
        Condition::Compare { comparison: Comparison::LessOrEqual, first, .. } if first == "$C$1"
    ));
    assert_eq!(
        (rule.format.bold, rule.format.fill),
        (Some(true), Some([255, 0, 0]))
    );

    assert_eq!(ledger.sheets[1].visibility, SheetVisibility::Hidden);
    assert_eq!(ledger.names[0].formula.source, "Data!$B$2");
}

#[test]
fn a_workbook_is_read_and_written() {
    let ledger = sample();
    check(&ledger);
    let limits = Limits::default();
    let (bytes, notices) = ro_ods::write(&ledger, &limits).unwrap();
    assert!(notices.is_empty(), "{notices:?}");
    let file = OdfFile::open(bytes, limits).unwrap();
    let (again, notices) = ro_ods::read(&file).unwrap();
    assert!(notices.is_empty(), "{notices:?}");
    check(&again);
}

/// Та же книга проходит через XLSX, которым её открывает программа.
#[test]
fn a_workbook_survives_xlsx() {
    let ledger = sample();
    let limits = Limits::default();
    let environment = ro_calc::Environment::default();
    let (file, workbook) = ro_ledger::open(&ledger, &limits, environment.clone()).unwrap();
    let bytes = file.write(&workbook).unwrap();
    let again = ro_ledger::read(bytes, &limits, environment).unwrap();
    assert!(ledger.has_same_content(&again));
    check(&again);
}
