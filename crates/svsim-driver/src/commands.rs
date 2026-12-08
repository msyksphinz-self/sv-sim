//! サブコマンドの本体 (plan.md §3.6、§7.1)。cli は引数を渡して結果を書き出すだけにする。
//!
//! - `svsim preprocess [オプション] <ファイル>... [--trace-includes]`: プリプロセスの結果のテキスト
//!   ([`svsim_preproc::render_text`]) を入力ファイルの順に標準出力に出す。`--trace-includes` の記録は
//!   標準エラー出力に出す。
//! - `svsim parse [オプション] <ファイル>... [--dump-cst]`: 構文の検査。`--dump-cst` なら CST
//!   ([`svsim_syntax::cst::SyntaxTree::dump`]) をファイルごとに `;; file: <名前>` の行の後に出す。
//!
//! 診断は標準エラー出力 (`--diag-format`)。終了コードは plan.md §7.2 (0 / 1 / 2)。

use svsim_common::diag::Severity;
use svsim_common::source::SourceMap;
use svsim_preproc::{render_include_trace, render_text};

use crate::frontend::{FrontStage, FrontendConfig, FrontendOutput, exit_code_of, run_frontend};
use crate::options::ParsedArgs;
use crate::output::render_diagnostics;

/// サブコマンドの結果。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct CommandOutput {
    /// 標準出力に書く内容。
    pub stdout: String,
    /// 標準エラー出力に書く内容 (診断など)。
    pub stderr: String,
    /// 終了コード (plan.md §7.2)。
    pub exit_code: u8,
}

/// オプションの診断にエラーがあれば、それだけを出して終える (コンパイルしない)。
fn option_errors(args: &ParsedArgs) -> Option<CommandOutput> {
    if !args.diags.iter().any(|d| d.severity == Severity::Error) {
        return None;
    }
    let sm = SourceMap::new();
    Some(CommandOutput {
        stdout: String::new(),
        stderr: render_diagnostics(
            &sm,
            &args.diags,
            args.options.diag_format,
            args.options.max_errors,
        ),
        exit_code: exit_code_of(&args.diags),
    })
}

fn finish(args: &ParsedArgs, out: &FrontendOutput, stdout: String, pre: String) -> CommandOutput {
    let mut diags = args.diags.clone();
    diags.extend(out.diags.iter().cloned());
    let mut stderr = pre;
    stderr.push_str(&render_diagnostics(
        &out.sm,
        &diags,
        args.options.diag_format,
        args.options.max_errors,
    ));
    CommandOutput {
        stdout,
        stderr,
        exit_code: exit_code_of(&diags),
    }
}

/// `svsim preprocess`。
pub fn preprocess_command(args: &ParsedArgs) -> CommandOutput {
    if let Some(o) = option_errors(args) {
        return o;
    }
    let cfg = FrontendConfig::from_options(&args.options);
    let out = run_frontend(&cfg, FrontStage::Preprocess);
    let mut stdout = String::new();
    let mut trace = String::new();
    for pf in &out.files {
        stdout.push_str(&render_text(&out.sm, pf));
        if args.options.trace_includes {
            trace.push_str(&render_include_trace(&out.sm, pf));
        }
    }
    finish(args, &out, stdout, trace)
}

/// `svsim parse`。
pub fn parse_command(args: &ParsedArgs) -> CommandOutput {
    if let Some(o) = option_errors(args) {
        return o;
    }
    let cfg = FrontendConfig::from_options(&args.options);
    let out = run_frontend(&cfg, FrontStage::Parse);
    let mut stdout = String::new();
    if args.options.dump_cst {
        for t in &out.trees {
            stdout.push_str(";; file: ");
            stdout.push_str(&out.sm.file(t.file).display_name());
            stdout.push('\n');
            stdout.push_str(&t.dump(t.root_id(), Some(&out.sm)));
        }
    }
    finish(args, &out, stdout, String::new())
}
