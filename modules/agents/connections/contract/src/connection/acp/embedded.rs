//! The files an app embeds in a prompt ([`crate::relay_acp`]), saved as a
//! chat's are.

use crate::connection::Bridge;
use crate::connection::parts::{Held, MEDIA, said_of, take};
use crate::connection::saving::Download;
use crate::constants::{DISK_RESERVE, TEXT_MAX};

/// `line`, an app's JSON-RPC message ([`crate::relay_acp`]), each file a
/// prompt of it embeds saved as a chat's is ([`crate::holding`]): one the model
/// takes stays, and every other is named in a text block in its place.
/// A line that embeds none goes on as it came.
pub(crate) async fn prompt_saved(bridge: &Bridge, line: String) -> String {
    use serde_json::{Value, json};
    if bridge.files.is_none() {
        return line;
    }
    let Ok(mut message) = serde_json::from_str::<Value>(&line) else {
        // For the harness to refuse.
        return line;
    };
    if message["method"] != "session/prompt" {
        return line;
    }
    // Indexing mutably would panic where `params` isn't an object.
    let prompt = message
        .get_mut("params")
        .and_then(|params| params.get_mut("prompt"));
    let Some(prompt) = prompt.and_then(Value::as_array_mut) else {
        return line;
    };
    let (mut kept, mut saved, mut left) = (Vec::new(), Vec::new(), Vec::new());
    let (mut parts, mut text_room, mut changed) = (0, TEXT_MAX, false);
    for mut block in std::mem::take(prompt) {
        // A text already read whole, whatever its app calls it.
        if block["type"] == "resource"
            && block["resource"]["text"].is_string()
            && let Some(media) = block["resource"]["mimeType"].as_str()
            && !MEDIA.contains(&media)
        {
            block["resource"]["mimeType"] = json!("text/plain");
            changed = true;
        }
        let Some(file) = embedded(&block) else {
            kept.push(block);
            continue;
        };
        changed = true;
        let called = file.called();
        let get = |bytes: Vec<u8>, mut into: Download| async move {
            into.write(&bytes)?;
            Ok(into)
        };
        let taking = take(
            bridge,
            &file,
            &get,
            &called,
            parts,
            &mut text_room,
            DISK_RESERVE,
        );
        match taking.await {
            Ok(taken) => {
                saved.extend(taken.saved);
                left.extend(taken.full);
                if let Some(part) = taken.part {
                    parts += 1;
                    let resource = block["type"] == "resource";
                    match resource {
                        true => block["resource"]["mimeType"] = json!(part.media),
                        false => block["mimeType"] = json!(part.media),
                    }
                    kept.push(block);
                }
            }
            Err(why) => left.push(why),
        }
    }
    let said = said_of(&saved, &left);
    if !said.is_empty() {
        kept.push(json!({"type": "text", "text": said.join("\n\n")}));
    }
    *prompt = kept;
    match changed {
        true => message.to_string(),
        false => line,
    }
}

/// The file a prompt's `block` embeds, its bytes in base64: an image,
/// audio or a resource's blob. One whose data isn't base64 is none, for
/// the harness to refuse.
fn embedded(block: &serde_json::Value) -> Option<Held<Vec<u8>>> {
    use base64::Engine as _;
    let (holds, data, otherwise) = match block["type"].as_str()? {
        "image" => (block, "data", "image/png"),
        "audio" => (block, "data", "audio/wav"),
        "resource" => (&block["resource"], "blob", "application/octet-stream"),
        _ => return None,
    };
    let data = holds[data].as_str()?.trim();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    let name = holds["uri"]
        .as_str()
        .and_then(|uri| uri.rsplit('/').find(|part| !part.is_empty()));
    Some(Held {
        media: holds["mimeType"].as_str().unwrap_or(otherwise).to_string(),
        name: name.map(str::to_string),
        size: Some(bytes.len() as u64),
        at: bytes,
    })
}
