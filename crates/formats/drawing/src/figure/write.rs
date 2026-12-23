//! Запись вида фигуры: всё, что лежит в `spPr`.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_figures::Figure;
use ro_opc::ns;
use ro_shapes::Solid;

use crate::children::{Children, FILLS, PROPERTIES};
use crate::effects::{effects_xml, kept_effects};
use crate::look::{change_line, fill_xml, geometry_xml, line_xml};
use crate::solid::{scene_xml, solid_xml};

fn turn_xml(figure: &Figure) -> String {
    let mut output = String::new();
    if figure.rotation != 0 {
        output.push_str(&format!(" rot=\"{}\"", figure.rotation));
    }
    if figure.flips.0 {
        output.push_str(" flipH=\"1\"");
    }
    if figure.flips.1 {
        output.push_str(" flipV=\"1\"");
    }
    output
}

/// Содержимое `spPr` новой фигуры. `size` — рамка до поворота в EMU.
pub fn look_xml(figure: &Figure, size: (i64, i64), p: &str) -> String {
    look_at_xml(figure, (0, 0), size, p)
}

/// То же для фигуры, которая стоит в группе: со своим местом в EMU.
pub fn look_at_xml(
    figure: &Figure,
    (x, y): (i64, i64),
    (width, height): (i64, i64),
    p: &str,
) -> String {
    let look = &figure.look;
    let turn = turn_xml(figure);
    let geometry = geometry_xml(&figure.geometry, p);
    let fill = fill_xml(&look.fill, p, &mut |_| None);
    let line = line_xml(&look.line, p, "ln");
    let effects = match look.effects.is_empty() {
        true => String::new(),
        false => effects_xml(&look.effects, &[], p),
    };
    let solid = look.solid.as_ref().map_or(String::new(), |solid| {
        scene_xml(solid, None, p) + &solid_xml(solid, None, p)
    });
    format!(
        "<{p}xfrm{turn}><{p}off x=\"{x}\" y=\"{y}\"/><{p}ext cx=\"{width}\" cy=\"{height}\"/></{p}xfrm>\
         {geometry}{fill}{line}{effects}{solid}"
    )
}

/// Переносит различия вида в прежний `spPr`. `has_style` — фигура ссылается на
/// стиль темы.
pub fn change_look(
    tree: &XmlTree,
    owner: NodeId,
    (old, new): (&Figure, &Figure),
    has_style: bool,
    patch: &mut Patch,
) {
    let p = tree.prefix_for(owner, ns::DRAWING);
    let p = &p.unwrap_or_else(|| "a:".to_owned());
    let child = |name: &str| tree.child(owner, ns::DRAWING, name);
    let mut children = Children::new(tree, owner, PROPERTIES);
    if let Some(place) = child("xfrm") {
        if old.rotation != new.rotation {
            let turn = (new.rotation != 0).then(|| new.rotation.to_string());
            patch.set_attribute(tree, place, "rot", turn.as_deref());
        }
        let pairs = [
            ("flipH", old.flips.0, new.flips.0),
            ("flipV", old.flips.1, new.flips.1),
        ];
        for (name, old, new) in pairs {
            if old != new {
                patch.set_attribute(tree, place, name, new.then_some("1"));
            }
        }
    }
    if old.geometry != new.geometry {
        children.set(&["custGeom", "prstGeom"], geometry_xml(&new.geometry, p));
    }
    let (old, new) = (&old.look, &new.look);
    if old.fill != new.fill {
        children.set(FILLS, fill_xml(&new.fill, p, &mut |_| None));
    }
    if old.line != new.line {
        match child("ln") {
            Some(line) => change_line(tree, line, &old.line, &new.line, p, patch),
            None => children.set(&["ln"], line_xml(&new.line, p, "ln")),
        }
    }
    if old.effects != new.effects {
        let kept = child("effectLst")
            .map(|list| kept_effects(tree, list, &old.effects, &new.effects))
            .unwrap_or_default();
        let xml = effects_xml(&new.effects, &kept, p);
        children.set(&["effectLst", "effectDag"], xml);
    }
    if old.solid != new.solid {
        // Без записи фигура взяла бы объём из стиля темы.
        let flat = has_style.then(Solid::default);
        let wanted = new.solid.as_ref().or(flat.as_ref());
        let scene = child("scene3d").zip(old.solid.as_ref());
        let scene = scene.map(|(scene, known)| (tree, scene, known));
        let xml = wanted.map(|wanted| scene_xml(wanted, scene, p));
        children.set(&["scene3d"], xml.unwrap_or_default());
        let body = child("sp3d").map(|body| (tree, body));
        let xml = wanted.map(|wanted| solid_xml(wanted, body, p));
        children.set(&["sp3d"], xml.unwrap_or_default());
    }
    children.write(patch);
}
