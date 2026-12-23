//! Эффекты и объём существующей фигуры.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::effects::{effects_xml, kept_effects};
use ro_drawing::solid::{scene_xml, solid_xml};
use ro_opc::ns;
use ro_slides::Shape;
use ro_slides::shapes::Solid;

use ro_drawing::children::Children;

const EFFECTS: &[&str] = &["effectLst", "effectDag"];

/// Фигура файла, с которой сравнивается изменённая.
pub(super) struct Known<'a> {
    pub tree: &'a XmlTree,
    /// Свойства фигуры, `spPr`.
    pub owner: NodeId,
    pub origin: &'a Shape,
    /// Вид из темы образца записывается прямо: у нового образца тема другая.
    pub is_pinned: bool,
    /// Фигура ссылается на стиль темы.
    pub has_style: bool,
}

impl Known<'_> {
    pub fn write(&self, shape: &Shape, p: &str, children: &mut Children<'_>) {
        self.effects(shape, p, children);
        self.solid(shape, p, children);
    }

    fn child(&self, name: &str) -> Option<NodeId> {
        self.tree.child(self.owner, ns::DRAWING, name)
    }

    fn effects(&self, shape: &Shape, p: &str, children: &mut Children<'_>) {
        let (old, new) = (&self.origin.look.effects, &shape.look.effects);
        let list = self.child("effectLst");
        let lacks = self.is_pinned && list.is_none() && self.child("effectDag").is_none();
        if old != new && shape.own.effects || lacks {
            let kept = list.map(|list| kept_effects(self.tree, list, old, new));
            let kept = kept.unwrap_or_default();
            children.set(EFFECTS, effects_xml(new, &kept, p));
        } else if self.origin.own.effects && !shape.own.effects {
            children.set(EFFECTS, String::new());
        }
    }

    fn solid(&self, shape: &Shape, p: &str, children: &mut Children<'_>) {
        let (old, new) = (&self.origin.look.solid, &shape.look.solid);
        let (scene, body) = (self.child("scene3d"), self.child("sp3d"));
        let lacks = self.is_pinned && scene.is_none() && body.is_none();
        let is_changed = old != new && shape.own.solid || lacks && new.is_some();
        let is_dropped = self.origin.own.solid && !shape.own.solid;
        if !is_changed && !is_dropped {
            return;
        }
        let flat = Solid::default();
        let wanted = match new {
            // Без записи фигура взяла бы объём из стиля темы или из макета.
            None if (self.has_style || shape.holder.is_some()) && !is_dropped => Some(&flat),
            _ if is_dropped => None,
            new => new.as_ref(),
        };
        let Some(wanted) = wanted else {
            children.set(&["scene3d"], String::new());
            children.set(&["sp3d"], String::new());
            return;
        };
        // Плоская сцена в модели не хранится, поэтому пишется заново.
        let scene = scene.zip(old.as_ref());
        let scene = scene.map(|(scene, known)| (self.tree, scene, known));
        children.set(&["scene3d"], scene_xml(wanted, scene, p));
        let body = body.map(|body| (self.tree, body));
        children.set(&["sp3d"], solid_xml(wanted, body, p));
    }
}

/// Объём новой фигуры.
pub(super) fn xml(solid: &Solid, p: &str) -> String {
    scene_xml(solid, None, p) + &solid_xml(solid, None, p)
}
