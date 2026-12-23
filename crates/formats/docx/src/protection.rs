//! Ограничение правки в настройках документа.

use ro_codecs::base64;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_writer::{Algorithm, Lock, Owner, Protection, ProtectionMode};

use crate::read::{attribute, is_on};

pub(crate) const NAME: &str = "documentProtection";

const MODES: [(ProtectionMode, &str); 4] = [
    (ProtectionMode::ReadOnly, "readOnly"),
    (ProtectionMode::Comments, "comments"),
    (ProtectionMode::TrackedChanges, "trackedChanges"),
    (ProtectionMode::Forms, "forms"),
];

/// Действующее ограничение. Выключенное не показывается, но остаётся в файле.
pub(crate) fn read(tree: &XmlTree) -> Option<Protection> {
    let node = tree.child(tree.root(), ns::WORD, NAME)?;
    let enforced = attribute(tree, node, "enforcement");
    if enforced.is_none() || !is_on(enforced.as_deref()) {
        return None;
    }
    let edit = attribute(tree, node, "edit")?;
    let (mode, _) = MODES.iter().find(|(_, name)| *name == edit)?;
    Some(Protection {
        mode: *mode,
        lock: lock(tree, node),
    })
}

fn lock(tree: &XmlTree, node: NodeId) -> Option<Lock> {
    let get = |name: &str| attribute(tree, node, name).filter(|value| !value.is_empty());
    let (hash, salt, spins, algorithm) = match get("hashValue") {
        Some(hash) => {
            let name = get("algorithmName").unwrap_or_default();
            let algorithm = Algorithm::from_name(&name);
            (hash, get("saltValue"), get("spinCount"), algorithm)
        }
        None => {
            let sid = get("cryptAlgorithmSid").and_then(|sid| sid.parse().ok());
            let algorithm = sid.map_or(Algorithm::Unknown, Algorithm::from_sid);
            (get("hash")?, get("salt"), get("cryptSpinCount"), algorithm)
        }
    };
    let hash = base64::decode(&hash);
    let salt = base64::decode(&salt.unwrap_or_default());
    let spins = spins.map_or(Some(0), |spins| spins.parse().ok());
    let known = hash.zip(salt).zip(spins);
    // Нечитаемый пароль остаётся паролем: снять такое ограничение нельзя.
    let algorithm = known.as_ref().map_or(Algorithm::Unknown, |_| algorithm);
    let ((hash, salt), spins) = known.unwrap_or_default();
    Some(Lock {
        owner: Owner::Word,
        algorithm,
        spins,
        salt,
        hash,
    })
}

/// Элемент настроек. `prefix` — префикс пространства Word с двоеточием, пустой,
/// если оно объявлено без префикса: атрибутам тогда нужен свой.
pub(crate) fn element(protection: &Protection, prefix: &str) -> String {
    let (own, declared) = match prefix {
        "" => ("w:", format!(" xmlns:w=\"{}\"", ns::WORD)),
        prefix => (prefix, String::new()),
    };
    let mode = MODES.iter().find(|(mode, _)| *mode == protection.mode);
    let mode = mode.map_or("readOnly", |(_, name)| name);
    let mut xml = format!("<{own}{NAME}{declared} {own}edit=\"{mode}\" {own}enforcement=\"1\"");
    if let Some((lock, sid)) = protection
        .lock
        .as_ref()
        .and_then(|lock| Some((lock, lock.algorithm.sid()?)))
    {
        let encoded = |bytes: &[u8]| {
            let mut text = String::new();
            base64::encode(bytes, &mut text);
            text
        };
        xml.push_str(&format!(
            " {own}cryptProviderType=\"rsaAES\" {own}cryptAlgorithmClass=\"hash\" {own}cryptAlgorithmType=\"typeAny\" {own}cryptAlgorithmSid=\"{sid}\" {own}cryptSpinCount=\"{}\" {own}hash=\"{}\" {own}salt=\"{}\"",
            lock.spins,
            encoded(&lock.hash),
            encoded(&lock.salt),
        ));
    }
    xml.push_str("/>");
    xml
}
