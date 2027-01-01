//! Образцы, слайды, заметки и примечания.

use ro_codecs::xml::escape_text;
use ro_i18n::Phrase;
use ro_odf::{attribute, text as escaped};
use ro_slides::{
    HolderKey, LayoutId, LevelStyle, Placeholder, Shape, ShapeKind, Slide, Transition,
    resolve_levels,
};

use super::Writer;
use super::shape::Role;
use crate::transition;
use crate::units::length;

const NO_FILL: &str = " draw:fill=\"none\"";

/// Колонтитулы: вид заполнителя, поле образца, объявление, ссылка на него и
/// признак показа.
const FIELDS: [(Placeholder, &str, &str, &str); 3] = [
    (
        Placeholder::Date,
        "date-time",
        "<presentation:date-time/>",
        "date-time",
    ),
    (
        Placeholder::Footer,
        "footer",
        "<presentation:footer/>",
        "footer",
    ),
    (
        Placeholder::SlideNumber,
        "page-number",
        "<text:page-number>‹#›</text:page-number>",
        "page-number",
    ),
];

impl Writer<'_> {
    /// Каждый используемый макет становится образцом.
    pub(super) fn masters(&mut self) {
        self.common += "<style:style style:name=\"standard\" style:family=\"graphic\">\
            <style:graphic-properties draw:stroke=\"none\" draw:fill=\"none\"/></style:style>";
        let deck = self.deck;
        let is_used = |at: usize| {
            deck.slides
                .iter()
                .any(|slide| slide.layout.0 as usize == at)
        };
        for (at, layout) in deck.layouts.iter().enumerate() {
            let mut title = match layout.name.trim() {
                "" => format!("Layout {}", at + 1),
                name => name.to_owned(),
            };
            let name = encoded(&title);
            if self.names.contains(&name) {
                title = format!("{title} {}", at + 1);
            }
            self.names.push(encoded(&title));
            if is_used(at) || at == 0 {
                self.master(LayoutId(at as u32), &title);
            }
        }
    }

    fn master(&mut self, id: LayoutId, title: &str) {
        let deck = self.deck;
        let Some(layout) = deck.layouts.get(id.0 as usize) else {
            return;
        };
        let name = encoded(title);
        self.enter(&layout.page);
        let fill = deck.background(&layout.page).map(|own| own.fill.clone());
        let fill = self.fill(&fill.unwrap_or_default());
        self.holder_styles(id, title, &fill);
        let role = Role {
            layer: "backgroundobjects",
            class: None,
            field: None,
        };
        let mut inner = String::new();
        let master = deck.masters.get(layout.master);
        for shape in master
            .iter()
            .filter(|_| layout.shows_master)
            .flat_map(|own| &own.shapes)
        {
            inner += &self.shape(shape, role, 0);
        }
        let mut taken = Vec::new();
        for shape in &layout.page.shapes {
            let Some(kind) = shape.placeholder() else {
                inner += &self.shape(shape, role, 0);
                continue;
            };
            let field = FIELDS.iter().find(|(own, ..)| *own == kind);
            let (class, style) = match kind {
                Placeholder::Title => ("title", "title"),
                Placeholder::Body | Placeholder::Subtitle => ("outline", "outline1"),
                _ => match field {
                    Some((_, class, ..)) => (*class, "backgroundobjects"),
                    None => continue,
                },
            };
            // Подсказки остальных областей образцу OpenDocument не нужны.
            if taken.contains(&class) {
                continue;
            }
            taken.push(class);
            // Текст поля даёт вид его знакам, а сам не нужен.
            let stub = Shape {
                text: shape
                    .text
                    .clone()
                    .filter(|_| field.is_some())
                    .or(Some(Vec::new())),
                ..shape.clone()
            };
            let role = Role {
                class: Some((class, &format!("{name}-{style}"))),
                field: field.map(|(_, _, field, _)| *field),
                ..role
            };
            inner += &self.shape(&stub, role, 0);
        }
        let page = self.style(
            "dp",
            "drawing-page",
            &format!("><style:drawing-page-properties{fill} draw:background-size=\"border\"/>"),
        );
        self.masters += &format!(
            "<style:master-page style:name=\"{name}\"{} style:page-layout-name=\"PM1\" draw:style-name=\"{page}\">{inner}</style:master-page>",
            attribute("style:display-name", title)
        );
    }

    /// Стили заголовка и уровней структуры: их берут рамки слайдов. `fill` —
    /// заливка фона: LibreOffice берёт её отсюда, а не из стиля страницы.
    fn holder_styles(&mut self, id: LayoutId, title: &str, fill: &str) {
        let name = encoded(title);
        let levels = |kind: &str, index: Option<u32>| -> Vec<LevelStyle> {
            let key = HolderKey {
                kind: Some(kind.to_owned()),
                index,
            };
            resolve_levels(&self.deck.inherited(id, Some(&key)).levels)
        };
        let (heads, lines) = (levels("title", None), levels("body", Some(1)));
        let mut styles = Vec::new();
        for (suffix, levels) in [("title", &heads), ("subtitle", &lines), ("notes", &lines)] {
            styles.push((suffix.to_owned(), None, levels.first(), false));
        }
        for (level, number) in lines.iter().zip(1_usize..) {
            let parent = (number > 1).then(|| format!("{name}-outline{}", number - 1));
            styles.push((format!("outline{number}"), parent, Some(level), number == 1));
        }
        for (suffix, parent, level, has_list) in styles {
            let look = level.map(|level| self.level(level)).unwrap_or_default();
            let list = match has_list {
                true => format!(
                    "<text:list-style{}>{}</text:list-style>",
                    attribute("style:name", &format!("{name}-{suffix}")),
                    self.holder_list(&lines)
                ),
                false => String::new(),
            };
            let parent = parent.map(|own| attribute("style:parent-style-name", &own));
            self.common += &format!(
                "<style:style style:name=\"{name}-{suffix}\"{} style:family=\"presentation\"{}>\
                 <style:graphic-properties draw:stroke=\"none\" draw:fill=\"none\">{list}</style:graphic-properties>{look}</style:style>",
                attribute("style:display-name", &format!("{title}-{suffix}")),
                parent.unwrap_or_default()
            );
        }
        for (suffix, fill) in [("background", fill), ("backgroundobjects", NO_FILL)] {
            self.common += &format!(
                "<style:style style:name=\"{name}-{suffix}\"{} style:family=\"presentation\">\
                 <style:graphic-properties draw:stroke=\"none\"{fill}/></style:style>",
                attribute("style:display-name", &format!("{title}-{suffix}"))
            );
        }
    }

    pub(super) fn slide(&mut self, index: usize, slide: &Slide, declared: &mut String) -> String {
        self.enter(slide);
        let master = self.names.get(slide.layout.0 as usize).cloned();
        let master = master.unwrap_or_default();
        let mut inner = String::new();
        let mut taken: Vec<&str> = Vec::new();
        let mut shown = Vec::new();
        let layer = "layout";
        for shape in &slide.shapes {
            let kind = shape.placeholder();
            let field = FIELDS.iter().position(|(own, ..)| Some(*own) == kind);
            let is_plain = shape.kind == ShapeKind::Figure;
            if let Some(field) = field
                && self.repeats(slide, shape)
                && !shown.iter().any(|(known, _)| *known == field)
            {
                shown.push((field, shape));
                continue;
            }
            let class = match kind {
                Some(Placeholder::Title) => Some(("title", "title")),
                Some(Placeholder::Subtitle) => Some(("subtitle", "subtitle")),
                Some(Placeholder::Body) => Some(("outline", "outline1")),
                _ => None,
            };
            // На странице одно место для содержимого, остальные — надписи.
            let slot = class.map(|(class, _)| if class == "title" { "title" } else { "body" });
            let class =
                class.filter(|_| is_plain && slot.is_some_and(|slot| !taken.contains(&slot)));
            if class.is_none() && shape.is_empty_holder() {
                continue;
            }
            taken.extend(slot.filter(|_| class.is_some()));
            let parent = class.map(|(class, suffix)| (class, format!("{master}-{suffix}")));
            let role = Role {
                layer,
                class: parent
                    .as_ref()
                    .map(|(class, parent)| (*class, parent.as_str())),
                field: None,
            };
            inner += &self.shape(shape, role, 0);
        }
        shown.sort_by_key(|(field, _)| *field);
        let mut using = String::new();
        let mut look = String::new();
        for (at, (_, _, _, name)) in FIELDS.iter().enumerate() {
            let own = shown.iter().find(|(field, _)| *field == at);
            look += &format!(" presentation:display-{name}=\"{}\"", own.is_some());
            let Some((_, shape)) = own else {
                continue;
            };
            if let Some(lines) = &shape.text {
                self.check_date(lines);
            }
            let text = shape.plain_text();
            match *name {
                "page-number" => self.said += &(index + 1).to_string(),
                _ => {
                    self.said += &text;
                    let key = format!("{name}{}", index + 1);
                    let source = match *name {
                        "date-time" => " presentation:source=\"fixed\"",
                        _ => "",
                    };
                    *declared += &format!(
                        "<presentation:{name}-decl presentation:name=\"{key}\"{source}>{}</presentation:{name}-decl>",
                        escape_text(&text.replace('\n', " "))
                    );
                    using += &format!(" presentation:use-{name}-name=\"{key}\"");
                }
            }
        }
        let commands = super::timing::commands(slide, std::mem::take(&mut self.tracks))
            .unwrap_or_else(|| {
                self.notice(Phrase::new(
                    "Анимация фигур не записана. Записи можно запустить по щелчку",
                    "Shape animation was not written. Recordings can be played on click",
                ));
                String::new()
            });
        look += &self.look_of(slide);
        let (style, filter) = slide
            .transition
            .as_ref()
            .map(|own| self.transition(own))
            .unwrap_or_default();
        look += &style;
        let id = format!("page{}", index + 1);
        if !filter.is_empty() {
            using += &format!(r#" xml:id="{id}" draw:id="{id}""#);
        }
        inner += &super::timing::timeline(&id, &filter, &commands);
        let style = self.style(
            "dp",
            "drawing-page",
            &format!("><style:drawing-page-properties{look}/>"),
        );
        format!(
            "<draw:page draw:name=\"page{}\" draw:style-name=\"{style}\" draw:master-page-name=\"{master}\"{using}>{inner}{}{}</draw:page>",
            index + 1,
            self.notes(slide, index),
            self.comments(slide)
        )
    }

    /// Колонтитул стоит там же, где у макета, и образец покажет его сам.
    fn repeats(&self, slide: &Slide, shape: &Shape) -> bool {
        let layout = self.deck.layout(slide).filter(|_| slide.shows_master);
        let mut below = layout.into_iter().flat_map(|layout| &layout.page.shapes);
        let known = below.find(|known| {
            let keys = known.holder.as_ref().zip(shape.holder.as_ref());
            keys.is_some_and(|(known, own)| known.kind == own.kind)
        });
        let is_number = shape.placeholder() == Some(Placeholder::SlideNumber);
        let mut runs = shape.text.iter().flatten().flat_map(|line| &line.runs);
        let has_number = runs.any(|run| run.is_number);
        let is_filled = !shape.plain_text().trim().is_empty();
        is_filled
            && is_number == has_number
            && (!is_number || shape.plain_text().trim().parse::<u32>().is_ok())
            && known.is_some_and(|known| known.frame == shape.frame)
    }

    /// Фон и скрытие слайда.
    fn look_of(&mut self, slide: &Slide) -> String {
        let mut look = format!(
            " presentation:background-visible=\"true\" presentation:background-objects-visible=\"{}\"",
            slide.shows_master
        );
        if let Some(own) = &slide.background {
            look += &self.fill(&own.fill);
            look += " draw:background-size=\"border\"";
        }
        if slide.hidden {
            look += " presentation:visibility=\"hidden\"";
        }
        look
    }

    /// Свойства стиля и точное время перехода для Impress.
    fn transition(&mut self, own: &Transition) -> (String, String) {
        let mut output = String::new();
        if let Some(after) = own.after {
            let seconds = f64::from(after) / 1000.0;
            output += &format!(
                " presentation:transition-type=\"automatic\" presentation:duration=\"PT{seconds}S\""
            );
        }
        let Some(kind) = own.kind else {
            return (output, String::new());
        };
        let known = transition::write(kind);
        if known.is_none() {
            self.notice(Phrase::new(
                "Часть переходов заменена растворением: в OpenDocument таких нет",
                "Some transitions were replaced with a fade: OpenDocument has no such ones",
            ));
        }
        let (kind, subtype, is_reverse) = known.unwrap_or(("fade", "crossfade", false));
        let mut smil = format!(" smil:type=\"{kind}\"");
        if !subtype.is_empty() {
            smil += &format!(" smil:subtype=\"{subtype}\"");
        }
        if is_reverse {
            smil += " smil:direction=\"reverse\"";
        }
        let speed = match own.duration {
            ..750 => "fast",
            750..1500 => "medium",
            _ => "slow",
        };
        let seconds = f64::from(own.duration) / 1000.0;
        let style = format!(
            r#"{output}{smil} presentation:transition-speed="{speed}" loext:transition-duration="{seconds}s""#
        );
        let filter = format!(r#"<anim:transitionFilter smil:dur="{seconds}s"{smil}/>"#);
        (style, filter)
    }

    fn notes(&self, slide: &Slide, index: usize) -> String {
        if slide.notes.trim().is_empty() {
            return String::new();
        }
        let lines = slide.notes.lines();
        let lines: String = lines
            .map(|line| format!("<text:p>{}</text:p>", escaped(line, true)))
            .collect();
        format!(
            "<presentation:notes><draw:page-thumbnail draw:layer=\"layout\" svg:width=\"396pt\" svg:height=\"223pt\" \
             svg:x=\"72pt\" svg:y=\"60pt\" draw:page-number=\"{}\" presentation:class=\"page\"/>\
             <draw:frame draw:layer=\"layout\" svg:width=\"432pt\" svg:height=\"324pt\" svg:x=\"54pt\" svg:y=\"342pt\" \
             presentation:class=\"notes\"><draw:text-box>{lines}</draw:text-box></draw:frame></presentation:notes>",
            index + 1
        )
    }

    fn comments(&mut self, slide: &Slide) -> String {
        let mut output = String::new();
        for comment in &slide.comments {
            let (x, y) = comment.place(slide);
            if !comment.thread.replies.is_empty() {
                self.notice(Phrase::new(
                    "Ответы на примечания записаны отдельными примечаниями",
                    "Comment replies were written as separate comments",
                ));
            }
            for remark in comment.thread.remarks() {
                let lines = remark.text.lines();
                let lines: String = lines
                    .map(|line| format!("<text:p>{}</text:p>", escaped(line, true)))
                    .collect();
                output += &format!(
                    "<office:annotation svg:x=\"{}\" svg:y=\"{}\"><dc:creator>{}</dc:creator><dc:date>{}</dc:date>{lines}</office:annotation>",
                    length(x),
                    length(y),
                    escape_text(&remark.signature.author),
                    escape_text(&remark.signature.created)
                );
            }
        }
        output
    }
}

/// Имя стиля в записи XML, как его пишет LibreOffice: `Title_20_Slide`.
fn encoded(title: &str) -> String {
    let mut output = String::new();
    for symbol in title.chars() {
        let is_plain = match output.is_empty() {
            true => symbol.is_ascii_alphabetic(),
            false => symbol.is_ascii_alphanumeric(),
        };
        match is_plain {
            true => output.push(symbol),
            false => output += &format!("_{:x}_", u32::from(symbol)),
        }
    }
    output
}
