//! Чтение фигуры и группы.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_figures::{Art, Body, Figure, Frame, Paragraph, Part};
use ro_opc::ns;
use ro_shapes::{Color, Fill, Look};

use super::text;
use crate::Styles;
use crate::look::{Context, number};

/// Глубже группы в разумных файлах не вкладывают.
const DEEPEST: usize = 16;
/// Больше фигур в одной группе не показывается.
const MOST_PARTS: usize = 4096;

/// Дочерний элемент с этим местным именем.
pub fn piece(tree: &XmlTree, node: NodeId, name: &str) -> Option<NodeId> {
    tree.elements(node)
        .find(|node| tree.local_name(*node) == name)
}

/// Абзацы Word внутри фигуры и цвет, который им даёт её стиль.
type Words<'a> = &'a dyn Fn(NodeId, Option<&Color>) -> Vec<Paragraph>;

pub struct Reader<'a> {
    pub context: Context<'a>,
    pub styles: &'a Styles,
    /// Кегль текста, у которого он не записан, в сотых долях пункта.
    pub size: u32,
    /// Как читать `txbxContent`. В листах его нет.
    pub words: Option<Words<'a>>,
}

impl Reader<'_> {
    /// Фигура или группа. `None` — внутри то, что рисовать нечем.
    pub fn art(&self, node: NodeId) -> Option<Art> {
        match self.context.tree.local_name(node) {
            "sp" | "wsp" | "cxnSp" => Some(Art::Figure(Box::new(self.figure(node)?))),
            "grpSp" | "wgp" => {
                let mut parts = Vec::new();
                self.group(node, &mut parts, 0)?;
                Some(Art::Group(parts))
            }
            _ => None,
        }
    }

    fn figure(&self, node: NodeId) -> Option<Figure> {
        let (context, tree) = (&self.context, self.context.tree);
        let own = piece(tree, node, "spPr")?;
        let styled = self.styled(node);
        let line = tree.child(own, ns::DRAWING, "ln");
        let look = Look {
            line: line.map_or_else(
                || styled.line.clone(),
                |line| context.line(line, &styled.line),
            ),
            fill: context.fill(own).unwrap_or(styled.fill),
            effects: context.effects(own).unwrap_or(styled.effects),
            solid: context.solid(own).unwrap_or(styled.solid),
        };
        let geometry = context.geometry(own).unwrap_or_default();
        let (rotation, flips) = self.turn(own);
        let is_line = tree.local_name(node) == "cxnSp"
            || piece(tree, node, "cNvCnPr").is_some()
            || geometry.is_open() && !self.has_text(node);
        let locks = piece(tree, node, "cNvSpPr").or_else(|| {
            let naming = piece(tree, node, "nvSpPr")?;
            piece(tree, naming, "cNvSpPr")
        });
        let is_on = |name| {
            let value = tree.attribute(locks?, name)?;
            Some(matches!(value.as_ref(), "1" | "true"))
        };
        Some(Figure {
            geometry,
            look,
            rotation,
            flips,
            is_line,
            is_text_box: is_on("txBox") == Some(true),
            body: if is_line { None } else { self.body(node) },
        })
    }

    fn has_text(&self, node: NodeId) -> bool {
        let tree = self.context.tree;
        piece(tree, node, "txBody").is_some() || piece(tree, node, "txbx").is_some()
    }

    fn body(&self, node: NodeId) -> Option<Body> {
        let tree = self.context.tree;
        let color = piece(tree, node, "style")
            .and_then(|style| tree.child(style, ns::DRAWING, "fontRef"))
            .and_then(|font| self.context.color_in(font));
        if let Some(own) = piece(tree, node, "txBody") {
            return Some(text::body(&self.context, own, self.size, color.as_ref()));
        }
        let own = piece(tree, node, "txbx")?;
        let words = self.words?;
        Some(Body {
            paragraphs: words(own, color.as_ref()),
            ..text::properties(tree, piece(tree, node, "bodyPr"))
        })
    }

    /// Вид по ссылкам на стили темы.
    fn styled(&self, node: NodeId) -> Look {
        let (context, tree) = (&self.context, self.context.tree);
        let style = piece(tree, node, "style");
        let reference = |name: &str| {
            let node = tree.child(style?, ns::DRAWING, name)?;
            let index = number::<usize>(tree, node, "idx").unwrap_or(0);
            (index > 0).then(|| (index, context.color_in(node)))
        };
        let styles = self.styles;
        let effect = reference("effectRef");
        let effect = effect.as_ref();
        Look {
            fill: reference("fillRef")
                .and_then(|(index, color)| styles.fill(index, color.as_ref()))
                .unwrap_or_default(),
            line: reference("lnRef")
                .and_then(|(index, color)| styles.line(index, color.as_ref()))
                .unwrap_or_default(),
            effects: effect
                .and_then(|(index, color)| styles.effects(*index, color.as_ref()))
                .unwrap_or_default(),
            solid: effect.and_then(|(index, color)| styles.solid(*index, color.as_ref())),
        }
    }

    fn turn(&self, properties: NodeId) -> (i64, (bool, bool)) {
        let tree = self.context.tree;
        let Some(node) = tree.child(properties, ns::DRAWING, "xfrm") else {
            return (0, (false, false));
        };
        let is_on = |name| {
            let value = tree.attribute(node, name);
            value.is_some_and(|value| matches!(value.as_ref(), "1" | "true"))
        };
        (
            number(tree, node, "rot").unwrap_or(0),
            (is_on("flipH"), is_on("flipV")),
        )
    }

    /// Рамка из двух элементов положения.
    fn frame(&self, properties: NodeId, names: [&str; 2]) -> Option<Frame> {
        let tree = self.context.tree;
        let node = tree.child(properties, ns::DRAWING, "xfrm")?;
        let at = tree.child(node, ns::DRAWING, names[0])?;
        let size = tree.child(node, ns::DRAWING, names[1])?;
        Some(Frame {
            x: number(tree, at, "x")?,
            y: number(tree, at, "y")?,
            width: number(tree, size, "cx")?,
            height: number(tree, size, "cy")?,
        })
    }

    /// Части группы в долях её рамки.
    fn group(&self, node: NodeId, parts: &mut Vec<Part>, depth: usize) -> Option<()> {
        let tree = self.context.tree;
        let own = piece(tree, node, "grpSpPr")?;
        let space = self
            .frame(own, ["chOff", "chExt"])
            .or_else(|| self.frame(own, ["off", "ext"]))?;
        let unit = Frame {
            width: 1.0,
            height: 1.0,
            ..Frame::default()
        };
        let (rotation, flips) = self.turn(own);
        let start = parts.len();
        for child in tree.elements(node) {
            if parts.len() >= MOST_PARTS {
                break;
            }
            let name = tree.local_name(child);
            let properties = match name {
                "sp" | "wsp" | "cxnSp" | "pic" => "spPr",
                "grpSp" if depth < DEEPEST => "grpSpPr",
                _ => continue,
            };
            let place = piece(tree, child, properties)
                .and_then(|own| self.frame(own, ["off", "ext"]))
                .unwrap_or_default();
            // Поворот возможен только в исходных единицах: доли сторон группы
            // разные.
            if name == "grpSp" {
                let mut inner = Vec::new();
                if self.group(child, &mut inner, depth + 1).is_some() {
                    for part in &mut inner {
                        part.frame = place.place(&unit, &part.frame);
                    }
                    parts.append(&mut inner);
                }
                continue;
            }
            let figure = match name {
                "pic" => self.picture(child),
                _ => self.figure(child),
            };
            parts.extend(figure.map(|figure| Part {
                frame: place,
                figure,
            }));
        }
        let whole = self.frame(own, ["off", "ext"]).unwrap_or(space);
        for part in &mut parts[start..] {
            part.frame = whole.place(&space, &part.frame);
            if rotation != 0 || flips != (false, false) {
                part.turn(&whole, rotation, flips);
            }
            part.frame = unit.place(&whole, &part.frame);
        }
        Some(())
    }

    /// Рисунок группы показывается прямоугольником с заливкой изображением.
    fn picture(&self, node: NodeId) -> Option<Figure> {
        let (context, tree) = (&self.context, self.context.tree);
        let own = piece(tree, node, "spPr")?;
        let fill = context.fill_at(piece(tree, node, "blipFill")?)?;
        let line = tree.child(own, ns::DRAWING, "ln");
        let (rotation, flips) = self.turn(own);
        matches!(fill, Fill::Picture { .. }).then(|| Figure {
            geometry: context.geometry(own).unwrap_or_default(),
            look: Look {
                fill,
                line: line.map_or_else(Default::default, |line| {
                    context.line(line, &Default::default())
                }),
                effects: context.effects(own).unwrap_or_default(),
                solid: None,
            },
            rotation,
            flips,
            ..Figure::default()
        })
    }
}
