//! フロントエンド (M1a): ファイルの読み込み → プリプロセス → 並列パース (plan.md §2.2、§3.6、§7.1)。
//!
//! # 流れ
//! 1. **読み込み** (R-24): 入力ファイルごとに、読む前に大きさを確かめ、`SourceFile` の上限 (4 GiB 未満)
//!    以上なら `DR0002`。無い・読めないファイルは `DR0001` (終了コード 2)。読み込みのフック
//!    ([`FrontendConfig::read_hook`]) があればそれで読む (コーパスの runner がチェックアウトの外に
//!    出ない検査を入れる。plan.md §8.6)。1 つでも読めなければプリプロセスに進まない。
//! 2. **プリプロセス**: ファイルを指定順に逐次処理する (マクロと指令の状態はファイルをまたいで有効。
//!    §22.5.1、§3.12.1)。
//! 3. **パース**: ファイルごとに独立なので、`jobs` 個のワーカーで並列に行う (`std::thread::scope`)。
//!    結果はファイルの順に並べ、診断は最後に [`DiagSink::into_sorted`] で並べるので、出力はワーカーの数にも
//!    完了の順にも依らない (決定性)。マクロ展開の中のトークンの構文エラーには、展開表から展開の注記を
//!    付ける (plan.md §3.3、test-plan TC28-21)。
//! 4. **打ち切り** (R-31): 各段階の終わりで、それまでのエラー診断の総数が `max_errors` 以上なら
//!    次の段階に進まず、件数を `DR0006` の注記 1 件で報告する。
//!
//! # スタック (plan.md §7.1、N-5)
//! 全体を [`FrontendConfig::stack_size`] (既定 [`DEFAULT_STACK_SIZE`] = 32 MiB) のスタックのスレッドで
//! 実行し、並列パースのワーカーも同じ大きさにする。sema 以降 ([`mod@crate::compile`]) も同じ大きさのスレッドで
//! 実行する。スタックは仮想メモリの予約なので、実際に使った分しか物理メモリを消費しない。
//!
//! 大きさは定数 [`DEFAULT_STACK_SIZE`] の 1 か所で決める (cli・コーパスの runner・テストはすべてこれを使う)。
//! 根拠 (debug ビルド、x86_64 Linux。上限ちょうどの入力を、大きさを変えたスタックのスレッドで通し、
//! 通る最小の大きさを 16 KiB 刻みの二分探索で求めた。スレッドの起動分を含む):
//!
//! | 入力 (上限ちょうど) | 段階 | 必要量 | 測定 |
//! |---|---|---|---|
//! | `max_nesting` (512) の呼び出しの入れ子 `f(f(...))` (パーサの最悪の形) | パースまで | 1.5 MiB 以下 | M1-T7 `tests/depth.rs` `stack_probe` |
//! | 左結合の連鎖 (`max_expr_depth` = 2048) | 全段 | 972 KiB | M1-T18 `compile_stack_probe` 形 0 |
//! | `?:` の連鎖 / `+` のパラメータ / 実数のパラメータ | 全段 | 908 / 956 / 956 KiB | 形 1〜3 |
//! | `==` / `&&` の連鎖、パラメータの `==` の連鎖 | 全段 | 1084 / 1147 / 1099 KiB | 形 4、5、7 |
//! | 選択の入れ子 `a[a[...]]` 510 段 | 全段 | 1211 KiB | 形 6 |
//! | 括弧 256 段と連鎖 | 全段 | 781 KiB | 形 8 |
//! | 関数呼び出しの入れ子 510 段 (`assign w = f(f(...))`) | 全段 | 1418 KiB | 形 9 |
//! | 定数関数の再帰 255 段 | 全段 | 1147 KiB | 形 10 |
//! | `begin` / `case` / `if` の入れ子 500 段、`fork` の入れ子 255 段 | 全段 | 1323 / 1195 / 733 / 733 KiB | 形 11〜14 |
//! | 定数関数の再帰 × 深い本体 (`SM0109` で止まる形) | 型検査 | 1323 KiB | M1-T11 `typeck_stack.rs` |
//!
//! 「全段」は本体側の MIR 生成 (M1-T14c) を含めた値 (M1-T18-fix で測り直した。T14c の前と同じ値で、本体側の
//! 生成は式の木の深さに比例するスタックを lowering・型検査より多くは使わない)。全段の最大は約 1.42 MiB
//! (形 9)、パースまでの最悪 (呼び出しの入れ子 512 段) は約 1.5 MiB。plan.md §7.1 の「全段の最大の 8 倍以上」
//! は 12 MiB で、32 MiB はその約 2.7 倍 (既知の最大の約 21 倍) の余裕を持たせた値。`tests/depth.rs` の
//! `full_pipeline_fits_in_an_eighth` が、全段の各形が `DEFAULT_STACK_SIZE / 8` (4 MiB) のスタックで通る
//! ことを確かめる (8 倍の余裕が崩れたら落ちる)。段階を変えたら `compile_stack_probe` で測り直す。
//!
//! panic はこの関数の呼び出し元に伝わる (`resume_unwind`)。コーパスの runner は `catch_unwind` で
//! 捕まえる (plan.md §8.1)。

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use svsim_common::diag::{DiagSink, Diagnostic, Severity};
use svsim_common::source::{FileOrigin, SourceMap, Span};
use svsim_preproc::{
    PreprocOptions, PreprocessedFile, Preprocessor, default_keywords_for_path, expansion_notes,
    sverilog_keywords,
};
use svsim_syntax::cst::SyntaxTree;
use svsim_syntax::keywords::KeywordVersion;
use svsim_syntax::parser::{ParseOptions, PreprocessedTokens, parse_file};
use svsim_syntax::token::{ExpnId, TokenStream};

use crate::codes;
use crate::options::{DEFAULT_MAX_ERRORS, Options};

/// フロントエンド・コンパイルのスレッドと並列パースのワーカーのスタックの大きさの既定値 (32 MiB)。
///
/// スタックの大きさを決める唯一の場所。根拠はモジュールの doc (全段の実測の最大 約 1.5 MiB の約 21 倍)。
pub const DEFAULT_STACK_SIZE: usize = 32 << 20;

/// 入力ファイルの大きさの上限 (この値以上は `DR0002`)。`SourceFile` のオフセットは `u32` (R-24)。
pub const MAX_FILE_SIZE: u64 = 1 << 32;

/// 読み込みのフック: パスを受け取り、内容か、エラーのメッセージを返す。
pub type ReadHook = Arc<dyn Fn(&Path) -> Result<Vec<u8>, String> + Send + Sync>;

/// フロントエンドの段階。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum FrontStage {
    /// ファイルの読み込み。
    Read,
    /// プリプロセス。
    Preprocess,
    /// パース。
    Parse,
}

impl FrontStage {
    /// 表示用の名前。
    pub fn as_str(self) -> &'static str {
        match self {
            FrontStage::Read => "reading files",
            FrontStage::Preprocess => "preprocessing",
            FrontStage::Parse => "parsing",
        }
    }
}

/// フロントエンドの設定。
#[derive(Clone)]
pub struct FrontendConfig {
    /// 入力ファイル (指定順)。
    pub files: Vec<PathBuf>,
    /// プリプロセッサのオプション (`+incdir+`、`+define+`、既定のキーワード表、燃料等)。
    pub preproc: PreprocOptions,
    /// パーサのオプション。
    pub parse: ParseOptions,
    /// 並列パースのワーカーの数 (0 = 使える CPU の数)。
    pub jobs: usize,
    /// エラー診断の総数の上限 (`--max-errors`)。0 なら上限なし。
    pub max_errors: usize,
    /// フロントエンドのスレッドとワーカーのスタックの大きさ。
    pub stack_size: usize,
    /// 読み込みのフック (無ければ `std::fs::read`)。大きさの検査はフックの前に行う。
    pub read_hook: Option<ReadHook>,
    /// 拡張子ごとのキーワード表 (`+systemverilogext+`、`+verilog2001ext+`。[`keyword_version_for`])。
    pub ext_keywords: Vec<(String, KeywordVersion)>,
}

impl std::fmt::Debug for FrontendConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrontendConfig")
            .field("files", &self.files)
            .field("preproc", &self.preproc)
            .field("parse", &self.parse)
            .field("jobs", &self.jobs)
            .field("max_errors", &self.max_errors)
            .field("stack_size", &self.stack_size)
            .field("read_hook", &self.read_hook.is_some())
            .finish()
    }
}

impl Default for FrontendConfig {
    fn default() -> Self {
        FrontendConfig {
            files: Vec::new(),
            preproc: PreprocOptions::default(),
            parse: ParseOptions::default(),
            jobs: 0,
            max_errors: DEFAULT_MAX_ERRORS,
            stack_size: DEFAULT_STACK_SIZE,
            read_hook: None,
            ext_keywords: Vec::new(),
        }
    }
}

impl FrontendConfig {
    /// `preprocess`/`parse` のコマンドの設定: [`FrontendConfig::from_options`] に加え、`--frontend-fuel` が
    /// 無ければ `--fuel` もフロントエンドの燃料にする (M1-T18-fix M-3)。
    pub fn from_options_front(o: &Options) -> FrontendConfig {
        let mut c = FrontendConfig::from_options(o);
        if o.frontend_fuel.is_none()
            && let Some(f) = o.fuel
        {
            c.preproc.fuel = f;
            c.parse.fuel = f;
        }
        c
    }

    /// コマンドラインのオプションから作る (`-sverilog`、`+incdir+`、`+define+`、`--jobs`、`--max-errors`、
    /// `--frontend-fuel`、`--trace-includes`)。`--fuel` は使わない (実行の燃料。`preprocess`/`parse` の
    /// コマンドは [`FrontendConfig::from_options_front`])。
    pub fn from_options(o: &Options) -> FrontendConfig {
        let mut preproc = PreprocOptions {
            incdirs: o.incdirs.clone(),
            defines: o.defines.clone(),
            trace_includes: o.trace_includes,
            default_keywords: if o.sverilog {
                sverilog_keywords
            } else {
                default_keywords_for_path
            },
            ..PreprocOptions::default()
        };
        let mut parse = ParseOptions::default();
        if let Some(f) = o.frontend_fuel {
            preproc.fuel = f;
            parse.fuel = f;
        }
        FrontendConfig {
            files: o.files.clone(),
            preproc,
            parse,
            jobs: o.jobs,
            max_errors: o.max_errors,
            ext_keywords: o.ext_keywords.clone(),
            ..FrontendConfig::default()
        }
    }
}

/// フロントエンドの結果。
#[derive(Debug)]
pub struct FrontendOutput {
    /// ソースマップ (入力ファイル、include したファイル、仮想ファイル)。
    pub sm: SourceMap,
    /// プリプロセスの結果 (入力ファイルの順)。プリプロセスまで進まなければ空。
    pub files: Vec<PreprocessedFile>,
    /// CST (入力ファイルの順)。パースまで進まなければ空。
    pub trees: Vec<SyntaxTree>,
    /// 全段階の診断 (決定的な順序: [`DiagSink::into_sorted`])。
    pub diags: Vec<Diagnostic>,
    /// 最後まで終えた段階 (読み込みにも失敗したら `None`)。
    pub completed: Option<FrontStage>,
    /// `max_errors` で打ち切ったか。
    pub hit_max_errors: bool,
    /// 発行順 (並べ替える前の順) で最初のエラー診断。プリプロセスは処理の順 (include の中身は include の
    /// 位置で)、パースはファイルの順・トークンの順に発行するので、「入力を先頭から読んで最初に出会った
    /// エラー」になる。コーパスの `Unsupported` の判定に使う (M1-T7-fix m-1)。
    pub first_emitted_error: Option<Diagnostic>,
}

impl FrontendOutput {
    /// エラー診断の件数。
    pub fn error_count(&self) -> usize {
        self.diags
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count()
    }

    /// 終了コード (plan.md §7.2): 使い方の誤り ([`codes::is_usage_error`]) があれば 2、
    /// エラーがあれば 1、無ければ 0。
    pub fn exit_code(&self) -> u8 {
        exit_code_of(&self.diags)
    }

    /// 最初のエラー診断 (決定的な順序 ([`DiagSink::into_sorted`]) で最初のもの。ファイル ID と位置の順なので、
    /// include したファイルの中の診断は include する側の診断より後になる)。発行順の最初は
    /// [`FrontendOutput::first_emitted_error`]。
    pub fn first_error(&self) -> Option<&Diagnostic> {
        self.diags.iter().find(|d| d.severity == Severity::Error)
    }
}

/// 診断の列から終了コードを決める (plan.md §7.2)。
pub fn exit_code_of(diags: &[Diagnostic]) -> u8 {
    let mut code = 0;
    for d in diags.iter().filter(|d| d.severity == Severity::Error) {
        if d.code.is_some_and(codes::is_usage_error) {
            return 2;
        }
        code = 1;
    }
    code
}

/// フロントエンドを `upto` の段階まで実行する (大きなスタックのスレッドで。モジュールの doc)。
///
/// panic は呼び出し元に伝わる。
pub fn run_frontend(cfg: &FrontendConfig, upto: FrontStage) -> FrontendOutput {
    let cfg2 = cfg.clone();
    let stack = cfg.stack_size;
    let r = std::thread::Builder::new()
        .name("svsim-frontend".into())
        .stack_size(stack)
        .spawn(move || run_frontend_here(&cfg2, upto));
    match r {
        Ok(h) => match h.join() {
            Ok(out) => out,
            Err(p) => resume_unwind(p),
        },
        // スレッドを作れない環境 (資源不足) では、今のスレッドで実行する
        Err(_) => run_frontend_here(cfg, upto),
    }
}

/// [`run_frontend`] の中身 (今のスレッドで実行する)。テストでスタックの大きさを変えて測るのにも使う。
pub fn run_frontend_here(cfg: &FrontendConfig, upto: FrontStage) -> FrontendOutput {
    let mut sm = SourceMap::new();
    let mut sink = DiagSink::new();
    let mut out_files = Vec::new();
    let mut trees = Vec::new();
    let mut completed = None;
    let mut hit_max_errors = false;

    // 1. 読み込み
    let mut ids = Vec::new();
    if cfg.files.is_empty() {
        sink.emit(Diagnostic::error("no input files").with_code(codes::DR0008));
    }
    for path in &cfg.files {
        match read_input(path, cfg.read_hook.as_ref()) {
            Ok(text) => ids.push(sm.add_file(FileOrigin::Disk(path.clone()), text)),
            Err(d) => sink.emit(d),
        }
    }
    if !sink.has_errors() {
        completed = Some(FrontStage::Read);
    }

    // 2. プリプロセス
    if completed.is_some() && upto >= FrontStage::Preprocess {
        {
            let mut pp_opts = cfg.preproc.clone();
            let _ctx = ExtKeywordsCtx::enter(cfg, &mut pp_opts);
            let mut pp = Preprocessor::new(pp_opts, &mut sm, &mut sink);
            for &id in &ids {
                out_files.push(pp.process_source(id));
            }
        }
        completed = Some(FrontStage::Preprocess);
        hit_max_errors = check_max_errors(&mut sink, cfg.max_errors, FrontStage::Preprocess);
    }

    // 3. パース
    if completed == Some(FrontStage::Preprocess) && !hit_max_errors && upto >= FrontStage::Parse {
        // ファイルごとのキーワード表の版 (M1-T6d: Verilog では空の `;` に SY0007 の警告)。
        // 読み込みに失敗したファイルがあればここに来ないので、out_files と cfg.files は同じ順・同じ数。
        let versions: Vec<KeywordVersion> = cfg
            .files
            .iter()
            .map(|p| keyword_version_for(p, &cfg.ext_keywords, cfg.preproc.default_keywords))
            .collect();
        let results = parse_all(&out_files, &versions, cfg);
        for (pf, (tree, diags)) in out_files.iter().zip(results) {
            attach_expansion_notes(&sm, pf, diags, &mut sink);
            trees.push(tree);
        }
        completed = Some(FrontStage::Parse);
        hit_max_errors = check_max_errors(&mut sink, cfg.max_errors, FrontStage::Parse);
    }

    let first_emitted_error = sink
        .diagnostics()
        .iter()
        .find(|d| d.severity == Severity::Error)
        .cloned();
    FrontendOutput {
        sm,
        files: out_files,
        trees,
        diags: sink.into_sorted(),
        completed,
        hit_max_errors,
        first_emitted_error,
    }
}

/// フロントエンドの後から 1 ファイルを読み、プリプロセスしてパースする (`-v`/`-y` のライブラリの
/// ファイル。M1-T18)。読み込み ([`FrontendConfig::read_hook`]、大きさの検査)・キーワード表
/// (`+systemverilogext+` 等)・展開の注記は入力ファイルと同じ規則。マクロと指令の状態は入力ファイルから
/// 引き継がず、ファイルごとに新しいプリプロセッサで読む (`+define+` は効く)。
///
/// 読めなければ診断を `sink` に出して `None`。
pub(crate) fn read_extra_file(
    cfg: &FrontendConfig,
    sm: &mut SourceMap,
    sink: &mut DiagSink,
    path: &Path,
) -> Option<(PreprocessedFile, SyntaxTree)> {
    let text = match read_input(path, cfg.read_hook.as_ref()) {
        Ok(t) => t,
        Err(d) => {
            sink.emit(d);
            return None;
        }
    };
    let id = sm.add_file(FileOrigin::Disk(path.to_path_buf()), text);
    let pf = {
        let mut pp_opts = cfg.preproc.clone();
        let _ctx = ExtKeywordsCtx::enter(cfg, &mut pp_opts);
        let mut pp = Preprocessor::new(pp_opts, sm, sink);
        pp.process_source(id)
    };
    let version = keyword_version_for(path, &cfg.ext_keywords, cfg.preproc.default_keywords);
    let mut d = DiagSink::new();
    let opts = ParseOptions {
        keyword_version: version,
        ..cfg.parse
    };
    let tree = parse_file(
        PreprocessedTokens {
            file: pf.file,
            tokens: &pf.tokens,
        },
        &opts,
        &mut d,
    );
    attach_expansion_notes(sm, &pf, d, sink);
    Some((pf, tree))
}

/// ファイル `path` のキーワード表の版: 拡張子が `exts` にあればその版 (後の指定が優先)、無ければ `base`
/// (`-sverilog` か拡張子の既定。plan.md §3.1)。`+systemverilogext+`/`+verilog2001ext+` (M1-T7-fix m-6)。
pub fn keyword_version_for(
    path: &Path,
    exts: &[(String, KeywordVersion)],
    base: fn(&Path) -> KeywordVersion,
) -> KeywordVersion {
    let ext = path.extension().and_then(|e| e.to_str());
    exts.iter()
        .rev()
        .find(|(e, _)| Some(e.as_str()) == ext)
        .map_or_else(|| base(path), |(_, v)| *v)
}

/// 拡張子の表と、それに無い拡張子の既定 ([`EXT_KEYWORDS`] の中身)。
type ExtKeywordsState = (Vec<(String, KeywordVersion)>, fn(&Path) -> KeywordVersion);

thread_local! {
    /// プリプロセッサの `default_keywords` (関数ポインタで状態を持てない) に拡張子の表を渡すための、
    /// フロントエンドのスレッドの状態 ([`ExtKeywordsCtx`])。
    static EXT_KEYWORDS: std::cell::RefCell<Option<ExtKeywordsState>> =
        const { std::cell::RefCell::new(None) };
}

/// [`EXT_KEYWORDS`] を見る `default_keywords`。
fn ext_aware_keywords(path: &Path) -> KeywordVersion {
    EXT_KEYWORDS.with(|c| match &*c.borrow() {
        Some((exts, base)) => keyword_version_for(path, exts, *base),
        None => default_keywords_for_path(path),
    })
}

/// 拡張子の表があるとき、このスレッドの間だけプリプロセッサの `default_keywords` を差し替える。
/// 落とすと元に戻す。
struct ExtKeywordsCtx(bool);

impl ExtKeywordsCtx {
    fn enter(cfg: &FrontendConfig, opts: &mut PreprocOptions) -> ExtKeywordsCtx {
        if cfg.ext_keywords.is_empty() {
            return ExtKeywordsCtx(false);
        }
        let base = opts.default_keywords;
        EXT_KEYWORDS.with(|c| *c.borrow_mut() = Some((cfg.ext_keywords.clone(), base)));
        opts.default_keywords = ext_aware_keywords;
        ExtKeywordsCtx(true)
    }
}

impl Drop for ExtKeywordsCtx {
    fn drop(&mut self) {
        if self.0 {
            EXT_KEYWORDS.with(|c| *c.borrow_mut() = None);
        }
    }
}

/// 段階の終わりの打ち切りの検査 (R-31)。打ち切るなら `DR0006` の注記を足して `true`。
fn check_max_errors(sink: &mut DiagSink, max_errors: usize, stage: FrontStage) -> bool {
    let n = sink.error_count();
    if max_errors == 0 || n < max_errors {
        return false;
    }
    sink.emit(
        Diagnostic::new(
            Severity::Note,
            format!(
                "{n} errors in total; stopping after {} (--max-errors {max_errors})",
                stage.as_str()
            ),
        )
        .with_code(codes::DR0006),
    );
    true
}

/// 入力ファイルを 1 つ読む (R-24: 読む前に大きさを確かめる)。
fn read_input(path: &Path, hook: Option<&ReadHook>) -> Result<Vec<u8>, Diagnostic> {
    let shown = path.display();
    let md = std::fs::metadata(path).map_err(|e| {
        Diagnostic::error(format!("cannot read input file {shown}: {e}")).with_code(codes::DR0001)
    })?;
    if md.is_dir() {
        return Err(
            Diagnostic::error(format!("input file {shown} is a directory"))
                .with_code(codes::DR0001),
        );
    }
    check_size(path, md.len())?;
    let text = match hook {
        Some(h) => h(path).map_err(|m| Diagnostic::error(m).with_code(codes::DR0007))?,
        None => std::fs::read(path).map_err(|e| {
            Diagnostic::error(format!("cannot read input file {shown}: {e}"))
                .with_code(codes::DR0001)
        })?,
    };
    // 読んでいる間に伸びた場合
    check_size(path, text.len() as u64)?;
    Ok(text)
}

/// 大きさの検査 (R-24)。`size >= MAX_FILE_SIZE` なら `DR0002`。
pub fn check_size(path: &Path, size: u64) -> Result<(), Diagnostic> {
    if size >= MAX_FILE_SIZE {
        return Err(Diagnostic::error(format!(
            "input file {} is too large ({size} bytes; files must be smaller than 4 GiB)",
            path.display()
        ))
        .with_code(codes::DR0002));
    }
    Ok(())
}

/// 全ファイルをパースする。結果は `files` の順。
fn parse_all(
    files: &[PreprocessedFile],
    versions: &[KeywordVersion],
    cfg: &FrontendConfig,
) -> Vec<(SyntaxTree, DiagSink)> {
    let parse_one = |i: usize, pf: &PreprocessedFile| {
        let mut d = DiagSink::new();
        let opts = ParseOptions {
            keyword_version: versions
                .get(i)
                .copied()
                .unwrap_or(cfg.parse.keyword_version),
            ..cfg.parse
        };
        let tree = parse_file(
            PreprocessedTokens {
                file: pf.file,
                tokens: &pf.tokens,
            },
            &opts,
            &mut d,
        );
        (tree, d)
    };
    let jobs = effective_jobs(cfg.jobs).min(files.len());
    if jobs <= 1 {
        return files
            .iter()
            .enumerate()
            .map(|(i, pf)| parse_one(i, pf))
            .collect();
    }
    let next = AtomicUsize::new(0);
    let mut indexed: Vec<(usize, (SyntaxTree, DiagSink))> = std::thread::scope(|s| {
        let mut workers = Vec::new();
        for _ in 0..jobs {
            let work = || {
                let mut done = Vec::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(pf) = files.get(i) else { break };
                    done.push((i, parse_one(i, pf)));
                }
                done
            };
            match std::thread::Builder::new()
                .stack_size(cfg.stack_size)
                .spawn_scoped(s, work)
            {
                Ok(h) => workers.push(h),
                // ワーカーを作れなければ、作れた分 (と、このスレッド) で続ける
                Err(_) => break,
            }
        }
        let mut all = Vec::new();
        if workers.is_empty() {
            // 1 つも作れなかった: このスレッドで全部やる
            let r = catch_unwind(AssertUnwindSafe(|| {
                files
                    .iter()
                    .enumerate()
                    .map(|(i, pf)| (i, parse_one(i, pf)))
                    .collect::<Vec<_>>()
            }));
            match r {
                Ok(v) => all.extend(v),
                Err(p) => resume_unwind(p),
            }
        }
        for w in workers {
            match w.join() {
                Ok(v) => all.extend(v),
                Err(p) => resume_unwind(p),
            }
        }
        all
    });
    indexed.sort_unstable_by_key(|(i, _)| *i);
    debug_assert!(indexed.iter().enumerate().all(|(k, (i, _))| k == *i));
    indexed.into_iter().map(|(_, r)| r).collect()
}

/// `--jobs` の値を実際のスレッド数にする (0 は使える CPU の数)。
pub fn effective_jobs(jobs: usize) -> usize {
    if jobs == 0 {
        std::thread::available_parallelism().map_or(1, usize::from)
    } else {
        jobs
    }
}

/// パースの診断に、マクロ展開の注記を付けて `sink` に移す (plan.md §3.3、TC28-21)。
///
/// 診断の主ラベルの span と同じ span を持つ、展開の中のトークンを探して、その展開の入れ子の注記
/// ([`expansion_notes`]) を診断の注記の先頭に足す。同じマクロを何度も使うと同じ span のトークンが複数
/// あるので、診断の発行順 (= おおむねトークンの順) に、前の診断で見つけた位置の次から先を優先して探す
/// (無ければ先頭から)。これは近似で、次の場合に誤った展開を指しうる:
/// - 同じトークンに 2 件の診断があると、2 件目は後ろの同じ綴りの展開に付く。
/// - 同じマクロを 2 回以上使い、2 回目以降の展開の中でだけエラーが出ると、span が同じ 1 回目の展開の
///   トークンが先に見つかるので、1 回目の使用位置を指す (M1-T7 レビュー m-2)。
///
/// 正確にするには、パーサの診断にトークンの位置 (添字) を持たせる必要がある (svsim-syntax の変更)。
/// 長さ 0 の span (閉じ記号の挿入の位置) は、その位置で終わるトークンか、そこから始まるトークンを探す。
/// 主ラベルがマクロ展開の仮想ファイル (連結・文字列化の結果) の中にある診断は、`render_human` が
/// 仮想ファイルから展開の注記を作るので、ここでは足さない。
fn attach_expansion_notes(
    sm: &SourceMap,
    pf: &PreprocessedFile,
    diags: DiagSink,
    sink: &mut DiagSink,
) {
    let toks = pf.tokens.tokens();
    let mut cursor = 0usize;
    for mut d in diags.diagnostics().iter().cloned() {
        if let Some(span) = d.primary_span()
            && !matches!(
                sm.file(span.file).origin(),
                FileOrigin::MacroExpansion { .. }
            )
            && let Some(i) = find_expansion_token(&pf.tokens, span, cursor)
        {
            cursor = i + 1;
            let notes = expansion_notes(sm, &pf.expansions, toks[i].expn);
            if !notes.is_empty() {
                let rest = std::mem::take(&mut d.notes);
                d.notes = notes;
                d.notes.extend(rest);
            }
        }
        sink.emit(d);
    }
}

/// `span` に当たる展開の中のトークンの添字 (`from` から先を優先し、無ければ先頭から)。
fn find_expansion_token(ts: &TokenStream, span: Span, from: usize) -> Option<usize> {
    let toks = ts.tokens();
    let hit = |i: usize| {
        let t = &toks[i];
        if t.expn == ExpnId::NONE || t.span.file != span.file {
            return false;
        }
        if span.lo == span.hi {
            t.span == span || t.span.hi == span.lo || t.span.lo == span.lo
        } else {
            t.span == span
        }
    };
    let from = from.min(toks.len());
    (from..toks.len())
        .find(|&i| hit(i))
        .or_else(|| (0..from).find(|&i| hit(i)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes() {
        let e = |c| Diagnostic::error("x").with_code(c);
        assert_eq!(exit_code_of(&[]), 0);
        assert_eq!(exit_code_of(&[Diagnostic::warning("w")]), 0);
        assert_eq!(exit_code_of(&[e(codes::DR0003)]), 1);
        assert_eq!(exit_code_of(&[e(codes::DR0003), e(codes::DR0001)]), 2);
        assert_eq!(exit_code_of(&[Diagnostic::error("no code")]), 1);
    }

    // R-24: 4 GiB ちょうどは上限を超える (SourceFile のオフセットは u32)。4 GiB - 1 は通る
    #[test]
    fn size_limit() {
        let p = Path::new("big.v");
        assert!(check_size(p, MAX_FILE_SIZE - 1).is_ok());
        let d = check_size(p, MAX_FILE_SIZE).unwrap_err();
        assert_eq!(d.code, Some(codes::DR0002));
        assert!(check_size(p, u64::MAX).is_err());
        assert!(check_size(p, 0).is_ok());
    }

    #[test]
    fn jobs() {
        assert!(effective_jobs(0) >= 1);
        assert_eq!(effective_jobs(5), 5);
    }
}
