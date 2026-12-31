//! What a request to OpenRouter says of the hosts it may reach: OpenRouter
//! routes each request to one of several hosts of a model, and only the
//! request itself says which may see the prompt.

use crate::policy::Data;
use serde_json::{Value, json};

/// Asks `request` to reach only hosts that keep `rule`: `data_collection`
/// is always `deny`, whatever the request said, so no host that trains on
/// prompts is used, and `zdr` is true under `zero_retention`, so only a
/// host that keeps nothing is. A request that already asks for `zdr`
/// keeps it. Under `training_allowed` the request is left as it is.
/// Returns whether the request changed.
pub fn route_private(request: &mut Value, rule: Data) -> bool {
    if rule == Data::TrainingAllowed {
        return false;
    }
    let Some(object) = request.as_object_mut() else {
        return false;
    };
    let before = object.get("provider").cloned();
    let provider = object
        .entry("provider")
        .and_modify(|v| {
            if !v.is_object() {
                *v = json!({});
            }
        })
        .or_insert_with(|| json!({}));
    let Some(provider) = provider.as_object_mut() else {
        return false;
    };
    provider.insert("data_collection".into(), json!("deny"));
    if rule == Data::ZeroRetention {
        provider.insert("zdr".into(), json!(true));
    }
    object.get("provider") != before.as_ref()
}

/// The same asked of a request Link builds, as the `provider` object;
/// none where the owner allows training.
pub fn provider(rule: Data) -> Option<Value> {
    let mut request = json!({});
    route_private(&mut request, rule).then(|| request["provider"].take())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_request_denies_data_collection_whatever_it_said() {
        let mut plain = json!({"model": "m"});
        assert!(route_private(&mut plain, Data::NoTraining));
        assert_eq!(plain["provider"], json!({"data_collection": "deny"}));
        let mut loosened = json!({"provider": {"data_collection": "allow", "order": ["x"]}});
        assert!(route_private(&mut loosened, Data::NoTraining));
        assert_eq!(loosened["provider"]["data_collection"], "deny");
        assert_eq!(loosened["provider"]["order"], json!(["x"]));
        let mut odd = json!({"provider": "anything"});
        route_private(&mut odd, Data::NoTraining);
        assert_eq!(odd["provider"], json!({"data_collection": "deny"}));
        let mut done = json!({"provider": {"data_collection": "deny"}});
        assert!(!route_private(&mut done, Data::NoTraining));
    }

    #[test]
    fn zero_retention_asks_for_hosts_that_keep_nothing() {
        let mut request = json!({});
        route_private(&mut request, Data::ZeroRetention);
        assert_eq!(
            request["provider"],
            json!({"data_collection": "deny", "zdr": true})
        );
        // Without the rule a request's own `zdr` stays.
        let mut own = json!({"provider": {"zdr": true}});
        route_private(&mut own, Data::NoTraining);
        assert_eq!(own["provider"]["zdr"], true);
        assert_eq!(provider(Data::ZeroRetention).unwrap()["zdr"], true);
        // Lifted by the owner, the request is left as the program sent it.
        let mut allowed = json!({"provider": {"data_collection": "allow"}});
        assert!(!route_private(&mut allowed, Data::TrainingAllowed));
        assert_eq!(allowed["provider"]["data_collection"], "allow");
        assert_eq!(provider(Data::TrainingAllowed), None);
    }

    #[test]
    fn a_data_policy_404_from_openrouter_alone_is_no_host() {
        use super::super::no_host;
        let why = "No endpoints found matching your data policy (Zero data retention)";
        assert!(no_host("openrouter", 404, why));
        assert!(!no_host("openrouter", 404, "No endpoints found for x"));
        assert!(!no_host("openrouter", 500, why));
        assert!(!no_host("openai", 404, why));
    }
}
