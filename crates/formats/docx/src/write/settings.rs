//! Настройки документа, которые меняет редактор.

use ro_codecs::Patch;
use ro_opc::{Package, ns};
use ro_writer::Document;

use crate::DocxError;
use crate::protection::{self, NAME as PROTECTION};
use crate::read::toggle;

const EVEN: &str = "evenAndOddHeaders";
const TRACK: &str = "trackRevisions";
const TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml";
/// Признаки документа и элементы, которые по схеме стоят позже первого из них.
const ORDER: &[&str] = &[
    TRACK,
    "doNotTrackMoves",
    "doNotTrackFormatting",
    PROTECTION,
    "autoFormatOverride",
    "styleLockTheme",
    "styleLockQFSet",
    "defaultTabStop",
    "autoHyphenation",
    "consecutiveHyphenLimit",
    "hyphenationZone",
    "doNotHyphenateCaps",
    "showEnvelope",
    "summaryLength",
    "clickAndTypeStyle",
    "defaultTableStyle",
    EVEN,
    "bookFoldRevPrinting",
    "bookFoldPrinting",
    "bookFoldPrintingSheets",
    "drawingGridHorizontalSpacing",
    "drawingGridVerticalSpacing",
    "displayHorizontalDrawingGridEvery",
    "displayVerticalDrawingGridEvery",
    "doNotUseMarginsForDrawingGridOrigin",
    "drawingGridHorizontalOrigin",
    "drawingGridVerticalOrigin",
    "doNotShadeFormData",
    "noPunctuationKerning",
    "characterSpacingControl",
    "printTwoOnOne",
    "strictFirstAndLastChars",
    "noLineBreaksAfter",
    "noLineBreaksBefore",
    "savePreviewPicture",
    "doNotValidateAgainstSchema",
    "saveInvalidXml",
    "ignoreMixedContent",
    "alwaysShowPlaceholderText",
    "doNotDemarcateInvalidXml",
    "saveXmlDataOnly",
    "useXSLTWhenSaving",
    "saveThroughXslt",
    "showXMLTags",
    "alwaysMergeEmptyNamespace",
    "updateFields",
    "hdrShapeDefaults",
    "footnotePr",
    "endnotePr",
    "compat",
    "docVars",
    "rsids",
    "mathPr",
    "attachedSchema",
    "themeFontLang",
    "clrSchemeMapping",
    "doNotIncludeSubdocsInStats",
    "doNotAutoCompressPictures",
    "forceUpgrade",
    "captions",
    "readModeInkLockDown",
    "smartTagType",
    "schemaLibrary",
    "shapeDefaults",
    "doNotEmbedSmartTags",
    "decimalSymbol",
    "listSeparator",
    "docId",
];

pub(crate) fn prepare(
    package: &mut Package,
    main: &str,
    document: &Document,
) -> Result<(), DocxError> {
    for (name, value) in [(TRACK, document.tracks_changes), (EVEN, document.has_even)] {
        set_toggle(package, main, name, value)?;
    }
    set_protection(package, main, document)
}

fn known_part(package: &Package, main: &str) -> Result<Option<String>, DocxError> {
    let known = package.related(main, "settings")?;
    Ok(known.filter(|name| package.contains(name)))
}

fn set_protection(package: &mut Package, main: &str, document: &Document) -> Result<(), DocxError> {
    let part = match known_part(package, main)? {
        Some(part) => part,
        None if document.protection.is_none() => return Ok(()),
        None => create(package, main)?,
    };
    let tree = package.xml(&part)?;
    if protection::read(&tree) == document.protection {
        return Ok(());
    }
    let prefix = tree.prefix(tree.root()).to_owned();
    let new = document.protection.as_ref();
    let new = new.map(|protection| protection::element(protection, &prefix));
    put(package, &part, PROTECTION, new)
}

fn set_toggle(package: &mut Package, main: &str, name: &str, value: bool) -> Result<(), DocxError> {
    let part = match known_part(package, main)? {
        Some(part) => part,
        None if !value => return Ok(()),
        None => create(package, main)?,
    };
    let tree = package.xml(&part)?;
    let root = tree.root();
    if toggle(&tree, root, name).unwrap_or(false) == value {
        return Ok(());
    }
    let new = value.then(|| format!("<{}{name}/>", tree.prefix(root)));
    put(package, &part, name, new)
}

/// Заменяет элемент настроек или ставит новый на место по схеме.
fn put(
    package: &mut Package,
    part: &str,
    name: &str,
    new: Option<String>,
) -> Result<(), DocxError> {
    let tree = package.xml(part)?;
    let root = tree.root();
    let mut patch = Patch::new();
    for node in tree.children_named(root, ns::WORD, name) {
        patch.replace(tree.span(node), String::new());
    }
    if let Some(xml) = new {
        let own = ORDER.iter().position(|known| *known == name);
        let later = tree.elements(root).find(|node| {
            let place = ORDER
                .iter()
                .position(|known| *known == tree.local_name(*node));
            place > own
        });
        match (later, tree.inner(root)) {
            (Some(node), _) => {
                let at = tree.span(node).start;
                patch.replace(at..at, xml);
            }
            (None, Some(inner)) => patch.replace(inner.end..inner.end, xml),
            (None, None) => {
                let tag = &tree.source()[tree.open_tag(root)];
                let open = tag.trim_end_matches('>').trim_end_matches('/');
                let name = tree.qualified_name(root);
                patch.replace(tree.span(root), format!("{open}>{xml}</{name}>"));
            }
        }
    }
    package.patch(part, patch)?;
    Ok(())
}

fn create(package: &mut Package, main: &str) -> Result<String, DocxError> {
    let mut number = 0;
    let part = loop {
        let part = match number {
            0 => "word/settings.xml".to_owned(),
            _ => format!("word/settings{number}.xml"),
        };
        if !package.contains(&part) {
            break part;
        }
        number += 1;
    };
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:settings xmlns:w=\"{}\"></w:settings>",
        ns::WORD
    );
    package.add_part(&part, TYPE, xml.into_bytes())?;
    package.add_relationship(main, &format!("{}/settings", ns::REL), &part)?;
    Ok(part)
}
