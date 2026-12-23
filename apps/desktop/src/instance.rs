//! Одно окно на пользователя. Повторный запуск передаёт файлы уже открытому
//! окну и завершается. В macOS эту работу делает Launch Services.
//!
//! Знакомство сторон и защиту секрета обеспечивает `ro_channel`. Устаревшая
//! запись делает новый запуск основным окном.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ro_channel::{Door, Peer, Record, call};

const NAME: &str = "instance";
const GREETING: &str = "rustoffice-window 2";
/// Срок на соединение целиком, а не на каждое чтение.
const TIMEOUT: Duration = Duration::from_secs(2);
const MAX_FILES: u32 = 1000;
/// Самый длинный путь Windows — 32 767 единиц UTF-16 по два байта.
const MAX_PATH: u32 = 64 * 1024;

/// Итог запуска.
pub enum Handoff {
    /// Файлы приняло открытое окно, этот процесс завершается.
    Forwarded,
    /// Этот процесс — основное окно и принимает файлы следующих запусков.
    Primary(Listener),
    /// Передача не настроена: окно работает само по себе.
    Alone,
}

/// Принимает файлы от следующих запусков.
pub struct Listener {
    file: PathBuf,
    door: Door,
    shared: Arc<Shared>,
    received: Receiver<Vec<PathBuf>>,
}

/// Общее для окна и потоков приёма.
struct Shared {
    accepting: AtomicBool,
    wake: Mutex<Option<Box<dyn Fn() + Send>>>,
}

impl Listener {
    /// Вызывает `wake` из фонового потока, когда пришли новые файлы.
    pub fn on_receive(&self, wake: impl Fn() + Send + 'static) {
        if let Ok(mut slot) = self.shared.wake.lock() {
            *slot = Some(Box::new(wake));
        }
    }

    /// Закрывающееся окно отказывает новым запускам, и они открывают своё.
    pub fn set_accepting(&self, accepting: bool) {
        self.shared.accepting.store(accepting, Ordering::SeqCst);
    }

    /// Списки файлов, пришедшие с прошлого кадра. Пустой список означает
    /// просьбу показать окно.
    pub fn pending(&self) -> Vec<Vec<PathBuf>> {
        self.received.try_iter().collect()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.set_accepting(false);
        self.door.record().withdraw(&self.file);
    }
}

/// Передаёт `files` открытому окну или становится им. `folder` — папка
/// состояния пользователя.
pub fn start(folder: &Path, files: &[PathBuf]) -> Handoff {
    let file = folder.join(NAME);
    let accepted = |record: &Option<Record>| {
        let record = record.as_ref();
        record.is_some_and(|known| forward(known, files) == Answer::Accepted)
    };
    let first = Record::read(&file);
    if accepted(&first) {
        return Handoff::Forwarded;
    }
    let Ok(listener) = listen(folder, &file) else {
        return Handoff::Alone;
    };
    // Запись занимает только один запуск. Остальные одновременные запуски
    // видят её целиком и передают файлы победителю: его порт уже открыт.
    match listener.door.record().publish_new(&file) {
        Ok(()) => return Handoff::Primary(listener),
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Handoff::Alone,
        Err(_) => {}
    }
    // Ту же запись повторно не пробуем: ответ уже известен.
    let now = Record::read(&file);
    if now != first && accepted(&now) {
        return Handoff::Forwarded;
    }
    // Запись устарела или окно закрывается: адресатом становится этот запуск.
    match listener.door.record().replace(&file) {
        Ok(()) => Handoff::Primary(listener),
        Err(_) => Handoff::Alone,
    }
}

/// Ответ открытого окна.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Accepted,
    /// Окно закрывается и файлы не берёт.
    Declined,
    /// Окна нет, на порту другая программа или ответ не пришёл вовремя.
    Absent,
}

fn forward(record: &Record, files: &[PathBuf]) -> Answer {
    try_forward(record, files).unwrap_or(Answer::Absent)
}

fn try_forward(record: &Record, files: &[PathBuf]) -> io::Result<Answer> {
    let Some(mut window) = call(record, GREETING, TIMEOUT)? else {
        return Ok(Answer::Absent);
    };
    let mut message = (files.len() as u32).to_le_bytes().to_vec();
    for file in files {
        let bytes = encode(&std::path::absolute(file)?);
        message.extend((bytes.len() as u32).to_le_bytes());
        message.extend(bytes);
    }
    window.write_all(&message)?;
    Ok(match window.line(16)?.as_str() {
        "ok" => Answer::Accepted,
        "no" => Answer::Declined,
        _ => Answer::Absent,
    })
}

/// Открывает порт и запускает приём. Запись о порте публикует вызывающий.
fn listen(folder: &Path, file: &Path) -> io::Result<Listener> {
    fs::create_dir_all(folder)?;
    let (sender, received) = mpsc::channel();
    let shared = Arc::new(Shared {
        accepting: AtomicBool::new(true),
        wake: Mutex::new(None),
    });
    let common = Arc::clone(&shared);
    let door = Door::open(GREETING, TIMEOUT, move |peer| {
        let _ = serve(peer, &common, &sender);
    })?;
    Ok(Listener {
        file: file.to_owned(),
        door,
        shared,
        received,
    })
}

fn serve(mut caller: Peer, shared: &Shared, sender: &Sender<Vec<PathBuf>>) -> io::Result<()> {
    let count = caller.number()?;
    if count > MAX_FILES {
        return Err(io::Error::other("слишком много файлов"));
    }
    let mut files = Vec::new();
    for _ in 0..count {
        let bytes = caller.receive(MAX_PATH)?;
        files.push(decode(bytes).ok_or_else(|| io::Error::other("испорченный путь"))?);
    }
    // Файлы подтверждаются только после того, как окно их получило.
    let taken = shared.accepting.load(Ordering::SeqCst) && sender.send(files).is_ok();
    if taken
        && let Ok(slot) = shared.wake.lock()
        && let Some(wake) = slot.as_ref()
    {
        wake();
    }
    caller.write_all(if taken { b"ok\n" } else { b"no\n" })
}

/// Путь без потерь: байты в Unix, единицы UTF-16 в Windows.
fn encode(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec()
    }
    #[cfg(windows)]
    {
        let wide = std::os::windows::ffi::OsStrExt::encode_wide(path.as_os_str());
        wide.flat_map(u16::to_le_bytes).collect()
    }
    #[cfg(not(any(unix, windows)))]
    {
        path.to_string_lossy().into_owned().into_bytes()
    }
}

fn decode(bytes: Vec<u8>) -> Option<PathBuf> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        let (pairs, rest) = bytes.as_chunks::<2>();
        if !rest.is_empty() {
            return None;
        }
        let wide: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        Some(PathBuf::from(std::ffi::OsString::from_wide(&wide)))
    }
    #[cfg(not(any(unix, windows)))]
    {
        String::from_utf8(bytes).ok().map(PathBuf::from)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::thread;
    use std::time::Instant;

    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("ro-instance-{}-{name}", std::process::id());
            let path = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn record(&self) -> Record {
            Record::read(&self.0.join(NAME)).expect("запись окна")
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn primary(folder: &Path) -> Listener {
        match start(folder, &[]) {
            Handoff::Primary(listener) => listener,
            _ => panic!("первый запуск должен стать окном"),
        }
    }

    fn received(listener: &Listener) -> Vec<Vec<PathBuf>> {
        let started = Instant::now();
        loop {
            let pending = listener.pending();
            if !pending.is_empty() || started.elapsed() > Duration::from_secs(5) {
                return pending;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn second_launch_hands_files_to_the_window() {
        let folder = Folder::new("handoff");
        let window = primary(&folder.0);
        let (woken, wake) = mpsc::channel();
        window.on_receive(move || {
            let _ = woken.send(());
        });
        let files = [
            folder.0.join("Отчёт за март.docx"),
            PathBuf::from("plan.md"),
        ];
        assert!(matches!(start(&folder.0, &files), Handoff::Forwarded));
        let absolute = files.map(|file| std::path::absolute(file).unwrap());
        assert_eq!(received(&window), [absolute.to_vec()]);
        // Повторный запуск без файлов просит показать окно.
        assert!(matches!(start(&folder.0, &[]), Handoff::Forwarded));
        assert_eq!(received(&window), [Vec::<PathBuf>::new()]);
        assert!(wake.recv_timeout(Duration::from_secs(5)).is_ok());
    }

    #[test]
    fn closed_window_leaves_no_record() {
        let folder = Folder::new("closed");
        let file = folder.0.join(NAME);
        let window = primary(&folder.0);
        assert!(file.exists());
        drop(window);
        assert!(!file.exists());
        // Устаревшая запись не мешает стать окном.
        let stale = Record {
            port: 1,
            secret: [7; 32],
        };
        fs::write(&file, stale.text()).unwrap();
        let window = primary(&folder.0);
        assert_ne!(fs::read_to_string(&file).unwrap(), stale.text());
        drop(window);
    }

    /// Секрет окна не попадает в сеть: подключившийся видит только случайное
    /// число и код, привязанный к его собственному числу.
    #[test]
    fn window_never_reveals_its_secret() {
        let folder = Folder::new("secret");
        let window = primary(&folder.0);
        let record = folder.record();
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, record.port)).unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let hello = format!("{GREETING} {}\n", "0".repeat(32));
        (&stream).write_all(hello.as_bytes()).unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let secret = record.text();
        let secret = secret.lines().last().unwrap();
        assert!(!line.contains(secret), "{line}");
        // Угаданный ответ отклоняется, файлы не приходят. Окно может
        // закрыть соединение раньше, чем дойдёт запись.
        let _ = (&stream).write_all(format!("{}\n", "0".repeat(64)).as_bytes());
        let _ = (&stream).write_all(&0_u32.to_le_bytes());
        let mut rest = String::new();
        let _ = reader.read_to_string(&mut rest);
        assert!(rest.is_empty(), "{rest}");
        thread::sleep(Duration::from_millis(100));
        assert!(window.pending().is_empty());
    }

    #[test]
    fn foreign_program_on_the_port_gets_no_paths() {
        let folder = Folder::new("foreign");
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let stale = Record {
            port: socket.local_addr().unwrap().port(),
            secret: [7; 32],
        };
        fs::write(folder.0.join(NAME), stale.text()).unwrap();
        // Чужая программа знает протокол, но не секрет.
        let spy = thread::spawn(move || {
            let (stream, _) = socket.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut hello = String::new();
            reader.read_line(&mut hello).unwrap();
            let fake = format!("{} {}\n", "1".repeat(32), "2".repeat(64));
            (&stream).write_all(fake.as_bytes()).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut seen = Vec::new();
            let _ = reader.read_to_end(&mut seen);
            seen
        });
        let secret = folder.0.join("секретный.docx");
        let window = match start(&folder.0, std::slice::from_ref(&secret)) {
            Handoff::Primary(window) => window,
            _ => panic!("чужой порт не должен принять файлы"),
        };
        assert!(spy.join().unwrap().is_empty());
        drop(window);
    }

    #[test]
    fn wrong_secret_is_ignored() {
        let folder = Folder::new("key");
        let window = primary(&folder.0);
        let forged = Record {
            secret: [9; 32],
            ..folder.record()
        };
        assert_eq!(forward(&forged, &[folder.0.join("a.md")]), Answer::Absent);
        thread::sleep(Duration::from_millis(100));
        assert!(window.pending().is_empty());
    }

    /// Закрывающееся окно отказывает, следующий запуск открывает своё и
    /// занимает запись. Прежнее окно её потом не удаляет.
    #[test]
    fn closing_window_declines_new_files() {
        let folder = Folder::new("closing");
        let old = primary(&folder.0);
        old.set_accepting(false);
        assert_eq!(forward(&folder.record(), &[]), Answer::Declined);
        let new = match start(&folder.0, &[folder.0.join("a.md")]) {
            Handoff::Primary(window) => window,
            _ => panic!("закрывающееся окно не должно принять файл"),
        };
        assert!(old.pending().is_empty());
        drop(old);
        assert!(folder.0.join(NAME).exists());
        assert!(matches!(start(&folder.0, &[]), Handoff::Forwarded));
        assert_eq!(received(&new), [Vec::<PathBuf>::new()]);
    }

    /// Проводник Windows запускает процесс на каждый выделенный файл. Окно
    /// должно открыться одно, с полным набором файлов.
    #[test]
    fn simultaneous_launches_share_one_window() {
        let folder = Folder::new("together");
        let root = folder.0.clone();
        let launches: Vec<_> = (0..6)
            .map(|index| {
                let root = root.clone();
                thread::spawn(move || start(&root, &[root.join(format!("{index}.md"))]))
            })
            .collect();
        let mut windows = Vec::new();
        for launch in launches {
            if let Handoff::Primary(window) = launch.join().unwrap() {
                windows.push(window);
            }
        }
        assert_eq!(windows.len(), 1, "окон должно быть одно");
        let mut files = Vec::new();
        let started = Instant::now();
        while files.len() < 5 && started.elapsed() < Duration::from_secs(5) {
            files.extend(windows[0].pending().into_iter().flatten());
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(files.len(), 5, "{files:?}");
    }

    /// Молчащее соединение не задерживает настоящий запуск.
    #[test]
    fn silent_client_does_not_block_launches() {
        let folder = Folder::new("silent");
        let window = primary(&folder.0);
        let port = folder.record().port;
        let _silent: Vec<_> = (0..3)
            .map(|_| TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap())
            .collect();
        let started = Instant::now();
        assert!(matches!(
            start(&folder.0, &[folder.0.join("a.md")]),
            Handoff::Forwarded
        ));
        assert!(started.elapsed() < TIMEOUT, "{:?}", started.elapsed());
        assert_eq!(received(&window).len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn unusual_names_arrive_unchanged() {
        use std::os::unix::ffi::OsStrExt;
        let folder = Folder::new("bytes");
        let window = primary(&folder.0);
        let name = std::ffi::OsStr::from_bytes(b"\xff\xfe \xd0\x9e.md");
        let file = folder.0.join(name);
        assert!(matches!(
            start(&folder.0, std::slice::from_ref(&file)),
            Handoff::Forwarded
        ));
        assert_eq!(received(&window), [vec![file]]);
    }

    #[cfg(unix)]
    #[test]
    fn record_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new("private");
        let _window = primary(&folder.0);
        let mode = fs::metadata(folder.0.join(NAME))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
