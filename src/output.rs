//! Process defaults for commands that support JSON output.

const AGENT_MARKERS: &[&str] = &[
    "CLAUDECODE",
    "CODEX_CI",
    "CURSOR_AGENT",
    "GEMINI_CLI",
    "OPENCODE",
    "OPENCODE_CLIENT",
];

pub(super) struct ProcessOutput {
    pub(super) agent: bool,
    pub(super) json: bool,
}

impl ProcessOutput {
    pub(super) fn resolve(terminal: bool, env: impl Fn(&str) -> Option<String>) -> Self {
        let agent = !terminal
            && AGENT_MARKERS.iter().any(|name| {
                env(name).is_some_and(|value| {
                    !matches!(
                        value.trim().to_ascii_lowercase().as_str(),
                        "" | "0" | "false" | "no" | "off"
                    )
                })
            });
        let json = match env("LOGBREW_OUTPUT").as_deref() {
            Some("json") => true,
            Some("text") => false,
            _ => agent,
        };
        Self { agent, json }
    }
}

#[cfg(test)]
mod tests {
    use super::ProcessOutput;

    #[test]
    fn terminal_and_inactive_markers_preserve_text() {
        for value in ["", "  ", "0", "False", " NO ", "off"] {
            let output = ProcessOutput::resolve(false, |_| Some(value.to_owned()));
            assert!(!output.agent && !output.json);
        }
        for (preference, json) in [
            (None, false),
            (Some("json"), true),
            (Some("invalid"), false),
        ] {
            let output = ProcessOutput::resolve(true, |name| {
                match name {
                    "LOGBREW_OUTPUT" => preference,
                    "CLAUDECODE" => Some("1"),
                    _ => None,
                }
                .map(str::to_owned)
            });
            assert!(!output.agent);
            assert_eq!(output.json, json);
        }
    }
}
