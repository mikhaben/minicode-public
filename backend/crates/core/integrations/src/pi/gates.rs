use serde_json::{Value, json};

use super::extension::CHECKPOINT_TITLE;
use minicode_harness::api::{CallEnd, EditReceipt, GateCall, PatchRule, Written};
use minicode_harness::shared::gate_ops::GateOp;

pub(crate) fn checkpoint(frame: &Value) -> Option<(GateOp, Value)> {
    if frame.get("method").and_then(Value::as_str) != Some("input")
        || frame.get("title").and_then(Value::as_str) != Some(CHECKPOINT_TITLE)
    {
        return None;
    }
    let id = frame.get("id").and_then(Value::as_str)?;
    let reply = json!({"type": "extension_ui_response", "id": id, "value": "proceed"});
    let payload: Value = frame
        .get("placeholder")
        .and_then(Value::as_str)
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or(Value::Null);
    Some((op(&payload), reply))
}

fn op(payload: &Value) -> GateOp {
    let event = payload.get("event").unwrap_or(&Value::Null);
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    let Some(call_id) = text(event, "toolCallId") else {
        return GateOp::None;
    };
    let input = event.get("input").unwrap_or(&Value::Null);
    let path = text(input, "path");
    match payload.get("phase").and_then(Value::as_str) {
        Some("tool_call") => GateOp::Before(GateCall {
            call_id,
            paths: path.into_iter().collect(),
        }),
        Some("tool_result") => {
            if event.get("isError").and_then(Value::as_bool) == Some(true) {
                return GateOp::Closed {
                    call_id,
                    end: CallEnd::Failed,
                };
            }
            let written = match text(event, "toolName").as_deref() {
                Some("edit") => match event.pointer("/details/patch").and_then(Value::as_str) {
                    Some(patch) => Written::Patch {
                        patch: patch.to_owned(),
                        rule: PatchRule::PiNormalized,
                    },
                    None => Written::Unknown,
                },
                Some("write") => match text(input, "content") {
                    Some(content) => Written::Text {
                        content,
                        rule: PatchRule::Exact,
                    },
                    None => Written::Unknown,
                },
                _ => Written::Unknown,
            };
            let receipts = path
                .map(|path| EditReceipt {
                    path,
                    original: None,
                    written,
                })
                .into_iter()
                .collect();
            GateOp::After { call_id, receipts }
        }
        _ => GateOp::None,
    }
}
