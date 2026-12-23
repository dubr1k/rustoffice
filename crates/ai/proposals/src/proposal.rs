//! Проверенное предложение, которое ждёт решения пользователя.

use ro_ai_context::{Context, Freshness};
use ro_commands::{Change, CommandError, Edit, Plan, is_within, plan};
use ro_documents::OpenDocument;
use ro_i18n::{Language, Localize, Phrase, localized_error, tr};

use crate::Answer;
use crate::reply::{order, parse};

const LABEL: Phrase = Phrase::new("Предложение помощника", "Assistant suggestion");

/// Одна правка модели и её точный результат.
#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub edit: Edit,
    pub changes: Vec<Change>,
    /// Пользователь может отказаться от части правок.
    pub is_accepted: bool,
}

impl Suggestion {
    /// Нашла ли проверка в результате что-то сомнительное.
    pub fn has_doubts(&self) -> bool {
        self.changes.iter().any(|change| !change.doubts.is_empty())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub context: Context,
    /// Пояснение модели или ответ на вопрос.
    pub answer: String,
    /// Он же со ссылками на места документа.
    pub cited: Answer,
    pub suggestions: Vec<Suggestion>,
    /// Что изменится вслед за выбранными правками, например итоги таблицы.
    pub consequences: Vec<Change>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProposalError {
    /// В ответе нет объекта JSON нужного вида.
    NotJson,
    TooMany,
    UnknownOperation(String),
    /// Операция известна, но записана неверно.
    InvalidOperation(String),
    /// Правка задевает то, что пользователь не выделял.
    OutOfScope(String),
    Invalid(CommandError),
    /// Документ изменился, предложение нужно проверить заново.
    Outdated,
    /// Изменился сам выделенный фрагмент или это другой документ.
    Lost,
    /// Не выбрано ни одной правки.
    Nothing,
}

impl From<CommandError> for ProposalError {
    fn from(error: CommandError) -> Self {
        Self::Invalid(error)
    }
}

impl Proposal {
    /// Проверяет ответ на копии документа. Если хотя бы одна правка
    /// недопустима, отклоняется весь ответ, а документ остаётся прежним.
    pub fn read(
        document: &OpenDocument,
        context: &Context,
        reply: &str,
        language: Language,
    ) -> Result<Self, ProposalError> {
        let reply = parse(context, reply, language)?;
        let suggestions = reply.edits.into_iter().map(|edit| Suggestion {
            edit,
            changes: Vec::new(),
            is_accepted: true,
        });
        let mut proposal = Self {
            context: context.clone(),
            cited: Answer::read(context, &reply.answer, language),
            answer: reply.answer,
            suggestions: suggestions.collect(),
            consequences: Vec::new(),
        };
        proposal.refresh(document, language)?;
        // Модели часто возвращают и то, что менять не стали.
        let has_effect = |known: &Suggestion| {
            known
                .changes
                .iter()
                .any(|change| change.before != change.after)
        };
        proposal.suggestions.retain(has_effect);
        // Сомнительную правку человек включает сам, когда посмотрит на неё.
        let mut is_doubted = false;
        for known in &mut proposal.suggestions {
            known.is_accepted = !known.has_doubts();
            is_doubted |= known.has_doubts();
        }
        if is_doubted {
            proposal.refresh(document, language)?;
        }
        Ok(proposal)
    }

    /// Заново проверяет правки в нынешнем состоянии документа. `true` — показ
    /// остался прежним, `false` — его нужно посмотреть ещё раз.
    pub fn refresh(
        &mut self,
        document: &OpenDocument,
        language: Language,
    ) -> Result<bool, ProposalError> {
        let context = match self.context.freshness(document) {
            Freshness::Current => self.context.clone(),
            Freshness::Moved => {
                let context = self.context.refreshed(document);
                context.map_err(|_| ProposalError::Lost)?
            }
            Freshness::Changed | Freshness::Foreign => return Err(ProposalError::Lost),
        };
        let all: Vec<usize> = (0..self.suggestions.len()).collect();
        let (full, places) = self.plan(document, &context, &all, language)?;
        let mut changes = vec![Vec::new(); self.suggestions.len()];
        for change in full.changes {
            if let Some(place) = change.edit {
                changes[places[place]].push(change);
            }
        }
        let accepted = self.accepted();
        let consequences = match accepted.len() == all.len() {
            true => full.consequences,
            false => {
                self.plan(document, &context, &accepted, language)?
                    .0
                    .consequences
            }
        };
        let is_same = self.consequences == consequences
            && self
                .suggestions
                .iter()
                .zip(&changes)
                .all(|(known, changes)| known.changes == *changes);
        for (known, changes) in self.suggestions.iter_mut().zip(changes) {
            known.changes = changes;
        }
        self.consequences = consequences;
        self.context = context;
        Ok(is_same)
    }

    /// Применяет выбранные правки одним шагом отмены.
    pub fn apply(
        &self,
        document: &mut OpenDocument,
        language: Language,
    ) -> Result<usize, ProposalError> {
        match self.context.freshness(document) {
            Freshness::Current => {}
            Freshness::Moved => return Err(ProposalError::Outdated),
            Freshness::Changed | Freshness::Foreign => return Err(ProposalError::Lost),
        }
        let accepted = self.accepted();
        if accepted.is_empty() {
            return Err(ProposalError::Nothing);
        }
        let (plan, _) = self.plan(document, &self.context, &accepted, language)?;
        plan.apply(document)?;
        Ok(accepted.len())
    }

    fn accepted(&self) -> Vec<usize> {
        let known = self.suggestions.iter().enumerate();
        known
            .filter_map(|(index, known)| known.is_accepted.then_some(index))
            .collect()
    }

    /// План и номера предложений в порядке их применения.
    fn plan(
        &self,
        document: &OpenDocument,
        context: &Context,
        chosen: &[usize],
        language: Language,
    ) -> Result<(Plan, Vec<usize>), ProposalError> {
        let edits: Vec<&Edit> = chosen
            .iter()
            .map(|index| &self.suggestions[*index].edit)
            .collect();
        for edit in &edits {
            if !is_within(document, edit, &context.scope) {
                return Err(ProposalError::OutOfScope(target(edit)));
            }
        }
        let order = order(context.kind, &edits);
        let ordered: Vec<Edit> = order.iter().map(|place| edits[*place].clone()).collect();
        let places = order.into_iter().map(|place| chosen[place]).collect();
        Ok((plan(document, &ordered, LABEL, language)?, places))
    }
}

/// Адрес правки для сообщения об отказе.
fn target(edit: &Edit) -> String {
    let value = serde_json::to_value(edit).unwrap_or_default();
    let at = value["at"].as_str().unwrap_or_else(|| edit.name());
    at.to_owned()
}

impl Localize for ProposalError {
    fn localize(&self, language: Language) -> String {
        let plain = |russian: &str, english: &str| language.pick(russian, english).to_owned();
        match self {
            Self::NotJson => plain(
                "модель ответила не в том виде, повторите запрос или выберите другую модель",
                "the model answered in a wrong form, ask again or choose another model",
            ),
            Self::TooMany => plain(
                "модель предложила слишком много правок, выделите меньше",
                "the model suggested too many changes, select less",
            ),
            Self::UnknownOperation(name) => tr!(
                language,
                "ответ отклонён: операция «{name}» здесь не разрешена",
                "the answer was rejected: the operation \"{name}\" is not allowed here"
            ),
            Self::InvalidOperation(name) => tr!(
                language,
                "ответ отклонён: операция «{name}» записана неверно",
                "the answer was rejected: the operation \"{name}\" is malformed"
            ),
            Self::OutOfScope(at) => tr!(
                language,
                "ответ отклонён: правка «{at}» выходит за выделение",
                "the answer was rejected: the change \"{at}\" goes outside the selection"
            ),
            Self::Invalid(error) => {
                let reason = error.localize(language);
                tr!(
                    language,
                    "ответ отклонён: {reason}",
                    "the answer was rejected: {reason}"
                )
            }
            Self::Outdated => plain(
                "документ изменился, проверьте предложение ещё раз",
                "the document has changed, review the suggestion again",
            ),
            Self::Lost => plain(
                "выделенный фрагмент изменился, повторите запрос",
                "the selected fragment has changed, ask again",
            ),
            Self::Nothing => plain("не выбрано ни одной правки", "no changes are chosen"),
        }
    }
}

localized_error!(ProposalError);
