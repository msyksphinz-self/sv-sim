//! コーパスの段階の runner と部分集合の規則 (M1 plan.md §8.1、§8.3、§8.4。M1-T7、M1-T18)。
//!
//! # runner (M1 plan.md §8.1)
//! - **Preprocess**: svsim-driver のフロントエンドをプリプロセスまで実行する。
//! - **Parse**: プリプロセス + パース (プリプロセスもやり直す。段階ごとに独立に実行するため)。
//! - **Elaborate**: + sema、エラボ、MIR 生成 ([`svsim_driver::compile`]。M1-T18)。トップは `:top_module:`
//!   ([`TestCase::top`]) があればそれ、無ければ規則どおり (どこからもインスタンス化されないモジュール全部)。
//! - **Simulate**: + 実行 ([`svsim_driver::simulate::simulate`]。M1-T18)。燃料 [`SIM_FUEL`] と最大時刻
//!   [`SIM_MAX_TIME`] の上限付き。plusargs はケースの `meta["plusargs"]` (空白区切り。ivtest のアダプタが
//!   付ける) を渡す。VCD は書かない (書き出し先を設定しない)。
//!
//! どの runner も [`pipeline`] の中では最初の段階 (Preprocess) が [`SkipMarked`] に包まれていて、UVM の
//! ケース (`Skipped { reason: "uvm library not available" }`) とアダプタが `Skipped` の印を付けたケース
//! (ivtest の SV のケース等) は実行しない (パイプラインは `Pass` 以外で止まるので、最初の段階で足りる)。
//!
//! コンパイルの結果の決め方 ([`outcome_of_diags`]):
//! 1. 燃料切れ ([`TIMEOUT_CODES`]: `PP0007`、`SY0006`、`SM0110` (定数関数の燃料)、`EL0003` (インスタンス数の
//!    燃料)) があれば `Timeout` (壁時計は使わない。結果は実行環境の速さに依らない)。
//! 2. エラー診断が無ければ `Pass`。
//! 3. 最初のエラー診断 (発行順で最初のもの。[`FrontendOutput::first_emitted_error`]) が `UN` のコードなら
//!    `Unsupported { feature }`、
//!    それ以外は `Fail { category: <コード>, message: <その診断 1 行> }`。
//!
//! 実行の結果の決め方 ([`sim_outcome`]):
//! 1. 燃料切れ (`RT0001`) と最大時刻への到達は `Timeout`。
//! 2. 実行時エラーは、コードが `UN` なら `Unsupported`、それ以外は `Fail { category: <コード> }`。
//! 3. 正常に終わったら (`$finish`、`$stop`、事象が無くなった)、出力の `:assert:` の行を評価する
//!    ([`check_asserts`]、§8.4)。すべて真なら `Pass`、偽があれば `Fail { category: "assert-failed" }`、
//!    評価できない形があれば `Fail { category: "assert-unparsable" }`。**`:assert:` の行が 1 つも無ければ
//!    `Pass`** (実行時エラーが無いことだけで判定する。sv-tests の runner も `:assert:` の無いログを失敗に
//!    しない)。
//!
//! - driver の panic は `catch_unwind` で捕まえて `Fail { category: "panic" }` にする。
//! - ファイルはチェックアウトの外に出ないことを検査してから読む (driver とプリプロセッサの読み込みのフックに
//!   [`CheckoutGuard`] を渡す。M1 plan.md §8.6)。入力ファイルの拒否は `DR0007`、include したファイルの
//!   拒否は `PP0016` (include のファイルが読めない) になる。チェックアウト自体が無ければ
//!   `Fail { category: "checkout-missing" }`。
//! - メッセージの中のチェックアウトのパスは取り除く (結果がキャッシュの場所に依らないように)。
//! - `include "..."` の探索の (1) カレントディレクトリは、チェックアウトのディレクトリにする
//!   (プロセスの作業ディレクトリに依らないように)。
//!
//! # `:assert:` の評価器 (M1 plan.md §8.4)
//! sv-tests は `:assert:` の後ろを Python の `eval` で評価するが、ここでは `eval` を使わず、小さな評価器
//! ([`eval_assert`]) で `True`/`False`、整数 (符号 `+`/`-` 付きも)、`== != < <= > >=` (Python と同じく連鎖
//! できる: `1 < 2 < 3`)、`and`/`or`/`not`、括弧だけを受け付ける。意味は Python と同じ (`True == 1`、
//! `and`/`or` は被演算子の値を返す、`not` は比較より優先順位が低い)。それ以外の形 (名前、文字列、
//! 呼び出し、`x` の入った値) は評価できない。
//!
//! # 部分集合 `m1` (M1 plan.md §8.3)
//! ケースのファイルを 1800-2023 のキーワード表で字句解析し、(a) 1364-2005 に無いキーワード、
//! (b) SystemVerilog にしか無い演算子・区切り ([`SV_ONLY_PUNCTS`] と、キャスト `'(` 等の単独の `'`)、
//! (c) `'0 '1 'x 'z` のどれも含まないケース。UVM のケースは除く。注釈・文字列の中は字句解析で除かれる。
//! マクロの本体は字句として読む (指令の処理はしない)。

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;

use svsim_common::diag::{DiagSink, Diagnostic};
use svsim_common::source::{FileOrigin, SourceMap};
use svsim_corpus::Error;
use svsim_corpus::discover::{SkipMarked, TestCase};
use svsim_corpus::paths::CheckoutGuard;
use svsim_corpus::stage::{Pipeline, RunEnv, Stage, StageOutcome, StageRunner, is_uvm};
use svsim_corpus::subset::SubsetRule;
use svsim_driver::compile::{CompileConfig, CompileOutput, CompileStage, compile};
use svsim_driver::frontend::{FrontStage, FrontendConfig, FrontendOutput, run_frontend};
use svsim_driver::output::one_line;
use svsim_driver::simulate::{SimRun, VcdSettings, simulate};
use svsim_preproc::{PreprocOptions, ReadHook};
use svsim_runtime::{ExitReason, MemorySink, RuntimeError, SimOptions, SimTime};
use svsim_syntax::keywords::KeywordVersion;
use svsim_syntax::lexer::lex_file;
use svsim_syntax::token::{Punct, TokenKind};

/// M1 の runner (Preprocess、Parse、Elaborate、Simulate) を登録したパイプライン。最初の段階は
/// [`SkipMarked`] で包む (UVM とアダプタの `Skipped` の印。モジュールの doc)。
pub fn pipeline() -> Pipeline {
    let mut p = Pipeline::new();
    p.register(Box::new(SkipMarked::new(Box::new(FrontendRunner {
        stage: Stage::Preprocess,
    }))));
    p.register(Box::new(FrontendRunner {
        stage: Stage::Parse,
    }));
    p.register(Box::new(CompileRunner));
    p.register(Box::new(SimulateRunner));
    p
}

/// フロントエンドの段階の runner。
pub struct FrontendRunner {
    /// 担当する段階 (`Preprocess` か `Parse`)。
    pub stage: Stage,
}

impl StageRunner for FrontendRunner {
    fn stage(&self) -> Stage {
        self.stage
    }

    fn run(&self, case: &TestCase, env: &RunEnv) -> StageOutcome {
        let upto = match self.stage {
            Stage::Preprocess => FrontStage::Preprocess,
            _ => FrontStage::Parse,
        };
        let cfg = match config_for(case, env) {
            Ok(c) => c,
            Err(e) => return checkout_missing(&e, env),
        };
        match catch_unwind(AssertUnwindSafe(|| run_frontend(&cfg, upto))) {
            Ok(out) => outcome_of(&out, env),
            Err(p) => panic_outcome(&*p),
        }
    }
}

/// Elaborate の runner (sema、エラボ、MIR 生成。M1-T18)。
pub struct CompileRunner;

impl StageRunner for CompileRunner {
    fn stage(&self) -> Stage {
        Stage::Elaborate
    }

    fn run(&self, case: &TestCase, env: &RunEnv) -> StageOutcome {
        let cfg = match compile_config_for(case, env) {
            Ok(c) => c,
            Err(e) => return checkout_missing(&e, env),
        };
        match catch_unwind(AssertUnwindSafe(|| compile(&cfg, CompileStage::Mir))) {
            Ok(out) => compile_outcome(&out, env),
            Err(p) => panic_outcome(&*p),
        }
    }
}

/// Simulate の runner の燃料 (命令数。M1 plan.md §8.1: 時間切れは燃料で判定する)。
pub const SIM_FUEL: u64 = 100_000_000;

/// Simulate の runner の最大時刻 (全体の精度の刻み)。これより後のスロットは実行せず `Timeout`。
pub const SIM_MAX_TIME: SimTime = 1 << 48;

/// Simulate の runner (M1-T18)。
pub struct SimulateRunner;

impl StageRunner for SimulateRunner {
    fn stage(&self) -> Stage {
        Stage::Simulate
    }

    fn run(&self, case: &TestCase, env: &RunEnv) -> StageOutcome {
        let cfg = match compile_config_for(case, env) {
            Ok(c) => c,
            Err(e) => return checkout_missing(&e, env),
        };
        let plusargs = case_plusargs(case);
        let r = catch_unwind(AssertUnwindSafe(|| {
            let out = compile(&cfg, CompileStage::Mir);
            let o = compile_outcome(&out, env);
            if o != StageOutcome::Pass {
                return o;
            }
            let sink = MemorySink::new();
            let opts = SimOptions {
                fuel: SIM_FUEL,
                max_time: Some(SIM_MAX_TIME),
                plusargs: plusargs.clone(),
                ..SimOptions::default()
            };
            match simulate(&out, opts, VcdSettings::default(), Box::new(sink.clone())) {
                Some(run) => sim_outcome(&run, &sink.stdout_string()),
                None => StageOutcome::Fail {
                    category: "no-mir".into(),
                    message: "no MIR was generated".into(),
                },
            }
        }));
        r.unwrap_or_else(|p| panic_outcome(&*p))
    }
}

/// ケースの plusargs (`meta["plusargs"]` を空白で分け、先頭の `+` を 1 つ除いたもの)。
pub fn case_plusargs(case: &TestCase) -> Vec<String> {
    case.meta.get("plusargs").map_or_else(Vec::new, |s| {
        s.split_whitespace()
            .map(|a| a.strip_prefix('+').unwrap_or(a).to_string())
            .collect()
    })
}

/// 実行の結果から段階の結果を決める (モジュールの doc)。`stdout` はシミュレーションの標準出力。
pub fn sim_outcome(run: &SimRun, stdout: &str) -> StageOutcome {
    match &run.result.reason {
        ExitReason::Error(RuntimeError::Fuel) | ExitReason::MaxTime => StageOutcome::Timeout,
        ExitReason::Error(e) => {
            let code = e.code().0;
            if code.starts_with("UN") {
                StageOutcome::Unsupported {
                    feature: unsupported_feature(code, &e.to_string()),
                }
            } else {
                StageOutcome::Fail {
                    category: code.to_string(),
                    message: format!("{e} (at time {})", run.result.time),
                }
            }
        }
        _ => match check_asserts(stdout) {
            Ok(()) => StageOutcome::Pass,
            Err(AssertFailure::False(line)) => StageOutcome::Fail {
                category: ASSERT_FAILED.into(),
                message: line,
            },
            Err(AssertFailure::Unparsable(line)) => StageOutcome::Fail {
                category: ASSERT_UNPARSABLE.into(),
                message: line,
            },
        },
    }
}

/// `:assert:` が偽のときの `Fail` の分類。
pub const ASSERT_FAILED: &str = "assert-failed";
/// `:assert:` を評価できないときの `Fail` の分類 (M1 plan.md §8.4)。
pub const ASSERT_UNPARSABLE: &str = "assert-unparsable";

fn checkout_missing(e: &Error, env: &RunEnv) -> StageOutcome {
    // チェックアウトのディレクトリが無い・読めない (ケースの誤りではなく環境の問題)
    StageOutcome::Fail {
        category: CHECKOUT_MISSING.into(),
        message: strip_checkout(&e.to_string(), env),
    }
}

fn panic_outcome(p: &(dyn std::any::Any + Send)) -> StageOutcome {
    StageOutcome::Fail {
        category: "panic".into(),
        message: panic_message(p),
    }
}

/// チェックアウトのディレクトリが無い・読めない (検査の準備ができない) ときの `Fail` の分類。
pub const CHECKOUT_MISSING: &str = "checkout-missing";

/// チェックアウトの外でも読んでよい唯一のファイル (中身は空)。
pub const DEV_NULL: &str = "/dev/null";

/// panic の内容を文字列にする。
fn panic_message(p: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic".to_string()
    }
}

/// ケースのフロントエンドの設定 (ファイル・incdir・define、チェックアウトの検査のフック)。
pub fn config_for(case: &TestCase, env: &RunEnv) -> Result<FrontendConfig, Error> {
    let guard = CheckoutGuard::new(&env.checkout_dir)?;
    let root = &env.checkout_dir;
    let defines = case
        .defines
        .iter()
        .map(|d| match d.split_once('=') {
            Some((n, v)) => (n.to_string(), Some(v.to_string())),
            None => (d.clone(), None),
        })
        .collect();
    let hook = Arc::new(move |p: &Path| {
        // `/dev/null` は中身が空と決まっているので、チェックアウトの外でも許す
        // (sv-tests の 5.6.4--compiler-directives-include が `include "/dev/null"` を使う)
        if p == Path::new(DEV_NULL) {
            return Ok(Vec::new());
        }
        guard.read(p).map_err(|e| e.to_string())
    });
    let preproc = PreprocOptions {
        cwd: root.clone(),
        incdirs: case.incdirs.iter().map(|d| root.join(d)).collect(),
        defines,
        // include したファイルにもチェックアウトの外に出ない検査を効かせる (M1-T7-fix M-1)
        read_hook: Some(ReadHook(hook.clone())),
        ..PreprocOptions::default()
    };
    Ok(FrontendConfig {
        files: case.files.iter().map(|f| root.join(f)).collect(),
        preproc,
        // ケースはコーパスの側で並列に実行するので、ケースの中のパースは 1 スレッド
        jobs: 1,
        read_hook: Some(hook),
        ..FrontendConfig::default()
    })
}

/// ケースのコンパイルの設定 ([`config_for`] + トップ `:top_module:`)。
pub fn compile_config_for(case: &TestCase, env: &RunEnv) -> Result<CompileConfig, Error> {
    let mut c = CompileConfig {
        front: config_for(case, env)?,
        ..CompileConfig::default()
    };
    c.elab.tops = case.top.iter().cloned().collect();
    Ok(c)
}

/// 燃料切れ (時間切れ) を表す診断コード (モジュールの doc)。
pub const TIMEOUT_CODES: &[&str] = &["PP0007", "SY0006", "SM0110", "EL0003"];

/// フロントエンドの結果から段階の結果を決める (モジュールの doc)。
pub fn outcome_of(out: &FrontendOutput, env: &RunEnv) -> StageOutcome {
    outcome_of_diags(&out.diags, out.first_emitted_error.as_ref(), &out.sm, env)
}

/// コンパイルの結果から段階の結果を決める (モジュールの doc)。
pub fn compile_outcome(out: &CompileOutput, env: &RunEnv) -> StageOutcome {
    outcome_of_diags(&out.diags, out.first_emitted_error.as_ref(), &out.sm, env)
}

/// 診断から段階の結果を決める (モジュールの doc)。
pub fn outcome_of_diags(
    diags: &[Diagnostic],
    first_emitted_error: Option<&Diagnostic>,
    sm: &SourceMap,
    env: &RunEnv,
) -> StageOutcome {
    let timeout = diags
        .iter()
        .any(|d| d.code.is_some_and(|c| TIMEOUT_CODES.contains(&c.0)));
    if timeout {
        return StageOutcome::Timeout;
    }
    // 最初のエラーは発行順 (入力を先頭から読んで最初に出会ったもの。include の中身は include の位置)。
    // 並べ替えた順 (ファイル ID の順) だと、include したファイルの中の UN が include する側の後ろの
    // SY より後になってしまう (M1-T7-fix m-1)。
    let Some(d) = first_emitted_error else {
        return StageOutcome::Pass;
    };
    let code = d.code.map_or("error", |c| c.0);
    if code.starts_with("UN") {
        return StageOutcome::Unsupported {
            feature: unsupported_feature(code, &d.message),
        };
    }
    StageOutcome::Fail {
        category: code.to_string(),
        message: strip_checkout(&one_line(sm, d), env),
    }
}

/// `Unsupported` の機能の名前: `<コード>: <メッセージ>`。パーサの `UN0001` の
/// 「X is not supported yet (planned for M3)」は X だけにする (機能別の集計のため)。
pub fn unsupported_feature(code: &str, message: &str) -> String {
    let what = message
        .split_once(" is not supported yet")
        .map_or(message, |(w, _)| w);
    format!("{code}: {what}")
}

/// メッセージからチェックアウトのパス (`<checkout>/`) を取り除く。
fn strip_checkout(msg: &str, env: &RunEnv) -> String {
    let mut s = msg.to_string();
    let mut roots = vec![env.checkout_dir.clone()];
    if let Ok(c) = std::fs::canonicalize(&env.checkout_dir) {
        roots.push(c);
    }
    for r in roots {
        let prefix = format!("{}/", r.display());
        if prefix.len() > 1 {
            s = s.replace(&prefix, "");
            // 区切りの付かない言及 (「… is outside the checkout <dir>」) は名前に置き換える
            s = s.replace(&prefix[..prefix.len() - 1], "<checkout>");
        }
    }
    s
}

// ------------------------------------------------------------------------------------------------
// :assert: (M1 plan.md §8.4)
// ------------------------------------------------------------------------------------------------

/// `:assert:` の検査の失敗 (行は `:assert:` を含む出力の行そのまま)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum AssertFailure {
    /// 式が偽。
    False(String),
    /// 評価できない形。
    Unparsable(String),
}

/// 出力の `:assert:` の行を上から順に評価する。行の中の最初の `:assert:` の後ろ (前後の空白を除く) を
/// 式として [`eval_assert`] で評価し、最初の偽・評価できない行で止める。行が無ければ `Ok`。
pub fn check_asserts(output: &str) -> Result<(), AssertFailure> {
    for line in output.lines() {
        let Some((_, expr)) = line.split_once(":assert:") else {
            continue;
        };
        match eval_assert(expr.trim()) {
            Ok(true) => {}
            Ok(false) => return Err(AssertFailure::False(line.to_string())),
            Err(()) => return Err(AssertFailure::Unparsable(line.to_string())),
        }
    }
    Ok(())
}

/// `:assert:` の式を評価する (モジュールの doc の文法。Python の意味)。真偽を返す。評価できなければ
/// `Err(())`。入れ子の深さは [`MAX_ASSERT_DEPTH`] まで。
pub fn eval_assert(expr: &str) -> Result<bool, ()> {
    let toks = assert_tokens(expr)?;
    let mut p = AssertParser {
        toks: &toks,
        pos: 0,
        depth: 0,
    };
    let v = p.or_expr()?;
    if p.pos != toks.len() {
        return Err(());
    }
    Ok(v != 0)
}

/// `:assert:` の式の括弧・`not`・単項の符号の入れ子の上限 (再帰で評価するため)。
pub const MAX_ASSERT_DEPTH: u32 = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ATok {
    Int(i128),
    LParen,
    RParen,
    And,
    Or,
    Not,
    Plus,
    Minus,
    Cmp(CmpOp),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

fn assert_tokens(s: &str) -> Result<Vec<ATok>, ()> {
    let b = s.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let two = b.get(i + 1).copied();
        let (t, n) = match c {
            b'(' => (ATok::LParen, 1),
            b')' => (ATok::RParen, 1),
            b'+' => (ATok::Plus, 1),
            b'-' => (ATok::Minus, 1),
            b'=' if two == Some(b'=') => (ATok::Cmp(CmpOp::Eq), 2),
            b'!' if two == Some(b'=') => (ATok::Cmp(CmpOp::Ne), 2),
            b'<' if two == Some(b'=') => (ATok::Cmp(CmpOp::Le), 2),
            b'>' if two == Some(b'=') => (ATok::Cmp(CmpOp::Ge), 2),
            b'<' => (ATok::Cmp(CmpOp::Lt), 1),
            b'>' => (ATok::Cmp(CmpOp::Gt), 1),
            b'0'..=b'9' => {
                let n = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
                let text = &s[i..i + n];
                // Python 3 は先頭が 0 の 10 進 (`007`) を受け付けない (`0`、`00` は可)
                if text.len() > 1 && text.starts_with('0') && text.bytes().any(|c| c != b'0') {
                    return Err(());
                }
                (ATok::Int(text.parse::<i128>().map_err(|_| ())?), n)
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let n = b[i..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
                    .count();
                let t = match &s[i..i + n] {
                    "True" => ATok::Int(1),
                    "False" => ATok::Int(0),
                    "and" => ATok::And,
                    "or" => ATok::Or,
                    "not" => ATok::Not,
                    _ => return Err(()),
                };
                (t, n)
            }
            _ => return Err(()),
        };
        // 数字・名前の直後に名前・数字が続くもの (`1and`、`2x`) は受け付けない
        if let (ATok::Int(_) | ATok::And | ATok::Or | ATok::Not, Some(&next)) = (t, b.get(i + n))
            && (next.is_ascii_alphanumeric() || next == b'_')
        {
            return Err(());
        }
        out.push(t);
        i += n;
    }
    Ok(out)
}

struct AssertParser<'a> {
    toks: &'a [ATok],
    pos: usize,
    depth: u32,
}

impl AssertParser<'_> {
    fn peek(&self) -> Option<ATok> {
        self.toks.get(self.pos).copied()
    }

    fn enter(&mut self) -> Result<(), ()> {
        self.depth += 1;
        if self.depth > MAX_ASSERT_DEPTH {
            return Err(());
        }
        Ok(())
    }

    /// `or` (Python: 左が真なら左の値、偽なら右の値)。
    fn or_expr(&mut self) -> Result<i128, ()> {
        let mut v = self.and_expr()?;
        while self.peek() == Some(ATok::Or) {
            self.pos += 1;
            let r = self.and_expr()?;
            if v == 0 {
                v = r;
            }
        }
        Ok(v)
    }

    /// `and` (Python: 左が偽なら左の値、真なら右の値)。
    fn and_expr(&mut self) -> Result<i128, ()> {
        let mut v = self.not_expr()?;
        while self.peek() == Some(ATok::And) {
            self.pos += 1;
            let r = self.not_expr()?;
            if v != 0 {
                v = r;
            }
        }
        Ok(v)
    }

    /// `not` (比較より優先順位が低い)。
    fn not_expr(&mut self) -> Result<i128, ()> {
        if self.peek() == Some(ATok::Not) {
            self.pos += 1;
            self.enter()?;
            let v = self.not_expr()?;
            self.depth -= 1;
            return Ok(i128::from(v == 0));
        }
        self.comparison()
    }

    /// 比較の連鎖 (`a < b < c` は `a < b and b < c`)。
    fn comparison(&mut self) -> Result<i128, ()> {
        let mut left = self.unary()?;
        let mut result = true;
        let mut any = false;
        while let Some(ATok::Cmp(op)) = self.peek() {
            self.pos += 1;
            let right = self.unary()?;
            let ok = match op {
                CmpOp::Eq => left == right,
                CmpOp::Ne => left != right,
                CmpOp::Lt => left < right,
                CmpOp::Le => left <= right,
                CmpOp::Gt => left > right,
                CmpOp::Ge => left >= right,
            };
            result &= ok;
            any = true;
            left = right;
        }
        if any {
            Ok(i128::from(result))
        } else {
            Ok(left)
        }
    }

    /// 単項の `+`/`-` と原子 (整数、`True`/`False`、括弧)。
    fn unary(&mut self) -> Result<i128, ()> {
        match self.peek() {
            Some(ATok::Minus) | Some(ATok::Plus) => {
                let neg = self.peek() == Some(ATok::Minus);
                self.pos += 1;
                self.enter()?;
                let v = self.unary()?;
                self.depth -= 1;
                if neg {
                    v.checked_neg().ok_or(())
                } else {
                    Ok(v)
                }
            }
            Some(ATok::Int(v)) => {
                self.pos += 1;
                Ok(v)
            }
            Some(ATok::LParen) => {
                self.pos += 1;
                self.enter()?;
                let v = self.or_expr()?;
                self.depth -= 1;
                if self.peek() != Some(ATok::RParen) {
                    return Err(());
                }
                self.pos += 1;
                Ok(v)
            }
            _ => Err(()),
        }
    }
}

/// SystemVerilog にしか無い演算子・区切り (M1 plan.md §8.3 (b))。単独の `'` (キャスト `'(`、
/// `type'(...)`) は [`sv_only_reason`] が別に見る。
pub const SV_ONLY_PUNCTS: &[Punct] = &[
    Punct::PlusPlus,
    Punct::MinusMinus,
    Punct::PlusEq,
    Punct::MinusEq,
    Punct::StarEq,
    Punct::SlashEq,
    Punct::PercentEq,
    Punct::AmpEq,
    Punct::PipeEq,
    Punct::CaretEq,
    Punct::ShlEq,
    Punct::ShrEq,
    Punct::AShlEq,
    Punct::AShrEq,
    Punct::ColonColon,
    Punct::ApostropheLBrace,
    Punct::MinusGtGt,
    Punct::EqEqQuestion,
    Punct::BangEqQuestion,
    Punct::HashHash,
    Punct::HashMinusHash,
    Punct::HashEqHash,
    Punct::AtAt,
    Punct::PipeMinusGt,
    Punct::PipeEqGt,
    Punct::ColonEq,
    Punct::ColonSlash,
    Punct::LtMinusGt,
];

/// テキストに SystemVerilog にしか無い字句があれば、その説明 (`kw:logic`、`op:++`、`unbased` 等)。
pub fn sv_only_reason(text: &[u8]) -> Option<String> {
    let mut sm = SourceMap::new();
    let f = sm.add_file(
        FileOrigin::Virtual {
            name: "<subset>".into(),
        },
        text.to_vec(),
    );
    let mut sink = DiagSink::new();
    let ts = lex_file(
        sm.file(f).text(),
        f,
        Some(KeywordVersion::V1800_2023),
        &mut sink,
    );
    for t in ts.tokens() {
        match t.kind {
            TokenKind::Kw(k) if !k.is_reserved_in(KeywordVersion::V1364_2005) => {
                return Some(format!("kw:{}", k.as_str()));
            }
            TokenKind::Punct(p) if SV_ONLY_PUNCTS.contains(&p) => {
                return Some(format!("op:{}", p.as_str()));
            }
            TokenKind::Punct(Punct::Apostrophe) => return Some("op:'".into()),
            TokenKind::UnbasedUnsized => return Some("unbased".into()),
            _ => {}
        }
    }
    None
}

/// 部分集合の規則 `m1` (M1 plan.md §8.3)。
pub struct M1Rule;

impl SubsetRule for M1Rule {
    fn name(&self) -> &str {
        "m1"
    }

    fn includes(&self, case: &TestCase, env: &RunEnv) -> Result<bool, Error> {
        if is_uvm(case) {
            return Ok(false);
        }
        let guard = CheckoutGuard::new(&env.checkout_dir)?;
        for f in &case.files {
            let text = guard.read(f)?;
            if sv_only_reason(&text).is_some() {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use svsim_corpus::discover::Expectation;
    use svsim_corpus::stage::UVM_SKIP_REASON;

    fn case(files: &[&str], tags: Option<&str>) -> TestCase {
        let mut meta = BTreeMap::new();
        if let Some(t) = tags {
            meta.insert("tags".to_string(), t.to_string());
        }
        TestCase {
            id: format!("t/{}", files.first().copied().unwrap_or("none")),
            files: files.iter().map(PathBuf::from).collect(),
            incdirs: vec![PathBuf::from("")],
            defines: vec![],
            top: None,
            expect: Expectation {
                should_fail: false,
                reason: None,
                target: Stage::Parse,
            },
            meta,
        }
    }

    fn setup(files: &[(&str, &str)]) -> (tempfile::TempDir, RunEnv) {
        let d = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let p = d.path().join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        let env = RunEnv {
            checkout_dir: d.path().to_path_buf(),
        };
        (d, env)
    }

    // M1 plan.md §8.1: Pass / Fail (最初のエラーのコード) / Unsupported (UN) / Timeout / UVM の Skipped
    #[test]
    fn runner_outcomes() {
        let (_d, env) = setup(&[
            ("ok.v", "module m; wire a; endmodule\n"),
            ("pp.v", "`undefined_macro\nmodule m; endmodule\n"),
            ("sy.v", "module m; wire a endmodule\n"),
            ("un.sv", "module m; logic a; endmodule\n"),
            (
                "inc.v",
                "`include \"dir/h.vh\"\nmodule m; wire `W; endmodule\n",
            ),
            ("dir/h.vh", "`define W a\n"),
        ]);
        let pp = FrontendRunner {
            stage: Stage::Preprocess,
        };
        let pa = FrontendRunner {
            stage: Stage::Parse,
        };
        assert_eq!(pp.run(&case(&["ok.v"], None), &env), StageOutcome::Pass);
        assert_eq!(pa.run(&case(&["ok.v"], None), &env), StageOutcome::Pass);
        assert_eq!(pa.run(&case(&["inc.v"], None), &env), StageOutcome::Pass);
        match pp.run(&case(&["pp.v"], None), &env) {
            StageOutcome::Fail { category, message } => {
                assert_eq!(category, "PP0001");
                // チェックアウトのパスは取り除く
                assert!(message.starts_with("pp.v:1:"), "{message}");
            }
            o => panic!("{o:?}"),
        }
        assert_eq!(pp.run(&case(&["sy.v"], None), &env), StageOutcome::Pass);
        match pa.run(&case(&["sy.v"], None), &env) {
            StageOutcome::Fail { category, .. } => assert_eq!(category, "SY0002"),
            o => panic!("{o:?}"),
        }
        match pa.run(&case(&["un.sv"], None), &env) {
            StageOutcome::Unsupported { feature } => {
                assert!(feature.starts_with("UN0001: "), "{feature}");
                assert!(!feature.contains("not supported yet"), "{feature}");
            }
            o => panic!("{o:?}"),
        }
        // UVM の Skipped は pipeline() の最初の段階を包む SkipMarked が付ける (M1-T18)
        let skipping = SkipMarked::new(Box::new(FrontendRunner {
            stage: Stage::Preprocess,
        }));
        assert_eq!(
            skipping.run(&case(&["ok.v"], Some("foo uvm")), &env),
            StageOutcome::Skipped {
                reason: UVM_SKIP_REASON.into()
            }
        );
        // ファイルが無い
        match pp.run(&case(&["missing.v"], None), &env) {
            StageOutcome::Fail { category, message } => {
                assert_eq!(category, "DR0001");
                assert!(!message.contains(&env.checkout_dir.display().to_string()));
            }
            o => panic!("{o:?}"),
        }
    }

    // 燃料切れは Timeout (壁時計を使わない。M1 plan.md §8.1)
    #[test]
    fn fuel_is_timeout() {
        let (_d, env) = setup(&[("big.v", "module m; wire a, b, c, d, e, f; endmodule\n")]);
        let mut cfg = config_for(&case(&["big.v"], None), &env).unwrap();
        cfg.parse.fuel = 5;
        let out = run_frontend(&cfg, FrontStage::Parse);
        assert_eq!(outcome_of(&out, &env), StageOutcome::Timeout);
        cfg.parse.fuel = u64::MAX;
        cfg.preproc.fuel = 3;
        let out = run_frontend(&cfg, FrontStage::Preprocess);
        assert_eq!(outcome_of(&out, &env), StageOutcome::Timeout);
    }

    // M1 plan.md §8.6: チェックアウトの外を指すシンボリックリンクは読まない
    #[cfg(unix)]
    #[test]
    fn symlink_outside_checkout_is_rejected() {
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("x.v"), "module x; endmodule\n").unwrap();
        let (d, env) = setup(&[]);
        std::os::unix::fs::symlink(outside.path().join("x.v"), d.path().join("link.v")).unwrap();
        let pp = FrontendRunner {
            stage: Stage::Preprocess,
        };
        match pp.run(&case(&["link.v"], None), &env) {
            StageOutcome::Fail { category, .. } => assert_eq!(category, "DR0007"),
            o => panic!("{o:?}"),
        }
    }

    // M1-T7-fix M-1: include したファイルもチェックアウトの外を読まない (`../..` と外を指すシンボリックリンク)
    #[cfg(unix)]
    #[test]
    fn include_outside_checkout_is_rejected() {
        let top = tempfile::tempdir().unwrap();
        std::fs::write(top.path().join("x.vh"), "`define OUT 1\n").unwrap();
        let co = top.path().join("w").join("co");
        std::fs::create_dir_all(&co).unwrap();
        std::fs::write(
            co.join("dotdot.v"),
            "`include \"../../x.vh\"\nmodule m; endmodule\n",
        )
        .unwrap();
        std::os::unix::fs::symlink(top.path().join("x.vh"), co.join("link.vh")).unwrap();
        std::fs::write(
            co.join("sym.v"),
            "`include \"link.vh\"\nmodule m; endmodule\n",
        )
        .unwrap();
        std::fs::write(co.join("in.vh"), "`define IN 1\n").unwrap();
        std::fs::write(co.join("ok.v"), "`include \"in.vh\"\nmodule m; endmodule\n").unwrap();
        let env = RunEnv {
            checkout_dir: co.clone(),
        };
        let pp = FrontendRunner {
            stage: Stage::Preprocess,
        };
        assert_eq!(pp.run(&case(&["ok.v"], None), &env), StageOutcome::Pass);
        for f in ["dotdot.v", "sym.v"] {
            match pp.run(&case(&[f], None), &env) {
                StageOutcome::Fail { category, message } => {
                    assert_eq!(category, "PP0016", "{f}: {message}");
                    assert!(message.contains("outside the checkout"), "{f}: {message}");
                }
                o => panic!("{f}: {o:?}"),
            }
        }
        // `/dev/null` だけは外でも許す (中身は空)
        std::fs::write(
            co.join("null.v"),
            "`include \"/dev/null\"\nmodule m; endmodule\n",
        )
        .unwrap();
        assert_eq!(pp.run(&case(&["null.v"], None), &env), StageOutcome::Pass);
        // メッセージにチェックアウトの絶対パスを残さない
        if let StageOutcome::Fail { message, .. } = pp.run(&case(&["sym.v"], None), &env) {
            assert!(!message.contains(&co.display().to_string()), "{message}");
        }
        // driver の API でも同じ (フックは PreprocOptions に入っている)
        let cfg = config_for(&case(&["sym.v"], None), &env).unwrap();
        assert!(cfg.preproc.read_hook.is_some());
    }

    // M1-T7-fix m-1: 最初のエラーは発行順。include した h.vh の中の UN0001 が、include する側の後ろの行の
    // SY0001 より先 (並べ替えた順ではファイル ID の小さい inc.sv の SY0001 が先になる)
    #[test]
    fn first_error_is_in_emission_order() {
        let (_d, env) = setup(&[
            ("h.vh", "module h; logic a; endmodule\n"),
            ("inc.sv", "`include \"h.vh\"\nmodule m; wire 1; endmodule\n"),
        ]);
        let cfg = config_for(&case(&["inc.sv"], None), &env).unwrap();
        let out = run_frontend(&cfg, FrontStage::Parse);
        assert_eq!(out.first_error().unwrap().code.unwrap().0, "SY0001");
        assert_eq!(
            out.first_emitted_error.as_ref().unwrap().code.unwrap().0,
            "UN0001"
        );
        let pa = FrontendRunner {
            stage: Stage::Parse,
        };
        assert!(
            matches!(
                pa.run(&case(&["inc.sv"], None), &env),
                StageOutcome::Unsupported { .. }
            ),
            "{:?}",
            pa.run(&case(&["inc.sv"], None), &env)
        );
    }

    // nit: チェックアウトが無いのは DR0007 (外を指す) ではなく checkout-missing
    #[test]
    fn missing_checkout() {
        let env = RunEnv {
            checkout_dir: PathBuf::from("/nonexistent/checkout/dir"),
        };
        let pp = FrontendRunner {
            stage: Stage::Preprocess,
        };
        match pp.run(&case(&["a.v"], None), &env) {
            StageOutcome::Fail { category, .. } => assert_eq!(category, CHECKOUT_MISSING),
            o => panic!("{o:?}"),
        }
    }

    // M1 plan.md §8.3 の規則 (a)〜(c)
    #[test]
    fn m1_rule_tokens() {
        let sv = |s: &str| sv_only_reason(s.as_bytes());
        assert_eq!(
            sv("module m; reg a; always @(posedge c) a <= b; endmodule"),
            None
        );
        assert_eq!(
            sv("module m; logic a; endmodule").as_deref(),
            Some("kw:logic")
        );
        assert_eq!(sv("initial i++;").as_deref(), Some("op:++"));
        assert_eq!(sv("initial a += 1;").as_deref(), Some("op:+="));
        assert_eq!(sv("x = p::q;").as_deref(), Some("op:::"));
        assert_eq!(sv("x = '{1, 2};").as_deref(), Some("op:'{"));
        assert_eq!(sv("x = int'(y);").as_deref(), Some("kw:int"));
        assert_eq!(sv("x = 8'(y);").as_deref(), Some("op:'"));
        assert_eq!(sv("x = '1;").as_deref(), Some("unbased"));
        assert_eq!(sv("x = a ==? b;").as_deref(), Some("op:==?"));
        assert_eq!(sv("##1 a;").as_deref(), Some("op:##"));
        assert_eq!(sv("->> e;").as_deref(), Some("op:->>"));
        // 注釈・文字列の中は数えない。1364-2005 のキーワード・演算子は SV ではない
        assert_eq!(sv("// logic ++\n/* int */ $display(\"bit '1\");"), None);
        assert_eq!(
            sv("assign a = b ? 4'b1x0z : c >>> 2; -> e; x = {a, b};"),
            None
        );
        assert_eq!(sv("`define F(x) x\ngenerate genvar i; endgenerate"), None);
    }

    #[test]
    fn m1_rule_cases() {
        let (_d, env) = setup(&[
            ("v.sv", "module m; wire a; endmodule\n"),
            ("s.sv", "module m; bit a; endmodule\n"),
        ]);
        assert!(M1Rule.includes(&case(&["v.sv"], None), &env).unwrap());
        assert!(!M1Rule.includes(&case(&["s.sv"], None), &env).unwrap());
        assert!(
            !M1Rule
                .includes(&case(&["v.sv"], Some("uvm")), &env)
                .unwrap()
        );
        assert!(M1Rule.includes(&case(&["nope.sv"], None), &env).is_err());
        assert_eq!(M1Rule.name(), "m1");
    }

    #[test]
    fn feature_names() {
        assert_eq!(
            unsupported_feature(
                "UN0001",
                "SystemVerilog data type `logic` is not supported yet (planned for M3)"
            ),
            "UN0001: SystemVerilog data type `logic`"
        );
        assert_eq!(
            unsupported_feature("UN0101", "encrypted"),
            "UN0101: encrypted"
        );
    }

    // M1 plan.md §8.4 / test-plan TC58 (4): :assert: の評価器
    #[test]
    fn assert_evaluator() {
        let t = |e: &str| eval_assert(e);
        assert_eq!(t("(1 == 1 and not False)"), Ok(true));
        assert_eq!(t("((2 < 1) or (3 >= 3))"), Ok(true));
        assert_eq!(t("(0)"), Ok(false));
        assert_eq!(t("True"), Ok(true));
        assert_eq!(t("False"), Ok(false));
        assert_eq!(t("(5 == 5)"), Ok(true));
        assert_eq!(t("(         5 == 6)"), Ok(false));
        assert_eq!(t("1 != 2"), Ok(true));
        assert_eq!(t("2 <= 2 and 2 > 1 and 1 < 2 and 3 >= 4"), Ok(false));
        // Python と同じ意味: 比較の連鎖、True == 1、not は比較より弱い、and/or は値を返す
        assert_eq!(t("1 < 2 < 3"), Ok(true));
        assert_eq!(t("1 < 3 < 2"), Ok(false));
        assert_eq!(t("3 > 2 == 2"), Ok(true));
        assert_eq!(t("True == 1"), Ok(true));
        assert_eq!(t("not 1 == 2"), Ok(true));
        assert_eq!(t("(1 and 5) == 5"), Ok(true));
        assert_eq!(t("(0 or 7) == 7"), Ok(true));
        assert_eq!(t("not not 3"), Ok(true));
        assert_eq!(t("-5 == -5"), Ok(true));
        assert_eq!(t("- -5 == +5"), Ok(true));
        assert_eq!(t("(-1 < 0)"), Ok(true));
        assert_eq!(t("18446744073709551615 == 18446744073709551615"), Ok(true));
        // 受け付けない形
        for bad in [
            "",
            "(x.y)",
            "('a' == 'a')",
            "\"a\" == \"a\"",
            "f(1)",
            "(1 == 1",
            "1 == 1)",
            "1 ==",
            "x == 1",
            "1 = 1",
            "1 + 2 == 3",
            "007 == 7",
            "1and 1",
            "None",
            "1 is 1",
            "1 == 1;",
            "[1] == [1]",
        ] {
            assert_eq!(t(bad), Err(()), "{bad:?}");
        }
        assert_eq!(t("00 == 0"), Ok(true));
        // 入れ子の上限
        let deep = format!("{}1{}", "(".repeat(150), ")".repeat(150));
        assert_eq!(t(&deep), Ok(true));
        let too_deep = format!("{}1{}", "(".repeat(100_000), ")".repeat(100_000));
        assert_eq!(t(&too_deep), Err(()));
        // eval を使っていない (Python を呼ばない): この評価器は純 Rust
    }

    #[test]
    fn assert_lines() {
        assert_eq!(check_asserts("hello\nworld\n"), Ok(()));
        assert_eq!(
            check_asserts("x\n:assert: (1 == 1)\nprefix :assert: (2 > 1)\n"),
            Ok(())
        );
        assert_eq!(
            check_asserts(":assert: (1 == 1)\n:assert: (1 == 2)\n:assert: (x)\n"),
            Err(AssertFailure::False(":assert: (1 == 2)".into()))
        );
        assert_eq!(
            check_asserts(":assert: ('%s' == 'abc')\n"),
            Err(AssertFailure::Unparsable(":assert: ('%s' == 'abc')".into()))
        );
    }

    fn sim_run(reason: ExitReason) -> SimRun {
        let exit_code = if matches!(reason, ExitReason::Error(_)) {
            3
        } else {
            0
        };
        SimRun {
            result: svsim_runtime::SimResult {
                reason,
                time: 10,
                exit_code,
            },
            vcd_error: None,
        }
    }

    // M1 plan.md §8.1: 実行の結果 → 段階の結果
    #[test]
    fn simulate_outcomes() {
        let fin = sim_run(ExitReason::Finish { verbosity: 1 });
        assert_eq!(sim_outcome(&fin, ""), StageOutcome::Pass);
        assert_eq!(sim_outcome(&fin, ":assert: (1 == 1)\n"), StageOutcome::Pass);
        match sim_outcome(&fin, ":assert: (0)\n") {
            StageOutcome::Fail { category, message } => {
                assert_eq!(category, ASSERT_FAILED);
                assert_eq!(message, ":assert: (0)");
            }
            o => panic!("{o:?}"),
        }
        match sim_outcome(&sim_run(ExitReason::NoEvents), ":assert: (a.b)\n") {
            StageOutcome::Fail { category, .. } => assert_eq!(category, ASSERT_UNPARSABLE),
            o => panic!("{o:?}"),
        }
        assert_eq!(
            sim_outcome(&sim_run(ExitReason::Stop), ":assert: (1)\n"),
            StageOutcome::Pass
        );
        assert_eq!(
            sim_outcome(&sim_run(ExitReason::Error(RuntimeError::Fuel)), ""),
            StageOutcome::Timeout
        );
        assert_eq!(
            sim_outcome(&sim_run(ExitReason::MaxTime), ""),
            StageOutcome::Timeout
        );
        match sim_outcome(
            &sim_run(ExitReason::Error(RuntimeError::DeltaLimit {
                time: 10,
                limit: 5,
            })),
            ":assert: (1)\n",
        ) {
            StageOutcome::Fail { category, .. } => assert_eq!(category, "RT0002"),
            o => panic!("{o:?}"),
        }
        match sim_outcome(
            &sim_run(ExitReason::Error(RuntimeError::Other {
                code: svsim_common::diag::DiagCode("UN0105"),
                message: "$fopen is not supported yet (planned for M3)".into(),
            })),
            "",
        ) {
            StageOutcome::Unsupported { feature } => {
                assert_eq!(feature, "UN0105: $fopen")
            }
            o => panic!("{o:?}"),
        }
    }

    fn case_target(files: &[&str], target: Stage, top: Option<&str>) -> TestCase {
        let mut c = case(files, None);
        c.expect.target = target;
        c.top = top.map(str::to_string);
        c
    }

    // M1-T18: Elaborate / Simulate の runner (本体の MIR は T14c が入るまで空なので、実行の出力は見ない)
    #[test]
    fn elaborate_and_simulate_runners() {
        let (_d, env) = setup(&[
            (
                "ok.v",
                "module top; wire w; sub u(.y(w)); initial $finish; endmodule\nmodule sub(output y); assign y = 1'b1; endmodule\n",
            ),
            ("undef.v", "module top; nosuch u(); endmodule\n"),
            ("two.v", "module a; endmodule\nmodule b; endmodule\n"),
            ("un.v", "module top; wand w; endmodule\n"),
        ]);
        let el = CompileRunner;
        let sim = SimulateRunner;
        assert_eq!(el.stage(), Stage::Elaborate);
        assert_eq!(sim.stage(), Stage::Simulate);
        let ok = case_target(&["ok.v"], Stage::Simulate, None);
        assert_eq!(el.run(&ok, &env), StageOutcome::Pass);
        assert_eq!(sim.run(&ok, &env), StageOutcome::Pass);
        match el.run(&case_target(&["undef.v"], Stage::Elaborate, None), &env) {
            StageOutcome::Fail { category, message } => {
                assert_eq!(category, "EL0001");
                assert!(message.starts_with("undef.v:1:"), "{message}");
            }
            o => panic!("{o:?}"),
        }
        // :top_module: で選んだトップ。無いモジュールは EL0004
        assert_eq!(
            el.run(&case_target(&["two.v"], Stage::Elaborate, Some("b")), &env),
            StageOutcome::Pass
        );
        match el.run(
            &case_target(&["two.v"], Stage::Elaborate, Some("nosuch")),
            &env,
        ) {
            StageOutcome::Fail { category, .. } => assert_eq!(category, "EL0004"),
            o => panic!("{o:?}"),
        }
        match el.run(&case_target(&["un.v"], Stage::Elaborate, None), &env) {
            StageOutcome::Unsupported { feature } => {
                assert!(feature.starts_with("UN"), "{feature}")
            }
            o => panic!("{o:?}"),
        }
        // パイプライン全体: target まで Pass
        let r = pipeline().run_case(&ok, &env);
        let kinds: Vec<_> = r
            .stages
            .iter()
            .map(|s| (s.stage, s.outcome.clone()))
            .collect();
        assert_eq!(
            kinds,
            [
                (Stage::Preprocess, StageOutcome::Pass),
                (Stage::Parse, StageOutcome::Pass),
                (Stage::Elaborate, StageOutcome::Pass),
                (Stage::Simulate, StageOutcome::Pass),
            ]
        );
    }

    // STATUS「T18 への申し送り (T20)」: UVM と Skipped の印は pipeline() の中で (最初の段階だけ)
    #[test]
    fn pipeline_skips_uvm_and_marked_cases() {
        let (_d, env) = setup(&[("ok.v", "module m; endmodule\n")]);
        let mut uvm = case_target(&["ok.v"], Stage::Simulate, None);
        uvm.meta.insert("tags".into(), "uvm".into());
        let r = pipeline().run_case(&uvm, &env);
        assert_eq!(r.stages.len(), 1);
        assert_eq!(
            r.stages[0].outcome,
            StageOutcome::Skipped {
                reason: UVM_SKIP_REASON.into()
            }
        );
        let mut marked = case_target(&["ok.v"], Stage::Simulate, None);
        marked
            .meta
            .insert(svsim_corpus::discover::SKIP_META_KEY.into(), "why".into());
        let r = pipeline().run_case(&marked, &env);
        assert_eq!(
            r.stages
                .iter()
                .map(|s| s.outcome.clone())
                .collect::<Vec<_>>(),
            [StageOutcome::Skipped {
                reason: "why".into()
            }]
        );
    }

    #[test]
    fn plusargs_from_meta() {
        let mut c = case(&["a.v"], None);
        assert!(case_plusargs(&c).is_empty());
        c.meta.insert("plusargs".into(), "+a=1  +b ++c".into());
        assert_eq!(case_plusargs(&c), ["a=1", "b", "+c"]);
    }
}
