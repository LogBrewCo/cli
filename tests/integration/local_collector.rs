//! Local no-account collector (`logbrew local`) grammar and loopback binary tests.

use crate::{TestResult, rendered_json_error};
use logbrew_cli::{Command, DEFAULT_LOCAL_PORT, HelpTopic, LocalOptions, help, parse_command};
use serde_json::{Value, json};
use std::io::{BufRead as _, BufReader, Read as _};
use std::path::Path;
use std::process::{Child, Command as ProcessCommand, Stdio};
use std::time::Duration;

#[test]
fn local_grammar_parses_flags_and_fails_closed() -> TestResult {
    let bare = parse_command(["logbrew", "local"])?;
    assert_eq!(
        bare,
        Command::Local {
            options: LocalOptions {
                port: DEFAULT_LOCAL_PORT,
                quiet: false
            },
            json: false
        },
        "bare local default"
    );
    assert!(
        bare.http_path().is_none() && bare.http_method().is_none() && !bare.wants_json(),
        "local has no REST route"
    );
    assert_eq!(
        parse_command(["logbrew", "local", "--port", "0", "--json", "--quiet"])?,
        Command::Local {
            options: LocalOptions {
                port: 0,
                quiet: true
            },
            json: true
        },
        "local flags"
    );
    assert_eq!(
        parse_command(["logbrew", "--json", "local", "--port=8787"])?,
        Command::Local {
            options: LocalOptions {
                port: 8787,
                quiet: false
            },
            json: true
        },
        "leading --json and --port="
    );
    for (args, json) in [
        (&["logbrew", "local", "--help"][..], false),
        (&["logbrew", "help", "local"][..], false),
        (&["logbrew", "local", "--help", "--json"][..], true),
    ] {
        assert_eq!(
            parse_command(args.iter().copied())?,
            Command::Help {
                topic: HelpTopic::Local,
                json
            },
            "local help {args:?}"
        );
    }
    let local_help = help::help_text(HelpTopic::Local);
    assert!(
        local_help.contains("export LOGBREW_SERVER_API_KEY=local-dev")
            && local_help.contains("http://127.0.0.1:4318/v1/events")
            && local_help.contains("export OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4318")
            && local_help.contains("export OTEL_EXPORTER_OTLP_PROTOCOL=http/json")
            && !local_help.contains("LOGBREW_KEY")
            && !local_help.contains("LOGBREW_ENDPOINT"),
        "local help env vars: {local_help}"
    );
    for invalid in [
        "logbrew local --port",
        "logbrew local --port abc",
        "logbrew local --port 70000",
        "logbrew local --port -1",
        "logbrew local --port 4318 --port 4319",
        "logbrew local --quiet --quiet",
        "logbrew local --json --json",
        "logbrew local --unknown hostile-secret",
        "logbrew local extra-hostile-arg",
    ] {
        let args = invalid.split_whitespace().collect::<Vec<_>>();
        let (body, text) = rendered_json_error(args.as_slice())?;
        assert_eq!(
            body["error"], "invalid_local_command",
            "expected error for {invalid}"
        );
        assert!(
            !text.contains("hostile"),
            "{invalid} echoed hostile argument"
        );
    }
    Ok(())
}

async_test!(local_collector_json_ingests_signals_enforces_bounds_and_exits_cleanly -> TestResult, {
    let home = super::isolated_home("logbrew-local", "json-mode")?;
    let mut child = spawn_local(home.as_path(), &["--port", "0", "--json"])?;
    let mut reader = BufReader::new(child.stdout.take().ok_or("missing child stdout")?);

    let ready = read_json_line(&mut reader)?;
    assert_eq!(ready["type"], "ready", "first NDJSON line must be ready");
    let address = ready["address"].as_str().ok_or("missing ready address")?.to_owned();
    assert!(address.starts_with("127.0.0.1:"), "must bind strictly to 127.0.0.1: {address}");
    let endpoint = ready["endpoint"].as_str().ok_or("missing ready endpoint")?.to_owned();
    assert_eq!(
        ready["events_endpoint"],
        format!("{endpoint}/v1/events"),
        "ready events_endpoint"
    );
    assert_eq!(
        ready["env"]["LOGBREW_SERVER_API_KEY"], "local-dev",
        "ready env server api key"
    );
    assert_eq!(
        ready["env"]["OTEL_EXPORTER_OTLP_ENDPOINT"], endpoint,
        "ready env otlp endpoint"
    );
    assert_eq!(
        ready["env"]["OTEL_EXPORTER_OTLP_PROTOCOL"], "http/json",
        "ready env otlp protocol"
    );
    assert!(
        ready["env"].get("LOGBREW_KEY").is_none()
            && ready["env"].get("LOGBREW_ENDPOINT").is_none(),
        "ready env must not emit stale LOGBREW_KEY or LOGBREW_ENDPOINT"
    );

    let client = loopback_client()?;
    let header_secret = concat!("lbw_ingest_", "header_secret_should_never_echo");

    send_signals(&client, endpoint.as_str(), header_secret).await?;
    assert_rejections(&client, endpoint.as_str()).await?;
    assert_emitted_signals(&mut reader, header_secret)?;

    let status = stop_child_cleanly(&mut child)?;
    let mut stderr = String::new();
    if let Some(mut err_pipe) = child.stderr.take() {
        let _read = err_pipe.read_to_string(&mut stderr);
    }
    let _cleanup = std::fs::remove_dir_all(home.as_path());
    assert!(status.success(), "local collector must exit cleanly on SIGTERM (stderr: {stderr})");
    assert!(stderr.is_empty(), "local collector must not write noise to stderr: {stderr}");
    Ok(())
});

async_test!(local_collector_human_banner_shows_env_vars_and_renders_signals -> TestResult, {
    let home = super::isolated_home("logbrew-local", "human-mode")?;
    let mut child = spawn_local(home.as_path(), &["--port", "0"])?;
    let mut reader = BufReader::new(child.stdout.take().ok_or("missing child stdout")?);

    let mut banner = String::new();
    for _ in 0..9 {
        let mut line = String::new();
        assert!(reader.read_line(&mut line)? > 0, "unexpected EOF reading startup banner");
        banner.push_str(line.as_str());
    }
    let endpoint = banner
        .lines()
        .find_map(|line| line.trim().strip_prefix("export OTEL_EXPORTER_OTLP_ENDPOINT="))
        .ok_or("startup banner missing export OTEL_EXPORTER_OTLP_ENDPOINT=")?
        .to_owned();
    assert!(endpoint.starts_with("http://127.0.0.1:"), "banner must bind to 127.0.0.1: {endpoint}");
    assert!(
        banner.contains(&format!("{endpoint}/v1/events"))
            && banner.contains("export LOGBREW_SERVER_API_KEY=local-dev")
            && banner.contains("export OTEL_EXPORTER_OTLP_PROTOCOL=http/json")
            && !banner.contains("LOGBREW_KEY")
            && !banner.contains("LOGBREW_ENDPOINT"),
        "banner missing expected env guidance or contains stale vars: {banner}"
    );

    let client = loopback_client()?;
    let resp = client
        .post(format!("{endpoint}/v1/logs"))
        .json(&json!({"level": "info", "service": "orders-api", "message": "order created", "trace_id": "1111222233334444"}))
        .send()
        .await?;
    assert_eq!(resp.status().as_u16(), 202, "human mode log ingest");

    let mut rendered = String::new();
    assert!(reader.read_line(&mut rendered)? > 0, "expected rendered human signal line");
    assert!(
        rendered.contains("LOG") && rendered.contains("[info]") && rendered.contains("orders-api")
            && rendered.contains("order created") && rendered.contains("trace_id=1111222233334444"),
        "human line missing expected fields: {rendered}"
    );
    let status = stop_child_cleanly(&mut child)?;
    let _cleanup = std::fs::remove_dir_all(home.as_path());
    assert!(status.success(), "human mode must exit cleanly on SIGTERM");
    Ok(())
});

async fn send_signals(client: &reqwest::Client, endpoint: &str, header_secret: &str) -> TestResult {
    let err = client
        .post(format!("{endpoint}/v1/errors"))
        .header("authorization", format!("Bearer {header_secret}"))
        .json(&json!({"service": "checkout-api", "level": "error", "title": "TypeError: payment failed with lbw_ingest_inline_secret_value", "trace_id": "4bf92f3577b34da6a3ce929d0e0e4736", "timestamp": "2026-12-10T18:00:00.000Z"}))
        .send()
        .await?;
    assert_eq!(err.status().as_u16(), 202, "POST /v1/errors status");
    assert_eq!(err.json::<Value>().await?["accepted"], 1, "error ack count");

    let batch = client
        .post(format!("{endpoint}/v1/events"))
        .header("x-logbrew-key", header_secret)
        .json(&json!({"sdk": {"name": "logbrew-rust", "language": "rust", "version": "0.1.0"}, "events": [{"type": "action", "id": "evt_act_1", "timestamp": "2026-12-10T18:00:03.000Z", "attributes": {"service_name": "checkout-web", "name": "checkout_submitted"}}]}))
        .send()
        .await?;
    assert_eq!(batch.status().as_u16(), 202, "POST /v1/events status");
    assert_eq!(
        batch.json::<Value>().await?["actions"],
        1,
        "batch ack actions"
    );

    let tel = client
        .post(format!("{endpoint}/v1/telemetry"))
        .json(&json!({"logs": [{"level": "info", "service": "api", "message": "health ok"}]}))
        .send()
        .await?;
    assert_eq!(tel.status().as_u16(), 202, "POST /v1/telemetry status");

    let otlp_log = client
        .post(format!("{endpoint}/v1/logs"))
        .json(&json!({"resourceLogs": [{"resource": {"attributes": [{"key": "service.name", "value": {"stringValue": "billing-worker"}}]}, "scopeLogs": [{"logRecords": [{"timeUnixNano": "1796925601000000000", "severityNumber": 13, "body": {"stringValue": "Retrying invoice webhook"}, "traceId": "abcdef0123456789abcdef0123456789"}]}]}]}))
        .send()
        .await?;
    assert_eq!(otlp_log.status().as_u16(), 200, "OTLP /v1/logs status");
    assert_eq!(
        otlp_log.json::<Value>().await?,
        json!({}),
        "OTLP /v1/logs ack"
    );

    let otlp_trace = client
        .post(format!("{endpoint}/v1/traces"))
        .json(&json!({"resourceSpans": [{"resource": {"attributes": [{"key": "service.name", "value": {"stringValue": "checkout-api"}}]}, "scopeSpans": [{"spans": [{"name": "POST /checkout", "traceId": "4bf92f3577b34da6a3ce929d0e0e4736", "startTimeUnixNano": "1796925602000000000", "endTimeUnixNano": "1796925602042000000", "status": {"code": 1}}]}]}]}))
        .send()
        .await?;
    assert_eq!(otlp_trace.status().as_u16(), 200, "OTLP /v1/traces status");
    Ok(())
}

async fn assert_rejections(client: &reqwest::Client, endpoint: &str) -> TestResult {
    let too_large = client
        .post(format!("{endpoint}/v1/events"))
        .body(vec![b'a'; (1024 * 1024) + 128])
        .send()
        .await?;
    assert_eq!(
        too_large.status().as_u16(),
        413,
        "oversized body must return 413"
    );
    let not_found = client
        .post(format!("{endpoint}/v1/does-not-exist"))
        .json(&json!({}))
        .send()
        .await?;
    assert_eq!(
        not_found.status().as_u16(),
        404,
        "unknown route must return 404"
    );
    let not_allowed = client.get(format!("{endpoint}/v1/events")).send().await?;
    assert_eq!(
        not_allowed.status().as_u16(),
        405,
        "GET on ingest route must return 405"
    );
    let bad_json = client
        .post(format!("{endpoint}/v1/logs"))
        .body("{broken hostile_secret_body")
        .send()
        .await?;
    assert_eq!(
        bad_json.status().as_u16(),
        400,
        "invalid JSON must return 400"
    );
    assert!(
        !bad_json.text().await?.contains("hostile_secret_body"),
        "400 must never reflect payload"
    );
    Ok(())
}

fn assert_emitted_signals(
    reader: &mut BufReader<std::process::ChildStdout>,
    header_secret: &str,
) -> TestResult {
    let err_sig = read_json_line(reader)?;
    assert_eq!(err_sig["signal"], "error", "first signal must be error");
    assert_eq!(err_sig["service"], "checkout-api", "error service");
    assert_eq!(
        err_sig["trace_id"], "4bf92f3577b34da6a3ce929d0e0e4736",
        "error trace_id"
    );
    let err_msg = err_sig["message"].as_str().ok_or("error message")?;
    assert!(
        err_msg.contains("[redacted]")
            && !err_msg.contains("inline_secret")
            && !err_msg.contains(header_secret),
        "secrets must be redacted and headers must never echo: {err_msg}"
    );
    let event_sig = read_json_line(reader)?;
    assert_eq!(event_sig["signal"], "event", "second signal must be event");
    assert_eq!(event_sig["service"], "checkout-web", "SDK action service");
    assert_eq!(
        event_sig["message"], "checkout_submitted",
        "SDK action name"
    );
    let tel_sig = read_json_line(reader)?;
    assert_eq!(tel_sig["signal"], "log", "third signal must be log");
    assert_eq!(tel_sig["route"], "/v1/telemetry", "telemetry route");
    let log_sig = read_json_line(reader)?;
    assert_eq!(log_sig["signal"], "log", "fourth signal must be log");
    assert_eq!(log_sig["level"], "warn", "OTLP severity 13 maps to warn");
    assert_eq!(
        log_sig["service"], "billing-worker",
        "OTLP resource service"
    );
    assert_eq!(
        log_sig["message"], "Retrying invoice webhook",
        "OTLP log body"
    );
    let trace_sig = read_json_line(reader)?;
    assert_eq!(trace_sig["signal"], "trace", "fifth signal must be trace");
    assert_eq!(trace_sig["level"], "ok", "OTLP span status 1 maps to ok");
    assert_eq!(
        trace_sig["message"], "POST /checkout (42ms)",
        "OTLP span name and duration"
    );
    Ok(())
}

/// Builds a client for the collector. It installs the crypto provider that reqwest needs, so
/// each test also passes when it runs alone.
fn loopback_client() -> reqwest::Result<reqwest::Client> {
    drop(rustls::crypto::aws_lc_rs::default_provider().install_default());
    reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
}

fn spawn_local(home: &Path, extra: &[&str]) -> std::io::Result<Child> {
    ProcessCommand::new(env!("CARGO_BIN_EXE_logbrew"))
        .env_clear()
        .env("HOME", home)
        .arg("local")
        .args(extra)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}

fn read_json_line(reader: &mut BufReader<std::process::ChildStdout>) -> TestResult<Value> {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err("unexpected EOF reading local collector NDJSON".into());
    }
    Ok(serde_json::from_str::<Value>(line.as_str())?)
}

fn stop_child_cleanly(child: &mut Child) -> std::io::Result<std::process::ExitStatus> {
    #[cfg(unix)]
    {
        let pid = child.id().to_string();
        let _status = ProcessCommand::new("kill")
            .args(["-TERM", pid.as_str()])
            .status();
        child.wait()
    }
    #[cfg(not(unix))]
    {
        child.kill()?;
        child.wait()
    }
}
