//! `Find`: поиск и замена текста и оформления.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;
use ro_writer::{Document, FormatChange, OBJECT, Position, TextFormat};

use super::Word;
use super::pattern::{Found, Pattern, coded, special};
use super::place::{after, touched, whole};
use super::thing::{FontOwner, Place, Span, Thing};
use super::write::selection;
use crate::given::{arranged, given as present, nothing, text, truth, whole as number};

const SOUNDS: Phrase = Phrase::new(
    "поиск по звучанию и формам слов не поддерживается",
    "searching by sound or word forms is not supported",
);

/// Условия поиска одного диапазона.
#[derive(Debug, Clone, Default)]
pub(super) struct Search {
    text: String,
    with: String,
    is_backward: bool,
    wrap: i64,
    uses_format: bool,
    matches_case: bool,
    is_word: bool,
    is_wild: bool,
    pub look: Vec<FormatChange>,
    /// Стиль искомого текста: абзаца или символов.
    pub style: Option<String>,
    pub new_look: Vec<FormatChange>,
    pub new_style: Option<String>,
    has_found: bool,
    /// Последнее найденное место: следующий поиск идёт дальше.
    last: Option<Span>,
}

impl Search {
    /// Меняет одно свойство в перечне, не повторяя его.
    pub fn put(list: &mut Vec<FormatChange>, change: FormatChange) {
        let kind = std::mem::discriminant(&change);
        list.retain(|own| std::mem::discriminant(own) != kind);
        list.push(change);
    }
}

/// Знаки текста и их места в документе.
struct Chunk {
    text: Vec<char>,
    places: Vec<Position>,
}

struct Hit {
    span: Span,
    /// Найденный текст и его части в скобках.
    whole: String,
    groups: Vec<String>,
}

fn chunk(document: &Document, span: Span) -> Chunk {
    let mut output = Chunk {
        text: Vec::new(),
        places: Vec::new(),
    };
    let range = touched(document, span);
    let last = range.end() - range.start();
    for (at, own) in document.paragraphs()[range].iter().enumerate() {
        let from = if at == 0 { span.start.offset } else { 0 };
        let to = if at == last {
            span.end.offset
        } else {
            own.len()
        };
        for (offset, symbol) in own.text()[from..to.max(from)].char_indices() {
            output
                .text
                .push(if symbol == '\n' { '\u{b}' } else { symbol });
            output.places.push(Position::new(own.id, from + offset));
        }
        if at < last || span.mark {
            output.text.push('\r');
            output.places.push(Position::new(own.id, own.len()));
        }
    }
    output
}

impl Chunk {
    fn hit(&self, span: Span, found: &Found) -> Option<Hit> {
        let (from, to) = found.range;
        let is_mark = self.text.get(to - 1) == Some(&'\r');
        let last = *self.places.get(to - 1)?;
        let end = match (is_mark, self.places.get(to)) {
            (true, _) => last,
            (false, Some(next)) if next.paragraph == last.paragraph => *next,
            // Дальше в куске ничего нет: он кончился в этом же абзаце.
            (false, _) => span.end,
        };
        let part = |(from, to): (usize, usize)| -> String {
            self.text.get(from..to).unwrap_or_default().iter().collect()
        };
        Some(Hit {
            span: Span {
                start: self.places[from],
                end,
                mark: is_mark,
            },
            whole: part(found.range),
            groups: found.groups.iter().copied().map(part).collect(),
        })
    }
}

/// Есть ли у текста заданное оформление.
fn has(format: &TextFormat, change: &FormatChange) -> bool {
    match change {
        FormatChange::Bold(own) => format.bold.unwrap_or(false) == *own,
        FormatChange::Italic(own) => format.italic.unwrap_or(false) == *own,
        FormatChange::Underline(own) => format.underline.unwrap_or(false) == *own,
        FormatChange::Strike(own) => format.strike.unwrap_or(false) == *own,
        FormatChange::HalfPoints(own) => format.half_points == Some(*own),
        FormatChange::Color(own) => format.color.unwrap_or_default() == *own,
        FormatChange::Font(own) => format
            .font
            .as_ref()
            .is_some_and(|font| font.to_lowercase() == own.to_lowercase()),
        FormatChange::Style(own) => format.style == *own,
    }
}

impl Search {
    fn pattern(&self) -> Result<Pattern, Fault> {
        match self.is_wild {
            true => Pattern::wild(&self.text),
            false => Ok(Pattern::plain(&self.text, self.matches_case, self.is_word)),
        }
    }

    /// Подходит ли оформление всего отрезка.
    fn suits(&self, document: &Document, span: Span) -> bool {
        if self.look.is_empty() && self.style.is_none() {
            return true;
        }
        let range = touched(document, span);
        let last = range.end() - range.start();
        let mut own = document.paragraphs()[range].iter().enumerate();
        own.all(|(at, own)| {
            let from = if at == 0 { span.start.offset } else { 0 };
            let to = if at == last {
                span.end.offset
            } else {
                own.len()
            };
            let base = own.style.as_ref().or(document.default_style.as_ref());
            let has_style = |format: &TextFormat| match &self.style {
                None => true,
                Some(style) => base == Some(style) || format.style.as_ref() == Some(style),
            };
            let mut at = 0;
            let mut runs = own.content.runs().iter();
            let is_empty = from >= to;
            (is_empty && self.style.is_none())
                || (is_empty && base == self.style.as_ref())
                || (!is_empty
                    && runs.all(|run| {
                        let start = at;
                        at += run.len;
                        if at <= from || start >= to {
                            return true;
                        }
                        let format = document.text_format(own, &run.format);
                        has_style(&format) && self.look.iter().all(|change| has(&format, change))
                    }))
        })
    }

    /// Участки с заданным оформлением, когда текст поиска пуст.
    fn stretches(&self, document: &Document, span: Span) -> Vec<Hit> {
        let mut output: Vec<Hit> = Vec::new();
        let range = touched(document, span);
        let last = range.end() - range.start();
        for (at, own) in document.paragraphs()[range].iter().enumerate() {
            let from = if at == 0 { span.start.offset } else { 0 };
            let to = if at == last {
                span.end.offset
            } else {
                own.len()
            };
            let mut end = 0;
            for run in own.content.runs() {
                let start = end.max(from);
                end += run.len;
                let part = Span {
                    start: Position::new(own.id, start),
                    end: Position::new(own.id, end.min(to)),
                    mark: false,
                };
                if part.start.offset >= part.end.offset || !self.suits(document, part) {
                    continue;
                }
                let text = &own.text()[part.start.offset..part.end.offset];
                match output.last_mut() {
                    Some(last) if last.span.end == part.start => {
                        last.span.end = part.end;
                        last.whole.push_str(text);
                    }
                    _ => output.push(Hit {
                        span: part,
                        whole: text.to_owned(),
                        groups: Vec::new(),
                    }),
                }
            }
        }
        output
    }

    fn hits(&self, document: &Document, span: Span, only_first: bool) -> Result<Vec<Hit>, Fault> {
        let pattern = self.pattern()?;
        if pattern.is_empty() {
            return match self.look.is_empty() && self.style.is_none() {
                true => Ok(Vec::new()),
                false => Ok(self.stretches(document, span)),
            };
        }
        let mut parts = Vec::new();
        if pattern.crosses() {
            parts.push(span);
        } else {
            let range = touched(document, span);
            let last = range.end() - range.start();
            let own = document.paragraphs()[range].iter().enumerate();
            parts.extend(own.map(|(at, own)| Span {
                start: Position::new(own.id, if at == 0 { span.start.offset } else { 0 }),
                end: match at == last {
                    true => span.end,
                    false => Position::new(own.id, own.len()),
                },
                mark: false,
            }));
        }
        let mut output = Vec::new();
        for part in parts {
            let chunk = chunk(document, part);
            // Первое вхождение может не подойти оформлением, поэтому здесь
            // берутся все.
            let is_simple = only_first && self.look.is_empty() && self.style.is_none();
            for found in pattern.find(&chunk.text, is_simple)? {
                let Some(hit) = chunk.hit(part, &found) else {
                    continue;
                };
                if self.fits(document, &hit) {
                    output.push(hit);
                    if only_first {
                        return Ok(output);
                    }
                }
            }
        }
        Ok(output)
    }

    /// Границу ячейки найденное не пересекает, удалённый исправлением текст
    /// не находится.
    fn fits(&self, document: &Document, hit: &Hit) -> bool {
        let own = |at: Position| document.paragraph(at.paragraph).ok();
        let (Some(first), Some(last)) = (own(hit.span.start), own(hit.span.end)) else {
            return false;
        };
        let is_struck =
            first.id == last.id && first.is_struck(&(hit.span.start.offset..hit.span.end.offset));
        first.place == last.place && !is_struck && self.suits(document, hit.span)
    }

    /// Текст замены со знаками `^&` и `\1`.
    fn replacement(&self, hit: &Hit) -> String {
        let own: Vec<char> = self.with.chars().collect();
        let mut output = String::new();
        let mut at = 0;
        while let Some(symbol) = own.get(at) {
            at += 1;
            let next = own.get(at);
            match (symbol, next) {
                ('^', Some('&')) => {
                    output.push_str(&hit.whole);
                    at += 1;
                }
                ('^', Some(next)) => {
                    if let Some((symbol, size)) = coded(&own[at..]) {
                        output.push(symbol);
                        at += size;
                    } else if let Some(symbol) = special(next.to_ascii_lowercase()) {
                        output.push(symbol);
                        at += 1;
                    } else {
                        output.push('^');
                    }
                }
                ('\\', Some(next)) if self.is_wild && next.is_ascii_digit() => {
                    let index = (*next as usize).wrapping_sub('1' as usize);
                    if let Some(group) = hit.groups.get(index) {
                        output.push_str(group);
                    }
                    at += 1;
                }
                ('\\', Some(next)) if self.is_wild => {
                    output.push(*next);
                    at += 1;
                }
                (symbol, _) => output.push(*symbol),
            }
        }
        output
    }
}

impl Word {
    pub(super) fn of_find(
        &mut self,
        place: &Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        if member == "execute" {
            return self.seek(place, given);
        }
        nothing(given)?;
        let own = place.0.search.borrow();
        Ok(match member {
            "" | "text" => Value::from(own.text.as_str()),
            "found" => Value::Boolean(own.has_found),
            "forward" => Value::Boolean(!own.is_backward),
            "wrap" => Value::whole_number(own.wrap),
            "format" => Value::Boolean(own.uses_format),
            "matchcase" => Value::Boolean(own.matches_case),
            "matchwholeword" => Value::Boolean(own.is_word),
            "matchwildcards" => Value::Boolean(own.is_wild),
            "matchsoundslike" | "matchallwordforms" => Value::Boolean(false),
            "font" => Thing::Font(FontOwner::Sought(place.clone())).value(),
            "replacement" => Thing::Replacement(place.clone()).value(),
            "style" => match &own.style {
                Some(style) => Thing::Style(style.clone()).value(),
                None => Value::from(""),
            },
            "parent" => Thing::Range(place.clone()).value(),
            "application" => Thing::Application.value(),
            "clearformatting" => {
                drop(own);
                let mut own = place.0.search.borrow_mut();
                own.look.clear();
                own.style = None;
                Value::Empty
            }
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    pub(super) fn set_find(
        &mut self,
        place: &Place,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let locale = self.locale();
        if member == "style" {
            let style = self.style_id(value)?;
            place.0.search.borrow_mut().style = Some(style);
            return Ok(());
        }
        let mut own = place.0.search.borrow_mut();
        match member {
            "" | "text" => {
                own.text = value.to_text(locale)?.to_string();
                own.last = None;
            }
            "forward" => own.is_backward = !value.truth(locale)?,
            "wrap" => own.wrap = value.whole()?,
            "format" => own.uses_format = value.truth(locale)?,
            "matchcase" => own.matches_case = value.truth(locale)?,
            "matchwholeword" => own.is_word = value.truth(locale)?,
            "matchwildcards" => own.is_wild = value.truth(locale)?,
            "matchsoundslike" | "matchallwordforms" => {
                if value.truth(locale)? {
                    drop(own);
                    return Err(self.unsupported(SOUNDS));
                }
            }
            // Настройки восточных языков, их Word записывает в каждый макрос.
            "matchbyte"
            | "matchfuzzy"
            | "correcthangulendings"
            | "matchkashida"
            | "matchdiacritics"
            | "matchalefhamza"
            | "matchcontrol" => {}
            _ => return Err(Fault::MEMBER.about(member)),
        }
        Ok(())
    }

    pub(super) fn of_replacement(
        &mut self,
        place: &Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let mut own = place.0.search.borrow_mut();
        Ok(match member {
            "" | "text" => Value::from(own.with.as_str()),
            "font" => Thing::Font(FontOwner::Replacement(place.clone())).value(),
            "style" => match &own.new_style {
                Some(style) => Thing::Style(style.clone()).value(),
                None => Value::from(""),
            },
            "clearformatting" => {
                own.new_look.clear();
                own.new_style = None;
                Value::Empty
            }
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    pub(super) fn set_replacement(
        &mut self,
        place: &Place,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        match member {
            "" | "text" => {
                let with = self.text(value)?;
                place.0.search.borrow_mut().with = with;
            }
            "style" => {
                let style = self.style_id(value)?;
                place.0.search.borrow_mut().new_style = Some(style);
            }
            _ => return Err(Fault::MEMBER.about(member)),
        }
        Ok(())
    }

    fn seek(&mut self, place: &Place, given: &[Given]) -> Result<Value, Fault> {
        const NAMES: [&str; 15] = [
            "findtext",
            "matchcase",
            "matchwholeword",
            "matchwildcards",
            "matchsoundslike",
            "matchallwordforms",
            "forward",
            "wrap",
            "format",
            "replacewith",
            "replace",
            "matchkashida",
            "matchdiacritics",
            "matchalefhamza",
            "matchcontrol",
        ];
        let own = arranged(given, NAMES)?;
        for (name, value) in NAMES.iter().zip(&own).take(9) {
            if let Some(value) = present(value) {
                let name = if *name == "findtext" { "text" } else { name };
                self.set_find(place, name, value)?;
            }
        }
        if let Some(with) = text(&own[9], self.locale())? {
            place.0.search.borrow_mut().with = with;
        }
        truth(&own[14], self.locale())?;
        let mut search = place.0.search.borrow().clone();
        // Условия оформления действуют, только когда их включили.
        if !search.uses_format && !search.text.is_empty() {
            search.look.clear();
            search.style = None;
        }
        let has_found = match number(&own[10])?.unwrap_or(0) {
            2 => self.replace_all(place, &search)?,
            replace @ (0 | 1) => self.find_next(place, &search, replace == 1)?,
            _ => return Err(Fault::ARGUMENT),
        };
        place.0.search.borrow_mut().has_found = has_found;
        Ok(Value::Boolean(has_found))
    }

    /// Где искать: сначала здесь, потом, если искать по кругу, во всём тексте.
    fn regions(&self, span: Span, search: &Search) -> Vec<Span> {
        let model = self.model();
        let all = whole(model);
        let goes_on = span.is_caret() || search.last == Some(span);
        let first = match (goes_on, search.is_backward) {
            (false, _) => span,
            (true, false) => Span {
                start: after(model, span),
                ..all
            },
            (true, true) => Span {
                start: all.start,
                end: span.start,
                mark: false,
            },
        };
        match search.wrap {
            1 | 2 => vec![first, all],
            _ => vec![first],
        }
    }

    fn find_next(&mut self, place: &Place, search: &Search, replaces: bool) -> Result<bool, Fault> {
        let mut found = None;
        for region in self.regions(place.span(), search) {
            let hits = search.hits(self.model(), region, !search.is_backward)?;
            let hit = match search.is_backward {
                true => hits.into_iter().next_back(),
                false => hits.into_iter().next(),
            };
            if let Some(hit) = hit {
                found = Some(hit);
                break;
            }
        }
        let Some(hit) = found else {
            return Ok(false);
        };
        let mut span = hit.span;
        if replaces {
            span = self.exchange(search, &hit)?;
        }
        place.set(span);
        place.0.search.borrow_mut().last = Some(span);
        Ok(true)
    }

    fn replace_all(&mut self, place: &Place, search: &Search) -> Result<bool, Fault> {
        let span = place.span();
        let model = self.model();
        let region = match (span.is_caret(), search.wrap) {
            (_, 1 | 2) => whole(model),
            (true, _) if search.is_backward => Span {
                start: whole(model).start,
                end: span.start,
                mark: false,
            },
            (true, _) => Span {
                start: span.start,
                ..whole(model)
            },
            (false, _) => span,
        };
        let hits = search.hits(model, region, false)?;
        // С конца: места предыдущих вхождений правка не меняет.
        for hit in hits.iter().rev() {
            self.exchange(search, hit)?;
        }
        Ok(!hits.is_empty())
    }

    /// Заменяет найденное и возвращает место нового текста.
    fn exchange(&mut self, search: &Search, hit: &Hit) -> Result<Span, Fault> {
        let text = search.replacement(hit);
        let has_look = !search.new_look.is_empty() || search.new_style.is_some();
        // Пустая замена с оформлением меняет только его, как в Word.
        let keeps_text = text == hit.whole || (text.is_empty() && has_look);
        let mut span = hit.span;
        if !keeps_text {
            if hit.whole.contains(OBJECT) && !text.is_empty() {
                // Объект внутри найденного замена не уничтожает молча.
                return Err(self.unsupported(Phrase::new(
                    "в найденном тексте стоит рисунок, поле или сноска, замена удалила бы их",
                    "the found text holds a picture, field or note that the replacement would delete",
                )));
            }
            span = self.write(hit.span, &text)?;
        }
        for change in &search.new_look {
            let edit = self.model().set_format(&selection(span), change.clone());
            self.commit(edit)?;
        }
        if let Some(style) = &search.new_style {
            self.assign_style(span, style)?;
        }
        Ok(span)
    }
}
