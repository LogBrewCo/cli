//! Complete public CLI integration contract.

mod action_investigation;
mod analytics_compare;
mod analytics_funnel;
mod analytics_lifecycle;
mod analytics_overview;
mod analytics_paths;
mod analytics_properties;
mod analytics_retention;
mod billing;
mod confidentiality;
mod default_project;
mod deployment;
mod device_login;
mod execution_commands;
mod local_collector;
mod login_loopback;
mod logout_sessions;
mod mcp_grants;
mod mcp_install;
mod mcp_serve;
mod native_debug_artifact_upload;
mod native_debug_artifact_upload_bounds;
mod native_debug_artifacts;
mod operations;
mod package_contents;
mod project_archive;
mod project_doctor;
mod project_filters;
mod project_ingest_key_create;
mod project_key_revoke;
mod project_manage;
mod projects;
mod release_workflows;
mod runtime_errors;
mod setup_env_key;
mod setup_wizard;
mod status_commands;
mod support_context;
mod support_tickets;
#[cfg(target_os = "linux")]
mod tls_roots;
mod trace_discovery;
mod usage;
mod whoami;

use crate::support::*;
