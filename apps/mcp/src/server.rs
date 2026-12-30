//! Обработка запросов клиента.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Condvar, Mutex, PoisonError};
use std::thread;

use ro_agent_access::{Call, Engine, Event, Request};
use ro_commands::ErrorCode;
use ro_tasks::Cancel;
use serde_json::{Value, json};

use crate::message::{
    INTERNAL_ERROR, INVALID_PARAMS, INVALID_REQUEST, Incoming, METHOD_NOT_FOUND, ProtocolError,
    error, notification, result,
};
use crate::transport::{Sender, next_line};
use crate::versions::{Era, cacheable, complete, era, negotiate, server_info, supported};
use crate::{tools, versions};

fn tab_tool(name: &str) -> bool {
    matches!(
        name,
        "office_tabs"
            | "office_capabilities"
            | "office_inspect"
            | "office_read"
            | "office_search"
            | "office_spelling"
            | "office_preview"
            | "office_propose"
            | "office_snapshot"
    )
}

/// Сколько документов разбирать одновременно. Остальные вызовы ждут.
const WORKERS: usize = 4;
/// Сколько вызовов держать в очереди.
const MAX_CALLS: usize = 64;

pub struct Server<W> {
    engine: Engine,
    tab: Option<String>,
    sender: Sender<W>,
    /// Вызовы, которые ещё можно отменить.
    calls: Mutex<HashMap<String, Cancel>>,
    /// Свободные места для разбора.
    places: Mutex<usize>,
    released: Condvar,
}

/// Параметры одного вызова инструмента.
struct Work {
    id: Value,
    era: Era,
    request: Request,
    progress: Option<Value>,
    cancel: Cancel,
}

impl<W: Write + Send> Server<W> {
    pub fn new(engine: Engine, output: W, tab: Option<String>) -> Self {
        Self {
            engine,
            tab,
            sender: Sender::new(output),
            calls: Mutex::default(),
            places: Mutex::new(WORKERS),
            released: Condvar::new(),
        }
    }

    /// Работает, пока клиент не закроет ввод. Незаконченные вызовы при этом
    /// отменяются: получить ответ уже некому.
    pub fn run(&self, mut input: impl BufRead) {
        thread::scope(|scope| {
            let mut is_initialized = false;
            while let Some(line) = next_line(&mut input) {
                match Incoming::parse(&line) {
                    Err((id, problem)) => self.sender.send(&error(&id, &problem)),
                    Ok(Incoming::Response) => {}
                    Ok(Incoming::Notification { method, params }) => self.notice(&method, &params),
                    Ok(Incoming::Request { id, method, params }) => {
                        if method == "initialize" {
                            is_initialized = true;
                        }
                        match self.request(&id, &method, &params, is_initialized) {
                            Ok(Reply::Now(value)) => self.sender.send(&result(&id, value)),
                            Ok(Reply::Later(work)) => {
                                scope.spawn(move || self.work(*work));
                            }
                            Err(problem) => self.sender.send(&error(&id, &problem)),
                        }
                    }
                }
            }
            let calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
            calls.values().for_each(Cancel::cancel);
        });
    }

    fn notice(&self, method: &str, params: &Value) {
        if method != "notifications/cancelled" {
            return;
        }
        let id = params.get("requestId").map(Value::to_string);
        let calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cancel) = id.and_then(|id| calls.get(&id)) {
            cancel.cancel();
        }
    }

    fn request(
        &self,
        id: &Value,
        method: &str,
        params: &Value,
        is_initialized: bool,
    ) -> Result<Reply, ProtocolError> {
        let language = self.engine.settings().language;
        let instructions = if self.tab.is_some() {
            tools::tab_instructions(language)
        } else {
            tools::instructions(language)
        };
        if method == "initialize" {
            let wanted = params.get("protocolVersion").and_then(Value::as_str);
            return Ok(Reply::Now(json!({
                "protocolVersion": negotiate(wanted),
                "capabilities": {"tools": {}},
                "serverInfo": server_info(),
                "instructions": instructions,
            })));
        }
        // `ping` разрешён и до открытия сеанса.
        let era = era(params, is_initialized || method == "ping")?;
        match method {
            "server/discover" => Ok(Reply::Now(cacheable(
                era,
                json!({
                    "supportedVersions": supported(),
                    "capabilities": {"tools": {}},
                    "instructions": instructions,
                }),
            ))),
            "ping" => Ok(Reply::Now(complete(era, json!({})))),
            "tools/list" => {
                let mut tools = tools::list(language);
                if self.tab.is_some()
                    && let Some(entries) = tools.as_array_mut()
                {
                    entries.retain(|t| t["name"].as_str().is_some_and(tab_tool));
                }
                let list = json!({"tools": tools});
                Ok(Reply::Now(cacheable(era, list)))
            }
            "tools/call" => self.call(id, params, era),
            _ => Err(ProtocolError::new(
                METHOD_NOT_FOUND,
                format!("Method not found: {method}"),
            )),
        }
    }

    fn call(&self, id: &Value, params: &Value, era: Era) -> Result<Reply, ProtocolError> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let tool = tools::find(name)
            .ok_or_else(|| ProtocolError::new(INVALID_PARAMS, format!("Unknown tool: {name}")))?;
        let arguments = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        // Ошибку в параметрах исправляет модель, поэтому она приходит как
        // результат инструмента, а не как сбой протокола.
        let asked = Request::language_of(&arguments);
        let request = match Request::parse(tool.name, arguments) {
            Ok(request) => request,
            Err(failure) => {
                let language = asked.unwrap_or(self.engine.settings().language);
                return Ok(Reply::Now(complete(
                    era,
                    tools::outcome(Err(failure), language),
                )));
            }
        };
        if let Some(tab) = &self.tab
            && (!tab_tool(name)
                || (!matches!(request, Request::Tabs(_) | Request::Capabilities(_))
                    && request.path() != Some(tab.as_str())))
        {
            return Ok(Reply::Now(complete(
                era,
                tools::outcome(
                    Err(ro_agent_access::window::closed_tab()),
                    asked.unwrap_or(self.engine.settings().language),
                ),
            )));
        }
        let cancel = Cancel::new();
        let mut calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
        if calls.contains_key(&id.to_string()) {
            return Err(ProtocolError::new(
                INVALID_REQUEST,
                "Request id is already in use",
            ));
        }
        if calls.len() >= MAX_CALLS {
            return Err(ProtocolError::new(
                INVALID_REQUEST,
                "Too many calls in progress",
            ));
        }
        calls.insert(id.to_string(), cancel.clone());
        Ok(Reply::Later(Box::new(Work {
            id: id.clone(),
            era,
            request,
            progress: params.pointer("/_meta/progressToken").cloned(),
            cancel,
        })))
    }

    fn work(&self, work: Work) {
        self.take_place();
        let report = |event: Event<'_>| {
            let (Some(token), Event::Step { done, total, name }) = (&work.progress, event) else {
                return;
            };
            // Значение обязано расти, поэтому счёт идёт по начатым заданиям.
            self.sender.send(&notification(
                "notifications/progress",
                json!({
                    "progressToken": token, "progress": done + 1, "total": total, "message": name,
                }),
            ));
        };
        let call = Call {
            cancel: &work.cancel,
            report: &report,
        };
        let settings = self.engine.settings();
        let language = work.request.language().unwrap_or(settings.language);
        // Сбой на одном документе не должен оставить клиента без ответа и
        // остановить остальные вызовы.
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let mut answer = self.engine.run(&work.request, &call)?;
            if let (Some(tab), ro_agent_access::Response::Tabs(result)) = (&self.tab, &mut answer) {
                result.tabs.retain(|info| &info.path == tab);
                for info in &mut result.tabs {
                    info.file = None;
                }
            }
            Ok::<_, ro_agent_access::Failure>(answer)
        }));
        self.free_place();
        let mut calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
        calls.remove(&work.id.to_string());
        drop(calls);
        let Ok(outcome) = outcome else {
            let problem = ProtocolError::new(INTERNAL_ERROR, "Internal error");
            return self.sender.send(&error(&work.id, &problem));
        };
        // На отменённый запрос протокол велит не отвечать. Если копия успела
        // записаться, повтор с тем же ключом это покажет.
        let is_dropped = matches!(&outcome, Err(failure) if failure.code == ErrorCode::Cancelled);
        if is_dropped || work.cancel.is_cancelled() {
            return;
        }
        let value = versions::complete(work.era, tools::outcome(outcome, language));
        self.sender.send(&result(&work.id, value));
    }

    fn take_place(&self) {
        let places = self.places.lock().unwrap_or_else(PoisonError::into_inner);
        let free = self.released.wait_while(places, |places| *places == 0);
        *free.unwrap_or_else(PoisonError::into_inner) -= 1;
    }

    fn free_place(&self) {
        *self.places.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        self.released.notify_one();
    }
}

enum Reply {
    Now(Value),
    Later(Box<Work>),
}
