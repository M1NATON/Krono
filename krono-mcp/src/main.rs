#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod protocol;
mod tools;

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use krono_core::mcp_policy::McpPolicy;
use tools::VaultSandbox;

struct CliArgs {
    vault: PathBuf,
    allow_dirs: Vec<String>,
    allow_all: bool,
    allow_write: bool,
}

fn print_usage() {
    eprintln!(
        "Usage: krono-mcp [mcp] --vault <path> [--allow-dir <rel_dir>]... [--allow-all] [--allow-write]"
    );
    eprintln!("Options:");
    eprintln!("  --vault <path>        Path to the Krono vault directory (required)");
    eprintln!("  --allow-dir <dir>     Allow access to a relative subfolder (repeatable)");
    eprintln!(
        "  --allow-all           Allow access to the entire vault (except .md.enc/.krono/.git)"
    );
    eprintln!("  --allow-write         Enable the `append` write tool (disabled by default)");
    eprintln!("  -h, --help            Print this help message");
}

fn parse_args() -> Result<CliArgs, i32> {
    parse_args_from(std::env::args().skip(1))
}

fn parse_args_from<I, S>(iter: I) -> Result<CliArgs, i32>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut args: Vec<String> = iter.into_iter().map(Into::into).collect();
    if args.first().map(String::as_str) == Some("mcp") {
        args.remove(0);
    }

    let mut vault: Option<PathBuf> = None;
    let mut allow_dirs = Vec::new();
    let mut allow_all = false;
    let mut allow_write = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_usage();
                return Err(0);
            }
            "--vault" => {
                i += 1;
                let Some(val) = args.get(i) else {
                    eprintln!("krono-mcp: missing value for --vault");
                    return Err(2);
                };
                vault = Some(PathBuf::from(val));
            }
            "--allow-dir" => {
                i += 1;
                let Some(val) = args.get(i) else {
                    eprintln!("krono-mcp: missing value for --allow-dir");
                    return Err(2);
                };
                allow_dirs.push(val.clone());
            }
            "--allow-all" => {
                allow_all = true;
            }
            "--allow-write" => {
                allow_write = true;
            }
            other => {
                eprintln!("krono-mcp: unknown argument '{other}'");
                print_usage();
                return Err(2);
            }
        }
        i += 1;
    }

    let Some(vault) = vault else {
        eprintln!("krono-mcp: --vault <path> is required");
        print_usage();
        return Err(2);
    };

    Ok(CliArgs {
        vault,
        allow_dirs,
        allow_all,
        allow_write,
    })
}

const MAX_STDIN_LINE_BYTES: usize = 4 * 1024 * 1024;

fn read_bounded_line(reader: &mut impl BufRead, max_bytes: usize) -> io::Result<Option<String>> {
    let mut buf = Vec::new();
    let mut oversized = false;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if buf.is_empty() && !oversized {
                return Ok(None);
            }
            break;
        }
        if let Some(nl_pos) = available.iter().position(|&b| b == b'\n') {
            let chunk = &available[..nl_pos];
            if !oversized && buf.len() + chunk.len() <= max_bytes {
                buf.extend_from_slice(chunk);
            } else {
                oversized = true;
                buf.clear();
            }
            reader.consume(nl_pos + 1);
            break;
        }
        if !oversized && buf.len() + available.len() <= max_bytes {
            buf.extend_from_slice(available);
        } else {
            oversized = true;
            buf.clear();
        }
        let len = available.len();
        reader.consume(len);
    }

    if oversized {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("stdin line exceeds {max_bytes} byte limit"),
        ));
    }
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    String::from_utf8(buf)
        .map(Some)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

fn main() {
    let cli = match parse_args() {
        Ok(c) => c,
        Err(code) => std::process::exit(code),
    };

    let policy = match McpPolicy::new(&cli.allow_dirs, cli.allow_all, cli.allow_write) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("krono-mcp: invalid policy: {e}");
            std::process::exit(2);
        }
    };

    let sandbox = match VaultSandbox::new(cli.vault.clone(), policy) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("krono-mcp: failed to open vault: {e}");
            std::process::exit(1);
        }
    };

    eprintln!(
        "krono-mcp ready (vault={}, allow_all={}, allow_dirs={:?}, allow_write={})",
        cli.vault.display(),
        sandbox.policy().allow_all(),
        sandbox.policy().allowed_dirs(),
        sandbox.policy().allow_write()
    );

    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    run_stdio_loop(&mut reader, &mut out, &sandbox, MAX_STDIN_LINE_BYTES);
}

fn run_stdio_loop(
    reader: &mut impl BufRead,
    out: &mut impl Write,
    sandbox: &VaultSandbox,
    max_line_bytes: usize,
) {
    loop {
        let line = match read_bounded_line(reader, max_line_bytes) {
            Ok(Some(l)) => l,
            Ok(None) => break,
            Err(e) => {
                eprintln!("krono-mcp: stdin read error: {e}");
                if e.kind() == io::ErrorKind::InvalidData {
                    continue;
                }
                break;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(resp) = protocol::handle_json_line(&line, sandbox) {
            if let Err(e) = writeln!(out, "{resp}").and_then(|_| out.flush()) {
                eprintln!("krono-mcp: stdout write error: {e}");
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_bounded_line_reads_normal_and_rejects_oversized() {
        let input = b"hello\r\n0123456789abcdef\nnext\n";
        let mut cursor = io::Cursor::new(&input[..]);

        assert_eq!(
            read_bounded_line(&mut cursor, 10).unwrap().as_deref(),
            Some("hello")
        );
        let err = read_bounded_line(&mut cursor, 10).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            read_bounded_line(&mut cursor, 10).unwrap().as_deref(),
            Some("next")
        );
        assert_eq!(read_bounded_line(&mut cursor, 10).unwrap(), None);
    }

    #[test]
    fn parse_args_accepts_minimal_and_full_flags() {
        let min = parse_args_from(["--vault", "/tmp/vault"]).unwrap();
        assert_eq!(min.vault, PathBuf::from("/tmp/vault"));
        assert!(min.allow_dirs.is_empty());
        assert!(!min.allow_all);
        assert!(!min.allow_write);

        let full = parse_args_from([
            "mcp",
            "--vault",
            "/v",
            "--allow-dir",
            "notes",
            "--allow-dir",
            "daily",
            "--allow-all",
            "--allow-write",
        ])
        .unwrap();
        assert_eq!(full.vault, PathBuf::from("/v"));
        assert_eq!(full.allow_dirs, vec!["notes", "daily"]);
        assert!(full.allow_all);
        assert!(full.allow_write);
    }

    #[test]
    fn parse_args_handles_help_and_errors() {
        assert_eq!(parse_args_from(["-h"]).err(), Some(0));
        assert_eq!(parse_args_from(["--help"]).err(), Some(0));
        assert_eq!(parse_args_from(Vec::<&str>::new()).err(), Some(2));
        assert_eq!(parse_args_from(["--vault"]).err(), Some(2));
        assert_eq!(
            parse_args_from(["--vault", "/v", "--allow-dir"]).err(),
            Some(2)
        );
        assert_eq!(
            parse_args_from(["--vault", "/v", "--unknown"]).err(),
            Some(2)
        );
    }

    #[test]
    fn read_bounded_line_edge_cases() {
        let mut empty = io::Cursor::new(b"");
        assert_eq!(read_bounded_line(&mut empty, 16).unwrap(), None);

        let mut no_nl = io::Cursor::new(b"abc");
        assert_eq!(
            read_bounded_line(&mut no_nl, 3).unwrap().as_deref(),
            Some("abc")
        );
        assert_eq!(read_bounded_line(&mut no_nl, 3).unwrap(), None);

        let mut exact_and_over = io::Cursor::new(b"1234\n12345\n");
        assert_eq!(
            read_bounded_line(&mut exact_and_over, 4)
                .unwrap()
                .as_deref(),
            Some("1234")
        );
        let err = read_bounded_line(&mut exact_and_over, 4).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert_eq!(read_bounded_line(&mut exact_and_over, 4).unwrap(), None);

        let mut over_eof = io::Cursor::new(b"12345");
        assert_eq!(
            read_bounded_line(&mut over_eof, 4).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );

        let mut bad_utf8 = io::Cursor::new(&[0xff, 0xfe, b'\n']);
        assert_eq!(
            read_bounded_line(&mut bad_utf8, 16).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn run_stdio_loop_processes_requests_skips_blanks_and_recovers_from_oversized_line() {
        let unique = format!(
            "krono_mcp_main_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&dir).unwrap();

        let policy = McpPolicy::new(&[], true, false).unwrap();
        let sandbox = VaultSandbox::new(dir.clone(), policy).unwrap();

        let oversized = "x".repeat(200);
        let input = format!(
            "\n\
             {{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}}\n\
             {{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}}\n\
             {oversized}\n\
             {{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"initialize\"}}\n\
             not json\n"
        );

        let mut reader = io::Cursor::new(input.into_bytes());
        let mut out = Vec::new();
        run_stdio_loop(&mut reader, &mut out, &sandbox, 128);

        let _ = std::fs::remove_dir_all(&dir);

        let out_str = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = out_str.lines().collect();
        assert_eq!(lines.len(), 3, "unexpected output: {out_str}");

        let r1: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(r1["id"], 1);
        assert!(r1.get("result").is_some());

        let r2: serde_json::Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(r2["id"], 2);
        assert!(r2["result"].get("protocolVersion").is_some());

        let r3: serde_json::Value = serde_json::from_str(lines[2]).unwrap();
        assert_eq!(r3["error"]["code"], -32700);
    }
}
