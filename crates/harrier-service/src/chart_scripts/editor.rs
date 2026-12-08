//! Opening a chart script's file in the user's own editor.

use std::path::Path;
use std::process::{Command, Stdio};

use crate::{Result, ServiceError};

/// Quotes a word for a POSIX shell.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Quotes text for AppleScript.
fn applescript_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', r"\\").replace('"', "\\\""))
}

/// The command that opens `file`. A `template` (the editor setting) runs
/// in the user's login shell, so it finds what their terminal finds, with
/// `{file}` and `{line}` filled in. An empty one opens `$VISUAL` or
/// `$EDITOR` in a new Terminal window on macOS, and the file's default app
/// elsewhere.
pub fn editor_command(template: &str, file: &Path, line: Option<u32>, shell: &str) -> Vec<String> {
    let quoted = shell_quote(&file.display().to_string());
    if template.trim().is_empty() {
        if cfg!(target_os = "macos") {
            let run = format!("exec ${{VISUAL:-${{EDITOR:-vi}}}} {quoted}");
            return vec![
                "osascript".into(),
                "-e".into(),
                format!(
                    "tell application \"Terminal\" to do script {}",
                    applescript_string(&run)
                ),
                "-e".into(),
                "tell application \"Terminal\" to activate".into(),
            ];
        }
        return vec!["xdg-open".into(), file.display().to_string()];
    }
    let run = template
        .replace("{file}", &quoted)
        .replace("{line}", &line.unwrap_or(1).to_string());
    vec![shell.into(), "-lc".into(), run]
}

/// Starts the editor and returns at once.
pub fn open(template: &str, file: &Path, line: Option<u32>) -> Result<()> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let argv = editor_command(template, file, line, &shell);
    let mut child = Command::new(&argv[0])
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| ServiceError::Invalid(format!("opening the editor ({}): {e}", argv[0])))?;
    // Reap it whenever the editor (or the launcher) exits.
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_commands() {
        let file = Path::new("/My Charts/it's.js");
        assert_eq!(
            editor_command("kitty nvim +{line} {file}", file, Some(12), "/bin/zsh"),
            vec![
                "/bin/zsh".to_string(),
                "-lc".into(),
                r"kitty nvim +12 '/My Charts/it'\''s.js'".into()
            ]
        );
        let default = editor_command("  ", file, None, "/bin/zsh");
        if cfg!(target_os = "macos") {
            assert_eq!(default[0], "osascript");
            assert!(
                default[2].contains(r#"exec ${VISUAL:-${EDITOR:-vi}} '/My Charts/it'\\''s.js'"#)
            );
        } else {
            assert_eq!(default, vec!["xdg-open", "/My Charts/it's.js"]);
        }
    }
}
