//! Запись схемы. Правленая схема получает свои части: прежние мог показывать и
//! другой объект.

use std::fmt::Write as _;

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_figures::{BREAK, Body, Diagram, DiagramKind, DiagramLook, EMU, Node, TURN};
use ro_opc::{OpcError, Package, ns};
use ro_shapes::{Color, ColorChange, Slot};

use super::data::{Data, drawing_link, words};
use super::read::shapes;
use super::{DIAGRAM, Ids, OWN, PICTURE};
use crate::figure::{body, change_text, look_xml, piece, text_xml};
use crate::look::{Context, color_xml, number};

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const TYPES: &str = "application/vnd.openxmlformats-officedocument.drawingml.diagram";
const DRAWING_TYPE: &str = "application/vnd.ms-office.drawingml.diagramDrawing+xml";
const DRAWING_LINK: &str = "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing";

fn layout(kind: DiagramKind) -> &'static str {
    match kind {
        DiagramKind::List => include_str!("layouts/list.xml"),
        DiagramKind::Process => include_str!("layouts/process.xml"),
        DiagramKind::Cycle => include_str!("layouts/cycle.xml"),
        DiagramKind::Hierarchy => include_str!("layouts/hierarchy.xml"),
    }
}

/// Номер внутри схемы: одинаковые схемы записываются одинаково.
fn id(group: u32, index: usize) -> String {
    format!("{{{group:08X}-0000-4000-8000-{index:012X}}}")
}

const DOCUMENT: u32 = 1;
const NODE: u32 = 2;
const DOWN: u32 = 3;
const NEXT: u32 = 4;
const LINK: u32 = 5;
const SHAPE: u32 = 6;

fn point(id: &str, kind: &str, text: &str) -> String {
    let mut words = String::new();
    for (index, line) in text.split(BREAK).enumerate() {
        if index > 0 {
            words.push_str("<a:br/>");
        }
        if !line.is_empty() {
            let _ = write!(words, "<a:r><a:rPr/><a:t>{}</a:t></a:r>", escape_text(line));
        }
    }
    format!(
        "<dgm:pt modelId=\"{id}\"{kind}<dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p>{words}</a:p></dgm:t></dgm:pt>"
    )
}

/// Ближайший предыдущий узел уровнем выше и место среди его детей.
fn family(nodes: &[Node]) -> Vec<(Option<usize>, usize)> {
    let mut path: Vec<usize> = Vec::new();
    let mut counts = vec![0; nodes.len() + 1];
    let own = nodes.iter().enumerate().map(|(index, node)| {
        path.truncate(node.level);
        let parent = path.last().copied();
        path.push(index);
        let count = &mut counts[parent.map_or(0, |parent| parent + 1)];
        *count += 1;
        (parent, *count - 1)
    });
    own.collect()
}

fn data_xml(nodes: &[Node], kind: DiagramKind, picture: &str) -> String {
    let name = kind.name();
    let mut points = point(
        &id(DOCUMENT, 0),
        &format!(
            " type=\"doc\"><dgm:prSet loTypeId=\"{OWN}{name}\" loCatId=\"{name}\" qsTypeId=\"{OWN}style\" \
             qsCatId=\"simple\" csTypeId=\"{OWN}colors\" csCatId=\"accent1\" phldr=\"0\"/>"
        ),
        "",
    );
    let mut links = String::new();
    for (index, (node, (parent, order))) in nodes.iter().zip(family(nodes)).enumerate() {
        let (own, link) = (id(NODE, index), id(LINK, index));
        let (down, next) = (id(DOWN, index), id(NEXT, index));
        points.push_str(&point(&own, "><dgm:prSet/>", &node.text));
        for (id, kind) in [(&down, "parTrans"), (&next, "sibTrans")] {
            let kind = format!(" type=\"{kind}\" cxnId=\"{link}\"><dgm:prSet/>");
            points.push_str(&point(id, &kind, ""));
        }
        let parent = parent.map_or_else(|| id(DOCUMENT, 0), |parent| id(NODE, parent));
        let _ = write!(
            links,
            "<dgm:cxn modelId=\"{link}\" srcId=\"{parent}\" destId=\"{own}\" srcOrd=\"{order}\" destOrd=\"0\" \
             parTransId=\"{down}\" sibTransId=\"{next}\"/>"
        );
    }
    let picture = escape_attribute(picture);
    format!(
        "{HEAD}<dgm:dataModel xmlns:dgm=\"{DIAGRAM}\" xmlns:a=\"{}\"><dgm:ptLst>{points}</dgm:ptLst>\
         <dgm:cxnLst>{links}</dgm:cxnLst><dgm:bg/><dgm:whole/><dgm:extLst><a:ext uri=\"{PICTURE}\">\
         <dsp:dataModelExt xmlns:dsp=\"{PICTURE}\" relId=\"{picture}\" minVer=\"{DIAGRAM}\"/></a:ext></dgm:extLst>\
         </dgm:dataModel>",
        ns::DRAWING
    )
}

/// Готовый рисунок схемы, которую раскладывает приложение.
pub(super) fn drawing_xml(own: &Diagram, size: (i64, i64)) -> String {
    let (width, height) = (size.0 as f64, size.1 as f64);
    let parts = own.parts((width / EMU, height / EMU));
    let mut shapes = String::new();
    for (index, part) in parts.iter().enumerate() {
        let side = |share: f64, whole: f64| (share * whole).round() as i64;
        let place = (side(part.frame.x, width), side(part.frame.y, height));
        let size = (
            side(part.frame.width, width),
            side(part.frame.height, height),
        );
        let look = look_xml(&part.figure, size, "a:").replacen(
            "<a:off x=\"0\" y=\"0\"/>",
            &format!("<a:off x=\"{}\" y=\"{}\"/>", place.0, place.1),
            1,
        );
        let text = part.figure.body.as_ref().map_or_else(String::new, |body| {
            format!(
                "<dsp:txBody>{}</dsp:txBody><dsp:txXfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></dsp:txXfrm>",
                text_xml(body, "a:"),
                place.0,
                place.1,
                size.0,
                size.1
            )
        });
        let _ = write!(
            shapes,
            "<dsp:sp modelId=\"{}\"><dsp:nvSpPr><dsp:cNvPr id=\"0\" name=\"\"/><dsp:cNvSpPr/></dsp:nvSpPr>\
             <dsp:spPr>{look}</dsp:spPr>{text}</dsp:sp>",
            id(SHAPE, index)
        );
    }
    format!(
        "{HEAD}<dsp:drawing xmlns:dgm=\"{DIAGRAM}\" xmlns:dsp=\"{PICTURE}\" xmlns:a=\"{}\"><dsp:spTree>\
         <dsp:nvGrpSpPr><dsp:cNvPr id=\"0\" name=\"\"/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/>{shapes}\
         </dsp:spTree></dsp:drawing>",
        ns::DRAWING
    )
}

fn colors_xml(color: &Color) -> String {
    let light = color_xml(&Color::theme(Slot::Light1), "a:");
    let own = color_xml(color, "a:");
    let pale = color_xml(&color.clone().with(ColorChange::Tint, 60_000), "a:");
    let label = |name: &str, fill: &str, line: &str| {
        format!(
            "<dgm:styleLbl name=\"{name}\"><dgm:fillClrLst meth=\"repeat\">{fill}</dgm:fillClrLst>\
             <dgm:linClrLst meth=\"repeat\">{line}</dgm:linClrLst><dgm:effectClrLst/><dgm:txLinClrLst/>\
             <dgm:txFillClrLst meth=\"repeat\">{light}</dgm:txFillClrLst><dgm:txEffectClrLst/></dgm:styleLbl>"
        )
    };
    format!(
        "{HEAD}<dgm:colorsDef xmlns:dgm=\"{DIAGRAM}\" xmlns:a=\"{}\" uniqueId=\"{OWN}colors\"><dgm:title val=\"\"/>\
         <dgm:desc val=\"\"/><dgm:catLst><dgm:cat type=\"accent1\" pri=\"11200\"/></dgm:catLst>{}{}{}</dgm:colorsDef>",
        ns::DRAWING,
        label("node1", &own, &light),
        label("sibTrans2D1", &pale, &pale),
        label("parChTrans1D1", &own, &own)
    )
}

fn style_xml() -> String {
    let scene = "<dgm:scene3d><a:camera prst=\"orthographicFront\"/><a:lightRig rig=\"threePt\" dir=\"t\"/></dgm:scene3d>";
    let label = |name: &str, line: u8, fill: u8, font: &str| {
        let black = "<a:scrgbClr r=\"0\" g=\"0\" b=\"0\"/>";
        format!(
            "<dgm:styleLbl name=\"{name}\">{scene}<dgm:sp3d/><dgm:txPr/><dgm:style><a:lnRef idx=\"{line}\">{black}</a:lnRef>\
             <a:fillRef idx=\"{fill}\">{black}</a:fillRef><a:effectRef idx=\"0\">{black}</a:effectRef>\
             <a:fontRef idx=\"minor\"><a:schemeClr val=\"{font}\"/></a:fontRef></dgm:style></dgm:styleLbl>"
        )
    };
    format!(
        "{HEAD}<dgm:styleDef xmlns:dgm=\"{DIAGRAM}\" xmlns:a=\"{}\" uniqueId=\"{OWN}style\"><dgm:title val=\"\"/>\
         <dgm:desc val=\"\"/><dgm:catLst><dgm:cat type=\"simple\" pri=\"10100\"/></dgm:catLst>{scene}{}{}{}</dgm:styleDef>",
        ns::DRAWING,
        label("node1", 2, 1, "lt1"),
        label("sibTrans2D1", 0, 1, "lt1"),
        label("parChTrans1D1", 2, 0, "tx1")
    )
}

/// Часть файла вместе с её отношением.
fn add(
    package: &mut Package,
    (owner, folder): (&str, &str),
    name: &str,
    bytes: Vec<u8>,
) -> Result<String, OpcError> {
    let part = package.free_name(&format!("{folder}/diagrams/{name}"), "xml");
    let (kind, link) = match name {
        "drawing" => (DRAWING_TYPE.to_owned(), DRAWING_LINK.to_owned()),
        "quickStyle" => (
            format!("{TYPES}Style+xml"),
            format!("{}/diagramQuickStyle", ns::REL),
        ),
        _ => {
            let title = name[..1].to_uppercase() + &name[1..];
            (
                format!("{TYPES}{title}+xml"),
                format!("{}/diagram{title}", ns::REL),
            )
        }
    };
    package.add_part(&part, &kind, bytes)?;
    package.add_relationship(owner, &link, &part)
}

/// Записывает новую схему. `place` — часть, в которой стоит объект, и папка
/// документа в пакете. `None` — схему из Office заново не разложить.
pub fn create(
    package: &mut Package,
    place: (&str, &str),
    own: &Diagram,
    size: (i64, i64),
) -> Result<Option<Ids>, OpcError> {
    let DiagramLook::Own { kind, color } = &own.look else {
        return Ok(None);
    };
    let picture = add(
        package,
        place,
        "drawing",
        drawing_xml(own, size).into_bytes(),
    )?;
    let data = data_xml(&own.nodes, *kind, &picture);
    let mut part = |name, text: String| add(package, place, name, text.into_bytes());
    Ok(Some(Ids([
        part("data", data)?,
        part("layout", layout(*kind).to_owned())?,
        part("quickStyle", style_xml())?,
        part("colors", colors_xml(color))?,
    ])))
}

/// Рамка объекта в EMU до правки и после неё. `None` — она растянута по
/// ячейкам листа.
pub type Sizes = [Option<(i64, i64)>; 2];

/// Отношения, которые после удаления или замены схемы больше не нужны.
pub fn outdated(
    package: &Package,
    owner: &str,
    ids: &Ids,
    next: Option<&Ids>,
) -> Result<Vec<String>, OpcError> {
    let links = package.relationships(owner)?;
    let data = links.iter().find(|own| own.id == ids.0[0]);
    let data = data.filter(|own| !own.is_external() && package.contains(&own.target));
    let picture = match data {
        Some(own) => drawing_link(&package.xml(&own.target)?).map(|(_, id)| id),
        None => None,
    };
    let is_kept = |id: &String| next.is_some_and(|next| next.0.contains(id));
    let is_known = |id: &String| links.iter().any(|own| own.id == *id);
    let all = ids.0.iter().cloned().chain(picture);
    Ok(all.filter(|id| !is_kept(id) && is_known(id)).collect())
}

/// Записывает правку прежней схемы. `None` — записать её нельзя.
pub fn change(
    package: &mut Package,
    place: (&str, &str),
    ids: &Ids,
    new: &Diagram,
    [before, after]: Sizes,
) -> Result<Option<Ids>, OpcError> {
    if new.kind().is_some() {
        let size = after.or(before);
        return size.map_or(Ok(None), |size| create(package, place, new, size));
    }
    let links = package.relationships(place.0)?;
    let target = |id: &str| {
        let mut all = links.iter();
        let own = all.find(|own| own.id == id && !own.is_external())?;
        Some(own.target.clone())
    };
    let Some(part) = target(&ids.0[0]) else {
        return Ok(None);
    };
    let data = package.xml(&part)?;
    let Some((extension, picture)) = drawing_link(&data) else {
        return Ok(None);
    };
    let (Some(graph), Some(source)) = (Data::read(&data), target(&picture)) else {
        return Ok(None);
    };
    let drawing = package.xml(&source)?;
    let (mut words, mut shapes) = (Patch::new(), Patch::new());
    if change_nodes(
        (&data, &graph),
        &drawing,
        &new.nodes,
        (&mut words, &mut shapes),
    )
    .is_none()
    {
        return Ok(None);
    }
    if let Some(after) = after {
        let before = before.map(|(width, height)| (width as f64, height as f64));
        let before = before.unwrap_or_else(|| extent(&drawing));
        let scale = |new: i64, old: f64| if old > 0.0 { new as f64 / old } else { 1.0 };
        let scale = (scale(after.0, before.0), scale(after.1, before.1));
        if scale != (1.0, 1.0) {
            stretch(&drawing, scale, &mut shapes);
        }
    }
    let failed = |part: &str, error| OpcError::Patch {
        part: part.into(),
        error,
    };
    let text = shapes.apply(drawing.source());
    let text = text.map_err(|error| failed(&source, error))?;
    let picture = add(package, place, "drawing", text.into_bytes())?;
    // Рисунок показывает изображения по своим отношениям.
    let copy = package.relationships(place.0)?;
    let copy = copy.iter().find(|own| own.id == picture);
    if let Some(copy) = copy {
        for own in package.relationships(&source)? {
            let (id, kind) = (&own.id, &own.kind);
            package.restore_relationship(&copy.target, id, kind, &own.target, own.is_external())?;
        }
    }
    words.set_attribute(&data, extension, "relId", Some(&picture));
    let text = words.apply(data.source());
    let text = text.map_err(|error| failed(&part, error))?;
    let first = add(package, place, "data", text.into_bytes())?;
    let mut next = ids.clone();
    next.0[0] = first;
    Ok(Some(next))
}

/// Меняет текст узлов в данных и на рисунке.
fn change_nodes(
    (data, graph): (&XmlTree, &Data),
    drawing: &XmlTree,
    nodes: &[Node],
    (words_patch, shapes_patch): (&mut Patch, &mut Patch),
) -> Option<()> {
    if graph.points.len() != nodes.len() {
        return None;
    }
    let none = |_: &str| None;
    let read = |tree: &XmlTree, node: NodeId| body(&Context::new(tree, &none), node, 1800, None);
    // Правки одной фигуры собираются вместе: в ней стоят и подпункты узла.
    let mut texts: Vec<(NodeId, Body, Body)> = Vec::new();
    let shapes = shapes(drawing);
    for (point, node) in graph.points.iter().zip(nodes) {
        let own = words(data, point.node)?;
        let old = read(data, own);
        let known = old.paragraphs.first()?;
        let before = known.text();
        if before == node.text {
            continue;
        }
        if node.is_locked || node.id != point.id {
            return None;
        }
        let mut new = old.clone();
        new.paragraphs[0] = known.with_text(&node.text);
        change_text(data, own, (&old, &new), words_patch);
        for (part, paragraph) in &node.spots {
            // Номер части модели переводится в фигуру файла так же, как при
            // чтении.
            let text = *text_nodes(drawing, &shapes).get(part)?;
            let index = texts.iter().position(|own| own.0 == text);
            let index = index.unwrap_or_else(|| {
                let own = read(drawing, text);
                texts.push((text, own.clone(), own));
                texts.len() - 1
            });
            let place = texts[index].2.paragraphs.get_mut(*paragraph)?;
            *place = place.with_text(&node.text);
        }
    }
    for (node, old, new) in &texts {
        change_text(drawing, *node, (old, new), shapes_patch);
    }
    Some(())
}

/// Текст фигуры по номеру части модели.
fn text_nodes(tree: &XmlTree, shapes: &[NodeId]) -> std::collections::HashMap<usize, NodeId> {
    let mut output = std::collections::HashMap::new();
    let mut next = 0;
    for node in shapes {
        if piece(tree, *node, "spPr").is_none() {
            continue;
        }
        let text = piece(tree, *node, "txBody");
        next += 1;
        if text.is_some() && is_apart(tree, *node) {
            next += 1;
        }
        if let Some(text) = text {
            output.insert(next - 1, text);
        }
    }
    output
}

/// Стоит ли текст фигуры на своём месте, отдельно от контура.
pub(super) fn is_apart(tree: &XmlTree, node: NodeId) -> bool {
    let place = |owner: Option<NodeId>| {
        let owner = owner?;
        let at = tree.child(owner, ns::DRAWING, "off")?;
        let size = tree.child(owner, ns::DRAWING, "ext")?;
        let read = |node, name| number::<i64>(tree, node, name).unwrap_or(0);
        Some([
            read(at, "x"),
            read(at, "y"),
            read(size, "cx"),
            read(size, "cy"),
            number::<i64>(tree, owner, "rot")
                .unwrap_or(0)
                .rem_euclid(TURN),
        ])
    };
    let own = piece(tree, node, "spPr").and_then(|own| tree.child(own, ns::DRAWING, "xfrm"));
    let text = place(piece(tree, node, "txXfrm"));
    text.is_some() && text != place(own)
}

/// Область, которую занимает рисунок, от угла рамки.
fn extent(tree: &XmlTree) -> (f64, f64) {
    let mut output = (0.0, 0.0);
    for node in shapes(tree) {
        let own = piece(tree, node, "spPr").and_then(|own| tree.child(own, ns::DRAWING, "xfrm"));
        for owner in own.into_iter().chain(piece(tree, node, "txXfrm")) {
            let side = |name, side| {
                let part = tree.child(owner, ns::DRAWING, name)?;
                number::<f64>(tree, part, side)
            };
            let far = |at, size| side("off", at).unwrap_or(0.0) + side("ext", size).unwrap_or(0.0);
            output.0 = f64::max(output.0, far("x", "cx"));
            output.1 = f64::max(output.1, far("y", "cy"));
        }
    }
    output
}

/// Растягивает рисунок вместе с рамкой объекта.
fn stretch(tree: &XmlTree, (across, down): (f64, f64), patch: &mut Patch) {
    for node in shapes(tree) {
        let own = piece(tree, node, "spPr").and_then(|own| tree.child(own, ns::DRAWING, "xfrm"));
        for owner in own.into_iter().chain(piece(tree, node, "txXfrm")) {
            for (name, sides) in [("off", ["x", "y"]), ("ext", ["cx", "cy"])] {
                let Some(part) = tree.child(owner, ns::DRAWING, name) else {
                    continue;
                };
                for (side, scale) in sides.into_iter().zip([across, down]) {
                    if let Some(value) = number::<f64>(tree, part, side) {
                        let value = ((value * scale).round() as i64).to_string();
                        patch.set_attribute(tree, part, side, Some(&value));
                    }
                }
            }
        }
    }
}
