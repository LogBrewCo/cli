//! Local stdio MCP server (`logbrew mcp serve`) contract and loopback tests.

use crate::matchers::{body_json, query_param};
use crate::{Mock, MockServer, ResponseTemplate, TestResult, rendered_json_error};
use logbrew_cli::{Command, McpServeOptions, parse_command};
use serde_json::{Value, json};
use std::io::Write as _;
use std::path::Path;
use std::process::{Command as ProcessCommand, Output, Stdio};

const PROJECT_ONE: &str = "11111111-1111-4111-8111-111111111111";
const PROJECT_TWO: &str = "22222222-2222-4222-8222-222222222222";
const ISSUE_ONE: &str = "33333333-3333-4333-8333-333333333333";
const ISSUE_TWO: &str = "44444444-4444-4444-8444-444444444444";

#[test]
fn serve_grammar_parses_flags_and_fails_closed() -> TestResult {
    let bare = parse_command(["logbrew", "mcp", "serve"])?;
    assert_eq!(
        bare,
        Command::McpServe {
            options: McpServeOptions::default()
        }
    );
    assert!(
        bare.http_path().is_none() && bare.http_method().is_none() && !bare.wants_json(),
        "serve has no single REST route or CLI --json"
    );

    let configured = parse_command([
        "logbrew",
        "mcp",
        "serve",
        "--project",
        PROJECT_ONE,
        &format!("--project-id={}", PROJECT_TWO.to_ascii_uppercase()),
        "--allow-write",
        "--url=https://api.example.test/",
    ])?;
    assert_eq!(
        configured,
        Command::McpServe {
            options: McpServeOptions {
                project_ids: vec![PROJECT_ONE.to_owned(), PROJECT_TWO.to_owned()],
                allow_write: true,
                api_url: Some(String::from("https://api.example.test")),
            }
        }
    );

    for invalid in [
        "logbrew mcp serve --json",
        "logbrew mcp --json serve",
        "logbrew mcp serve --project not-a-uuid",
        &format!("logbrew mcp serve --project {PROJECT_ONE} --project {PROJECT_ONE}"),
        "logbrew mcp serve --allow-write --allow-write",
        "logbrew mcp serve --url ftp://api.example.test",
        "logbrew mcp serve --url https://user:hostile@api.example.test",
        "logbrew mcp serve --url https://api.example.test/extra",
        "logbrew mcp serve --url https://a.example.test --url https://b.example.test",
        "logbrew mcp serve --unknown hostile-secret",
        "logbrew mcp serve extra-hostile-arg",
    ] {
        let args = invalid.split_whitespace().collect::<Vec<_>>();
        let (body, text) = rendered_json_error(args.as_slice())?;
        assert_eq!(body["error"], "invalid_mcp_command", "{invalid}");
        assert!(
            !text.contains("hostile"),
            "{invalid} echoed hostile argument"
        );
    }
    Ok(())
}

async_test!(serve_end_to_end_stdio_reuses_stored_login_and_refreshes_on_401 -> TestResult, {
    let server = MockServer::start().await?;
    let home = super::isolated_home("logbrew-mcp-serve", "stored-login")?;
    let session = super::write_test_session(home.as_path(), server.uri().as_str(), "stale-access", "stored-refresh")?;
    super::set_private_file_mode(session.as_path())?;

    Mock::auth("GET", "/api/projects", "stale-access")
        .and(query_param("response_version", "2"))
        .respond_with(ResponseTemplate::new(401).set_body_json(&json!({
            "error": "expired", "code": "unauthorized", "next": "run logbrew login",
            "next_action": {"code": "sign_in", "target": "auth"}
        })))
        .expect(1)
        .mount(&server);
    Mock::route("POST", "/api/auth/refresh")
        .and(body_json(json!({"refresh_token": "stored-refresh"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(&json!({
            "access_token": "fresh-access", "refresh_token": "fresh-refresh"
        })))
        .expect(1)
        .mount(&server);
    Mock::auth("GET", "/api/projects", "fresh-access")
        .and(query_param("response_version", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&json!({
            "projects": [{"id": PROJECT_ONE, "name": "Checkout API"}]
        })))
        .expect(1)
        .mount(&server);
    Mock::auth("GET", "/api/telemetry/issues", "fresh-access")
        .and(query_param("status", "unresolved"))
        .and(query_param("limit", "5"))
        .and(query_param("pagination", "cursor"))
        .and(query_param("response_version", "8"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&json!({
            "issues": [{"id": ISSUE_ONE, "title": "Payment timeout"}], "next_cursor": null
        })))
        .expect(1)
        .mount(&server);
    Mock::auth("GET", "/api/telemetry/issues/ownership", "fresh-access")
        .and(query_param("project_id", PROJECT_ONE))
        .and(query_param("response_version", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&json!({
            "project_id": PROJECT_ONE, "rules": "", "codeowners": "", "updated_at": null,
            "unresolved_owners": [], "auto_assign": true
        })))
        .expect(1)
        .mount(&server);

    let payload = join_lines(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25"}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "ping"}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "search", "arguments": {"query": "issues list"}}}),
        json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "projects_list", "arguments": {}}}),
        json!({"jsonrpc": "2.0", "id": "call-6", "method": "tools/call", "params": {"name": "execute", "arguments": {"operation": "issues.list.v8", "input": {"status": "unresolved", "limit": 5}}}}),
        json!({"jsonrpc": "2.0", "id": "call-7", "method": "tools/call", "params": {"name": "execute", "arguments": {"operation": "issues.ownership.v2", "input": {"project_id": PROJECT_ONE}}}}),
    ]);
    let output = run_stdio(serve_cmd(home.as_path(), Some(server.uri().as_str()), None, &[]), payload).await?;
    let persisted = serde_json::from_str::<Value>(&std::fs::read_to_string(session.as_path())?)?;
    let _cleanup = std::fs::remove_dir_all(home.as_path());

    assert!(output.status.success() && output.stderr.is_empty(), "clean stdio session failed: {}", String::from_utf8_lossy(output.stderr.as_slice()));
    assert_eq!(persisted["access_token"], "fresh-access");
    assert_eq!(persisted["refresh_token"], "fresh-refresh");

    let res = parse_jsonrpc_lines(&output)?;
    assert_eq!(res.len(), 7, "notification must emit no line");
    assert_eq!(res[0]["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(
        res[0]["result"]["capabilities"],
        json!({"prompts": {"listChanged": false}, "tools": {}})
    );
    assert_eq!(res[0]["result"]["serverInfo"]["name"], "logbrew-cli");
    assert_eq!(res[1]["result"], json!({}));
    let names = res[2]["result"]["tools"].as_array().ok_or("tools array")?.iter().filter_map(|t| t["name"].as_str()).collect::<Vec<_>>();
    assert!(names.contains(&"projects_list") && names.contains(&"issues_list") && !names.contains(&"issues_resolve"), "default tools/list must expose reads only");
    assert_eq!(res[3]["result"]["structuredContent"]["data"]["operations"][0]["id"], "issues.list.v8");
    assert_eq!(res[4]["result"]["structuredContent"]["data"]["projects"][0]["id"], PROJECT_ONE);
    assert_eq!(res[5]["id"], "call-6");
    assert_eq!(res[5]["result"]["structuredContent"]["data"]["issues"][0]["title"], "Payment timeout");
    assert_eq!(res[6]["id"], "call-7");
    assert_eq!(res[6]["result"]["structuredContent"]["data"]["auto_assign"], true);
    Ok(())
});

async_test!(serve_enforces_project_scope_read_keys_and_write_confirmations -> TestResult, {
    let server = MockServer::start().await?;
    let home = super::isolated_home("logbrew-mcp-serve", "scope-and-write")?;

    Mock::auth("GET", "/api/auth/read-key", "lbw_read_demo")
        .respond_with(ResponseTemplate::new(200).set_body_json(&json!({
            "kind": "read", "project_id": PROJECT_ONE, "project_name": "Read Key Project"
        })))
        .expect(1)
        .mount(&server);
    let rk_out = run_stdio(
        serve_cmd(home.as_path(), None, Some("lbw_read_demo"), &["--url", server.uri().as_str()]),
        join_lines(&[
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "projects_list", "arguments": {}}}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "issues_resolve", "arguments": {"issue_id": ISSUE_ONE}}}),
        ]),
    ).await?;
    assert!(rk_out.status.success(), "read-key session must exit cleanly");
    let rk_res = parse_jsonrpc_lines(&rk_out)?;
    assert_eq!(rk_res[0]["result"]["structuredContent"]["data"]["projects"][0]["id"], PROJECT_ONE);
    assert_eq!(rk_res[1]["result"]["structuredContent"]["error"]["code"], "permission_denied");

    Mock::auth("GET", "/api/projects", "account-token")
        .and(query_param("response_version", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&json!({
            "projects": [{"id": PROJECT_ONE, "name": "Allowed"}, {"id": PROJECT_TWO, "name": "Hidden"}]
        })))
        .expect(1)
        .mount(&server);
    Mock::auth("GET", "/api/telemetry/issues", "account-token")
        .and(query_param("project_id", PROJECT_ONE))
        .and(query_param("pagination", "cursor"))
        .and(query_param("response_version", "8"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&json!({"issues": [], "next_cursor": null})))
        .expect(1)
        .mount(&server);
    Mock::auth("GET", format!("/api/telemetry/issues/{ISSUE_ONE}"), "account-token")
        .and(query_param("response_version", "4"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&json!({"id": ISSUE_ONE, "project_id": PROJECT_ONE})))
        .expect(1)
        .mount(&server);
    Mock::auth("PATCH", format!("/api/telemetry/issues/{ISSUE_ONE}"), "account-token")
        .and(query_param("response_version", "5"))
        .and(body_json(json!({"status": "archived"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(&json!({"id": ISSUE_ONE, "project_id": PROJECT_ONE, "status": "archived"})))
        .expect(1)
        .mount(&server);
    Mock::auth("GET", format!("/api/telemetry/issues/{ISSUE_TWO}"), "account-token")
        .and(query_param("response_version", "4"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&json!({"id": ISSUE_TWO, "project_id": PROJECT_TWO})))
        .expect(1)
        .mount(&server);

    let (home_child, uri) = (home.clone(), server.uri());
    let interactive =
        tokio::task::spawn_blocking(move || run_scoped_write_session(home_child.as_path(), uri.as_str()))
            .await?;
    let _cleanup = std::fs::remove_dir_all(home.as_path());
    interactive.map_err(std::io::Error::other)?;
    Ok(())
});

fn send_rpc(
    stdin: &mut std::process::ChildStdin,
    stdout: &mut std::io::BufReader<std::process::ChildStdout>,
    msg: &Value,
) -> Result<Value, String> {
    writeln!(stdin, "{msg}").map_err(|e| e.to_string())?;
    stdin.flush().map_err(|e| e.to_string())?;
    let mut line = String::new();
    if std::io::BufRead::read_line(stdout, &mut line).map_err(|e| e.to_string())? == 0 {
        return Err(String::from("unexpected EOF"));
    }
    serde_json::from_str(line.trim()).map_err(|e| e.to_string())
}

fn run_scoped_write_session(home: &Path, uri: &str) -> Result<(), String> {
    let mut child = serve_cmd(
        home,
        Some(uri),
        Some("account-token"),
        &["--project", PROJECT_ONE, "--allow-write"],
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .map_err(|e| e.to_string())?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| String::from("missing stdin"))?;
    let mut stdout = std::io::BufReader::new(
        child
            .stdout
            .take()
            .ok_or_else(|| String::from("missing stdout"))?,
    );

    assert_scoped_reads(&mut stdin, &mut stdout)?;
    assert_destructive_confirmation(&mut stdin, &mut stdout)?;

    drop(stdin);
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(String::from("non-zero exit on EOF"));
    }
    Ok(())
}

fn assert_scoped_reads(
    stdin: &mut std::process::ChildStdin,
    stdout: &mut std::io::BufReader<std::process::ChildStdout>,
) -> Result<(), String> {
    let listed = send_rpc(
        stdin,
        stdout,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
    )?;
    let archive = listed["result"]["tools"]
        .as_array()
        .and_then(|a| a.iter().find(|t| t["name"] == "issues_archive"))
        .ok_or_else(|| String::from("missing issues_archive"))?;
    assert_eq!(archive["annotations"]["destructiveHint"], true);

    let projects = send_rpc(
        stdin,
        stdout,
        &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "projects_list", "arguments": {}}}),
    )?;
    let rows = projects["result"]["structuredContent"]["data"]["projects"]
        .as_array()
        .ok_or_else(|| String::from("projects array"))?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], PROJECT_ONE);

    let defaulted = send_rpc(
        stdin,
        stdout,
        &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "issues_list", "arguments": {}}}),
    )?;
    assert_eq!(defaulted["result"]["isError"], false);

    let denied = send_rpc(
        stdin,
        stdout,
        &json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "issues_list", "arguments": {"project_id": PROJECT_TWO}}}),
    )?;
    assert_eq!(
        denied["result"]["structuredContent"]["error"]["code"],
        "permission_denied"
    );

    let cross_write = send_rpc(
        stdin,
        stdout,
        &json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "issues_resolve", "arguments": {"issue_id": ISSUE_TWO}}}),
    )?;
    assert_eq!(
        cross_write["result"]["structuredContent"]["error"]["code"],
        "permission_denied"
    );
    Ok(())
}

fn assert_destructive_confirmation(
    stdin: &mut std::process::ChildStdin,
    stdout: &mut std::io::BufReader<std::process::ChildStdout>,
) -> Result<(), String> {
    let step1 = send_rpc(
        stdin,
        stdout,
        &json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "issues_archive", "arguments": {"issue_id": ISSUE_ONE}}}),
    )?;
    assert_eq!(
        step1["result"]["structuredContent"]["data"]["confirmation_required"],
        true
    );
    let expires_at = step1["result"]["structuredContent"]["data"]["expires_at"]
        .as_str()
        .ok_or_else(|| String::from("missing confirmation expires_at"))?;
    assert!(
        expires_at.ends_with('Z') && expires_at.contains('T'),
        "confirmation expires_at must be RFC 3339 UTC, got {expires_at}"
    );
    let token = step1["result"]["structuredContent"]["data"]["confirmation"]
        .as_str()
        .ok_or_else(|| String::from("missing token"))?
        .to_owned();

    let wrong = send_rpc(
        stdin,
        stdout,
        &json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "issues_archive", "arguments": {"issue_id": ISSUE_ONE, "confirmation": "wrong"}}}),
    )?;
    assert_eq!(
        wrong["result"]["structuredContent"]["error"]["code"],
        "invalid_input"
    );

    let ok = send_rpc(
        stdin,
        stdout,
        &json!({"jsonrpc": "2.0", "id": 8, "method": "tools/call", "params": {"name": "issues_archive", "arguments": {"issue_id": ISSUE_ONE, "confirmation": token.as_str()}}}),
    )?;
    assert_eq!(
        ok["result"]["structuredContent"]["data"]["status"],
        "archived"
    );

    let replay = send_rpc(
        stdin,
        stdout,
        &json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": {"name": "issues_archive", "arguments": {"issue_id": ISSUE_ONE, "confirmation": token.as_str()}}}),
    )?;
    assert_eq!(
        replay["result"]["structuredContent"]["error"]["code"],
        "invalid_input"
    );
    Ok(())
}

async_test!(serve_rejects_unauthenticated_and_contradictory_startup -> TestResult, {
    let server = MockServer::start().await?;
    let home = super::isolated_home("logbrew-mcp-serve", "unauth")?;
    for (label, token, extra_args, expected) in [
        ("missing_token", None, &[][..], "logbrew login"),
        ("ingest_key", Some("lbw_ingest_secret"), &[][..], "account or read-key authentication is required"),
        ("read_key_allow_write", Some("lbw_read_secret"), &["--allow-write"][..], "--allow-write"),
    ] {
        let out = run_stdio(serve_cmd(home.as_path(), Some(server.uri().as_str()), token, extra_args), Vec::new()).await?;
        assert!(!out.status.success() && out.stdout.is_empty(), "{label} must fail with empty stdout");
        let stderr = String::from_utf8(out.stderr)?;
        assert!(stderr.contains(expected) && !stderr.contains("secret"), "{label} stderr mismatch: {stderr}");
    }
    let _cleanup = std::fs::remove_dir_all(home.as_path());
    assert!(server.received_requests().is_empty(), "failed startup must make zero network calls");
    Ok(())
});

async_test!(serve_handles_malformed_oversized_injection_and_hostile_upstream_errors -> TestResult, {
    let server = MockServer::start().await?;
    let home = super::isolated_home("logbrew-mcp-serve", "adversarial")?;
    let secret = "acct-secret-tok";
    Mock::auth("GET", "/api/projects", secret)
        .and(query_param("response_version", "2"))
        .respond_with(ResponseTemplate::new(500).set_body_string(format!("err {secret} hostile-stack")))
        .expect(1)
        .mount(&server);

    let mut payload = Vec::new();
    for line in [
        "{not valid json",
        "[{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}]",
        "{\"jsonrpc\":\"2.0\",\"id\":null,\"method\":\"ping\"}",
        "{\"jsonrpc\":\"2.0\",\"id\":10,\"method\":\"secret/hidden_method\"}",
        "{\"jsonrpc\":\"2.0\",\"id\":11,\"method\":\"tools/list\",\"params\":{\"cursor\":\"abc\"}}",
        "{\"jsonrpc\":\"2.0\",\"id\":12,\"method\":\"tools/call\",\"params\":{\"name\":\"secret_tool\",\"arguments\":{}}}",
        "{\"jsonrpc\":\"2.0\",\"id\":13,\"method\":\"tools/call\",\"params\":{\"name\":\"issues_investigate\",\"arguments\":{\"issue_id\":\"../usage\"}}}",
        "{\"jsonrpc\":\"2.0\",\"id\":14,\"method\":\"tools/call\",\"params\":{\"name\":\"projects_list\",\"arguments\":{}}}",
    ] {
        payload.extend_from_slice(line.as_bytes());
        payload.push(b'\n');
    }
    payload.extend(std::iter::repeat_n(b'x', (1024 * 1024) + 64));
    payload.push(b'\n');
    payload.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"id\":15,\"method\":\"ping\"}\r\n");

    let out = run_stdio(serve_cmd(home.as_path(), Some(server.uri().as_str()), Some(secret), &[]), payload).await?;
    let _cleanup = std::fs::remove_dir_all(home.as_path());
    assert!(out.status.success() && out.stderr.is_empty(), "server must recover and keep stderr empty");
    let raw = String::from_utf8(out.stdout.clone())?;
    assert!(!raw.contains(secret) && !raw.contains("hostile-stack") && !raw.contains("secret/hidden_method") && !raw.contains("secret_tool"), "stdout leaked rejected input or secret");

    let res = parse_jsonrpc_lines(&out)?;
    assert_eq!(res.len(), 10);
    assert_eq!(res[0]["error"]["code"], -32_700);
    assert_eq!(res[1]["error"]["code"], -32_600);
    assert_eq!(res[2]["error"]["code"], -32_600);
    assert_eq!(res[3]["error"]["code"], -32_601);
    assert_eq!(res[4]["error"]["code"], -32_602);
    assert_eq!(res[5]["error"]["code"], -32_602);
    assert_eq!(res[6]["result"]["structuredContent"]["error"]["code"], "invalid_input");
    assert_eq!(res[7]["result"]["structuredContent"]["error"]["code"], "unavailable");
    assert_eq!(res[8]["error"]["code"], -32_600);
    assert_eq!(res[9]["id"], 15);
    assert_eq!(res[9]["result"], json!({}));
    Ok(())
});

async_test!(serve_exposes_static_prompts_and_output_schemas -> TestResult, {
    const EXPECTED_PROMPTS: [&str; 4] = [
        "debug_production_issue",
        "investigate_slow_trace",
        "verify_release_health",
        "analyze_product_funnel",
    ];
    let server = MockServer::start().await?;
    let home = super::isolated_home("logbrew-mcp-serve", "prompts-and-schemas")?;

    let payload = join_lines(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25"}}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "prompts/list"}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "prompts/get", "params": {"name": "debug_production_issue", "arguments": {"issue_id": "iss_123", "project_id": PROJECT_ONE}}}),
        json!({"jsonrpc": "2.0", "id": 4, "method": "prompts/get", "params": {"name": "investigate_slow_trace", "arguments": {"trace_id": "trc_456"}}}),
        json!({"jsonrpc": "2.0", "id": 5, "method": "prompts/get", "params": {"name": "verify_release_health", "arguments": {"project_id": PROJECT_ONE, "release": "1.2.3", "environment": "production"}}}),
        json!({"jsonrpc": "2.0", "id": 6, "method": "prompts/get", "params": {"name": "analyze_product_funnel", "arguments": {"project_id": PROJECT_ONE, "since": "2026-12-01T00:00:00Z"}}}),
        json!({"jsonrpc": "2.0", "id": 7, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 8, "method": "tools/call", "params": {"name": "search", "arguments": {"operation": "issues.list.v8"}}}),
        json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": {"name": "search", "arguments": {"operation": "issues.list.v8", "output_schema": false}}}),
        json!({"jsonrpc": "2.0", "id": 10, "method": "tools/call", "params": {"name": "search", "arguments": {"operation": "issues.list.v8", "output_schema": true}}}),
        json!({"jsonrpc": "2.0", "id": 11, "method": "tools/call", "params": {"name": "search", "arguments": {"operation": "issues.list.v8", "output_schema": "yes"}}}),
        json!({"jsonrpc": "2.0", "id": 12, "method": "tools/call", "params": {"name": "search", "arguments": {"operation": "issues.ownership.v2", "output_schema": true}}}),
        json!({"jsonrpc": "2.0", "id": 13, "method": "tools/call", "params": {"name": "search", "arguments": {"query": "issues", "output_schema": true}}}),
        json!({"jsonrpc": "2.0", "id": 20, "method": "prompts/list", "params": {"cursor": "SYNTHETIC_PRIVATE_CURSOR"}}),
        json!({"jsonrpc": "2.0", "id": 21, "method": "prompts/list", "params": {"cursor": null}}),
        json!({"jsonrpc": "2.0", "id": 22, "method": "prompts/get", "params": {"name": "SYNTHETIC_UNKNOWN_PROMPT"}}),
        json!({"jsonrpc": "2.0", "id": 23, "method": "prompts/get", "params": {"name": "debug_production_issue"}}),
        json!({"jsonrpc": "2.0", "id": 24, "method": "prompts/get", "params": {"name": "debug_production_issue", "arguments": {}}}),
        json!({"jsonrpc": "2.0", "id": 25, "method": "prompts/get", "params": {"name": "debug_production_issue", "arguments": {"issue_id": "   "}}}),
        json!({"jsonrpc": "2.0", "id": 26, "method": "prompts/get", "params": {"name": "debug_production_issue", "arguments": {"issue_id": "iss_1", "extra": "SYNTHETIC_PRIVATE_ARG"}}}),
        json!({"jsonrpc": "2.0", "id": 27, "method": "prompts/get", "params": {"name": "debug_production_issue", "arguments": {"issue_id": "iss_1\nSYNTHETIC_PRIVATE_LINE"}}}),
        json!({"jsonrpc": "2.0", "id": 28, "method": "prompts/get", "params": {"name": "debug_production_issue", "arguments": {"issue_id": 123}}}),
        json!({"jsonrpc": "2.0", "id": 29, "method": "prompts/get", "params": {"name": ["SYNTHETIC_PRIVATE_NAME"], "arguments": {}}}),
        json!({"jsonrpc": "2.0", "id": 30, "method": "prompts/get", "params": {"name": "debug_production_issue", "arguments": "SYNTHETIC_PRIVATE_ARGS"}}),
    ]);
    let output = run_stdio(
        serve_cmd(home.as_path(), Some(server.uri().as_str()), Some("account-token"), &["--allow-write"]),
        payload,
    )
    .await?;
    let _cleanup = std::fs::remove_dir_all(home.as_path());
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "prompts and schema session failed: {}",
        String::from_utf8_lossy(output.stderr.as_slice())
    );
    assert!(
        server.received_requests().is_empty(),
        "prompts, tools/list, and search must make zero upstream calls"
    );

    let res = parse_jsonrpc_lines(&output)?;
    assert_eq!(res.len(), 24);
    assert_eq!(
        res[0]["result"]["capabilities"],
        json!({"prompts": {"listChanged": false}, "tools": {}})
    );

    let prompts = res[1]["result"]["prompts"]
        .as_array()
        .ok_or("prompts array")?;
    let prompt_names: Vec<&str> = prompts
        .iter()
        .filter_map(|prompt| prompt["name"].as_str())
        .collect();
    assert_eq!(prompt_names, EXPECTED_PROMPTS);
    for prompt in prompts {
        assert!(prompt["title"].as_str().is_some_and(|text| !text.is_empty()));
        assert!(prompt["description"].as_str().is_some_and(|text| !text.is_empty()));
        assert!(prompt["arguments"].as_array().is_some_and(|args| !args.is_empty()));
    }

    let tools = res[6]["result"]["tools"]
        .as_array()
        .ok_or("tools array")?;
    assert_eq!(tools.len(), 40);
    let read_tools: std::collections::BTreeSet<&str> = tools
        .iter()
        .filter(|tool| tool["annotations"]["readOnlyHint"] == true)
        .filter_map(|tool| tool["name"].as_str())
        .collect();

    for (reply, expected_tool, expected_value) in [
        (&res[2], "issues_investigate", "iss_123"),
        (&res[3], "traces_investigate", "trc_456"),
        (&res[4], "releases_investigate", "1.2.3"),
        (&res[5], "analytics_funnel", "2026-12-01T00:00:00Z"),
    ] {
        assert_eq!(reply["result"]["messages"][0]["role"], "user");
        let text = reply["result"]["messages"][0]["content"]["text"]
            .as_str()
            .ok_or("prompt text")?;
        assert!(text.contains(expected_tool) && text.contains(expected_value) && text.is_ascii());
        for word in text
            .split(|ch: char| !(ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_'))
            .filter(|word| word.contains('_'))
        {
            if matches!(word, "iss_123" | "trc_456" | "trace_id") {
                continue;
            }
            assert!(
                read_tools.contains(word),
                "prompt referenced non-read-only or unknown tool {word}"
            );
        }
    }

    let expected_output_schema = json!({
        "type": "object",
        "properties": {
            "data": {"type": ["object", "null"]},
            "error": {},
            "provenance": {}
        },
        "required": ["data", "error", "provenance"]
    });
    for tool in tools {
        let name = tool["name"].as_str().ok_or("tool name")?;
        let summary = tool["description"].as_str().ok_or("tool description")?;
        assert!(
            !summary.to_ascii_lowercase().contains("drop-off")
                && !summary
                    .to_ascii_lowercase()
                    .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
                    .any(|word| word == "drop"),
            "{name} description regressed on drop heuristic: {summary}"
        );
        if name == "projects_test_event_send" {
            assert_eq!(tool["title"], "Verify Project Setup");
            assert!(
                !summary.to_ascii_lowercase().contains("send"),
                "verify project setup description must avoid send wording: {summary}"
            );
        }
        let schema = tool.get("outputSchema").ok_or("missing outputSchema")?;
        assert_eq!(schema, &expected_output_schema);
        let obj = schema.as_object().ok_or("outputSchema object")?;
        for forbidden in ["oneOf", "anyOf", "allOf", "not", "if", "enum", "const"] {
            assert!(!obj.contains_key(forbidden), "top-level combinator {forbidden}");
        }
        let props = tool["inputSchema"]["properties"]
            .as_object()
            .ok_or("inputSchema properties")?;
        for (param, spec) in props {
            assert!(
                spec["description"]
                    .as_str()
                    .is_some_and(|text| !text.trim().is_empty()),
                "{name}.{param} missing description"
            );
        }
    }
    let tool_by_name = |target: &str| -> Result<&Value, String> {
        tools
            .iter()
            .find(|tool| tool["name"] == target)
            .ok_or_else(|| format!("missing tool {target}"))
    };
    assert_eq!(
        tool_by_name("analytics_paths")?["inputSchema"]["properties"]["anchor"]["required"],
        json!(["kind", "event_name"])
    );
    assert_eq!(
        tool_by_name("analytics_paths")?["inputSchema"]["properties"]["direction"]["enum"],
        json!(["following", "preceding"])
    );
    assert_eq!(
        tool_by_name("analytics_paths")?["inputSchema"]["properties"]["property_filters"]["items"]["required"],
        json!(["key", "value"])
    );
    assert_eq!(
        tool_by_name("analytics_funnel")?["inputSchema"]["properties"]["steps"]["items"]["required"],
        json!(["kind", "event_name"])
    );
    assert_eq!(
        tool_by_name("analytics_segments_compare")?["inputSchema"]["properties"]["segments"]["items"]["required"],
        json!(["key", "label"])
    );
    assert_eq!(
        tool_by_name("analytics_segments_compare")?["inputSchema"]["properties"]["target"]["required"],
        json!(["kind", "event_name"])
    );
    assert_eq!(
        tool_by_name("analytics_lifecycle")?["inputSchema"]["properties"]["interval"]["enum"],
        json!(["hour", "day", "week", "thirty_day"])
    );
    assert_eq!(
        tool_by_name("analytics_retention")?["inputSchema"]["properties"]["cohort_mode"]["enum"],
        json!(["first_in_range"])
    );
    assert_eq!(
        tool_by_name("analytics_retention")?["inputSchema"]["properties"]["mode"]["enum"],
        json!(["return_on", "return_on_or_after"])
    );
    assert_eq!(
        tool_by_name("issues_investigate")?["inputSchema"]["properties"]["selection"]["enum"],
        json!(["recommended", "first", "latest"])
    );
    assert_eq!(
        tool_by_name("issues_archive")?["inputSchema"]["properties"]["archive"]["required"],
        json!(["until"])
    );
    assert_eq!(
        tool_by_name("issues_set_priority")?["inputSchema"]["properties"]["priority"]["enum"],
        json!(["high", "medium", "low"])
    );
    assert_eq!(
        tool_by_name("projects_create")?["inputSchema"]["properties"]["source"]["enum"],
        json!(["sdk", "api", "cli"])
    );
    assert_eq!(
        tool_by_name("projects_keys_create")?["inputSchema"]["properties"]["kind"]["enum"],
        json!(["sdk", "browser", "server", "cli", "artifact", "read"])
    );
    for (name, expected_required) in [
        ("metrics_investigate", json!(["name", "project_id", "since"])),
        (
            "analytics_segments_compare",
            json!(["project_id", "segments", "since", "target"]),
        ),
    ] {
        let tool = tool_by_name(name)?;
        assert_eq!(
            tool["inputSchema"]["required"], expected_required,
            "unexpected required fields for {name}"
        );
    }
    let list_tokens = serde_json::to_vec(&res[6])?.len().div_ceil(4);
    assert!(
        list_tokens < 9_500,
        "tools/list uses {list_tokens} estimated tokens (limit 9500)"
    );

    let sha = res[7]["result"]["structuredContent"]["provenance"]["definition_sha256"]
        .as_str()
        .ok_or("missing provenance.definition_sha256 on success")?;
    assert!(
        sha.len() == 64 && sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "invalid provenance sha256: {sha}"
    );
    assert_eq!(
        res[10]["result"]["structuredContent"]["provenance"]["definition_sha256"],
        sha,
        "error envelope must carry matching provenance"
    );

    assert!(res[7]["result"]["structuredContent"]["data"].get("output_schema").is_none());
    assert!(res[8]["result"]["structuredContent"]["data"].get("output_schema").is_none());
    assert_eq!(
        res[9]["result"]["structuredContent"]["data"]["output_schema"],
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object"
        })
    );
    assert_eq!(res[10]["result"]["isError"], true);
    assert_eq!(
        res[10]["result"]["structuredContent"]["error"]["code"],
        "invalid_input"
    );
    let bool_err = res[10]["result"]["structuredContent"]["error"]["message"]
        .as_str()
        .ok_or("search bool error message")?;
    assert!(
        bool_err.contains("operation") && bool_err.contains("output_schema"),
        "expected actionable search error naming operation and output_schema, got: {bool_err}"
    );
    assert_eq!(res[11]["result"]["isError"], false);
    assert_eq!(
        res[11]["result"]["structuredContent"]["data"]["id"],
        "issues.ownership.v2"
    );
    assert_eq!(
        res[11]["result"]["structuredContent"]["data"]["tool"],
        "issues_ownership"
    );
    assert_eq!(
        res[11]["result"]["structuredContent"]["data"]["output_schema"],
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object"
        })
    );
    assert_eq!(res[12]["result"]["isError"], true);
    assert_eq!(
        res[12]["result"]["structuredContent"]["error"]["code"],
        "invalid_input"
    );
    let mixed_err = res[12]["result"]["structuredContent"]["error"]["message"]
        .as_str()
        .ok_or("search mixed error message")?;
    assert!(
        mixed_err.contains("operation") && mixed_err.contains("output_schema"),
        "expected actionable search error naming operation and output_schema, got: {mixed_err}"
    );

    for invalid_reply in &res[13..] {
        assert_eq!(invalid_reply["error"]["code"], -32_602);
        assert!(invalid_reply.get("result").is_none());
        assert!(invalid_reply["error"].get("data").is_none());
        assert!(
            !invalid_reply.to_string().contains("SYNTHETIC_"),
            "prompt error leaked input: {invalid_reply}"
        );
    }
    Ok(())
});

fn serve_cmd(
    home: &Path,
    api_url: Option<&str>,
    token: Option<&str>,
    extra: &[&str],
) -> ProcessCommand {
    let mut cmd = ProcessCommand::new(env!("CARGO_BIN_EXE_logbrew"));
    let _cmd = cmd
        .env_clear()
        .env("HOME", home)
        .args(["mcp", "serve"])
        .args(extra);
    if let Some(url) = api_url {
        let _cmd = cmd.env("LOGBREW_API_URL", url);
    }
    if let Some(tok) = token {
        let _cmd = cmd.env("LOGBREW_TOKEN", tok);
    }
    cmd
}

fn join_lines(messages: &[Value]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for msg in messages {
        bytes.extend_from_slice(msg.to_string().as_bytes());
        bytes.push(b'\n');
    }
    bytes
}

fn parse_jsonrpc_lines(output: &Output) -> TestResult<Vec<Value>> {
    let text = String::from_utf8(output.stdout.clone())?;
    let mut parsed = Vec::new();
    for line in text.lines() {
        let value = serde_json::from_str::<Value>(line)?;
        assert_eq!(value["jsonrpc"], "2.0");
        parsed.push(value);
    }
    Ok(parsed)
}

async fn run_stdio(mut command: ProcessCommand, stdin_bytes: Vec<u8>) -> TestResult<Output> {
    Ok(
        tokio::task::spawn_blocking(move || -> std::io::Result<Output> {
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            if let Some(mut stdin) = child.stdin.take() {
                let _write = stdin.write_all(stdin_bytes.as_slice());
            }
            child.wait_with_output()
        })
        .await??,
    )
}
