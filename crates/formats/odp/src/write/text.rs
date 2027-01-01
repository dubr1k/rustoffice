//! Текст фигур и списки.

use ro_odf::{attribute, text as escaped};
use ro_slides::shapes::Color;
use ro_slides::{
    Align, Bullet, Caps, Digits, LINE_BREAK, LevelStyle, Link, Marker, MarkerSize, Shape, SlideId,
    Spacing, TabKind, TextParagraph, TextRun, TextStyle,
};

use super::Writer;
use crate::symbol;
use crate::units::length;

/// Маркер и отступы абзаца: по ним соседние абзацы собираются в один список.
#[derive(Clone, PartialEq)]
struct Step {
    bullet: Bullet,
    marker: Marker,
    margin: i64,
    indent: i64,
    /// Цвет текста: маркер без своего цвета берёт его.
    color: String,
}

fn has_text(line: &TextParagraph) -> bool {
    line.runs.iter().any(|run| !run.text.is_empty())
}

impl Writer<'_> {
    pub(super) fn check_date(&mut self, text: &[TextParagraph]) {
        if text
            .iter()
            .flat_map(|line| &line.runs)
            .any(|run| run.date_format.is_some())
        {
            self.notice(ro_i18n::Phrase::new(
                "Автоматическая дата сохранена как текст и не будет обновляться",
                "The automatic date was saved as text and will no longer update",
            ));
        }
    }

    /// Абзацы фигуры. `levels` — готовое оформление уровней.
    pub(super) fn paragraphs(&mut self, text: &[TextParagraph], levels: &[LevelStyle]) -> String {
        self.check_date(text);
        let mut output = String::new();
        let mut at = 0;
        // Пустые строки разрывают список, а нумерация за ними продолжается:
        // уровень, его вид и следующий номер.
        let mut last: Option<(u8, Step, u32)> = None;
        while let Some(line) = text.get(at) {
            if self.step(line, levels).is_none() {
                last = last.filter(|_| !has_text(line));
                output += &self.paragraph(line, levels);
                at += 1;
                continue;
            }
            // Список продолжается, пока у каждого уровня прежний вид.
            let mut steps: [Option<Step>; 9] = Default::default();
            let mut end = at;
            while let Some(line) = text.get(end) {
                let Some(step) = self.step(line, levels) else {
                    break;
                };
                let known = &mut steps[usize::from(line.level.min(8))];
                match known {
                    Some(known) if *known != step => break,
                    Some(_) => {}
                    None => *known = Some(step),
                }
                end += 1;
            }
            let slot = usize::from(line.level.min(8));
            if let Some(step) = steps[slot].clone()
                && let Bullet::Number(own) = &step.bullet
            {
                let known = last.filter(|(level, known, _)| (*level, known) == (line.level, &step));
                let start = known.map_or(own.start, |(_, _, next)| next);
                let count = text[at..end].iter().filter(|own| own.level == line.level);
                let next = start.saturating_add(count.count() as u32);
                if let Some(Step {
                    bullet: Bullet::Number(own),
                    ..
                }) = &mut steps[slot]
                {
                    own.start = start;
                }
                last = Some((line.level, step, next));
            } else {
                last = None;
            }
            let style = self.list_style(&steps);
            output += &self.list(&text[at..end], levels, &style);
            at = end;
        }
        output
    }

    /// Вложенные списки по уровням абзацев.
    fn list(&mut self, text: &[TextParagraph], levels: &[LevelStyle], style: &str) -> String {
        let mut output = String::new();
        let mut depth = 0;
        for line in text {
            let wanted = usize::from(line.level.min(8)) + 1;
            if depth >= wanted {
                output += &"</text:list-item></text:list>".repeat(depth - wanted);
                output += "</text:list-item><text:list-item>";
            }
            for at in depth..wanted {
                output += &match at {
                    0 => format!("<text:list text:style-name=\"{style}\"><text:list-item>"),
                    _ => "<text:list><text:list-item>".to_owned(),
                };
            }
            depth = wanted;
            output += &self.paragraph(line, levels);
        }
        output + &"</text:list-item></text:list>".repeat(depth)
    }

    /// Как показан маркер абзаца. `None` — его нет: у пустой строки
    /// PowerPoint его не показывает.
    fn step(&self, line: &TextParagraph, levels: &[LevelStyle]) -> Option<Step> {
        if !has_text(line) {
            return None;
        }
        let usual = LevelStyle::default();
        let level = levels.get(usize::from(line.level)).unwrap_or(&usual);
        let bullet = line
            .bullet
            .clone()
            .unwrap_or_else(|| level.bullet.clone())?;
        let ink = line.runs.first().map(|run| run.style.over(&level.style));
        let ink = ink.unwrap_or_else(|| level.style.clone()).color;
        Some(Step {
            bullet,
            marker: line.marker.over(&level.marker),
            margin: line.margin.unwrap_or(level.margin),
            indent: line.indent.unwrap_or(level.indent),
            color: self.ink(ink.as_ref()),
        })
    }

    fn ink(&self, color: Option<&Color>) -> String {
        let text = Color::theme(ro_slides::shapes::Slot::Text1);
        self.color(color.unwrap_or(&text)).0
    }

    /// Описание списка для указанных уровней.
    fn list_style(&mut self, steps: &[Option<Step>; 9]) -> String {
        let inner = self.list_levels(steps);
        let key = format!("{}list{inner}", self.in_master);
        if let Some(name) = self.known.get(&key) {
            return name.clone();
        }
        let start = if self.in_master { "ML" } else { "L" };
        let name = format!("{start}{}", self.known.len() + 1);
        self.automatic[usize::from(self.in_master)] +=
            &format!("<text:list-style style:name=\"{name}\">{inner}</text:list-style>");
        self.known.insert(key, name.clone());
        name
    }

    fn list_levels(&mut self, steps: &[Option<Step>; 9]) -> String {
        let mut output = String::new();
        for (step, number) in steps.iter().zip(1..) {
            let Some(step) = step else {
                continue;
            };
            let label = (-step.indent).max(0);
            let place = format!(
                "<style:list-level-properties text:space-before=\"{}\" text:min-label-width=\"{}\"/>",
                length(step.margin - label),
                length(label)
            );
            let color = match &step.marker.color {
                Some(Some(own)) => self.color(own).0,
                _ => step.color.clone(),
            };
            let size = match step.marker.size {
                Some(Some(MarkerSize::Percent(size))) => size / 1000,
                _ => 100,
            };
            let font = step.marker.font.clone().flatten();
            let font = font.map(|font| self.font(&font));
            let font = font.map_or_else(String::new, |font| attribute("style:font-name", &font));
            // Знаки символьного шрифта LibreOffice узнаёт только по прямому
            // имени шрифта и его набору.
            let family = step.marker.font.as_ref().and_then(Option::as_deref);
            let family = family.filter(|font| symbol::is_symbolic(Some(font)));
            let font = family.map_or(font, |family| {
                attribute("fo:font-family", family) + " style:font-charset=\"x-symbol\""
            });
            let look = format!(
                "<style:text-properties{font} fo:color=\"{color}\" fo:font-size=\"{size}%\"/>"
            );
            output += &match &step.bullet {
                Bullet::Text(symbol) => {
                    let font = step.marker.font.as_ref().and_then(Option::as_deref);
                    let symbol = symbol.chars().take(1).map(|own| symbol::file(font, own));
                    let symbol: String = symbol.collect();
                    format!(
                        "<text:list-level-style-bullet text:level=\"{number}\"{}>{place}{look}</text:list-level-style-bullet>",
                        attribute("text:bullet-char", &symbol)
                    )
                }
                Bullet::Number(own) => {
                    let sample = own.sample.as_str();
                    let (before, after) = sample.split_once('%').unwrap_or(("", sample));
                    let digits = match own.digits {
                        Digits::Arabic => "1",
                        Digits::SmallLetters => "a",
                        Digits::Letters => "A",
                        Digits::SmallRoman => "i",
                        Digits::Roman => "I",
                    };
                    let start = own.start;
                    format!(
                        "<text:list-level-style-number text:level=\"{number}\" style:num-format=\"{digits}\" text:start-value=\"{start}\"{}{}>{place}{look}</text:list-level-style-number>",
                        attribute("style:num-prefix", before),
                        attribute("style:num-suffix", after)
                    )
                }
            };
        }
        output
    }

    /// Описание списка из уровней заполнителя.
    pub(super) fn holder_list(&mut self, levels: &[LevelStyle]) -> String {
        let mut steps: [Option<Step>; 9] = Default::default();
        for (slot, level) in steps.iter_mut().zip(levels) {
            *slot = level.bullet.clone().map(|bullet| Step {
                bullet,
                marker: level.marker.clone(),
                margin: level.margin,
                indent: level.indent,
                color: self.ink(level.style.color.as_ref()),
            });
        }
        self.list_levels(&steps)
    }

    /// Свойства абзаца и текста уровня для стиля образца.
    pub(super) fn level(&mut self, level: &LevelStyle) -> String {
        let line = TextParagraph::default();
        format!(
            "{}{}",
            self.paragraph_look(&line, level, level.bullet.is_some()),
            self.text_look(&level.style)
        )
    }

    fn paragraph(&mut self, line: &TextParagraph, levels: &[LevelStyle]) -> String {
        let usual = LevelStyle::default();
        let level = levels.get(usize::from(line.level)).unwrap_or(&usual);
        let is_listed = line.bullet.clone().unwrap_or_else(|| level.bullet.clone());
        let first = line.runs.first().map(|run| run.style.over(&level.style));
        let first = first.unwrap_or_else(|| level.style.clone());
        let main = self.text_look(&first);
        let look = self.paragraph_look(line, level, is_listed.is_some() && has_text(line));
        let style = self.style("P", "paragraph", &format!(">{look}{main}"));
        let mut output = format!("<text:p text:style-name=\"{style}\">");
        let mut is_after_space = true;
        for run in &line.runs {
            output += &self.run(run, level, &main, &mut is_after_space);
        }
        self.said += &line.text();
        output + "</text:p>"
    }

    /// Поле образца в оформлении первого абзаца фигуры.
    pub(super) fn field(&mut self, shape: &Shape, field: &str) -> String {
        let line = shape.text.as_ref().and_then(|text| text.first()).cloned();
        let line = line.unwrap_or_default();
        let level = shape.levels.first().cloned().unwrap_or_default();
        let run = line.runs.first().map(|run| run.style.over(&level.style));
        let main = self.text_look(&run.unwrap_or_else(|| level.style.clone()));
        let look = self.paragraph_look(&line, &level, false);
        let style = self.style("P", "paragraph", &format!(">{look}{main}"));
        format!("<text:p text:style-name=\"{style}\">{field}</text:p>")
    }

    fn run(
        &mut self,
        run: &TextRun,
        level: &LevelStyle,
        main: &str,
        is_after_space: &mut bool,
    ) -> String {
        let shown = run.text.replace(LINE_BREAK, "\n");
        let mut output = match run.is_number {
            true => format!(
                "<text:page-number>{}</text:page-number>",
                escaped(&shown, false)
            ),
            false => escaped(&shown, *is_after_space),
        };
        if let Some(last) = shown.chars().last() {
            *is_after_space = last.is_whitespace() && !run.is_number;
        }
        let look = self.text_look(&run.style.over(&level.style));
        if look != main && !output.is_empty() {
            let style = self.style("T", "text", &format!(">{look}"));
            output = format!("<text:span text:style-name=\"{style}\">{output}</text:span>");
        }
        match run.link.as_ref().and_then(|link| self.address(link)) {
            Some(address) => format!(
                "<text:a{} xlink:type=\"simple\">{output}</text:a>",
                attribute("xlink:href", &address)
            ),
            None => output,
        }
    }

    /// Адрес ссылки. Переходы вперёд и назад в тексте не записываются.
    pub(super) fn address(&self, link: &Link) -> Option<String> {
        match link {
            Link::Address(address) => Some(address.clone()),
            Link::Slide(slide) => Some(format!("#{}", self.page_name(*slide)?)),
            _ => None,
        }
    }

    /// Имя страницы: на неё ведут ссылки.
    pub(super) fn page_name(&self, slide: SlideId) -> Option<String> {
        let index = self.deck.index_of(slide).ok()?;
        Some(format!("page{}", index + 1))
    }

    fn paragraph_look(&self, line: &TextParagraph, level: &LevelStyle, is_listed: bool) -> String {
        let indent = line.indent.unwrap_or(level.indent);
        // Отступ пункта хранит сам список.
        let (margin, indent) = match is_listed {
            true => (0, indent.max(0)),
            false => (line.margin.unwrap_or(level.margin), indent),
        };
        let align = match line.align.unwrap_or(level.align) {
            Align::Start => "start",
            Align::Center => "center",
            Align::End => "end",
            Align::Justify => "justify",
        };
        let tabs = line.tabs.over(&level.tabs);
        let start = line.margin.unwrap_or(level.margin);
        let step = tabs.step.map(|step| {
            let step = length(step);
            format!(" style:tab-stop-distance=\"{step}\"")
        });
        let stops: String = tabs
            .stops
            .iter()
            .flatten()
            .map(|stop| {
                let kind = match stop.kind {
                    TabKind::Start => "",
                    TabKind::Center => " style:type=\"center\"",
                    TabKind::End => " style:type=\"right\"",
                    TabKind::Decimal => " style:type=\"char\" style:char=\",\"",
                };
                // Позиция отсчитывается от отступа абзаца.
                let at = length(stop.at - start);
                format!("<style:tab-stop style:position=\"{at}\"{kind}/>")
            })
            .collect();
        let points = |size: u32| format!("{}pt", f64::from(size) / 100.0);
        let height = match line.line.or(level.line) {
            Some(Spacing::Percent(share)) => format!("{}%", f64::from(share) / 1000.0),
            Some(Spacing::Exact(size)) => points(size),
            None => "100%".to_owned(),
        };
        let size = line.runs.first().and_then(|run| run.style.centipoints);
        let size = size.or(level.style.centipoints).unwrap_or(1800);
        let gap = |own: Option<Spacing>| match own {
            Some(Spacing::Exact(size)) => points(size),
            // Доля строки пересчитывается по кеглю: обычная строка выше его на
            // пятую часть.
            Some(Spacing::Percent(share)) => {
                points((f64::from(size) * 1.2 * f64::from(share) / 100_000.0).round() as u32)
            }
            None => "0pt".to_owned(),
        };
        format!(
            "<style:paragraph-properties fo:margin-left=\"{}\" fo:margin-right=\"0pt\" fo:text-indent=\"{}\" \
             fo:margin-top=\"{}\" fo:margin-bottom=\"{}\" fo:line-height=\"{height}\" fo:text-align=\"{align}\" \
             text:enable-numbering=\"{is_listed}\"{}><style:tab-stops>{stops}</style:tab-stops>\
             </style:paragraph-properties>",
            length(margin),
            length(indent),
            gap(line.before.or(level.before)),
            gap(line.after.or(level.after)),
            step.unwrap_or_default(),
        )
    }

    fn text_look(&mut self, style: &TextStyle) -> String {
        let is_on = |own: Option<bool>| own.unwrap_or(false);
        let size = f64::from(style.centipoints.unwrap_or(1800)) / 100.0;
        let weight = if is_on(style.bold) { "bold" } else { "normal" };
        let slope = if is_on(style.italic) {
            "italic"
        } else {
            "normal"
        };
        let under = if is_on(style.underline) {
            "solid"
        } else {
            "none"
        };
        let strike = if is_on(style.strike) { "solid" } else { "none" };
        let place = match style.baseline.unwrap_or(0) {
            0 => "0% 100%".to_owned(),
            own => format!("{}% 58%", f64::from(own) / 1000.0),
        };
        let font = self.font(style.font.as_deref().unwrap_or("+mn-lt"));
        let font = attribute("style:font-name", &font);
        let mut output = format!(
            "<style:text-properties fo:color=\"{}\"{font} fo:font-size=\"{size}pt\" style:font-size-asian=\"{size}pt\" \
             style:font-size-complex=\"{size}pt\" fo:font-weight=\"{weight}\" style:font-weight-asian=\"{weight}\" \
             style:font-weight-complex=\"{weight}\" fo:font-style=\"{slope}\" style:font-style-asian=\"{slope}\" \
             style:font-style-complex=\"{slope}\" style:text-underline-style=\"{under}\" \
             style:text-line-through-style=\"{strike}\" style:text-position=\"{place}\"",
            self.ink(style.color.as_ref())
        );
        if is_on(style.underline) {
            output +=
                " style:text-underline-width=\"auto\" style:text-underline-color=\"font-color\"";
        }
        output += match style.caps {
            Some(Caps::All) => " fo:text-transform=\"uppercase\" fo:font-variant=\"normal\"",
            Some(Caps::Small) => " fo:text-transform=\"none\" fo:font-variant=\"small-caps\"",
            _ => " fo:text-transform=\"none\" fo:font-variant=\"normal\"",
        };
        output + "/>"
    }
}
