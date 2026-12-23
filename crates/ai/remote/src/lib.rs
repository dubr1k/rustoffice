//! Внешняя служба ИИ.
//!
//! Подключается только по выбору пользователя: с адресом, моделью и ключом.
//! Ключ хранится в памяти и не попадает в настройки, журнал и сообщения.

mod key;
mod messages;

use ro_ai_context::{Prompt, Provider, ProviderError, Recipient};
use ro_ai_transport::{Address, Service, completions};
use ro_i18n::Phrase;
use ro_tasks::Cancel;

pub use key::Key;

/// Способ обмена со службой.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Protocol {
    /// `/v1/chat/completions`.
    #[default]
    Completions,
    /// `/v1/messages`.
    Messages,
}

impl Protocol {
    pub const ALL: [Self; 2] = [Self::Completions, Self::Messages];

    pub fn id(self) -> &'static str {
        match self {
            Self::Completions => "completions",
            Self::Messages => "messages",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|known| known.id() == id)
    }

    pub fn title(self) -> Phrase {
        match self {
            Self::Completions => Phrase::new("Совместимый с OpenAI", "OpenAI compatible"),
            Self::Messages => Phrase::new("Anthropic Messages", "Anthropic Messages"),
        }
    }
}

pub struct ExternalService {
    protocol: Protocol,
    service: Service,
    model: String,
}

impl ExternalService {
    pub fn new(
        protocol: Protocol,
        address: &str,
        model: &str,
        key: &Key,
    ) -> Result<Self, ProviderError> {
        let address = Address::parse(address)?;
        // Открытый http допустим только до посредника на этом компьютере.
        if !address.is_secure() && !address.is_local() {
            return Err(ProviderError::NotSecure(address.host().to_owned()));
        }
        let model = model.trim().to_owned();
        if model.is_empty() {
            return Err(ProviderError::NoModel);
        }
        if key.is_empty() {
            return Err(ProviderError::NoKey);
        }
        let address = match address.has_path() {
            true => address,
            false => address.join("/v1"),
        };
        let service = match protocol {
            Protocol::Completions => {
                let value = format!("Bearer {}", key.reveal());
                Service::new(address).with_header("authorization", value)
            }
            Protocol::Messages => messages::service(address, key),
        };
        Ok(Self {
            protocol,
            service,
            model,
        })
    }
}

impl Provider for ExternalService {
    fn recipient(&self) -> Recipient {
        Recipient {
            host: self.service.host().to_owned(),
            model: self.model.clone(),
            is_local: false,
        }
    }

    fn ask(&self, prompt: &Prompt, cancel: &Cancel) -> Result<String, ProviderError> {
        match self.protocol {
            Protocol::Completions => {
                completions::ask(&self.service, &self.model, None, prompt, cancel)
            }
            Protocol::Messages => messages::ask(&self.service, &self.model, prompt, cancel),
        }
    }
}
