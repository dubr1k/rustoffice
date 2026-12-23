//! Тестовая служба ИИ. Она показывает, что именно получил адресат, и
//! позволяет проверить отказ, молчание и чужой протокол без настоящей модели.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use serde_json::{Value, json};

/// Запрос, который дошёл до службы.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Received {
    pub method: String,
    pub path: String,
    /// Имена строчными буквами.
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

impl Received {
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut headers = self.headers.iter();
        let found = headers.find(|(known, _)| known == name);
        found.map(|(_, value)| value.as_str())
    }
}

pub enum Answer {
    Json(u16, Value),
    /// Байты после заголовков без проверки.
    Raw(&'static str),
    /// Служба приняла запрос и молчит, пока клиент не закроет соединение.
    Silent,
}

#[derive(Default)]
struct Log {
    received: Vec<Received>,
    abandoned: usize,
}

/// Работает, пока жив процесс теста.
pub struct FakeService {
    address: String,
    log: Arc<Mutex<Log>>,
}

impl FakeService {
    pub fn start(answer: impl Fn(&Received) -> Answer + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("свободный порт");
        let port = listener.local_addr().expect("адрес").port();
        let log = Arc::new(Mutex::new(Log::default()));
        let (shared, answer) = (Arc::clone(&log), Arc::new(answer));
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (log, answer) = (Arc::clone(&shared), Arc::clone(&answer));
                thread::spawn(move || serve(stream, &log, &*answer));
            }
        });
        Self {
            address: format!("http://127.0.0.1:{port}"),
            log,
        }
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    pub fn received(&self) -> Vec<Received> {
        lock(&self.log).received.clone()
    }

    /// Сколько запросов клиент бросил, не дождавшись ответа.
    pub fn abandoned(&self) -> usize {
        lock(&self.log).abandoned
    }
}

fn lock(log: &Mutex<Log>) -> MutexGuard<'_, Log> {
    log.lock().unwrap_or_else(PoisonError::into_inner)
}

fn serve(mut stream: TcpStream, log: &Mutex<Log>, answer: &dyn Fn(&Received) -> Answer) {
    let Some(request) = receive(&stream) else {
        return;
    };
    let reply = answer(&request);
    lock(log).received.push(request);
    let (status, body) = match reply {
        Answer::Json(status, value) => (status, value.to_string()),
        Answer::Raw(text) => (200, text.to_owned()),
        Answer::Silent => {
            // Чтение завершится, когда клиент закроет соединение.
            let _ = stream.read(&mut [0; 64]);
            lock(log).abandoned += 1;
            return;
        }
    };
    let head = format!(
        "HTTP/1.1 {status} Answer\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
}

fn receive(stream: &TcpStream) -> Option<Received> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut words = line.split_whitespace();
    let mut request = Received {
        method: words.next()?.to_owned(),
        path: words.next()?.to_owned(),
        ..Received::default()
    };
    loop {
        line.clear();
        reader.read_line(&mut line).ok()?;
        let Some((name, value)) = line.trim_end().split_once(':') else {
            break;
        };
        let header = (name.to_ascii_lowercase(), value.trim().to_owned());
        request.headers.push(header);
    }
    // У запроса GET тела нет.
    let length = request.header("content-length");
    let length = length.and_then(|length| length.parse().ok());
    let mut body = vec![0; length.unwrap_or(0)];
    reader.read_exact(&mut body).ok()?;
    request.body = serde_json::from_slice(&body).unwrap_or_default();
    Some(request)
}

/// Ответ по протоколу chat/completions.
pub fn completion(text: &str) -> Answer {
    let message = json!({"role": "assistant", "content": text});
    let choice = json!({"index": 0, "finish_reason": "stop", "message": message});
    Answer::Json(200, json!({"choices": [choice]}))
}

/// Ответ по протоколу messages.
pub fn message(text: &str) -> Answer {
    let content = json!([
        {"type": "thinking", "thinking": ""},
        {"type": "text", "text": text},
    ]);
    Answer::Json(200, json!({"stop_reason": "end_turn", "content": content}))
}
