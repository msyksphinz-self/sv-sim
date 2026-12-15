//! `svsim-cli` の結合テストの共通部品 (M1-T19)。
//!
//! - 設計集 (`tests/designs`) とリポジトリの場所。
//! - 作業用の一時ディレクトリへの複写 (テストは `tests/designs` の中にファイルを残さない)。
//! - `svsim` の実行ファイル (cargo が作るもの) を制限時間付きで起動する。
//!
//! 各テストのバイナリが `mod common;` で取り込む。全部の関数を使うとは限らないので `dead_code` を許す。

#![allow(dead_code)]

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use svsim_difftest::designs::{Design, discover};

/// リポジトリのルート (`crates/svsim-cli` の 2 つ上)。
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repository root")
}

/// 設計集のディレクトリ。
pub fn designs_dir() -> PathBuf {
    repo_root().join("tests/designs")
}

/// 設計集の全設計 (名前のバイト順)。`meta.toml` の誤りがあれば panic する (設計集の誤りは
/// 差分テストを走らせる前に直すべきもの)。
pub fn all_designs() -> Vec<Design> {
    discover(&designs_dir())
        .expect("read tests/designs")
        .into_iter()
        .map(|(n, d)| d.unwrap_or_else(|e| panic!("design {n}: {e}")))
        .collect()
}

/// sv-sim が実行できる設計 (`svsim_pending` の無いもの。名前のバイト順)。決定性・性能・頑健性の
/// テストはこちらを使う (対応待ちの設計は未対応の診断で止まるだけなので意味が無い)。
pub fn runnable_designs() -> Vec<Design> {
    all_designs()
        .into_iter()
        .filter(|d| d.meta.svsim_pending.is_none())
        .collect()
}

/// 名前で 1 つの設計を引く。
pub fn design(name: &str) -> Design {
    all_designs()
        .into_iter()
        .find(|d| d.name == name)
        .unwrap_or_else(|| panic!("no design `{name}` in tests/designs"))
}

/// ディレクトリの中身 (ファイルとサブディレクトリ) を再帰的に `to` に写す (シンボリックリンクは
/// 辿らずに無視する)。
pub fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    let mut ents: Vec<_> = fs::read_dir(from)?.collect::<Result<_, _>>()?;
    ents.sort_by_key(|e| e.file_name());
    for e in ents {
        let ty = e.file_type()?;
        let dst = to.join(e.file_name());
        if ty.is_dir() {
            copy_tree(&e.path(), &dst)?;
        } else if ty.is_file() {
            fs::copy(e.path(), &dst)?;
        }
    }
    Ok(())
}

/// 1 回の `svsim` の実行の結果。
#[derive(Debug, Clone)]
pub struct RunOutput {
    /// 終了コード (`None` はシグナルで終わった、または制限時間で殺した)。
    pub code: Option<i32>,
    /// 制限時間を超えて殺したか。
    pub timed_out: bool,
    /// 標準出力 (バイト列)。
    pub stdout: Vec<u8>,
    /// 標準エラー。
    pub stderr: String,
    /// 実行にかかった時間。
    pub elapsed: Duration,
}

impl RunOutput {
    /// 標準出力 (UTF-8 として不正なバイトは置き換える)。
    pub fn stdout_str(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    /// panic (Rust の panic の終了コード 101) で終わったか。
    pub fn panicked(&self) -> bool {
        self.code == Some(101) || self.stderr.contains("panicked at")
    }

    /// 標準エラーの先頭 `n` 行 (報告用)。
    pub fn stderr_head(&self, n: usize) -> String {
        self.stderr.lines().take(n).collect::<Vec<_>>().join("\n")
    }
}

/// `svsim` を `cwd` で起動し、終わるか `timeout` まで待つ。標準出力・標準エラーは `cwd` の外の
/// 一時ファイルに受ける (パイプの詰まりを避けるため)。標準入力は空。
pub fn run_svsim(cwd: &Path, args: &[String], timeout: Duration) -> RunOutput {
    run_svsim_env(cwd, args, timeout, &[])
}

/// [`run_svsim`] に環境変数を足したもの。
pub fn run_svsim_env(
    cwd: &Path,
    args: &[String],
    timeout: Duration,
    env: &[(&str, &str)],
) -> RunOutput {
    let cap = tempfile::tempdir().expect("tempdir for captured output");
    let out_p = cap.path().join("stdout");
    let err_p = cap.path().join("stderr");
    let out_f = fs::File::create(&out_p).expect("create stdout file");
    let err_f = fs::File::create(&err_p).expect("create stderr file");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_svsim"));
    cmd.current_dir(cwd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(out_f))
        .stderr(Stdio::from(err_f));
    for (k, v) in env {
        cmd.env(k, v);
    }
    let start = Instant::now();
    let mut child = cmd.spawn().expect("spawn svsim");
    let mut timed_out = false;
    let status = loop {
        match child.try_wait().expect("wait svsim") {
            Some(s) => break Some(s),
            None if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                timed_out = true;
                break None;
            }
            None => std::thread::sleep(Duration::from_millis(1)),
        }
    };
    let elapsed = start.elapsed();
    RunOutput {
        code: status.and_then(|s| s.code()),
        timed_out,
        stdout: fs::read(&out_p).unwrap_or_default(),
        stderr: String::from_utf8_lossy(&fs::read(&err_p).unwrap_or_default()).into_owned(),
        elapsed,
    }
}

/// 設計を実行する `svsim run` の引数 (`-top`、`+define+`、ファイル、plusargs、追加の引数)。
/// ファイルは作業ディレクトリ (設計を写した先) からの相対パス。
pub fn design_args(d: &Design, extra: &[String]) -> Vec<String> {
    let mut a = vec!["run".to_string(), "-top".into(), d.meta.top.clone()];
    for def in &d.meta.defines {
        a.push(format!("+define+{def}"));
    }
    a.extend(d.files.iter().cloned());
    a.extend(d.meta.plusargs.iter().cloned());
    a.extend(extra.iter().cloned());
    a
}

/// 設計を新しい一時ディレクトリに写して `svsim run` で実行する。戻り値の一時ディレクトリには
/// 設計が書いたファイル (VCD 等) が残る (落とすと消える)。
pub fn run_design(d: &Design, extra: &[String]) -> (tempfile::TempDir, RunOutput) {
    let work = tempfile::tempdir().expect("work dir");
    copy_tree(&d.dir, work.path()).expect("copy design");
    let out = run_svsim(
        work.path(),
        &design_args(d, extra),
        Duration::from_secs(d.meta.timeout_sec()),
    );
    (work, out)
}

/// 作業者の並列数 (テストの中で設計を並列に実行する)。
pub fn workers() -> usize {
    std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .clamp(1, 8)
}

/// `items` を `workers()` 本のスレッドで処理し、結果を入力の順に返す (報告の順を決定的にする)。
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<R>>> = Mutex::new((0..items.len()).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..workers().min(items.len().max(1)) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    if i >= items.len() {
                        break;
                    }
                    let r = f(&items[i]);
                    results.lock().unwrap()[i] = Some(r);
                }
            });
        }
    });
    results
        .into_inner()
        .unwrap()
        .into_iter()
        .map(|r| r.expect("every item processed"))
        .collect()
}

// ---- プロセス内での実行 (内容ハッシュ・スナップショット用。B-5、B-9) ----

use std::sync::{Arc, Mutex, MutexGuard};

use svsim_driver::compile::{CompileConfig, CompileOutput, CompileStage, compile};
use svsim_driver::options::parse_args;
use svsim_driver::simulate::sim_options;
use svsim_interp::exec::Interp;
use svsim_runtime::{MemorySink, SimOptions, Simulation};

/// プロセスのカレントディレクトリを変える間の排他 (`$readmemh` の相対パスはカレントから読むため、
/// 設計を写した作業ディレクトリに移ってから実行する)。
static CWD_LOCK: Mutex<()> = Mutex::new(());

/// カレントディレクトリを `dir` に移し、落とすと元に戻す。
pub struct CwdGuard {
    old: PathBuf,
    _lock: MutexGuard<'static, ()>,
}

impl CwdGuard {
    /// `dir` に移る。
    pub fn enter(dir: &Path) -> CwdGuard {
        let lock = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let old = std::env::current_dir().expect("current dir");
        std::env::set_current_dir(dir).expect("enter work dir");
        CwdGuard { old, _lock: lock }
    }
}

impl Drop for CwdGuard {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.old);
    }
}

/// プロセス内でコンパイルした設計 (CLI と同じオプションの解釈・同じパイプライン)。
pub struct Compiled {
    /// コンパイルの結果。
    pub out: CompileOutput,
    /// 実行の設定 (`sim_options`)。
    pub sim: SimOptions,
}

/// 設計をカレントディレクトリでコンパイルする (`args` は `svsim run` の後ろの引数)。
/// 呼び出し側は [`CwdGuard`] で作業ディレクトリに移っていること。
pub fn compile_args(args: &[String]) -> Compiled {
    let parsed = parse_args(args, &|_| None).expect("arguments");
    let out = compile(
        &CompileConfig::from_options(&parsed.options),
        CompileStage::Mir,
    );
    assert!(
        out.mir.is_some(),
        "compile failed: {:?}",
        out.diags.iter().map(|d| d.code).collect::<Vec<_>>()
    );
    Compiled {
        out,
        sim: sim_options(&parsed.options),
    }
}

/// [`design_args`] から先頭の `run` を除いたもの (プロセス内の [`parse_args`] 用)。
pub fn design_args_inproc(d: &Design, extra: &[String]) -> Vec<String> {
    let mut a = design_args(d, extra);
    a.remove(0);
    a
}

/// コンパイル済みの設計から `Simulation` を作る (出力はメモリに溜める。VCD は書かない)。
pub fn new_sim(c: &Compiled) -> (Simulation<Interp>, MemorySink) {
    let g = c.out.mir.as_ref().expect("mir");
    let sink = MemorySink::new();
    let mut sim = Simulation::new(
        Arc::new(g.design.clone()),
        Interp::new(),
        c.sim.clone(),
        Box::new(sink.clone()),
    );
    sim.set_interner(Arc::clone(&c.out.interner));
    sim.set_source_map(Arc::clone(&c.out.sm));
    (sim, sink)
}
