//! «Гибкое» шифрование Office 2010 и новее: описание шифра в XML, случайный
//! ключ документа зашифрован паролем, целостность проверяет контрольная сумма.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_codecs::{Limits, base64};

use crate::hash::Hash;
use crate::{EncryptionError, INFO, PACKAGE, Password, Random, cipher, damaged, sized};

const MAIN: &str = "http://schemas.microsoft.com/office/2006/encryption";
const BY_PASSWORD: &str = "http://schemas.microsoft.com/office/2006/keyEncryptor/password";
const BY_CERTIFICATE: &str = "http://schemas.microsoft.com/office/2006/keyEncryptor/certificate";

/// Назначение ключа добавляется к хешу пароля.
const VERIFIER_INPUT: [u8; 8] = [0xFE, 0xA7, 0xD2, 0x76, 0x3B, 0x4B, 0x9E, 0x79];
const VERIFIER_VALUE: [u8; 8] = [0xD7, 0xAA, 0x0F, 0x6D, 0x30, 0x61, 0x34, 0x4E];
const KEY_VALUE: [u8; 8] = [0x14, 0x6E, 0x0B, 0xE7, 0xAB, 0xAC, 0xD0, 0xD6];
const SUM_KEY: [u8; 8] = [0x5F, 0xB2, 0xAD, 0x01, 0x0C, 0xB9, 0xE1, 0xF6];
const SUM_VALUE: [u8; 8] = [0xA0, 0x67, 0x7F, 0x02, 0xB2, 0x2C, 0x84, 0x33];

/// Документ шифруется отрезками, у каждого своё начало.
const SEGMENT: usize = 4096;
const SPINS: u32 = 100_000;
/// Больше формат не разрешает.
const MAX_SPINS: u32 = 10_000_000;

/// Шифр из описания.
struct Method {
    hash: Hash,
    /// Длина ключа в байтах.
    key: usize,
    salt: Vec<u8>,
}

/// Короткое дополняется, длинное обрезается.
fn fit(mut bytes: Vec<u8>, size: usize) -> Vec<u8> {
    bytes.resize(size, 0x36);
    bytes
}

/// Дополнение нулями до целого блока.
fn padded(mut bytes: Vec<u8>) -> Vec<u8> {
    bytes.resize(bytes.len().next_multiple_of(cipher::BLOCK), 0);
    bytes
}

impl Method {
    fn read(tree: &XmlTree, node: NodeId) -> Result<Self, EncryptionError> {
        let text = |name: &str| tree.attribute(node, name).unwrap_or_default().into_owned();
        let (algorithm, chaining) = (text("cipherAlgorithm"), text("cipherChaining"));
        let hash = Hash::from_name(&text("hashAlgorithm"));
        let bits: usize = text("keyBits").parse().unwrap_or(0);
        let (Some(hash), "AES", "ChainingModeCBC", 128 | 192 | 256) =
            (hash, &*algorithm, &*chaining, bits)
        else {
            let name = text("hashAlgorithm");
            let method = format!("{algorithm}-{bits}, {chaining}, {name}");
            return Err(EncryptionError::Method(method));
        };
        Ok(Self {
            hash,
            key: bits / 8,
            salt: bytes(tree, node, "saltValue")?,
        })
    }

    /// Начало шифрования, которое зависит от соли и назначения.
    fn start(&self, purpose: &[u8]) -> Vec<u8> {
        fit(self.hash.of(&[&self.salt, purpose]), cipher::BLOCK)
    }
}

/// Ключи из пароля. Долгий хеш считается один раз.
struct Keys<'a> {
    method: &'a Method,
    hash: Vec<u8>,
}

impl<'a> Keys<'a> {
    fn new(method: &'a Method, password: &Password, spins: u32) -> Self {
        let hash = method.hash.spin(&method.salt, &password.utf16(), spins);
        Self { method, hash }
    }

    fn key(&self, purpose: &[u8]) -> Vec<u8> {
        fit(self.method.hash.of(&[&self.hash, purpose]), self.method.key)
    }

    fn start(&self) -> Vec<u8> {
        fit(self.method.salt.clone(), cipher::BLOCK)
    }

    fn decrypt(&self, purpose: &[u8], mut data: Vec<u8>) -> Result<Vec<u8>, EncryptionError> {
        let done = cipher::decrypt(&self.key(purpose), &self.start(), &mut data);
        done.map(|()| data).ok_or_else(|| damaged(INFO))
    }

    fn encrypt(&self, purpose: &[u8], data: &[u8]) -> Result<String, EncryptionError> {
        encrypted(&self.key(purpose), &self.start(), data)
    }
}

fn encrypted(key: &[u8], start: &[u8], data: &[u8]) -> Result<String, EncryptionError> {
    let mut data = padded(data.to_vec());
    cipher::encrypt(key, start, &mut data).ok_or_else(|| damaged(INFO))?;
    Ok(text(&data))
}

fn text(bytes: &[u8]) -> String {
    let mut text = String::new();
    base64::encode(bytes, &mut text);
    text
}

fn bytes(tree: &XmlTree, node: NodeId, name: &str) -> Result<Vec<u8>, EncryptionError> {
    let value = tree.attribute(node, name).ok_or_else(|| damaged(INFO))?;
    base64::decode(&value).ok_or_else(|| damaged(INFO))
}

pub fn unlock(
    info: &[u8],
    package: &[u8],
    password: &Password,
) -> Result<Vec<u8>, EncryptionError> {
    let limits = Limits {
        max_xml_nodes: 1000,
        ..Limits::default()
    };
    let tree = XmlTree::parse(INFO, info, &limits)?;
    let root = tree.root();
    let missing = || damaged(INFO);
    let data = tree.child(root, MAIN, "keyData").ok_or_else(missing)?;
    let data = Method::read(&tree, data)?;
    let locks = tree
        .descendants_named(root, BY_PASSWORD, "encryptedKey")
        .next();
    let lock = locks.ok_or_else(|| EncryptionError::Method("certificate".into()))?;
    let method = Method::read(&tree, lock)?;
    let spins = tree.attribute(lock, "spinCount");
    let spins: u32 = spins
        .and_then(|spins| spins.parse().ok())
        .ok_or_else(missing)?;
    if spins > MAX_SPINS {
        return Err(missing());
    }

    let keys = Keys::new(&method, password, spins);
    let input = bytes(&tree, lock, "encryptedVerifierHashInput")?;
    let input = keys.decrypt(&VERIFIER_INPUT, input)?;
    let salt = input.get(..method.salt.len()).unwrap_or(&input);
    let expected = bytes(&tree, lock, "encryptedVerifierHashValue")?;
    let expected = keys.decrypt(&VERIFIER_VALUE, expected)?;
    if !expected.starts_with(&method.hash.of(&[salt])) {
        return Err(EncryptionError::WrongPassword);
    }
    let key = keys.decrypt(&KEY_VALUE, bytes(&tree, lock, "encryptedKeyValue")?)?;
    let key = key.get(..data.key).ok_or_else(missing)?;

    // Сумма считается по зашифрованному потоку вместе с размером.
    if let Some(sum) = tree.child(root, MAIN, "dataIntegrity") {
        let open = |name: &str, purpose: &[u8]| {
            let mut value = bytes(&tree, sum, name)?;
            cipher::decrypt(key, &data.start(purpose), &mut value).ok_or_else(missing)?;
            Ok::<_, EncryptionError>(value)
        };
        let own = open("encryptedHmacKey", &SUM_KEY)?;
        let expected = open("encryptedHmacValue", &SUM_VALUE)?;
        let size = data.hash.of(&[]).len();
        // По стандарту ключ суммы длиной с соль, Office пишет его длиной с хеш.
        let own = own.get(..size).unwrap_or(&own);
        let actual = data.hash.sign(own, package).ok_or_else(missing)?;
        if !expected.starts_with(&actual) {
            return Err(EncryptionError::Changed);
        }
    }
    let (size, encrypted) = sized(package)?;
    let mut open = encrypted[..encrypted.len() / cipher::BLOCK * cipher::BLOCK].to_vec();
    if size > open.len() {
        return Err(damaged(PACKAGE));
    }
    for (number, segment) in open.chunks_mut(SEGMENT).enumerate() {
        let start = data.start(&(number as u32).to_le_bytes());
        cipher::decrypt(key, &start, segment).ok_or_else(missing)?;
    }
    open.truncate(size);
    Ok(open)
}

/// Описание шифра и зашифрованный пакет.
pub fn lock(
    package: &[u8],
    password: &Password,
    random: Random<'_>,
) -> Result<(Vec<u8>, Vec<u8>), EncryptionError> {
    const HASH: Hash = Hash::Sha512;
    let mut fresh = |size: usize| {
        let mut bytes = vec![0; size];
        match random(&mut bytes) {
            true => Ok(bytes),
            false => Err(EncryptionError::NoRandom),
        }
    };
    let mut method = || {
        Ok::<_, EncryptionError>(Method {
            hash: HASH,
            key: 32,
            salt: fresh(cipher::BLOCK)?,
        })
    };
    let (data, own) = (method()?, method()?);
    let key = fresh(data.key)?;
    let (input, sum_key) = (fresh(cipher::BLOCK)?, fresh(64)?);

    let mut stream = (package.len() as u64).to_le_bytes().to_vec();
    stream.extend(package);
    let size = package.len().next_multiple_of(cipher::BLOCK);
    stream.resize(8 + size, 0);
    for (number, segment) in stream[8..].chunks_mut(SEGMENT).enumerate() {
        let start = data.start(&(number as u32).to_le_bytes());
        cipher::encrypt(&key, &start, segment).ok_or_else(|| damaged(PACKAGE))?;
    }
    let sum = HASH.sign(&sum_key, &stream);
    let sum = sum.ok_or_else(|| damaged(PACKAGE))?;
    let sum_key = encrypted(&key, &data.start(&SUM_KEY), &sum_key)?;
    let sum = encrypted(&key, &data.start(&SUM_VALUE), &sum)?;

    let keys = Keys::new(&own, password, SPINS);
    let verifier = keys.encrypt(&VERIFIER_INPUT, &input)?;
    let expected = keys.encrypt(&VERIFIER_VALUE, &HASH.of(&[&input]))?;
    let value = keys.encrypt(&KEY_VALUE, &key)?;
    let shape = "saltSize=\"16\" blockSize=\"16\" keyBits=\"256\" hashSize=\"64\" cipherAlgorithm=\"AES\" cipherChaining=\"ChainingModeCBC\" hashAlgorithm=\"SHA512\"";
    let (data_salt, own_salt) = (text(&data.salt), text(&own.salt));
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<encryption xmlns=\"{MAIN}\" xmlns:p=\"{BY_PASSWORD}\" xmlns:c=\"{BY_CERTIFICATE}\"><keyData {shape} saltValue=\"{data_salt}\"/><dataIntegrity encryptedHmacKey=\"{sum_key}\" encryptedHmacValue=\"{sum}\"/><keyEncryptors><keyEncryptor uri=\"{BY_PASSWORD}\"><p:encryptedKey spinCount=\"{SPINS}\" {shape} saltValue=\"{own_salt}\" encryptedVerifierHashInput=\"{verifier}\" encryptedVerifierHashValue=\"{expected}\" encryptedKeyValue=\"{value}\"/></keyEncryptor></keyEncryptors></encryption>"
    );
    // Версия 4.4 и признак гибкого способа.
    let mut info = vec![4, 0, 4, 0, 0x40, 0, 0, 0];
    info.extend(xml.into_bytes());
    Ok((info, stream))
}
