//! Объём фигуры из `scene3d` и `sp3d` и его запись.

use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::ns;
use ro_shapes::{Bevel, Camera, Light, Solid};

use crate::look::{Context, color_xml, number};

/// Размер скоса, если файл его не назвал.
const USUAL_BEVEL: i64 = 76_200;

impl Context<'_> {
    /// Объём фигуры. Внешнее `None` — он не задан, внутреннее — фигура плоская.
    pub fn solid(&self, parent: NodeId) -> Option<Option<Solid>> {
        let scene = self.child(parent, "scene3d");
        let shape = self.child(parent, "sp3d");
        if scene.is_none() && shape.is_none() {
            return None;
        }
        let tree = self.tree;
        let text =
            |node: NodeId, name: &str| tree.attribute(node, name).map(|own| own.into_owned());
        let mut solid = Solid::default();
        if let Some(camera) = scene.and_then(|scene| self.child(scene, "camera")) {
            let turn = |node: NodeId| {
                let angle = |name| number(tree, node, name).unwrap_or(0);
                [angle("lat"), angle("lon"), angle("rev")]
            };
            solid.camera = Camera {
                preset: text(camera, "prst").unwrap_or_else(|| Camera::FRONT.to_owned()),
                rotation: self.child(camera, "rot").map(turn),
                field: number(tree, camera, "fov"),
            };
        }
        if let Some(light) = scene.and_then(|scene| self.child(scene, "lightRig")) {
            let usual = Light::default();
            solid.light = Light {
                rig: text(light, "rig").unwrap_or(usual.rig),
                side: text(light, "dir").unwrap_or(usual.side),
            };
        }
        if let Some(shape) = shape {
            let bevel = |name: &str| {
                let node = self.child(shape, name)?;
                Some(Bevel {
                    preset: text(node, "prst").unwrap_or_else(|| "circle".to_owned()),
                    width: number(tree, node, "w").unwrap_or(USUAL_BEVEL),
                    height: number(tree, node, "h").unwrap_or(USUAL_BEVEL),
                })
            };
            let color = |name| self.color_in(self.child(shape, name)?);
            solid.top = bevel("bevelT");
            solid.bottom = bevel("bevelB");
            solid.depth = number(tree, shape, "extrusionH").unwrap_or(0);
            solid.depth_color = color("extrusionClr");
            solid.contour = number(tree, shape, "contourW").unwrap_or(0);
            solid.contour_color = color("contourClr");
            solid.material = text(shape, "prstMaterial");
            solid.lift = number(tree, shape, "z").unwrap_or(0);
        }
        Some((!solid.is_flat()).then_some(solid))
    }
}

/// Сцена: камера и свет. Из прежней остаётся всё, что не изменилось.
pub fn scene_xml(solid: &Solid, known: Option<(&XmlTree, NodeId, &Solid)>, p: &str) -> String {
    let raw = |name: &str, is_same: fn(&Solid, &Solid) -> bool| {
        let (tree, scene, old) = known?;
        let node = tree.child(scene, ns::DRAWING, name)?;
        is_same(old, solid).then(|| tree.raw(node).to_owned())
    };
    let camera = raw("camera", |old, new| old.camera == new.camera);
    let light = raw("lightRig", |old, new| old.light == new.light);
    let camera = camera.unwrap_or_else(|| camera_xml(&solid.camera, p));
    let light = light.unwrap_or_else(|| {
        let (rig, side) = (&solid.light.rig, &solid.light.side);
        let (rig, side) = (escape_attribute(rig), escape_attribute(side));
        format!("<{p}lightRig rig=\"{rig}\" dir=\"{side}\"/>")
    });
    let rest = known.map(|(tree, scene, _)| others(tree, scene, &["camera", "lightRig"]));
    let rest = rest.unwrap_or_default();
    format!("<{p}scene3d>{camera}{light}{rest}</{p}scene3d>")
}

/// Скосы, глубина и обводка. Из прежней записи остаются расширения.
pub fn solid_xml(solid: &Solid, known: Option<(&XmlTree, NodeId)>, p: &str) -> String {
    let size = |name: &str, value: i64| match value {
        0 => String::new(),
        value => format!(" {name}=\"{value}\""),
    };
    let material = solid.material.as_deref().map_or(String::new(), |name| {
        format!(" prstMaterial=\"{}\"", escape_attribute(name))
    });
    let bevel = |name: &str, own: &Option<Bevel>| {
        own.as_ref().map_or(String::new(), |own| {
            let preset = escape_attribute(&own.preset);
            let (width, height) = (own.width, own.height);
            format!("<{p}{name} w=\"{width}\" h=\"{height}\" prst=\"{preset}\"/>")
        })
    };
    let color = |name: &str, own: &Option<ro_shapes::Color>| {
        own.as_ref().map_or(String::new(), |own| {
            format!("<{p}{name}>{}</{p}{name}>", color_xml(own, p))
        })
    };
    let rest = known.map(|(tree, node)| {
        let names = ["bevelT", "bevelB", "extrusionClr", "contourClr"];
        others(tree, node, &names)
    });
    format!(
        "<{p}sp3d{}{}{}{material}>{}{}{}{}{}</{p}sp3d>",
        size("z", solid.lift),
        size("extrusionH", solid.depth),
        size("contourW", solid.contour),
        bevel("bevelT", &solid.top),
        bevel("bevelB", &solid.bottom),
        color("extrusionClr", &solid.depth_color),
        color("contourClr", &solid.contour_color),
        rest.unwrap_or_default()
    )
}

fn camera_xml(camera: &Camera, p: &str) -> String {
    let preset = escape_attribute(&camera.preset);
    let field = camera.field.map(|field| format!(" fov=\"{field}\""));
    let field = field.unwrap_or_default();
    match camera.rotation {
        None => format!("<{p}camera prst=\"{preset}\"{field}/>"),
        Some([lat, lon, rev]) => format!(
            "<{p}camera prst=\"{preset}\"{field}><{p}rot lat=\"{lat}\" lon=\"{lon}\" rev=\"{rev}\"/></{p}camera>"
        ),
    }
}

/// Записи элемента, кроме названных.
fn others(tree: &XmlTree, node: NodeId, names: &[&str]) -> String {
    let rest = tree
        .elements(node)
        .filter(|child| !names.contains(&tree.local_name(*child)));
    rest.map(|child| tree.raw(child)).collect()
}
