//! Абзацы: оформление, табуляция и списки.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;
use ro_writer::{
    LayoutEdit, LineSpacing, ListEdit, ListPreset, PageRule, ParagraphFormat, ParagraphId,
    StyleChange, WriterTransaction,
};

use super::Word;
use super::font::{MIXED, common};
use super::place::{paragraph, touched};
use super::styles::{aligned, alignment};
use super::thing::{FormatOwner, Place, Thing, Unit};
use super::write::selection;
use crate::given::{arranged, given as present, needed, nothing, number, place, whole};

const SHADING: Phrase = Phrase::new(
    "заливка и рамки абзацев пока не поддерживаются",
    "paragraph shading and borders are not supported yet",
);

const UNITS: Phrase = Phrase::new(
    "уровень структуры задаётся стилем заголовка, а отступы — в пунктах",
    "the outline level comes from a heading style, and indents are set in points",
);

fn points(own: Option<i32>) -> Value {
    Value::Single(own.unwrap_or(0) as f32 / 20.0)
}

fn flag(own: bool) -> Value {
    Value::Long(if own { -1 } else { 0 })
}

/// Правило и значение интервала в пунктах, как их показывает Word.
fn spacing(own: Option<LineSpacing>) -> (i32, f64) {
    match own.unwrap_or(LineSpacing::Multiple(240)) {
        LineSpacing::Multiple(240) => (0, 12.0),
        LineSpacing::Multiple(360) => (1, 18.0),
        LineSpacing::Multiple(480) => (2, 24.0),
        LineSpacing::Multiple(own) => (5, f64::from(own) / 20.0),
        LineSpacing::AtLeast(own) => (3, f64::from(own) / 20.0),
        LineSpacing::Exact(own) => (4, f64::from(own) / 20.0),
    }
}

impl Word {
    fn twips(&self, value: &Value) -> Result<i32, Fault> {
        let own = self.number(value)? * 20.0;
        match own.abs() <= 31_680.0 {
            true => Ok(own.round() as i32),
            false => Err(Fault::ARGUMENT),
        }
    }

    fn paragraph_formats(&self, owner: &FormatOwner) -> Result<Vec<ParagraphFormat>, Fault> {
        let model = self.model();
        Ok(match owner {
            FormatOwner::Text(place) => {
                let own = model.paragraphs()[touched(model, place.span())].iter();
                own.map(|own| model.paragraph_format(own)).collect()
            }
            FormatOwner::Style(id) => {
                let style = model.style(id).ok_or(Fault::OBJECT)?;
                vec![style.paragraph.over(&model.style_base.paragraph)]
            }
        })
    }

    pub(super) fn of_format(
        &mut self,
        owner: &FormatOwner,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let all = self.paragraph_formats(owner)?;
        let mixed = |own: Option<Value>| Ok(own.unwrap_or(Value::Long(MIXED)));
        let rule = |rule: PageRule| {
            let own = common(&all, |own| rule.enabled(own));
            mixed(own.map(flag))
        };
        match member {
            "alignment" => mixed(
                common(&all, |own| own.alignment.unwrap_or_default())
                    .map(|own| Value::Long(aligned(own))),
            ),
            "spacebefore" => mixed(common(&all, |own| own.space_before).map(points)),
            "spaceafter" => mixed(common(&all, |own| own.space_after).map(points)),
            "leftindent" => mixed(common(&all, |own| own.indent_start).map(points)),
            "rightindent" => mixed(common(&all, |own| own.indent_end).map(points)),
            "firstlineindent" => mixed(common(&all, |own| own.indent_first).map(points)),
            "linespacing" => {
                mixed(common(&all, |own| own.line).map(|own| Value::Single(spacing(own).1 as f32)))
            }
            "linespacingrule" => {
                mixed(common(&all, |own| own.line).map(|own| Value::Long(spacing(own).0)))
            }
            "keepwithnext" => rule(PageRule::KeepNext),
            "keeptogether" => rule(PageRule::KeepLines),
            "pagebreakbefore" => rule(PageRule::BreakBefore),
            "widowcontrol" => rule(PageRule::WidowControl),
            "spacebeforeauto"
            | "spaceafterauto"
            | "nolinenumber"
            | "mirrorindents"
            | "spacebetweensamestyle" => Ok(Value::Long(0)),
            "hyphenation" => Ok(Value::Long(-1)),
            "outlinelevel" => {
                let level = match owner {
                    FormatOwner::Text(place) => {
                        let model = self.model();
                        let own = &model.paragraphs()[touched(model, place.span())];
                        common(own, |own| model.heading_level(own))
                    }
                    FormatOwner::Style(id) => self.model().style(id).map(|own| own.heading),
                };
                // Обычный текст — десятый уровень.
                mixed(level.map(|own| Value::Long(i32::from(own.unwrap_or(10)))))
            }
            "tabstops" => Ok(Thing::TabStops(owner.clone()).value()),
            "style" => match owner {
                FormatOwner::Text(place) => Ok(match self.style_of(place.span()) {
                    Some(own) => Thing::Style(own).value(),
                    None => Value::Empty,
                }),
                FormatOwner::Style(id) => Ok(Thing::Style(id.clone()).value()),
            },
            "space1" | "space15" | "space2" => {
                let line = LineSpacing::Multiple(match member {
                    "space1" => 240,
                    "space15" => 360,
                    _ => 480,
                });
                self.lay_out(owner, LayoutEdit::Line(line))?;
                Ok(Value::Empty)
            }
            "openup" | "closeup" => {
                let own = if member == "openup" { 240 } else { 0 };
                self.lay_out(owner, LayoutEdit::Before(own))?;
                Ok(Value::Empty)
            }
            "reset" => {
                self.plain_format(owner)?;
                Ok(Value::Empty)
            }
            "duplicate" => Ok(Thing::ParagraphFormat(owner.clone()).value()),
            "shading" | "borders" => Err(self.unsupported(SHADING)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Убирает прямое оформление абзацев, стиль остаётся.
    fn plain_format(&mut self, owner: &FormatOwner) -> Result<(), Fault> {
        let FormatOwner::Text(place) = owner else {
            return Err(Fault::MEMBER.about("reset"));
        };
        let model = self.model();
        let own = model.paragraphs()[touched(model, place.span())].iter();
        let operations = own
            .filter(|own| own.format != ParagraphFormat::default() && !own.format.custom_tabs)
            .map(|own| ro_writer::Operation::ParagraphLayout(own.id, Box::default()))
            .collect();
        let label = Phrase::new("Оформление", "Formatting");
        self.commit(Ok(WriterTransaction::new(label, operations)))
    }

    fn lay_out(&mut self, owner: &FormatOwner, change: LayoutEdit) -> Result<(), Fault> {
        let model = self.model();
        let edit = match owner {
            FormatOwner::Text(place) => model.layout_edit(&selection(place.span()), &change),
            FormatOwner::Style(id) => model.change_style(id, &[StyleChange::Layout(change)]),
        };
        self.commit(edit)
    }

    pub(super) fn set_format(
        &mut self,
        owner: &FormatOwner,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let rule = match member {
            "keepwithnext" => Some(PageRule::KeepNext),
            "keeptogether" => Some(PageRule::KeepLines),
            "pagebreakbefore" => Some(PageRule::BreakBefore),
            "widowcontrol" => Some(PageRule::WidowControl),
            _ => None,
        };
        if let Some(rule) = rule {
            let is_on = self.truth(value)?;
            let edit = match owner {
                FormatOwner::Text(place) => {
                    let own = selection(place.span());
                    self.model().set_page_rule(&own, rule, is_on)
                }
                FormatOwner::Style(id) => {
                    let change = StyleChange::Rule(rule, is_on);
                    self.model().change_style(id, &[change])
                }
            };
            return self.commit(edit);
        }
        let change = match member {
            "alignment" => {
                let own = alignment(value)?;
                let edit = match owner {
                    FormatOwner::Text(place) => {
                        self.model().set_alignment(&selection(place.span()), own)
                    }
                    FormatOwner::Style(id) => {
                        self.model().change_style(id, &[StyleChange::Align(own)])
                    }
                };
                return self.commit(edit);
            }
            "spacebefore" => LayoutEdit::Before(self.twips(value)?),
            "spaceafter" => LayoutEdit::After(self.twips(value)?),
            "leftindent" => LayoutEdit::Left(self.twips(value)?),
            "rightindent" => LayoutEdit::Right(self.twips(value)?),
            "firstlineindent" => LayoutEdit::First(self.twips(value)?),
            "linespacing" => {
                let own = self.twips(value)?;
                let all = self.paragraph_formats(owner)?;
                LayoutEdit::Line(match all.first().and_then(|own| own.line) {
                    Some(LineSpacing::Exact(_)) => LineSpacing::Exact(own),
                    Some(LineSpacing::AtLeast(_)) => LineSpacing::AtLeast(own),
                    _ => LineSpacing::Multiple(own),
                })
            }
            "linespacingrule" => {
                let all = self.paragraph_formats(owner)?;
                let line = all.first().and_then(|own| own.line);
                let own = (spacing(line).1 * 20.0).round() as i32;
                LayoutEdit::Line(match value.whole()? {
                    0 => LineSpacing::Multiple(240),
                    1 => LineSpacing::Multiple(360),
                    2 => LineSpacing::Multiple(480),
                    3 => LineSpacing::AtLeast(own),
                    4 => LineSpacing::Exact(own),
                    5 => LineSpacing::Multiple(own),
                    _ => return Err(Fault::ARGUMENT),
                })
            }
            "style" => {
                let FormatOwner::Text(place) = owner else {
                    return Err(Fault::MEMBER.about(member));
                };
                let (span, id) = (place.span(), self.style_id(value)?);
                return self.assign_style(span, &id);
            }
            // Их Word записывает в каждый макрос с обычными значениями.
            "outlinelevel"
            | "characterunitleftindent"
            | "characterunitrightindent"
            | "characterunitfirstlineindent"
            | "lineunitbefore"
            | "lineunitafter" => {
                let usual = if member == "outlinelevel" { 10.0 } else { 0.0 };
                return match self.number(value)? == usual {
                    true => Ok(()),
                    false => Err(self.unsupported(UNITS)),
                };
            }
            "spacebeforeauto"
            | "spaceafterauto"
            | "nolinenumber"
            | "hyphenation"
            | "mirrorindents"
            | "textboxtightwrap"
            | "collapsedbydefault"
            | "autoadjustrightindent"
            | "disablelineheightgrid"
            | "fareastlinebreakcontrol"
            | "wordwrap"
            | "hangingpunctuation"
            | "halfwidthpunctuationontopofline"
            | "addspacebetweenfareastandalpha"
            | "addspacebetweenfareastanddigit"
            | "baselinealignment"
            | "readingorder" => return Ok(()),
            _ => return Err(Fault::MEMBER.about(member)),
        };
        self.lay_out(owner, change)
    }

    pub(super) fn of_tabs(
        &mut self,
        owner: &FormatOwner,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        use ro_writer::{TabKind, TabLeader, TabStop};
        match member {
            "count" => {
                let all = self.paragraph_formats(owner)?;
                Ok(Value::count(
                    all.first().map_or(0, |own| own.stops().count()),
                ))
            }
            "clearall" => {
                self.lay_out(owner, LayoutEdit::Tabs(Vec::new()))?;
                Ok(Value::Empty)
            }
            "add" => {
                let [at, kind, leader] = arranged(given, ["position", "alignment", "leader"])?;
                let stop = TabStop {
                    at: self.twips(needed(present(&at))?)?,
                    kind: match whole(&kind)?.unwrap_or(0) {
                        0 => TabKind::Left,
                        1 => TabKind::Center,
                        2 => TabKind::Right,
                        3 => TabKind::Decimal,
                        _ => return Err(Fault::ARGUMENT),
                    },
                    leader: match whole(&leader)?.unwrap_or(0) {
                        0 => TabLeader::None,
                        1 => TabLeader::Dots,
                        2 => TabLeader::Hyphens,
                        3 | 4 => TabLeader::Line,
                        _ => return Err(Fault::ARGUMENT),
                    },
                };
                self.lay_out(owner, LayoutEdit::SetTab(stop))?;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_list(
        &mut self,
        own: &Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let model = self.model();
        let near = model.paragraph(own.span().start.paragraph);
        let near = near.map_err(|error| self.wrong(&error))?;
        let mark = near.list.as_ref();
        let edit = |own: &mut Self, place: &Place, edit: ListEdit| {
            let edit = own.model().edit_list(&selection(place.span()), &edit);
            own.commit(edit).map(|()| Value::Empty)
        };
        match member {
            "liststring" => Ok(Value::from(mark.map_or("", |own| own.label.as_str()))),
            "listvalue" => Ok(Value::Long(
                model.list_number(near).map_or(0, |own| own as i32),
            )),
            "listlevelnumber" => Ok(Value::Long(
                mark.map_or(1, |own| i32::from(own.level) + 1),
            )),
            "listtype" => Ok(Value::Long(match (mark, model.is_numbered(near)) {
                (None, _) => 0,
                (Some(_), false) => 2,
                (Some(_), true) => 3,
            })),
            "applybulletdefault" | "applynumberdefault" | "applyoutlinenumberdefault" => {
                arranged(given, ["defaultlistbehavior"])?;
                let is_same = mark.is_some()
                    && model.is_numbered(near) != (member == "applybulletdefault");
                // Повторный вызов убирает список, как кнопка на панели.
                if is_same && member != "applyoutlinenumberdefault" {
                    return self.of_list(own, "removenumbers", &[]);
                }
                let preset = match member {
                    "applybulletdefault" => ListPreset::Bullets,
                    "applynumberdefault" => ListPreset::Numbers,
                    _ => ListPreset::Outline,
                };
                edit(self, own, ListEdit::Set(preset))
            }
            "removenumbers" => {
                arranged(given, ["numbertype"])?;
                let edit = model.set_list(&selection(own.span()), None);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "listindent" => edit(self, own, ListEdit::Shift(1)),
            "listoutdent" => edit(self, own, ListEdit::Shift(-1)),
            "applylisttemplate" | "applylisttemplatewithlevel" | "listtemplate" | "list" => {
                Err(self.unsupported(Phrase::new(
                    "шаблоны списков макросу недоступны. Используйте ApplyBulletDefault или ApplyNumberDefault",
                    "list templates are not available to macros. Use ApplyBulletDefault or ApplyNumberDefault",
                )))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn paragraph_place(&mut self, id: ParagraphId) -> Result<Place, Fault> {
        let own = self.model().paragraph(id).map(paragraph);
        let own = own.map_err(|_| self.gone())?;
        Ok(self.keep(own))
    }

    pub(super) fn of_paragraph(
        &mut self,
        id: ParagraphId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let own = self.paragraph_place(id)?;
        let neighbour = |own: &Self, step: i64| -> Result<Value, Fault> {
            let at = own.model().index_of(id).map_err(|_| own.gone())?;
            let at = usize::try_from(at as i64 + step).ok();
            let next = at.and_then(|at| own.model().paragraphs().get(at));
            Ok(next.map_or(Value::NOTHING, |own| Thing::Paragraph(own.id).value()))
        };
        match member {
            "range" => Ok(Thing::Range(own).value()),
            "next" | "previous" => {
                let [count] = arranged(given, ["count"])?;
                let count = whole(&count)?.unwrap_or(1).clamp(0, 1 << 30);
                neighbour(self, if member == "next" { count } else { -count })
            }
            "format" => Ok(Thing::ParagraphFormat(FormatOwner::Text(own)).value()),
            "indent" | "outdent" => {
                let left = self.of_format(&FormatOwner::Text(own.clone()), "leftindent", &[])?;
                let step = if member == "indent" { 35.4 } else { -35.4 };
                let left = (left.number()? + step).max(0.0);
                self.set_format(&FormatOwner::Text(own), "leftindent", &Value::Double(left))?;
                Ok(Value::Empty)
            }
            "parent" | "application" | "style" => self.of_range(&own, member, given),
            _ => self.of_format(&FormatOwner::Text(own), member, given),
        }
    }

    pub(super) fn set_paragraph(
        &mut self,
        id: ParagraphId,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let own = self.paragraph_place(id)?;
        self.set_format(&FormatOwner::Text(own), member, value)
    }

    /// `Paragraphs`, `Words`, `Characters`, `Sentences`.
    pub(super) fn of_pieces(
        &mut self,
        own: &Place,
        unit: Unit,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let span = own.span();
        let range = touched(self.model(), span);
        let is_paragraph = unit == Unit::Paragraph;
        match member {
            "count" if is_paragraph => Ok(Value::count(range.count())),
            "count" => {
                let all = super::place::pieces(self.model(), span, unit)?;
                Ok(Value::count(all.len()))
            }
            "" | "item" | "first" | "last" => {
                let index = match member {
                    "first" => Some(0),
                    "last" => None,
                    _ => {
                        let [index] = arranged(given, ["index"])?;
                        let index = needed(present(&index))?;
                        if is_paragraph {
                            let count = range.clone().count();
                            Some(place(index, count)?)
                        } else {
                            Some(place(index, usize::MAX)?)
                        }
                    }
                };
                if is_paragraph {
                    let at = index.map_or(*range.end(), |index| range.start() + index);
                    let own = self.model().paragraphs().get(at).ok_or(Fault::SUBSCRIPT)?;
                    return Ok(Thing::Paragraph(own.id).value());
                }
                let all = super::place::pieces(self.model(), span, unit)?;
                let own = match index {
                    Some(index) => all.get(index),
                    None => all.last(),
                };
                let own = *own.ok_or(Fault::SUBSCRIPT)?;
                Ok(Thing::Range(self.keep(own)).value())
            }
            "add" if is_paragraph => {
                let [at] = arranged(given, ["range"])?;
                let at = match present(&at) {
                    Some(at) => self.place_of(at)?.span().start,
                    None => super::place::end(self.model()),
                };
                let new = self.write(super::thing::Span::caret(at), "\r")?;
                Ok(Thing::Paragraph(new.end.paragraph).value())
            }
            // Оформление всех абзацев сразу.
            _ if is_paragraph => match member {
                "format" => Ok(Thing::ParagraphFormat(FormatOwner::Text(own.clone())).value()),
                _ => self.of_format(&FormatOwner::Text(own.clone()), member, given),
            },
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Число из аргумента, по умолчанию один шаг.
    pub(super) fn count(&self, value: &Value) -> Result<i64, Fault> {
        Ok(number(value, self.locale())?.map_or(1, |own| own as i64))
    }
}
