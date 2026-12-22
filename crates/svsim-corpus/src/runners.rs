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
//! - **Compare** (M2-T4): Simulate の標準出力 (と、ケースの作業ディレクトリに書かれたファイル) を、
//!   ケースの `meta` の照合の指定 ([`svsim_corpus::compare::CompareSpec`]。ivtest のアダプタが付ける) で
//!   期待と比べる ([`CompareRunner`]。規則は [`svsim_corpus::compare`])。指定の無いケースは
//!   `NotImplemented`。
//!
//! # ケースごとの作業ディレクトリ (M2-T4。M2 plan.md §7、§9.2)
//!
//! `target` が Compare のケースは、Simulate の runner がケースごとに一時ディレクトリ ([`WorkDir`]) を作り、
//! シミュレーションが書くファイルをそこに置く。ディレクトリは実行のたびに新しく作り、Compare が終われば
//! (または Simulate が `Pass` でなければその場で) 消すので、ケースが書いたファイルは他のケースから見えず、
//! 並列 (`--jobs`) でも結果は変わらない。今の sv-sim で作業ディレクトリに書くのは VCD
//! (`$dumpfile`。相対パスは作業ディレクトリから。[`WorkVcdOpener`]) だけ。ファイル I/O (`$fopen`、
//! `$readmemh` の相対パス) の作業ディレクトリは M2-T13/T18 が driver・runtime に配線する
//! (それまでは `$readmemh` の相対パスはプロセスの作業ディレクトリから読む。M1 と同じ)。
//! `target` が Simulate 以前のケース (sv-tests 等) は M1 と同じく VCD を書かない。
//!
//! # 出力の量の上限 (M2-T4-fix)
//!
//! ケースごとに、標準出力 ([`MAX_STDOUT_BYTES`]) と VCD ([`MAX_VCD_BYTES`]) の量に上限を付ける
//! ([`OutputLimits`])。超えた分は捨て (メモリとディスクを使わない)、Simulate の結果は実行の終わり方に
//! よらず `Fail { category: "output-limit" }` ([`OUTPUT_LIMIT`]) にする。判定はバイト数だけなので決定的。
//! runtime には出力先から実行を止める手段が無いので、超えた後も燃料か最大時刻までは実行が続く。
//! 実行時の診断 (標準エラー) は判定に使わないので溜めない。
//!
//! # 読むファイルの範囲 (既知の抜け。M2-T13/T18 で塞ぐ)
//!
//! `$readmemh`/`$readmemb` は runtime が直接ファイルを開くので、[`CheckoutGuard`] が効かず、チェックアウトの
//! 外も読める。ファイル名は実行時に決まり、runner から差し替える口が無いので、ここでは塞げない。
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
//! ([`eval_assert`]) で次だけを受け付ける (意味は Python と同じ):
//! - 値: `True`/`False`、10 進の整数 (i128 の範囲)、実数 (`20.0`、`1.`、`.5`、`1e3`)、文字列
//!   (`'...'`、`"..."`。隣り合う文字列は連結)。
//! - 演算: `== != < <= > >=` (連鎖できる: `1 < 2 < 3`)、`and`/`or`/`not`、単項の `+`/`-`、括弧。
//! - 比較: 数どうしは数として (`20 == 20.0` は真、`True == 1` も真)、文字列どうしは辞書順。文字列と数の
//!   `==` は偽・`!=` は真、大小比較は評価できない (Python の TypeError)。
//! - `and`/`or` は被演算子の値を返す、`not` は比較より優先順位が低い。
//!
//! 評価できない (`assert-unparsable`) もの: 名前 (`x`、`inf`、`nan`)、呼び出し、添字、算術演算、
//! 整数の `_` 区切り (`1_000`)、基数付きの整数 (`0x10`)、i128 を超える整数、先頭が 0 の整数 (`007`)、
//! 接頭辞付きの文字列 (`r'..'`)、閉じていない文字列。
//!
//! # 部分集合 `m1` (M1 plan.md §8.3)
//! ケースのファイルを 1800-2023 のキーワード表で字句解析し、(a) 1364-2005 に無いキーワード、
//! (b) SystemVerilog にしか無い演算子・区切り ([`SV_ONLY_PUNCTS`] と、キャスト `'(` 等の単独の `'`)、
//! (c) `'0 '1 'x 'z` のどれも含まないケース。UVM のケースは除く。注釈・文字列の中は字句解析で除かれる。
//! マクロの本体は字句として読む (指令の処理はしない)。
//! さらに (d) (M1-T31) Parse の runner と同じ設定でプリプロセス + パースして、最初のエラー (発行順) が
//! SystemVerilog の構文の `UN0001` (メッセージが `SystemVerilog ` で始まる) のケースも外す
//! ([`sv_syntax_reason`])。外した理由は `svsim-corpus subset NAME --rule m1 --explain` で出す。

use std::collections::HashMap;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use svsim_common::diag::{DiagSink, Diagnostic};
use svsim_common::source::{FileOrigin, SourceMap};
use svsim_corpus::Error;
use svsim_corpus::compare::{
    CAT_BAD_SPEC, CAT_GOLD_MISSING, CAT_NO_OUTPUT, CAT_NO_PASSED, CAT_OUTPUT_MISSING, CompareSpec,
    compare_file, compare_gold, has_passed_line,
};
use svsim_corpus::discover::{SkipMarked, TestCase};
use svsim_corpus::paths::{CheckoutGuard, check_rel_path};
use svsim_corpus::stage::{Pipeline, RunEnv, Stage, StageOutcome, StageRunner, is_uvm};
use svsim_corpus::subset::SubsetRule;
use svsim_driver::compile::{CompileConfig, CompileOutput, CompileStage, compile};
use svsim_driver::frontend::{FrontStage, FrontendConfig, FrontendOutput, run_frontend};
use svsim_driver::options::parse_delays;
use svsim_driver::output::one_line;
use svsim_driver::simulate::{SimRun, VcdSettings, simulate_owned};
use svsim_preproc::{PreprocOptions, ReadHook};
use svsim_runtime::vcd::VcdOpener;
use svsim_runtime::{ExitReason, OutputSink, RtDiag, RuntimeError, SimOptions, SimTime};
use svsim_syntax::keywords::KeywordVersion;
use svsim_syntax::lexer::lex_file;
use svsim_syntax::token::{Punct, TokenKind};

/// runner (Preprocess、Parse、Elaborate、Simulate、Compare) を登録したパイプライン。最初の段階は
/// [`SkipMarked`] で包む (UVM とアダプタの `Skipped` の印。モジュールの doc)。
pub fn pipeline() -> Pipeline {
    let mut p = Pipeline::new();
    p.register(Box::new(SkipMarked::new(Box::new(FrontendRunner {
        stage: Stage::Preprocess,
    }))));
    p.register(Box::new(FrontendRunner {
        stage: Stage::Parse,
    }));
    let (el, sim, cmp) = compile_runners();
    p.register(Box::new(el));
    p.register(Box::new(sim));
    p.register(Box::new(cmp));
    p
}

/// Elaborate の runner がコンパイルした結果を、同じケースの Simulate の runner に渡す入れ物
/// (ケースの id → 結果。Simulate が取り出す。M1-T18-fix m-6)。`target` が Simulate 以降で、Elaborate が
/// `Pass` のケースだけを入れるので、入れ物に残るのは実行中のケースの分だけ。
pub type CompileCache = Arc<Mutex<HashMap<String, CompileOutput>>>;

/// Simulate の runner が Compare の runner に渡すもの (M2-T4)。
pub struct SimCapture {
    /// シミュレーションの標準出力 (バイト列のまま)。
    pub stdout: Vec<u8>,
    /// ケースの作業ディレクトリ (捨てると消える)。
    pub work: WorkDir,
}

/// Simulate の結果を同じケースの Compare に渡す入れ物 (ケースの id → 結果)。`target` が Compare で、
/// Simulate が `Pass` のケースだけを入れる。
pub type CaptureCache = Arc<Mutex<HashMap<String, SimCapture>>>;

/// 入れ物を共有する Elaborate、Simulate、Compare の runner の組 (出力の上限は既定)。
pub fn compile_runners() -> (CompileRunner, SimulateRunner, CompareRunner) {
    compile_runners_with(OutputLimits::default())
}

/// [`compile_runners`] の、出力の上限を指定するもの。
pub fn compile_runners_with(
    limits: OutputLimits,
) -> (CompileRunner, SimulateRunner, CompareRunner) {
    let cache = CompileCache::default();
    let captures = CaptureCache::default();
    (
        CompileRunner {
            cache: Arc::clone(&cache),
        },
        SimulateRunner {
            cache,
            captures: Arc::clone(&captures),
            work: Arc::new(WorkDirs::default()),
            limits,
        },
        CompareRunner { captures },
    )
}

fn lock_captures(c: &CaptureCache) -> std::sync::MutexGuard<'_, HashMap<String, SimCapture>> {
    c.lock().unwrap_or_else(|p| p.into_inner())
}

/// ケースの作業ディレクトリ (モジュールの doc)。捨てると中身ごと消す。
#[derive(Debug)]
pub struct WorkDir {
    path: PathBuf,
}

impl WorkDir {
    /// ディレクトリの場所。
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// 作業ディレクトリの根の通し番号。時刻の刻みが粗いと、同じプロセスの 2 スレッドの名前が衝突するため付ける。
static ROOT_SEQ: AtomicU64 = AtomicU64::new(0);

/// 作業ディレクトリを作るもの。最初に使うときに、一時ディレクトリ ([`std::env::temp_dir`]) の下に
/// この実行だけの親ディレクトリを作り、その下にケースごとの番号のディレクトリを作る。捨てると親ごと消す。
#[derive(Debug, Default)]
pub struct WorkDirs {
    base: OnceLock<Result<PathBuf, String>>,
    next: AtomicUsize,
}

impl WorkDirs {
    fn base(&self) -> Result<&Path, String> {
        self.base
            .get_or_init(|| {
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos());
                let p = std::env::temp_dir().join(format!(
                    "svsim-corpus-work-{}-{nanos}-{}",
                    std::process::id(),
                    ROOT_SEQ.fetch_add(1, Ordering::Relaxed)
                ));
                std::fs::create_dir(&p)
                    .map(|()| p.clone())
                    .map_err(|e| format!("cannot create {}: {e}", p.display()))
            })
            .as_ref()
            .map(PathBuf::as_path)
            .map_err(Clone::clone)
    }

    /// 新しい空の作業ディレクトリを作る。
    pub fn create(&self) -> Result<WorkDir, String> {
        let base = self.base()?;
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        let path = base.join(n.to_string());
        std::fs::create_dir(&path).map_err(|e| format!("cannot create {}: {e}", path.display()))?;
        Ok(WorkDir { path })
    }
}

impl Drop for WorkDirs {
    fn drop(&mut self) {
        if let Some(Ok(p)) = self.base.get() {
            let _ = std::fs::remove_dir_all(p);
        }
    }
}

/// 標準出力の上限 (バイト) の既定値。2026-12-22 の実測の最大は ivtest の
/// `pr2138979d` の 157,500 バイト、sv-tests は 375 バイトで、その約 100 倍 (暴走する `br1000` を除く)。
pub const MAX_STDOUT_BYTES: u64 = 16 << 20;
/// VCD の上限 (バイト。1 ケースの全ファイルの合計) の既定値。実測の最大は ivtest の
/// `pr2994193` の 5,758 バイト。M2 の機能でもっと書くケースが動くようになるので、標準出力と同じにする。
pub const MAX_VCD_BYTES: u64 = 16 << 20;

/// 出力の量が上限を超えたときの `Fail` の分類。
pub const OUTPUT_LIMIT: &str = "output-limit";

/// 1 ケースの出力の量の上限 (モジュールの doc)。ちょうど上限までは許す。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OutputLimits {
    /// 標準出力 (バイト)。
    pub stdout: u64,
    /// VCD (バイト)。
    pub vcd: u64,
}

impl Default for OutputLimits {
    fn default() -> Self {
        OutputLimits {
            stdout: MAX_STDOUT_BYTES,
            vcd: MAX_VCD_BYTES,
        }
    }
}

/// 使った量を数えて上限を超えたかを覚えるもの。`Clone` した値は同じ数を共有する。
#[derive(Clone, Debug)]
pub struct ByteBudget {
    limit: u64,
    used: Arc<AtomicU64>,
}

impl ByteBudget {
    /// 上限 `limit` バイト。
    pub fn new(limit: u64) -> ByteBudget {
        ByteBudget {
            limit,
            used: Arc::default(),
        }
    }

    /// `n` バイト使う。これまでの合計が上限以下なら `true`。一度超えたら、以後はずっと `false`。
    fn take(&self, n: usize) -> bool {
        let n = u64::try_from(n).unwrap_or(u64::MAX);
        let before = self.used.load(Ordering::Relaxed);
        let after = if before > self.limit {
            before
        } else {
            before.saturating_add(n)
        };
        self.used.store(after, Ordering::Relaxed);
        after <= self.limit
    }

    /// 上限を超えたか。
    pub fn exceeded(&self) -> bool {
        self.used.load(Ordering::Relaxed) > self.limit
    }
}

/// 標準出力を上限まで溜める出力先。`Clone` した値は同じバッファを共有する。診断は捨てる。
#[derive(Clone, Debug)]
struct CappedSink {
    buf: Arc<Mutex<Vec<u8>>>,
    budget: ByteBudget,
}

impl CappedSink {
    fn new(budget: ByteBudget) -> CappedSink {
        CappedSink {
            buf: Arc::default(),
            budget,
        }
    }

    /// 溜めた出力を取り出す。
    fn take(&self) -> Vec<u8> {
        std::mem::take(&mut *self.buf.lock().unwrap_or_else(|p| p.into_inner()))
    }
}

impl OutputSink for CappedSink {
    fn write_stdout(&mut self, bytes: &[u8]) {
        if self.budget.take(bytes.len()) {
            self.buf
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .extend_from_slice(bytes);
        }
    }

    fn diag(&mut self, _: &RtDiag) {}
}

/// 上限まで書き、超えたらエラーにする [`Write`] (runtime は VCD の書き出しを止める)。
struct CappedWriter {
    inner: Box<dyn Write>,
    budget: ByteBudget,
}

impl Write for CappedWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if !self.budget.take(buf.len()) {
            return Err(std::io::Error::other("the output limit is exceeded"));
        }
        self.inner.write_all(buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// VCD を作業ディレクトリに書く [`VcdOpener`] (モジュールの doc)。名前は作業ディレクトリからの相対パスで、
/// 外に出る名前 (絶対パス、`..` 等。[`check_rel_path`]) は開かない。途中のディレクトリは作る。
/// 書いた量は `budget` で数え、超えたら書き込みのエラーにする。
pub struct WorkVcdOpener {
    dir: PathBuf,
    budget: ByteBudget,
}

impl WorkVcdOpener {
    /// `dir` (作業ディレクトリ) に `budget` の範囲で書く。
    pub fn new(dir: &Path, budget: ByteBudget) -> WorkVcdOpener {
        WorkVcdOpener {
            dir: dir.to_path_buf(),
            budget,
        }
    }
}

impl VcdOpener for WorkVcdOpener {
    fn open(&mut self, name: &str) -> std::io::Result<Box<dyn Write>> {
        let rel = check_rel_path(name).map_err(|e| {
            std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!(
                    "`{name}` {} (only paths inside the case work directory are written)",
                    e.describe()
                ),
            )
        })?;
        let p = self.dir.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let f = std::fs::File::create(p)?;
        Ok(Box::new(CappedWriter {
            inner: Box::new(std::io::BufWriter::new(f)),
            budget: self.budget.clone(),
        }))
    }
}

fn lock_cache(c: &CompileCache) -> std::sync::MutexGuard<'_, HashMap<String, CompileOutput>> {
    c.lock().unwrap_or_else(|p| p.into_inner())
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
#[derive(Default)]
pub struct CompileRunner {
    cache: CompileCache,
}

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
            Ok(out) => {
                let o = compile_outcome(&out, env);
                if o == StageOutcome::Pass && case.expect.target >= Stage::Simulate {
                    lock_cache(&self.cache).insert(case.id.clone(), out);
                }
                o
            }
            Err(p) => panic_outcome(&*p),
        }
    }
}

/// Simulate の runner の燃料 (命令数。M1 plan.md §8.1: 時間切れは燃料で判定する)。
pub const SIM_FUEL: u64 = 100_000_000;

/// Simulate の runner の最大時刻 (全体の精度の刻み)。これより後のスロットは実行せず `Timeout`。
pub const SIM_MAX_TIME: SimTime = 1 << 48;

/// Simulate の runner (M1-T18)。同じ組の Elaborate の runner ([`compile_runners`]) がコンパイルした
/// 結果があればそれを使い、無ければ自分でコンパイルする。`target` が Compare のケースは作業ディレクトリで
/// 実行し、`Pass` なら標準出力と作業ディレクトリを Compare の runner に渡す (M2-T4)。
#[derive(Default)]
pub struct SimulateRunner {
    cache: CompileCache,
    captures: CaptureCache,
    work: Arc<WorkDirs>,
    limits: OutputLimits,
}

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
        let cached = lock_cache(&self.cache).remove(&case.id);
        let work = if case.expect.target >= Stage::Compare {
            match self.work.create() {
                Ok(w) => Some(w),
                Err(message) => {
                    return StageOutcome::Fail {
                        category: WORKDIR_FAILED.into(),
                        message,
                    };
                }
            }
        } else {
            None
        };
        let stdout_budget = ByteBudget::new(self.limits.stdout);
        let vcd_budget = ByteBudget::new(self.limits.vcd);
        let sink = CappedSink::new(stdout_budget.clone());
        let run_sink = sink.clone();
        let vcd = match &work {
            Some(w) => VcdSettings {
                opener: Some(Box::new(WorkVcdOpener::new(w.path(), vcd_budget.clone()))),
                ..VcdSettings::default()
            },
            None => VcdSettings::default(),
        };
        let r = catch_unwind(AssertUnwindSafe(move || {
            let out = match cached {
                Some(out) => out,
                None => {
                    let out = compile(&cfg, CompileStage::Mir);
                    let o = compile_outcome(&out, env);
                    if o != StageOutcome::Pass {
                        return Err(o);
                    }
                    out
                }
            };
            let opts = SimOptions {
                fuel: SIM_FUEL,
                max_time: Some(SIM_MAX_TIME),
                plusargs,
                ..SimOptions::default()
            };
            simulate_owned(out, opts, vcd, Box::new(run_sink)).ok_or_else(|| StageOutcome::Fail {
                category: "no-mir".into(),
                message: "no MIR was generated".into(),
            })
        }));
        let run = match r {
            Ok(Ok(run)) => run,
            Ok(Err(o)) => return o,
            Err(p) => return panic_outcome(&*p),
        };
        for (what, b) in [("standard output", &stdout_budget), ("VCD", &vcd_budget)] {
            if b.exceeded() {
                // 実行がどう終わったかも書く (暴走の原因の手がかり。例: 0 遅延のループの RT0002)
                let end = match &run.result.reason {
                    ExitReason::Error(e) => format!("; the run ended with {}: {e}", e.code().0),
                    _ => String::new(),
                };
                return StageOutcome::Fail {
                    category: OUTPUT_LIMIT.into(),
                    message: format!("the {what} is larger than {} bytes{end}", b.limit),
                };
            }
        }
        let stdout = sink.take();
        let outcome = sim_outcome(&run, &String::from_utf8_lossy(&stdout));
        if outcome == StageOutcome::Pass
            && let Some(work) = work
        {
            lock_captures(&self.captures).insert(case.id.clone(), SimCapture { stdout, work });
        }
        outcome
    }
}

/// 作業ディレクトリを作れないときの `Fail` の分類 (環境の問題)。
pub const WORKDIR_FAILED: &str = "workdir-failed";

/// Compare の runner (M2-T4。モジュールの doc)。同じ組の Simulate の runner ([`compile_runners`]) が
/// 渡した標準出力と作業ディレクトリを、ケースの照合の指定で期待と比べる。
#[derive(Default)]
pub struct CompareRunner {
    captures: CaptureCache,
}

impl StageRunner for CompareRunner {
    fn stage(&self) -> Stage {
        Stage::Compare
    }

    fn run(&self, case: &TestCase, env: &RunEnv) -> StageOutcome {
        let spec = match CompareSpec::from_meta(&case.meta) {
            Ok(Some(s)) => s,
            Ok(None) => return StageOutcome::NotImplemented,
            Err(message) => {
                return StageOutcome::Fail {
                    category: CAT_BAD_SPEC.into(),
                    message,
                };
            }
        };
        let Some(cap) = lock_captures(&self.captures).remove(&case.id) else {
            return StageOutcome::Fail {
                category: CAT_NO_OUTPUT.into(),
                message: "no simulation output was captured for this case".into(),
            };
        };
        // cap (作業ディレクトリ) はこの関数の終わりで消える
        let o = catch_unwind(AssertUnwindSafe(|| compare_outcome(&spec, &cap, env)))
            .unwrap_or_else(|p| panic_outcome(&*p));
        // 出力の行 (sv-sim の `$finish called at ... (<file>)` 等) にチェックアウトのパスが入りうるので除く
        // (結果がキャッシュの場所に依らないように)
        match o {
            StageOutcome::Fail { category, message } => StageOutcome::Fail {
                category,
                message: strip_checkout(&message, env),
            },
            o => o,
        }
    }
}

/// 照合の結果を段階の結果にする。
fn compare_outcome(spec: &CompareSpec, cap: &SimCapture, env: &RunEnv) -> StageOutcome {
    let read_expected = |rel: &str| -> Result<Vec<u8>, StageOutcome> {
        let guard = CheckoutGuard::new(&env.checkout_dir).map_err(|e| checkout_missing(&e, env))?;
        guard.read(Path::new(rel)).map_err(|e| StageOutcome::Fail {
            category: CAT_GOLD_MISSING.into(),
            message: strip_checkout(&e.to_string(), env),
        })
    };
    let mismatch = |m: svsim_corpus::compare::Mismatch| StageOutcome::Fail {
        category: m.category().into(),
        message: m.to_string(),
    };
    match spec {
        CompareSpec::Gold { gold, unordered } => {
            let g = match read_expected(gold) {
                Ok(g) => g,
                Err(o) => return o,
            };
            compare_gold(&g, &cap.stdout, *unordered).map_or(StageOutcome::Pass, mismatch)
        }
        CompareSpec::File { output, gold, skip } => {
            let Some(gold) = gold else {
                return StageOutcome::Fail {
                    category: CAT_GOLD_MISSING.into(),
                    message: "the diff= field has no expected file".into(),
                };
            };
            let g = match read_expected(gold) {
                Ok(g) => g,
                Err(o) => return o,
            };
            // 作業ディレクトリは runner が作ったもの。名前は列挙のときに check_rel_path で検査済み
            let p = cap.work.path().join(output);
            let is_file = std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_file());
            let actual = if is_file {
                std::fs::read(&p).ok()
            } else {
                None
            };
            let Some(actual) = actual else {
                return StageOutcome::Fail {
                    category: CAT_OUTPUT_MISSING.into(),
                    message: format!("the simulation did not write `{output}`"),
                };
            };
            compare_file(&g, &actual, *skip).map_or(StageOutcome::Pass, mismatch)
        }
        CompareSpec::Passed => {
            if has_passed_line(&cap.stdout) {
                StageOutcome::Pass
            } else {
                // 行数と最後の行はツールの行 ($finish called at 等) を除いて数える
                let n = svsim_difftest::normalize::normalize_output(&cap.stdout);
                let lines = n.lines.len();
                let last = String::from_utf8_lossy(n.lines.last().map_or(&[], Vec::as_slice));
                StageOutcome::Fail {
                    category: CAT_NO_PASSED.into(),
                    message: format!(
                        "no line `PASSED` in the output ({lines} lines; last: {last:?})"
                    ),
                }
            }
        }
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

/// ケースのコンパイルの設定 ([`config_for`] + トップ `:top_module:` + min:typ:max の選択 `meta["delays"]`)。
pub fn compile_config_for(case: &TestCase, env: &RunEnv) -> Result<CompileConfig, Error> {
    let mut c = CompileConfig {
        front: config_for(case, env)?,
        ..CompileConfig::default()
    };
    c.elab.tops = case.top.iter().cloned().collect();
    // §11.11: ivtest の `-Tmin`/`-Ttyp`/`-Tmax` (M2 plan.md §4.11)。書くのは列挙 (`ivtest::delay_selection`) だけ
    if let Some(d) = case.meta.get("delays").and_then(|d| parse_delays(d)) {
        c.elab.ty.delays = d;
    }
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
    Ok(v.truthy())
}

/// `:assert:` の式の括弧・`not`・単項の符号の入れ子の上限 (再帰で評価するため)。
pub const MAX_ASSERT_DEPTH: u32 = 200;

/// `:assert:` の式の値 (Python の `int`/`bool`、`float`、`str` に当たる)。
#[derive(Clone, PartialEq, Debug)]
enum AVal {
    Int(i128),
    Float(f64),
    Str(String),
}

impl AVal {
    /// Python の真偽 (0、0.0、空の文字列が偽)。
    fn truthy(&self) -> bool {
        match self {
            AVal::Int(v) => *v != 0,
            AVal::Float(v) => *v != 0.0,
            AVal::Str(s) => !s.is_empty(),
        }
    }

    /// 数として (int は f64 に。i128 の範囲の大きな整数は丸めうるが、`:assert:` の用途では問題にしない)。
    fn num(&self) -> Option<f64> {
        match self {
            AVal::Int(v) => Some(*v as f64),
            AVal::Float(v) => Some(*v),
            AVal::Str(_) => None,
        }
    }
}

/// 比較 (Python の意味)。数どうしは数として (int どうしは正確に)、文字列どうしは辞書順 (コードポイント順)。
/// 文字列と数は `==` が偽・`!=` が真、大小比較は評価できない (Python の TypeError)。
fn compare(op: CmpOp, l: &AVal, r: &AVal) -> Result<bool, ()> {
    use std::cmp::Ordering;
    let ord: Option<Ordering> = match (l, r) {
        (AVal::Int(a), AVal::Int(b)) => Some(a.cmp(b)),
        (AVal::Str(a), AVal::Str(b)) => Some(a.cmp(b)),
        (AVal::Str(_), _) | (_, AVal::Str(_)) => {
            return match op {
                CmpOp::Eq => Ok(false),
                CmpOp::Ne => Ok(true),
                _ => Err(()),
            };
        }
        _ => {
            // 数どうし (NaN は順序なし: == 以外は偽、!= は真)
            l.num().zip(r.num()).and_then(|(a, b)| a.partial_cmp(&b))
        }
    };
    Ok(match (op, ord) {
        (CmpOp::Eq, o) => o == Some(Ordering::Equal),
        (CmpOp::Ne, o) => o != Some(Ordering::Equal),
        (_, None) => false,
        (CmpOp::Lt, Some(o)) => o == Ordering::Less,
        (CmpOp::Le, Some(o)) => o != Ordering::Greater,
        (CmpOp::Gt, Some(o)) => o == Ordering::Greater,
        (CmpOp::Ge, Some(o)) => o != Ordering::Less,
    })
}

#[derive(Clone, PartialEq, Debug)]
enum ATok {
    Val(AVal),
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

/// 数のリテラル (`s` の先頭から)。10 進の整数 (`0` 以外は先頭が 0 でない)、実数 (`1.5`、`1.`、`.5`、
/// `1e3`、`2.5E-3`)。`_` の区切り・`0x` 等の基数・i128 を超える整数は評価できない扱い。
/// (値, 長さ) を返す。
fn number_literal(s: &str) -> Result<(AVal, usize), ()> {
    let b = s.as_bytes();
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let int_len = digits(0);
    let mut n = int_len;
    let mut is_float = false;
    if b.get(n) == Some(&b'.') {
        let frac = digits(n + 1);
        if int_len == 0 && frac == 0 {
            return Err(());
        }
        n += 1 + frac;
        is_float = true;
    }
    if matches!(b.get(n), Some(b'e' | b'E')) && n > 0 {
        let mut k = n + 1;
        if matches!(b.get(k), Some(b'+' | b'-')) {
            k += 1;
        }
        let ed = digits(k);
        if ed == 0 {
            return Err(());
        }
        n = k + ed;
        is_float = true;
    }
    let text = &s[..n];
    if is_float {
        return Ok((AVal::Float(text.parse::<f64>().map_err(|_| ())?), n));
    }
    // Python 3 は先頭が 0 の 10 進 (`007`) を受け付けない (`0`、`00` は可)
    if text.len() > 1 && text.starts_with('0') && text.bytes().any(|c| c != b'0') {
        return Err(());
    }
    Ok((AVal::Int(text.parse::<i128>().map_err(|_| ())?), n))
}

/// 文字列のリテラル (`'...'` か `"..."`。`s` は引用符から)。エスケープは `\\ \' \" \n \t \r \0` と、
/// それ以外の `\x` (Python と同じく `\` と `x` のまま)。閉じていなければ評価できない。(値, 長さ) を返す。
fn string_literal(s: &str) -> Result<(AVal, usize), ()> {
    let q = s.chars().next().ok_or(())?;
    let mut out = String::new();
    let mut it = s.char_indices().skip(1);
    while let Some((i, c)) = it.next() {
        if c == q {
            return Ok((AVal::Str(out), i + c.len_utf8()));
        }
        if c == '\n' {
            return Err(());
        }
        if c == '\\' {
            let (_, e) = it.next().ok_or(())?;
            match e {
                '\\' => out.push('\\'),
                '\'' => out.push('\''),
                '"' => out.push('"'),
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                '0' => out.push('\0'),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
        } else {
            out.push(c);
        }
    }
    Err(())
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
            b'\'' | b'"' => {
                let (v, n) = string_literal(&s[i..])?;
                (ATok::Val(v), n)
            }
            b'0'..=b'9' | b'.' => {
                let (v, n) = number_literal(&s[i..])?;
                (ATok::Val(v), n)
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let n = b[i..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
                    .count();
                let t = match &s[i..i + n] {
                    "True" => ATok::Val(AVal::Int(1)),
                    "False" => ATok::Val(AVal::Int(0)),
                    "and" => ATok::And,
                    "or" => ATok::Or,
                    "not" => ATok::Not,
                    _ => return Err(()),
                };
                (t, n)
            }
            _ => return Err(()),
        };
        // 数・名前の直後に名前・数字・`.`・引用符が続くもの (`1and`、`2x`、`1_000`、`0x10`、`1.2.3`) は
        // 受け付けない
        let wordish = matches!(
            t,
            ATok::Val(AVal::Int(_) | AVal::Float(_)) | ATok::And | ATok::Or | ATok::Not
        );
        if wordish
            && let Some(&next) = b.get(i + n)
            && (next.is_ascii_alphanumeric()
                || next == b'_'
                || next == b'.'
                || next == b'\''
                || next == b'"')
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
    fn peek(&self) -> Option<&ATok> {
        self.toks.get(self.pos)
    }

    fn at(&self, t: &ATok) -> bool {
        self.peek() == Some(t)
    }

    fn enter(&mut self) -> Result<(), ()> {
        self.depth += 1;
        if self.depth > MAX_ASSERT_DEPTH {
            return Err(());
        }
        Ok(())
    }

    /// `or` (Python: 左が真なら左の値、偽なら右の値)。
    fn or_expr(&mut self) -> Result<AVal, ()> {
        let mut v = self.and_expr()?;
        while self.at(&ATok::Or) {
            self.pos += 1;
            let r = self.and_expr()?;
            if !v.truthy() {
                v = r;
            }
        }
        Ok(v)
    }

    /// `and` (Python: 左が偽なら左の値、真なら右の値)。
    fn and_expr(&mut self) -> Result<AVal, ()> {
        let mut v = self.not_expr()?;
        while self.at(&ATok::And) {
            self.pos += 1;
            let r = self.not_expr()?;
            if v.truthy() {
                v = r;
            }
        }
        Ok(v)
    }

    /// `not` (比較より優先順位が低い)。
    fn not_expr(&mut self) -> Result<AVal, ()> {
        if self.at(&ATok::Not) {
            self.pos += 1;
            self.enter()?;
            let v = self.not_expr()?;
            self.depth -= 1;
            return Ok(AVal::Int(i128::from(!v.truthy())));
        }
        self.comparison()
    }

    /// 比較の連鎖 (`a < b < c` は `a < b and b < c`)。
    fn comparison(&mut self) -> Result<AVal, ()> {
        let mut left = self.unary()?;
        let mut result = true;
        let mut any = false;
        while let Some(&ATok::Cmp(op)) = self.peek() {
            self.pos += 1;
            let right = self.unary()?;
            // Python は偽になった時点で残りを評価しないが、ここでは型の誤り (TypeError) を
            // 決定的にするため全部評価する
            result &= compare(op, &left, &right)?;
            any = true;
            left = right;
        }
        if any {
            Ok(AVal::Int(i128::from(result)))
        } else {
            Ok(left)
        }
    }

    /// 単項の `+`/`-` と原子 (数、文字列 (隣り合う文字列は連結)、`True`/`False`、括弧)。
    fn unary(&mut self) -> Result<AVal, ()> {
        match self.peek() {
            Some(ATok::Minus) | Some(ATok::Plus) => {
                let neg = self.at(&ATok::Minus);
                self.pos += 1;
                self.enter()?;
                let v = self.unary()?;
                self.depth -= 1;
                match (neg, v) {
                    (_, AVal::Str(_)) => Err(()),
                    (false, v) => Ok(v),
                    (true, AVal::Int(v)) => v.checked_neg().map(AVal::Int).ok_or(()),
                    (true, AVal::Float(v)) => Ok(AVal::Float(-v)),
                }
            }
            Some(ATok::Val(AVal::Str(_))) => {
                let mut s = String::new();
                while let Some(ATok::Val(AVal::Str(p))) = self.peek() {
                    s.push_str(p);
                    self.pos += 1;
                }
                Ok(AVal::Str(s))
            }
            Some(ATok::Val(v)) => {
                let v = v.clone();
                self.pos += 1;
                Ok(v)
            }
            Some(ATok::LParen) => {
                self.pos += 1;
                self.enter()?;
                let v = self.or_expr()?;
                self.depth -= 1;
                if !self.at(&ATok::RParen) {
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

/// パーサの `UN0001` のうち、SystemVerilog の構文を表すもののメッセージの接頭辞。
///
/// パーサは SystemVerilog の構文の `UN0001` を「`SystemVerilog <構文> is not supported yet (...)`」の形で
/// 出す。同じ `UN0001` でも 1364-2005 にある構文 (UDP、`config`、ライブラリの対応表、選択の付いた
/// 階層名) のメッセージはこの接頭辞で始まらないので、部分集合から外さない (M1 plan.md §8.3 (d))。
pub const SV_SYNTAX_FEATURE_PREFIX: &str = "UN0001: SystemVerilog ";

/// ケースを Parse の runner と同じ設定 ([`config_for`]) でプリプロセス + パースし、結果が
/// SystemVerilog の構文の `Unsupported` (最初のエラー (発行順) が `UN0001` で、メッセージが
/// `SystemVerilog ` で始まる) なら、その構文の説明 (`syntax:SystemVerilog block end label` 等)。
///
/// 結果が `Pass`、`Fail` (`PP`/`SY` 等)、`Timeout`、1364-2005 の構文の `UN0001`、`UN0001` 以外の `UN`
/// なら `None` (外さない)。フロントエンドの panic とチェックアウトの誤りはエラー (選択全体を中止する)。
pub fn sv_syntax_reason(case: &TestCase, env: &RunEnv) -> Result<Option<String>, Error> {
    let cfg = config_for(case, env)?;
    let out =
        catch_unwind(AssertUnwindSafe(|| run_frontend(&cfg, FrontStage::Parse))).map_err(|p| {
            Error::Other(format!(
                "{}: frontend panicked while selecting the subset: {}",
                case.id,
                panic_message(&*p)
            ))
        })?;
    Ok(match outcome_of(&out, env) {
        StageOutcome::Unsupported { feature } if feature.starts_with(SV_SYNTAX_FEATURE_PREFIX) => {
            Some(format!("syntax:{}", &feature["UN0001: ".len()..]))
        }
        _ => None,
    })
}

/// 部分集合の規則 `m1` (M1 plan.md §8.3)。
///
/// 次のどれかに当たるケースを外す (理由は [`SubsetRule::exclusion_reason`] の値。上から順に判定):
/// 1. `uvm` タグ (`uvm`)。
/// 2. どれかのファイルに SystemVerilog にしか無い字句がある ([`sv_only_reason`]。`kw:logic` 等)。
/// 3. sv-sim のパーサが SystemVerilog の構文として `UN0001` を出す ([`sv_syntax_reason`]。
///    `syntax:...`。M1-T31)。名前の無いブロックの中の宣言、終わりのラベル、文のラベル、`edge`、
///    ストリーミング連結、コンパイル単位の宣言のように、字句だけでは分からない 1800 の構文。
pub struct M1Rule;

impl SubsetRule for M1Rule {
    fn name(&self) -> &str {
        "m1"
    }

    fn includes(&self, case: &TestCase, env: &RunEnv) -> Result<bool, Error> {
        Ok(self.exclusion_reason(case, env)?.is_none())
    }

    fn exclusion_reason(&self, case: &TestCase, env: &RunEnv) -> Result<Option<String>, Error> {
        if is_uvm(case) {
            return Ok(Some("uvm".into()));
        }
        let guard = CheckoutGuard::new(&env.checkout_dir)?;
        for f in &case.files {
            let text = guard.read(f)?;
            if let Some(r) = sv_only_reason(&text) {
                return Ok(Some(r));
            }
        }
        sv_syntax_reason(case, env)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use svsim_corpus::compare::{CAT_END_MISMATCH, CAT_MISMATCH, CAT_NOTHING_COMPARED};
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

    // M1 plan.md §8.3 (d) (M1-T31): パーサが SystemVerilog の構文として UN0001 を出すケースを外す。
    // 1364-2005 の構文の UN0001 (UDP §29 等)、UN0001 より前のエラー (PP・SY) のケースは外さない
    #[test]
    fn m1_rule_syntax() {
        let (_d, env) = setup(&[
            (
                "ok.v",
                "module m; reg r; initial begin : b reg q; end endmodule\n",
            ),
            // 1800-2023 §9.3.4 ブロックの終わりのラベル (1364-2005 A.6.3 の seq_block に無い)
            (
                "endlab.v",
                "module m; initial begin : b end : b endmodule\n",
            ),
            // 1800-2023 §9.3.1 名前の無いブロックの中の宣言 (1364-2005 A.6.3 は名前付きだけ)
            (
                "unnamed.v",
                "module m; initial begin reg r; end endmodule\n",
            ),
            // 1800-2023 §9.4.2 `edge` イベント (1364-2005 A.6.5 event_expression に無い)
            (
                "edge.v",
                "module m; reg c; always @(edge c) c = 0; endmodule\n",
            ),
            // 1800-2023 §23.2 モジュールの終わりのラベル
            ("modlab.v", "module m; endmodule : m\n"),
            // 1364-2005 §8 UDP は 1364 の構文なので、UN0001 でも外さない
            (
                "udp.v",
                "primitive p(o, a); output o; input a;\ntable 0 : 1; 1 : 0; endtable\nendprimitive\n",
            ),
            // UDP の UN0001 が先 (発行順) なら、後ろの SV の構文があっても外さない
            (
                "udp_then_sv.v",
                "primitive p(o, a); output o; input a;\ntable 0 : 1; endtable\nendprimitive\n\
                 module m; initial begin reg r; end endmodule\n",
            ),
            // 構文エラー (SY0002) が先
            (
                "sy.v",
                "module m; wire a endmodule\nmodule n; initial begin reg r; end endmodule\n",
            ),
            // プリプロセスのエラー (PP0001) が先
            (
                "pp.v",
                "`undefined_macro\nmodule m; initial begin reg r; end endmodule\n",
            ),
            ("bit.v", "module m; bit a; endmodule\n"),
            // include したファイルの中の SV の構文も、Parse の runner と同じく見る
            ("inc.v", "`include \"h.vh\"\nmodule m; endmodule\n"),
            ("h.vh", "module h; initial begin reg r; end endmodule\n"),
        ]);
        let reason =
            |f: &str, tags: Option<&str>| M1Rule.exclusion_reason(&case(&[f], tags), &env).unwrap();
        assert_eq!(reason("ok.v", None), None);
        assert_eq!(
            reason("endlab.v", None).as_deref(),
            Some("syntax:SystemVerilog block end label")
        );
        assert_eq!(
            reason("unnamed.v", None).as_deref(),
            Some("syntax:SystemVerilog declaration in an unnamed block")
        );
        assert_eq!(
            reason("edge.v", None).as_deref(),
            Some("syntax:SystemVerilog `edge` event")
        );
        assert_eq!(
            reason("modlab.v", None).as_deref(),
            Some("syntax:SystemVerilog end label `: name`")
        );
        assert_eq!(
            reason("inc.v", None).as_deref(),
            Some("syntax:SystemVerilog declaration in an unnamed block")
        );
        for f in ["udp.v", "udp_then_sv.v", "sy.v", "pp.v"] {
            assert_eq!(reason(f, None), None, "{f}");
            assert!(M1Rule.includes(&case(&[f], None), &env).unwrap(), "{f}");
        }
        // UDP は Parse の runner では Unsupported (UN0001) だが、SV の構文ではない
        let pa = FrontendRunner {
            stage: Stage::Parse,
        };
        match pa.run(&case(&["udp.v"], None), &env) {
            StageOutcome::Unsupported { feature } => {
                assert!(feature.starts_with("UN0001: "), "{feature}");
                assert!(!feature.starts_with(SV_SYNTAX_FEATURE_PREFIX), "{feature}");
            }
            o => panic!("{o:?}"),
        }
        // 判定の順序: UVM、字句、構文
        assert_eq!(reason("endlab.v", Some("uvm")).as_deref(), Some("uvm"));
        assert_eq!(reason("bit.v", None).as_deref(), Some("kw:bit"));
        assert!(!M1Rule.includes(&case(&["endlab.v"], None), &env).unwrap());
        // 構文の判定でもチェックアウトの誤りは選択全体の中止
        let missing = RunEnv {
            checkout_dir: PathBuf::from("/nonexistent/checkout/dir"),
        };
        assert!(sv_syntax_reason(&case(&["ok.v"], None), &missing).is_err());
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
        // M1-T18-fix M-1: 実数 (int と float は数として比較)
        assert_eq!(t("(20.000000 == 20.0)"), Ok(true));
        assert_eq!(t("(12.450000 == 12.45)"), Ok(true));
        assert_eq!(t("20 == 20.0"), Ok(true));
        assert_eq!(t("1.5 > 1"), Ok(true));
        assert_eq!(t("-2.5 < -2"), Ok(true));
        assert_eq!(
            t("1e3 == 1000 and .5 == 0.5 and 1. == 1 and 2.5E-1 == 0.25"),
            Ok(true)
        );
        assert_eq!(t("0.0"), Ok(false));
        assert_eq!(t("not 0.0"), Ok(true));
        // 文字列: == != と辞書順、文字列と数の == は偽、!= は真
        assert_eq!(t("('somestring' == 'somestring')"), Ok(true));
        assert_eq!(t("(\"ab\" == 'ab')"), Ok(true));
        assert_eq!(t("'ff' == 'fe'"), Ok(false));
        assert_eq!(t("'a' < 'b' < 'c'"), Ok(true));
        assert_eq!(t("'B' < 'a'"), Ok(true));
        assert_eq!(t("'abc' >= 'abd'"), Ok(false));
        assert_eq!(t("'1' == 1"), Ok(false));
        assert_eq!(t("'1' != 1"), Ok(true));
        assert_eq!(t("('ab' 'c') == 'abc'"), Ok(true));
        assert_eq!(t("'it\\'s' == \"it's\""), Ok(true));
        assert_eq!(t("''"), Ok(false));
        assert_eq!(t("(('%h' == 'ff') and ('00' == '00'))"), Ok(false));
        assert_eq!(t("('0000_0000' == '0000_0000')"), Ok(true));
        for bad in [
            "'a' < 1",
            "-'a'",
            "'abc",
            "\"abc'",
            "1_000 == 1000",
            "0x10 == 16",
            "1.2.3 == 1",
            "inf == inf",
            "nan",
            "r'a' == 'a'",
            "1e == 1",
            ". == 1",
            "170141183460469231731687303715884105728 == 1",
        ] {
            assert_eq!(t(bad), Err(()), "{bad:?}");
        }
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
            Err(AssertFailure::False(":assert: ('%s' == 'abc')".into()))
        );
        assert_eq!(check_asserts(":assert:('abc' == 'abc')\n"), Ok(()));
        assert_eq!(
            check_asserts(":assert: (x == 1)\n"),
            Err(AssertFailure::Unparsable(":assert: (x == 1)".into()))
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
            ("un.v", "module top; string s; endmodule\n"),
        ]);
        let el = CompileRunner::default();
        let sim = SimulateRunner::default();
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

    // m-6: Simulate は同じ組の Elaborate のコンパイル結果を使い回す (入れ物は空に戻る)
    #[test]
    fn simulate_reuses_compile_result() {
        let (_d, env) = setup(&[(
            "ok.v",
            "module top; initial $display(\":assert: (1 == 1)\"); endmodule\n",
        )]);
        let (el, sim, _) = compile_runners();
        let c = case_target(&["ok.v"], Stage::Simulate, None);
        assert_eq!(el.run(&c, &env), StageOutcome::Pass);
        assert_eq!(lock_cache(&sim.cache).len(), 1);
        assert_eq!(sim.run(&c, &env), StageOutcome::Pass);
        assert!(lock_cache(&sim.cache).is_empty());
        // target が Elaborate のケースは入れない
        let e = case_target(&["ok.v"], Stage::Elaborate, None);
        assert_eq!(el.run(&e, &env), StageOutcome::Pass);
        assert!(lock_cache(&sim.cache).is_empty());
        // 入れ物に無ければ自分でコンパイルする
        assert_eq!(sim.run(&c, &env), StageOutcome::Pass);
    }

    fn compare_case(file: &str, spec: CompareSpec) -> TestCase {
        let mut c = case_target(&[file], Stage::Compare, None);
        c.id = format!("t/{file}");
        spec.write_meta(&mut c.meta);
        c
    }

    fn outcome_kind(o: &StageOutcome) -> (&'static str, String) {
        match o {
            StageOutcome::Pass => ("Pass", String::new()),
            StageOutcome::Fail { category, .. } => ("Fail", category.clone()),
            _ => ("Other", format!("{o:?}")),
        }
    }

    // M2-T4 (test-plan TC54): Compare の runner。ゴールド・unordered・PASSED の行・diff= の出力ファイル
    #[test]
    fn compare_runner_outcomes() {
        let (_d, env) = setup(&[
            (
                "pass.v",
                "module top; initial begin $display(\"x = %0d\", 3); $display(\"PASSED\"); $finish; end endmodule\n",
            ),
            (
                "fail.v",
                "module top; initial begin $display(\"FAILED\"); end endmodule\n",
            ),
            (
                "vcd.v",
                "module top; reg a; initial begin $dumpfile(\"work/t.vcd\"); $dumpvars(0, top); a = 0; #1 a = 1; end endmodule\n",
            ),
            (
                "gold/pass.gold",
                "x = 3\r\nPASSED\r\ntop.v:1: $finish called at 0 (1s)\n",
            ),
            ("gold/pass-bad.gold", "x = 4\nPASSED\n"),
            (
                "gold/pass-unord.gold",
                "PASSED\nx = 3\ntop.v:1: $finish called at 0 (1s)\n",
            ),
            ("gold/vcd-any.vcd", "anything\n"),
        ]);
        let (el, sim, cmp) = compile_runners();
        assert_eq!(cmp.stage(), Stage::Compare);
        let run = |c: &TestCase| {
            assert_eq!(el.run(c, &env), StageOutcome::Pass, "{}", c.id);
            assert_eq!(sim.run(c, &env), StageOutcome::Pass, "{}", c.id);
            cmp.run(c, &env)
        };
        let gold = |g: &str, unordered| CompareSpec::Gold {
            gold: g.into(),
            unordered,
        };
        // #1 一致 (正規化: CRLF と Icarus の $finish の行)
        assert_eq!(
            run(&compare_case("pass.v", gold("gold/pass.gold", false))),
            StageOutcome::Pass
        );
        // #2 1 行違う
        let o = run(&compare_case("pass.v", gold("gold/pass-bad.gold", false)));
        assert_eq!(outcome_kind(&o), ("Fail", CAT_MISMATCH.into()));
        let StageOutcome::Fail { message, .. } = &o else {
            unreachable!()
        };
        assert!(
            message.starts_with("line 1: expected \"x = 4\", got \"x = 3\""),
            "{message}"
        );
        // #4 unordered
        assert_eq!(
            run(&compare_case("pass.v", gold("gold/pass-unord.gold", true))),
            StageOutcome::Pass
        );
        assert_eq!(
            outcome_kind(&run(&compare_case(
                "pass.v",
                gold("gold/pass-unord.gold", false)
            )))
            .0,
            "Fail"
        );
        // ゴールドが無い
        assert_eq!(
            outcome_kind(&run(&compare_case("pass.v", gold("gold/nope.gold", false)))),
            ("Fail", CAT_GOLD_MISSING.into())
        );
        // #6 ゴールドの無いケース: PASSED の行
        assert_eq!(
            run(&compare_case("pass.v", CompareSpec::Passed)),
            StageOutcome::Pass
        );
        assert_eq!(
            outcome_kind(&run(&compare_case("fail.v", CompareSpec::Passed))),
            ("Fail", CAT_NO_PASSED.into())
        );
        // #5 diff=: VCD は作業ディレクトリに書かれる (中身は違うので不一致)。書かれないファイルは output-missing
        let file = |out: &str, g: Option<&str>| CompareSpec::File {
            output: out.into(),
            gold: g.map(str::to_string),
            skip: 0,
        };
        assert_eq!(
            outcome_kind(&run(&compare_case(
                "vcd.v",
                file("work/t.vcd", Some("gold/vcd-any.vcd"))
            ))),
            ("Fail", CAT_MISMATCH.into())
        );
        assert_eq!(
            outcome_kind(&run(&compare_case(
                "vcd.v",
                file("work/other.vcd", Some("gold/vcd-any.vcd"))
            ))),
            ("Fail", CAT_OUTPUT_MISSING.into())
        );
        assert_eq!(
            outcome_kind(&run(&compare_case("vcd.v", file("work/t.vcd", None)))),
            ("Fail", CAT_GOLD_MISSING.into())
        );
        // VCD はチェックアウトには書かない
        assert!(!env.checkout_dir.join("work/t.vcd").exists());
        // 入れ物は空に戻る (作業ディレクトリは消える)
        assert!(lock_captures(&cmp.captures).is_empty());
        // 照合の指定の無いケースは NotImplemented、Simulate を経ていなければ no-output
        let mut c = case_target(&["pass.v"], Stage::Compare, None);
        assert_eq!(cmp.run(&c, &env), StageOutcome::NotImplemented);
        CompareSpec::Passed.write_meta(&mut c.meta);
        assert_eq!(
            outcome_kind(&cmp.run(&c, &env)),
            ("Fail", CAT_NO_OUTPUT.into())
        );
    }

    // M2-T4-fix の 1、2、5 (§20.2): Icarus のゴールドとの $finish の時刻・有無、バイト、1 行も比べない diff=。
    // 直す前はどれも Pass になった。時刻は設計全体の精度の刻み (§3.14.3)
    #[test]
    fn compare_runner_is_strict() {
        let (d, env) = setup(&[
            (
                "f.v",
                "`timescale 1ns/1ps\nmodule top; initial begin $display(\"a\"); #25 $finish; end endmodule\n",
            ),
            (
                "f0.v",
                "module top; initial begin $display(\"a\"); $finish(0); end endmodule\n",
            ),
            (
                "vcd.v",
                "module top; reg a; initial begin $dumpfile(\"t.vcd\"); $dumpvars(0, top); a = 0; end endmodule\n",
            ),
            (
                "byte.v",
                "module top; initial $display(\"%c\", 8'hfe); endmodule\n",
            ),
            ("g/ok", "a\nf.v:2: $finish called at 25000 (1ps)\n"),
            ("g/ns", "a\nf.v:2: $finish called at 25 (1ns)\n"),
            ("g/none", "a\n"),
            ("g/any", "x\n"),
        ]);
        std::fs::write(d.path().join("g/byte"), b"\xff\n").unwrap();
        std::fs::write(d.path().join("g/byte-ok"), b"\xfe\n").unwrap();
        let (el, sim, cmp) = compile_runners();
        let run = |f: &str, spec: CompareSpec| {
            let c = compare_case(f, spec);
            assert_eq!(el.run(&c, &env), StageOutcome::Pass, "{f}");
            assert_eq!(sim.run(&c, &env), StageOutcome::Pass, "{f}");
            outcome_kind(&cmp.run(&c, &env)).1
        };
        let gold = |g: &str| CompareSpec::Gold {
            gold: g.into(),
            unordered: false,
        };
        assert_eq!(run("f.v", gold("g/ok")), "");
        assert_eq!(run("f.v", gold("g/ns")), CAT_END_MISMATCH);
        assert_eq!(run("f.v", gold("g/none")), CAT_END_MISMATCH);
        assert_eq!(run("f0.v", gold("g/none")), "");
        assert_eq!(run("f0.v", gold("g/ok")), CAT_END_MISMATCH);
        assert_eq!(run("byte.v", gold("g/byte")), CAT_MISMATCH);
        assert_eq!(run("byte.v", gold("g/byte-ok")), "");
        let file = CompareSpec::File {
            output: "t.vcd".into(),
            gold: Some("g/any".into()),
            skip: 10_000,
        };
        assert_eq!(run("vcd.v", file), CAT_NOTHING_COMPARED);
    }

    // M2-T4-fix の 3: 標準出力と VCD の上限。直す前は上限が無く Pass (または燃料切れまで溜め続けた)
    #[test]
    fn output_limits() {
        let (_d, env) = setup(&[
            (
                "out.v",
                "module top; initial begin repeat (10) $display(\"123456789\"); $display(\"PASSED\"); end endmodule\n",
            ),
            (
                "loop.v",
                "module top; initial forever #(41'h100_0000_0000) $display(\"123456789\"); endmodule\n",
            ),
            (
                "vcd.v",
                "module top; reg [31:0] a; initial begin $dumpfile(\"t.vcd\"); $dumpvars(0, top); a = 0; repeat (1000) #1 a = a + 1; $display(\"PASSED\"); end endmodule\n",
            ),
        ]);
        let go = |f: &str, stdout: u64, vcd: u64| {
            let (el, sim, _cmp) = compile_runners_with(OutputLimits { stdout, vcd });
            let c = compare_case(f, CompareSpec::Passed);
            assert_eq!(el.run(&c, &env), StageOutcome::Pass);
            let o = sim.run(&c, &env);
            let kept = lock_captures(&sim.captures).len();
            assert_eq!(kept, usize::from(o == StageOutcome::Pass), "{f}");
            o
        };
        let limit = |what: &str, n: u64| StageOutcome::Fail {
            category: OUTPUT_LIMIT.into(),
            message: format!("the {what} is larger than {n} bytes"),
        };
        // 10 * 10 + 7 = 107 バイト。ちょうど上限なら合格
        assert_eq!(go("out.v", 107, 0), StageOutcome::Pass);
        assert_eq!(go("out.v", 106, 0), limit("standard output", 106));
        assert_eq!(go("vcd.v", 100, 1 << 20), StageOutcome::Pass);
        assert_eq!(go("vcd.v", 100, 2000), limit("VCD", 2000));
        // 終わらないケース (2^40 ごとに表示して最大時刻に達する): 上限を超えていれば Timeout より優先する
        assert_eq!(go("loop.v", 1 << 20, 0), StageOutcome::Timeout);
        assert_eq!(go("loop.v", 1000, 0), limit("standard output", 1000));
    }

    // 上限を超えた後は溜めない (後の短い出力も捨てる)
    #[test]
    fn capped_sink_stops_at_the_limit() {
        let b = ByteBudget::new(5);
        let mut s = CappedSink::new(b.clone());
        s.write_stdout(b"123");
        s.write_stdout(b"45");
        assert!(!b.exceeded());
        s.write_stdout(b"678");
        s.write_stdout(b"");
        assert!(b.exceeded());
        assert_eq!(s.take(), b"12345");
    }

    /// 同じ時刻に別々の `WorkDirs` を作っても名前が衝突しない (CI でまれに `File exists` で失敗した)。
    #[test]
    fn work_dir_roots_do_not_collide() {
        std::thread::scope(|sc| {
            for _ in 0..8 {
                sc.spawn(|| {
                    for _ in 0..200 {
                        WorkDirs::default().create().unwrap();
                    }
                });
            }
        });
    }

    // M2-T4 (TC54 #9): ケースごとの作業ディレクトリ。Simulate が Pass でなければすぐ消え、Compare の後も消える
    #[test]
    fn work_dirs_are_per_case_and_removed() {
        let (_d, env) = setup(&[
            (
                "w.v",
                "module top; initial begin $dumpfile(\"work/t.vcd\"); $dumpvars(0, top); $display(\"PASSED\"); end endmodule\n",
            ),
            ("bad.v", "module top; nosuch u(); endmodule\n"),
        ]);
        let (el, sim, cmp) = compile_runners();
        let base;
        {
            let c = compare_case("w.v", CompareSpec::Passed);
            assert_eq!(el.run(&c, &env), StageOutcome::Pass);
            assert_eq!(sim.run(&c, &env), StageOutcome::Pass);
            let dir = lock_captures(&sim.captures)[&c.id]
                .work
                .path()
                .to_path_buf();
            assert!(dir.join("work/t.vcd").is_file());
            base = dir.parent().unwrap().to_path_buf();
            // 2 つ目のケースは別のディレクトリ (前のケースのファイルは見えない)
            let mut c2 = c.clone();
            c2.id = "t/w2".into();
            assert_eq!(sim.run(&c2, &env), StageOutcome::Pass);
            let dir2 = lock_captures(&sim.captures)[&c2.id]
                .work
                .path()
                .to_path_buf();
            assert_ne!(dir, dir2);
            assert_eq!(cmp.run(&c, &env), StageOutcome::Pass);
            assert!(!dir.exists());
            assert!(dir2.exists());
            assert_eq!(cmp.run(&c2, &env), StageOutcome::Pass);
            assert!(!dir2.exists());
            // Simulate が Pass でないケースは入れ物に入れず、ディレクトリも残さない
            // (Elaborate を経ずに Simulate が自分でコンパイルして失敗する)
            let r = compare_case("bad.v", CompareSpec::Passed);
            assert_ne!(sim.run(&r, &env), StageOutcome::Pass);
            assert!(lock_captures(&sim.captures).is_empty());
            assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0);
        }
        // runner を捨てると親のディレクトリも消える
        drop((el, sim, cmp));
        assert!(!base.exists());
    }

    // 作業ディレクトリの外には VCD を書かない
    #[test]
    fn work_vcd_opener_stays_inside() {
        let d = tempfile::tempdir().unwrap();
        let mut o = WorkVcdOpener::new(d.path(), ByteBudget::new(100));
        assert!(o.open("a/b.vcd").is_ok());
        assert!(d.path().join("a/b.vcd").is_file());
        for bad in ["../x.vcd", "/tmp/x.vcd", "a/../../x.vcd", ""] {
            assert!(o.open(bad).is_err(), "{bad}");
        }
    }

    // M-1: sv-tests の 20.5--itor、20.5--real-bits-conv、22.5.1--define_and_resetall の形
    #[test]
    fn real_and_string_asserts_in_simulation() {
        let (_d, env) = setup(&[
            (
                "itor.v",
                "module top(); initial begin $display(\":assert: (%f == 20.0)\", $itor(20)); end endmodule\n",
            ),
            (
                "bits.v",
                "module top(); initial begin $display(\":assert: (%f == 12.45)\", $bitstoreal($realtobits(12.45))); end endmodule\n",
            ),
            (
                "str.v",
                "`define SOMESTRING \"somestring\"\n`resetall\nmodule top (); initial begin $display(\":assert:('%s' == '%s')\", `SOMESTRING, \"somestring\"); end endmodule\n",
            ),
        ]);
        let sim = SimulateRunner::default();
        for f in ["itor.v", "bits.v", "str.v"] {
            assert_eq!(
                sim.run(&case_target(&[f], Stage::Simulate, None), &env),
                StageOutcome::Pass,
                "{f}"
            );
        }
    }
}
