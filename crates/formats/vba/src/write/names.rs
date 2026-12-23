//! Поток `PROJECTwm`: имена модулей в кодировке проекта и в Юникоде.

use ro_codecs::charset::Charset;
use ro_compound::Storage;
use ro_macros::Project;

use super::NAMES;
use super::listing::wide;

pub fn write(root: &mut Storage, project: &Project, charset: Charset) {
    let mut output = Vec::new();
    for module in &project.modules {
        output.extend(charset.encode(&module.name).0);
        output.push(0);
        output.extend(wide(&module.name));
        output.extend([0; 2]);
    }
    output.extend([0; 2]);
    root.set_stream(NAMES, output);
}
