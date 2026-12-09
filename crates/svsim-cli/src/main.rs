//! `svsim` コマンド (plan.md §7)。svsim-driver の薄い包み。
//!
//! M1a (M1-T7): `preprocess` と `parse`。`run`/`elab`/`mir` は M1-T18 で足す (今は使い方の誤り)。
//!
//! オプションは VCS の綴り (`-f`、`+incdir+` 等) を含むので、汎用の引数解析器ではなく
//! [`svsim_driver::options::parse_args`] で読む。終了コードは plan.md §7.2
//! (0 = 正常、1 = コンパイルエラー、2 = 使い方の誤り、3 = 実行時エラー)。

#![forbid(unsafe_code)]

use std::io::Write;
use std::process::ExitCode;

use svsim_driver::options::process_env;
use svsim_driver::{CommandOutput, parse_args, parse_command, preprocess_command};

const USAGE: &str = "\
usage: svsim <command> [options] <files>...

commands:
  preprocess   print the preprocessed source (--trace-includes: show the include search)
  parse        check the syntax (--dump-cst: print the concrete syntax tree)
  run, elab, mir   (not implemented yet; M1b)

options (VCS spelling):
  -f <file> / -F <file>        filelist (-F: paths relative to the filelist's directory)
  +incdir+<dir>[+<dir>...]     +define+<NAME>[=<val>][+...]
  -v <file> / -y <dir> / +libext+<ext>[+...]
  -top <name>   -timescale=<u>/<p>   -sverilog   -l <logfile>
  +systemverilogext+<ext>   +verilog2001ext+<ext>
options (sv-sim):
  --diag-format human|json   --jobs <n> (-j <n>, -j=<n>)   --max-errors <n> (default 1000)   --fuel <n>
  --vcd <file>   --max-delta <n>   --max-call-depth <n>   --max-frame-words <n>
  --sched-order fifo|reverse|shuffle:<seed>
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = run(&args);
    let _ = std::io::stdout().write_all(out.stdout.as_bytes());
    let _ = std::io::stderr().write_all(out.stderr.as_bytes());
    ExitCode::from(out.exit_code)
}

fn usage_error(msg: &str) -> CommandOutput {
    CommandOutput {
        stdout: String::new(),
        stderr: format!("svsim: error: {msg}\n\n{USAGE}"),
        exit_code: 2,
    }
}

/// 引数 (プログラム名を除く) を処理して、出力と終了コードを返す。
fn run(args: &[String]) -> CommandOutput {
    let Some(cmd) = args.first() else {
        return usage_error("no command given");
    };
    match cmd.as_str() {
        "-h" | "--help" | "help" => {
            return CommandOutput {
                stdout: USAGE.to_string(),
                ..CommandOutput::default()
            };
        }
        "-V" | "--version" => {
            return CommandOutput {
                stdout: format!("svsim {}\n", env!("CARGO_PKG_VERSION")),
                ..CommandOutput::default()
            };
        }
        _ => {}
    }
    let rest = &args[1..];
    let parsed = match parse_args(rest, &process_env) {
        Ok(p) => p,
        Err(e) => return usage_error(&e.0),
    };
    if parsed.options.help {
        // `svsim parse --help` 等: 使い方を出して終了コード 0
        return CommandOutput {
            stdout: USAGE.to_string(),
            ..CommandOutput::default()
        };
    }
    let out = match cmd.as_str() {
        "preprocess" => preprocess_command(&parsed),
        "parse" => parse_command(&parsed),
        "run" | "elab" | "mir" => {
            return usage_error(&format!(
                "command `{cmd}` is not implemented yet (M1b, M1-T18)"
            ));
        }
        _ => return usage_error(&format!("unknown command `{cmd}`")),
    };
    if let Some(log) = &parsed.options.log_file {
        // -l: 出力と診断をログファイルにも書く (VCS の -l と同じ用途)
        let mut text = out.stdout.clone();
        text.push_str(&out.stderr);
        if let Err(e) = std::fs::write(log, text) {
            let mut out = out;
            out.stderr.push_str(&format!(
                "svsim: error: cannot write log file {}: {e}\n",
                log.display()
            ));
            out.exit_code = out.exit_code.max(1);
            return out;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn usage_errors_exit_2() {
        assert_eq!(run(&[]).exit_code, 2);
        assert_eq!(run(&s(&["frobnicate"])).exit_code, 2);
        assert_eq!(run(&s(&["parse", "--bogus"])).exit_code, 2);
        assert_eq!(run(&s(&["run", "a.v"])).exit_code, 2);
        // ファイルが無い (plan.md §7.2)
        assert_eq!(run(&s(&["parse", "/nonexistent/a.v"])).exit_code, 2);
        assert_eq!(run(&s(&["parse"])).exit_code, 2);
    }

    #[test]
    fn help_and_version() {
        let h = run(&s(&["--help"]));
        assert_eq!(h.exit_code, 0);
        assert!(h.stdout.contains("preprocess"));
        assert!(run(&s(&["--version"])).stdout.starts_with("svsim "));
        // m-6: サブコマンドの後の --help も使い方を出して 0
        for c in ["parse", "preprocess"] {
            let h = run(&s(&[c, "--help"]));
            assert_eq!(h.exit_code, 0);
            assert!(h.stdout.starts_with("usage: svsim"), "{}", h.stdout);
        }
    }
}
