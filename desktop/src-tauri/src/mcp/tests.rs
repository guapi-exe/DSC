use super::*;
#[test]
fn history_tool_and_snapshot_resource_restore_are_revision_guarded() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::new(dir.path());
    ready(&mut s);
    let mut p = serde_json::to_value(
        extensions::template(ExtensionKind::DesktopPage, "history-page", "History").unwrap(),
    )
    .unwrap();
    assert_eq!(
        tool(
            &mut s,
            "dsc_extension_save",
            json!({"extension":p,"expectedRevision":0})
        )["result"]["isError"],
        false
    );
    p["version"] = json!("2");
    tool(
        &mut s,
        "dsc_extension_save",
        json!({"extension":p,"expectedRevision":1}),
    );
    let h = tool(
        &mut s,
        "dsc_extension_history",
        json!({"id":"history-page"}),
    )["result"]["structuredContent"]
        .clone();
    assert_eq!(h["revision"], 2);
    assert_eq!(h["snapshots"].as_array().unwrap().len(), 1);
    let snap = h["snapshots"][0]["snapshotId"].as_str().unwrap();
    let resource = request(
        &mut s,
        30,
        "resources/read",
        json!({"uri":format!("dsc://extensions/history-page/history/{snap}")}),
    );
    let old: Value =
        serde_json::from_str(resource["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(old["version"], "1.0.0");
    assert_eq!(
        tool(
            &mut s,
            "dsc_extension_restore",
            json!({"id":"history-page","snapshotId":snap,"expectedRevision":1})
        )["result"]["isError"],
        true
    );
    let restored = tool(
        &mut s,
        "dsc_extension_restore",
        json!({"id":"history-page","snapshotId":snap,"expectedRevision":2}),
    );
    assert_eq!(restored["result"]["structuredContent"]["revision"], 3);
    assert_eq!(
        restored["result"]["structuredContent"]["extensions"][0]["enabled"],
        false
    );
}
fn request(session: &mut Session, id: u64, method: &str, params: Value) -> Value {
    session
        .handle(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
        .unwrap()
}
fn ready(session: &mut Session) {
    let r = request(
        session,
        1,
        "initialize",
        json!({"protocolVersion":PROTOCOL_VERSION,"capabilities":{},"clientInfo":{"name":"fixture","version":"1"}}),
    );
    assert_eq!(r["result"]["protocolVersion"], PROTOCOL_VERSION);
    assert!(session
        .handle(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .is_none());
}
fn tool(session: &mut Session, name: &str, args: Value) -> Value {
    request(
        session,
        10,
        "tools/call",
        json!({"name":name,"arguments":args}),
    )
}
#[test]
fn lifecycle_negotiates_only_declared_version_and_notifications_never_reply() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::new(dir.path());
    assert!(request(&mut s, 1, "tools/list", json!({}))
        .get("error")
        .is_some());
    let r = request(
        &mut s,
        2,
        "initialize",
        json!({"protocolVersion":"2026-07-28","capabilities":{},"clientInfo":{"name":"fixture","version":"1"}}),
    );
    assert_eq!(r["result"]["protocolVersion"], PROTOCOL_VERSION);
    assert!(s
        .handle(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .is_none());
    assert!(s
        .handle(json!({"jsonrpc":"2.0","method":"unknown/notification","params":{"bad":true}}))
        .is_none());
    assert!(s
        .handle(json!({"jsonrpc":"2.0","id":5,"result":{}}))
        .is_none());
    assert_eq!(
        request(&mut s, 3, "server/discover", json!({}))["error"]["code"],
        -32601
    );
    assert_eq!(request(&mut s, 4, "ping", json!({}))["result"], json!({}));
}
#[test]
fn complete_authoring_workflow_and_stale_revision() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::new(dir.path());
    ready(&mut s);
    assert_eq!(
        request(&mut s, 2, "tools/list", json!({}))["result"]["tools"]
            .as_array()
            .unwrap()
            .len(),
        12
    );
    let p = tool(
        &mut s,
        "dsc_template_get",
        json!({"kind":"desktop.page","id":"mcp-page","name":"MCP page"}),
    )["result"]["structuredContent"]
        .clone();
    assert_eq!(
        tool(&mut s, "dsc_extension_validate", json!({"extension":p}))["result"]
            ["structuredContent"]["ok"],
        true
    );
    assert_eq!(
        tool(&mut s, "dsc_extension_preview", json!({"extension":p}))["result"]
            ["structuredContent"]["sample"],
        true
    );
    let saved = tool(
        &mut s,
        "dsc_extension_save",
        json!({"extension":p,"expectedRevision":0}),
    );
    assert_eq!(saved["result"]["structuredContent"]["revision"], 1);
    assert_eq!(
        saved["result"]["structuredContent"]["extensions"][0]["enabled"],
        false
    );
    assert_eq!(
        tool(
            &mut s,
            "dsc_extension_save",
            json!({"extension":p,"expectedRevision":0})
        )["result"]["isError"],
        true
    );
    let enabled = tool(
        &mut s,
        "dsc_extension_set_enabled",
        json!({"id":"mcp-page","enabled":true,"expectedRevision":1}),
    );
    assert_eq!(
        enabled["result"]["structuredContent"]["extensions"][0]["enabled"],
        true
    );
    let read = request(
        &mut s,
        3,
        "resources/read",
        json!({"uri":"dsc://extensions/mcp-page"}),
    );
    assert_eq!(
        serde_json::from_str::<Value>(read["result"]["contents"][0]["text"].as_str().unwrap())
            .unwrap(),
        p
    );
    let removed = tool(
        &mut s,
        "dsc_extension_remove",
        json!({"id":"mcp-page","expectedRevision":2}),
    );
    assert_eq!(removed["result"]["structuredContent"]["revision"], 3);
    assert!(extensions::get_workspace(dir.path())
        .unwrap()
        .extensions
        .is_empty());
}
#[test]
fn schema_resources_and_prompt_are_discoverable_without_filesystem_access() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::new(dir.path());
    ready(&mut s);
    assert_eq!(
        request(&mut s, 2, "resources/list", json!({}))["result"]["resources"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    let schema = request(
        &mut s,
        3,
        "resources/read",
        json!({"uri":"dsc://schemas/extension-package-v1"}),
    );
    assert!(schema["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("desktop.page"));
    for uri in [
        "file:///C:/Users/private/auth.json",
        "https://example.com",
        "dsc://extensions/../../secret",
    ] {
        assert_eq!(
            request(&mut s, 4, "resources/read", json!({"uri":uri}))["error"]["code"],
            -32002
        );
    }
    assert_eq!(
        request(&mut s, 5, "prompts/list", json!({}))["result"]["prompts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(request(
        &mut s,
        6,
        "prompts/get",
        json!({"name":"dsc_design_extension","arguments":{"goal":"A quiet usage page"}})
    )["result"]["messages"]
        .is_array());
}
#[test]
fn malformed_calls_use_protocol_errors_but_tool_validation_is_actionable() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::new(dir.path());
    ready(&mut s);
    assert_eq!(
        tool(&mut s, "nonexistent", json!({}))["error"]["code"],
        -32602
    );
    assert_eq!(
        tool(
            &mut s,
            "dsc_template_get",
            json!({"kind":"arbitrary.javascript","id":"bad","name":"Bad"})
        )["result"]["isError"],
        true
    );
    let p = tool(
        &mut s,
        "dsc_template_get",
        json!({"kind":"device.card","id":"bad-card","name":"Bad card"}),
    )["result"]["structuredContent"]
        .clone();
    let mut bad = p;
    bad["card"]["source"] = json!("return {render=function() while true do end end}");
    assert_eq!(
        tool(&mut s, "dsc_extension_validate", json!({"extension":bad}))["result"]["isError"],
        true
    );
    assert!(!dir.path().join("extensions.json").exists());
}
#[test]
fn stdio_is_newline_delimited_json_only_and_bad_lines_do_not_corrupt_next_request() {
    let dir = tempfile::tempdir().unwrap();
    let input=b"not json\n{\"jsonrpc\":\"2.0\",\"method\":\"ignored\"}\n{\"jsonrpc\":\"2.0\",\"id\":\"ping-id\",\"method\":\"ping\"}\n";
    let mut output = vec![];
    serve(dir.path(), std::io::Cursor::new(input), &mut output).unwrap();
    let lines = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["error"]["code"], -32700);
    assert_eq!(lines[1]["id"], "ping-id");
    assert_eq!(lines[1]["result"], json!({}));
}
#[test]
fn oversized_input_closes_connection_and_unterminated_frame_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let input = vec![b'x'; MAX_REQUEST_BYTES + 1];
    let mut output = vec![];
    serve(dir.path(), std::io::Cursor::new(input), &mut output).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&output).unwrap()["error"]["code"],
        -32600
    );
    let mut output = vec![];
    serve(
        dir.path(),
        std::io::Cursor::new(b"{\"jsonrpc\":\"2.0\"}"),
        &mut output,
    )
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&output).unwrap()["error"]["code"],
        -32700
    );
}
#[test]
fn tool_rate_budget_does_not_block_control_ping() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::new(dir.path());
    ready(&mut s);
    for _ in 0..120 {
        assert_eq!(
            tool(&mut s, "dsc_capabilities", json!({}))["result"]["isError"],
            false
        );
    }
    assert_eq!(
        tool(&mut s, "dsc_capabilities", json!({}))["result"]["isError"],
        true
    );
    assert_eq!(request(&mut s, 9, "ping", json!({}))["result"], json!({}));
}

#[test]
fn installed_sidebar_updates_preserve_page_and_reject_stale_writes() {
    let root=tempfile::tempdir().unwrap();
    let mut session=Session::new(root.path());
    ready(&mut session);
    let page=extensions::template(ExtensionKind::DesktopPage,"fleet-view","设备进度").unwrap();
    extensions::save_extension(root.path(),&page,0,Origin::Mcp).unwrap();
    extensions::set_enabled(root.path(),&page.id,true,1).unwrap();
    let before=extensions::workspace_stamp(root.path()).unwrap();
    let args=json!({"id":"fleet-view","expectedRevision":2,"sidebar":{"label":"设备进度","icon":"Printer3D","after":"printers","shortcuts":["printers","overview"]}});
    let response=tool(&mut session,"dsc_sidebar_set",args.clone());
    assert_eq!(response["result"]["structuredContent"]["revision"],3);
    assert_eq!(response["result"]["structuredContent"]["extensions"][0]["sidebar"]["after"],"printers");
    assert_ne!(before,extensions::workspace_stamp(root.path()).unwrap());
    assert_eq!(tool(&mut session,"dsc_sidebar_set",args.clone())["result"]["isError"],true);
    for field in ["icon","after","shortcuts"] {
        let mut invalid=args.clone();invalid["expectedRevision"]=json!(3);
        invalid["sidebar"][field]=if field=="shortcuts" {json!(["file:///tmp"])} else {json!("javascript:0")};
        assert_eq!(tool(&mut session,"dsc_sidebar_set",invalid)["result"]["isError"],true);
    }
    let ws=extensions::get_workspace(root.path()).unwrap();
    assert!(ws.extensions[0].enabled);
    assert_eq!(serde_json::to_value(&ws.extensions[0].package.page).unwrap(),serde_json::to_value(&page.page).unwrap());
    assert_eq!(tool(&mut session,"dsc_sidebar_reset",json!({"id":"fleet-view","expectedRevision":3}))["result"]["structuredContent"]["revision"],4);
    let history=extensions::get_history(root.path(),&page.id).unwrap();
    assert_eq!(history.snapshots.len(),2);
    assert!(extensions::get_workspace(root.path()).unwrap().extensions[0].package.sidebar.is_none());
}
