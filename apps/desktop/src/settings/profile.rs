//! Файл настроек может быть записан другой версией приложения.
//! После отката меняем только те поля, которые понимает текущая версия.
use std::fs;
use std::path::Path;

use ro_i18n::{Language, Localize};
use ro_storage::{Fingerprint, StorageError, read, replace, write_new};
use serde::Deserialize;
use serde_json::{Map, Value};

use super::{MAX_BYTES, Settings};

const FILE: &str = "settings.json";

/// Отдельное поле могло сменить тип. Не сбрасываем остальные параметры,
/// а непонятное подключение помощника или режим обновления не включаем.
fn decode(raw: &Value) -> Settings {
    if !raw.is_object() {
        return Settings::default();
    }
    if let Ok(known) = Settings::deserialize(raw) {
        return known;
    }
    let mut compatible = Map::new();
    if let Some(fields) = raw.as_object() {
        for (key, value) in fields {
            let one = Value::Object(Map::from_iter([(key.clone(), value.clone())]));
            if Settings::deserialize(&one).is_ok() {
                compatible.insert(key.clone(), value.clone());
            }
        }
    }
    Settings::deserialize(Value::Object(compatible)).unwrap_or_default()
}

impl Settings {
    pub fn load(folder: &Path) -> Self {
        read(&folder.join(FILE), MAX_BYTES)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .map(|raw| decode(&raw))
            .unwrap_or_default()
    }

    pub fn save(&self, folder: &Path, language: Language) -> Result<(), String> {
        let path = folder.join(FILE);
        let invalid = || {
            language
                .pick(
                    "Формат settings.json не распознан. Файл сохранён без изменений.",
                    "Unrecognized settings.json format. The file was left unchanged.",
                )
                .to_owned()
        };
        let reason = |e: StorageError| e.localize(language);
        let old = match read(&path, MAX_BYTES) {
            Ok(bytes) => Some(bytes),
            Err(StorageError::NotFound(_)) => None,
            Err(error) => return Err(reason(error)),
        };
        let Value::Object(mut output) = serde_json::to_value(self).map_err(|_| invalid())? else {
            return Err(invalid());
        };
        if let Some(bytes) = old.as_ref() {
            let original: Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
            let before = serde_json::to_value(decode(&original)).map_err(|_| invalid())?;
            let Value::Object(fields) = original else {
                return Err(invalid());
            };
            // Совпадение включает и неизвестные имена (None с обеих сторон).
            // Нетронутые поля сохраняем целиком, со всеми вложенными данными.
            for (key, value) in fields {
                if before.get(&key) == output.get(&key) {
                    output.insert(key, value);
                }
            }
        }
        let bytes = serde_json::to_vec_pretty(&output).map_err(|_| invalid())?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(language
                .pick(
                    "Настройки превышают предел 64 КиБ. Файл не изменён.",
                    "Settings exceed the 64 KiB limit. The file was left unchanged.",
                )
                .to_owned());
        }
        if let Some(old) = old {
            if old != bytes {
                replace(&path, &bytes, &Fingerprint::of(&old)).map_err(reason)?;
            }
        } else {
            fs::create_dir_all(folder).map_err(|error| error.to_string())?;
            write_new(&path, &bytes).map_err(reason)?;
        }
        Ok(())
    }
}
