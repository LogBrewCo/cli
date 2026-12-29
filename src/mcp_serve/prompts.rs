//! Static MCP prompts for common `LogBrew` observability and analytics workflows.
//!
//! Prompts are compiled into the server and require no upstream API calls. Every
//! referenced tool is a read-only catalog operation so every prompt works in
//! both read-only and `--allow-write` modes.

use serde_json::{Map, Value, json};

/// Maximum byte length accepted for a single prompt argument value.
const MAX_ARGUMENT_BYTES: usize = 256;

/// Metadata for one static prompt argument.
struct ArgSpec {
    /// Machine-readable argument name.
    name: &'static str,
    /// Human-readable display title.
    title: &'static str,
    /// Plain-language argument description.
    description: &'static str,
    /// Whether callers must supply a non-empty value.
    required: bool,
}

/// Metadata for one static prompt.
struct PromptSpec {
    /// Stable MCP prompt name.
    name: &'static str,
    /// Human-readable display title.
    title: &'static str,
    /// Plain-language prompt description.
    description: &'static str,
    /// Ordered argument specifications.
    arguments: &'static [ArgSpec],
}

const DEBUG_PRODUCTION_ISSUE_ARGS: &[ArgSpec] = &[
    ArgSpec {
        name: "issue_id",
        title: "Issue ID",
        description: "LogBrew issue identifier from issues_list.",
        required: true,
    },
    ArgSpec {
        name: "project_id",
        title: "Project ID",
        description: "Optional LogBrew project UUID from projects_list.",
        required: false,
    },
];

const INVESTIGATE_SLOW_TRACE_ARGS: &[ArgSpec] = &[
    ArgSpec {
        name: "trace_id",
        title: "Trace ID",
        description: "Distributed trace identifier from traces_list or logs_list.",
        required: true,
    },
    ArgSpec {
        name: "project_id",
        title: "Project ID",
        description: "Optional LogBrew project UUID from projects_list.",
        required: false,
    },
];

const VERIFY_RELEASE_HEALTH_ARGS: &[ArgSpec] = &[
    ArgSpec {
        name: "project_id",
        title: "Project ID",
        description: "LogBrew project UUID from projects_list.",
        required: true,
    },
    ArgSpec {
        name: "release",
        title: "Release",
        description: "Optional release version string from releases_list.",
        required: false,
    },
    ArgSpec {
        name: "environment",
        title: "Environment",
        description: "Optional environment filter such as production or staging.",
        required: false,
    },
];

const ANALYZE_PRODUCT_FUNNEL_ARGS: &[ArgSpec] = &[
    ArgSpec {
        name: "project_id",
        title: "Project ID",
        description: "LogBrew project UUID from projects_list.",
        required: true,
    },
    ArgSpec {
        name: "since",
        title: "Since",
        description: "Optional ISO-8601 start timestamp for the analysis window.",
        required: false,
    },
];

const PROMPTS: [PromptSpec; 4] = [
    PromptSpec {
        name: "debug_production_issue",
        title: "Debug Production Issue",
        description: "Investigate a production error or regression using correlated issues, traces, logs, and releases.",
        arguments: DEBUG_PRODUCTION_ISSUE_ARGS,
    },
    PromptSpec {
        name: "investigate_slow_trace",
        title: "Investigate Slow Trace",
        description: "Break down latency bottlenecks in a slow request across its trace waterfall, spans, and service metrics.",
        arguments: INVESTIGATE_SLOW_TRACE_ARGS,
    },
    PromptSpec {
        name: "verify_release_health",
        title: "Verify Release Health",
        description: "Check post-deploy health for a release across error spikes, new issues, and signal volume.",
        arguments: VERIFY_RELEASE_HEALTH_ARGS,
    },
    PromptSpec {
        name: "analyze_product_funnel",
        title: "Analyze Product Funnel",
        description: "Analyze user conversion, navigation paths, and segment differences using LogBrew product analytics.",
        arguments: ANALYZE_PRODUCT_FUNNEL_ARGS,
    },
];

/// Returns all static `LogBrew` prompts on a single page.
pub(super) fn list() -> Vec<Value> {
    PROMPTS
        .iter()
        .map(|spec| {
            let arguments: Vec<Value> = spec
                .arguments
                .iter()
                .map(|arg| {
                    json!({
                        "name": arg.name,
                        "title": arg.title,
                        "description": arg.description,
                        "required": arg.required,
                    })
                })
                .collect();
            json!({
                "name": spec.name,
                "title": spec.title,
                "description": spec.description,
                "arguments": arguments,
            })
        })
        .collect()
}

/// Renders one static prompt with strictly validated arguments without echoing raw input on error.
pub(super) fn get(
    name: &str,
    arguments: Option<&Map<String, Value>>,
) -> Result<Value, &'static str> {
    let spec = PROMPTS
        .iter()
        .find(|spec| spec.name == name)
        .ok_or("unknown prompt")?;
    validate_arguments(spec, arguments)?;
    let text = match spec.name {
        "debug_production_issue" => {
            let issue_id = required_arg(arguments, "issue_id")?;
            let project_clause = optional_clause(arguments, "project_id", " in project ");
            format!(
                "Investigate LogBrew issue {issue_id}{project_clause}. \
                 Start with issues_investigate to inspect the stack trace, breadcrumbs, \
                 affected releases, and sample events. Pivot to traces_investigate for any \
                 correlated trace_id, check surrounding logs with logs_list, and call \
                 releases_investigate to see whether a recent deploy introduced the failure. \
                 Summarize the proven root cause, affected scope, and smallest fix."
            )
        }
        "investigate_slow_trace" => {
            let trace_id = required_arg(arguments, "trace_id")?;
            let project_clause = optional_clause(arguments, "project_id", " in project ");
            format!(
                "Investigate slow LogBrew trace {trace_id}{project_clause}. \
                 Call traces_investigate to inspect the full waterfall and identify the \
                 longest spans, then inspect slow or failing operations with spans_investigate. \
                 Use metrics_series to check whether service latency or error rates spiked \
                 around the same window. Report the bottleneck span, duration share, and \
                 actionable optimization."
            )
        }
        "verify_release_health" => {
            let project_id = required_arg(arguments, "project_id")?;
            let release_clause = optional_clause(arguments, "release", " for release ");
            let env_clause = optional_clause(arguments, "environment", " in environment ");
            format!(
                "Verify release health for LogBrew project {project_id}{release_clause}{env_clause}. \
                 Use releases_list to confirm the target release if omitted, then call \
                 releases_investigate to review new or regressed issues. Check summary_volume \
                 for error or latency spikes compared to baseline and inspect top errors with \
                 issues_list. Conclude whether the release is healthy or needs a rollback."
            )
        }
        "analyze_product_funnel" => {
            let project_id = required_arg(arguments, "project_id")?;
            let since_clause = optional_clause(arguments, "since", " since ");
            format!(
                "Analyze product funnel performance for LogBrew project {project_id}{since_clause}. \
                 Start with analytics_overview to review active users and top events, then run \
                 analytics_funnel on the key conversion steps. Use analytics_paths to see where \
                 users branch away and analytics_segments_compare to compare cohorts. Report \
                 step conversion rates, sample sizes, and concrete follow-up checks."
            )
        }
        _ => return Err("unknown prompt"),
    };
    Ok(json!({
        "description": spec.description,
        "messages": [{
            "role": "user",
            "content": {
                "type": "text",
                "text": text,
            },
        }],
    }))
}

fn validate_arguments(
    spec: &PromptSpec,
    arguments: Option<&Map<String, Value>>,
) -> Result<(), &'static str> {
    if let Some(map) = arguments {
        for (key, value) in map {
            if !spec.arguments.iter().any(|arg| arg.name == key) {
                return Err("invalid prompt arguments");
            }
            let Some(text) = value.as_str() else {
                return Err("invalid prompt arguments");
            };
            if !valid_argument_value(text) {
                return Err("invalid prompt arguments");
            }
        }
    }
    for arg in spec.arguments {
        if arg.required && required_arg(arguments, arg.name).is_err() {
            return Err("invalid prompt arguments");
        }
    }
    Ok(())
}

fn required_arg<'a>(
    arguments: Option<&'a Map<String, Value>>,
    name: &str,
) -> Result<&'a str, &'static str> {
    let text = arguments
        .and_then(|map| map.get(name))
        .and_then(Value::as_str)
        .filter(|value| valid_argument_value(value))
        .ok_or("invalid prompt arguments")?;
    Ok(text.trim())
}

fn optional_clause(arguments: Option<&Map<String, Value>>, name: &str, prefix: &str) -> String {
    arguments
        .and_then(|map| map.get(name))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map_or_else(String::new, |value| format!("{prefix}{value}"))
}

fn valid_argument_value(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && value.len() <= MAX_ARGUMENT_BYTES
        && !value.bytes().any(|byte| byte < 0x20 || byte == 0x7f)
}
