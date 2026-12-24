//! Передача запроса о вкладке открытому окну.

use std::io;
use std::thread;
use std::time::{Duration, Instant};

use ro_channel::{Record, call};
use ro_commands::{Edit, ErrorCode};
use ro_i18n::Phrase;

use super::{Ask, GREETING, MAX_MESSAGE, MEETING, PATIENCE, RECORD, needs_file, wire};
use crate::contract::{Decision, Response, TabsResult};
use crate::engine::{Call, Engine, Scope};
use crate::{Failure, Request};

/// Сколько ждать решения человека за один вызов. Клиенты MCP обрывают вызовы
/// около минуты, продолжить ожидание можно тем же запросом.
const DECISION: Duration = Duration::from_secs(45);
const PAUSE: Duration = Duration::from_millis(500);

const NO_WINDOW: Phrase = Phrase::new(
    "окно RustOffice не открыло агентам ни одной вкладки. Попросите пользователя открыть документ и включить «Доступ агента» в панели помощника",
    "the RustOffice window has not opened any tab to agents. Ask the user to open the document and turn on \"Agent access\" in the assistant panel",
);

impl Engine {
    pub(crate) fn forward(
        &self,
        request: &Request,
        scope: Scope,
        call: &Call<'_>,
    ) -> Result<Response, Failure> {
        let (tool, mut arguments, edits) = match request {
            Request::Inspect(own) => ("inspect", serde_json::to_value(own), None),
            Request::Read(own) => ("read", serde_json::to_value(own), None),
            Request::Search(own) => ("search", serde_json::to_value(own), None),
            Request::Spelling(own) => ("spelling", serde_json::to_value(own), None),
            Request::Snapshot(own) => ("snapshot", serde_json::to_value(own), None),
            Request::Preview(own) => ("preview", serde_json::to_value(own), Some(&own.edits)),
            Request::Propose(own) => ("propose", serde_json::to_value(own), Some(&own.edits)),
            _ => return Err(needs_file()),
        };
        // Рисунки и книги читает окно, у которого есть все права пользователя.
        // Поэтому границы папок проверяются здесь.
        self.load_inputs(edits.map_or(&[] as &[Edit], Vec::as_slice), scope, call)?;
        if let Ok(fields) = &mut arguments {
            fields["language"] = scope.language.tag().into();
        }
        let ask = Ask {
            tool: tool.to_owned(),
            arguments: arguments.unwrap_or_default(),
            folder: self.settings().access.base().to_owned(),
        };
        let deadline = Instant::now() + DECISION;
        loop {
            let response = self.ask(&ask)?;
            let is_waiting = matches!(&response, Response::Propose(known)
                if known.decision == Decision::Waiting);
            if !is_waiting || Instant::now() >= deadline {
                return Ok(response);
            }
            thread::sleep(PAUSE);
            call.cancel.check()?;
        }
    }

    /// Вкладки, которые человек открыл агентам.
    pub(crate) fn tabs(&self, scope: Scope) -> Result<TabsResult, Failure> {
        let ask = Ask {
            tool: "tabs".to_owned(),
            arguments: serde_json::json!({"language": scope.language.tag()}),
            folder: self.settings().access.base().to_owned(),
        };
        match self.ask(&ask) {
            Ok(Response::Tabs(result)) if !result.tabs.is_empty() => Ok(result),
            Ok(_) => Ok(empty(scope)),
            Err(failure) if failure.code == ErrorCode::NotFound => Ok(empty(scope)),
            Err(failure) => Err(failure),
        }
    }

    fn ask(&self, ask: &Ask) -> Result<Response, Failure> {
        let missing = || Failure::new(ErrorCode::NotFound, &NO_WINDOW);
        let folder = self.settings().window.as_ref().ok_or_else(missing)?;
        let record = Record::read(&folder.join(RECORD)).ok_or_else(missing)?;
        if self
            .bound_window
            .as_ref()
            .is_some_and(|known| known != &record)
        {
            return Err(missing());
        }
        let window = call(&record, GREETING, MEETING);
        let mut window = window.ok().flatten().ok_or_else(missing)?;
        let mut talk = || -> io::Result<Vec<u8>> {
            window.allow(PATIENCE)?;
            window.send(&ask.write())?;
            window.receive(MAX_MESSAGE)
        };
        let bytes = talk().map_err(|_| {
            let message = Phrase::new(
                "окно RustOffice не ответило. Возможно, его закрыли или оно занято вопросом",
                "the RustOffice window did not answer. It may have been closed or is busy with a question",
            );
            Failure::new(ErrorCode::Io, &message)
        })?;
        wire::read(&ask.tool, &bytes)
    }
}

fn empty(scope: Scope) -> TabsResult {
    TabsResult {
        tabs: Vec::new(),
        note: Some(NO_WINDOW.get(scope.language).to_owned()),
    }
}
