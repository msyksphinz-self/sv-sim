//! `svsim` コマンド (plan.md §7)。svsim-driver の薄い包み。
//!
//! M1a (M1-T7): `preprocess` と `parse`。M1b (M1-T18): `elab`、`mir`、`run`。
//!
//! `run` はコンパイルの診断を先に標準エラー出力に出し、シミュレーションの出力は流しながら標準出力に書く
//! ([`svsim_driver::simulate::ConsoleSink`])。`-l <logfile>` はどのコマンドでも、標準出力と標準エラー
//! 出力に書く内容をログファイルにも書く。ログファイルを開けない・書けないときは `DR0011` を出し、
//! 終了コードを 2 以上にする (コマンドに依らず同じ。実行時エラーの 3 はそのまま。M1-T18-fix m-3)。
//!
//! オプションは VCS の綴り (`-f`、`+incdir+` 等) を含むので、汎用の引数解析器ではなく
//! [`svsim_driver::options::parse_args`] で読む。終了コードは plan.md §7.2
//! (0 = 正常、1 = コンパイルエラー、2 = 使い方の誤り、3 = 実行時エラー)。

#![forbid(unsafe_code)]

use std::io::Write;
use std::process::ExitCode;

use svsim_driver::options::{ParsedArgs, process_env};
use svsim_driver::output::render_log_error;
use svsim_driver::simulate::{ConsoleSink, VcdSettings, sim_options, simulate_owned};
use svsim_driver::{
    CommandOutput, compile_for_run, elab_command, mir_command, parse_args, parse_command,
    preprocess_command, run_exit_code,
};

const USAGE: &str = "\
usage: svsim <command> [options] <files>...

commands:
  preprocess   print the preprocessed source (--trace-includes: show the include search)
  parse        check the syntax (--dump-cst: print the concrete syntax tree)
  elab         elaborate the design (--dump-hier: print the instance tree)
  mir          generate MIR (--dump: print the MIR)
  run          compile and simulate (+<plusarg> ... are passed to $test$plusargs/$value$plusargs)

options (VCS spelling):
  -f <file> / -F <file>        filelist (-F: paths relative to the filelist's directory)
  +incdir+<dir>[+<dir>...]     +define+<NAME>[=<val>][+...]
  -v <file> / -y <dir> / +libext+<ext>[+...]
  -top <name>   -timescale=<u>/<p>   -sverilog   -l <logfile>
  +mindelays | +typdelays | +maxdelays   (same as --delays; the last one wins)
  +systemverilogext+<ext>   +verilog2001ext+<ext>
options (sv-sim):
  --diag-format human|json   --jobs <n> (-j <n>, -j=<n>)   --max-errors <n> (default 1000)
  --fuel <n> (run/elab/mir: simulation fuel)   --frontend-fuel <n> (preprocessor/parser fuel)
  --vcd <file>   --vcd-date   --max-delta <n>   --max-call-depth <n>   --max-frame-words <n>
  --sched-order fifo|reverse|shuffle:<seed>   --lint
  --delays min|typ|max         which value of min:typ:max expressions to use (default typ)

exit status: 0 ok, 1 compile error, 2 usage error, 3 runtime error
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("run") {
        return ExitCode::from(run_streaming(&args[1..]));
    }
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
        "elab" => elab_command(&parsed),
        "mir" => mir_command(&parsed),
        "run" => svsim_driver::run_command(&parsed),
        _ => return usage_error(&format!("unknown command `{cmd}`")),
    };
    if let Some(log) = &parsed.options.log_file {
        // -l: 出力と診断をログファイルにも書く (VCS の -l と同じ用途)
        let mut text = out.stdout.clone();
        text.push_str(&out.stderr);
        if let Err(e) = std::fs::write(log, text) {
            let mut out = out;
            out.stderr
                .push_str(&log_error_text(&parsed, log, &e.to_string()));
            out.exit_code = out.exit_code.max(2);
            return out;
        }
    }
    out
}

/// ログファイルの誤りの診断 (`DR0011`。`--diag-format` に従う)。
fn log_error_text(parsed: &ParsedArgs, path: &std::path::Path, err: &str) -> String {
    render_log_error(path, err, parsed.options.diag_format)
}

/// `svsim run` (プロセスの標準出力・標準エラー出力に流しながら書く)。終了コードを返す。
fn run_streaming(rest: &[String]) -> u8 {
    let parsed = match parse_args(rest, &process_env) {
        Ok(p) => p,
        Err(e) => return emit(&usage_error(&e.0), None),
    };
    if parsed.options.help {
        return emit(
            &CommandOutput {
                stdout: USAGE.to_string(),
                ..CommandOutput::default()
            },
            None,
        );
    }
    let mut log = match open_log(&parsed) {
        Ok(f) => f,
        Err(o) => return emit(&o, None),
    };
    let (compiled, rep) = compile_for_run(&parsed);
    let mut log_err = None;
    emit_logged(&rep, &mut log, &mut log_err);
    let mut code = match compiled {
        None => rep.exit_code,
        Some(c) => {
            let sink = ConsoleSink::new(log.take(), parsed.options.diag_format);
            let handle = sink.log_error();
            let r = simulate_owned(
                c,
                sim_options(&parsed.options),
                VcdSettings::from_options(&parsed.options),
                Box::new(sink),
            );
            if log_err.is_none() {
                log_err = handle.lock().unwrap_or_else(|p| p.into_inner()).clone();
            }
            r.map_or(1, |r| run_exit_code(&r))
        }
    };
    if let (Some(e), Some(p)) = (log_err, &parsed.options.log_file) {
        let _ = std::io::stderr().write_all(log_error_text(&parsed, p, &e).as_bytes());
        code = code.max(2);
    }
    code
}

/// `-l` のログファイルを開く (空にする)。開けなければ `DR0011` で終了コード 2 の出力。
fn open_log(parsed: &ParsedArgs) -> Result<Option<std::fs::File>, CommandOutput> {
    let Some(p) = &parsed.options.log_file else {
        return Ok(None);
    };
    std::fs::File::create(p)
        .map(Some)
        .map_err(|e| CommandOutput {
            stdout: String::new(),
            stderr: log_error_text(parsed, p, &e.to_string()),
            exit_code: 2,
        })
}

/// 出力を書き、終了コードを返す。
fn emit(out: &CommandOutput, log: Option<&mut std::fs::File>) -> u8 {
    let mut log = log.and_then(|f| f.try_clone().ok());
    let mut err = None;
    emit_logged(out, &mut log, &mut err);
    out.exit_code
}

/// 出力を書き、ログファイルにも書く (書けなければ `err` に残してログを閉じる)。
fn emit_logged(out: &CommandOutput, log: &mut Option<std::fs::File>, err: &mut Option<String>) {
    let _ = std::io::stdout().write_all(out.stdout.as_bytes());
    let _ = std::io::stderr().write_all(out.stderr.as_bytes());
    if let Some(f) = log {
        let r = f
            .write_all(out.stdout.as_bytes())
            .and_then(|()| f.write_all(out.stderr.as_bytes()));
        if let Err(e) = r {
            err.get_or_insert_with(|| e.to_string());
            *log = None;
        }
    }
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
        // 入力ファイルが無い (run/elab/mir も同じ)
        for c in ["run", "elab", "mir"] {
            assert_eq!(run(&s(&[c, "/nonexistent/a.v"])).exit_code, 2, "{c}");
            assert_eq!(run(&s(&[c])).exit_code, 2, "{c}");
        }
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
        for c in ["parse", "preprocess", "elab", "mir", "run"] {
            let h = run(&s(&[c, "--help"]));
            assert_eq!(h.exit_code, 0);
            assert!(h.stdout.starts_with("usage: svsim"), "{}", h.stdout);
        }
    }
}
