use serde_json::{Value, json};

use minicode_harness::api::{CallEnd, EditReceipt, GATE_TIMEOUT_S, GateCall, PatchRule, Written};
pub(crate) use minicode_harness::shared::gate_ops::GateOp;

const MATCHER: &str = "Edit|Write|MultiEdit|NotebookEdit";

const PRE: &str = "minicode-checkpoint-pre";
const POST: &str = "minicode-checkpoint-post";
const FAILURE: &str = "minicode-checkpoint-failure";

pub(crate) fn initialize_hooks() -> Value {
    let hook = |id: &str| json!([{"matcher": MATCHER, "hookCallbackIds": [id], "timeout": GATE_TIMEOUT_S}]);
    json!({
        "PreToolUse": hook(PRE),
        "PostToolUse": hook(POST),
        "PostToolUseFailure": hook(FAILURE),
    })
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Gate {
    pub op: GateOp,
    pub reply: Value,
}

fn str_at<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn unified(hunks: &Value) -> Option<String> {
    let mut out = String::new();
    for hunk in hunks.as_array()? {
        let number = |key: &str| hunk.get(key).and_then(Value::as_u64);
        out.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            number("oldStart")?,
            number("oldLines")?,
            number("newStart")?,
            number("newLines")?
        ));
        for line in hunk.get("lines")?.as_array()? {
            out.push_str(line.as_str()?);
            out.push('\n');
        }
    }
    Some(out)
}

fn receipt(tool: &str, path: &str, input: &Value, response: &Value) -> EditReceipt {
    let original = |key: &str| str_at(response, key).map(str::to_owned);
    if response.get("staged").and_then(Value::as_bool) == Some(true) {
        return EditReceipt {
            path: path.to_owned(),
            original: None,
            written: Written::Nothing,
        };
    }
    let (original, written) = match tool {
        "Edit" | "MultiEdit" => match response.get("structuredPatch").and_then(unified) {
            Some(patch) => (
                original("originalFile"),
                Written::Patch {
                    patch,
                    rule: PatchRule::ClaudeNormalized,
                },
            ),
            None => (None, Written::Unknown),
        },
        "Write" => match str_at(input, "content") {
            Some(content) => (
                original("originalFile"),
                Written::Text {
                    content: content.to_owned(),
                    rule: PatchRule::ClaudeNormalized,
                },
            ),
            None => (None, Written::Unknown),
        },
        "NotebookEdit" => match str_at(response, "updated_file") {
            Some(content) => (
                original("original_file"),
                Written::Text {
                    content: content.to_owned(),
                    rule: PatchRule::Exact,
                },
            ),
            None => (None, Written::Unknown),
        },
        _ => (None, Written::Unknown),
    };
    EditReceipt {
        path: path.to_owned(),
        original,
        written,
    }
}

pub(crate) fn hook_op(callback: &str, input: &Value) -> GateOp {
    let Some(call_id) = str_at(input, "tool_use_id").map(str::to_owned) else {
        return GateOp::None;
    };
    let tool = str_at(input, "tool_name").unwrap_or_default();
    let tool_input = input.get("tool_input").unwrap_or(&Value::Null);
    let path = str_at(tool_input, "file_path")
        .or_else(|| str_at(tool_input, "notebook_path"))
        .map(str::to_owned);
    match callback {
        PRE => GateOp::Before(GateCall {
            call_id,
            paths: path.into_iter().collect(),
        }),
        POST => {
            let response = input.get("tool_response").unwrap_or(&Value::Null);
            let receipts = path
                .map(|path| receipt(tool, &path, tool_input, response))
                .into_iter()
                .collect();
            GateOp::After { call_id, receipts }
        }
        FAILURE => GateOp::Closed {
            call_id,
            end: CallEnd::Failed,
        },
        _ => GateOp::None,
    }
}
