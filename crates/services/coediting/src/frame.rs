//! Запись сообщений байтами.

use rmp_serde::Serializer;
use rmp_serde::config::BytesMode;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Глубже этого сообщения самого протокола не бывают.
const MAX_DEPTH: usize = 16;

pub(crate) fn pack(message: &impl Serialize) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut output = Serializer::new(&mut bytes).with_bytes(BytesMode::ForceIterables);
    message.serialize(&mut output).ok()?;
    Some(bytes)
}

pub(crate) fn unpack<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    let mut input = rmp_serde::Deserializer::from_read_ref(bytes);
    input.set_max_depth(MAX_DEPTH);
    T::deserialize(&mut input).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FromHost, Right, Welcome};

    #[test]
    fn document_is_packed_as_bytes() {
        let welcome = FromHost::Welcome(Welcome {
            lane: 3,
            token: [7; 16],
            right: Right::Edit,
            last: 3,
            start: Some(vec![200; 10_000]),
        });
        let bytes = pack(&welcome).unwrap();
        assert!(bytes.len() < 10_100);
        assert_eq!(unpack(&bytes), Some(welcome));
        assert_eq!(unpack::<FromHost>(&bytes[..50]), None);
    }
}
