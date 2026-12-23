//! Форма: папка с описанием окна и элементов (MS-OFORMS).

mod block;
mod control;
mod look;
mod sites;

use ro_codecs::charset::Charset;
use ro_compound::Storage;
use ro_macros::Form;

/// Описание окна от редактора: заголовок и размеры.
const FRAME: &str = "\u{3}VBFrame";

/// Читает форму из папки модуля. Что не разобралось, отмечается признаком.
pub fn read(designer: &Storage, charset: Charset) -> Form {
    let mut form = Form::default();
    match sites::read(designer, 0) {
        Some(own) => {
            form.caption = own.caption;
            [form.width, form.height] = own.size;
            form.background = own.background;
            form.controls = own.controls;
            form.is_damaged = own.is_damaged;
        }
        None => form.is_damaged = true,
    }
    if let Some(bytes) = designer.stream(FRAME) {
        frame(&charset.decode(bytes).0, &mut form);
    }
    form
}

/// Строки вида `Caption = "Имя"`. Размеры здесь в двадцатых долях пункта.
fn frame(text: &str, form: &mut Form) {
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        // Пояснение после числа отделено апострофом.
        let number = value.split('\'').next().unwrap_or_default().trim();
        let points = number.parse::<f64>().ok().map(|own| own / 20.0);
        match (key.trim(), points) {
            ("Caption", _) => {
                let text = value
                    .strip_prefix('"')
                    .and_then(|own| own.strip_suffix('"'));
                form.caption = text.unwrap_or(value).replace("\"\"", "\"");
            }
            ("ClientWidth", Some(width)) => form.width = width,
            ("ClientHeight", Some(height)) => form.height = height,
            _ => {}
        }
    }
}
