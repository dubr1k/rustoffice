//! Дерево составного файла переживает запись, повреждения не роняют чтение.

use ro_codecs::Limits;
use ro_compound::{Node, Storage, is_compound, open, write};

fn sample() -> Storage {
    let mut root = Storage::new([7; 16]);
    root.set_stream("WordDocument", vec![1; 10_000]);
    root.set_stream("\u{5}SummaryInformation", vec![2; 100]);
    root.set_stream("Macros/VBA/Модуль1", vec![3; 5]);
    root.set_stream("Macros/PROJECT", Vec::new());
    root
}

#[test]
fn a_tree_survives_writing() {
    let root = sample();
    let bytes = write(&root, &Limits::default()).unwrap();
    assert!(is_compound(&bytes));
    let again = open(&bytes, &Limits::default()).unwrap();
    assert_eq!(again.class, [7; 16]);
    assert_eq!(again.stream("worddocument").unwrap().len(), 10_000);
    assert_eq!(&again.stream("Macros/VBA/МОДУЛЬ1").unwrap()[..], [3; 5]);
    assert_eq!(again.storage("Macros").unwrap().entries().count(), 2);
    // Одинаковое содержимое — одинаковый файл.
    assert_eq!(write(&root, &Limits::default()).unwrap(), bytes);
}

#[test]
fn nodes_are_replaced_and_removed() {
    let mut root = sample();
    root.set_stream("MACROS/project", vec![9]);
    assert_eq!(root.storage("Macros").unwrap().entries().count(), 2);
    assert!(matches!(root.remove("Macros/VBA"), Some(Node::Storage(_))));
    assert!(root.get("Macros/VBA/Модуль1").is_none());
    assert!(root.remove("нет").is_none());
}

#[test]
fn damage_and_limits_are_errors() {
    let bytes = write(&sample(), &Limits::default()).unwrap();
    for cut in [0, 8, 511, 600, 1500, bytes.len() / 2] {
        assert!(open(&bytes[..cut], &Limits::default()).is_err(), "{cut}");
    }
    for place in (0..bytes.len()).step_by(37) {
        let mut damaged = bytes.clone();
        damaged[place] ^= 0xFF;
        let _ = open(&damaged, &Limits::default());
    }
    let limits = Limits {
        max_total_bytes: 5000,
        ..Limits::default()
    };
    assert!(open(&bytes, &limits).is_err());
}
