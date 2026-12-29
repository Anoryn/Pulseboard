use pulseboard_core::core::paths::regular_path;
use std::path::{Component, Path};
use std::process::Command;

/// Split a configured program and its arguments, preserving spaces in quoted paths.
fn split_command_line(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                chars.next();
                current.push('"');
            } else {
                in_quotes = !in_quotes;
            }
            in_token = true;
        } else if c.is_whitespace() && !in_quotes {
            if in_token {
                tokens.push(std::mem::take(&mut current));
                in_token = false;
            }
        } else {
            current.push(c);
            in_token = true;
        }
    }
    if in_quotes {
        return Vec::new();
    }
    if in_token {
        tokens.push(current);
    }
    tokens
}

#[cfg(windows)]
fn batch_command(program: &str, args: &[String], locator: &str) -> Option<Command> {
    use std::os::windows::process::CommandExt;

    // cmd.exe starts successfully even if the shim does not exist. Resolve a
    // bare shim via PATH first, so the Explorer fallback still works.
    let path = Path::new(program);
    let shim = if path.components().count() > 1 {
        path.to_owned()
    } else {
        std::env::split_paths(&std::env::var_os("PATH")?)
            .map(|dir| dir.join(path))
            .find(|file| file.is_file())?
    };
    if !shim.is_file() {
        return None;
    }
    let shim = regular_path(shim.canonicalize().ok()?.to_str()?);
    let mut command = Command::new("cmd.exe");
    // Keep values out of the command text. cmd expands each variable once,
    // preserving literal %TEMP% in its value. Disable AutoRun and delayed
    // expansion, and quote every substitution including the shim path.
    let mut line = String::from("/d /v:off /s /c \"");
    let values = std::iter::once(shim.as_str())
        .chain(args.iter().map(String::as_str))
        .chain(std::iter::once(locator));
    for (index, value) in values.enumerate() {
        if value.contains(['"', '\r', '\n', '\0']) {
            return None;
        }
        if index != 0 {
            line.push(' ');
        }
        if value.is_empty() {
            line.push_str("\"\"");
            continue;
        }
        let key = format!("PULSEBOARD_EDITOR_ARG_{index}");
        command.env(&key, value);
        line.push_str(&format!("\"%{key}%\""));
    }
    line.push('"');
    command.raw_arg(line);
    Some(command)
}

fn editor_command(command_line: &str, locator: &str) -> Option<Command> {
    let parts = split_command_line(command_line);
    let (program, args) = parts.split_first()?;
    if program.is_empty() {
        return None;
    }
    #[cfg(windows)]
    if Path::new(program)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
    {
        return batch_command(program, args, locator);
    }
    let mut command = Command::new(program);
    command.args(args).arg(locator);
    Some(command)
}

fn spawn_editor(command_line: &str, locator: &str) -> bool {
    let Some(mut cmd) = editor_command(command_line, locator) else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().is_ok()
}

pub fn reveal_in_explorer(path: &str) -> Result<(), String> {
    let target = std::fs::canonicalize(path).map_err(|e| format!("路径不存在: {e}"))?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let path = regular_path(&target.to_string_lossy());
        let mut command = Command::new("explorer.exe");
        if target.is_dir() {
            command.arg(path);
        } else {
            // Explorer expects literal quotes around the file after the comma.
            // This is a canonical Windows filename, which cannot contain '"'.
            command.raw_arg(format!("/select,\"{path}\""));
        }
        command
            .spawn()
            .map_err(|e| format!("无法打开资源管理器: {e}"))?;
    }
    #[cfg(not(windows))]
    Command::new("xdg-open")
        .arg(if target.is_file() {
            target.parent().unwrap_or(&target)
        } else {
            &target
        })
        .spawn()
        .map_err(|e| format!("无法打开文件位置: {e}"))?;
    Ok(())
}

fn resolve_todo(project_path: &str, file: &str) -> Result<String, String> {
    let root = Path::new(project_path);
    if !root.is_dir() {
        return Err(format!("项目目录不存在: {project_path}"));
    }
    let rel = Path::new(file);
    let safe_rel = !file.trim().is_empty()
        && !file.contains(':')
        && !rel.is_absolute()
        && rel
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if !safe_rel {
        return Err(format!("非法的相对文件路径: {file}"));
    }
    let root_canon = std::fs::canonicalize(root).map_err(|e| format!("无法解析项目目录: {e}"))?;
    let abs = std::fs::canonicalize(root_canon.join(rel))
        .map_err(|e| format!("目标文件不存在或无法访问: {e}"))?;
    if !abs.starts_with(&root_canon) || !abs.is_file() {
        return Err(format!("目标文件不在项目目录内或不是文件: {file}"));
    }
    Ok(regular_path(&abs.to_string_lossy()))
}

pub fn open_todo(project_path: &str, file: &str, line: usize) -> Result<(), String> {
    let path = resolve_todo(project_path, file)?;
    let locator = format!("{path}:{line}");
    if let Ok(editor) = std::env::var("PULSEBOARD_EDITOR") {
        if spawn_editor(editor.trim(), &locator) {
            return Ok(());
        }
    }
    #[cfg(windows)]
    for candidate in ["code -g", "code.cmd -g"] {
        if spawn_editor(candidate, &locator) {
            return Ok(());
        }
    }
    reveal_in_explorer(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_command_line_handles_quotes_and_args() {
        assert_eq!(
            split_command_line(r#""C:\Program Files\VS Code\Code.exe" -g --wait"#),
            vec![
                r"C:\Program Files\VS Code\Code.exe".to_string(),
                "-g".to_string(),
                "--wait".to_string(),
            ]
        );
        assert_eq!(
            split_command_line(r#"C:\tools\editor.exe --flag="a b""#),
            vec![r"C:\tools\editor.exe".to_string(), "--flag=a b".to_string(),]
        );
        assert_eq!(
            split_command_line(r#"  "code.cmd" -g  "#),
            vec!["code.cmd", "-g"]
        );
        assert!(split_command_line("   ").is_empty());
        assert!(split_command_line("\"unclosed").is_empty());
    }

    #[test]
    fn todo_target_stays_inside_project_and_preserves_special_characters() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let file = "备注 & %TEMP%!.ts";
        std::fs::write(dir.path().join(file), "").unwrap();
        assert!(resolve_todo(root, file).unwrap().ends_with(file));
        for invalid in ["", "../outside", ".", "a:b", "/absolute", "absent"] {
            assert!(resolve_todo(root, invalid).is_err(), "{invalid}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn batch_editor_receives_literal_arguments() {
        use std::os::windows::process::CommandExt;
        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("shim %TEMP% & !.cmd");
        std::fs::write(&shim, "@echo off\r\necho \"%~1\"\r\necho \"%~2\"\r\n").unwrap();
        let config = format!("\"{}\" \"a & b\"", shim.display());
        let locator = r"C:\project %TEMP% & !x! (test) ^\file.ts:42";
        let output = editor_command(&config, locator)
            .unwrap()
            .creation_flags(0x0800_0000)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("\"a & b\"\r\n\"{locator}\"\r\n")
        );
        for invalid in ["a\"b", "a\rb", "a\nb"] {
            assert!(editor_command(&config, invalid).is_none());
        }
        assert!(editor_command(r#""nonexistent-pulseboard-shim.cmd""#, locator).is_none());
    }
}
