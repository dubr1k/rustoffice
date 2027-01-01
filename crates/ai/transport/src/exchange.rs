//! Один запрос и один ответ.

use std::io;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread;
use std::time::Duration;

use ro_ai_context::ProviderError;
use ro_tasks::Cancel;
use serde_json::Value;
use ureq::http::{Response, StatusCode};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Body, Error, Timeout};

use crate::Address;

/// Ответ с правками больше не бывает.
const MAX_ANSWER: u64 = 8 * 1024 * 1024;
/// Сообщение об ошибке показывается в одной строке.
const MAX_MESSAGE: usize = 300;
const CONNECT: Duration = Duration::from_secs(10);
/// Локальная модель без ускорителя думает несколько минут.
const ANSWER: Duration = Duration::from_secs(15 * 60);
/// Как часто проверяется просьба остановиться.
const WATCH: Duration = Duration::from_millis(50);

/// Служба с проверенным адресом и постоянными заголовками.
#[derive(Clone)]
pub struct Service {
    address: Address,
    headers: Vec<(&'static str, String)>,
}

impl Service {
    pub fn new(address: Address) -> Self {
        Self {
            address,
            headers: Vec::new(),
        }
    }

    pub fn with_header(mut self, name: &'static str, value: String) -> Self {
        self.headers.push((name, value));
        self
    }

    pub fn host(&self) -> &str {
        self.address.host()
    }

    pub(crate) fn is_local(&self) -> bool {
        self.address.is_local()
    }

    pub fn get(&self, path: &str, cancel: &Cancel) -> Result<Value, ProviderError> {
        self.exchange(cancel, |agent| {
            let mut request = agent.get(self.address.with(path));
            for (name, value) in &self.headers {
                request = request.header(*name, value);
            }
            request.call()
        })
    }

    pub fn post(&self, path: &str, body: &Value, cancel: &Cancel) -> Result<Value, ProviderError> {
        self.exchange(cancel, |agent| {
            let mut request = agent.post(self.address.with(path));
            for (name, value) in &self.headers {
                request = request.header(*name, value);
            }
            let request = request.header("content-type", "application/json");
            request.send(body.to_string())
        })
    }

    /// Каждый запрос получает своё соединение: прерывание закрывает их все.
    fn agent(&self) -> Agent {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier);
        let mut config = Agent::config_builder()
            .tls_config(tls.build())
            .https_only(!self.address.is_local())
            .max_redirects(0)
            .http_status_as_error(false)
            .user_agent("RustOffice")
            .timeout_resolve(Some(CONNECT))
            .timeout_connect(Some(CONNECT))
            .timeout_recv_response(Some(ANSWER))
            .timeout_recv_body(Some(ANSWER));
        if self.address.is_local() {
            // Посредник из переменных среды увёл бы запрос с этого компьютера.
            config = config.proxy(None);
        }
        config.build().into()
    }

    fn exchange(
        &self,
        cancel: &Cancel,
        send: impl FnOnce(&Agent) -> Result<Response<Body>, Error>,
    ) -> Result<Value, ProviderError> {
        // Пользователь мог отменить ещё не начавшееся задание или
        // повторный запрос без схемы. В таком случае не открываем соединение.
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let agent = self.agent();
        let watched = agent.clone();
        let result = thread::scope(|scope| {
            let (done, wait) = channel::<()>();
            scope.spawn(move || {
                while let Err(RecvTimeoutError::Timeout) = wait.recv_timeout(WATCH) {
                    if cancel.is_cancelled() {
                        return watched.shutdown();
                    }
                }
            });
            let result = send(&agent).and_then(|answer| {
                let (parts, body) = answer.into_parts();
                let body = body.into_with_config().limit(MAX_ANSWER).read_to_vec()?;
                Ok((parts.status, body))
            });
            drop(done);
            result
        });
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let (status, body) = result.map_err(|error| self.explain(error))?;
        let value = serde_json::from_slice::<Value>(&body);
        if status != StatusCode::OK {
            return Err(ProviderError::Rejected {
                status: status.as_u16(),
                message: message(&value.unwrap_or_default()),
            });
        }
        value.map_err(|_| ProviderError::Unexpected)
    }

    fn explain(&self, error: Error) -> ProviderError {
        let host = self.host().to_owned();
        let unreachable = |reason: String| ProviderError::Unreachable { host, reason };
        match error {
            Error::Timeout(Timeout::RecvResponse | Timeout::RecvBody) => ProviderError::Timeout,
            Error::BodyExceedsLimit(_) => ProviderError::TooLarge,
            Error::Http(_) => ProviderError::InvalidKey,
            Error::RequireHttpsOnly(_) => ProviderError::NotSecure(host_of(&self.address)),
            Error::Io(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                ProviderError::Unexpected
            }
            Error::Io(error) => unreachable(error.to_string()),
            error => unreachable(error.to_string()),
        }
    }
}

fn host_of(address: &Address) -> String {
    address.host().to_owned()
}

/// Пояснение службы без переводов строк и лишней длины.
fn message(answer: &Value) -> String {
    let error = &answer["error"];
    let text = error["message"].as_str().or_else(|| error.as_str());
    let text = text.or_else(|| answer["message"].as_str());
    let words: Vec<&str> = text.unwrap_or_default().split_whitespace().collect();
    words.join(" ").chars().take(MAX_MESSAGE).collect()
}
