//! Why a turn failed. Each harness passes a provider's refusal on in words
//! of its own, and some end the turn as if those words were an answer. So
//! the model bridge, which had the refusal itself, is asked.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use agent_client_protocol as sdk;
use agent_client_protocol::schema::v1::{PromptResponse, StopReason};
use link_connection_contract::acp::Failed;
use link_format::sentence;
use link_model_contract::chat::client::canonical;
use link_model_contract::chat::refusal::Refused;
use link_model_contract::route::refusal::{address, asking};

/// The longest the bridge is waited for, before the turn fails in the
/// harness's own words.
const WAIT: Duration = Duration::from_secs(5);

/// The turns running, and where to ask why one failed.
pub(crate) struct Turns {
    models: Option<String>,
    running: Mutex<Vec<Weak<AtomicBool>>>,
}

/// One turn, from when its prompt goes to the harness.
pub(crate) struct Turn {
    /// Whether another ran at any time beside it.
    beside: Arc<AtomicBool>,
    began: Instant,
}

impl Turns {
    /// Asking at the address in this program's environment, if any.
    pub(crate) fn here() -> Self {
        Self::at(address())
    }

    pub(crate) fn at(models: Option<String>) -> Self {
        let running = Mutex::default();
        Self { models, running }
    }

    /// Whether there's anywhere to ask, so that a turn may turn out refused.
    pub(crate) fn asks(&self) -> bool {
        self.models.is_some()
    }

    pub(crate) fn begin(&self) -> Turn {
        let mut running = crate::harness::lock(&self.running);
        running.retain(|turn| turn.strong_count() > 0);
        let others: Vec<_> = running.iter().filter_map(Weak::upgrade).collect();
        let beside = Arc::new(AtomicBool::new(!others.is_empty()));
        for other in others {
            other.store(true, Ordering::SeqCst);
        }
        running.push(Arc::downgrade(&beside));
        let began = Instant::now();
        Turn { beside, began }
    }

    /// What `turn` came to, which `answered` as the harness says: a
    /// failure with the refusal behind it, when it's known to be this
    /// turn's own. A turn beside it may be the one that was refused, unless
    /// this one tells the refusal's words, which are never an answer. `said`
    /// is its last words, if they're held. They go where the harness's own
    /// do, and `said` is emptied, unless they're known to be its model's.
    pub(crate) async fn ended(
        &self,
        turn: Turn,
        answered: sdk::Result<PromptResponse>,
        said: &mut Option<String>,
    ) -> sdk::Result<PromptResponse> {
        let cancelled =
            matches!(&answered, Ok(answer) if answer.stop_reason == StopReason::Cancelled);
        if cancelled {
            return answered;
        }
        let refused = self.refused(turn.began.elapsed()).await;
        let told = said.as_deref().is_some_and(|said| refused.is_in(said));
        // Another may have begun, and been refused, while it was asked.
        if turn.beside.load(Ordering::SeqCst) && !told {
            return answered;
        }
        let models = said.as_deref().is_none_or(|said| answers(&refused, said));
        let Some(refusal) = refused.refusal else {
            return match said.take_if(|_| told) {
                Some(words) => in_its_own_words(answered, words, false),
                None => answered,
            };
        };
        if answered.is_ok() && !refused.alone && !told {
            return answered;
        }
        let said = match models {
            true => None,
            false => said.take(),
        };
        let why = match &answered {
            Err(err) => match (Failed::said(err), said) {
                (why, Some(said)) if !why.contains(said.trim()) => format!("{why}: {said}"),
                (why, _) => why,
            },
            Ok(_) => said.unwrap_or_else(|| match refused.answered {
                true => "the model answered, then refused a later request".into(),
                false => "the model refused, and the harness said so itself".into(),
            }),
        };
        Err(Failed {
            why,
            refusal,
            answered: refused.answered,
        }
        .into())
    }

    async fn refused(&self, within: Duration) -> Refused {
        let Some(models) = &self.models else {
            return Refused::default();
        };
        let asked = async {
            canonical::get::<Refused>(&canonical::client()?, models, &asking(within)).await
        };
        match tokio::time::timeout(WAIT, asked).await {
            Ok(Ok(refused)) => refused,
            Ok(Err(err)) => {
                crate::warned(sentence!("Asking why a turn ended failed."), &err);
                Refused::default()
            }
            Err(late) => {
                crate::warned(sentence!("Asking why a turn ended took too long."), &late);
                Refused::default()
            }
        }
    }
}

/// A turn that `answered` as the harness says, having said `own` in its own
/// words: a failure with those beside it, so no chat reads them as its
/// model's answer. One a person `stopped`, or cut at its longest, ended as
/// it says, and the words go to the log.
pub(crate) fn in_its_own_words(
    answered: sdk::Result<PromptResponse>,
    own: String,
    stopped: bool,
) -> sdk::Result<PromptResponse> {
    match answered {
        Ok(answer) if stopped || answer.stop_reason == StopReason::MaxTokens => {
            crate::warned(sentence!("The harness said why a turn ended."), &own);
            Ok(answer)
        }
        Ok(_) => Err(sdk::Error::internal_error().data(own)),
        Err(err) => {
            let why = Failed::said(&err);
            Err(err.data(match own.contains(&why) {
                true => own,
                false => format!("{why}: {own}"),
            }))
        }
    }
}

/// Whether `said`, a refused turn's last words while they're held, are its
/// model's answer: only when a call was answered then, and they're known to
/// hold nothing of the refusal's.
pub(crate) fn answers(refused: &Refused, said: &str) -> bool {
    let refusal = refused.refusal.as_ref();
    refused.answered && refusal.is_some_and(|refusal| refusal.is_not_in(said))
}
