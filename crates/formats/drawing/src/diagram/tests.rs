use ro_codecs::Limits;
use ro_figures::{Diagram, DiagramKind, FigureChange};
use ro_opc::Package;

use super::{Store, change, create};
use crate::Styles;

const W01: &[u8] = include_bytes!("../../../../../fixtures/synthetic/W01.docx");
const PART: &str = "word/document.xml";
const SIZE: (i64, i64) = (5_000_000, 3_000_000);

fn text(value: &str) -> FigureChange {
    FigureChange {
        text: Some(value.to_owned()),
        ..FigureChange::default()
    }
}

fn read(package: &Package, ids: &super::Ids, size: (i64, i64)) -> Diagram {
    let links = package.relationships(PART).unwrap();
    let store = Store::new(package, &links);
    store.read(ids, &Styles::default(), Some(size)).unwrap()
}

#[test]
fn own_diagram_is_written_and_read_back() {
    for kind in DiagramKind::ALL {
        let mut package = Package::open(W01.to_vec(), Limits::default()).unwrap();
        let own = Diagram::new(kind);
        let own = own.changed(&text("План\n\tСрок↵март\nГотово")).unwrap();
        let ids = create(&mut package, (PART, "word"), &own, SIZE);
        let ids = ids.unwrap().unwrap();
        assert_eq!(read(&package, &ids, SIZE), own);
        // При другой рамке показывается сам рисунок из файла.
        assert!(read(&package, &ids, (4_000_000, SIZE.1)).kind().is_none());
    }
}

#[test]
fn a_drawn_diagram_changes_text_in_both_parts() {
    let mut package = Package::open(W01.to_vec(), Limits::default()).unwrap();
    let own = Diagram::new(DiagramKind::Process);
    let own = own.changed(&text("План\nГотово")).unwrap();
    let ids = create(&mut package, (PART, "word"), &own, SIZE);
    let ids = ids.unwrap().unwrap();
    // Связи узла с фигурой, которые Office записывает рядом с данными.
    let links = package.relationships(PART).unwrap();
    let data = links.iter().find(|own| own.id == ids.0[0]).unwrap();
    let source = String::from_utf8(package.part(&data.target).unwrap().to_vec()).unwrap();
    let shown = "<dgm:cxn modelId=\"{99}\" type=\"presOf\" srcId=\"{00000002-0000-4000-8000-000000000000}\" \
                 destId=\"{00000006-0000-4000-8000-000000000001}\" srcOrd=\"0\" destOrd=\"0\"/></dgm:cxnLst>";
    let source = source.replace("</dgm:cxnLst>", shown);
    package.replace(&data.target, source.into_bytes()).unwrap();
    let size = (4_000_000, 2_000_000);
    let known = read(&package, &ids, size);
    assert!(known.kind().is_none() && known.nodes[1].is_locked);
    assert!(known.changed(&text("План\nНет")).is_err());
    let next = known.changed(&text("Новый план\nГотово")).unwrap();
    let ids = change(&mut package, (PART, "word"), &ids, &next, [Some(size); 2]);
    let again = read(&package, &ids.unwrap().unwrap(), size);
    assert_eq!(again.outline(), "Новый план\nГотово");
    let parts = again.parts((1.0, 1.0));
    assert!(parts.iter().any(|part| part.figure.text() == "Новый план"));
}
