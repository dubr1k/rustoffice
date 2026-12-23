//! Документ с паролем открывается только своим паролем.

use ro_codecs::Limits;
use ro_compound::Storage;
use ro_encryption::{EncryptionError, Password, is_encrypted, lock, unlock};

fn locked(package: &[u8]) -> Storage {
    let mut seed = 0u8;
    let mut random = |bytes: &mut [u8]| {
        for byte in bytes {
            seed = seed.wrapping_mul(29).wrapping_add(17);
            *byte = seed;
        }
        true
    };
    let password = Password::new("пароль 1");
    let bytes = lock(package, &password, &Limits::default(), &mut random).unwrap();
    ro_compound::open(&bytes, &Limits::default()).unwrap()
}

#[test]
fn only_the_right_password_opens() {
    // Целый отрезок, неполный блок и пустой документ.
    for size in [0, 1, 4096, 10_000] {
        let package: Vec<u8> = (0..size).map(|index| index as u8).collect();
        let root = locked(&package);
        assert!(is_encrypted(&root));
        assert_eq!(unlock(&root, &Password::new("пароль 1")).unwrap(), package);
        let wrong = unlock(&root, &Password::new("пароль 2"));
        assert_eq!(wrong, Err(EncryptionError::WrongPassword));
    }
}

#[test]
fn a_changed_document_is_refused() {
    let mut root = locked(&[5; 5000]);
    let mut package = root.stream("EncryptedPackage").unwrap().to_vec();
    package[100] ^= 1;
    root.set_stream("EncryptedPackage", package);
    let opened = unlock(&root, &Password::new("пароль 1"));
    assert_eq!(opened, Err(EncryptionError::Changed));
}

#[test]
fn no_random_numbers_is_an_error() {
    let password = Password::new("x");
    let refused = lock(b"PK", &password, &Limits::default(), &mut |_| false);
    assert_eq!(refused, Err(EncryptionError::NoRandom));
    assert_eq!(format!("{password:?}"), "Password(…)");
}
