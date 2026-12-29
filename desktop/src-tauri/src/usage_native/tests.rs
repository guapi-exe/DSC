use super::types::{ParseState, Tokens};
use super::*;
use serde_json::json;
use std::io::Write;
#[test]
fn only_use_absolute_source_roots_in_a_desktop_session() {
    let dir = tempfile::tempdir().unwrap();
    let custom = dir.path().join("My Tools");
    let fallback = dir.path().join(".codex");
    for value in [None, Some("".into()), Some("relative/path".into())] {
        assert_eq!(source_root(value, fallback.clone()), fallback);
    }
    assert_eq!(
        source_root(Some(custom.clone().into_os_string()), fallback),
        custom
    );
    assert_eq!(candidate_path(Path::new(".codex/sessions")), "");
    assert_eq!(candidate_path(&custom), custom.to_string_lossy());
}
fn parse(v: serde_json::Value, k: SourceKind, s: &mut ParseState) -> Option<Event> {
    parser::parse(serde_json::from_value(v).unwrap(), &k, s)
}
fn stamp() -> String {
    Utc::now().to_rfc3339()
}
fn claude(id: &str, input: u64, output: u64) -> serde_json::Value {
    json!({"type":"assistant","timestamp":stamp(),"message":{"id":id,"model":"claude-test","content":[{"type":"text","text":"PRIVATE_BODY_SENTINEL"}],"usage":{"input_tokens":input,"output_tokens":output,"cache_read_input_tokens":30,"cache_creation_input_tokens":10}}})
}
fn setup(kind: SourceKind, name: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("manager");
    let logs = dir.path().join("logs");
    fs::create_dir_all(&logs).unwrap();
    let file = logs.join(name);
    fs::write(&file, "").unwrap();
    let source = UsageSource {
        id: "test".into(),
        kind,
        enabled: true,
        path: if name.ends_with(".db") {
            file.clone()
        } else {
            logs
        }
        .to_string_lossy()
        .into_owned(),
    };
    save_usage_config(
        &root,
        UsageConfig {
            sources: vec![source],
            time_zone: "Asia/Tokyo".into(),
            lookback_days: 30,
        },
    )
    .unwrap();
    (dir, root, file)
}
fn append(path: &Path, v: serde_json::Value) {
    writeln!(
        fs::OpenOptions::new().append(true).open(path).unwrap(),
        "{v}"
    )
    .unwrap();
}
#[test]
fn claude_cache_is_exclusive_and_repeated_message_is_one_request() {
    let mut state = ParseState::default();
    let mut records = BTreeMap::new();
    scan::upsert(
        &mut records,
        parse(claude("m1", 100, 5), SourceKind::Claude, &mut state).unwrap(),
    );
    let mut final_row = claude("m1", 100, 20);
    final_row["message"]["stop_reason"] = json!("end_turn");
    scan::upsert(
        &mut records,
        parse(final_row, SourceKind::Claude, &mut state).unwrap(),
    );
    assert_eq!(records.len(), 1);
    assert_eq!(
        records.values().next().unwrap().tokens,
        Tokens {
            input: 100,
            output: 20,
            read: 30,
            write: 10
        }
    );
}

#[test]
fn device_windows_keep_total_daily_model_and_tool_splits_aligned() {
    let _g = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = setup(SourceKind::Claude, "windows.jsonl");
    append(&file, claude("today", 100, 20));
    let mut older = claude("eight-days-ago", 200, 40);
    older["timestamp"] = json!((Utc::now() - Duration::days(8)).to_rfc3339());
    append(&file, older);
    let w = refresh_native_usage(&root).unwrap();
    assert_eq!(w.summary.windows.len(), 5);
    assert_eq!(w.summary.coverage.as_deref(), Some("complete"));
    assert!(w.summary.collection_warnings.is_empty());
    assert!(
        !w.summary.warnings.is_empty(),
        "accounting notices remain separate from collection coverage"
    );
    for period in &w.summary.windows {
        let s = &period.split;
        assert_eq!(
            period.total_tokens,
            s.input_tokens + s.output_tokens + s.cache_read_tokens + s.cache_write_tokens
        );
        assert_eq!(
            period.total_tokens,
            period.daily.iter().map(|d| d.total_tokens).sum::<u64>()
        );
        assert_eq!(
            period.total_tokens,
            period.models.iter().map(|d| d.total_tokens).sum::<u64>()
        );
        assert_eq!(
            period.total_tokens,
            period.tools.iter().map(|d| d.total_tokens).sum::<u64>()
        );
        for day in &period.daily {
            let d = day.split.as_ref().unwrap();
            assert_eq!(
                day.total_tokens,
                d.input_tokens + d.output_tokens + d.cache_read_tokens + d.cache_write_tokens
            );
        }
        assert_eq!(
            period.total_tokens,
            if period.period == "today" || period.period == "7d" {
                160
            } else {
                440
            }
        );
    }
    let rate = w.summary.rate.as_ref().unwrap();
    assert_eq!(rate.tokens_per_minute, 160);
    assert_eq!(rate.output_tokens_per_minute, Some(20));
    assert_eq!(rate.samples.len(), 1);
    assert_eq!(rate.samples[0].1,160);
    assert_eq!(rate.samples[0].2,20);
    assert_eq!(rate.samples[0].3,1);
    assert!(w.summary.cost_usd.is_none());
}
#[test]
fn codex_prefers_delta_usage_and_does_not_double_count_reasoning() {
    let mut s = ParseState::default();
    let v = json!({"type":"event_msg","timestamp":stamp(),"payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":900,"cached_input_tokens":300,"output_tokens":200},"last_token_usage":{"input_tokens":100,"cached_input_tokens":40,"output_tokens":20,"reasoning_output_tokens":10}}}});
    let e = parse(v.clone(), SourceKind::Codex, &mut s).unwrap();
    assert_eq!(e.tokens.total(), 120);
    assert_eq!(e.tokens.input, 60);
    assert!(parse(v, SourceKind::Codex, &mut s).is_none());
}
#[test]
fn rate_excludes_baselines_future_and_expired_seconds() {
    let mut state = ParseState::default();
    let at = chrono::DateTime::parse_from_rfc3339("2026-04-05T12:00:00Z").unwrap().with_timezone(&Utc);
    let mut events = Vec::new();
    for (offset, output) in [(-59, 4700), (-58, 4723), (-5, 4735), (2, 4739)] {
        let t = at + chrono::Duration::seconds(offset);
        let v = json!({"type":"event_msg","timestamp":t.to_rfc3339(),"payload":{"type":"token_count",
            "info":{"total_token_usage":{"input_tokens":51000,"output_tokens":output}}}});
        events.push(parse(v, SourceKind::Codex, &mut state).unwrap());
    }
    let stamp=at.to_rfc3339();
    let observed = |seconds| rate_at(Some(&stamp), at + chrono::Duration::seconds(seconds), events.iter());
    assert_eq!(observed(0).unwrap().output_tokens_per_minute, Some(35));
    assert_eq!(observed(2).unwrap().output_tokens_per_minute, Some(12));
    assert!(observed(60).is_none());
}
#[test]
fn codex_response_record_and_following_snapshot_count_once() {
    let mut s = ParseState::default();
    let u = json!({"input_tokens":100,"cached_input_tokens":40,"output_tokens":20});
    let r = json!({"type":"token_usage_record","timestamp":stamp(),"payload":{"response_id":"resp-test","model":"codex-test","usage":u}});
    assert!(parse(r, SourceKind::Codex, &mut s).is_some());
    let snapshot = json!({"type":"event_msg","timestamp":stamp(),"payload":{"type":"token_count","info":{"total_token_usage":u,"last_token_usage":u}}});
    assert!(parse(snapshot, SourceKind::Codex, &mut s).is_none());
}
#[test]
fn codex_cumulative_reset_is_not_unsigned_underflow() {
    let mut s = ParseState::default();
    let make = |n| json!({"type":"event_msg","timestamp":stamp(),"payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":n,"output_tokens":0}}}});
    assert_eq!(
        parse(make(100), SourceKind::Codex, &mut s)
            .unwrap()
            .tokens
            .input,
        100
    );
    assert_eq!(
        parse(make(150), SourceKind::Codex, &mut s)
            .unwrap()
            .tokens
            .input,
        50
    );
    assert_eq!(
        parse(make(10), SourceKind::Codex, &mut s)
            .unwrap()
            .tokens
            .input,
        10
    );
}
#[test]
fn fork_replayed_history_is_not_charged() {
    let mut s = ParseState::default();
    parse(
        json!({"type":"session_meta","timestamp":"2026-01-02T00:00:00Z","payload":{"id":"child","forked_from_id":"parent"}}),
        SourceKind::Codex,
        &mut s,
    );
    assert!(parse(json!({"type":"event_msg","timestamp":"2026-01-01T00:00:00Z","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":100}}}}),SourceKind::Codex,&mut s).is_none());
}
#[test]
fn gemini_cached_input_and_thoughts_are_counted_once() {
    let mut s = ParseState::default();
    let e=parse(json!({"type":"gemini","id":"g1","timestamp":stamp(),"model":"gemini-test","tokens":{"input":100,"cached":70,"output":10,"thoughts":5,"total":115}}),SourceKind::Gemini,&mut s).unwrap();
    assert_eq!(
        e.tokens,
        Tokens {
            input: 30,
            output: 15,
            read: 70,
            write: 0
        }
    );
}
#[test]
fn pi_reasoning_is_already_in_output() {
    let mut s = ParseState::default();
    let e=parse(json!({"type":"message","id":"pi1","timestamp":stamp(),"message":{"role":"assistant","model":"pi-test","provider":"provider-test","usage":{"input":100,"output":20,"reasoning":7,"cacheRead":30,"cacheWrite":10,"cost":{"total":0.1}}}}),SourceKind::Pi,&mut s).unwrap();
    assert_eq!(e.tokens.total(), 160);
    assert_eq!(e.provider, "provider-test");
}
// File integration tests share the module's deliberate single-writer guard.
#[test]
fn incremental_partial_malformed_and_body_privacy() {
    let _g = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = setup(SourceKind::Claude, "session.jsonl");
    append(&file, claude("a", 10, 2));
    let first = refresh_native_usage(&root).unwrap();
    assert_eq!(first.summary.requests, 1);
    let part = claude("b", 20, 3).to_string();
    write!(
        fs::OpenOptions::new().append(true).open(&file).unwrap(),
        "{}",
        &part[..part.len() / 2]
    )
    .unwrap();
    assert_eq!(refresh_native_usage(&root).unwrap().summary.requests, 1);
    writeln!(
        fs::OpenOptions::new().append(true).open(&file).unwrap(),
        "{}",
        &part[part.len() / 2..]
    )
    .unwrap();
    writeln!(
        fs::OpenOptions::new().append(true).open(&file).unwrap(),
        "not-json"
    )
    .unwrap();
    let second = refresh_native_usage(&root).unwrap();
    assert_eq!(second.summary.requests, 2);
    assert!(second.sources[0].warning.is_some());
    assert_eq!(
        refresh_native_usage(&root).unwrap().summary.total_tokens,
        second.summary.total_tokens
    );
    let cache = fs::read_to_string(directory(&root).join("index.json")).unwrap();
    assert!(!cache.contains("PRIVATE_BODY_SENTINEL"));
    assert!(!cache.contains("content"));
}
#[test]
fn truncation_replaces_file_contribution_and_missing_source_preserves_stale() {
    let _g = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = setup(SourceKind::Claude, "session.jsonl");
    append(&file, claude("long-message", 100, 2));
    refresh_native_usage(&root).unwrap();
    fs::write(&file, format!("{}\n", claude("b", 10, 1))).unwrap();
    let w = refresh_native_usage(&root).unwrap();
    assert_eq!(w.summary.requests, 1);
    assert_eq!(w.summary.input_tokens, 10);
    fs::rename(
        file.parent().unwrap(),
        file.parent().unwrap().with_extension("offline"),
    )
    .unwrap();
    let stale = refresh_native_usage(&root).unwrap();
    assert_eq!(stale.summary.input_tokens, 10);
    assert_eq!(stale.sources[0].status, "stale");
    assert_eq!(stale.summary.freshness, "cached");
}
#[test]
fn gemini_json_and_jsonl_are_deduplicated() {
    let _g = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = setup(SourceKind::Gemini, "session-test.json");
    let message = json!({"type":"gemini","id":"g1","timestamp":stamp(),"model":"g","tokens":{"input":20,"output":5,"cached":10}});
    fs::write(
        &file,
        json!({"sessionId":"s","messages":[message]}).to_string(),
    )
    .unwrap();
    let jsonl = file.with_extension("jsonl");
    fs::write(
        &jsonl,
        format!("{}\n{}\n", json!({"sessionId":"s"}), message),
    )
    .unwrap();
    let w = refresh_native_usage(&root).unwrap();
    assert_eq!(w.summary.requests, 1);
    assert_eq!(w.summary.total_tokens, 25);
}
#[test]
fn opencode_readonly_mixed_schema_and_incremental_update() {
    let _g = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = setup(SourceKind::Opencode, "opencode.db");
    fs::remove_file(&file).unwrap();
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute_batch("CREATE TABLE message(id TEXT PRIMARY KEY,session_id TEXT,time_updated INTEGER,data TEXT);CREATE TABLE session_message(id TEXT PRIMARY KEY,session_id TEXT,time_updated INTEGER,type TEXT,data TEXT);").unwrap();
    let now = Utc::now().timestamp_millis();
    let data = json!({"role":"assistant","modelID":"oc-test","providerID":"local","content":"PRIVATE_BODY_SENTINEL","time":{"created":now,"completed":now},"tokens":{"input":10,"output":2,"reasoning":3,"cache":{"read":7,"write":1}}});
    db.execute(
        "INSERT INTO message VALUES('same','session',?1,?2)",
        rusqlite::params![now, data.to_string()],
    )
    .unwrap();
    db.execute(
        "INSERT INTO session_message VALUES('same','session',?1,'assistant',?2)",
        rusqlite::params![now, data.to_string()],
    )
    .unwrap();
    let w = refresh_native_usage(&root).unwrap();
    assert_eq!(w.summary.requests, 1);
    assert_eq!(w.summary.total_tokens, 23);
    let mut updated = data;
    updated["tokens"]["output"] = json!(12);
    db.execute(
        "UPDATE session_message SET time_updated=?1,data=?2",
        rusqlite::params![now + 1, updated.to_string()],
    )
    .unwrap();
    let w = refresh_native_usage(&root).unwrap();
    assert_eq!(w.summary.total_tokens, 33);
    assert!(!fs::read_to_string(directory(&root).join("index.json"))
        .unwrap()
        .contains("PRIVATE_BODY_SENTINEL"));
}
#[test]
fn local_timezone_day_and_hour_filters_use_cache_only() {
    let _g = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = setup(SourceKind::Claude, "session.jsonl");
    let now = Utc::now();
    let date = now.date_naive();
    let ts = date.and_hms_opt(23, 30, 0).unwrap() - Duration::days(1);
    let mut msg = claude("day-edge", 10, 2);
    msg["timestamp"] = json!(ts.and_utc().to_rfc3339());
    append(&file, msg);
    refresh_native_usage(&root).unwrap();
    fs::remove_file(file).unwrap();
    let q = query_usage(
        &root,
        UsageFilter {
            from: Some(date.to_string()),
            to: Some(date.to_string()),
            granularity: "hour".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(q.totals.requests, 1);
    assert!(q.series[0].at.contains("T08:00:00+09:00"));
    assert_eq!(q.totals.cost_usd, None);
    assert!(!q.totals.estimated_cost);
}
#[test]
fn auth_files_never_enter_discovery() {
    let _g = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = setup(SourceKind::Claude, "session.jsonl");
    fs::write(
        file.parent().unwrap().join("auth.jsonl"),
        format!("{}\n", claude("secret", 10000, 200)),
    )
    .unwrap();
    append(&file, claude("ok", 1, 1));
    assert_eq!(refresh_native_usage(&root).unwrap().summary.requests, 1);
}
#[test]
fn queries_use_bounded_memory_snapshots_without_index_reads() {
    let _g = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = setup(SourceKind::Claude, "session.jsonl");
    append(&file, claude("cached", 1, 2));
    refresh_native_usage(&root).unwrap();
    fs::remove_file(directory(&root).join("index.json")).unwrap();
    let q = query_usage(
        &root,
        UsageFilter {
            granularity: "day".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(q.totals.requests, 1);
    assert!(snapshots().lock().unwrap().len() <= 2);
}
#[test]
fn scan_budget_rotates_to_later_files() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("a.jsonl");
    let second = dir.path().join("b.jsonl");
    fs::write(&first, "").unwrap();
    fs::write(&second, "").unwrap();
    for n in 0..30 {
        append(&first, claude(&format!("first-{n}"), 1, 1));
    }
    append(&second, claude("second", 2, 2));
    let source = UsageSource {
        id: "fair".into(),
        kind: SourceKind::Claude,
        enabled: true,
        path: dir.path().to_string_lossy().into_owned(),
    };
    let mut cache = scan::SourceCache::default();
    let budget = || scan::Budget {
        remaining: 2048,
        started: std::time::Instant::now(),
        partial: false,
    };
    scan::refresh_budget(&source, &mut cache, 0, budget()).unwrap();
    assert_eq!(cache.next_file, 1);
    scan::refresh_budget(&source, &mut cache, 0, budget()).unwrap();
    assert!(cache
        .files
        .values()
        .flat_map(|f| f.events.values())
        .any(|e| e.tokens.input == 2));
}

#[test]
fn cold_codex_scan_reports_recent_sessions_before_large_old_logs() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("rollout-2026-01-01-old.jsonl");
    let recent = dir.path().join("rollout-2026-12-06-recent.jsonl");
    fs::write(
        &old,
        format!(
            "{{\"type\":\"ignored\",\"text\":\"{}\"}}\n",
            "x".repeat(8000)
        ),
    )
    .unwrap();
    fs::write(&recent, "").unwrap();
    append(
        &recent,
        json!({"type":"event_msg","timestamp":stamp(),"payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":123,"output_tokens":7}}}}),
    );
    let source = UsageSource {
        id: "recent".into(),
        kind: SourceKind::Codex,
        enabled: true,
        path: dir.path().to_string_lossy().into_owned(),
    };
    let mut cache = scan::SourceCache::default();
    scan::refresh_budget(
        &source,
        &mut cache,
        0,
        scan::Budget {
            remaining: 1024,
            started: std::time::Instant::now(),
            partial: false,
        },
    )
    .unwrap();
    assert!(cache
        .files
        .values()
        .flat_map(|f| f.events.values())
        .any(|e| e.tokens.input == 123 && e.tokens.output == 7));
    assert_eq!(cache.status.status, "stale");
}

#[test]
fn tool_dimension_is_separate_from_shared_model_provider_without_cache_migration() {
    let dir = tempfile::tempdir().unwrap();
    let mut index = Index::default();
    let mut sources = Vec::new();
    for (kind, total) in [(SourceKind::Codex, 120), (SourceKind::Pi, 50)] {
        let source = UsageSource {
            id: kind.name().into(),
            kind: kind.clone(),
            enabled: true,
            path: dir.path().join(kind.name()).to_string_lossy().into_owned(),
        };
        let event = Event {
            key: format!("{}-event", kind.name()),
            timestamp: Utc::now().timestamp_millis(),
            provider: "shared-provider".into(),
            model: "shared-model".into(),
            tokens: Tokens {
                input: total,
                ..Default::default()
            },
            final_record: true,
            requests: 1,
            session_aggregate: false,
            observed_at: None,
        };
        let mut file = scan::FileCache::default();
        file.events.insert(event.key.clone(), event);
        let mut cache = scan::SourceCache::default();
        cache.fingerprint = fingerprint(&source);
        cache.files.insert("fixture".into(), file);
        index.sources.insert(source.id.clone(), cache);
        sources.push(source);
    }
    let config = UsageConfig {
        sources,
        time_zone: "Asia/Tokyo".into(),
        lookback_days: 30,
    };
    let legacy_filter: UsageFilter = serde_json::from_value(
        json!({"from":null,"to":null,"providers":[],"models":[],"granularity":"day"}),
    )
    .unwrap();
    let all = analysis(&config, &index, legacy_filter).unwrap();
    assert_eq!(all.by_model.len(), 2);
    assert_eq!(all.by_provider.len(), 1);
    assert_eq!(all.by_provider[0].provider, "shared-provider");
    assert_eq!(all.by_provider[0].tool, None);
    assert_eq!(all.by_provider[0].totals.total_tokens, 170);
    assert_eq!(all.by_tool.len(), 2);
    assert!(all.by_tool.iter().all(|r| r.provider.is_empty()));
    let filtered = analysis(
        &config,
        &index,
        UsageFilter {
            tools: vec!["pi".into()],
            granularity: "day".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(filtered.totals.total_tokens, 50);
    assert_eq!(filtered.by_model[0].tool.as_deref(), Some("pi"));
    assert!(!serde_json::to_string(&index).unwrap().contains("\"tool\""));
}

#[test]
fn annual_history_includes_older_than_ninety_days_and_aligns_dimensions() {
    let _g = TEST_LOCK.lock().unwrap();
    let (_dir, root, file) = setup(SourceKind::Claude, "annual.jsonl");
    append(&file, claude("current", 100, 20));
    let mut old = claude("two-hundred-days-ago", 200, 40);
    old["timestamp"] = json!((Utc::now() - Duration::days(200)).to_rfc3339());
    append(&file, old);
    let w = refresh_native_usage(&root).unwrap();
    assert_eq!(
        w.summary
            .windows
            .iter()
            .find(|w| w.period == "90d")
            .unwrap()
            .total_tokens,
        160
    );
    let year = w
        .summary
        .windows
        .iter()
        .find(|w| w.period == "365d")
        .unwrap();
    assert_eq!(year.total_tokens, 440);
    let history = w.summary.history.as_ref().unwrap();
    assert_eq!(history.coverage, "complete");
    assert_eq!(history.daily.len(), 2);
    for rows in [&history.tool_series, &history.model_series] {
        assert!(rows.iter().all(|row| row.values.len() == 365));
        assert_eq!(
            rows.iter()
                .flat_map(|row| row.values.iter().flatten())
                .sum::<u64>(),
            year.total_tokens
        );
        for day in &history.daily {
            let offset = (NaiveDate::parse_from_str(&day.date, "%Y-%m-%d").unwrap()
                - NaiveDate::parse_from_str(&history.from, "%Y-%m-%d").unwrap())
            .num_days() as usize;
            assert_eq!(
                rows.iter()
                    .map(|row| row.values[offset].unwrap_or(0))
                    .sum::<u64>(),
                day.total_tokens
            );
        }
    }
    let config = UsageConfig {
        lookback_days: 365,
        ..w.config
    };
    assert_eq!(
        save_usage_config(&root, config)
            .unwrap()
            .summary
            .total_tokens,
        440
    );
}

#[test]
fn legacy_index_rewinds_with_retained_totals_and_resumes_without_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("migration.jsonl");
    fs::write(&path, "").unwrap();
    let mut old = claude("old", 200, 40);
    old["timestamp"] = json!((Utc::now() - Duration::days(200)).to_rfc3339());
    append(&path, old.clone());
    for n in 0..20 {
        append(&path, json!({"type":"ignored","id":n}));
    }
    append(&path, claude("recent", 100, 20));
    let source = UsageSource {
        id: "legacy".into(),
        kind: SourceKind::Claude,
        enabled: true,
        path: dir.path().to_string_lossy().into_owned(),
    };
    let mut cache = scan::SourceCache::default();
    scan::refresh(
        &source,
        &mut cache,
        (Utc::now() - Duration::days(91)).timestamp_millis(),
    )
    .unwrap();
    assert_eq!(
        cache.files.values().flat_map(|f| f.events.values()).count(),
        1
    );
    let mut legacy = serde_json::to_value(&cache).unwrap();
    legacy.as_object_mut().unwrap().remove("history_version");
    legacy.as_object_mut().unwrap().remove("history_complete");
    for file in legacy["files"].as_object_mut().unwrap().values_mut() {
        file.as_object_mut().unwrap().remove("history_version");
        file.as_object_mut().unwrap().remove("history_complete");
    }
    cache = serde_json::from_value(legacy).unwrap();
    let cutoff = (Utc::now() - Duration::days(366)).timestamp_millis();
    scan::refresh_budget(
        &source,
        &mut cache,
        cutoff,
        scan::Budget {
            remaining: old.to_string().len() as u64 + 8,
            started: std::time::Instant::now(),
            partial: false,
        },
    )
    .unwrap();
    assert!(!cache.history_complete);
    assert_eq!(cache.status.status, "stale");
    assert_eq!(
        cache.files.values().flat_map(|f| f.events.values()).count(),
        2,
        "recent verified record must survive rewind"
    );
    let offset = cache.files.values().next().unwrap().offset;
    assert!(offset > 0 && offset < fs::metadata(&path).unwrap().len());
    cache = serde_json::from_slice(&serde_json::to_vec(&cache).unwrap()).unwrap();
    scan::refresh(&source, &mut cache, cutoff).unwrap();
    assert!(cache.history_complete);
    assert_eq!(
        cache
            .files
            .values()
            .flat_map(|f| f.events.values())
            .map(|e| e.tokens.total())
            .sum::<u64>(),
        440
    );
    scan::refresh(&source, &mut cache, cutoff).unwrap();
    assert_eq!(
        cache.files.values().flat_map(|f| f.events.values()).count(),
        2
    );
}

#[test]
fn natural_year_has_leap_day_future_null_and_partial_unknowns() {
    let mut daily = BTreeMap::new();
    let leap = NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
    let mut day = DailyTotals::default();
    day.totals.total_tokens = 123;
    daily.insert(leap, day);
    let partial = activity_year(&daily, leap, false, "partial");
    assert_eq!(partial.values.len(), 366);
    assert_eq!(partial.values[58], None);
    assert_eq!(partial.values[59], Some(123));
    assert_eq!(partial.values[60], None);
    let complete = activity_year(&daily, leap, true, "complete");
    assert_eq!(complete.values[58], Some(0));
    assert_eq!(complete.values[60], None);
    let next = activity_year(
        &daily,
        NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
        true,
        "complete",
    );
    assert_eq!(next.values.len(), 365);
    assert_eq!(next.from, "2025-01-01");
    assert_eq!(next.values[0], Some(0));
    assert!(next.values[1..].iter().all(Option::is_none));
}

#[test]
fn compact_model_trends_group_tail_without_losing_tokens() {
    let date = NaiveDate::from_ymd_opt(2024, 12, 31).unwrap();
    let mut day = DailyTotals::default();
    for n in 1..=20 {
        day.models.insert(
            ("codex".into(), "provider".into(), format!("model-{n}")),
            UsageTotals {
                total_tokens: n,
                ..Default::default()
            },
        );
    }
    let daily = BTreeMap::from([(date, day)]);
    let rows = trend_series(&daily, date - Duration::days(364), date, false, false);
    assert_eq!(rows.len(), 6);
    assert_eq!(rows.last().unwrap().key, "__other__");
    assert_eq!(
        rows.iter()
            .flat_map(|row| row.values.iter().flatten())
            .sum::<u64>(),
        210
    );
    assert!(rows.iter().all(|row| row.values[0].is_none()));
}

#[test]
fn migration_replaces_obsolete_file_records_only_after_backfill_completes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rewritten.jsonl");
    fs::write(&path, "").unwrap();
    append(&path, claude("old-file", 100, 20));
    let source = UsageSource {
        id: "rewrite".into(),
        kind: SourceKind::Claude,
        enabled: true,
        path: dir.path().to_string_lossy().into_owned(),
    };
    let mut cache = scan::SourceCache::default();
    scan::refresh(&source, &mut cache, 0).unwrap();
    cache.history_version = 0;
    for file in cache.files.values_mut() {
        file.history_version = 0;
    }
    fs::write(&path, "").unwrap();
    append(&path, claude("replacement", 200, 40));
    scan::refresh_budget(
        &source,
        &mut cache,
        0,
        scan::Budget {
            remaining: 20,
            started: std::time::Instant::now(),
            partial: false,
        },
    )
    .unwrap();
    assert_eq!(
        cache
            .files
            .values()
            .flat_map(|file| file.events.values())
            .map(|event| event.tokens.input)
            .sum::<u64>(),
        100
    );
    scan::refresh(&source, &mut cache, 0).unwrap();
    assert!(cache.history_complete);
    assert_eq!(
        cache
            .files
            .values()
            .flat_map(|file| file.events.values())
            .map(|event| event.tokens.input)
            .sum::<u64>(),
        200
    );
}

#[test]
fn unconfigured_history_never_fabricates_zero_activity() {
    let config = UsageConfig {
        sources: vec![],
        time_zone: "Asia/Tokyo".into(),
        lookback_days: 365,
    };
    let workspace = workspace(config, &Index::default()).unwrap();
    assert_eq!(workspace.summary.coverage.as_deref(), Some("unknown"));
    assert!(workspace
        .summary
        .activity_year
        .unwrap()
        .values
        .iter()
        .all(Option::is_none));
    let history = workspace.summary.history.unwrap();
    assert_eq!(history.coverage, "unknown");
    assert!(history.daily.is_empty());
    assert!(history.model_series.is_empty());
    assert!(history.tool_series.is_empty());
}

#[test]
fn large_codex_body_shows_tail_first_and_merges_it_exactly_once() {
    let dir = tempfile::tempdir().unwrap();
    let path=dir.path().join("rollout-long.jsonl");
    fs::write(&path,format!("{{\"timestamp\":\"{}\",\"type\":\"response_item\",\"payload\":{{\"content\":\"{}\"}}}}\n",stamp(),"x".repeat(3*1024*1024))).unwrap();
    let u=json!({"input_tokens":120,"cached_input_tokens":100,"output_tokens":7});
    append(&path,json!({"timestamp":stamp(),"type":"token_usage_record","payload":{"response_id":"r-1","usage":u}}));
    append(&path,json!({"timestamp":stamp(),"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":u,"last_token_usage":u}}}));
    let source=UsageSource{id:"codex".into(),kind:SourceKind::Codex,enabled:true,path:path.to_string_lossy().into_owned()};
    let mut cache=scan::SourceCache::default();
    scan::refresh_budget(&source,&mut cache,0,scan::Budget{remaining:4096,started:std::time::Instant::now(),partial:false}).unwrap();
    assert_eq!(cache.files.values().next().unwrap().events.len(),1);
    assert!(!cache.history_complete);
    scan::refresh(&source,&mut cache,0).unwrap();
    assert!(cache.history_complete);
    assert_eq!(cache.status.status,"ready");
    let file=cache.files.values().next().unwrap();
    assert_eq!(file.events.len(),1);
    assert_eq!(file.events.values().next().unwrap().tokens.total(),127);
}

#[test]
fn saturated_codex_index_keeps_advancing_without_rebilling_history() {
    use super::scan::{self, FileCache, SourceCache};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rollout-live.jsonl");
    fs::write(&path, "").unwrap();
    let source = UsageSource {
        id: "test".into(),
        kind: SourceKind::Codex,
        enabled: true,
        path: path.to_string_lossy().into_owned(),
    };
    let mut cache = SourceCache {
        history_version: scan::CODEX_VERSION,
        fingerprint: fingerprint(&source),
        ..Default::default()
    };
    let mut file = FileCache {
        history_version: scan::CODEX_VERSION,
        ..Default::default()
    };
    let before = Utc::now().timestamp_millis() - 2 * 86400000;
    for n in 0..scan::MAX_EVENTS {
        let row = Event {
            key: format!("{n:064x}"),
            timestamp: before + n as i64,
            model: "m".into(),
            provider: "p".into(),
            tokens: Tokens {
                input: 1,
                output: 2,
                read: 3,
                write: 4,
            },
            requests: 1,
            final_record: true,
            session_aggregate: false,
            observed_at: None,
        };
        file.events.insert(row.key.clone(), row);
    }
    cache
        .files
        .insert(parser::hash(path.to_string_lossy().as_bytes()), file);
    let message = json!({"timestamp":stamp(),"type":"token_usage_record","payload":{"response_id":"unique","usage":{"input_tokens":123,"output_tokens":7}}});
    append(&path, message.clone());
    scan::refresh(&source, &mut cache, 0).unwrap();
    assert_eq!(cache.status.status, "ready");
    let packed = serde_json::to_vec(&cache).unwrap();
    assert!(packed.len() < 20 * 1024 * 1024);
    let mut cache: SourceCache = serde_json::from_slice(&packed).unwrap();
    append(&path, message);
    scan::refresh(&source, &mut cache, 0).unwrap();
    let f = cache.files.values().next().unwrap();
    assert_eq!(f.rows().count(), scan::MAX_EVENTS + 1);
    assert_eq!(f.rows().map(|e| e.tokens.total()).sum::<u64>(), 1000130);
    assert_eq!(f.rows().map(|e| e.requests).sum::<u64>(), 100001);
    assert!(f.events.len() < scan::MAX_EVENTS / 2);
    scan::refresh(&source, &mut cache, before + 12345).unwrap();
    assert_eq!(
        cache.files.values().next().unwrap().rows().count(),
        100001 - 12345
    );
    fs::write(&path, "").unwrap();
    scan::refresh(&source, &mut cache, 0).unwrap();
    assert_eq!(cache.files.values().next().unwrap().rows().count(), 0);
}
