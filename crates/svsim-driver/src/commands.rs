//! サブコマンドの本体 (plan.md §3.6、§7.1)。cli は引数を渡して結果を書き出すだけにする。
//!
//! - `svsim preprocess [オプション] <ファイル>... [--trace-includes]`: プリプロセスの結果のテキスト
//!   ([`svsim_preproc::render_text`]) を入力ファイルの順に標準出力に出す。`--trace-includes` の記録は
//!   標準エラー出力に出す。
//! - `svsim parse [オプション] <ファイル>... [--dump-cst]`: 構文の検査。`--dump-cst` なら CST
//!   ([`svsim_syntax::cst::SyntaxTree::dump`]) をファイルごとに `;; file: <名前>` の行の後に出す。
//!
//! - `svsim elab [オプション] <ファイル>... [--dump-hier]`: エラボまで。`--dump-hier` ならインスタンスの木
//!   ([`render_hierarchy`]) を出す。
//! - `svsim mir [オプション] <ファイル>... [--dump]`: MIR 生成まで。`--dump` なら MIR のテキスト
//!   ([`svsim_mir::print_design`]) を出す。
//! - `svsim run [オプション] <ファイル>... [+plusarg ...]`: コンパイルして実行する。CLI は
//!   [`compile_for_run`] でコンパイルの診断を先に出してから [`crate::simulate::simulate`] で実行する
//!   (シミュレーションの出力は流しながら書く)。[`run_command`] は両方をまとめて行い、出力をメモリに
//!   溜める (テスト・コーパス用)。
//!
//! 診断は標準エラー出力 (`--diag-format`)。終了コードは plan.md §7.2 (0 = 正常、1 = コンパイルエラー、
//! 2 = 使い方の誤り、3 = 実行時エラー)。

use svsim_common::diag::Severity;
use svsim_common::source::SourceMap;
use svsim_preproc::{render_include_trace, render_text};

use svsim_common::intern::Interner;
use svsim_elab::ElabDesign;
use svsim_runtime::MemorySink;

use crate::compile::{CompileConfig, CompileOutput, CompileStage, compile};
use crate::frontend::{FrontStage, FrontendConfig, FrontendOutput, exit_code_of, run_frontend};
use crate::options::ParsedArgs;
use crate::output::render_diagnostics;
use crate::simulate::{SimRun, VcdSettings, render_rt_diag, sim_options, simulate_owned};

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
    let cfg = FrontendConfig::from_options_front(&args.options);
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
    let cfg = FrontendConfig::from_options_front(&args.options);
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

/// コンパイルの診断を出力用にまとめる (オプションの診断を先頭に)。
fn compile_report(args: &ParsedArgs, out: &CompileOutput, stdout: String) -> CommandOutput {
    let mut diags = args.diags.clone();
    diags.extend(out.diags.iter().cloned());
    CommandOutput {
        stdout,
        stderr: render_diagnostics(
            &out.sm,
            &diags,
            args.options.diag_format,
            args.options.max_errors,
        ),
        exit_code: exit_code_of(&diags),
    }
}

/// `svsim elab`。
pub fn elab_command(args: &ParsedArgs) -> CommandOutput {
    if let Some(o) = option_errors(args) {
        return o;
    }
    let out = compile(
        &CompileConfig::from_options(&args.options),
        CompileStage::Elaborate,
    );
    let mut stdout = String::new();
    if args.options.dump_hier
        && let Some(e) = &out.elab
    {
        stdout = render_hierarchy(e, &out.interner);
    }
    compile_report(args, &out, stdout)
}

/// `svsim mir`。
pub fn mir_command(args: &ParsedArgs) -> CommandOutput {
    if let Some(o) = option_errors(args) {
        return o;
    }
    let out = compile(
        &CompileConfig::from_options(&args.options),
        CompileStage::Mir,
    );
    let mut stdout = String::new();
    if args.options.dump
        && let Some(g) = &out.mir
    {
        stdout = svsim_mir::print_design(&g.design, Some(&out.interner));
    }
    compile_report(args, &out, stdout)
}

/// `svsim run` の前半: コンパイルして、診断 (と終了コード) を返す。コンパイルできたら
/// `Some(CompileOutput)` (`CompileOutput::mir` がある)。エラーなら `None` で、`CommandOutput` の
/// 終了コードは 1 か 2。
pub fn compile_for_run(args: &ParsedArgs) -> (Option<CompileOutput>, CommandOutput) {
    if let Some(o) = option_errors(args) {
        return (None, o);
    }
    if let Some(o) = vcd_conflict(args) {
        return (None, o);
    }
    let out = compile(
        &CompileConfig::from_options(&args.options),
        CompileStage::Mir,
    );
    let mut rep = compile_report(args, &out, String::new());
    if rep.exit_code != 0 {
        return (None, rep);
    }
    if out.mir.is_none() {
        // エラー診断が無いのに MIR が無いことは無いはずだが、念のため実行しない
        rep.exit_code = 1;
        return (None, rep);
    }
    (Some(out), rep)
}

/// `--vcd` のファイルが入力ファイル (`-v` を含む) と同じなら使い方の誤り (`DR0013`、終了コード 2)。
/// VCD で入力を上書きしないため。
fn vcd_conflict(args: &ParsedArgs) -> Option<CommandOutput> {
    let vcd = args.options.vcd.as_ref()?;
    let same = |a: &std::path::Path, b: &std::path::Path| {
        a == b
            || matches!(
                (std::fs::canonicalize(a), std::fs::canonicalize(b)),
                (Ok(x), Ok(y)) if x == y
            )
    };
    let o = &args.options;
    let hit = o.files.iter().chain(&o.lib_files).find(|f| same(f, vcd))?;
    let d = svsim_common::diag::Diagnostic::error(format!(
        "--vcd {} is also an input file; refusing to overwrite it",
        hit.display()
    ))
    .with_code(crate::codes::DR0013);
    Some(CommandOutput {
        stdout: String::new(),
        stderr: render_diagnostics(&SourceMap::new(), &[d], o.diag_format, o.max_errors),
        exit_code: 2,
    })
}

/// 実行の終了コード (plan.md §7.2): 実行時エラーは 3、それ以外 (`$finish`、事象が無くなった、
/// バッチの `$stop`) は 0。`$finish(n)` の n は使わない (§20.2)。
pub fn run_exit_code(r: &SimRun) -> u8 {
    if r.result.exit_code == 0 { 0 } else { 3 }
}

/// `svsim run` (出力をメモリに溜める版。テスト・コーパス用)。シミュレーションの標準出力は
/// `stdout` に、コンパイルの診断と実行時の診断は `stderr` に入る。VCD は [`VcdSettings::from_options`]
/// (ファイルに書く)。
pub fn run_command(args: &ParsedArgs) -> CommandOutput {
    let (c, mut rep) = compile_for_run(args);
    let Some(c) = c else {
        return rep;
    };
    let sink = MemorySink::new();
    let run = simulate_owned(
        c,
        sim_options(&args.options),
        VcdSettings::from_options(&args.options),
        Box::new(sink.clone()),
    );
    rep.stdout.push_str(&sink.stdout_string());
    for d in sink.diags() {
        rep.stderr
            .push_str(&render_rt_diag(&d, args.options.diag_format));
    }
    if let Some(r) = run {
        rep.exit_code = run_exit_code(&r);
    }
    rep
}

/// インスタンスの木の表示 (`svsim elab --dump-hier`)。1 行に 1 インスタンス、前順 (DFS)、
/// 深さ 1 段ごとに空白 2 個で字下げし、`<階層名> (<モジュール名>)`。
pub fn render_hierarchy(e: &ElabDesign, names: &Interner) -> String {
    let mut s = String::new();
    for inst in e.insts.iter() {
        let m = &e.hir.modules[e.specs[inst.spec].module];
        for _ in 0..inst.depth {
            s.push_str("  ");
        }
        s.push_str(&inst.hier_name);
        s.push_str(" (");
        s.push_str(names.resolve(m.name));
        s.push_str(")\n");
    }
    s
}
