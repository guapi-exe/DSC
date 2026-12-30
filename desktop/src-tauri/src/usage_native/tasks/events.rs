use super::{Kind, Phase};
use serde_json::Value;

pub(super) enum Change<'a> {
    Start(&'a str),
    User(&'a str),
    Working(&'static str),
    Wait(&'a str, &'static str, bool),
    Reply(&'a str),
    Stop(Phase),
    Title(&'a str),
    Subagent,
}
use Change::*;

fn string<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn text(v: &Value) -> &str {
    if let Some(t) = v.as_str() {
        return t;
    }
    v.as_array()
        .and_then(|a| {
            a.iter().find_map(|b| {
                if matches!(string(b, "type"), "text" | "input_text" | "") {
                    b["text"].as_str()
                } else {
                    None
                }
            })
        })
        .unwrap_or("")
}
fn tool(name: &str) -> &'static str {
    match name {
        "Read" | "Grep" | "Glob" | "read_file" | "list_dir" | "search_file_content" => "查阅文件",
        "Edit" | "Write" | "MultiEdit" | "apply_patch" | "replace" | "write_file" => "编辑文件",
        "Bash" | "exec_command" | "shell" | "shell_command" | "run_shell_command" => "执行命令",
        "web_search" | "web_search_call" | "WebSearch" | "WebFetch" => "检索资料",
        "Task" | "Agent" | "spawn_agent" | "wait_agent" => "协同处理",
        _ => "使用工具",
    }
}
fn codex(v: &Value) -> Option<Change<'_>> {
    let p = &v["payload"];
    let ty = string(p, "type");
    let call = string(p, "call_id");
    Some(match string(v, "type") {
        "session_meta"
            if p["source"].get("subagent").is_some()
                || p["agent_path"]
                    .as_str()
                    .is_some_and(|s| s != "/root" && !s.is_empty()) =>
        {
            Subagent
        }
        "turn_context" if !string(p, "turn_id").is_empty() => Start(string(p, "turn_id")),
        "event_msg" => match ty {
            "task_started" | "turn_started" => Start(string(p, "turn_id")),
            "user_message"
                if string(p, "message")
                    .trim_start()
                    .starts_with("<send_user_message_question_reply>") =>
            {
                Reply("")
            }
            "user_message" => User(string(p, "message")),
            "task_complete" | "turn_complete" => Stop(Phase::Done),
            "turn_aborted" | "task_cancelled" => Stop(Phase::Stopped),
            "task_failed" | "turn_failed" => Stop(Phase::Failed),
            "request_user_input" | "elicitation_request" => Wait(call, "等待回答", false),
            "exec_approval_request" | "apply_patch_approval_request" | "request_permissions" => {
                Wait(call, "等待授权", false)
            }
            "user_input_response" | "approval_response" | "exec_approval_response" => Reply(call),
            "agent_message" | "token_count" => Working("处理中"),
            _ => return None,
        },
        "response_item" => match ty {
            "message" if p["role"] == "user" => {
                let t = text(&p["content"]).trim();
                if t.starts_with("<send_user_message_question_reply>") {
                    Reply("")
                } else if t.is_empty() || t.starts_with('<') || t.starts_with("# AGENTS.md") {
                    return None;
                } else {
                    User(t)
                }
            }
            "function_call" | "custom_tool_call" => {
                let name = string(p, "name").rsplit('.').next().unwrap_or("");
                match name {
                    "request_user_input" => Wait(call, "等待回答", false),
                    "request_user_input_async" | "send_user_message_async"
                        if name == "request_user_input_async"
                            || string(p, "arguments").contains("questionItemId") =>
                    {
                        Wait(call, "等待回答", true)
                    }
                    "request_permissions" => Wait(call, "等待授权", false),
                    _ => Working(tool(name)),
                }
            }
            "function_call_output" | "custom_tool_call_output" => Reply(call),
            "web_search_call" => Working("检索资料"),
            _ => return None,
        },
        _ => return None,
    })
}

fn claude(v: &Value) -> Option<Change<'_>> {
    if v["isSidechain"] == true {
        return None;
    }
    let msg = &v["message"];
    let blocks = msg["content"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    Some(match string(v, "type") {
        "custom-title" => Title(string(v, "customTitle")),
        "user" if v["isMeta"] != true => {
            if let Some(result) = blocks.iter().find(|b| b["type"] == "tool_result") {
                Reply(string(result, "tool_use_id"))
            } else {
                let t = text(&msg["content"]).trim();
                if t.starts_with("[Request interrupted by user") {
                    Stop(Phase::Stopped)
                } else if t.is_empty() || t.starts_with('<') {
                    return None;
                } else {
                    User(t)
                }
            }
        }
        "assistant" => {
            if v["isApiErrorMessage"] == true {
                Stop(Phase::Failed)
            } else if let Some(b) = blocks.iter().find(|b| {
                b["type"] == "tool_use"
                    && matches!(string(b, "name"), "AskUserQuestion" | "ExitPlanMode")
            }) {
                Wait(
                    string(b, "id"),
                    if b["name"] == "ExitPlanMode" {
                        "等待授权"
                    } else {
                        "等待回答"
                    },
                    false,
                )
            } else if let Some(b) = blocks.iter().find(|b| b["type"] == "tool_use") {
                Working(tool(string(b, "name")))
            } else if msg["stop_reason"] == "end_turn" {
                Stop(Phase::Done)
            } else {
                Working("生成回复")
            }
        }
        "system" if v["subtype"] == "turn_duration" => Stop(Phase::Done),
        "result" => Stop(if v["is_error"] == true {
            Phase::Failed
        } else {
            Phase::Done
        }),
        "notification" if v["notification_type"] == "permission_prompt" => {
            Wait("", "等待授权", false)
        }
        _ => return None,
    })
}
fn copilot(v: &Value) -> Option<Change<'_>> {
    let d = &v["data"];
    Some(match string(v, "type") {
        "user.message" if d["source"] != "system" => User(string(d, "content")),
        "session.title_changed" => Title(string(d, "title")),
        "assistant.turn_start" => Working("处理中"),
        "tool.execution_start" => Working(tool(string(d, "toolName"))),
        "permission.requested" => Wait(string(d, "requestId"), "等待授权", false),
        "user_input.requested" | "elicitation.requested" => {
            Wait(string(d, "requestId"), "等待回答", false)
        }
        "user_input.completed"
        | "user_input.responded"
        | "elicitation.completed"
        | "permission.completed"
        | "permission.responded" => Reply(string(d, "requestId")),
        "session.idle" if d["aborted"] == true => Stop(Phase::Stopped),
        "session.idle" | "session.task_complete" => Stop(Phase::Done),
        "session.error" => Stop(Phase::Failed),
        "abort" | "session.abort" => Stop(Phase::Stopped),
        // A turn is one model call, not necessarily a finished task.
        _ => return None,
    })
}
fn gemini(v: &Value) -> Option<Change<'_>> {
    Some(match string(v, "type") {
        "user" => User(text(&v["content"])),
        "gemini" => {
            let tools = v["toolCalls"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            if let Some(b) = tools.iter().find(|b| {
                matches!(
                    string(b, "status"),
                    "awaiting_approval" | "awaiting_approval_response"
                )
            }) {
                Wait(string(b, "id"), "等待授权", false)
            } else if let Some(b) = tools.last() {
                if matches!(
                    string(b, "status"),
                    "success" | "cancelled" | "error" | "executing"
                ) {
                    Reply(string(b, "id"))
                } else {
                    Working(tool(string(b, "name")))
                }
            } else if !text(&v["content"]).trim().is_empty() {
                Stop(Phase::Done)
            } else {
                return None;
            }
        }
        "error" => Stop(Phase::Failed),
        _ => return None,
    })
}
pub(super) fn change<'a>(kind: &Kind, v: &'a Value) -> Option<Change<'a>> {
    match kind {
        Kind::Codex => codex(v),
        Kind::Claude => claude(v),
        Kind::Copilot => copilot(v),
        Kind::Gemini => gemini(v),
        _ => None,
    }
}
