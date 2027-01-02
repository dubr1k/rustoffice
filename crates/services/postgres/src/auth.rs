//! Вход: SCRAM-SHA-256, MD5 и открытый пароль в закрытом канале.

use hmac::{Hmac, KeyInit, Mac};
use md5::Md5;
use ro_codecs::base64;
use sha2::{Digest, Sha256};

use crate::{Failure, Login};

/// Сервер сам назначает число повторов. Больше — попытка занять процессор.
const MAX_ROUNDS: u32 = 1_000_000;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|own| format!("{own:02x}")).collect()
}

/// `md5(md5(пароль + имя) + соль)`.
pub(crate) fn md5_answer(login: &Login, salt: &[u8]) -> String {
    let inner = Md5::digest(format!("{}{}", login.password, login.user));
    let mut outer = hex(&inner).into_bytes();
    outer.extend_from_slice(salt);
    format!("md5{}", hex(&Md5::digest(outer)))
}

fn sign(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    // Ключ HMAC бывает любой длины, поэтому ошибки здесь нет.
    let mut mac = match Hmac::<Sha256>::new_from_slice(key) {
        Ok(mac) => mac,
        Err(_) => return [0; 32],
    };
    for part in parts {
        mac.update(part);
    }
    mac.finalize().into_bytes().into()
}

fn mixed(a: [u8; 32], b: [u8; 32]) -> [u8; 32] {
    std::array::from_fn(|at| a[at] ^ b[at])
}

fn salted(password: &[u8], salt: &[u8], rounds: u32) -> [u8; 32] {
    let mut last = sign(password, &[salt, &1u32.to_be_bytes()]);
    let mut output = last;
    for _ in 1..rounds {
        last = sign(password, &[&last]);
        output = mixed(output, last);
    }
    output
}

fn encoded(bytes: &[u8]) -> String {
    let mut output = String::new();
    base64::encode(bytes, &mut output);
    output
}

/// Обмен SCRAM-SHA-256. Сервер в конце доказывает, что тоже знает пароль.
pub(crate) struct Scram {
    nonce: String,
    first: String,
    expected: Option<[u8; 32]>,
}

impl Scram {
    pub fn new() -> Result<Self, Failure> {
        let mut bytes = [0; 18];
        getrandom::fill(&mut bytes).map_err(|_| Failure::Protocol)?;
        Ok(Self::with_nonce(encoded(&bytes)))
    }

    fn with_nonce(nonce: String) -> Self {
        Self {
            // Имя пользователя сервер берёт из начала сеанса.
            first: format!("n=,r={nonce}"),
            nonce,
            expected: None,
        }
    }

    pub fn start(&self) -> String {
        format!("n,,{}", self.first)
    }

    pub fn answer(&mut self, server: &str, password: &str) -> Result<String, Failure> {
        let part = |name: &str| {
            server
                .split(',')
                .find_map(|own| own.strip_prefix(name))
                .ok_or(Failure::Protocol)
        };
        let nonce = part("r=")?;
        if nonce.len() <= self.nonce.len() || !nonce.starts_with(&self.nonce) {
            return Err(Failure::Protocol);
        }
        let salt = base64::decode(part("s=")?).ok_or(Failure::Protocol)?;
        let rounds: u32 = part("i=")?.parse().map_err(|_| Failure::Protocol)?;
        if rounds == 0 || rounds > MAX_ROUNDS {
            return Err(Failure::Protocol);
        }
        let salted = salted(password.as_bytes(), &salt, rounds);
        let client = sign(&salted, &[b"Client Key"]);
        let stored: [u8; 32] = Sha256::digest(client).into();
        // `biws` — это «n,,»: привязки к каналу нет.
        let last = format!("c=biws,r={nonce}");
        let all = format!("{},{server},{last}", self.first);
        let proof = mixed(client, sign(&stored, &[all.as_bytes()]));
        let server = sign(&salted, &[b"Server Key"]);
        self.expected = Some(sign(&server, &[all.as_bytes()]));
        Ok(format!("{last},p={}", encoded(&proof)))
    }

    pub fn check(&self, server: &str) -> Result<(), Failure> {
        let proof = server
            .split(',')
            .find_map(|own| own.strip_prefix("v="))
            .and_then(base64::decode)
            .ok_or(Failure::Protocol)?;
        let expected = self.expected.ok_or(Failure::Protocol)?;
        let is_same = proof.len() == expected.len()
            && proof
                .iter()
                .zip(expected)
                .fold(0, |all, (a, b)| all | (a ^ b))
                == 0;
        if is_same {
            Ok(())
        } else {
            Err(Failure::Protocol)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Пример из RFC 7677, но без имени: его PostgreSQL не читает.
    #[test]
    fn scram_matches_the_standard() {
        let mut own = Scram::with_nonce("rOprNGfwEbeRWgbNEkqO".to_owned());
        own.first = "n=user,r=rOprNGfwEbeRWgbNEkqO".to_owned();
        let server = "r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0,\
                      s=W22ZaJ0SNY7soEsUEjb6gQ==,i=4096";
        assert_eq!(
            own.answer(server, "pencil").unwrap(),
            "c=biws,r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0,\
             p=dHzbZapWIk4jUhN+Ute9ytag9zjfMHgsqmmiz7AndVQ="
        );
        own.check("v=6rriTRBi23WpRR/wtup+mMhUZUn/dB5nLTJRsjl95G4=")
            .unwrap();
        assert!(own.check("v=AAAA").is_err());
        for wrong in [
            "r=other,s=W22ZaJ0SNY7soEsUEjb6gQ==,i=4096",
            "r=rOprNGfwEbeRWgbNEkqOx,s=W22ZaJ0SNY7soEsUEjb6gQ==,i=4000000000",
            "r=rOprNGfwEbeRWgbNEkqO,s=AA==,i=1",
            "",
        ] {
            assert!(own.answer(wrong, "pencil").is_err(), "{wrong}");
        }
    }
}
