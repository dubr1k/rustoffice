//! Сведения о документе: `BuiltInDocumentProperties` у всех программ одинаковы.

use ro_basic::Fault;
use ro_basic::value::Value;
use ro_commands::PropertyEdit;
use ro_writer::properties::Property;

/// Свойство по имени или по номеру из Office.
pub(crate) fn find(index: &Value) -> Result<Property, Fault> {
    let own = match index {
        Value::Text(name) => named(&name.to_lowercase()),
        _ => match index.whole()? {
            1 => Some(Property::Title),
            2 => Some(Property::Subject),
            3 => Some(Property::Author),
            4 => Some(Property::Keywords),
            5 => Some(Property::Description),
            7 => Some(Property::LastAuthor),
            18 => Some(Property::Category),
            20 => Some(Property::Manager),
            21 => Some(Property::Company),
            _ => None,
        },
    };
    own.ok_or(Fault::ARGUMENT)
}

fn named(name: &str) -> Option<Property> {
    Some(match name {
        "title" => Property::Title,
        "subject" => Property::Subject,
        "author" => Property::Author,
        "keywords" => Property::Keywords,
        "comments" => Property::Description,
        "category" => Property::Category,
        "manager" => Property::Manager,
        "company" => Property::Company,
        "last author" => Property::LastAuthor,
        _ => return None,
    })
}

pub(crate) fn edit(own: Property, value: String) -> PropertyEdit {
    let mut edit = PropertyEdit::default();
    let value = Some(value);
    match own {
        Property::Title => edit.title = value,
        Property::Subject => edit.subject = value,
        Property::Author => edit.author = value,
        Property::Keywords => edit.keywords = value,
        Property::Description => edit.description = value,
        Property::Category => edit.category = value,
        Property::Manager => edit.manager = value,
        Property::Company => edit.company = value,
        Property::LastAuthor => edit.last_author = value,
    }
    edit
}
