use super::schema::one_shape;
use super::*;
use link_sandbox_client::namespace::{Action, Target};

impl Server {
    /// [`Server::dispatch`], for a caller that waits.
    pub(super) async fn called(&self, message: &Value) -> anyhow::Result<Value> {
        let mut message = message.clone();
        let call = Call::of(&mut message, None);
        self.dispatch(message, &call).await
    }

    /// [`Server::respond`], for a caller that waits.
    pub(super) async fn answer(&self, message: &Value) -> anyhow::Result<Value> {
        let mut message = message.clone();
        let call = Call::of(&mut message, None);
        self.respond(message, &call).await
    }
}

/// A broadcast joins what each target answered, never its envelope:
/// a typed copy as it is, else its text.
#[test]
fn a_broadcast_joins_each_answer_never_a_tool_result_in_another() {
    let run = json!({"content": [{"type": "text", "text": "r1 exit 0"}],
        "structuredContent": {"commands": [{"id": "r1"}]}});
    let schedule = json!({"content": [{"type": "text", "text": "no jobs"}]});
    let joined = answers::joined(vec![("run".into(), run), ("schedule".into(), schedule)]);
    assert_eq!(
        joined["structuredContent"],
        json!({"results": {"run": {"commands": [{"id": "r1"}]}, "schedule": "no jobs"}})
    );
    assert_eq!(
        joined["content"],
        json!([{"type": "text", "text": "run:\nr1 exit 0"},
            {"type": "text", "text": "schedule:\nno jobs"}])
    );
    assert_eq!(joined["isError"], false);
}
#[test]
fn question_schema_preserves_nested_validation_at_the_namespace_boundary() {
    let schema = serde_json::to_value(link_interactions::QuestionProposal::schema()).unwrap();
    assert!(!schema.to_string().contains("$ref"));
    let input = json!({"title":"Report", "questions":[{"id":"format", "prompt":"Format?",
        "answer_shape":{"kind":"choice","options":[{"id":"brief","label":"Brief","recommended":true}],
            "min_selected":1,"max_selected":1,"allow_other":true}}]});
    check_arguments(&input, &schema).unwrap();
    assert!(serde_json::from_value::<link_interactions::QuestionProposal>(input.clone()).is_ok());
    let mut invalid = input;
    invalid["owner"] = json!("another-owner");
    assert!(check_arguments(&invalid, &schema).is_err());
}
#[test]
fn several_providers_offer_one_object_schema() {
    let variants = [
        json!({"type": "object", "properties": {"id": {"type": "string", "description": "Its id."}, "kind": {"type": "string", "enum": ["run"]}}, "required": ["id", "kind"]}),
        json!({"type": "object", "properties": {"id": {"type": "string"}, "kind": {"type": "string", "enum": ["schedule"]}}, "required": ["id", "kind"]}),
        json!({"type": "object", "properties": {"kind": {"type": "string", "enum": ["other"]}}}),
    ];
    let schema = one_shape(&variants);
    for union in ["anyOf", "oneOf", "allOf"] {
        assert!(schema.get(union).is_none(), "{schema}");
    }
    assert_eq!(schema["type"], "object");
    assert_eq!(
        schema["properties"]["kind"]["enum"],
        json!(["run", "schedule", "other"])
    );
    assert_eq!(schema["properties"]["id"]["description"], "Its id.");
    assert_eq!(schema["required"], json!([]));
    assert_eq!(one_shape(&variants[..2])["required"], json!(["id", "kind"]));
}

#[test]
fn a_mutation_never_broadcasts_without_an_explicit_kind() {
    let action = Action {
        select: true,
        broadcast: false,
        unlisted: false,
        targets: [
            (
                "run".into(),
                Target {
                    server: "run-one".into(),
                    tool: "stop".into(),
                },
            ),
            (
                "schedule".into(),
                Target {
                    server: "scheduler-one".into(),
                    tool: "cancel".into(),
                },
            ),
        ]
        .into(),
    };
    assert!(selected(&action, None).is_err());
    assert!(selected(&action, Some("other")).is_err());
    assert_eq!(
        selected(&action, Some("schedule")).unwrap()[0].1.tool,
        "cancel"
    );
    assert_eq!(
        selected(
            &Action {
                broadcast: true,
                unlisted: false,
                ..action
            },
            None
        )
        .unwrap()
        .len(),
        2
    );
}
