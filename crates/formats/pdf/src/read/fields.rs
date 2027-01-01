//! Поля формы: дерево из каталога и места на страницах.

use std::collections::{HashMap, HashSet};

use hayro_interpret::hayro_syntax::object::{
    Array, Dict, MaybeRef, Name, Object, ObjectIdentifier, Rect, Stream, String as Text,
};
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::hayro_syntax::xref::XRef;
use hayro_interpret::kurbo;
use ro_i18n::Phrase;
use ro_pdf::{Field, FieldId, FieldKind, FieldOption, Widget};

use super::annotations::{quarters, resolved};
use super::geometry::{bounds, to_page};
use super::string::decode;
use crate::syntax::ObjectId;

/// Пределы дерева полей.
const MAX_LEVELS: usize = 32;
const MAX_FIELDS: usize = 100_000;
/// Признаки места, которого на экране не видно: скрытое и невидимое.
const UNSEEN: i32 = 2 | 32;

/// Признаки поля из стандарта.
pub(crate) mod flag {
    pub const READ_ONLY: i32 = 1;
    pub const REQUIRED: i32 = 1 << 1;
    pub const MULTILINE: i32 = 1 << 12;
    pub const PASSWORD: i32 = 1 << 13;
    pub const NO_OFF: i32 = 1 << 14;
    pub const RADIO: i32 = 1 << 15;
    pub const BUTTON: i32 = 1 << 16;
    pub const COMBO: i32 = 1 << 17;
    pub const EDIT: i32 = 1 << 18;
    pub const FILE: i32 = 1 << 20;
    pub const MULTIPLE: i32 = 1 << 21;
    pub const COMB: i32 = 1 << 24;
}

/// Поля и то, какому из них принадлежит каждый объект места.
#[derive(Default)]
pub(super) struct Form {
    pub fields: Vec<Field>,
    places: HashMap<ObjectId, (FieldId, Option<String>)>,
    pub notices: Vec<Phrase>,
}

/// Свойства, которые поле берёт у группы.
#[derive(Clone, Default)]
struct Group {
    name: String,
    kind: String,
    flags: i32,
    limit: Option<i32>,
    value: Option<Vec<String>>,
    options: Vec<FieldOption>,
    incomplete_options: bool,
}

pub(super) fn read(xref: &XRef, form: &Dict<'_>) -> Form {
    let mut output = Form::default();
    let Some(list) = form.get::<Array<'_>>("Fields") else {
        return output;
    };
    let mut reader = Reader {
        xref,
        output: &mut output,
        seen: HashSet::new(),
        lock: form.contains_key("XFA").then_some(Phrase::new(
            "форма XFA хранит вторую копию данных, которую программа не меняет",
            "an XFA form keeps a second copy of its data that the program does not change",
        )),
    };
    for id in references(&list) {
        reader.node(id, &Group::default(), 0);
    }
    if form.contains_key("XFA") && !output.fields.is_empty() {
        output.notices.push(Phrase::new(
            "Форма XFA показывается, но не заполняется",
            "The XFA form is shown but cannot be filled in",
        ));
    }
    let order = form.get::<Array<'_>>("CO");
    if order.is_some_and(|order| order.raw_iter().next().is_some()) {
        output.notices.push(Phrase::new(
            "Вычисляемые поля формы не пересчитываются: проверьте итоги после заполнения",
            "Calculated form fields are not updated: check the totals after filling in",
        ));
    }
    output
}

fn references(list: &Array<'_>) -> Vec<ObjectIdentifier> {
    let ids = list.raw_iter().filter_map(|item| match item {
        MaybeRef::Ref(id) => Some(ObjectIdentifier::new(id.obj_number, id.gen_number)),
        MaybeRef::NotRef(_) => None,
    });
    ids.collect()
}

struct Reader<'r> {
    xref: &'r XRef,
    output: &'r mut Form,
    seen: HashSet<ObjectId>,
    lock: Option<Phrase>,
}

impl Reader<'_> {
    fn node(&mut self, id: ObjectIdentifier, parent: &Group, level: usize) {
        let key = (id.obj_number, id.gen_number);
        if level > MAX_LEVELS || self.output.fields.len() >= MAX_FIELDS || !self.seen.insert(key) {
            return;
        }
        let Some(dict) = self.xref.get::<Dict<'_>>(id) else {
            return;
        };
        let group = parent.inside(&dict);
        let kids = dict.get::<Array<'_>>("Kids");
        let kids = kids.map(|list| references(&list)).unwrap_or_default();
        let has_name = |id: &ObjectIdentifier| {
            let kid = self.xref.get::<Dict<'_>>(*id);
            kid.is_some_and(|kid| kid.contains_key("T"))
        };
        if kids.iter().any(has_name) {
            for kid in kids {
                self.node(kid, &group, level + 1);
            }
            return;
        }
        let own = match kids.is_empty() {
            true => vec![id],
            false => kids,
        };
        self.field(key, &dict, group, &own);
    }

    fn field(
        &mut self,
        key: ObjectId,
        dict: &Dict<'_>,
        group: Group,
        widgets: &[ObjectIdentifier],
    ) {
        let kind = group.kind();
        let id = FieldId(self.output.fields.len() as u32 + 1);
        let mut options = group.options;
        let mut locked = self.lock;
        let mut value = group.value;
        if value.is_none()
            && dict.contains_key("I")
            && let FieldKind::Choice { is_multiple, .. } = kind
        {
            if !group.incomplete_options {
                value = indexed_selection(dict, &options, is_multiple);
            }
            if value.is_none() {
                let reason = Phrase::new(
                    "Не удалось однозначно определить выбор в списке формы. Список доступен только для чтения",
                    "The form selection is ambiguous. The list is read-only",
                );
                locked.get_or_insert(reason);
                if !self.output.notices.contains(&reason) {
                    self.output.notices.push(reason);
                }
            }
        }
        let mut value = value.unwrap_or_default();
        if matches!(kind, FieldKind::Check | FieldKind::Radio { .. }) {
            // Подписи кнопок идут в том же порядке, что и сами кнопки.
            let labels = std::mem::take(&mut options);
            let mut active = None;
            for (at, widget) in widgets.iter().enumerate() {
                let Some(dict) = self.xref.get::<Dict<'_>>(*widget) else {
                    continue;
                };
                let state = state(&dict);
                let shown = dict.get::<Name<'_>>("AS").map(|name| name_text(&name));
                if shown.is_some() && shown == state {
                    active.clone_from(&state);
                }
                if let Some(state) = &state
                    && !options.iter().any(|known| known.value == *state)
                {
                    let label = labels.get(at).map(|known| known.label.clone());
                    options.push(FieldOption {
                        value: state.clone(),
                        label: label.unwrap_or_else(|| state.clone()),
                    });
                }
                let place = (widget.obj_number, widget.gen_number);
                self.output.places.insert(place, (id, state));
            }
            value.retain(|value| value != "Off");
            if value.is_empty() {
                value.extend(active);
            }
        } else {
            for widget in widgets {
                let place = (widget.obj_number, widget.gen_number);
                self.output.places.insert(place, (id, None));
            }
        }
        let has_options = !options.is_empty();
        let hint = dict.get::<Text<'_>>("TU");
        self.output.fields.push(Field {
            id,
            name: group.name,
            hint: hint.map_or_else(String::new, |text| decode(text.as_bytes())),
            kind,
            options,
            value,
            is_required: group.flags & flag::REQUIRED != 0,
            locked: locked.or_else(|| lock(kind, group.flags, has_options)),
            origin: u16::try_from(key.1)
                .ok()
                .map(|generation| (key.0, generation)),
        });
    }
}

fn lock(kind: FieldKind, flags: i32, has_options: bool) -> Option<Phrase> {
    let is_text = matches!(kind, FieldKind::Text { .. });
    Some(match kind {
        FieldKind::Signature => Phrase::new(
            "подписи программа не создаёт",
            "the program does not create signatures",
        ),
        FieldKind::Button => Phrase::new(
            "кнопка запускает действие, действия файла не выполняются",
            "a button runs an action, actions in the file are not run",
        ),
        _ if flags & flag::READ_ONLY != 0 => Phrase::new(
            "автор формы запретил его менять",
            "the form author made it read-only",
        ),
        _ if is_text && flags & flag::PASSWORD != 0 => Phrase::new(
            "пароль остался бы в файле открытым текстом",
            "the password would stay in the file as plain text",
        ),
        _ if is_text && flags & flag::FILE != 0 => Phrase::new(
            "поле прикладывает файл, это не поддерживается",
            "the field attaches a file, which is not supported",
        ),
        FieldKind::Check | FieldKind::Radio { .. } if !has_options => Phrase::new(
            "в файле нет рисунка включённой кнопки",
            "the file has no picture of the button that is on",
        ),
        _ => return None,
    })
}

impl Group {
    fn inside(&self, dict: &Dict<'_>) -> Self {
        let mut output = self.clone();
        if let Some(name) = dict.get::<Text<'_>>("T") {
            if !output.name.is_empty() {
                output.name.push('.');
            }
            output.name.push_str(&decode(name.as_bytes()));
        }
        if let Some(kind) = dict.get::<Name<'_>>("FT") {
            output.kind = kind.as_str().to_owned();
        }
        output.flags = dict.get::<i32>("Ff").unwrap_or(output.flags);
        output.limit = dict.get::<i32>("MaxLen").or(output.limit);
        if let Some(value) = dict.get::<Object<'_>>("V") {
            output.value = Some(values(value));
        }
        if let Some(list) = dict.get::<Array<'_>>("Opt") {
            output.options = list.iter::<Object<'_>>().filter_map(option).collect();
            output.incomplete_options = list.raw_iter().count() != output.options.len();
        }
        output
    }

    fn kind(&self) -> FieldKind {
        let has = |flag: i32| self.flags & flag != 0;
        match self.kind.as_str() {
            "Tx" => FieldKind::Text {
                is_multiline: has(flag::MULTILINE),
                limit: self.limit.and_then(|limit| usize::try_from(limit).ok()),
            },
            "Btn" if has(flag::BUTTON) => FieldKind::Button,
            "Btn" if has(flag::RADIO) => FieldKind::Radio {
                can_clear: !has(flag::NO_OFF),
            },
            "Btn" => FieldKind::Check,
            "Ch" => FieldKind::Choice {
                is_list: !has(flag::COMBO),
                can_type: has(flag::COMBO) && has(flag::EDIT),
                is_multiple: has(flag::MULTIPLE) && !has(flag::COMBO),
            },
            // Поле неизвестного вида только сохраняется, как и подпись.
            _ => FieldKind::Signature,
        }
    }
}

/// Некоторые формы хранят выбор только в /I. Указанное /V (в том
/// числе пустое) всегда важнее: у списка могли остаться старые индексы.
/// Не угадываем выбор по части повреждённого массива или по сдвинутым /Opt.
fn indexed_selection(
    dict: &Dict<'_>,
    options: &[FieldOption],
    multiple: bool,
) -> Option<Vec<String>> {
    let list = dict.get::<Array<'_>>("I")?;
    let count = list.raw_iter().count();
    if (!multiple && count > 1) || count > options.len() {
        return None;
    }
    // В модели выбор адресуется значением. Одинаковые значения с
    // разными подписями после записи указали бы на первый вариант.
    let mut values = HashSet::new();
    if options.iter().any(|option| !values.insert(&option.value)) {
        return None;
    }
    let mut last = None;
    let mut output = Vec::new();
    for item in list.iter::<i32>() {
        let index = usize::try_from(item).ok()?;
        if last.is_some_and(|last| index <= last) {
            return None;
        }
        let selected = &options.get(index)?.value;
        if selected.is_empty() {
            return None;
        }
        output.push(selected.clone());
        last = Some(index);
    }
    (output.len() == count).then_some(output)
}

fn values(value: Object<'_>) -> Vec<String> {
    let mut output = match value {
        Object::Array(list) => {
            let parts = list.iter::<Object<'_>>().filter_map(Object::into_string);
            parts.map(|text| decode(text.as_bytes())).collect()
        }
        Object::String(text) => vec![decode(text.as_bytes())],
        Object::Name(name) => vec![name_text(&name)],
        // Длинный текст хранится потоком.
        Object::Stream(stream) => stream
            .decoded()
            .map_or_else(|_| Vec::new(), |bytes| vec![decode(&bytes)]),
        _ => Vec::new(),
    };
    output.retain(|part| !part.is_empty());
    output
}

fn option(object: Object<'_>) -> Option<FieldOption> {
    let same = |text: String| FieldOption {
        label: text.clone(),
        value: text,
    };
    match object {
        Object::String(text) => Some(same(decode(text.as_bytes()))),
        Object::Array(pair) => {
            let parts = pair.iter::<Object<'_>>().filter_map(Object::into_string);
            let mut parts = parts.map(|text| decode(text.as_bytes()));
            let value = parts.next()?;
            Some(match parts.next() {
                Some(label) => FieldOption { value, label },
                None => same(value),
            })
        }
        _ => None,
    }
}

/// Имя объекта текстом. Имена не в UTF-8 читаются побайтно.
pub(crate) fn name_text(name: &Name<'_>) -> String {
    let bytes = name.as_ref();
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|byte| char::from(*byte)).collect(),
    }
}

/// Имя включённого состояния кнопки.
fn state(widget: &Dict<'_>) -> Option<String> {
    let looks = widget.get::<Dict<'_>>("AP")?;
    let states = looks.get::<Dict<'_>>("N")?;
    // Рисунок-поток тоже читается как словарь, но состояний в нём нет.
    if looks.get::<Stream<'_>>("N").is_some() {
        return None;
    }
    let mut names = states.keys().map(|name| name_text(&name));
    names.find(|name| name != "Off")
}

/// Встроенные и повреждённые места полей не всегда обнаруживаются в
/// каталоге формы. Их перенос без каталога тоже небезопасен.
pub(super) fn has_widget(page: &Page<'_>) -> bool {
    let Some(list) = page.raw().get::<Array<'_>>("Annots") else {
        return false;
    };
    resolved(&list).flatten().any(|dict| {
        dict.get::<Name<'_>>("Subtype")
            .is_some_and(|kind| kind.as_str() == "Widget")
    })
}

impl Form {
    /// Места полей на странице.
    pub fn widgets(&self, page: &Page<'_>) -> Vec<Widget> {
        if self.places.is_empty() {
            return Vec::new();
        }
        let Some(list) = page.raw().get::<Array<'_>>("Annots") else {
            return Vec::new();
        };
        let transform = to_page(page);
        let mut output = Vec::new();
        for (raw, dict) in list.raw_iter().zip(resolved(&list)) {
            let (MaybeRef::Ref(id), Some(dict)) = (raw, dict) else {
                continue;
            };
            let Some((field, state)) = self.places.get(&(id.obj_number, id.gen_number)) else {
                continue;
            };
            let Some(rect) = dict.get::<Rect>("Rect") else {
                continue;
            };
            let look = dict.get::<Dict<'_>>("MK");
            let angle = look.and_then(|look| look.get::<i32>("R")).unwrap_or(0);
            let flags = dict.get::<i32>("F").unwrap_or(0);
            output.push(Widget {
                field: *field,
                state: state.clone(),
                rect: bounds(
                    transform,
                    kurbo::Rect::new(rect.x0, rect.y0, rect.x1, rect.y1),
                ),
                turns: quarters(transform, angle).0,
                is_shown: flags & UNSEEN == 0,
                origin: u16::try_from(id.gen_number)
                    .ok()
                    .map(|generation| (id.obj_number, generation)),
            });
        }
        output
    }
}
