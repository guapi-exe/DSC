use super::*;
use serde_json::{json, Value};
use std::io::Write;
const PRIVATE: &str = "PRIVATE_PROMPT_OR_CREDENTIAL_SENTINEL";
#[test]
fn real_legacy_index_field_shape_loads_without_rewriting_or_losing_counters() {
    let _guard = TEST_LOCK.lock().unwrap();
    // Exact field sets observed read-only in the existing 178-file cache. The
    // values are synthetic; no user model names, identifiers or bodies copied.
    let state = json!({"session":"legacy-session","model":"legacy-model","provider":"legacy-provider","cumulative":{"input":100,"output":20,"read":30,"write":10},"signature":"legacy-signature","record_usage":null,"fork_after":null});
    let event = json!({"key":"legacy-event","timestamp":Utc::now().timestamp_millis(),"provider":"legacy-provider","model":"legacy-model","tokens":{"input":100,"output":20,"read":30,"write":10},"final_record":true});
    let mut file = serde_json::to_value(scan::FileCache::default()).unwrap();
    file["state"] = state;
    file["events"] = json!({"legacy-event":event});
    let mut source = serde_json::to_value(scan::SourceCache::default()).unwrap();
    source["files"] = json!({"legacy-file":file});
    let index = json!({"sources":{"legacy-source":source},"collected_at":Utc::now().to_rfc3339()});
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.json");
    let before = serde_json::to_vec(&index).unwrap();
    fs::write(&path, &before).unwrap();
    let restored: Index = read(&path).unwrap().unwrap();
    let file = &restored.sources["legacy-source"].files["legacy-file"];
    assert_eq!(file.state.turn, 0);
    assert_eq!(file.state.step, 0);
    assert_eq!(file.state.session_started, None);
    assert_eq!(file.state.cumulative.as_ref().unwrap().total(), 160);
    let event = &file.events["legacy-event"];
    assert_eq!(event.requests, 1);
    assert!(!event.session_aggregate);
    assert_eq!(event.observed_at, None);
    assert_eq!(event.tokens.total(), 160);
    assert_eq!(fs::read(path).unwrap(), before);
}
#[test]
#[ignore = "requires DSC_LEGACY_USAGE_INDEX pointing to an explicitly authorized existing cache; read-only"]
fn authorized_legacy_index_readonly_probe() {
    let _guard = TEST_LOCK.lock().unwrap();
    let path = PathBuf::from(
        std::env::var_os("DSC_LEGACY_USAGE_INDEX").expect("explicit cache path required"),
    );
    let before = crate::store::read_bounded(&path, 64 * 1024 * 1024).unwrap();
    let digest = parser::hash(&before);
    let index: Index = read(&path)
        .expect("existing cache must deserialize")
        .expect("existing cache required");
    let files = index.sources.values().map(|s| s.files.len()).sum::<usize>();
    let events = index
        .sources
        .values()
        .flat_map(|s| s.files.values())
        .map(|f| f.events.len())
        .sum::<usize>();
    let after = crate::store::read_bounded(&path, 64 * 1024 * 1024).unwrap();
    assert_eq!(digest, parser::hash(&after));
    println!("Existing usage cache read successfully: {files} files, {events} events; disk bytes unchanged.");
}
fn fixture(kind: SourceKind, relative: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("manager");
    let logs = dir.path().join("logs");
    let file = logs.join(relative);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "").unwrap();
    let path = if relative.ends_with(".db") {
        file.clone()
    } else {
        logs
    };
    save_usage_config(
        &root,
        UsageConfig {
            sources: vec![UsageSource {
                id: kind.name().into(),
                kind,
                enabled: true,
                path: path.to_string_lossy().into_owned(),
            }],
            time_zone: "UTC".into(),
            lookback_days: 30,
        },
    )
    .unwrap();
    (dir, root, file)
}
fn append(path: &Path, value: Value) {
    writeln!(
        fs::OpenOptions::new().append(true).open(path).unwrap(),
        "{value}"
    )
    .unwrap();
}
fn checked(root: &Path) -> UsageWorkspace {
    let value = refresh_native_usage(root).unwrap();
    let disk = fs::read_to_string(root.join("native-usage/index.json")).unwrap();
    assert!(!disk.contains(PRIVATE));
    assert!(!serde_json::to_string(&value).unwrap().contains(PRIVATE));
    value
}
fn pi_record() -> Value {
    json!({"type":"message","id":"response-1","timestamp":Utc::now().to_rfc3339(),"message":{"role":"assistant","model":"verified-model","provider":"anthropic","stopReason":"stop","usage":{"input":100,"output":20,"cacheRead":30,"cacheWrite":10},"content":[{"text":PRIVATE}],"credentialId":PRIVATE}})
}
#[test]
fn openclaw_and_omp_use_real_pi_metadata_without_cache_double_count() {
    let _guard = TEST_LOCK.lock().unwrap();
    for (kind, name) in [
        (SourceKind::Openclaw, "main/sessions/one.jsonl"),
        (SourceKind::Omp, "workspace/one.jsonl"),
    ] {
        let (_dir, root, file) = fixture(kind.clone(), name);
        let record = pi_record();
        append(&file, record.clone());
        append(&file, record);
        let first = checked(&root);
        assert_eq!(first.summary.total_tokens, 160);
        assert_eq!(first.summary.requests, 1);
        assert_eq!(first.summary.tools[0].tool, kind.name());
        assert_eq!(checked(&root).summary.total_tokens, 160);
    }
}
#[test]
fn qwen_uses_uuid_and_google_usage_metadata() {
    let _guard = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = fixture(SourceKind::Qwen, "project/chats/session.jsonl");
    let row = json!({"type":"assistant","uuid":"qwen-msg","sessionId":"qwen-session","timestamp":Utc::now().to_rfc3339(),"model":"qwen-test","usageMetadata":{"promptTokenCount":100,"cachedContentTokenCount":30,"candidatesTokenCount":20,"thoughtsTokenCount":5,"totalTokenCount":125},"message":{"parts":[{"text":PRIVATE}]}});
    append(&file, row.clone());
    append(&file, row);
    let summary = checked(&root).summary;
    assert_eq!(summary.total_tokens, 125);
    assert_eq!(summary.requests, 1);
    assert_eq!(summary.input_tokens, 70);
}
#[test]
fn aggregate_request_counts_saturate_without_panicking_on_external_outliers() {
    let _guard = TEST_LOCK.lock().unwrap();
    let mut state = types::ParseState {
        session: "counter-limit".into(),
        ..Default::default()
    };
    let row = json!({"type":"session.shutdown","timestamp":Utc::now().to_rfc3339(),"data":{"modelMetrics":{"model":{"usage":{"inputTokens":10,"outputTokens":2},"requests":{"count":u64::MAX}}}}});
    let mut event = adapters::jsonl(row.to_string().as_bytes(), &SourceKind::Copilot, &mut state)
        .unwrap()
        .remove(0);
    let mut totals = UsageTotals::default();
    totals.add_event(&event);
    totals.add_event(&event);
    assert_eq!(totals.requests, u64::MAX);
    assert_eq!(totals.total_tokens, 24);
    event.requests = 0;
    totals.add_event(&event);
    assert_eq!(totals.requests, u64::MAX);
}
#[test]
fn omp_orchestration_is_counted_once_in_its_separate_buckets() {
    let _guard = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = fixture(SourceKind::Omp, "workspace/one.jsonl");
    let mut row = pi_record();
    row["message"]["usage"]["orchestration"] = json!({"input":4,"output":3,"cacheRead":2});
    append(&file, row.clone());
    append(&file, row);
    let value = checked(&root);
    assert_eq!(value.summary.total_tokens, 169);
    assert_eq!(value.summary.input_tokens, 104);
    assert_eq!(value.summary.cache_read_tokens, 32);
}
#[test]
fn copilot_without_session_header_keeps_first_observed_date_and_latest_counters() {
    let _guard = TEST_LOCK.lock().unwrap();
    let mut state = types::ParseState {
        session: "file-identity".into(),
        ..Default::default()
    };
    let now = Utc::now();
    let first = now - Duration::days(2);
    let make = |at: chrono::DateTime<Utc>, input| json!({"type":"session.usage_checkpoint","timestamp":at.to_rfc3339(),"data":{"accountingSnapshot":{},"modelMetrics":{"model":{"usage":{"inputTokens":input,"outputTokens":5},"requests":{"count":2}}}}});
    let a = adapters::jsonl(
        make(first, 10).to_string().as_bytes(),
        &SourceKind::Copilot,
        &mut state,
    )
    .unwrap()
    .remove(0);
    let b = adapters::jsonl(
        make(now, 20).to_string().as_bytes(),
        &SourceKind::Copilot,
        &mut state,
    )
    .unwrap()
    .remove(0);
    assert_eq!(a.key, b.key);
    assert_eq!(a.timestamp, first.timestamp_millis());
    assert_eq!(b.timestamp, a.timestamp);
    assert_eq!(b.observed_at, Some(now.timestamp_millis()));
}
#[test]
fn kimi_step_usage_replaces_repeated_status_and_does_not_count_context_occupancy() {
    let _guard = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = fixture(SourceKind::Kimi, "project/id/wire.jsonl");
    let now = Utc::now().timestamp_millis() as f64 / 1000.;
    append(&file, json!({"type":"metadata","protocol_version":"1"}));
    append(
        &file,
        json!({"timestamp":now,"message":{"type":"TurnBegin","payload":{"user_input":PRIVATE}}}),
    );
    append(
        &file,
        json!({"timestamp":now,"message":{"type":"StepBegin","payload":{"n":1}}}),
    );
    for output in [10, 20, 20] {
        append(
            &file,
            json!({"timestamp":now,"message":{"type":"StatusUpdate","payload":{"message_id":"step-response","context_tokens":999999,"token_usage":{"input_other":10,"output":output,"input_cache_read":100,"input_cache_creation":5}}}}),
        );
    }
    let value = checked(&root);
    assert_eq!(value.summary.total_tokens, 135);
    assert_eq!(value.summary.requests, 1);
    assert_eq!(value.providers[0].model, "unknown");
}
#[test]
fn cline_and_roo_distinguish_exclusive_and_inclusive_input_and_replace_json_snapshots() {
    let _guard = TEST_LOCK.lock().unwrap();
    for (kind, total, input) in [(SourceKind::Cline, 160, 100), (SourceKind::Roo, 120, 60)] {
        let (_dir, root, file) = fixture(kind, "task/ui_messages.json");
        let at = Utc::now().timestamp_millis();
        let usage=json!({"tokensIn":100,"tokensOut":20,"cacheReads":30,"cacheWrites":10,"request":PRIVATE,"apiKey":PRIVATE}).to_string();
        let rows = json!([{"ts":at-1,"type":"say","say":"text","text":PRIVATE},{"ts":at,"type":"say","say":"api_req_started","text":usage},{"ts":at+1,"type":"say","say":"api_req_finished","text":usage}]);
        fs::write(&file, rows.to_string()).unwrap();
        let value = checked(&root);
        assert_eq!(value.summary.total_tokens, total);
        assert_eq!(value.summary.requests, 1);
        assert_eq!(value.summary.input_tokens, input);
        // Same bytes are not counted again, and an in-place rewritten snapshot
        // replaces the prior snapshot rather than accumulating its old records.
        assert_eq!(checked(&root).summary.total_tokens, total);
        fs::write(&file,json!([{"ts":at,"type":"say","say":"api_req_started","text":json!({"tokensIn":200,"tokensOut":30}).to_string()}]).to_string()).unwrap();
        assert_eq!(checked(&root).summary.total_tokens, 230);
    }
}
#[test]
fn copilot_persistent_snapshots_replace_cumulative_totals_and_preserve_request_counts() {
    let _guard = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = fixture(SourceKind::Copilot, "session/events.jsonl");
    let now = Utc::now();
    append(
        &file,
        json!({"type":"session.start","timestamp":now.to_rfc3339(),"data":{"sessionId":"copilot-session","context":{"cwd":PRIVATE}}}),
    );
    let metric = |input, output, count| json!({"modelMetrics":{"gpt-test":{"requests":{"count":count,"cost":99},"usage":{"inputTokens":input,"outputTokens":output,"cacheReadTokens":30,"cacheWriteTokens":10,"reasoningTokens":5}}}});
    append(
        &file,
        json!({"type":"session.usage_checkpoint","timestamp":now.to_rfc3339(),"data":{"accountingSnapshot":metric(100,20,3)}}),
    );
    append(
        &file,
        json!({"type":"assistant.usage","timestamp":now.to_rfc3339(),"data":{"inputTokens":999999}}),
    );
    append(
        &file,
        json!({"type":"session.shutdown","timestamp":(now+Duration::milliseconds(1)).to_rfc3339(),"data":metric(150,30,4)}),
    );
    let value = checked(&root);
    assert_eq!(value.summary.total_tokens, 180);
    assert_eq!(value.summary.requests, 4);
    assert_eq!(checked(&root).summary.total_tokens, 180);
    assert!(value
        .summary
        .warnings
        .iter()
        .any(|w| w.contains("会话累计")));
    assert_eq!(value.summary.rate.unwrap().tokens_per_minute, 0);
}
#[test]
fn hermes_reads_only_model_counters_and_updates_existing_rows_without_accumulating_snapshots() {
    let _guard = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = fixture(SourceKind::Hermes, "state.db");
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute_batch("CREATE TABLE sessions(id TEXT PRIMARY KEY, started_at REAL, input_tokens INTEGER, output_tokens INTEGER, system_prompt TEXT);CREATE TABLE session_model_usage(session_id TEXT,model TEXT,billing_provider TEXT,first_seen REAL,last_seen REAL,input_tokens INTEGER,output_tokens INTEGER,cache_read_tokens INTEGER,cache_write_tokens INTEGER,reasoning_tokens INTEGER,api_call_count INTEGER);CREATE TABLE messages(content TEXT);").unwrap();
    let now = Utc::now().timestamp_millis() as f64 / 1000.;
    db.execute(
        "INSERT INTO sessions VALUES('session',?1,9999,9999,?2)",
        rusqlite::params![now, PRIVATE],
    )
    .unwrap();
    db.execute("INSERT INTO messages VALUES(?1)", [PRIVATE])
        .unwrap();
    db.execute("INSERT INTO session_model_usage VALUES('session','model','anthropic',?1,?1,100,20,30,10,7,3)",[now]).unwrap();
    let first = checked(&root);
    assert_eq!(first.summary.total_tokens, 160);
    assert_eq!(first.summary.requests, 3);
    assert_eq!(checked(&root).summary.total_tokens, 160);
    db.execute(
        "UPDATE session_model_usage SET input_tokens=120,api_call_count=4,last_seen=?1",
        [now + 1.],
    )
    .unwrap();
    let updated = checked(&root);
    assert_eq!(updated.summary.total_tokens, 180);
    assert_eq!(updated.summary.requests, 4);
    db.execute("UPDATE session_model_usage SET input_tokens=50,output_tokens=10,cache_read_tokens=20,cache_write_tokens=5,api_call_count=2,last_seen=?1",[now+2.]).unwrap();
    assert_eq!(checked(&root).summary.total_tokens, 85);
    db.execute("DELETE FROM session_model_usage", []).unwrap();
    db.execute("DELETE FROM sessions", []).unwrap();
    let empty = checked(&root);
    assert_eq!(empty.summary.total_tokens, 0);
    assert_eq!(empty.sources[0].status, "noData");
}
#[test]
fn old_configuration_adds_new_disabled_candidates_without_touching_saved_choices() {
    let _guard = TEST_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("custom");
    let old = UsageConfig {
        sources: vec![UsageSource {
            id: "custom-claude".into(),
            kind: SourceKind::Claude,
            enabled: false,
            path: path.to_string_lossy().into_owned(),
        }],
        time_zone: "UTC".into(),
        lookback_days: 90,
    };
    write(&directory(dir.path()).join("config.json"), &old).unwrap();
    let updated = config(dir.path()).unwrap();
    assert_eq!(updated.sources.len(), 9);
    assert_eq!(updated.sources[0].id, "custom-claude");
    assert_eq!(updated.sources[0].path, path.to_string_lossy());
    assert!(updated.sources.iter().skip(1).all(|s| !s.enabled));
    assert_eq!(updated.lookback_days, 90);
    validate(&updated).unwrap();
    let original: UsageConfig = read(&directory(dir.path()).join("config.json"))
        .unwrap()
        .unwrap();
    assert_eq!(original.sources.len(), 1);
}
#[test]
fn hermes_legacy_sessions_fill_only_missing_model_accounting_and_migrate_without_duplicates() {
    let _guard = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = fixture(SourceKind::Hermes, "state.db");
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute_batch("CREATE TABLE sessions(id TEXT PRIMARY KEY,started_at REAL,input_tokens INTEGER,output_tokens INTEGER,api_call_count INTEGER);CREATE TABLE session_model_usage(session_id TEXT,model TEXT,input_tokens INTEGER,output_tokens INTEGER,api_call_count INTEGER);").unwrap();
    let now = Utc::now().timestamp_millis() as f64 / 1000.;
    db.execute(
        "INSERT INTO sessions VALUES('new',?1,9999,9999,30),('legacy',?1,10,5,2)",
        [now],
    )
    .unwrap();
    db.execute(
        "INSERT INTO session_model_usage VALUES('new','model',100,20,3)",
        [],
    )
    .unwrap();
    let value = checked(&root);
    assert_eq!(value.summary.total_tokens, 135);
    assert_eq!(value.summary.requests, 5);
    db.execute(
        "INSERT INTO session_model_usage VALUES('legacy','legacy-model',10,5,2)",
        [],
    )
    .unwrap();
    let migrated = checked(&root);
    assert_eq!(migrated.summary.total_tokens, 135);
    assert_eq!(migrated.summary.requests, 5);
}
#[test]
fn additional_sources_do_not_scan_neighbor_auth_files_and_unknown_usage_is_not_fabricated() {
    let _guard = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = fixture(SourceKind::Copilot, "session/events.jsonl");
    append(
        &file,
        json!({"type":"assistant.message","timestamp":Utc::now().to_rfc3339(),"data":{"content":PRIVATE}}),
    );
    fs::write(
        file.parent().unwrap().join("auth.jsonl"),
        "invalid sensitive file",
    )
    .unwrap();
    let value = checked(&root);
    assert_eq!(value.summary.total_tokens, 0);
    assert_eq!(value.sources[0].files_scanned, 1);
    assert_eq!(value.sources[0].status, "noData");
    assert_eq!(value.summary.coverage.as_deref(), Some("partial"));
}
