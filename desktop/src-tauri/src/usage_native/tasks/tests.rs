use super::*;
use std::{fs, io::Write};
use tempfile::tempdir;
fn ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
fn source(path: &Path, kind: Kind) -> Vec<UsageSource> {
    vec![UsageSource {
        id: kind.name().into(),
        enabled: true,
        kind,
        path: path.to_string_lossy().into(),
    }]
}
fn time(at: i64) -> String {
    chrono::DateTime::from_timestamp_millis(at)
        .unwrap()
        .to_rfc3339()
}
fn ce(at: i64, ty: &str, payload: Value) -> String {
    format!(
        "{}\n",
        json!({"timestamp":time(at),"type":ty,"payload":payload})
    )
}
fn add(p: &Path, s: &str) {
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(p)
        .unwrap()
        .write_all(s.as_bytes())
        .unwrap();
}
#[test]
fn baseline_wait_reply_done_restart() {
    let tmp = tempdir().unwrap();
    let p = tmp.path().join("rollout-sample.jsonl");
    let now = ms();
    let sources = source(&p, Kind::Codex);
    let mut scan = Tracker::default();
    add(
        &p,
        &ce(
            now - 500,
            "event_msg",
            json!({"type":"task_started","turn_id":"root"}),
        ),
    );
    add(
        &p,
        &ce(
            now - 480,
            "event_msg",
            json!({"type":"user_message","message":"修复屏幕闪烁\nprivate notes"}),
        ),
    );
    let v = scan.scan(sources.clone(), now, true, true);
    assert!(v.notices.is_empty());
    assert_eq!(v.board["items"][0]["title"], "修复屏幕闪烁");
    assert!(!v.board.to_string().contains("private"));
    let ask = ce(
        now + 500,
        "response_item",
        json!({"type":"function_call","name":"request_user_input","call_id":"a"}),
    );
    add(&p, ask.trim_end());
    assert!(scan
        .scan(sources.clone(), now + 1000, true, true)
        .notices
        .is_empty());
    add(&p, "\n");
    let wait = scan.scan(sources.clone(), now + 1500, true, true);
    assert_eq!(wait.notices.len(), 1);
    assert_eq!(wait.notices[0].tone, "input");
    add(
        &p,
        &ce(
            now + 2000,
            "response_item",
            json!({"type":"function_call_output","call_id":"other"}),
        ),
    );
    let same = scan.scan(sources.clone(), now + 2200, true, true);
    assert_eq!(same.board["items"][0]["phase"], "input");
    assert!(same.notices.is_empty());
    add(
        &p,
        &ce(
            now + 2400,
            "response_item",
            json!({"type":"function_call_output","call_id":"a"}),
        ),
    );
    assert_eq!(
        scan.scan(sources.clone(), now + 2500, true, true).board["items"][0]["phase"],
        "running"
    );
    add(
        &p,
        &ce(
            now + 2700,
            "event_msg",
            json!({"type":"task_complete","turn_id":"root","last_agent_message":"do not forward"}),
        ),
    );
    let done = scan.scan(sources.clone(), now + 3000, true, true);
    assert_eq!(done.notices.len(), 1);
    assert_eq!(done.notices[0].tone, "done");
    assert!(scan
        .scan(sources.clone(), now + 4000, true, true)
        .notices
        .is_empty());
    let cold = Tracker::default().scan(sources, now + 4500, false, true);
    assert!(cold.notices.is_empty());
    assert!(!cold.board.to_string().contains("闪烁"));
}

#[test]
fn limits_titles_and_skips_templates() {
    assert_eq!(
        safe_title(
            "# Files mentioned by the user:\n## a.png: /secret\n## My request:\n更新卡片\n私密内容"
        ),
        "更新卡片"
    );
    assert_eq!(safe_title(r"E:\音效 使用这些声音"), "使用这些声音");
    for text in [
        "token=123456",
        "下载 https://private.invalid",
        "输入配对码 abc",
        "看目录 /tmp/secret",
        "联系 a@b.com",
    ] {
        assert_eq!(safe_title(text), MASK);
    }
    assert_eq!(safe_title("<environment_context>"), "");
    assert_eq!(safe_title(&"测".repeat(91)).chars().count(), 40);
}
#[test]
#[ignore = "explicit local metadata-only smoke test"]
fn live_aggregate() {
    let root = PathBuf::from(std::env::var_os("DSC_READONLY_INDEX_ROOT").unwrap());
    let mut tracker = Tracker::default();
    for _ in 0..2 {
        let start = Instant::now();
        let u = tracker.poll(&root, true, false);
        assert!(u.notices.is_empty());
        eprintln!(
            "scan: {:?} status={} files={} tools={} phases={:?}",
            start.elapsed(),
            u.board["status"],
            tracker.cursors.len(),
            u.board["sources"],
            u.board["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| (
                    &v["agent"],
                    &v["phase"],
                    v["title"]
                        .as_str()
                        .is_some_and(|s| !s.starts_with("任务 · "))
                ))
                .collect::<Vec<_>>()
        );
    }
}

fn record(p: &Path, at: i64, mut v: Value) {
    v["timestamp"] = json!(time(at));
    add(p, &format!("{v}\n"));
}
#[test]
fn independent_tools_and_replies() {
    let tmp = tempdir().unwrap();
    let now = ms();
    let mut tr = Tracker::default();
    let a = tmp.path().join("claude.jsonl");
    let b = tmp.path().join("events.jsonl");
    let c = tmp.path().join("session-test.jsonl");
    record(
        &a,
        now,
        json!({"type":"user","message":{"content":"分析内存"}}),
    );
    record(
        &b,
        now,
        json!({"type":"user.message","data":{"content":"修复表格"}}),
    );
    record(
        &c,
        now,
        json!({"type":"user","content":[{"text":"校对文档"}]}),
    );
    let sources = [
        source(&a, Kind::Claude),
        source(&b, Kind::Copilot),
        source(&c, Kind::Gemini),
    ]
    .concat();
    let mut scan = |at: i64| tr.scan(sources.clone(), now + at, true, true);
    assert_eq!(scan(0).board["items"].as_array().unwrap().len(), 3);
    record(
        &a,
        now + 100,
        json!({"type":"assistant","message":{"content":[{"type":"tool_use","name":"AskUserQuestion","id":"question","input":{"private":"sensitive"}}]}}),
    );
    record(
        &b,
        now + 220,
        json!({"type":"permission.requested","data":{"requestId":"permission"}}),
    );
    record(
        &c,
        now + 330,
        json!({"type":"gemini","toolCalls":[{"status":"awaiting_approval","id":"tool"}]}),
    );
    let wait = scan(400);
    assert_eq!(wait.notices.len(), 3);
    assert!(wait.notices.iter().all(|t| t.tone == "input"));
    assert!(!wait.board.to_string().contains("sensitive"));
    record(
        &a,
        now + 500,
        json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"question","content":"sensitive"}]}}),
    );
    record(
        &b,
        now + 600,
        json!({"type":"permission.completed","data":{"requestId":"permission"}}),
    );
    record(
        &c,
        now + 620,
        json!({"type":"gemini","toolCalls":[{"status":"success","id":"tool"}]}),
    );
    let next = scan(680);
    assert!(next.notices.is_empty());
    assert!(next.board["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|t| t["phase"] == "running"));
    record(
        &a,
        now + 730,
        json!({"type":"assistant","message":{"stop_reason":"end_turn"}}),
    );
    record(&b, now + 770, json!({"type":"assistant.turn_end"}));
    record(
        &c,
        now + 800,
        json!({"type":"gemini","content":"sensitive output"}),
    );
    let done = scan(850);
    assert_eq!(done.notices.len(), 2);
    assert!(!done.board.to_string().contains("sensitive"));
    record(&b, now + 870, json!({"type":"session.idle"}));
    assert_eq!(scan(930).notices.len(), 1);
    assert!(scan(1100).notices.is_empty());
}

#[test]
fn sqlite_question_and_complete_without_message_text() {
    use rusqlite::Connection;
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("opencode.db");
    let db = Connection::open(&path).unwrap();
    let now = ms();
    db.execute_batch("CREATE TABLE session(id,title,time_updated INTEGER,parent_id,time_archived);CREATE TABLE message(id,session_id,time_created INTEGER,time_updated INTEGER,data);CREATE TABLE part(id,message_id,time_created INTEGER,data);").unwrap();
    db.execute("INSERT INTO session VALUES('s','构建',?1,NULL,NULL)", [now])
        .unwrap();
    db.execute(
        "INSERT INTO message VALUES('q','s',?1,?1,'{\"role\":\"user\"}')",
        [now - 6000],
    )
    .unwrap();
    db.execute(
        "INSERT INTO message VALUES('a','s',?1,?1,'{\"role\":\"assistant\",\"parentID\":\"q\"}')",
        [now - 1000],
    )
    .unwrap();
    db.execute("INSERT INTO part VALUES('p','a',?1,'{\"type\":\"tool\",\"tool\":\"question\",\"state\":{\"status\":\"running\"}}')",[now]).unwrap();
    let t = opencode::read(&path, now).unwrap().remove(0);
    assert_eq!(t.phase, Phase::Waiting);
    assert_eq!(t.start, now - 6000);
    db.execute("UPDATE message SET data='{\"role\":\"assistant\",\"parentID\":\"q\",\"finish\":\"stop\"}',time_updated=?1 WHERE id='a'",[now+1000]).unwrap();
    let completed = opencode::read(&path, now + 1000).unwrap().remove(0);
    assert_eq!(t.id, completed.id);
    assert_eq!(completed.phase, Phase::Done);
}
