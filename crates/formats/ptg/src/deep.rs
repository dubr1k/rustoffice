//! Длинные формулы дают глубокое дерево: сумма из тысяч слагаемых вложена
//! влево на каждый знак. Такие разбираются в потоке с большим стеком.

const PLAIN: usize = 1600;
const STACK: usize = 64 << 20;

/// Выполняет действие над формулой длиной `length`. `None`, если системе не
/// хватило памяти на поток.
pub fn run<T: Send>(length: usize, action: impl FnOnce() -> T + Send) -> Option<T> {
    if length < PLAIN {
        return Some(action());
    }
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new()
            .name("formula".into())
            .stack_size(STACK)
            .spawn_scoped(scope, action);
        thread.ok()?.join().ok()
    })
}
