//! The tools a namespace lists: each action with every original it reaches,
//! as one.

use std::sync::atomic::Ordering;

use link_format::WithinExt;
use link_sandbox_bridge::meta::READS_META;
use link_sandbox_client::namespace::INCOMPLETE_META;
use serde_json::{Value, json};

use super::{Server, schema::one_shape, word};

impl Server {
    pub(super) async fn listed(&self) -> anyhow::Result<Value> {
        let (peers, unavailable) = self.peers(self.reached()).await;
        let mut tools = Vec::new();
        // An unlisted action is offered to no one: only its name reaches it.
        for (name, action) in self.namespace.actions.iter().filter(|(_, a)| !a.unlisted) {
            let mut variants = Vec::new();
            let mut description = Vec::new();
            // It only reads when every original it reaches says so, and
            // by Link's word when every one of them is Link's.
            let mut reads = true;
            let mut ours = true;
            for (kind, target) in &action.targets {
                let Some(original) = peers
                    .get(&target.server)
                    .and_then(|peer| peer.offered.get(&target.tool))
                else {
                    // Nobody knows what it does.
                    ours = false;
                    continue;
                };
                let mut schema = original
                    .get("inputSchema")
                    .cloned()
                    .within("a tool without its input schema")?;
                if action.select || action.targets.len() > 1 {
                    schema["properties"]
                        .as_object_mut()
                        .within("an input schema without properties")?
                        .insert("kind".into(), json!({"type": "string", "enum": [kind]}));
                    if !action.broadcast && action.targets.len() > 1 {
                        let required = schema
                            .as_object_mut()
                            .within("an input schema object")?
                            .entry("required")
                            .or_insert_with(|| json!([]));
                        required
                            .as_array_mut()
                            .within("a required array")?
                            .push(json!("kind"));
                    }
                }
                reads &= original.pointer("/annotations/readOnlyHint") == Some(&json!(true));
                ours &= original["_meta"][READS_META] == true;
                variants.push(schema);
                description.push(format!(
                    "{kind}: {}",
                    original
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or(&target.tool)
                ));
            }
            if variants.is_empty() {
                continue;
            }
            let schema = if variants.len() == 1 {
                variants.remove(0)
            } else {
                one_shape(&variants)
            };
            let mut tool =
                json!({"name": name, "description": description.join("\n"), "inputSchema": schema});
            if reads {
                tool["annotations"] = json!({"readOnlyHint": true});
            }
            if ours && let Some(tool) = tool.as_object_mut() {
                word::mark_reading(tool);
            }
            tools.push(tool);
        }
        let mut listed = json!({"tools": tools});
        if !unavailable.is_empty() || self.lacking.load(Ordering::Relaxed) {
            listed["_meta"] = json!({INCOMPLETE_META: true});
        }
        Ok(listed)
    }
}
