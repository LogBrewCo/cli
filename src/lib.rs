//! Native `LogBrew` command-line interface library.
//!
//! The CLI is intentionally small and predictable so coding agents can learn it
//! quickly: `read`, `watch`, `explain`, and `set` cover data access and state
//! changes, while `login`, `setup`, and `status` cover local configuration.

#![forbid(unsafe_code)]

mod analytics_contract;
mod analytics_detail;
mod analytics_funnel;
mod analytics_lifecycle;
mod analytics_overview;
mod analytics_paths;
mod analytics_properties;
mod analytics_property_contract;
mod analytics_request;
mod analytics_retention;
mod analytics_segments;
mod api_path;
#[doc(hidden)]
pub mod auth;
#[doc(hidden)]
pub mod auth_namespace;
mod billing;
mod default_project;
mod deployment;
#[doc(hidden)]
pub mod doctor;
mod error;
mod explain;
#[doc(hidden)]
pub mod flags;
#[cfg(fuzzing)]
#[doc(hidden)]
pub mod fuzzing;
pub mod help;
mod http;
#[doc(hidden)]
pub mod ids;
#[doc(hidden)]
pub mod investigate;
/// Issue owners, activity, ownership rules, and severity rules.
pub mod issue_ownership;
pub mod issue_triage;
mod local;
mod mcp_grants;
mod mcp_install;
mod mcp_serve;
mod native_debug_artifacts;
mod operations;
mod output;
mod parser;
mod project_archive;
mod project_create;
mod project_key_revoke;
mod project_manage;
mod projects;
#[doc(hidden)]
pub mod render;
mod repositories;
#[doc(hidden)]
pub mod setup;
#[doc(hidden)]
pub mod status;
mod support;
mod time;
mod usage;
#[doc(hidden)]
pub mod version;
mod watch;

use api_path::{read_path, set_path};
use auth::{
    AuthCredential, execute_login, execute_logout, execute_whoami, send_authenticated_with_refresh,
    token_is_project_ingest_key,
};
pub use error::{
    CliError, RuntimeError, write_cli_error, write_native_debug_runtime_error, write_runtime_error,
};
pub use issue_triage::{IssueArchiveCondition, IssueBulkOptions};
pub use mcp_install::{McpInstallClient, McpInstallOptions};
pub use parser::{parse_command, parse_command_with_env};
use project_manage::execute_filters;
use render::write_api_success;
use setup::write_setup_plan;
use status::execute_status;
use version::execute_version;

/// Runs the installed CLI process while keeping the binary target minimal.
#[doc(hidden)]
pub async fn run_process() -> std::process::ExitCode {
    let args = std::env::args().collect::<Vec<_>>();
    let mut stdout = std::io::stdout();
    let terminal = std::io::IsTerminal::is_terminal(&stdout);
    let output = output::ProcessOutput::resolve(terminal, |name| std::env::var(name).ok());
    let wants_json = output.json || args.iter().any(|arg| arg == "--json");
    let native_debug_json = wants_json
        && args
            .get(1..)
            .and_then(|args| args.iter().find(|arg| arg.as_str() != "--json"))
            .is_some_and(|command| command == "debug-artifacts");
    let env = CliEnvironment::from_process();
    let mut command = match parser::parse_invocation(&args, &env, output.agent) {
        Ok(command) => command,
        Err(error) => {
            let _result = if native_debug_json {
                write_cli_error(&error, true, &mut stdout)
            } else {
                write_cli_error(&error, wants_json, &mut std::io::stderr())
            };
            return std::process::ExitCode::from(2);
        }
    };

    if output.json {
        command.enable_json();
    }
    let interactive = terminal && std::io::IsTerminal::is_terminal(&std::io::stdin());
    let result = if let Command::Setup {
        yes: false,
        json: false,
        mcp,
        project_id,
        sample_data,
        ..
    } = &command
        && interactive
    {
        let options = setup::WizardOptions {
            extras: setup::WizardExtras {
                mcp: *mcp,
                sample_data: *sample_data,
            },
            project_id: project_id.clone(),
            ..setup::WizardOptions::default()
        };
        let mut input = std::io::BufReader::new(std::io::stdin());
        setup::run_wizard(&env, &options, &mut input, &mut stdout).await
    } else if let Command::McpInstall {
        options,
        json: false,
    } = &command
        && !options.yes
        && !options.dry_run
        && interactive
    {
        let mut input = std::io::BufReader::new(std::io::stdin());
        mcp_install::execute_interactive(&env, options, &mut input, &mut stdout)
    } else {
        execute_command(&command, &env, &mut stdout).await
    };
    if let Err(error) = result {
        if matches!(command, Command::NativeDebugArtifacts { json: true, .. }) {
            let _result = write_native_debug_runtime_error(&error, &mut stdout);
        } else {
            let _result = write_runtime_error(
                &error,
                output.json || command.wants_json(),
                &mut std::io::stderr(),
            );
        }
        return std::process::ExitCode::from(if matches!(error, RuntimeError::Cli(_)) {
            2
        } else {
            1
        });
    }
    std::process::ExitCode::SUCCESS
}

/// Accepted issue status values for generic recovery text.
pub(crate) const ISSUE_STATUS_VALUES_NEXT_STEP: &str =
    "use one of unresolved/open, resolved/closed, archived/ignored";
/// Accepted issue status values for read filter recovery text.
pub(crate) const ISSUE_STATUS_FILTER_NEXT_STEP: &str =
    "use --status unresolved/open, --status resolved/closed, or --status archived/ignored";
/// Accepted issue assignee filter values.
pub(crate) const ASSIGNEE_NEXT_STEP: &str =
    "use --assignee me, none, my_teams, a user ID, or team:<team_id>";
/// Accepted issue status values for missing mutation arguments.
pub(crate) const ISSUE_STATUS_ARGUMENT_NEXT_STEP: &str =
    "provide one of unresolved/open, resolved/closed, archived/ignored";

/// OAuth provider used for native CLI browser login.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LoginProvider {
    /// GitHub OAuth.
    #[default]
    GitHub,
    /// GitLab OAuth.
    GitLab,
    /// Bitbucket OAuth.
    Bitbucket,
    /// Google sign-in. Google hosts no repositories.
    Google,
}

impl LoginProvider {
    /// Returns the canonical provider slug used by the public auth API.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GitHub => "github",
            Self::GitLab => "gitlab",
            Self::Bitbucket => "bitbucket",
            Self::Google => "google",
        }
    }

    /// Returns whether the provider hosts source repositories.
    #[must_use]
    pub const fn hosts_repositories(self) -> bool {
        !matches!(self, Self::Google)
    }
}

impl std::str::FromStr for LoginProvider {
    type Err = CliError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "github" => Ok(Self::GitHub),
            "gitlab" => Ok(Self::GitLab),
            "bitbucket" => Ok(Self::Bitbucket),
            "google" => Ok(Self::Google),
            _ => Err(CliError::InvalidLoginProvider),
        }
    }
}

/// Paid plan offered through self-serve checkout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillingTier {
    /// Pro (`team` in the API).
    Pro,
    /// Business.
    Business,
}

impl BillingTier {
    /// API request value.
    #[must_use]
    pub const fn api_value(self) -> &'static str {
        match self {
            Self::Pro => "team",
            Self::Business => "business",
        }
    }

    /// Display name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pro => "Pro",
            Self::Business => "Business",
        }
    }

    /// Command-line name.
    #[must_use]
    pub const fn label_lowercase(self) -> &'static str {
        match self {
            Self::Pro => "pro",
            Self::Business => "business",
        }
    }
}

/// Default loopback TCP port for `logbrew local`.
pub const DEFAULT_LOCAL_PORT: u16 = 4318;

/// Configuration for the local no-account observability collector (`logbrew local`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalOptions {
    /// Loopback TCP port on `127.0.0.1`. `0` binds an ephemeral port.
    pub port: u16,
    /// Suppress startup banner output.
    pub quiet: bool,
}

impl Default for LocalOptions {
    fn default() -> Self {
        Self {
            port: DEFAULT_LOCAL_PORT,
            quiet: false,
        }
    }
}

/// Configuration for the local stdio MCP server (`logbrew mcp serve`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpServeOptions {
    /// Optional project UUID allowlist. Empty allows every project the credential can read.
    pub project_ids: Vec<String>,
    /// Allow write tools in addition to read tools. Read-only by default.
    pub allow_write: bool,
    /// Optional validated HTTP(S) API origin override.
    pub api_url: Option<String>,
}

/// Filters of the operations performance view.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OperationsOptions {
    /// One operation id (`operations show`); `None` lists every operation.
    pub operation: Option<String>,
    /// Window start: a duration such as `24h` or `7d`, or an RFC 3339 time.
    pub since: Option<String>,
    /// Window end, RFC 3339.
    pub until: Option<String>,
    /// Exact deployment environment.
    pub environment: Option<String>,
    /// Exact release.
    pub release: Option<String>,
}

/// Parsed `LogBrew` command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Shows command usage.
    Help {
        /// Help topic to display.
        topic: HelpTopic,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Opens browser-based authentication.
    Login {
        /// OAuth provider to use for browser authentication.
        provider: LoginProvider,
        /// Try to open the login URL in the default browser.
        open_browser: bool,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Removes the local CLI token.
    Logout {
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Plans SDK setup, or applies it with `--yes` or in an interactive terminal.
    Setup {
        /// Let the CLI pick the framework or runtime automatically.
        auto: bool,
        /// Apply setup without prompts.
        yes: bool,
        /// Emit machine-readable JSON.
        json: bool,
        /// Add the hosted MCP server to detected agent clients without asking.
        mcp: bool,
        /// Existing project to set up instead of choosing or creating one.
        project_id: Option<String>,
        /// Load removable sample data into a project that has no events yet.
        sample_data: bool,
    },
    /// Checks local auth and server reachability.
    Status {
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Returns the authenticated account identity.
    WhoAmI {
        /// Emit the exact validated server identity object.
        json: bool,
    },
    /// Checks one project through a bounded read-only diagnostic sequence.
    Doctor {
        /// Account-owned project UUID.
        project_id: String,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Creates one project and securely persists its one-time ingest key.
    ProjectCreate {
        /// Normalized project creation fields and local persistence choice.
        options: ProjectCreateOptions,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Creates one ingest key for an existing project and persists it securely.
    ProjectIngestKeyCreate {
        /// Normalized project, credential, and local persistence choices.
        options: ProjectIngestKeyCreateOptions,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Archives one active account-owned project after explicit confirmation.
    ProjectArchive {
        /// Canonical lowercase project UUID.
        project_id: String,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Permanently deletes one project after exact identifier confirmation.
    ProjectDeletion {
        /// Canonical lowercase project UUID.
        project_id: String,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Lists repository candidates or discovers components for one candidate.
    ProjectRepositories {
        /// Read-only repository setup operation.
        target: RepositorySetupTarget,
        /// Emit the exact validated response as JSON.
        json: bool,
    },
    /// Lists active account-owned projects.
    Projects {
        /// Emit the exact validated bare server array.
        json: bool,
    },
    /// Reads authenticated account usage and configured limits.
    Usage {
        /// Emit the exact validated server object.
        json: bool,
    },
    /// Requests a checkout link for a paid plan, or a billing management link.
    Billing {
        /// Plan to buy; `None` asks for the billing management link.
        tier: Option<BillingTier>,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Reads the operations performance view.
    Operations {
        /// Operation and window filters.
        options: OperationsOptions,
        /// Emit the exact validated server object.
        json: bool,
    },
    /// Lists the account's connected MCP clients (grants).
    McpGrants {
        /// Emit the exact validated server object.
        json: bool,
    },
    /// Runs a local stdio MCP server reusing stored CLI credentials.
    McpServe {
        /// Project allowlist, write permission, and optional API origin override.
        options: McpServeOptions,
    },
    /// Configures the hosted LogBrew MCP server in AI client config files.
    McpInstall {
        /// Target client selection, dry-run preview, and prompt options.
        options: McpInstallOptions,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Runs a local loopback collector that prints SDK and OTLP signals without an account.
    Local {
        /// Loopback port and output banner options.
        options: LocalOptions,
        /// Emit newline-delimited JSON.
        json: bool,
    },
    /// Lists one project's keys without secret material.
    ProjectKeyList {
        /// Canonical lowercase project UUID.
        project_id: String,
        /// Emit the exact validated server array.
        json: bool,
    },
    /// Lists the newest archived projects the account can restore.
    ProjectArchivedList {
        /// Emit the exact validated server object.
        json: bool,
    },
    /// Restores one archived project.
    ProjectRestore {
        /// Canonical lowercase project UUID.
        project_id: String,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Reads or changes one project's inbound filters.
    ProjectFilters {
        /// Canonical lowercase project UUID.
        project_id: String,
        /// Fields to change; `None` reads the filters.
        update: Option<ProjectFiltersUpdate>,
        /// Emit the exact validated server object.
        json: bool,
    },
    /// Renames one project.
    ProjectRename {
        /// Canonical lowercase project UUID.
        project_id: String,
        /// New display name, 1 to 120 characters.
        name: String,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Revokes one project key after explicit confirmation.
    ProjectKeyRevoke {
        /// Canonical lowercase project UUID.
        project_id: String,
        /// Canonical lowercase key UUID.
        key_id: String,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Revokes one MCP grant after explicit confirmation.
    McpRevoke {
        /// Canonical lowercase grant UUID.
        grant_id: String,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Prints the installed CLI version.
    Version {
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Reads historical observability data.
    Read {
        /// Resource to read.
        target: ReadTarget,
        /// Read filters.
        options: Box<ReadOptions>,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Watches live observability data.
    Watch {
        /// Resource to watch.
        target: WatchTarget,
        /// Live watch filters applied client-side.
        options: WatchOptions,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Fetches bounded investigation context for one telemetry subject.
    Explain {
        /// Resource to explain.
        target: ExplainTarget,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Records one completed deployment boundary for release investigation.
    Deploy {
        /// Exact normalized deployment identity and completed boundary.
        options: DeploymentRecordOptions,
        /// Emit the exact validated server response.
        json: bool,
    },
    /// Summarizes bounded product activity and capture quality for one project.
    AnalyticsOverview {
        /// Normalized privacy-safe overview query.
        options: AnalyticsOverviewOptions,
        /// Emit the exact validated server response.
        json: bool,
    },
    /// Discovers bounded safe property keys and aggregate capture coverage.
    AnalyticsProperties {
        /// Normalized privacy-safe property-catalog query.
        options: AnalyticsPropertyOptions,
        /// Emit the exact validated server response.
        json: bool,
    },
    /// Compares one exact product outcome across named context segments.
    AnalyticsCompare {
        /// Normalized privacy-safe segment-comparison query.
        options: AnalyticsSegmentComparisonOptions,
        /// Emit the exact validated server response.
        json: bool,
    },
    /// Explores bounded aggregate product journeys around one exact event.
    AnalyticsPaths {
        /// Normalized privacy-safe path query.
        options: AnalyticsPathOptions,
        /// Emit the exact validated server response.
        json: bool,
    },
    /// Measures ordered conversion and drop-off across exact product events.
    AnalyticsFunnel {
        /// Normalized privacy-safe funnel query.
        options: AnalyticsFunnelOptions,
        /// Emit the exact validated server response.
        json: bool,
    },
    /// Measures maturity-aware typed-user retention between two exact product events.
    AnalyticsRetention {
        /// Normalized privacy-safe retention query.
        options: AnalyticsRetentionOptions,
        /// Emit the exact validated server response.
        json: bool,
    },
    /// Classifies bounded identified-user lifecycle state for one exact product event.
    AnalyticsLifecycle {
        /// Normalized privacy-safe lifecycle query.
        options: AnalyticsLifecycleOptions,
        /// Emit the exact validated server response.
        json: bool,
    },
    /// Follows the backend-directed, read-only investigation for one issue.
    InvestigateIssue {
        /// Grouped issue identifier.
        issue_id: String,
        /// Retained occurrence selected for detailed evidence.
        occurrence: IssueOccurrenceSelection,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Uploads or verifies Apple native debug artifacts.
    NativeDebugArtifacts {
        /// Native debug-artifact operation.
        target: NativeDebugArtifactsTarget,
        /// Emit bounded machine-readable JSON.
        json: bool,
    },
    /// Mutates server-side state.
    Set {
        /// Target state mutation.
        target: SetTarget,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Marks backend-owned project setup as seen.
    ProjectSetupSeen {
        /// Project identifier.
        project_id: String,
        /// Optional setup metadata sent to the backend.
        options: ProjectSetupSeenOptions,
        /// Emit machine-readable JSON.
        json: bool,
    },
    /// Creates or reads account support tickets.
    Support {
        /// Support-ticket operation.
        target: SupportTarget,
        /// Emit machine-readable JSON.
        json: bool,
    },
}

/// Help topic for CLI usage output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpTopic {
    /// Root command overview.
    Root,
    /// Browser login command.
    Login,
    /// Local logout command.
    Logout,
    /// SDK setup command.
    Setup,
    /// Status check command.
    Status,
    /// Installed CLI version command.
    Version,
    /// Authentication workflow overview.
    Auth,
    /// Machine-readable output overview.
    Json,
    /// First-run examples and common workflows.
    Examples,
    /// Backend-owned project setup and ingest key workflow overview.
    Projects,
    /// Project creation command.
    ProjectsCreate,
    /// Project key command overview.
    ProjectKeys,
    /// Project key creation command.
    ProjectKeysCreate,
    /// Project key list command.
    ProjectKeysList,
    /// Project key revocation command.
    ProjectKeysRevoke,
    /// Backend-owned account usage and quota workflow overview.
    Usage,
    /// Plan checkout and billing management commands.
    Billing,
    /// Issue assignment inbox commands.
    Inbox,
    /// Connected MCP client grant list and revoke workflow.
    Mcp,
    /// Local no-account collector command.
    Local,
    /// Operations performance view.
    Operations,
    /// Read command overview.
    Read,
    /// Log reading command.
    ReadLogs,
    /// Issue reading command.
    ReadIssues,
    /// Action reading command.
    ReadActions,
    /// Release reading command.
    ReadReleases,
    /// Metric sample reading command.
    ReadMetrics,
    /// Recent trace discovery command.
    ReadTraces,
    /// Trace reading command.
    ReadTrace,
    /// Single issue reading command.
    ReadIssue,
    /// Live watch command.
    Watch,
    /// Explain command.
    Explain,
    /// Completed deployment capture command.
    Deploy,
    /// Product-analytics command overview.
    Analytics,
    /// Product-analytics project overview command.
    AnalyticsOverview,
    /// Product-analytics property catalog command.
    AnalyticsProperties,
    /// Product-analytics segment comparison command.
    AnalyticsCompare,
    /// Product-analytics path exploration command.
    AnalyticsPaths,
    /// Product-analytics ordered funnel command.
    AnalyticsFunnel,
    /// Product-analytics retention command.
    AnalyticsRetention,
    /// Product-analytics lifecycle command.
    AnalyticsLifecycle,
    /// Server-directed issue investigation command.
    Investigate,
    /// Apple native debug-artifact upload and lookup commands.
    NativeDebugArtifacts,
    /// State mutation command.
    Set,
    /// Support-ticket workflow.
    Support,
}

impl HelpTopic {
    /// Returns a stable machine-readable topic name.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Root => "root",
            Self::Login => "login",
            Self::Logout => "logout",
            Self::Setup => "setup",
            Self::Status => "status",
            Self::Version => "version",
            Self::Auth => "auth",
            Self::Json => "json",
            Self::Examples => "examples",
            Self::Projects => "projects",
            Self::ProjectsCreate => "projects_create",
            Self::ProjectKeys => "projects_keys",
            Self::ProjectKeysCreate => "projects_keys_create",
            Self::ProjectKeysList => "projects_keys_list",
            Self::ProjectKeysRevoke => "projects_keys_revoke",
            Self::Usage => "usage",
            Self::Billing => "billing",
            Self::Inbox => "inbox",
            Self::Mcp => "mcp",
            Self::Local => "local",
            Self::Operations => "operations",
            Self::Read => "read",
            Self::ReadLogs => "read_logs",
            Self::ReadIssues => "read_issues",
            Self::ReadActions => "read_actions",
            Self::ReadReleases => "read_releases",
            Self::ReadMetrics => "read_metrics",
            Self::ReadTraces => "read_traces",
            Self::ReadTrace => "read_trace",
            Self::ReadIssue => "read_issue",
            Self::Watch => "watch",
            Self::Explain => "explain",
            Self::Deploy => "deploy",
            Self::Analytics => "analytics",
            Self::AnalyticsOverview => "analytics_overview",
            Self::AnalyticsProperties => "analytics_properties",
            Self::AnalyticsCompare => "analytics_compare",
            Self::AnalyticsPaths => "analytics_paths",
            Self::AnalyticsFunnel => "analytics_funnel",
            Self::AnalyticsRetention => "analytics_retention",
            Self::AnalyticsLifecycle => "analytics_lifecycle",
            Self::Investigate => "investigate",
            Self::NativeDebugArtifacts => "debug_artifacts",
            Self::Set => "set",
            Self::Support => "support",
        }
    }
}

/// Historical data target for `read`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadTarget {
    /// Structured logs.
    Logs,
    /// Grouped issues.
    Issues,
    /// Product actions.
    Actions,
    /// Release summaries.
    Releases,
    /// Metric samples.
    Metrics,
    /// Recent trace summaries.
    Traces,
    /// One trace by ID.
    Trace(String),
    /// One issue by ID.
    Issue(String),
    /// Accounts that can be assigned issues of one project, by project ID.
    IssueAssignees(String),
    /// Suggested owners of one issue, by issue ID.
    IssueOwners(String),
    /// Activity of one issue, by issue ID; `limit` and the cursor select the page.
    IssueActivity(String),
    /// Ownership rules and CODEOWNERS text of one project, by project ID.
    IssueOwnership(String),
    /// The caller's issue notifications; `limit` and the cursor select the page.
    Notifications,
}

impl ReadTarget {
    /// Returns whether this endpoint applies one canonical or aliased read filter.
    pub(crate) fn supports_filter(&self, flag: &str) -> bool {
        match flag {
            "--name" => matches!(self, Self::Actions | Self::Metrics),
            "--user" | "--distinct-id" | "--session" | "--session-id" => {
                matches!(self, Self::Actions)
            }
            "--service" | "--service-name" | "--since" | "--until" | "--limit" => matches!(
                self,
                Self::Logs
                    | Self::Issues
                    | Self::Actions
                    | Self::Releases
                    | Self::Metrics
                    | Self::Traces
            ),
            "--trace" | "--trace-id" | "--search" => matches!(self, Self::Logs),
            "--level" | "--severity" => matches!(self, Self::Logs | Self::Issues),
            "--project" | "--project-id" | "--release" | "--environment" | "--env" => {
                !matches!(self, Self::Issue(_))
            }
            "--status" => matches!(self, Self::Issues | Self::Traces),
            "--priority" | "--assignee" => matches!(self, Self::Issues),
            "--min-duration-ms" => matches!(self, Self::Traces),
            "--pagination" | "--cursor-time" | "--cursor-id" => {
                matches!(
                    self,
                    Self::Logs | Self::Issues | Self::Actions | Self::Metrics | Self::Traces
                )
            }
            _ => false,
        }
    }
}

/// Filters for historical read commands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadOptions {
    /// Optional action name filter.
    pub name: Option<String>,
    /// Optional service name filter.
    pub service: Option<String>,
    /// Optional relative or absolute lower time bound.
    pub since: Option<String>,
    /// Optional exclusive RFC 3339 upper time bound.
    pub until: Option<String>,
    /// Optional user or actor filter.
    pub user: Option<String>,
    /// Optional exact session filter.
    pub session: Option<String>,
    /// Optional trace ID filter.
    pub trace: Option<String>,
    /// Optional log or issue severity filter.
    pub level: Option<String>,
    /// Optional log message substring search.
    pub search: Option<String>,
    /// Optional project filter.
    pub project: Option<String>,
    /// Optional release filter.
    pub release: Option<String>,
    /// Optional environment filter.
    pub environment: Option<String>,
    /// Optional issue status filter.
    pub status: Option<String>,
    /// Optional issue priority filter.
    pub priority: Option<String>,
    /// Optional issue assignee filter: `me`, `none`, or a user ID.
    pub assignee: Option<String>,
    /// Optional row limit.
    pub limit: Option<String>,
    /// Optional minimum end-to-end trace duration in milliseconds.
    pub min_duration_ms: Option<String>,
    /// Optional pagination mode for endpoints with explicit page envelopes.
    pub pagination: Option<String>,
    /// Optional continuation timestamp.
    pub cursor_time: Option<String>,
    /// Optional continuation identifier.
    pub cursor_id: Option<String>,
}

impl ReadOptions {
    /// Returns the first filter the selected read endpoint cannot apply.
    #[must_use]
    pub(crate) fn first_unsupported_flag(&self, target: &ReadTarget) -> Option<&'static str> {
        [
            (self.name.is_some(), "--name"),
            (self.service.is_some(), "--service"),
            (self.since.is_some(), "--since"),
            (self.until.is_some(), "--until"),
            (self.user.is_some(), "--user"),
            (self.session.is_some(), "--session"),
            (self.trace.is_some(), "--trace"),
            (self.level.is_some(), "--severity"),
            (self.search.is_some(), "--search"),
            (self.project.is_some(), "--project"),
            (self.release.is_some(), "--release"),
            (self.environment.is_some(), "--environment"),
            (self.status.is_some(), "--status"),
            (self.priority.is_some(), "--priority"),
            (self.assignee.is_some(), "--assignee"),
            (self.limit.is_some(), "--limit"),
            (self.min_duration_ms.is_some(), "--min-duration-ms"),
            (self.pagination.is_some(), "--pagination"),
            (self.cursor_time.is_some(), "--cursor-time"),
            (self.cursor_id.is_some(), "--cursor-id"),
        ]
        .into_iter()
        .find_map(|(present, flag)| (present && !target.supports_filter(flag)).then_some(flag))
    }
}

/// Live stream target for `watch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchTarget {
    /// All supported live event types.
    All,
    /// Structured logs.
    Logs,
    /// Grouped issues.
    Issues,
    /// Product actions.
    Actions,
}

/// Client-side filters for live watch commands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WatchOptions {
    /// Canonical severity filters for logs and issues.
    pub severity: Vec<String>,
}

/// Inbound filter fields to change; a field left as `None` keeps its value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectFiltersUpdate {
    /// Message patterns that replace the list.
    pub messages: Option<Vec<String>>,
    /// Release patterns that replace the list.
    pub releases: Option<Vec<String>>,
    /// Environment patterns that replace the list.
    pub environments: Option<Vec<String>>,
    /// Whether to drop events sent from a local machine.
    pub localhost: Option<bool>,
    /// Whether to drop errors raised in browser extensions.
    pub browser_extensions: Option<bool>,
    /// Whether to drop events from crawlers and other bots.
    pub bots: Option<bool>,
}

impl ProjectFiltersUpdate {
    /// The request body: only the fields to change.
    #[must_use]
    pub fn body(&self) -> serde_json::Value {
        let fields = [
            (
                "messages",
                self.messages.as_ref().map(|v| serde_json::json!(v)),
            ),
            (
                "releases",
                self.releases.as_ref().map(|v| serde_json::json!(v)),
            ),
            (
                "environments",
                self.environments.as_ref().map(|v| serde_json::json!(v)),
            ),
            ("localhost", self.localhost.map(serde_json::Value::Bool)),
            (
                "browser_extensions",
                self.browser_extensions.map(serde_json::Value::Bool),
            ),
            ("bots", self.bots.map(serde_json::Value::Bool)),
        ];
        serde_json::Value::Object(
            fields
                .into_iter()
                .filter_map(|(key, value)| Some((key.to_owned(), value?)))
                .collect(),
        )
    }
}

/// Optional metadata for backend-owned project setup tracking.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectSetupSeenOptions {
    /// Runtime or framework observed by setup.
    pub runtime: Option<String>,
    /// Setup source for account-token calls.
    pub source: Option<String>,
    /// Release environment observed by setup.
    pub environment: Option<String>,
}

/// Fields accepted by secure project creation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectCreateOptions {
    /// Trimmed project name.
    pub name: String,
    /// Optional trimmed runtime.
    pub runtime: Option<String>,
    /// Optional trimmed environment.
    pub environment: Option<String>,
    /// Optional repository and component selection.
    pub repository: Option<ProjectRepositoryOptions>,
    /// Requested kind of the project's first key: `server`, `browser`, `sdk`, or `cli`.
    /// Without one, the request stays at response version 1 and the API issues a `cli` key.
    pub kind: Option<String>,
    /// Owner-selected destination for the one-time ingest key.
    pub ingest_key_file: String,
    /// Explicitly discard a mismatched pending retry before creating.
    pub abandon_retry: bool,
}

/// Provider repository selected for project creation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRepositoryOptions {
    /// Source-control provider.
    pub provider: LoginProvider,
    /// Provider-owned repository identifier.
    pub id: String,
    /// Optional backend-issued component discovery snapshot.
    pub discovery_id: Option<String>,
    /// Selected snapshot-scoped component identifiers.
    pub component_ids: Vec<String>,
}

/// Read-only repository setup operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepositorySetupTarget {
    /// Lists provider states and repositories not yet represented by a project.
    Catalog,
    /// Discovers bounded components for one selected repository.
    Discover(RepositoryDiscoveryOptions),
}

/// Exact repository component-discovery request fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryDiscoveryOptions {
    /// Source-control provider.
    pub provider: LoginProvider,
    /// Provider-owned repository identifier.
    pub repository_id: String,
}

/// Fields accepted by secure existing-project ingest-key creation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectIngestKeyCreateOptions {
    /// Canonical lowercase account-owned project UUID.
    pub project_id: String,
    /// Trimmed operator-visible key label.
    pub label: String,
    /// Canonical credential kind.
    pub kind: String,
    /// Owner-selected destination for the one-time ingest key.
    pub ingest_key_file: String,
    /// Explicitly discard a mismatched pending retry before creating.
    pub abandon_retry: bool,
}

/// Native debug-artifact operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeDebugArtifactsTarget {
    /// Validate, upload, and verify every supported object identity.
    Upload(NativeDebugUploadOptions),
    /// Verify one exact uploaded object identity.
    Lookup(NativeDebugLookupOptions),
}

/// Shared exact native debug-artifact lookup scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeDebugLookupOptions {
    /// Account-owned project UUID.
    pub project_id: String,
    /// Exact release identifier.
    pub release: String,
    /// Exact environment identifier.
    pub environment: String,
    /// Exact service identifier.
    pub service: String,
    /// Canonical lowercase native image UUID.
    pub image_uuid: String,
    /// Supported canonical architecture.
    pub architecture: String,
}

/// Native debug-artifact upload options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeDebugUploadOptions {
    /// User-selected dSYM bundle, ZIP archive, Mach-O object, or Android ELF.
    pub path: String,
    /// Account-owned project UUID.
    pub project_id: String,
    /// Exact release identifier.
    pub release: String,
    /// Exact environment identifier.
    pub environment: String,
    /// Exact service identifier.
    pub service: String,
    /// Optional exact canonical image UUID gate for release automation.
    pub expected_image_uuids: Vec<String>,
    /// Validate locally without authentication or network mutation.
    pub dry_run: bool,
}

/// Support-ticket operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SupportTarget {
    /// Create one support ticket.
    Create(Box<SupportTicketCreateOptions>),
    /// List support-ticket history.
    List(Box<SupportTicketListOptions>),
    /// Read one support ticket by public identifier.
    Detail(String),
    /// Read public context history for one support ticket.
    ContextHistory {
        /// Public ticket identifier.
        ticket_id: String,
    },
    /// Add requested context to one support ticket.
    ReplyContext(Box<SupportContextReplyOptions>),
    /// Update one support ticket's public lifecycle status.
    UpdateStatus {
        /// Public ticket identifier.
        ticket_id: String,
        /// User-owned lifecycle status.
        status: SupportTicketLifecycleStatus,
    },
}

/// Fields accepted when replying with requested support context.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SupportContextReplyOptions {
    /// Public ticket identifier.
    pub ticket_id: String,
    /// User-provided support context.
    pub context: String,
    /// Required idempotency key used for exact retries.
    pub retry_key: String,
    /// Include bounded locally generated diagnostics.
    pub diagnostics: bool,
}

/// User-owned support-ticket lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportTicketLifecycleStatus {
    /// Reopen a ticket.
    Open,
    /// Close a ticket.
    Closed,
}

impl SupportTicketLifecycleStatus {
    /// Returns the canonical API status value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
        }
    }
}

/// Fields accepted when creating a support ticket.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SupportTicketCreateOptions {
    /// Public support category.
    pub category: String,
    /// Concise ticket title.
    pub title: String,
    /// Reproducible description supplied by the user.
    pub description: String,
    /// Optional project identifier.
    pub project_id: Option<String>,
    /// Optional deployment environment.
    pub environment: Option<String>,
    /// Optional runtime.
    pub runtime: Option<String>,
    /// Optional framework.
    pub framework: Option<String>,
    /// Optional SDK package.
    pub sdk_package: Option<String>,
    /// Optional SDK version.
    pub sdk_version: Option<String>,
    /// Optional release.
    pub release: Option<String>,
    /// Optional trace identifier.
    pub trace_id: Option<String>,
    /// Optional event identifier.
    pub event_id: Option<String>,
    /// Include bounded locally generated diagnostics.
    pub diagnostics: bool,
}

/// Filters for support-ticket history.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SupportTicketListOptions {
    /// Optional project identifier.
    pub project_id: Option<String>,
    /// Optional ticket status.
    pub status: Option<String>,
    /// Optional ticket source.
    pub source: Option<String>,
    /// Optional support category.
    pub category: Option<String>,
    /// Optional release.
    pub release: Option<String>,
    /// Optional result limit.
    pub limit: Option<String>,
    /// Optional explicit pagination mode.
    pub pagination: Option<String>,
    /// Optional continuation timestamp.
    pub cursor_time: Option<String>,
    /// Optional continuation identifier.
    pub cursor_id: Option<String>,
}

/// Context target for `explain`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExplainTarget {
    /// One issue by ID.
    Issue {
        /// Grouped issue identifier.
        id: String,
        /// Retained occurrence selected for detailed evidence.
        occurrence: IssueOccurrenceSelection,
    },
    /// Evidence-only verification of one candidate issue correction.
    IssueCorrection(IssueCorrectionTarget),
    /// One structured log by ID.
    Log(String),
    /// One product action by ID.
    Action(String),
    /// One trace by ID.
    Trace(String),
    /// One exact span within an exact trace and deployment scope.
    Span(ExplainSpanTarget),
    /// One exact service release.
    Release(ExplainReleaseTarget),
    /// One bounded metric time series.
    Metric(ExplainMetricTarget),
}

/// Exact identity required by an exact-span investigation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplainSpanTarget {
    /// Non-zero W3C trace identifier.
    pub trace_id: String,
    /// Non-zero W3C span identifier.
    pub span_id: String,
    /// Owned project identifier.
    pub project_id: String,
    /// Exact deployment environment.
    pub environment: String,
    /// Exact application release.
    pub release: String,
}

/// Retained issue occurrence selected for investigation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IssueOccurrenceSelection {
    /// Backend-recommended context-rich recent occurrence.
    Recommended,
    /// Earliest retained occurrence.
    First,
    /// Latest retained occurrence.
    Latest,
    /// One exact retained occurrence UUID.
    Exact(String),
}

/// Exact identities required to verify one candidate issue correction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueCorrectionTarget {
    /// Grouped issue identifier.
    pub issue_id: String,
    /// Retained failing occurrence selected from issue investigation.
    pub baseline_occurrence_id: String,
    /// Successful candidate deployment recorded by the caller.
    pub candidate_deployment_id: String,
}

/// Exact identity required by a release investigation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplainReleaseTarget {
    /// Owned project identifier.
    pub project_id: String,
    /// Exact application release.
    pub release: String,
    /// Exact deployment environment.
    pub environment: String,
    /// Exact logical service name.
    pub service_name: String,
}

/// Terminal result of one completed deployment attempt.
#[derive(Debug, Clone, Copy, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentStatus {
    /// The deployment completed successfully.
    Succeeded,
    /// The deployment attempt completed unsuccessfully.
    Failed,
}

impl DeploymentStatus {
    /// Returns the canonical public wire value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }
}

/// Exact completed deployment boundary sent by `logbrew deploy`.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct DeploymentRecordOptions {
    /// Caller-owned deployment identity used for idempotent retries.
    #[serde(skip_serializing)]
    pub deployment_id: String,
    /// Active account-owned project identifier.
    pub project_id: String,
    /// Exact application release used by runtime telemetry.
    pub release: String,
    /// Exact deployment environment used by runtime telemetry.
    pub environment: String,
    /// Exact logical service name used by runtime telemetry.
    pub service_name: String,
    /// Terminal deployment result.
    pub status: DeploymentStatus,
    /// RFC3339 deployment attempt start.
    pub started_at: String,
    /// RFC3339 deployment attempt finish.
    pub finished_at: String,
    /// Optional abbreviated or full source commit identity.
    pub commit_sha: Option<String>,
}

/// Bounded query required by a metric investigation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplainMetricTarget {
    /// Owned project identifier.
    pub project_id: String,
    /// Exact metric name.
    pub name: String,
    /// Inclusive compact duration or RFC 3339 lower bound.
    pub since: String,
    /// Optional exclusive RFC 3339 upper bound.
    pub until: Option<String>,
    /// Optional fixed or automatic bucket interval.
    pub interval: Option<String>,
    /// Optional fixed low-cardinality grouping dimension.
    pub group_by: Option<String>,
    /// Optional exact service filter.
    pub service_name: Option<String>,
    /// Optional exact release filter.
    pub release: Option<String>,
    /// Optional exact environment filter.
    pub environment: Option<String>,
    /// Optional maximum number of returned series.
    pub series_limit: Option<u8>,
}

/// Exact, bounded product-analytics overview request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyticsOverviewOptions {
    /// Account-owned project UUID.
    pub project_id: String,
    /// Inclusive compact duration or RFC 3339 lower bound.
    pub since: String,
    /// Optional exclusive RFC 3339 upper bound.
    pub until: Option<String>,
    /// Automatic or fixed activity-series interval.
    pub interval: String,
    /// Optional exact service filter.
    pub service_name: Option<String>,
    /// Optional exact release filter.
    pub release: Option<String>,
    /// Optional exact environment filter.
    pub environment: Option<String>,
    /// Maximum returned action, surface, and exact-event rankings.
    pub top_limit: u8,
}

/// Exact bounded product-analytics property catalog request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyticsPropertyOptions {
    /// Account-owned project UUID.
    pub project_id: String,
    /// Inclusive compact duration or RFC 3339 lower bound.
    pub since: String,
    /// Optional exclusive RFC 3339 upper bound.
    pub until: Option<String>,
    /// Optional exact service filter.
    pub service_name: Option<String>,
    /// Optional exact release filter.
    pub release: Option<String>,
    /// Optional exact environment filter.
    pub environment: Option<String>,
    /// Maximum safe property descriptors returned.
    pub limit: u8,
}

/// Supported version-1 classified target-event kind used in segment comparisons.
pub type AnalyticsSegmentEventKind = AnalyticsPathEventKind;

/// Identity boundary used to calculate eligibility and reach in segment comparisons.
pub type AnalyticsSegmentUnit = AnalyticsFunnelUnit;

/// One exact privacy-safe property predicate inside an analytics segment.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnalyticsSegmentPropertyFilter {
    /// Stable standard-context key or `tag.`-prefixed custom key.
    pub key: String,
    /// Exact bounded case-sensitive string value.
    pub value: String,
}

/// One exact privacy-safe property predicate applied to an analytics path anchor.
pub type AnalyticsPathPropertyFilter = AnalyticsSegmentPropertyFilter;

/// One named exact deployment and property segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyticsSegment {
    /// Stable machine-safe key unique inside the request.
    pub key: String,
    /// Short human-readable label.
    pub label: String,
    /// Optional exact service filter.
    pub service_name: Option<String>,
    /// Optional exact release filter.
    pub release: Option<String>,
    /// Optional exact environment filter.
    pub environment: Option<String>,
    /// Zero through four exact property predicates combined with logical AND.
    pub property_filters: Vec<AnalyticsSegmentPropertyFilter>,
}

/// Exact, bounded product-analytics segment-comparison request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyticsSegmentComparisonOptions {
    /// Account-owned project UUID.
    pub project_id: String,
    /// Inclusive compact duration or RFC 3339 lower bound.
    pub since: String,
    /// Optional exclusive RFC 3339 upper bound.
    pub until: Option<String>,
    /// Automatic or fixed comparison-series interval.
    pub interval: String,
    /// Session or typed opaque user counting boundary.
    pub analysis_unit: AnalyticsSegmentUnit,
    /// Exact classified target kind.
    pub target_kind: AnalyticsSegmentEventKind,
    /// Exact route template, screen name, or interaction name.
    pub target_event: String,
    /// Two through four ordered segments; the first is the descriptive baseline.
    pub segments: Vec<AnalyticsSegment>,
}

/// Direction explored from one exact product-event anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalyticsPathDirection {
    /// Show the anchor followed by later named events in the same session.
    Following,
    /// Show earlier named events in chronological order followed by the anchor.
    Preceding,
}

impl AnalyticsPathDirection {
    /// Returns the stable public API token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Following => "following",
            Self::Preceding => "preceding",
        }
    }
}

/// Supported version-1 classified event kind used in product paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalyticsPathEventKind {
    /// Browser route view.
    PageView,
    /// Application screen view.
    ScreenView,
    /// Explicit product interaction.
    Interaction,
}

impl AnalyticsPathEventKind {
    /// Returns the stable public API token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PageView => "page_view",
            Self::ScreenView => "screen_view",
            Self::Interaction => "interaction",
        }
    }
}

/// Exact, bounded product-analytics path request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyticsPathOptions {
    /// Account-owned project UUID.
    pub project_id: String,
    /// Inclusive compact duration or RFC 3339 lower bound.
    pub since: String,
    /// Optional exclusive RFC 3339 upper bound.
    pub until: Option<String>,
    /// Optional exact service filter.
    pub service_name: Option<String>,
    /// Optional exact release filter.
    pub release: Option<String>,
    /// Optional exact environment filter.
    pub environment: Option<String>,
    /// Direction explored from the anchor.
    pub direction: AnalyticsPathDirection,
    /// Exact classified anchor kind.
    pub anchor_kind: AnalyticsPathEventKind,
    /// Exact route template, screen name, or interaction name.
    pub anchor_event: String,
    /// Zero through four exact predicates applied only to the selected anchor occurrence.
    pub property_filters: Vec<AnalyticsPathPropertyFilter>,
    /// Maximum adjacent named events on the selected side.
    pub depth: u8,
    /// Whether consecutive identical events collapse before anchoring.
    pub collapse_repeated: bool,
    /// Maximum highest-volume aggregate paths returned.
    pub path_limit: u8,
}

/// Supported version-1 classified event kind used in funnel steps.
pub type AnalyticsFunnelEventKind = AnalyticsPathEventKind;

/// Identity boundary used to order and count one funnel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalyticsFunnelUnit {
    /// Count separate browser or application sessions.
    Session,
    /// Count explicit application-supplied opaque subject IDs.
    IdentifiedUser,
}

impl AnalyticsFunnelUnit {
    /// Returns the stable public API token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::IdentifiedUser => "identified_user",
        }
    }
}

/// One exact ordered product-analytics funnel step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyticsFunnelStep {
    /// Supported classified product-event kind.
    pub kind: AnalyticsFunnelEventKind,
    /// Exact route template, screen name, or interaction name.
    pub event_name: String,
}

/// Exact, bounded product-analytics funnel request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyticsFunnelOptions {
    /// Account-owned project UUID.
    pub project_id: String,
    /// Inclusive compact duration or RFC 3339 lower bound.
    pub since: String,
    /// Optional exclusive RFC 3339 upper bound.
    pub until: Option<String>,
    /// Optional exact service filter.
    pub service_name: Option<String>,
    /// Optional exact release filter.
    pub release: Option<String>,
    /// Optional exact environment filter.
    pub environment: Option<String>,
    /// Session or typed opaque user counting boundary.
    pub analysis_unit: AnalyticsFunnelUnit,
    /// Optional first-to-final step window in seconds.
    pub conversion_window_seconds: Option<u32>,
    /// Two through eight exact ordered event selectors.
    pub steps: Vec<AnalyticsFunnelStep>,
    /// Optional safe property key that splits every step by its first captured value.
    pub breakdown_property: Option<String>,
}

/// Supported version-1 classified event kind used in retention queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalyticsRetentionEventKind {
    /// Browser route view.
    PageView,
    /// Application screen view.
    ScreenView,
    /// Explicit product interaction.
    Interaction,
}

impl AnalyticsRetentionEventKind {
    /// Returns the stable public API token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PageView => "page_view",
            Self::ScreenView => "screen_view",
            Self::Interaction => "interaction",
        }
    }
}

/// Fixed subject-relative period width for retention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalyticsRetentionInterval {
    /// One fixed hour.
    Hour,
    /// One fixed 24-hour day.
    Day,
    /// One fixed seven-day week.
    Week,
    /// One fixed 30-day period, not a calendar month.
    ThirtyDay,
}

impl AnalyticsRetentionInterval {
    /// Returns the stable public API token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hour => "hour",
            Self::Day => "day",
            Self::Week => "week",
            Self::ThirtyDay => "thirty_day",
        }
    }

    /// Returns the exact fixed interval width in seconds.
    #[must_use]
    pub const fn seconds(self) -> u64 {
        match self {
            Self::Hour => 3_600,
            Self::Day => 86_400,
            Self::Week => 604_800,
            Self::ThirtyDay => 2_592_000,
        }
    }
}

/// Return qualification semantics for each retention period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalyticsRetentionMode {
    /// Count returns inside each exact subject-relative period.
    ReturnOn,
    /// Count returns from each period threshold through the query upper bound.
    ReturnOnOrAfter,
}

impl AnalyticsRetentionMode {
    /// Returns the stable public API token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReturnOn => "return_on",
            Self::ReturnOnOrAfter => "return_on_or_after",
        }
    }
}

/// Subject cohort-anchor semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalyticsRetentionCohortMode {
    /// Anchor each subject at its first matching start inside the selected range.
    FirstInRange,
}

impl AnalyticsRetentionCohortMode {
    /// Returns the stable public API token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FirstInRange => "first_in_range",
        }
    }
}

/// Exact, bounded product-analytics retention request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyticsRetentionOptions {
    /// Account-owned project UUID.
    pub project_id: String,
    /// Inclusive compact duration or RFC 3339 lower bound.
    pub since: String,
    /// Optional exclusive RFC 3339 upper bound.
    pub until: Option<String>,
    /// Optional exact service filter.
    pub service_name: Option<String>,
    /// Optional exact release filter.
    pub release: Option<String>,
    /// Optional exact environment filter.
    pub environment: Option<String>,
    /// Exact event that anchors each subject.
    pub start_kind: AnalyticsRetentionEventKind,
    /// Exact start route, screen, or interaction name.
    pub start_event: String,
    /// Exact event that qualifies a return.
    pub return_kind: AnalyticsRetentionEventKind,
    /// Exact return route, screen, or interaction name.
    pub return_event: String,
    /// Fixed period and cohort width.
    pub interval: AnalyticsRetentionInterval,
    /// Number of zero-based periods to evaluate.
    pub interval_count: u8,
    /// Exact-period or rolling retention semantics.
    pub mode: AnalyticsRetentionMode,
    /// First-in-range cohort semantics.
    pub cohort_mode: AnalyticsRetentionCohortMode,
}

/// Supported version-1 classified event kind used in lifecycle queries.
pub type AnalyticsLifecycleEventKind = AnalyticsRetentionEventKind;

/// Fixed period width used in lifecycle queries.
pub type AnalyticsLifecycleInterval = AnalyticsRetentionInterval;

/// Exact, bounded product-analytics lifecycle request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyticsLifecycleOptions {
    /// Account-owned project UUID.
    pub project_id: String,
    /// Inclusive compact duration or RFC 3339 lower bound.
    pub since: String,
    /// Optional exclusive RFC 3339 upper bound.
    pub until: Option<String>,
    /// Optional exact service filter.
    pub service_name: Option<String>,
    /// Optional exact release filter.
    pub release: Option<String>,
    /// Optional exact environment filter.
    pub environment: Option<String>,
    /// Exact classified event kind.
    pub event_kind: AnalyticsLifecycleEventKind,
    /// Exact route template, screen name, or interaction name.
    pub event_name: String,
    /// Optional fixed period width; omission lets the backend choose by range.
    pub interval: Option<AnalyticsLifecycleInterval>,
    /// Complete fixed periods observed before the analysis lower bound.
    pub history_period_count: u8,
}

/// Mutation target for `set`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetTarget {
    /// Update one issue status.
    IssueStatus {
        /// Issue identifier.
        id: String,
        /// New issue status.
        status: String,
    },
    /// Set one issue's priority.
    IssuePriority {
        /// Issue identifier.
        id: String,
        /// New priority: `high`, `medium`, or `low`.
        priority: String,
    },
    /// Assign or unassign one issue.
    IssueAssignee {
        /// Issue identifier.
        id: String,
        /// New assignee: a user ID, `me`, or `none`.
        assignee: String,
    },
    /// Archive one issue until a condition reopens it by itself.
    IssueArchive {
        /// Issue identifier.
        id: String,
        /// When the issue reopens.
        archive: IssueArchiveCondition,
    },
    /// Update status, priority, or assignee of several issues of one project in one request.
    IssueBulk(IssueBulkOptions),
    /// Replace a project's ownership rules, CODEOWNERS text, or both.
    IssueOwnership {
        /// Project identifier.
        project_id: String,
        /// New ownership rules text.
        rules: Option<String>,
        /// New CODEOWNERS text.
        codeowners: Option<String>,
    },
    /// Set one issue's severity rule.
    IssueRule {
        /// Issue identifier.
        id: String,
        /// `source`, `info`, `warning`, `error`, or `critical`.
        severity: String,
    },
    /// Mark every issue notification read.
    NotificationsRead,
    /// Set the severity rule of one log's signature.
    LogRule {
        /// Log identifier.
        id: String,
        /// `source`, `info`, `warning`, `error`, or `critical`.
        severity: String,
        /// Whether logs with this signature are hidden.
        ignored: bool,
    },
}

/// Process environment needed by the CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliEnvironment {
    /// Base API URL.
    pub base_url: String,
    /// Optional bearer token.
    pub token: Option<String>,
    /// Optional home directory.
    pub home: Option<std::path::PathBuf>,
    /// Optional current working directory.
    pub cwd: Option<std::path::PathBuf>,
    /// Optional default project ID from `LOGBREW_PROJECT_ID`.
    pub project_id: Option<String>,
    /// Optional default project ID alias from `LOGBREW_PROJECT`.
    pub project: Option<String>,
}

impl CliEnvironment {
    /// Loads CLI environment from process variables.
    #[must_use]
    pub fn from_process() -> Self {
        Self {
            base_url: std::env::var("LOGBREW_API_URL")
                .unwrap_or_else(|_| String::from("https://api.logbrew.co")),
            token: std::env::var("LOGBREW_TOKEN").ok(),
            home: std::env::var_os("HOME").map(std::path::PathBuf::from),
            cwd: std::env::current_dir().ok(),
            project_id: std::env::var(default_project::ENV_PROJECT_ID).ok(),
            project: std::env::var(default_project::ENV_PROJECT).ok(),
        }
    }

    /// Returns an empty environment with no credentials, working directory, or default project.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            base_url: String::new(),
            token: None,
            home: None,
            cwd: None,
            project_id: None,
            project: None,
        }
    }
}

impl Command {
    /// Returns the HTTP API path for commands backed by a single REST request.
    #[must_use]
    pub fn http_path(&self) -> Option<String> {
        match self {
            Self::Read {
                target, options, ..
            } => Some(read_path(target, options)),
            Self::Explain { target, .. } => Some(api_path::explain_path(target)),
            Self::Deploy { options, .. } => Some(format!(
                "/api/telemetry/deployments/{}",
                options.deployment_id
            )),
            Self::AnalyticsOverview { options, .. } => {
                Some(analytics_overview::request_path(options))
            }
            Self::AnalyticsProperties { options, .. } => {
                Some(analytics_properties::request_path(options))
            }
            Self::AnalyticsCompare { .. } => {
                Some(String::from("/api/telemetry/analytics/segments/compare"))
            }
            Self::AnalyticsPaths { .. } => Some(String::from("/api/telemetry/analytics/paths")),
            Self::AnalyticsFunnel { .. } => Some(String::from("/api/telemetry/analytics/funnel")),
            Self::AnalyticsRetention { .. } => {
                Some(String::from("/api/telemetry/analytics/retention"))
            }
            Self::AnalyticsLifecycle { .. } => {
                Some(String::from("/api/telemetry/analytics/lifecycle"))
            }
            Self::Set { target, .. } => Some(set_path(target)),
            Self::ProjectSetupSeen { project_id, .. } => {
                Some(format!("/api/projects/{project_id}/setup/seen"))
            }
            Self::ProjectArchive { project_id, .. } | Self::ProjectRename { project_id, .. } => {
                Some(format!("/api/projects/{project_id}"))
            }
            Self::McpGrants { .. } => Some(String::from("/api/mcp/grants?response_version=2")),
            Self::Operations { .. } => Some(String::from("/api/operations?response_version=1")),
            Self::Billing { tier, .. } => Some(String::from(if tier.is_some() {
                "/api/billing/checkout"
            } else {
                "/api/billing/portal"
            })),
            Self::McpRevoke { grant_id, .. } => Some(format!("/api/mcp/grants/{grant_id}")),
            Self::ProjectKeyRevoke {
                project_id, key_id, ..
            } => Some(format!("/api/projects/{project_id}/ingest-keys/{key_id}")),
            Self::ProjectArchivedList { .. } => {
                Some(String::from("/api/projects/archived?limit=100"))
            }
            Self::ProjectRestore { project_id, .. } => {
                Some(format!("/api/projects/{project_id}/restore"))
            }
            Self::ProjectKeyList { project_id, .. } => {
                Some(format!("/api/projects/{project_id}/ingest-keys"))
            }
            Self::ProjectFilters { project_id, .. } => {
                Some(format!("/api/projects/{project_id}/inbound-filters"))
            }
            Self::ProjectDeletion { .. } => Some(String::from("/api/support/tickets")),
            Self::ProjectRepositories { target, .. } => Some(String::from(match target {
                RepositorySetupTarget::Catalog => "/api/projects/repositories",
                RepositorySetupTarget::Discover(_) => {
                    "/api/projects/repositories/components/discover"
                }
            })),
            Self::ProjectIngestKeyCreate { options, .. } => {
                Some(format!("/api/projects/{}/ingest-keys", options.project_id))
            }
            Self::ProjectCreate { .. } | Self::Projects { .. } => {
                Some(String::from("/api/projects"))
            }
            Self::Support { target, .. } => Some(support::path(target)),
            Self::Help { .. }
            | Self::Login { .. }
            | Self::Logout { .. }
            | Self::Setup { .. }
            | Self::Status { .. }
            | Self::WhoAmI { .. }
            | Self::Doctor { .. }
            | Self::Usage { .. }
            | Self::Version { .. }
            | Self::InvestigateIssue { .. }
            | Self::NativeDebugArtifacts { .. }
            | Self::McpServe { .. }
            | Self::McpInstall { .. }
            | Self::Local { .. }
            | Self::Watch { .. } => None,
        }
    }
}

// Borrow the same output flag for inspection and for applying process defaults.
macro_rules! command_json {
    ($command:expr) => {
        match $command {
            Self::Help { json, .. }
            | Self::Login { json, .. }
            | Self::Logout { json }
            | Self::Status { json }
            | Self::WhoAmI { json }
            | Self::Doctor { json, .. }
            | Self::ProjectCreate { json, .. }
            | Self::ProjectIngestKeyCreate { json, .. }
            | Self::ProjectArchive { json, .. }
            | Self::ProjectDeletion { json, .. }
            | Self::ProjectRepositories { json, .. }
            | Self::Projects { json }
            | Self::Usage { json }
            | Self::McpGrants { json }
            | Self::McpInstall { json, .. }
            | Self::Operations { json, .. }
            | Self::Billing { json, .. }
            | Self::McpRevoke { json, .. }
            | Self::ProjectKeyRevoke { json, .. }
            | Self::ProjectKeyList { json, .. }
            | Self::ProjectRename { json, .. }
            | Self::ProjectFilters { json, .. }
            | Self::ProjectRestore { json, .. }
            | Self::ProjectArchivedList { json }
            | Self::Version { json }
            | Self::Read { json, .. }
            | Self::Watch { json, .. }
            | Self::Explain { json, .. }
            | Self::Deploy { json, .. }
            | Self::AnalyticsOverview { json, .. }
            | Self::AnalyticsProperties { json, .. }
            | Self::AnalyticsCompare { json, .. }
            | Self::AnalyticsPaths { json, .. }
            | Self::AnalyticsFunnel { json, .. }
            | Self::AnalyticsRetention { json, .. }
            | Self::AnalyticsLifecycle { json, .. }
            | Self::InvestigateIssue { json, .. }
            | Self::NativeDebugArtifacts { json, .. }
            | Self::Set { json, .. }
            | Self::ProjectSetupSeen { json, .. }
            | Self::Support { json, .. }
            | Self::Setup { json, .. }
            | Self::Local { json, .. } => Some(json),
            Self::McpServe { .. } => None,
        }
    };
}

impl Command {
    /// Returns whether command output should be JSON.
    #[must_use]
    pub const fn wants_json(&self) -> bool {
        matches!(command_json!(self), Some(true))
    }

    fn enable_json(&mut self) {
        if let Some(json) = command_json!(self) {
            *json = true;
        }
        if let Self::Login { open_browser, .. } = self {
            *open_browser = false;
        }
    }

    /// Returns the HTTP method for commands backed by a REST request.
    #[must_use]
    pub const fn http_method(&self) -> Option<HttpMethod> {
        match self {
            Self::Deploy { .. }
            | Self::Set {
                target:
                    SetTarget::IssueOwnership { .. }
                    | SetTarget::IssueRule { .. }
                    | SetTarget::LogRule { .. },
                ..
            }
            | Self::ProjectFilters {
                update: Some(_), ..
            } => Some(HttpMethod::Put),
            Self::ProjectCreate { .. }
            | Self::ProjectIngestKeyCreate { .. }
            | Self::ProjectRepositories {
                target: RepositorySetupTarget::Discover(_),
                ..
            }
            | Self::ProjectSetupSeen { .. }
            | Self::AnalyticsPaths { .. }
            | Self::AnalyticsCompare { .. }
            | Self::AnalyticsFunnel { .. }
            | Self::AnalyticsRetention { .. }
            | Self::AnalyticsLifecycle { .. }
            | Self::Support {
                target: SupportTarget::Create(_) | SupportTarget::ReplyContext(_),
                ..
            }
            | Self::Set {
                target: SetTarget::IssueBulk(_) | SetTarget::NotificationsRead,
                ..
            }
            | Self::ProjectDeletion { .. }
            | Self::ProjectRestore { .. }
            | Self::Billing { .. } => Some(HttpMethod::Post),
            Self::Support {
                target: SupportTarget::UpdateStatus { .. },
                ..
            }
            | Self::Set { .. }
            | Self::ProjectRename { .. } => Some(HttpMethod::Patch),
            Self::ProjectArchive { .. }
            | Self::McpRevoke { .. }
            | Self::ProjectKeyRevoke { .. } => Some(HttpMethod::Delete),
            Self::Projects { .. }
            | Self::McpGrants { .. }
            | Self::Operations { .. }
            | Self::ProjectKeyList { .. }
            | Self::ProjectFilters { update: None, .. }
            | Self::ProjectArchivedList { .. }
            | Self::ProjectRepositories {
                target: RepositorySetupTarget::Catalog,
                ..
            }
            | Self::Read { .. }
            | Self::Explain { .. }
            | Self::AnalyticsOverview { .. }
            | Self::AnalyticsProperties { .. }
            | Self::Support { .. } => Some(HttpMethod::Get),
            Self::Help { .. }
            | Self::Login { .. }
            | Self::Logout { .. }
            | Self::Setup { .. }
            | Self::Status { .. }
            | Self::WhoAmI { .. }
            | Self::Doctor { .. }
            | Self::Usage { .. }
            | Self::Version { .. }
            | Self::InvestigateIssue { .. }
            | Self::NativeDebugArtifacts { .. }
            | Self::McpServe { .. }
            | Self::McpInstall { .. }
            | Self::Local { .. }
            | Self::Watch { .. } => None,
        }
    }

    /// Returns JSON request body for mutation commands.
    #[must_use]
    pub fn request_body(&self) -> Option<serde_json::Value> {
        self.request_body_for_token(None)
    }

    /// Returns JSON request body for mutation commands with auth-aware defaults.
    #[must_use]
    fn request_body_for_token(&self, token: Option<&str>) -> Option<serde_json::Value> {
        match self {
            Self::ProjectFilters { update, .. } => update.as_ref().map(ProjectFiltersUpdate::body),
            Self::Set { target, .. } => set_request_body(target),
            Self::Deploy { options, .. } => serde_json::to_value(options).ok(),
            Self::AnalyticsPaths { options, .. } => Some(analytics_paths::request_body(options)),
            Self::AnalyticsCompare { options, .. } => {
                Some(analytics_segments::request_body(options))
            }
            Self::AnalyticsFunnel { options, .. } => Some(analytics_funnel::request_body(options)),
            Self::AnalyticsRetention { options, .. } => {
                Some(analytics_retention::request_body(options))
            }
            Self::AnalyticsLifecycle { options, .. } => {
                Some(analytics_lifecycle::request_body(options))
            }
            Self::ProjectSetupSeen { options, .. } => Some(project_setup_seen_body(options, token)),
            Self::ProjectCreate { options, .. } => Some(project_create_body(options)),
            Self::ProjectRepositories {
                target: RepositorySetupTarget::Discover(options),
                ..
            } => Some(serde_json::json!({
                "provider": options.provider.as_str(),
                "repository_id": options.repository_id,
            })),
            Self::ProjectIngestKeyCreate { options, .. } => {
                Some(project_ingest_key_create_body(options))
            }
            Self::ProjectDeletion { project_id, .. } => {
                Some(project_archive::deletion_body(project_id))
            }
            Self::Support {
                target: SupportTarget::Create(options),
                ..
            } => Some(support::create_body(options)),
            Self::Support {
                target: SupportTarget::ReplyContext(options),
                ..
            } => Some(support::context_body(options)),
            Self::Support {
                target: SupportTarget::UpdateStatus { status, .. },
                ..
            } => Some(serde_json::json!({"status": status.as_str()})),
            Self::Help { .. }
            | Self::Login { .. }
            | Self::Logout { .. }
            | Self::Setup { .. }
            | Self::Status { .. }
            | Self::WhoAmI { .. }
            | Self::Doctor { .. }
            | Self::ProjectArchive { .. }
            | Self::ProjectRepositories {
                target: RepositorySetupTarget::Catalog,
                ..
            }
            | Self::Projects { .. }
            | Self::Usage { .. }
            | Self::McpGrants { .. }
            | Self::McpServe { .. }
            | Self::McpInstall { .. }
            | Self::Local { .. }
            | Self::Operations { .. }
            | Self::Billing { .. }
            | Self::McpRevoke { .. }
            | Self::ProjectKeyRevoke { .. }
            | Self::ProjectKeyList { .. }
            | Self::ProjectRename { .. }
            | Self::ProjectRestore { .. }
            | Self::ProjectArchivedList { .. }
            | Self::Version { .. }
            | Self::Read { .. }
            | Self::Watch { .. }
            | Self::Explain { .. }
            | Self::AnalyticsOverview { .. }
            | Self::AnalyticsProperties { .. }
            | Self::InvestigateIssue { .. }
            | Self::NativeDebugArtifacts { .. }
            | Self::Support { .. } => None,
        }
    }

    /// Returns the idempotency key for support ticket creation and context replies.
    fn idempotency_key(&self) -> Option<String> {
        match self {
            Self::Support {
                target: SupportTarget::Create(options),
                ..
            } => Some(support::create_retry_key(options)),
            Self::Support {
                target: SupportTarget::ReplyContext(options),
                ..
            } => Some(options.retry_key.clone()),
            Self::Help { .. }
            | Self::Login { .. }
            | Self::Logout { .. }
            | Self::Setup { .. }
            | Self::Status { .. }
            | Self::WhoAmI { .. }
            | Self::Doctor { .. }
            | Self::Usage { .. }
            | Self::McpGrants { .. }
            | Self::McpServe { .. }
            | Self::McpInstall { .. }
            | Self::Local { .. }
            | Self::Operations { .. }
            | Self::Billing { .. }
            | Self::McpRevoke { .. }
            | Self::ProjectKeyRevoke { .. }
            | Self::ProjectKeyList { .. }
            | Self::ProjectRename { .. }
            | Self::ProjectFilters { .. }
            | Self::ProjectRestore { .. }
            | Self::ProjectArchivedList { .. }
            | Self::Version { .. }
            | Self::Read { .. }
            | Self::Watch { .. }
            | Self::Explain { .. }
            | Self::Deploy { .. }
            | Self::AnalyticsOverview { .. }
            | Self::AnalyticsProperties { .. }
            | Self::AnalyticsCompare { .. }
            | Self::AnalyticsPaths { .. }
            | Self::AnalyticsFunnel { .. }
            | Self::AnalyticsRetention { .. }
            | Self::AnalyticsLifecycle { .. }
            | Self::InvestigateIssue { .. }
            | Self::NativeDebugArtifacts { .. }
            | Self::Set { .. }
            | Self::ProjectSetupSeen { .. }
            | Self::ProjectCreate { .. }
            | Self::ProjectIngestKeyCreate { .. }
            | Self::ProjectArchive { .. }
            | Self::ProjectDeletion { .. }
            | Self::ProjectRepositories { .. }
            | Self::Projects { .. }
            | Self::Support { .. } => None,
        }
    }
}

/// HTTP method used by a CLI command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    /// GET request.
    Get,
    /// POST request.
    Post,
    /// PUT request.
    Put,
    /// PATCH request.
    Patch,
    /// DELETE request.
    Delete,
}

/// Builds the JSON request body of one `set` command.
fn set_request_body(target: &SetTarget) -> Option<serde_json::Value> {
    match target {
        SetTarget::IssueStatus { status, .. } => Some(serde_json::json!({ "status": status })),
        SetTarget::IssueArchive { archive, .. } => {
            Some(serde_json::json!({ "status": "archived", "archive": archive.body() }))
        }
        SetTarget::IssuePriority { priority, .. } => {
            Some(serde_json::json!({ "priority": priority }))
        }
        SetTarget::IssueAssignee { assignee, .. } => {
            Some(serde_json::json!({ "assignee": assignee }))
        }
        SetTarget::IssueBulk(options) => Some(issue_triage::request_body(options)),
        SetTarget::IssueOwnership { .. }
        | SetTarget::NotificationsRead
        | SetTarget::IssueRule { .. }
        | SetTarget::LogRule { .. } => issue_ownership::request_body(target),
    }
}

/// Builds the `setup/seen` request body without local setup state.
fn project_setup_seen_body(
    options: &ProjectSetupSeenOptions,
    token: Option<&str>,
) -> serde_json::Value {
    let mut body = serde_json::Map::new();
    if let Some(runtime) = options.runtime.as_ref() {
        drop(body.insert(
            "runtime".to_owned(),
            serde_json::Value::String(runtime.clone()),
        ));
    }
    if let Some(source) = setup_seen_source(options, token) {
        drop(body.insert("source".to_owned(), serde_json::Value::String(source)));
    }
    if let Some(environment) = options.environment.as_ref() {
        drop(body.insert(
            "environment".to_owned(),
            serde_json::Value::String(environment.clone()),
        ));
    }
    serde_json::Value::Object(body)
}

/// Builds the byte-stable project creation request surface.
pub(crate) fn project_create_body(options: &ProjectCreateOptions) -> serde_json::Value {
    let mut body = serde_json::Map::new();
    drop(body.insert(
        "name".to_owned(),
        serde_json::Value::String(options.name.clone()),
    ));
    if let Some(runtime) = options.runtime.as_ref() {
        drop(body.insert(
            "runtime".to_owned(),
            serde_json::Value::String(runtime.clone()),
        ));
    }
    if let Some(environment) = options.environment.as_ref() {
        drop(body.insert(
            "environment".to_owned(),
            serde_json::Value::String(environment.clone()),
        ));
    }
    if let Some(repository) = options.repository.as_ref() {
        drop(body.insert(
            "repository".to_owned(),
            serde_json::json!({
                "provider": repository.provider.as_str(),
                "id": repository.id,
                "discovery_id": repository.discovery_id,
                "component_ids": repository.component_ids,
            }),
        ));
    }
    drop(body.insert(
        "source".to_owned(),
        serde_json::Value::String(String::from("cli")),
    ));
    if let Some(kind) = options.kind.as_ref() {
        drop(body.insert(
            "ingest_key_kind".to_owned(),
            serde_json::Value::String(kind.clone()),
        ));
        drop(body.insert("response_version".to_owned(), 2.into()));
    }
    serde_json::Value::Object(body)
}

/// Builds the byte-stable existing-project ingest-key request surface.
fn project_ingest_key_create_body(options: &ProjectIngestKeyCreateOptions) -> serde_json::Value {
    serde_json::json!({
        "label": options.label,
        "kind": options.kind,
        "expires_at": null,
    })
}

/// Resolves setup source while preserving ingest-key identity derivation.
fn setup_seen_source(options: &ProjectSetupSeenOptions, token: Option<&str>) -> Option<String> {
    if token_is_project_ingest_key(token) {
        return None;
    }
    Some(options.source.as_deref().unwrap_or("cli").to_owned())
}

/// Executes a parsed command.
///
/// # Errors
///
/// Returns [`RuntimeError`] if output, browser launch, auth, or HTTP fails.
pub async fn execute_command<W: std::io::Write>(
    command: &Command,
    env: &CliEnvironment,
    output: &mut W,
) -> Result<(), RuntimeError> {
    match command {
        Command::Help { topic, json } => execute_help(*topic, *json, output),
        Command::Login {
            provider,
            open_browser,
            json,
        } => execute_login(env, *provider, *open_browser, *json, output).await,
        Command::Logout { json } => execute_logout(env, *json, output).await,
        Command::Setup { .. } => execute_setup(env, command, output).await,
        Command::Status { json } => execute_status(env, *json, output).await,
        Command::WhoAmI { json } => execute_whoami(env, *json, output).await,
        Command::Doctor { project_id, json } => {
            doctor::execute(env, project_id.as_str(), *json, output).await
        }
        Command::ProjectCreate { options, json } => {
            project_create::execute(env, options, *json, output).await
        }
        Command::ProjectIngestKeyCreate { options, json } => {
            project_create::execute_ingest_key_create(env, options, *json, output).await
        }
        Command::ProjectArchive { project_id, json } => {
            project_archive::execute(env, project_id.as_str(), *json, output).await
        }
        Command::ProjectDeletion { project_id, json } => {
            project_archive::execute_deletion(env, project_id.as_str(), *json, output).await
        }
        Command::Projects { json } => projects::execute(env, *json, output).await,
        Command::Usage { json } => usage::execute(env, *json, output).await,
        Command::McpGrants { json } => mcp_grants::execute_list(env, *json, output).await,
        Command::McpServe { options } => mcp_serve::execute(env, options, output).await,
        Command::McpInstall { options, json } => mcp_install::execute(env, options, *json, output),
        Command::Local { options, json } => local::execute(*options, *json, output).await,
        Command::Operations { .. } => operations::execute(env, command, output).await,
        Command::Billing { tier, json } => billing::execute(env, *tier, *json, output).await,
        Command::McpRevoke { grant_id, json } => {
            mcp_grants::execute_revoke(env, grant_id.as_str(), *json, output).await
        }
        Command::ProjectKeyRevoke {
            project_id,
            key_id,
            json,
        } => project_key_revoke::execute(env, project_id, key_id, *json, output).await,
        Command::ProjectArchivedList { json } => {
            project_manage::execute_archived_list(env, *json, output).await
        }
        Command::ProjectRestore { project_id, json } => {
            project_manage::execute_restore(env, project_id, *json, output).await
        }
        Command::ProjectKeyList { project_id, json } => {
            project_manage::execute_key_list(env, project_id, *json, output).await
        }
        Command::ProjectRename {
            project_id,
            name,
            json,
        } => project_manage::execute_rename(env, project_id, name, *json, output).await,
        Command::ProjectFilters { .. } => execute_filters(env, command, output).await,
        Command::Version { json } => execute_version(*json, output),
        Command::InvestigateIssue {
            issue_id,
            occurrence,
            json,
        } => investigate::execute(env, issue_id.as_str(), occurrence, *json, output).await,
        Command::Explain { target, json } => explain::execute(env, target, *json, output).await,
        Command::Deploy { options, json } => deployment::execute(env, options, *json, output).await,
        Command::AnalyticsOverview { .. }
        | Command::AnalyticsProperties { .. }
        | Command::AnalyticsCompare { .. }
        | Command::AnalyticsPaths { .. }
        | Command::AnalyticsFunnel { .. }
        | Command::AnalyticsRetention { .. }
        | Command::AnalyticsLifecycle { .. } => execute_analytics(command, env, output).await,
        Command::NativeDebugArtifacts { target, json } => {
            native_debug_artifacts::execute(env, target, *json, output).await
        }
        Command::Read { .. }
        | Command::Set { .. }
        | Command::ProjectRepositories { .. }
        | Command::ProjectSetupSeen { .. }
        | Command::Support { .. } => execute_http(command, env, output).await,
        Command::Watch {
            target,
            options,
            json,
        } => watch::execute(env, *target, options, *json, output).await,
    }
}

/// Dispatches product-analytics subcommands.
async fn execute_analytics<W: std::io::Write>(
    command: &Command,
    env: &CliEnvironment,
    output: &mut W,
) -> Result<(), RuntimeError> {
    if let Command::AnalyticsOverview { options, json } = command {
        analytics_overview::execute(env, options, *json, output).await
    } else if let Command::AnalyticsProperties { options, json } = command {
        analytics_properties::execute(env, options, *json, output).await
    } else if let Command::AnalyticsCompare { options, json } = command {
        analytics_segments::execute(env, options, *json, output).await
    } else if let Command::AnalyticsPaths { options, json } = command {
        analytics_paths::execute(env, options, *json, output).await
    } else if let Command::AnalyticsFunnel { options, json } = command {
        analytics_funnel::execute(env, options, *json, output).await
    } else if let Command::AnalyticsRetention { options, json } = command {
        analytics_retention::execute(env, options, *json, output).await
    } else if let Command::AnalyticsLifecycle { options, json } = command {
        analytics_lifecycle::execute(env, options, *json, output).await
    } else {
        Err(CliError::UnknownCommand.into())
    }
}

/// Emits CLI help.
fn execute_help<W: std::io::Write>(
    topic: HelpTopic,
    json: bool,
    output: &mut W,
) -> Result<(), RuntimeError> {
    let help = help::help_text(topic);
    if json {
        let body = serde_json::json!({
            "ok": true,
            "topic": topic.key(),
            "help": help,
        });
        writeln!(output, "{body}")?;
    } else {
        writeln!(output, "{help}")?;
    }
    Ok(())
}

/// Applies setup with `--yes`; otherwise prints the non-mutating plan.
async fn execute_setup<W: std::io::Write>(
    env: &CliEnvironment,
    command: &Command,
    output: &mut W,
) -> Result<(), RuntimeError> {
    let Command::Setup {
        auto,
        yes,
        json,
        mcp,
        project_id,
        sample_data,
    } = command.clone()
    else {
        return Err(CliError::UnknownCommand.into());
    };
    if yes {
        let options = setup::WizardOptions {
            yes,
            json,
            extras: setup::WizardExtras { mcp, sample_data },
            project_id,
        };
        return setup::run_wizard(env, &options, &mut std::io::empty(), output).await;
    }
    write_setup_plan(env.cwd.as_deref(), auto, yes, json, output)?;
    Ok(())
}

/// Executes commands backed by one HTTP request.
async fn execute_http<W: std::io::Write>(
    command: &Command,
    env: &CliEnvironment,
    output: &mut W,
) -> Result<(), RuntimeError> {
    let path = command.http_path().ok_or(CliError::UnknownCommand)?;
    let support_command = matches!(command, Command::Support { .. });
    let origin = http::normalized_origin(env.base_url.as_str()).ok_or_else(|| {
        if support_command {
            support_transport_error()
        } else {
            RuntimeError::Unavailable {
                message: "the configured API URL is invalid",
                next: "set LOGBREW_API_URL to an http or https API origin and retry",
            }
        }
    })?;
    let url = format!("{origin}{path}");
    let client = http::api_client()?;

    let response_result = send_authenticated_with_refresh(&client, env, |client, credential| {
        build_command_request(client, command, url.as_str(), credential)
    })
    .await;
    let (response, credential) = match response_result {
        Ok(response) => response,
        Err(RuntimeError::Http(_)) if support_command => return Err(support_transport_error()),
        Err(error) => return Err(error),
    };
    let status = response.status();
    let body = match http::bounded_body(response, 8 * 1024 * 1024).await {
        Ok(body) => body,
        Err(_) if support_command => return Err(support_transport_error()),
        Err(_) => {
            return Err(RuntimeError::Unavailable {
                message: "API response was invalid",
                next: "retry the command; if it repeats, report the public response contract",
            });
        }
    };

    if !status.is_success() {
        let body = if let Command::Support { target, .. } = command {
            support::safe_error_body(target, status.as_u16())
        } else if matches!(command, Command::ProjectRepositories { .. }) {
            return Err(repositories::validate_error(
                status.as_u16(),
                body.as_str(),
                &credential,
            )?);
        } else {
            credential.redact_response_body(body.as_str())
        };
        return Err(RuntimeError::Api {
            status: status.as_u16(),
            body,
            auth_source: credential.source(),
            auth_label: credential.label(),
        });
    }

    write_api_success(command, body.as_str(), output)?;
    Ok(())
}

/// Returns a fixed, path-free support transport failure.
const fn support_transport_error() -> RuntimeError {
    RuntimeError::Unavailable {
        message: "support request could not be completed",
        next: "check network connectivity and retry the support command",
    }
}

/// Builds one command request with the supplied credential.
fn build_command_request(
    client: &reqwest::Client,
    command: &Command,
    url: &str,
    credential: &AuthCredential,
) -> reqwest::RequestBuilder {
    let mut request = match command.http_method().unwrap_or(HttpMethod::Get) {
        HttpMethod::Get => client.get(url),
        HttpMethod::Post => client.post(url),
        HttpMethod::Put => client.put(url),
        HttpMethod::Patch => client.patch(url),
        HttpMethod::Delete => client.delete(url),
    }
    .bearer_auth(credential.token());
    if let Some(body) = command.request_body_for_token(Some(credential.token())) {
        request = request.json(&body);
    }
    if let Some(key) = command.idempotency_key() {
        request = request.header("Idempotency-Key", key);
    }
    request
}
