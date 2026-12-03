//! Opening a config file in the user's editor at a given line (`o`).
//!
//! Editor choice: `$VISUAL`, then `$EDITOR`, then `vi`. The variable may hold
//! arguments (`code -w`, `emacs -nw`). The line is passed in the form each
//! editor understands; GUI editors get their "wait" flag so sshhelm reloads the
//! config only after the file is closed.

use std::path::Path;
use std::process::{Command, Stdio};

/// Program and arguments to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorCommand {
    pub program: String,
    pub args: Vec<String>,
}

/// Picks the editor from the given `$VISUAL` / `$EDITOR` values (empty = unset).
pub fn editor_command(
    visual: Option<&str>,
    editor: Option<&str>,
    file: &Path,
    line: usize,
) -> EditorCommand {
    let chosen = [visual, editor]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|v| !v.is_empty())
        .unwrap_or("vi");
    let mut words = chosen.split_whitespace().map(str::to_string);
    let program = words.next().unwrap_or_else(|| "vi".to_string());
    let mut args: Vec<String> = words.collect();

    let name = Path::new(&program)
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let file = file.display().to_string();
    let has = |args: &[String], flags: &[&str]| args.iter().any(|a| flags.contains(&a.as_str()));

    match name.as_str() {
        // VS Code family: `-g file:line`, needs --wait to block.
        "code" | "code-insiders" | "codium" | "cursor" | "windsurf" => {
            if !has(&args, &["-w", "--wait"]) {
                args.push("--wait".into());
            }
            if line > 0 {
                args.push("-g".into());
                args.push(format!("{file}:{line}"));
            } else {
                args.push(file);
            }
        }
        // `file:line` style.
        "subl" | "zed" | "hx" | "helix" => {
            if name == "subl" && !has(&args, &["-w", "--wait"]) {
                args.push("--wait".into());
            }
            if name == "zed" && !has(&args, &["--wait"]) {
                args.push("--wait".into());
            }
            args.push(if line > 0 {
                format!("{file}:{line}")
            } else {
                file
            });
        }
        // vi, vim, nvim, nano, emacs, micro, kak, joe, mg... accept `+line file`.
        _ => {
            if line > 0 {
                args.push(format!("+{line}"));
            }
            args.push(file);
        }
    }
    EditorCommand { program, args }
}

/// Runs the editor from the environment in the current terminal and waits for it.
pub fn open_in_editor(file: &Path, line: usize) -> Result<(), String> {
    let visual = std::env::var("VISUAL").ok();
    let editor = std::env::var("EDITOR").ok();
    let cmd = editor_command(visual.as_deref(), editor.as_deref(), file, line);
    tracing::info!(program = %cmd.program, args = ?cmd.args, "open editor");
    let status = Command::new(&cmd.program)
        .args(&cmd.args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(|e| format!("cannot start editor '{}': {e}", cmd.program))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("editor '{}' exited with {status}", cmd.program))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(visual: Option<&str>, editor: Option<&str>, line: usize) -> (String, Vec<String>) {
        let c = editor_command(visual, editor, Path::new("/h/.ssh/conf.d/a.conf"), line);
        (c.program, c.args)
    }

    #[test]
    fn order_visual_editor_vi() {
        assert_eq!(cmd(Some("nvim"), Some("nano"), 3).0, "nvim");
        assert_eq!(cmd(None, Some("nano"), 3).0, "nano");
        assert_eq!(cmd(Some("  "), Some("nano"), 3).0, "nano");
        assert_eq!(cmd(None, None, 3).0, "vi");
        assert_eq!(cmd(Some(""), Some(""), 3).0, "vi");
    }

    #[test]
    fn line_argument_per_editor() {
        assert_eq!(cmd(None, None, 14).1, ["+14", "/h/.ssh/conf.d/a.conf"]);
        assert_eq!(
            cmd(Some("emacs -nw"), None, 2).1,
            ["-nw", "+2", "/h/.ssh/conf.d/a.conf"]
        );
        assert_eq!(
            cmd(Some("code"), None, 7).1,
            ["--wait", "-g", "/h/.ssh/conf.d/a.conf:7"]
        );
        assert_eq!(
            cmd(Some("/usr/local/bin/code -w"), None, 7).1,
            ["-w", "-g", "/h/.ssh/conf.d/a.conf:7"]
        );
        assert_eq!(cmd(Some("hx"), None, 5).1, ["/h/.ssh/conf.d/a.conf:5"]);
        assert_eq!(
            cmd(Some("subl"), None, 5).1,
            ["--wait", "/h/.ssh/conf.d/a.conf:5"]
        );
        assert_eq!(cmd(Some("vim"), None, 0).1, ["/h/.ssh/conf.d/a.conf"]);
    }
}
