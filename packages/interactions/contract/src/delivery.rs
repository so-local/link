use crate::{QuestionSet, identity::*};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DomainDescriptor {
    pub id: DomainId,
    pub parent: Option<DomainId>,
    pub label: String,
    pub sources: Vec<SourceId>,
    pub authorization: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceCapabilities {
    pub confirmation: bool,
    pub text: bool,
    pub choice: bool,
    pub sets: bool,
    pub free_response: bool,
    pub max_review_bytes: usize,
    pub inline: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delivery {
    pub id: DeliveryId,
    pub request: RequestId,
    pub route: String,
    pub surface: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeliveryEnvelope {
    pub question: QuestionSet,
    /// The conversation it was asked in, where its asker knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<String>,
    pub delivery: Delivery,
    /// Owner surfaces only. This value is never returned to a model/source.
    pub response_code: String,
}
