//! Direct command-line invocation support. Arguments are split into argv
//! without invoking a shell. The child inherits the managed host environment,
//! while stdin is closed so workflow commands cannot consume CLI/MCP input.
use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
};

pub(super) fn execute(invocation: &V, stream: bool) -> Result<V> {
    let name = invocation["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("command-line invocation requires a non-empty name")?;
    let params = &invocation["parameters"];
    let raw_args = string_value(params.get("args")).unwrap_or_default();
    let command_line = if raw_args.trim().is_empty() {
        name.to_owned()
    } else {
        format!("{name} {raw_args}")
    };
    if stream {
        print!(
            "<wrapped_exec>\n<commandline>{}</commandline>\n<exectionstream>\n",
            escape_xml(&command_line)
        );
        let _ = std::io::stdout().flush();
    }
    let result = execute_inner(name, params, &raw_args, stream);
    if stream {
        println!("</exectionstream>\n</wrapped_exec>");
        let _ = std::io::stdout().flush();
    }
    result
}

fn execute_inner(name: &str, params: &V, raw_args: &str, stream: bool) -> Result<V> {
    let args = split_arguments(raw_args).map_err(|error| {
        format!("Process '{name}' could not be started: invalid arguments: {error}")
    })?;
    let working_directory = string_value(params.get("workingDirectory"))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let mut command = Command::new(name);
    command
        .args(args)
        .current_dir(working_directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("Process '{name}' could not be started: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or("process stdout pipe was unavailable")?;
    let stderr = child
        .stderr
        .take()
        .ok_or("process stderr pipe was unavailable")?;
    let (tx, rx) = mpsc::channel::<(&'static str, std::io::Result<String>)>();
    let stdout_thread = read_lines(stdout, "stdout", tx.clone());
    let stderr_thread = read_lines(stderr, "stderr", tx.clone());
    drop(tx);
    let mut stdout_text = String::new();
    let mut stderr_text = String::new();
    let mut stdout_seen = false;
    let mut stderr_seen = false;
    let mut stream_error = None;
    for (kind, line) in rx {
        match line {
            Ok(line) => {
                let (target, seen) = if kind == "stdout" {
                    (&mut stdout_text, &mut stdout_seen)
                } else {
                    (&mut stderr_text, &mut stderr_seen)
                };
                if *seen {
                    target.push_str(if cfg!(windows) { "\r\n" } else { "\n" });
                }
                target.push_str(&line);
                *seen = true;
                if stream {
                    println!("{}", escape_xml(&format!("[{kind}] {line}")));
                    let _ = std::io::stdout().flush();
                }
            }
            Err(error) => stream_error = Some(error),
        }
    }
    let status = child.wait()?;
    for join in [stdout_thread, stderr_thread] {
        if join.join().is_err() {
            return Err("process output reader panicked".into());
        }
    }
    if let Some(error) = stream_error {
        return Err(format!("Process '{name}' output could not be read: {error}").into());
    }
    if !status.success() {
        #[cfg(unix)]
        use std::os::unix::process::ExitStatusExt;
        let code = status
            .code()
            .or_else(|| {
                #[cfg(unix)]
                {
                    status.signal().map(|signal| 128 + signal)
                }
                #[cfg(not(unix))]
                {
                    None
                }
            })
            .map_or_else(|| "unknown".to_owned(), |code| code.to_string());
        let stderr = if stream {
            stderr_text.trim_end()
        } else {
            stderr_text.trim()
        };
        return Err(format!("Process '{name}' failed with exit code {code}: {stderr}").into());
    }
    Ok(json!(stdout_text.trim_end()))
}

fn read_lines<R: std::io::Read + Send + 'static>(
    reader: R,
    kind: &'static str,
    tx: mpsc::Sender<(&'static str, std::io::Result<String>)>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        loop {
            let mut bytes = Vec::new();
            match reader.read_until(b'\n', &mut bytes) {
                Ok(0) => break,
                Ok(_) => {
                    if bytes.last() == Some(&b'\n') {
                        bytes.pop();
                    }
                    if bytes.last() == Some(&b'\r') {
                        bytes.pop();
                    }
                    if tx
                        .send((kind, Ok(String::from_utf8_lossy(&bytes).into_owned())))
                        .is_err()
                    {
                        break;
                    }
                }
                Err(error) => {
                    let _ = tx.send((kind, Err(error)));
                    break;
                }
            }
        }
    })
}

fn string_value(value: Option<&V>) -> Option<String> {
    value.map(|value| match value {
        V::Null => String::new(),
        V::String(text) => text.clone(),
        V::Number(number) => number.to_string(),
        V::Bool(boolean) => {
            if *boolean {
                "True".to_owned()
            } else {
                "False".to_owned()
            }
        }
        other => other.to_string(),
    })
}

/// Split the managed `Arguments` string into argv with quote/backslash support.
/// Metacharacters have no special meaning because no shell is started.
fn split_arguments(input: &str) -> std::result::Result<Vec<String>, &'static str> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut started = false;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            let mut count = 1usize;
            while chars.peek() == Some(&'\\') {
                chars.next();
                count += 1;
            }
            if chars.peek() == Some(&'"') {
                chars.next();
                current.extend(std::iter::repeat_n('\\', count / 2));
                if count % 2 == 1 {
                    current.push('"');
                } else if quoted && chars.peek() == Some(&'"') {
                    current.push('"');
                    chars.next();
                } else {
                    quoted = !quoted;
                }
            } else {
                current.extend(std::iter::repeat_n('\\', count));
            }
            started = true;
            continue;
        }
        match ch {
            '"' if quoted && chars.peek() == Some(&'"') => {
                current.push('"');
                chars.next();
                started = true;
            }
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    args.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        args.push(current);
    }
    Ok(args)
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argument_parser_preserves_quoted_words_and_does_not_expand_shell_syntax() {
        assert_eq!(
            split_arguments(r#"--name "two words" $HOME a|b"#).unwrap(),
            ["--name", "two words", "$HOME", "a|b"]
        );
        assert_eq!(
            split_arguments("\"unfinished value").unwrap(),
            ["unfinished value"]
        );
    }

    #[test]
    fn executes_direct_child_with_args_and_working_directory() {
        let current_exe = std::env::current_exe().unwrap();
        let cwd = std::env::temp_dir();
        let invocation =
            json!({"name":current_exe,"parameters":{"args":"--list","workingDirectory":cwd}});
        let result = execute(&invocation, false).unwrap();
        assert!(result.as_str().unwrap().contains("process::tests::"));
    }

    #[cfg(unix)]
    #[test]
    fn nonzero_exit_returns_managed_style_error_with_stderr() {
        let invocation =
            json!({"name":"/bin/sh","parameters":{"args":r#"-c "printf error >&2; exit 7""#}});
        let error = execute(&invocation, false).unwrap_err().to_string();
        assert!(error.contains("failed with exit code 7"));
        assert!(error.contains("error"));
    }
}
