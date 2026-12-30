//! One-command setup: detection, sign-in reuse, project and key, install, init code,
//! agent config, and a verified test event against a mocked API.

#![cfg(unix)]

use crate::matchers::body_json;
use crate::{
    Mock, MockServer, Request, ResponseTemplate, TestResult, cli_command, run_cli_command,
};
use logbrew_cli::setup::{
    ASPNETCORE_VERSION, JAVA_SDK_VERSION, PHP_SDK_VERSION, RUBY_SDK_VERSION, SWIFT_SDK_VERSION,
    WizardExtras, WizardOptions,
};
use logbrew_cli::{CliEnvironment, RuntimeError};

const PROJECT_ID: &str = "123e4567-e89b-12d3-a456-426614174000";
const OTHER_PROJECT_ID: &str = "423e4567-e89b-12d3-a456-426614174000";
const INGEST_ID: &str = "223e4567-e89b-12d3-a456-426614174000";
const ACCOUNT: &str = "account-token";
const NEW_KEY: &str = "lbw_ingest_setup_fixture_value";
const EVENT_ID: &str = "523e4567-e89b-12d3-a456-426614174000";
const TRACE_ID: &str = "0af7651916cd43dd8448eb211c80319c";
const PACKAGE_MANAGERS: [&str; 12] = [
    "npm", "pnpm", "yarn", "bun", "python3", "uv", "poetry", "pipenv", "go", "composer", "bundle",
    "dotnet",
];

/// One framework fixture and what setup must do for it.
struct Case {
    label: &'static str,
    files: &'static [(&'static str, &'static str)],
    integration: &'static str,
    env_file: &'static str,
    /// Expected package-manager call; version names are replaced with the pinned releases.
    command: &'static str,
    install: &'static str,
    init: &'static str,
    edited: Option<(&'static str, &'static str)>,
}

const CASES: [Case; 19] = [
    Case {
        label: "node",
        files: &[
            ("package.json", r#"{"name":"tool","bin":"cli.js"}"#),
            (".gitignore", "node_modules\n"),
        ],
        integration: "node",
        env_file: ".env",
        command: "npm install @logbrew/sdk @logbrew/node",
        install: "done",
        init: "manual",
        edited: Some((".gitignore", "node_modules\n.env\n")),
    },
    Case {
        label: "sveltekit",
        files: &[
            (
                "package.json",
                r#"{"devDependencies":{"@sveltejs/kit":"2.0.0"}}"#,
            ),
            ("pnpm-lock.yaml", ""),
        ],
        integration: "sveltekit",
        env_file: ".env",
        command: "pnpm add @logbrew/sdk @logbrew/browser @logbrew/svelte",
        install: "done",
        init: "done",
        edited: Some(("src/hooks.server.js", "createLogBrewSvelteKitHooks(")),
    },
    Case {
        label: "express",
        files: &[
            (
                "package.json",
                r#"{"name":"api","main":"app.js","dependencies":{"express":"5.1.0"}}"#,
            ),
            (
                "app.js",
                "import express from \"express\";\n\nconst app = express();\napp.listen(3000);\n",
            ),
        ],
        integration: "express",
        env_file: ".env",
        command: "npm install @logbrew/sdk @logbrew/node @logbrew/express",
        install: "done",
        init: "done",
        edited: Some((
            "app.js",
            "import { logbrewErrorHandler, logbrewMiddleware } from \"@logbrew/express\";\nconst app = express();\nif (process.env.LOGBREW_SERVER_API_KEY) {\n  app.use(logbrewMiddleware());\n}\nif (process.env.LOGBREW_SERVER_API_KEY) {\n  app.use(logbrewErrorHandler());\n}\napp.listen(3000);\n",
        )),
    },
    Case {
        label: "react-express",
        files: &[
            (
                "package.json",
                r#"{"dependencies":{"react":"19.0.0","express":"5.0.0"}}"#,
            ),
            ("yarn.lock", ""),
            (
                "server.js",
                "const express = require(\"express\");\nconst app = express();\napp.listen(3000);\n",
            ),
        ],
        integration: "react_express",
        env_file: ".env",
        command: "yarn add @logbrew/sdk @logbrew/browser @logbrew/react @logbrew/node @logbrew/express",
        install: "done",
        init: "done",
        edited: Some((
            "server.js",
            "const { logbrewErrorHandler, logbrewMiddleware } = require(\"@logbrew/express\");\nconst app = express();\nif (process.env.LOGBREW_SERVER_API_KEY) {\n  app.use(logbrewMiddleware());\n}\nif (process.env.LOGBREW_SERVER_API_KEY) {\n  app.use(logbrewErrorHandler());\n}\napp.listen(3000);\n",
        )),
    },
    Case {
        label: "python",
        files: &[("pyproject.toml", "[project]\nname = \"worker\"\n")],
        integration: "python",
        env_file: ".env",
        command: "python3 -m pip install --upgrade logbrew-sdk",
        install: "done",
        init: "manual",
        edited: None,
    },
    Case {
        label: "django",
        files: &[
            ("pyproject.toml", "[project]\ndependencies = [\"django\"]\n"),
            ("uv.lock", ""),
            (
                "manage.py",
                "os.environ.setdefault(\"DJANGO_SETTINGS_MODULE\", \"site_app.settings\")\n",
            ),
            ("site_app/settings.py", "MIDDLEWARE = []\n"),
        ],
        integration: "django",
        env_file: ".env",
        command: "uv add logbrew-sdk logbrew-django",
        install: "done",
        init: "done",
        edited: Some((
            "site_app/settings.py",
            "MIDDLEWARE = [\"logbrew_django.LogBrewDjangoMiddleware\", *MIDDLEWARE]",
        )),
    },
    Case {
        label: "flask",
        files: &[
            ("pyproject.toml", "[project]\ndependencies = [\"flask\"]\n"),
            ("poetry.lock", ""),
            (
                "app.py",
                "from flask import Flask\n\napp = Flask(__name__)\n",
            ),
        ],
        integration: "flask",
        env_file: ".env",
        command: "poetry add logbrew-sdk logbrew-flask",
        install: "done",
        init: "done",
        edited: Some((
            "app.py",
            "import os\nfrom logbrew_flask import init_logbrew\napp = Flask(__name__)\nif os.environ.get(\"LOGBREW_SERVER_API_KEY\"):\n    init_logbrew(app)\n",
        )),
    },
    Case {
        label: "fastapi",
        files: &[
            ("Pipfile", "[packages]\nfastapi = \"*\"\n"),
            (
                "main.py",
                "from fastapi import FastAPI\n\napi = FastAPI()\n",
            ),
        ],
        integration: "fastapi",
        env_file: ".env",
        command: "pipenv install logbrew-sdk logbrew-fastapi",
        install: "done",
        init: "done",
        edited: Some((
            "main.py",
            "    init_logbrew(api, api_key=os.environ[\"LOGBREW_SERVER_API_KEY\"], service_name=",
        )),
    },
    Case {
        label: "go",
        files: &[("go.mod", "module example.com/api\n")],
        integration: "go",
        env_file: ".env",
        command: "go get github.com/LogBrewCo/sdk/go/logbrew@latest",
        install: "done",
        init: "manual",
        edited: None,
    },
    Case {
        label: "maven",
        files: &[(
            "pom.xml",
            "<project>\n  <build><plugins><plugin>\n    <dependencies>\n    </dependencies>\n  </plugin></plugins></build>\n  <dependencies>\n  </dependencies>\n</project>\n",
        )],
        integration: "java",
        env_file: ".env",
        command: "",
        install: "done",
        init: "manual",
        edited: Some((
            "pom.xml",
            "  <dependencies>\n    <dependency>\n      <groupId>co.logbrew</groupId>",
        )),
    },
    Case {
        label: "spring-gradle",
        files: &[(
            "build.gradle",
            "plugins { id 'org.springframework.boot' version '3.4.0' }\n\ndependencies {\n}\n",
        )],
        integration: "spring",
        env_file: ".env",
        command: "",
        install: "done",
        init: "manual",
        edited: Some((
            "build.gradle",
            "dependencies {\n    implementation 'co.logbrew:logbrew-sdk:",
        )),
    },
    Case {
        label: "php",
        files: &[("composer.json", "{}")],
        integration: "php",
        env_file: ".env",
        command: "composer require logbrew/sdk",
        install: "done",
        init: "manual",
        edited: None,
    },
    Case {
        label: "symfony",
        files: &[
            ("composer.json", "{}"),
            (
                "config/bundles.php",
                "<?php\n\nreturn [\n    Symfony\\Bundle\\FrameworkBundle\\FrameworkBundle::class => ['all' => true],\n];\n",
            ),
        ],
        integration: "symfony",
        env_file: ".env.local",
        command: "composer require logbrew/sdk",
        install: "done",
        init: "done",
        edited: Some((
            "config/bundles.php",
            "    LogBrew\\Symfony\\LogBrewBundle::class => ['all' => true],\n];\n",
        )),
    },
    Case {
        label: "ruby",
        files: &[("Gemfile", "source \"https://rubygems.org\"\n")],
        integration: "ruby",
        env_file: ".env",
        command: "bundle add logbrew-sdk --version ~> RUBY_SDK_VERSION",
        install: "done",
        init: "manual",
        edited: None,
    },
    Case {
        label: "rails",
        files: &[
            ("Gemfile", "source \"https://rubygems.org\"\n"),
            ("config/application.rb", ""),
        ],
        integration: "rails",
        env_file: ".env",
        command: "bundle add logbrew-sdk --version ~> RUBY_SDK_VERSION",
        install: "done",
        init: "not_needed",
        edited: None,
    },
    Case {
        label: "aspnetcore",
        files: &[
            (
                "Api.csproj",
                "<Project Sdk=\"Microsoft.NET.Sdk.Web\"></Project>\n",
            ),
            (
                "Program.cs",
                "var builder = WebApplication.CreateBuilder(args);\nvar app = builder.Build();\napp.UseRouting();\napp.Run();\n",
            ),
        ],
        integration: "aspnetcore",
        env_file: ".env",
        command: "dotnet add package LogBrew.AspNetCore --version ASPNETCORE_VERSION",
        install: "done",
        init: "done",
        edited: Some((
            "Program.cs",
            "using LogBrew;\nvar builder = WebApplication.CreateBuilder(args);\nbuilder.AddLogBrew();\nvar app = builder.Build();\napp.UseRouting();\napp.UseLogBrew();\napp.Run();\n",
        )),
    },
    Case {
        label: "swift",
        files: &[("Package.swift", "// swift-tools-version:5.9\n")],
        integration: "swiftpm",
        env_file: ".env",
        command: "",
        install: "manual",
        init: "manual",
        edited: None,
    },
    Case {
        label: "objc",
        files: &[
            ("project.yml", "name: App\n"),
            ("Sources/main.m", "int main(void) { return 0; }\n"),
        ],
        integration: "source",
        env_file: ".env",
        command: "",
        install: "manual",
        init: "manual",
        edited: None,
    },
    Case {
        label: "cmake",
        files: &[("CMakeLists.txt", "project(App LANGUAGES CXX)\n")],
        integration: "cmake",
        env_file: ".env",
        command: "",
        install: "manual",
        init: "manual",
        edited: None,
    },
];

async_test!(setup_yes_covers_every_planned_framework_and_reruns_without_changes -> TestResult, {
    futures_util::future::try_join_all(CASES.map(setup_then_rerun)).await.map(drop)
});

/// Sets up one framework, then reruns setup and expects no change. The cases run at the
/// same time, because each one starts the built binary twice.
async fn setup_then_rerun(case: Case) -> TestResult {
    let server = MockServer::start().await?;
    mount_api(
        &server,
        &[
            (OTHER_PROJECT_ID, "Another project"),
            (PROJECT_ID, "Created project"),
        ],
        NEW_KEY,
    );
    let dir = fixture(case.label, case.files)?;
    let bin = fake_package_managers(case.label)?;
    let env_text = assert_first_setup(&case, &server, &dir, &bin).await?;

    let second = run_setup(&server, &dir, &bin).await?;
    assert!(
        second.status.success(),
        "{}: {}",
        case.label,
        String::from_utf8_lossy(&second.stderr)
    );
    let body: serde_json::Value = serde_json::from_slice(&second.stdout)?;
    assert_eq!(
        body["files"],
        serde_json::json!([]),
        "{}: rerun must not change files",
        case.label
    );
    assert_eq!(step(&body, "project")["status"], "kept", "{}", case.label);
    assert_eq!(step(&body, "project")["key"], "kept", "{}", case.label);
    assert_eq!(
        std::fs::read_to_string(dir.join(case.env_file))?,
        env_text,
        "{}",
        case.label
    );
    let creations = server
        .received_requests()
        .iter()
        .filter(|request| {
            request.method == "POST"
                && request.url.path().starts_with("/api/projects")
                && !request.url.path().ends_with("/test-event")
        })
        .count();
    assert_eq!(
        creations, 1,
        "{}: rerun must not create another project or key",
        case.label
    );
    Ok(())
}

/// Runs setup once and checks each step, the env file, the package manager call, and the test
/// event. Returns the env file text.
async fn assert_first_setup(
    case: &Case,
    server: &MockServer,
    dir: &std::path::Path,
    bin: &std::path::Path,
) -> TestResult<String> {
    let first = run_setup(server, dir, bin).await?;
    assert!(
        first.status.success(),
        "{}: {}",
        case.label,
        String::from_utf8_lossy(&first.stderr)
    );
    let text = String::from_utf8(first.stdout)?;
    assert!(
        !text.contains(NEW_KEY),
        "{}: the key must never be printed",
        case.label
    );
    let body: serde_json::Value = serde_json::from_str(&text)?;
    assert_eq!(body["ok"], true, "{}", case.label);
    assert_eq!(
        body["framework"]["integration"], case.integration,
        "{}",
        case.label
    );
    assert_eq!(
        step(&body, "project")["status"],
        "created",
        "{}",
        case.label
    );
    assert_eq!(
        step(&body, "project")["env_file"],
        case.env_file,
        "{}",
        case.label
    );
    assert_eq!(
        step(&body, "install")["status"],
        case.install,
        "{}",
        case.label
    );
    assert_eq!(step(&body, "init")["status"], case.init, "{}", case.label);
    assert_eq!(step(&body, "mcp")["status"], "no_clients", "{}", case.label);
    assert_eq!(step(&body, "verify")["status"], "arrived", "{}", case.label);
    let env_text = std::fs::read_to_string(dir.join(case.env_file))?;
    assert!(
        env_text.contains(&format!("LOGBREW_SERVER_API_KEY={NEW_KEY}\n")),
        "{}",
        case.label
    );
    assert!(
        env_text.contains(&format!("LOGBREW_PROJECT_ID={PROJECT_ID}\n")),
        "{}",
        case.label
    );
    assert_eq!(
        std::fs::metadata(dir.join(case.env_file))?
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    let log = std::fs::read_to_string(bin.join("calls.log")).unwrap_or_default();
    let command = case
        .command
        .replace("RUBY_SDK_VERSION", RUBY_SDK_VERSION)
        .replace("ASPNETCORE_VERSION", ASPNETCORE_VERSION);
    assert_eq!(log.trim(), command, "{}", case.label);
    if let Some((path, expected)) = case.edited {
        let edited = std::fs::read_to_string(dir.join(path))?;
        assert!(
            edited.contains(expected),
            "{}: {path} was\n{edited}",
            case.label
        );
    }
    if case.init == "manual" {
        let instructions = step(&body, "init")["instructions"]
            .as_str()
            .ok_or("manual init must include instructions")?;
        assert!(!instructions.is_empty());
        let expected_manual: Option<(&str, &str, &str)> = match case.integration {
            "java" | "spring" => Some((
                "\"logbrew-java\"",
                JAVA_SDK_VERSION,
                "TelemetryResource.builder().service(",
            )),
            "php" | "symfony" => Some((
                "'logbrew-php'",
                PHP_SDK_VERSION,
                "TelemetryResource::create()->withService(",
            )),
            "ruby" => Some((
                "sdk_name: \"logbrew-ruby\"",
                RUBY_SDK_VERSION,
                "TelemetryResource.create.with_service(name: ",
            )),
            "swiftpm" => Some((
                "sdkName: \"logbrew-swift\"",
                SWIFT_SDK_VERSION,
                "TelemetryResource(service: TelemetryNamedVersion(name: ",
            )),
            _ => None,
        };
        if let Some((sdk_name, sdk_version, service_ctx)) = expected_manual {
            let service = directory_name(dir)?;
            assert!(
                instructions.contains(sdk_name)
                    && instructions.contains(sdk_version)
                    && instructions.contains(&format!("{service_ctx}{service:?}"))
                    && !instructions.contains("\"1.0.0\"")
                    && !instructions.contains("'1.0.0'"),
                "{}: unexpected manual init instructions:\n{instructions}",
                case.label
            );
        }
        if case.integration == "source" {
            assert!(
                instructions.contains(
                    "LBWClient *client = [[LBWClient alloc] initWithConfig:config error:&error];"
                ),
                "objc manual init must construct LBWClient:\n{instructions}"
            );
        }
        if case.integration == "cmake" {
            assert!(
                instructions.contains("#include <cstdlib>")
                    && instructions.contains("key ? key : \"\""),
                "cpp manual init must include <cstdlib> and guard getenv:\n{instructions}"
            );
        }
    }
    assert_eq!(
        sent_event(server)?,
        serde_json::json!({"ingest_key": NEW_KEY}),
        "{}",
        case.label
    );
    assert_eq!(
        step(&body, "verify")["event_id"],
        EVENT_ID,
        "{}",
        case.label
    );
    Ok(env_text)
}

async_test!(setup_yes_reuses_the_project_named_after_the_directory_with_a_server_key -> TestResult, {
    let dir = fixture("by-name", &[("build.gradle", "dependencies {\n}\n")])?;
    let name = directory_name(&dir)?;
    let server = MockServer::start().await?;
    mount_api(&server, &[(PROJECT_ID, name.as_str())], NEW_KEY);
    let mut output = Vec::new();
    let options = WizardOptions {
        yes: true,
        json: true,
        ..WizardOptions::default()
    };
    let mut input = std::io::empty();
    logbrew_cli::setup::run_wizard(
        &environment(&server, &dir),
        &options,
        &mut input,
        &mut output,
    )
    .await?;
    let body: serde_json::Value = serde_json::from_slice(&output)?;
    assert_eq!(step(&body, "project")["status"], "kept");
    assert_eq!(step(&body, "project")["key"], "created");
    assert_eq!(step(&body, "verify")["status"], "arrived");
    let key_request = server
        .received_requests()
        .into_iter()
        .find(|request| request.url.path() == format!("/api/projects/{PROJECT_ID}/ingest-keys"))
        .ok_or("setup must create a key for the existing project")?;
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&key_request.body)?,
        serde_json::json!({"label": "logbrew setup", "kind": "server", "expires_at": null})
    );
    assert!(key_request.headers.get("idempotency-key").is_some());
    Ok(())
});

async_test!(setup_installs_into_a_new_virtualenv_when_python3_is_externally_managed -> TestResult, {
    let server = MockServer::start().await?;
    mount_api(&server, &[(PROJECT_ID, "Created project")], NEW_KEY);
    let dir = fixture("pep668", &[("pyproject.toml", "[project]\nname = \"worker\"\n")])?;
    let bin = fake_package_managers("pep668")?;
    let prefix = crate::isolated_home("logbrew-setup-wizard-python", "pep668")?;
    std::fs::create_dir_all(prefix.join("bin"))?;
    std::fs::create_dir_all(prefix.join("lib/python3.12"))?;
    std::fs::write(prefix.join("lib/python3.12/EXTERNALLY-MANAGED"), "[externally-managed]\n")?;
    let interpreter = prefix.join("bin/python3.12");
    std::fs::write(
        interpreter.as_path(),
        "#!/bin/sh\nprintf '%s %s\\n' \"${0##*/}\" \"$*\" >> \"$FAKE_LOG\"\n\
         if [ \"$1 $2\" = \"-m venv\" ]; then /bin/mkdir -p \"$3/bin\" && /bin/cp \"$0\" \"$3/bin/python\"; fi\n",
    )?;
    std::fs::set_permissions(interpreter.as_path(), std::fs::Permissions::from_mode(0o755))?;
    std::fs::remove_file(bin.join("python3"))?;
    std::os::unix::fs::symlink(interpreter.as_path(), bin.join("python3"))?;

    let output = run_setup(&server, &dir, &bin).await?;
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let body: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(step(&body, "install")["status"], "done");
    assert_eq!(
        std::fs::read_to_string(bin.join("calls.log"))?,
        "python3 -m venv .venv\npython -m pip install --upgrade logbrew-sdk\n"
    );
    Ok(())
});

async_test!(python_init_instructions_create_a_client_that_delivers -> TestResult, {
    let server = MockServer::start().await?;
    mount_api(&server, &[(PROJECT_ID, "Created project")], NEW_KEY);
    let dir = fixture("python-init", &[("pyproject.toml", "[project]\nname = \"worker\"\n")])?;
    let bin = fake_package_managers("python-init")?;

    let output = run_setup(&server, &dir, &bin).await?;
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let body: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let instructions = step(&body, "init")["instructions"]
        .as_str()
        .ok_or("python setup must print init code")?;
    assert!(
        instructions.contains("from logbrew_sdk import HttpTransport, LogBrewClient")
            && instructions.contains("transport=HttpTransport()"),
        "a client without a transport cannot send events:\n{instructions}"
    );
    Ok(())
});

async_test!(interactive_setup_shows_diffs_then_applies_after_confirmation -> TestResult, {
    let dir = fixture("interactive", &[("build.gradle", "dependencies {\n}\n")])?;
    let server = MockServer::start().await?;
    mount_api(&server, &[(OTHER_PROJECT_ID, "Another project")], NEW_KEY);
    let mut output = Vec::new();
    logbrew_cli::setup::run_wizard(
        &environment(&server, &dir),
        &WizardOptions::default(),
        &mut &b"n\n\n"[..],
        &mut output,
    )
    .await?;
    let text = String::from_utf8(output)?;
    assert!(!text.contains(NEW_KEY), "the key must never be printed");
    for expected in [
        "  1. Another project",
        "Project [Enter for n]: ",
        "--- /dev/null\n+++ b/.env\n+LOGBREW_SERVER_API_KEY=<new ingest key>\n",
        "+LOGBREW_PROJECT_ID=<new project id>\n",
        "--- a/build.gradle\n+++ b/build.gradle\n dependencies {\n+    implementation 'co.logbrew:logbrew-sdk:",
        "Apply these changes? [Y/n] ",
        "Wrote .env",
        "Test event: arrived in LogBrew in 41 ms",
        "Read it back: logbrew read logs --project 123e4567-e89b-12d3-a456-426614174000 --trace 0af7651916cd43dd8448eb211c80319c",
        "Next: load the env file into your app's environment, then start it",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in\n{text}");
    }
    let gradle = std::fs::read_to_string(dir.join("build.gradle"))?;
    assert_eq!(
        gradle,
        format!(
            "dependencies {{\n    implementation 'co.logbrew:logbrew-sdk:{JAVA_SDK_VERSION}'\n}}\n"
        )
    );
    Ok(())
});

async_test!(declined_setup_changes_nothing_and_creates_nothing -> TestResult, {
    let dir = fixture("declined", &[("build.gradle", "dependencies {\n}\n")])?;
    let server = MockServer::start().await?;
    mount_api(&server, &[], NEW_KEY);
    let mut output = Vec::new();
    logbrew_cli::setup::run_wizard(
        &environment(&server, &dir),
        &WizardOptions::default(),
        &mut &b"n\nn\n"[..],
        &mut output,
    )
    .await?;
    assert!(String::from_utf8(output)?.ends_with("Apply these changes? [Y/n] No changes made.\n"));
    assert!(!dir.join(".env").exists());
    assert_eq!(
        std::fs::read_to_string(dir.join("build.gradle"))?,
        "dependencies {\n}\n"
    );
    assert!(
        server
            .received_requests()
            .iter()
            .all(|request| request.method == "GET")
    );

    let ended = logbrew_cli::setup::run_wizard(
        &environment(&server, &dir),
        &WizardOptions::default(),
        &mut std::io::empty(),
        &mut Vec::new(),
    )
    .await;
    assert!(matches!(
        ended,
        Err(RuntimeError::Unavailable {
            message: "setup canceled; no changes made",
            ..
        })
    ));
    assert!(!dir.join(".env").exists());
    Ok(())
});

async_test!(mcp_config_is_added_only_after_consent_and_keeps_other_servers -> TestResult, {
    let existing =
        "{\n  \"mcpServers\": {\n    \"other\": { \"command\": \"other-server\" }\n  }\n}\n";
    let dir = fixture(
        "mcp",
        &[
            ("build.gradle", "dependencies {\n}\n"),
            (".mcp.json", existing),
            (".vscode/settings.json", "{}"),
        ],
    )?;
    let server = MockServer::start().await?;
    mount_api(&server, &[], NEW_KEY);
    let mut output = Vec::new();
    logbrew_cli::setup::run_wizard(
        &environment(&server, &dir),
        &WizardOptions::default(),
        &mut &b"n\ny\ny\n"[..],
        &mut output,
    )
    .await?;
    let text = String::from_utf8(output)?;
    assert!(
        text.contains(
            "Add the LogBrew MCP server to Claude Code & VS Code for this project? [y/N] "
        )
    );
    let claude: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join(".mcp.json"))?)?;
    assert_eq!(claude["mcpServers"]["other"]["command"], "other-server");
    assert_eq!(
        claude["mcpServers"]["logbrew"]["url"],
        "https://logbrew.co/mcp"
    );
    let vscode: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join(".vscode/mcp.json"))?)?;
    assert_eq!(vscode["servers"]["logbrew"]["type"], "http");
    assert!(!dir.join(".cursor").exists());

    let rerun = fixture(
        "mcp-skip",
        &[
            ("build.gradle", "dependencies {\n}\n"),
            (".cursor/rules", ""),
        ],
    )?;
    let options = WizardOptions {
        yes: true,
        json: true,
        ..WizardOptions::default()
    };
    let mut output = Vec::new();
    logbrew_cli::setup::run_wizard(
        &environment(&server, &rerun),
        &options,
        &mut std::io::empty(),
        &mut output,
    )
    .await?;
    let body: serde_json::Value = serde_json::from_slice(&output)?;
    assert_eq!(step(&body, "mcp")["status"], "skipped");
    assert!(
        !rerun.join(".cursor/mcp.json").exists(),
        "--yes without --mcp must not touch agent config"
    );
    Ok(())
});

async_test!(an_existing_key_and_other_env_values_are_kept_and_never_printed -> TestResult, {
    let existing = "lbw_ingest_existing_private_value";
    let env_text = format!(
        "APP_SETTING=private-value\nLOGBREW_SERVER_API_KEY={existing}\nLOGBREW_PROJECT_ID={PROJECT_ID}\n"
    );
    let dir = fixture(
        "existing-key",
        &[
            ("build.gradle", "dependencies {\n}\n"),
            (".env", env_text.as_str()),
        ],
    )?;
    let server = MockServer::start().await?;
    mount_api(&server, &[(PROJECT_ID, "Kept project")], existing);
    let mut output = Vec::new();
    logbrew_cli::setup::run_wizard(
        &environment(&server, &dir),
        &WizardOptions::default(),
        &mut &b"y\n"[..],
        &mut output,
    )
    .await?;
    let text = String::from_utf8(output)?;
    assert!(
        !text.contains("private-value") && !text.contains(existing),
        "{text}"
    );
    assert!(text.contains("+LOGBREW_SERVICE_NAME="), "{text}");
    let written = std::fs::read_to_string(dir.join(".env"))?;
    assert!(
        written.starts_with(&env_text),
        "existing values must stay unchanged"
    );
    assert!(
        server
            .received_requests()
            .iter()
            .all(|request| request.method != "POST" || request.url.path().ends_with("/test-event")),
        "an existing key must not create a project or key"
    );
    Ok(())
});

const APP_JS: &str =
    "import express from \"express\";\n\nconst app = express();\napp.listen(3000);\n";

async_test!(setup_without_sign_in_uses_the_env_file_key_and_sdk_ingest -> TestResult, {
    let existing = "lbw_ingest_dashboard_private_value";
    let env_text = format!("LOGBREW_SERVER_API_KEY={existing}\nLOGBREW_PROJECT_ID={PROJECT_ID}\n");
    let dir = fixture(
        "env-key-only",
        &[
            (
                "package.json",
                r#"{"name":"api","main":"app.js","dependencies":{"express":"5.1.0"}}"#,
            ),
            ("app.js", APP_JS),
            (".env", env_text.as_str()),
        ],
    )?;
    let bin = fake_package_managers("env-key-only")?;
    let refused = serde_json::json!({"error": "ingest key refused", "key": existing});
    for (label, response, ok) in [
        ("accepted", ResponseTemplate::new(200).set_body_json(&ingest_accepted(1, 0)), true),
        ("no log stored", ResponseTemplate::new(200).set_body_json(&ingest_accepted(0, 0)), false),
        ("replayed", ResponseTemplate::new(200).set_body_json(&ingest_accepted(0, 1)), false),
        ("refused key", ResponseTemplate::new(401).set_body_json(&refused), false),
    ] {
        let server = MockServer::start().await?;
        Mock::auth("POST", "/api/telemetry/ingest", existing)
            .respond_with(response)
            .mount(&server);
        std::fs::write(dir.join(".env"), env_text.as_str())?;
        std::fs::write(dir.join("app.js"), APP_JS)?;
        let output = run_setup_signed_out(&server.uri(), &server, &dir, &bin, true).await?;
        assert_eq!(output.status.success(), ok, "{label}");
        let text = String::from_utf8(output.stdout)?;
        let errors = String::from_utf8(output.stderr)?;
        assert!(
            !text.contains(existing) && !errors.contains(existing),
            "the key must never be printed"
        );
        let body: serde_json::Value = serde_json::from_str(&text)?;
        assert_eq!(body["ok"], ok, "{label}");
        assert_eq!(step(&body, "sign_in")["status"], "not_needed");
        assert_eq!(step(&body, "project")["status"], "kept");
        assert_eq!(step(&body, "project")["key"], "kept");
        assert_eq!(step(&body, "project")["project"]["id"], PROJECT_ID);
        assert_eq!(step(&body, "install")["status"], "done");
        assert_eq!(step(&body, "init")["status"], "done");
        let verify = step(&body, "verify");
        if ok {
            assert_eq!(verify["status"], "accepted");
            assert_eq!(verify["credential"], "ingest_key");
            assert!(
                verify["trace_id"]
                    .as_str()
                    .is_some_and(|trace| trace.len() == 32)
            );
            let sent: serde_json::Value =
                serde_json::from_slice(&server.received_requests()[0].body)?;
            assert_eq!(sent["trace_id"], verify["trace_id"]);
        } else {
            assert_eq!(
                verify,
                &serde_json::json!({"step": "verify", "status": "not_arrived"}),
                "{label}"
            );
            assert_eq!(
                body["next"], "check the key in the env file, then rerun logbrew setup",
                "{label}"
            );
        }
        let requests = server.received_requests();
        assert_eq!(
            requests.len(),
            1,
            "setup must send only the test event and never call account routes"
        );
        let sent: serde_json::Value = serde_json::from_slice(&requests[0].body)?;
        assert_eq!(sent["project_id"], PROJECT_ID);
        assert_eq!(sent["environment"], "test");
        assert_eq!(sent["items"][0]["type"], "log");
        assert_eq!(sent["items"][0]["data"]["message"], "LogBrew test event");
        let written = std::fs::read_to_string(dir.join(".env"))?;
        assert!(written.starts_with(&env_text), "existing values must stay unchanged");
    }
    Ok(())
});

async_test!(setup_without_sign_in_prints_the_read_back_command_for_after_sign_in -> TestResult, {
    let existing = "lbw_ingest_dashboard_private_value";
    let env_text = format!("LOGBREW_SERVER_API_KEY={existing}\nLOGBREW_PROJECT_ID={PROJECT_ID}\n");
    let dir = fixture(
        "env-key-human",
        &[
            (
                "package.json",
                r#"{"name":"api","main":"app.js","dependencies":{"express":"5.1.0"}}"#,
            ),
            ("app.js", APP_JS),
            (".env", env_text.as_str()),
        ],
    )?;
    let bin = fake_package_managers("env-key-human")?;
    let server = MockServer::start().await?;
    Mock::auth("POST", "/api/telemetry/ingest", existing)
        .respond_with(ResponseTemplate::new(200).set_body_json(&ingest_accepted(1, 0)))
        .mount(&server);
    let output = run_setup_signed_out(&server.uri(), &server, &dir, &bin, false).await?;
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout)?;
    assert!(!text.contains(existing), "the key must never be printed");
    assert!(text.contains("Sign-in: not needed; using the key in .env"), "{text}");
    let sent: serde_json::Value = serde_json::from_slice(&server.received_requests()[0].body)?;
    let trace = sent["trace_id"].as_str().unwrap_or_default();
    assert!(
        text.contains(&format!(
            "Read it back after logbrew login: logbrew read logs --project {PROJECT_ID} --trace {trace}\n"
        )),
        "{text}"
    );
    Ok(())
});

async_test!(setup_without_sign_in_stops_on_a_bad_api_url -> TestResult, {
    let existing = "lbw_ingest_dashboard_private_value";
    let env_text = format!("LOGBREW_SERVER_API_KEY={existing}\nLOGBREW_PROJECT_ID={PROJECT_ID}\n");
    let server = MockServer::start().await?;
    for (label, api_url, message, changes) in [
        ("not a url", "not a url", "the configured API URL is invalid", false),
        ("ftp", "ftp://127.0.0.1", "the configured API URL is invalid", false),
        ("path", "https://api.example.test/v1", "the configured API URL is invalid", false),
        ("unreachable", "http://127.0.0.1:9", "the test event could not be sent", true),
    ] {
        let dir = fixture(
            "env-key-bad-url",
            &[
                (
                    "package.json",
                    r#"{"name":"api","main":"app.js","dependencies":{"express":"5.1.0"}}"#,
                ),
                ("app.js", APP_JS),
                (".env", env_text.as_str()),
            ],
        )?;
        let bin = fake_package_managers("env-key-bad-url")?;
        let output = run_setup_signed_out(api_url, &server, &dir, &bin, true).await?;
        assert!(!output.status.success(), "{label}");
        assert!(output.stdout.is_empty(), "{label}");
        let errors = String::from_utf8(output.stderr)?;
        assert!(!errors.contains(existing), "the key must never be printed");
        let error: serde_json::Value = serde_json::from_str(&errors)?;
        assert_eq!(error["error"], "unavailable", "{label}");
        assert_eq!(error["message"], message, "{label}");
        assert_eq!(bin.join("calls.log").exists(), changes, "{label}: package manager calls");
        assert_eq!(
            std::fs::read_to_string(dir.join("app.js"))? != APP_JS,
            changes,
            "{label}: init code"
        );
    }
    assert!(server.received_requests().is_empty(), "no request may reach the test API");
    Ok(())
});

async_test!(setup_never_writes_through_a_symlinked_env_file -> TestResult, {
    let dir = fixture(
        "symlink",
        &[("build.gradle", "dependencies {\n}\n"), ("outside.txt", "")],
    )?;
    std::os::unix::fs::symlink(dir.join("outside.txt"), dir.join(".env"))?;
    let server = MockServer::start().await?;
    mount_api(&server, &[], NEW_KEY);
    let options = WizardOptions {
        yes: true,
        ..WizardOptions::default()
    };
    let result = logbrew_cli::setup::run_wizard(
        &environment(&server, &dir),
        &options,
        &mut std::io::empty(),
        &mut Vec::new(),
    )
    .await;
    assert!(matches!(
        result,
        Err(RuntimeError::Unavailable {
            message: "setup does not write through symlinks or unreadable files",
            ..
        })
    ));
    assert_eq!(std::fs::read_to_string(dir.join("outside.txt"))?, "");
    assert!(server.received_requests().is_empty());

    let linked = fixture(
        "symlink-dir",
        &[("build.gradle", "dependencies {\n}\n"), (".git/HEAD", ""), ("elsewhere/.keep", "")],
    )?;
    std::os::unix::fs::symlink(linked.join("elsewhere"), linked.join(".cursor"))?;
    std::os::unix::fs::symlink(linked.join("elsewhere/ignore"), linked.join(".gitignore"))?;
    let options = WizardOptions {
        yes: true,
        extras: WizardExtras {
            mcp: true,
            ..WizardExtras::default()
        },
        ..WizardOptions::default()
    };
    let result = logbrew_cli::setup::run_wizard(
        &environment(&server, &linked),
        &options,
        &mut std::io::empty(),
        &mut Vec::new(),
    )
    .await;
    assert!(result.is_err(), "a symlinked target must stop setup");
    assert!(!linked.join(".env").exists(), "nothing may be written");
    assert!(!linked.join("elsewhere/mcp.json").exists());
    assert!(
        server.received_requests().iter().all(|request| request.method == "GET"),
        "setup must stop before it creates a project or key"
    );
    Ok(())
});

async_test!(failed_project_creation_writes_no_files -> TestResult, {
    let dir = fixture("create-fails", &[("build.gradle", "dependencies {\n}\n")])?;
    let server = MockServer::start().await?;
    Mock::auth("GET", "/api/projects", ACCOUNT)
        .respond_with(ResponseTemplate::new(200).set_body_json(&serde_json::json!([])))
        .mount(&server);
    Mock::auth("POST", "/api/projects", ACCOUNT)
        .respond_with(ResponseTemplate::new(500).set_body_json(
            &serde_json::json!({"error": "hostile detail", "code": "internal_error"}),
        ))
        .mount(&server);
    let options = WizardOptions {
        yes: true,
        json: true,
        ..WizardOptions::default()
    };
    let mut output = Vec::new();
    let result = logbrew_cli::setup::run_wizard(
        &environment(&server, &dir),
        &options,
        &mut std::io::empty(),
        &mut output,
    )
    .await;
    assert!(result.is_err());
    assert_eq!(output, Vec::<u8>::new());
    assert!(!dir.join(".env").exists());
    assert_eq!(
        std::fs::read_to_string(dir.join("build.gradle"))?,
        "dependencies {\n}\n"
    );
    Ok(())
});

async_test!(a_rejected_test_event_fails_setup_with_a_json_report -> TestResult, {
    let dir = fixture("rejected", &[("build.gradle", "dependencies {\n}\n")])?;
    let server = MockServer::start().await?;
    mount_api(&server, &[], "lbw_ingest_some_other_key");
    let options = WizardOptions {
        yes: true,
        json: true,
        ..WizardOptions::default()
    };
    let mut output = Vec::new();
    let result = logbrew_cli::setup::run_wizard(
        &environment(&server, &dir),
        &options,
        &mut std::io::empty(),
        &mut output,
    )
    .await;
    assert!(matches!(
        result,
        Err(RuntimeError::Unavailable {
            message: "setup did not finish",
            ..
        })
    ));
    let body: serde_json::Value = serde_json::from_slice(&output)?;
    assert_eq!(body["ok"], false);
    assert_eq!(step(&body, "verify")["status"], "not_arrived");
    assert_eq!(
        body["next"],
        "check the key in the env file, then rerun logbrew setup"
    );
    Ok(())
});

async_test!(setup_loads_sample_data_before_the_test_event -> TestResult, {
    let dir = fixture("sample-data", &[("build.gradle", "dependencies {\n}\n")])?;
    let server = MockServer::start().await?;
    Mock::auth("POST", format!("/api/projects/{PROJECT_ID}/sample-data"), ACCOUNT)
        .respond_with(ResponseTemplate::new(200).set_body_json(&serde_json::json!({
            "project_id": PROJECT_ID,
            "loaded": true,
            "issue_events": 1,
            "logs": 3,
            "trace_spans": 3,
            "actions": 2
        })))
        .mount(&server);
    mount_api(&server, &[], NEW_KEY);
    let options = WizardOptions {
        yes: true,
        json: true,
        extras: WizardExtras {
            sample_data: true,
            ..WizardExtras::default()
        },
        ..WizardOptions::default()
    };
    let mut output = Vec::new();
    logbrew_cli::setup::run_wizard(
        &environment(&server, &dir),
        &options,
        &mut std::io::empty(),
        &mut output,
    )
    .await?;
    let body: serde_json::Value = serde_json::from_slice(&output)?;
    assert_eq!(body["ok"], true);
    assert_eq!(
        step(&body, "sample_data"),
        &serde_json::json!({
            "step": "sample_data",
            "status": "loaded",
            "counts": {"issue_events": 1, "logs": 3, "trace_spans": 3, "actions": 2}
        })
    );
    let paths = server
        .received_requests()
        .iter()
        .map(|request| request.url.path().to_owned())
        .filter(|path| path.ends_with("/sample-data") || path.ends_with("/test-event"))
        .collect::<Vec<_>>();
    assert_eq!(
        paths,
        [
            format!("/api/projects/{PROJECT_ID}/sample-data"),
            format!("/api/projects/{PROJECT_ID}/test-event")
        ],
        "sample data must load while the project has no events"
    );

    for (status, response, expected) in [
        (
            422,
            serde_json::json!({"error": "project already has events", "code": "validation_failed"}),
            "skipped",
        ),
        (
            200,
            serde_json::json!({"project_id": OTHER_PROJECT_ID, "loaded": true, "issue_events": 1,
                "logs": 3, "trace_spans": 3, "actions": 2}),
            "failed",
        ),
        (500, serde_json::json!({"error": "hostile detail"}), "failed"),
    ] {
        server.reset();
        Mock::auth("POST", format!("/api/projects/{PROJECT_ID}/sample-data"), ACCOUNT)
            .respond_with(ResponseTemplate::new(status).set_body_json(&response))
            .mount(&server);
        mount_api(&server, &[(PROJECT_ID, "Kept project")], NEW_KEY);
        let options = WizardOptions {
            project_id: Some(PROJECT_ID.to_owned()),
            ..options.clone()
        };
        let mut output = Vec::new();
        logbrew_cli::setup::run_wizard(
            &environment(&server, &dir),
            &options,
            &mut std::io::empty(),
            &mut output,
        )
        .await?;
        let text = String::from_utf8(output)?;
        assert!(!text.contains("hostile detail"), "{text}");
        let body: serde_json::Value = serde_json::from_str(&text)?;
        assert_eq!(step(&body, "sample_data")["status"], expected, "{status}");
        assert_eq!(step(&body, "verify")["status"], "arrived", "{status}");
        let mut output = Vec::new();
        logbrew_cli::setup::run_wizard(
            &environment(&server, &dir),
            &WizardOptions {
                json: false,
                ..options
            },
            &mut std::io::empty(),
            &mut output,
        )
        .await?;
        let line = match expected {
            "skipped" => "Sample data: skipped; the project already has events",
            _ => "Sample data: failed to load",
        };
        assert!(String::from_utf8(output)?.contains(line), "{status}");
    }
    server.reset();
    Mock::auth("POST", format!("/api/projects/{PROJECT_ID}/sample-data"), ACCOUNT)
        .respond_with(ResponseTemplate::new(200).set_body_json(&serde_json::json!({
            "project_id": PROJECT_ID, "loaded": true, "issue_events": 1, "logs": 3,
            "trace_spans": 3, "actions": 2
        })))
        .mount(&server);
    mount_api(&server, &[(PROJECT_ID, "Kept project")], NEW_KEY);
    let mut output = Vec::new();
    logbrew_cli::setup::run_wizard(
        &environment(&server, &dir),
        &WizardOptions {
            json: false,
            project_id: Some(PROJECT_ID.to_owned()),
            ..options
        },
        &mut std::io::empty(),
        &mut output,
    )
    .await?;
    let text = String::from_utf8(output)?;
    assert!(
        text.contains("Sample data: loaded (issues 1, logs 3, trace spans 3, actions 2)"),
        "{text}"
    );
    Ok(())
});

async_test!(setup_resends_once_then_fails_closed_on_test_event_responses -> TestResult, {
    let dir = fixture("test-event-failed", &[("build.gradle", "dependencies {\n}\n")])?;
    let server = MockServer::start().await?;
    let mut extra = test_event("passed");
    extra["raw"] = serde_json::json!("hostile detail");
    let mut other_project = test_event("passed");
    other_project["project_id"] = serde_json::json!(OTHER_PROJECT_ID);
    let mut account = test_event("passed");
    account["credential"] = serde_json::json!("account");
    let mut missing_id = test_event("passed");
    missing_id["event_id"] = serde_json::Value::Null;
    for (response, sends) in [
        (test_event("failed"), 2),
        (extra, 1),
        (other_project, 1),
        (account, 1),
        (missing_id, 1),
    ] {
        server.reset();
        Mock::auth("POST", format!("/api/projects/{PROJECT_ID}/test-event"), ACCOUNT)
            .respond_with(ResponseTemplate::new(200).set_body_json(&response))
            .mount(&server);
        mount_api(&server, &[], NEW_KEY);
        let options = WizardOptions {
            yes: true,
            json: true,
            ..WizardOptions::default()
        };
        let _removed = std::fs::remove_file(dir.join(".env"));
        let mut output = Vec::new();
        let result = logbrew_cli::setup::run_wizard(
            &environment(&server, &dir),
            &options,
            &mut std::io::empty(),
            &mut output,
        )
        .await;
        assert!(result.is_err(), "{response}");
        let sent = server
            .received_requests()
            .iter()
            .filter(|request| request.url.path().ends_with("/test-event"))
            .count();
        assert_eq!(sent, sends, "{response}");
        let text = String::from_utf8(output)?;
        assert!(!text.contains("hostile detail"), "{text}");
        let body: serde_json::Value = serde_json::from_str(&text)?;
        assert_eq!(body["ok"], false);
        assert_eq!(
            step(&body, "verify"),
            &serde_json::json!({"step": "verify", "status": "not_arrived"}),
            "{response}"
        );
    }
    Ok(())
});

async_test!(setup_yes_json_fails_fast_when_unauthenticated -> TestResult, {
    let dir = fixture(
        "unauth-yes-json",
        &[
            (
                "package.json",
                r#"{"name":"api","main":"app.js","dependencies":{"express":"5.1.0"}}"#,
            ),
            ("app.js", APP_JS),
        ],
    )?;
    let bin = fake_package_managers("unauth-yes-json")?;
    let server = MockServer::start().await?;
    let output = run_setup_signed_out(&server.uri(), &server, &dir, &bin, true).await?;
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let err: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(err["ok"], false);
    assert_eq!(err["error"], "not_logged_in");
    assert_eq!(err["next"], "run logbrew login");
    assert!(
        server.received_requests().is_empty(),
        "unauthenticated setup --yes --json must fail fast without calling the API"
    );
    Ok(())
});

async_test!(setup_without_a_supported_project_changes_nothing -> TestResult, {
    let dir = fixture("empty", &[("notes.txt", "")])?;
    let server = MockServer::start().await?;
    let options = WizardOptions {
        yes: true,
        ..WizardOptions::default()
    };
    let result = logbrew_cli::setup::run_wizard(
        &environment(&server, &dir),
        &options,
        &mut std::io::empty(),
        &mut Vec::new(),
    )
    .await;
    assert!(matches!(
        result,
        Err(RuntimeError::Unavailable {
            message: "no supported project found",
            ..
        })
    ));
    assert!(server.received_requests().is_empty());
    Ok(())
});

/// Mounts projects, project and key creation, ingest accepting `ingest_key`, and log read-back.
fn mount_api(server: &MockServer, projects: &[(&str, &str)], ingest_key: &str) {
    let rows = projects
        .iter()
        .map(|(id, name)| project_row(id, name))
        .collect::<Vec<_>>();
    Mock::auth("GET", "/api/projects", ACCOUNT)
        .respond_with(ResponseTemplate::new(200).set_body_json(&serde_json::Value::Array(rows)))
        .mount(server);
    Mock::auth("POST", "/api/projects", ACCOUNT)
        .respond_with(|request: &Request| {
            let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap_or_default();
            if body["ingest_key_kind"] != "server" || body["response_version"] != 2 {
                return ResponseTemplate::new(422).set_body_json(&serde_json::json!({
                    "error": "ingest_key_kind requires response_version 2",
                    "code": "validation_failed",
                }));
            }
            ResponseTemplate::new(201)
                .set_body_json(&created_project(body["name"].as_str().unwrap_or_default()))
        })
        .mount(server);
    Mock::auth(
        "POST",
        format!("/api/projects/{PROJECT_ID}/ingest-keys"),
        ACCOUNT,
    )
    .and(body_json(
        serde_json::json!({"label": "logbrew setup", "kind": "server", "expires_at": null}),
    ))
    .respond_with(
        ResponseTemplate::new(201).set_body_json(&serde_json::json!({
            "id": INGEST_ID,
            "label": "logbrew setup",
            "kind": "server",
            "token": NEW_KEY,
            "created_at": "2026-10-27T12:00:00Z",
            "expires_at": null,
            "next": "configure this ingest key in an SDK or client",
            "next_action": {"code": "send_first_telemetry", "target": "telemetry_ingest"}
        })),
    )
    .mount(server);
    let ingest_key = ingest_key.to_owned();
    Mock::auth(
        "POST",
        format!("/api/projects/{PROJECT_ID}/test-event"),
        ACCOUNT,
    )
    .respond_with(move |request: &Request| {
        let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap_or_default();
        if body != serde_json::json!({"ingest_key": ingest_key}) {
            return ResponseTemplate::new(401).set_body_json(
                &serde_json::json!({"error": "hostile detail", "code": "unauthorized"}),
            );
        }
        ResponseTemplate::new(200).set_body_json(&test_event("passed"))
    })
    .mount(server);
}

/// A test-event response that the server read back when `result` is `passed`.
fn test_event(result: &str) -> serde_json::Value {
    serde_json::json!({
        "project_id": PROJECT_ID,
        "result": result,
        "event_id": (result == "passed").then_some(EVENT_ID),
        "trace_id": TRACE_ID,
        "credential": "ingest_key",
        "elapsed_ms": 41,
        "next": "open the project's logs to see the test event"
    })
}

fn project_row(id: &str, name: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "name": name,
        "provider_project_id": "provider-project",
        "provider_project_slug": null,
        "provider": "logbrew",
        "is_active": true,
        "access": {
            "kind": "owner",
            "organization_id": null,
            "role_id": null,
            "role_name": null,
            "permissions": ["project_read", "issue_manage", "project_access_manage"]
        },
        "language": null,
        "setup_status": "created",
        "setup_started_at": null,
        "first_telemetry_seen_at": null,
        "last_seen_at": null,
        "last_release": null,
        "last_environment": null,
        "created_at": "2026-10-27T12:00:00Z"
    })
}

fn created_project(name: &str) -> serde_json::Value {
    serde_json::json!({
        "project": project_row(PROJECT_ID, name),
        "setup": {
            "project_id": PROJECT_ID,
            "status": "created",
            "runtime": "go",
            "source": "cli",
            "created_at": "2026-10-27T12:00:00Z",
            "setup_started_at": null,
            "first_telemetry_seen_at": null,
            "last_seen_at": null,
            "last_release": null,
            "last_environment": null,
            "last_signal": null,
            "next": "choose an SDK or CLI setup path for this project",
            "next_action": {"code": "choose_setup_path", "target": "project_setup"}
        },
        "ingest": {
            "id": INGEST_ID,
            "label": "Default server ingest key",
            "kind": "server",
            "token": NEW_KEY,
            "created_at": "2026-10-27T12:00:00Z",
            "expires_at": null,
            "next": "store this credential now",
            "next_action": {"code": "store_ingest_key", "target": "local_credentials"}
        }
    })
}

fn step<'a>(body: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    body["steps"]
        .as_array()
        .and_then(|steps| steps.iter().find(|step| step["step"] == name))
        .unwrap_or(&serde_json::Value::Null)
}

fn sent_event(server: &MockServer) -> TestResult<serde_json::Value> {
    let request = server
        .received_requests()
        .into_iter()
        .rfind(|request| request.url.path().ends_with("/test-event"))
        .ok_or("setup must send a test event")?;
    Ok(serde_json::from_slice(&request.body)?)
}

fn environment(server: &MockServer, dir: &std::path::Path) -> CliEnvironment {
    CliEnvironment {
        base_url: server.uri(),
        token: Some(ACCOUNT.to_owned()),
        home: dir.parent().map(|parent| parent.join("no-home")),
        cwd: Some(dir.to_path_buf()),
        project_id: None,
        project: None,
    }
}

async fn run_setup(
    server: &MockServer,
    dir: &std::path::Path,
    bin: &std::path::Path,
) -> TestResult<std::process::Output> {
    let _removed = std::fs::remove_file(bin.join("calls.log"));
    let mut command = cli_command(server);
    let _command = command
        .args(["setup", "--yes", "--json"])
        .current_dir(dir)
        .env("HOME", bin)
        .env("PATH", bin)
        .env("FAKE_LOG", bin.join("calls.log"));
    run_cli_command(command).await
}

/// Runs setup the way a person without a CLI sign-in does: no token and no token file.
async fn run_setup_signed_out(
    api_url: &str,
    server: &MockServer,
    dir: &std::path::Path,
    bin: &std::path::Path,
    json: bool,
) -> TestResult<std::process::Output> {
    let _removed = std::fs::remove_file(bin.join("calls.log"));
    let mut command = cli_command(server);
    let _command = command
        .env_remove("LOGBREW_TOKEN")
        .env("LOGBREW_API_URL", api_url)
        .args(["setup", "--yes"])
        .args(json.then_some("--json"))
        .current_dir(dir)
        .env("HOME", bin)
        .env("PATH", bin)
        .env("FAKE_LOG", bin.join("calls.log"));
    run_cli_command(command).await
}

/// A native ingest response with these accepted log and replayed item counts.
fn ingest_accepted(logs: usize, already_accepted: usize) -> serde_json::Value {
    serde_json::json!({
        "issues": 0,
        "logs": logs,
        "trace_spans": 0,
        "actions": 0,
        "already_accepted": already_accepted,
        "next": "review accepted telemetry in logs, issues, traces, actions, or live feed",
        "next_action": {"code": "review_ingested_telemetry", "target": "telemetry_reads"}
    })
}

fn fixture(label: &str, files: &[(&str, &str)]) -> std::io::Result<std::path::PathBuf> {
    let root = crate::isolated_home("logbrew-setup-wizard", label)?;
    for (name, contents) in files {
        let path = root.join(name);
        std::fs::create_dir_all(
            path.parent()
                .ok_or_else(|| std::io::Error::other("no parent"))?,
        )?;
        std::fs::write(path, contents)?;
    }
    Ok(root)
}

fn fake_package_managers(label: &str) -> std::io::Result<std::path::PathBuf> {
    let bin = crate::isolated_home("logbrew-setup-wizard-bin", label)?;
    for name in PACKAGE_MANAGERS {
        let path = bin.join(name);
        std::fs::write(
            path.as_path(),
            "#!/bin/sh\nprintf '%s %s\\n' \"${0##*/}\" \"$*\" >> \"$FAKE_LOG\"\n",
        )?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(bin)
}

fn directory_name(dir: &std::path::Path) -> TestResult<String> {
    Ok(std::fs::canonicalize(dir)?
        .file_name()
        .ok_or("fixture has no name")?
        .to_string_lossy()
        .into_owned())
}

use std::os::unix::fs::PermissionsExt as _;
