use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

pub fn format_document(
    path: Option<&Path>,
    text: &str,
    _tab_size: usize,
) -> Result<Option<String>, String> {
    let Some(p) = path else {
        return Ok(None);
    };
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "rs" => run_stdin_formatter("rustfmt", &["--edition", "2024"], p.parent(), text),
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "css" | "html" | "md" => {
            let p_str = p.to_string_lossy().to_string();
            if let Some(out) = run_stdin_formatter(
                "biome",
                &["format", "--stdin-file-path", &p_str],
                p.parent(),
                text,
            )? {
                return Ok(Some(out));
            }
            #[cfg(target_os = "windows")]
            let prettier_cmd = "prettier.cmd";
            #[cfg(not(target_os = "windows"))]
            let prettier_cmd = "prettier";
            run_stdin_formatter(
                prettier_cmd,
                &["--stdin-filepath", &p_str],
                p.parent(),
                text,
            )
        }
        "json" => {
            let p_str = p.to_string_lossy().to_string();
            if let Some(out) = run_stdin_formatter(
                "biome",
                &["format", "--stdin-file-path", &p_str],
                p.parent(),
                text,
            )? {
                return Ok(Some(out));
            }
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(text)
                && let Ok(mut pretty) = serde_json::to_string_pretty(&val)
            {
                pretty.push('\n');
                return Ok(Some(pretty));
            }
            Ok(None)
        }
        "py" => {
            let p_str = p.to_string_lossy().to_string();
            run_stdin_formatter("ruff", &["format", "--stdin-filename", &p_str, "-"], p.parent(), text)
        }
        "go" => run_stdin_formatter("gofmt", &[], p.parent(), text),
        _ => Ok(None),
    }
}

fn run_stdin_formatter(
    program: &str,
    args: &[&str],
    cwd: Option<&Path>,
    input: &str,
) -> Result<Option<String>, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {}", program, e)),
    };

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("{}: {}", program, e))?;
    if output.status.success() {
        let formatted = String::from_utf8_lossy(&output.stdout).to_string();
        if formatted.is_empty() && !input.trim().is_empty() {
            Ok(None)
        } else {
            Ok(Some(formatted))
        }
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatter_handles_none_path_and_unsupported_extensions() {
        assert_eq!(format_document(None, "hello", 2), Ok(None));
        assert_eq!(
            format_document(Some(Path::new("notes.txt")), "hello", 2),
            Ok(None)
        );
    }

    #[test]
    fn formatter_handles_valid_and_invalid_json() {
        let valid = format_document(Some(Path::new("data.json")), r#"{"a":1,"b":[2]}"#, 2)
            .unwrap()
            .unwrap();
        assert!(valid.contains('\n'));
        assert_eq!(
            format_document(Some(Path::new("bad.json")), "{broken", 2),
            Ok(None)
        );
    }
}
