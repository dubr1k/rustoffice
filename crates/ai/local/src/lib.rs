//! Модель в службе на этом же компьютере: Ollama, LM Studio или llama.cpp.
//!
//! Адрес принимается только свой: 127.0.0.1, ::1 или localhost. Ошибка связи
//! остаётся ошибкой, перехода к внешней службе нет.

use ro_ai_context::{Prompt, Provider, ProviderError, Recipient};
use ro_ai_transport::{Address, Service, completions};
use ro_tasks::Cancel;

/// Службы и их обычные адреса.
const KNOWN: [(&str, &str); 3] = [
    ("Ollama", "http://127.0.0.1:11434"),
    ("LM Studio", "http://127.0.0.1:1234"),
    ("llama.cpp", "http://127.0.0.1:8080"),
];

/// Правке нужна точность, а не разнообразие.
const TEMPERATURE: f64 = 0.2;

/// Работающая служба и её модели.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub name: &'static str,
    pub address: String,
    pub models: Vec<String>,
}

pub struct LocalService {
    service: Service,
    model: String,
}

fn connect(address: &str) -> Result<Service, ProviderError> {
    let address = Address::parse(address)?;
    if !address.is_local() {
        return Err(ProviderError::NotLocal(address.host().to_owned()));
    }
    let address = match address.has_path() {
        true => address,
        false => address.join("/v1"),
    };
    Ok(Service::new(address))
}

impl LocalService {
    pub fn new(address: &str, model: &str) -> Result<Self, ProviderError> {
        let service = connect(address)?;
        let model = model.trim().to_owned();
        if model.is_empty() {
            return Err(ProviderError::NoModel);
        }
        Ok(Self { service, model })
    }
}

impl Provider for LocalService {
    fn recipient(&self) -> Recipient {
        Recipient {
            host: self.service.host().to_owned(),
            model: self.model.clone(),
            is_local: true,
        }
    }

    fn ask(&self, prompt: &Prompt, cancel: &Cancel) -> Result<String, ProviderError> {
        completions::ask(
            &self.service,
            &self.model,
            Some(TEMPERATURE),
            prompt,
            cancel,
        )
    }
}

/// Модели службы по адресу.
pub fn models(address: &str, cancel: &Cancel) -> Result<Vec<String>, ProviderError> {
    completions::models(&connect(address)?, cancel)
}

/// Ищет работающие службы по обычным адресам этого компьютера. Текст
/// документов при этом не передаётся.
pub fn discover(cancel: &Cancel) -> Vec<Found> {
    let known = KNOWN.iter().map_while(|(name, address)| {
        (!cancel.is_cancelled()).then(|| {
            let models = models(address, cancel).ok()?;
            Some(Found {
                name,
                address: (*address).to_owned(),
                models,
            })
        })
    });
    known.flatten().collect()
}
