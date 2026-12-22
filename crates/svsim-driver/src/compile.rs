//! コンパイル: フロントエンド → sema (lowering) → エラボ → MIR 生成 (plan.md §2.2、§4.5、§5、§7.1。M1-T18)。
//!
//! # 流れ ([`compile_here`])
//! 1. **フロントエンド** ([`run_frontend_here`]): 読み込み、プリプロセス、並列パース。エラーがあればここで止める
//!    (構文の誤りのある CST から HIR を作ると、誤りが連鎖するため)。
//! 2. **lowering** ([`lower_design`]): CST → HIR。プリプロセッサの指令の状態の表 ([`DirectiveStateTable`]) を
//!    sema の [`DirectiveTable`] に写して渡す ([`directive_table`]。STATUS「T18 への申し送り」(T10))。
//! 3. **エラボ** ([`elaborate_with`]): `-v`/`-y`/`+libext+` のモジュール解決のフックは
//!    [`LibraryResolver`]。lowering にエラーがあってもエラボは行う (型検査の診断も出すため)。
//! 4. **MIR 生成**: インスタンス側 ([`generate_instances`]) と本体側 ([`build_bodies`])。前段にエラーが
//!    無いときだけ。生成した MIR は検証器 ([`svsim_mir::verify()`]) に通し、誤りがあれば内部エラー
//!    (`DR0010`) にする (誤った MIR を実行しない)。
//!
//! 各段階の終わりで `--max-errors` を調べ (R-31)、達していれば次の段階に進まない (`DR0006`)。
//!
//! # スタック (plan.md §7.1、N-5)
//! 全体を [`FrontendConfig::stack_size`] (既定 [`crate::DEFAULT_STACK_SIZE`]) のスタックのスレッドで
//! 実行する ([`compile`])。lowering・型検査・定数評価・MIR 生成は式の木を再帰でたどるので、
//! フロントエンドと同じ大きさのスタックが要る。大きさの根拠は [`crate::frontend`] の doc。
//!
//! # 本体側の MIR 生成
//! 本体 (プロセス・関数の CFG) は [`build_bodies`] が `svsim_mirgen::body::generate_bodies` (M1-T14c) で作る。
//!
//! # `-v`/`-y`/`+libext+` (plan.md §7.1、§4.5 段階 1) — 暫定の規則 (報告事項)
//! - エラボが未解決のモジュール名 `m` を見つけたら、(1) `-v` のファイルを指定順に読んで (各ファイルは
//!   1 回だけ読む) `m` を定義するファイルを探し、(2) 無ければ `-y` のディレクトリを指定順に、
//!   `+libext+` の拡張子を指定順に試して `<dir>/<m><ext>` を探す (`+libext+` が無ければ拡張子なしの
//!   `<dir>/<m>`。VCS と同じ)。VCS はコマンドラインの `-v`/`-y` の順を混ぜて探すが、ここでは常に `-v` を
//!   先に探す \[要VCS確認 V-59\]。
//! - HIR に足すのは、**要求された名前のモジュールだけ** (と、そのモジュールがさらに要求するもの。
//!   M1-T18-fix M-2)。同じファイルの他のモジュールは足さない。入力ファイルで定義済みの名前は探さないので、
//!   ライブラリに同じ名前があっても入力が優先 (VCS と同じ)。ライブラリのファイルの lowering の診断は、
//!   足したモジュールの宣言の範囲のものだけを出す (読み込み・プリプロセス・パースの診断はファイル全体)。
//! - ライブラリのファイルは入力ファイルとは別のプリプロセッサで読む (入力ファイルのマクロ・
//!   `` `timescale`` は引き継がない。`+define+`・`+incdir+` は効く。`-timescale=` で単位を与える)
//!   \[要VCS確認 V-58\]。
//! - `-v` のファイルが無い・ディレクトリなのは使い方の誤り (`DR0001`、終了コード 2)。`-y` のディレクトリが
//!   無いのは警告 (`DR0009`)。見つけたライブラリのファイルが読めないのはエラー (`DR0012`、終了コード 1)。

use std::collections::HashSet;
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use svsim_common::diag::{DiagSink, Diagnostic, Severity};
use svsim_common::intern::Interner;
use svsim_common::source::SourceMap;
use svsim_elab::{ElabDesign, ElabOptions, ModuleResolver, elaborate_with};
use svsim_mir::{TimeExp, Timescale};
use svsim_mirgen::design::{Generated, generate_instances};
use svsim_preproc::{DefaultNettype, DirectiveState, DirectiveStateTable};
use svsim_sema::hir::{Hir, ModuleDirectives, NetKind, NetTypeOrNone, UnconnectedDrive};
use svsim_sema::lower::{DirectiveTable, FileInput, lower_design, lower_into};

use crate::codes;
use crate::frontend::{FrontStage, FrontendConfig, read_extra_file, run_frontend_here};
use crate::options::Options;

/// コンパイルの段階 (フロントエンドの段階の続き)。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum CompileStage {
    /// ファイルの読み込み。
    Read,
    /// プリプロセス。
    Preprocess,
    /// パース。
    Parse,
    /// lowering とエラボ。
    Elaborate,
    /// MIR 生成 (インスタンス側と本体側)。
    Mir,
}

impl CompileStage {
    /// 表示用の名前。
    pub fn as_str(self) -> &'static str {
        match self {
            CompileStage::Read => "reading files",
            CompileStage::Preprocess => "preprocessing",
            CompileStage::Parse => "parsing",
            CompileStage::Elaborate => "elaboration",
            CompileStage::Mir => "MIR generation",
        }
    }

    fn from_front(s: FrontStage) -> CompileStage {
        match s {
            FrontStage::Read => CompileStage::Read,
            FrontStage::Preprocess => CompileStage::Preprocess,
            FrontStage::Parse => CompileStage::Parse,
        }
    }
}

/// コンパイルの設定。
#[derive(Clone, Debug, Default)]
pub struct CompileConfig {
    /// フロントエンドの設定 (スタックの大きさもここ)。
    pub front: FrontendConfig,
    /// エラボの設定 (`-top`、`-timescale=`、`--delays`、`--lint`)。
    pub elab: ElabOptions,
    /// `-v <file>` (指定順)。
    pub lib_files: Vec<PathBuf>,
    /// `-y <dir>` (指定順)。
    pub lib_dirs: Vec<PathBuf>,
    /// `+libext+<ext>` (指定順。綴りのまま、例 `.v`)。
    pub libext: Vec<String>,
}

impl CompileConfig {
    /// コマンドラインのオプションから作る。
    pub fn from_options(o: &Options) -> CompileConfig {
        let mut elab = ElabOptions {
            tops: o.top.clone(),
            default_timescale: o.timescale,
            ..ElabOptions::default()
        };
        elab.ty.lint = o.lint;
        elab.ty.delays = o.delays;
        CompileConfig {
            front: FrontendConfig::from_options(o),
            elab,
            lib_files: o.lib_files.clone(),
            lib_dirs: o.lib_dirs.clone(),
            libext: o.libext.clone(),
        }
    }
}

/// コンパイルの結果。
pub struct CompileOutput {
    /// ソースマップ (入力ファイル、include、ライブラリのファイル)。
    pub sm: Arc<SourceMap>,
    /// 名前の表。
    pub interner: Arc<Interner>,
    /// エラボの結果 (エラボまで進んで成功したとき)。
    pub elab: Option<ElabDesign>,
    /// MIR (MIR 生成まで進み、前段にエラーが無く、検証器を通ったとき)。
    pub mir: Option<Generated>,
    /// 全段階の診断 (決定的な順序: [`DiagSink::into_sorted`])。
    pub diags: Vec<Diagnostic>,
    /// 最後まで実行した段階 (エラーがあっても実行したら含む。読み込みにも失敗したら `None`)。
    pub completed: Option<CompileStage>,
    /// `max_errors` で打ち切ったか。
    pub hit_max_errors: bool,
    /// 発行順で最初のエラー診断 (フロントエンドの [`crate::FrontendOutput::first_emitted_error`] の続き。
    /// コーパスの `Unsupported` の判定に使う)。
    pub first_emitted_error: Option<Diagnostic>,
}

impl std::fmt::Debug for CompileOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompileOutput")
            .field("elab", &self.elab.is_some())
            .field("mir", &self.mir.is_some())
            .field("diags", &self.diags)
            .field("completed", &self.completed)
            .field("hit_max_errors", &self.hit_max_errors)
            .finish_non_exhaustive()
    }
}

impl CompileOutput {
    /// エラー診断の件数。
    pub fn error_count(&self) -> usize {
        self.diags
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count()
    }

    /// 終了コード (plan.md §7.2): 使い方の誤りがあれば 2、エラーがあれば 1、無ければ 0。
    pub fn exit_code(&self) -> u8 {
        crate::frontend::exit_code_of(&self.diags)
    }
}

/// `upto` の段階までコンパイルする (大きなスタックのスレッドで。モジュールの doc)。
///
/// panic は呼び出し元に伝わる。
pub fn compile(cfg: &CompileConfig, upto: CompileStage) -> CompileOutput {
    let cfg2 = cfg.clone();
    let r = std::thread::Builder::new()
        .name("svsim-compile".into())
        .stack_size(cfg.front.stack_size)
        .spawn(move || compile_here(&cfg2, upto));
    match r {
        Ok(h) => match h.join() {
            Ok(out) => out,
            Err(p) => resume_unwind(p),
        },
        // スレッドを作れない環境 (資源不足) では、今のスレッドで実行する
        Err(_) => compile_here(cfg, upto),
    }
}

/// [`compile`] の中身 (今のスレッドで実行する)。テストでスタックの大きさを変えて測るのにも使う。
pub fn compile_here(cfg: &CompileConfig, upto: CompileStage) -> CompileOutput {
    let front_upto = match upto {
        CompileStage::Read => FrontStage::Read,
        CompileStage::Preprocess => FrontStage::Preprocess,
        _ => FrontStage::Parse,
    };
    let fo = run_frontend_here(&cfg.front, front_upto);
    let mut sm = fo.sm;
    let mut completed = fo.completed.map(CompileStage::from_front);
    let mut hit_max_errors = fo.hit_max_errors;
    let mut all = DiagSink::new();
    for d in fo.diags {
        all.emit(d);
    }
    // フロントエンドより後の診断 (発行順を保つ)
    let mut later = DiagSink::new();
    // -v/-y で読んだファイル (EL0011 に注記を足すため。m-1)
    let mut lib_file_ids: Vec<svsim_common::source::FileId> = Vec::new();
    let mut interner = Interner::new();
    let mut elab = None;
    let mut mir = None;

    if upto >= CompileStage::Elaborate
        && completed == Some(CompileStage::Parse)
        && !hit_max_errors
        && !all.has_errors()
    {
        check_library_paths(cfg, &mut later);
        let tables: Vec<DirectiveTable> = fo
            .files
            .iter()
            .map(|pf| directive_table(&pf.directive_state))
            .collect();
        let inputs: Vec<FileInput<'_>> = fo
            .trees
            .iter()
            .zip(&tables)
            .map(|(tree, directives)| FileInput { tree, directives })
            .collect();
        let hir = lower_design(&inputs, &sm, &mut interner, &mut later);
        hit_max_errors = check_max_errors(&all, &mut later, cfg, "lowering");
        if !hit_max_errors && !later.has_errors_of_usage() {
            let mut resolver = LibraryResolver::new(cfg, &mut sm);
            elab = elaborate_with(hir, &mut interner, &cfg.elab, &mut resolver, &mut later);
            lib_file_ids = resolver.file_ids();
            completed = Some(CompileStage::Elaborate);
            hit_max_errors = check_max_errors(&all, &mut later, cfg, "elaboration");
        }
    }

    if upto >= CompileStage::Mir
        && completed == Some(CompileStage::Elaborate)
        && !hit_max_errors
        && !all.has_errors()
        && !later.has_errors()
        && let Some(e) = &elab
    {
        if let Some(mut g) = generate_instances(e, &mut interner, &mut later)
            && build_bodies(&mut g, e, &mut later)
            && !later.has_errors()
        {
            match svsim_mir::verify(&g.design) {
                Ok(()) => mir = Some(g),
                Err(es) => {
                    let mut d = Diagnostic::error(format!(
                        "internal error: the generated MIR failed verification ({} error(s))",
                        es.len()
                    ))
                    .with_code(codes::DR0010);
                    for e in es.iter().take(20) {
                        d = d.with_note(e.to_string());
                    }
                    later.emit(d);
                }
            }
        }
        completed = Some(CompileStage::Mir);
        hit_max_errors = check_max_errors(&all, &mut later, cfg, "MIR generation");
    }

    let first_emitted_error = fo.first_emitted_error.or_else(|| {
        later
            .diagnostics()
            .iter()
            .find(|d| d.severity == Severity::Error)
            .cloned()
    });
    for d in later.diagnostics() {
        all.emit(annotate_library_timescale(d.clone(), &lib_file_ids));
    }
    CompileOutput {
        sm: Arc::new(sm),
        interner: Arc::new(interner),
        elab,
        mir,
        diags: all.into_sorted(),
        completed,
        hit_max_errors,
        first_emitted_error,
    }
}

/// **本体側の MIR 生成 (M1-T14c) の呼び出し口** (モジュールの doc)。
///
/// `gen` の `design.procs[p].body`・`design.funcs[f].body` を、[`Generated::proc_src`]・
/// [`Generated::func_src`] から作った本体で置き換える。誤りは `diags` に出し、続けられなければ `false`。
///
/// `svsim_mirgen::body::generate_bodies` を呼び、この呼び出しでエラーが増えなければ `true` (M1-T14c 統合済み)。
pub fn build_bodies(gen_: &mut Generated, elab: &ElabDesign, diags: &mut DiagSink) -> bool {
    let before = diags.error_count();
    svsim_mirgen::body::generate_bodies(gen_, elab, diags);
    diags.error_count() == before
}

/// `-v`/`-y` のライブラリのモジュールに付いた `EL0011` (`` `timescale`` の無いモジュール) に、ライブラリは
/// 入力の `` `timescale`` を引き継がないことの注記を足す (M1-T18-fix m-1、\[要VCS確認 V-58\])。
fn annotate_library_timescale(
    mut d: Diagnostic,
    lib_files: &[svsim_common::source::FileId],
) -> Diagnostic {
    if d.code == Some(svsim_elab::codes::EL0011)
        && d.primary_span()
            .is_some_and(|sp| lib_files.contains(&sp.file))
    {
        d = d.with_note(
            "-v/-y library files are read without the `timescale (and macros) of the input files; \
             use -timescale=<unit>/<precision> to give them a time unit",
        );
    }
    d
}

/// 使い方の誤り (終了コード 2) の診断があるか。
trait UsageErrors {
    fn has_errors_of_usage(&self) -> bool;
}

impl UsageErrors for DiagSink {
    fn has_errors_of_usage(&self) -> bool {
        self.diagnostics()
            .iter()
            .any(|d| d.severity == Severity::Error && d.code.is_some_and(codes::is_usage_error))
    }
}

/// `-v` のファイルと `-y` のディレクトリがあるかを調べる (モジュールの doc)。
fn check_library_paths(cfg: &CompileConfig, sink: &mut DiagSink) {
    for f in &cfg.lib_files {
        if f.is_dir() {
            sink.emit(
                Diagnostic::error(format!(
                    "library file {} (-v) is a directory; use -y <dir> for a library directory",
                    f.display()
                ))
                .with_code(codes::DR0001),
            );
        } else if !f.is_file() {
            sink.emit(
                Diagnostic::error(format!("library file {} (-v) does not exist", f.display()))
                    .with_code(codes::DR0001),
            );
        }
    }
    for d in &cfg.lib_dirs {
        if !d.is_dir() {
            sink.emit(
                Diagnostic::warning(format!(
                    "library directory {} (-y) does not exist",
                    d.display()
                ))
                .with_code(codes::DR0009),
            );
        }
    }
}

/// 段階の終わりの打ち切りの検査 (R-31)。`all` (フロントエンド) と `later` の合計で数える。
fn check_max_errors(
    all: &DiagSink,
    later: &mut DiagSink,
    cfg: &CompileConfig,
    stage: &str,
) -> bool {
    let max = cfg.front.max_errors;
    let n = all.error_count() + later.error_count();
    if max == 0 || n < max {
        return false;
    }
    later.emit(
        Diagnostic::new(
            Severity::Note,
            format!("{n} errors in total; stopping after {stage} (--max-errors {max})"),
        )
        .with_code(codes::DR0006),
    );
    true
}

/// プリプロセッサの指令の状態を sema の形に写す (§22.7〜§22.10)。
pub fn module_directives(s: &DirectiveState) -> ModuleDirectives {
    let net = |n: DefaultNettype| match n {
        DefaultNettype::Wire => NetTypeOrNone::Net(NetKind::Wire),
        DefaultNettype::Tri => NetTypeOrNone::Net(NetKind::Tri),
        DefaultNettype::Tri0 => NetTypeOrNone::Net(NetKind::Tri0),
        DefaultNettype::Tri1 => NetTypeOrNone::Net(NetKind::Tri1),
        DefaultNettype::Wand => NetTypeOrNone::Net(NetKind::Wand),
        DefaultNettype::Triand => NetTypeOrNone::Net(NetKind::Triand),
        DefaultNettype::Wor => NetTypeOrNone::Net(NetKind::Wor),
        DefaultNettype::Trior => NetTypeOrNone::Net(NetKind::Trior),
        DefaultNettype::Trireg => NetTypeOrNone::Net(NetKind::Trireg),
        DefaultNettype::Uwire => NetTypeOrNone::Net(NetKind::Uwire),
        DefaultNettype::None => NetTypeOrNone::None,
    };
    ModuleDirectives {
        timescale: s.timescale.map(|t| Timescale {
            unit: TimeExp(t.unit.exponent()),
            precision: TimeExp(t.precision.exponent()),
        }),
        default_nettype: net(s.default_nettype),
        celldefine: s.celldefine,
        unconnected_drive: s.unconnected_drive.map(|u| match u {
            svsim_preproc::UnconnectedDrive::Pull0 => UnconnectedDrive::Pull0,
            svsim_preproc::UnconnectedDrive::Pull1 => UnconnectedDrive::Pull1,
        }),
    }
}

/// プリプロセッサの指令の状態の表 (トークン位置 → 状態) を sema の [`DirectiveTable`] に写す
/// (STATUS「T18 への申し送り」(T10))。
pub fn directive_table(t: &DirectiveStateTable) -> DirectiveTable {
    let ents = t.entries();
    let mut tab = DirectiveTable::new(module_directives(&ents[0].1));
    for (i, st) in &ents[1..] {
        tab.push(*i, module_directives(st));
    }
    tab
}

// ------------------------------------------------------------------------------------------------
// -v / -y / +libext+
// ------------------------------------------------------------------------------------------------

/// 読んだライブラリのファイル。中のモジュールは全部、作業用の HIR に下ろしておき、要求された名前の
/// モジュールだけを本物の HIR に移す (M1-T18-fix M-2)。
struct LibFile {
    path: PathBuf,
    /// ソースマップの中のファイル。
    file: svsim_common::source::FileId,
    /// 作業用の HIR (このファイルのモジュールだけ)。
    hir: Hir,
    /// lowering の診断 (発行順)。モジュールを移すとき、その宣言の範囲の診断だけを出す。
    diags: Vec<Diagnostic>,
    /// `hir.modules` の添字ごとに、本物の HIR に移したか。
    taken: Vec<bool>,
}

impl LibFile {
    /// 名前が `name` のモジュールの添字 (まだ移していないもの)。
    fn find(&self, name: &str, interner: &Interner) -> Option<usize> {
        self.hir
            .modules
            .iter()
            .enumerate()
            .find(|(k, m)| !self.taken[*k] && interner.resolve(m.name) == name)
            .map(|(k, _)| k)
    }
}

/// `-v`/`-y`/`+libext+` のモジュール解決のフック ([`ModuleResolver`]。モジュールの doc の規則)。
pub struct LibraryResolver<'a> {
    cfg: &'a CompileConfig,
    sm: &'a mut SourceMap,
    /// 読んだファイル (読んだ順)。
    files: Vec<LibFile>,
    /// 読もうとしたファイル (読めなかったものを含む。同じファイルを 2 回読まない)。
    tried: HashSet<PathBuf>,
    /// `-v` のファイルを何番目まで読んだか。
    v_next: usize,
}

impl<'a> LibraryResolver<'a> {
    /// 作る。読んだファイルは `sm` に足す。
    pub fn new(cfg: &'a CompileConfig, sm: &'a mut SourceMap) -> Self {
        LibraryResolver {
            cfg,
            sm,
            files: Vec::new(),
            tried: HashSet::new(),
            v_next: 0,
        }
    }

    /// ファイルを読んでパースし、作業用の HIR に下ろして `files` に足す (読めなければ `None`)。
    /// 読み込み・プリプロセス・パースの診断は `diags` に出す (ファイル全体。パースまでの誤りは
    /// どのモジュールを使うかに依らず設計の誤り)。
    fn load(
        &mut self,
        path: &Path,
        interner: &mut Interner,
        diags: &mut DiagSink,
    ) -> Option<usize> {
        if !self.tried.insert(path.to_path_buf()) {
            return self.files.iter().position(|f| f.path == path);
        }
        // 見つけたファイルが読めないのは使い方の誤りではなくエラー (DR0001 → DR0012、終了コード 1)
        let mut rd = DiagSink::new();
        let r = read_extra_file(&self.cfg.front, self.sm, &mut rd, path);
        for mut d in rd.diagnostics().iter().cloned() {
            if d.code == Some(codes::DR0001) {
                d.code = Some(codes::DR0012);
            }
            diags.emit(d);
        }
        let (pf, tree) = r?;
        let table = directive_table(&pf.directive_state);
        let mut hir = Hir::default();
        let mut sink = DiagSink::new();
        let input = FileInput {
            tree: &tree,
            directives: &table,
        };
        lower_into(&mut hir, &[input], self.sm, interner, &mut sink);
        let n = hir.modules.len();
        self.files.push(LibFile {
            path: path.to_path_buf(),
            file: pf.file,
            hir,
            diags: sink.diagnostics().to_vec(),
            taken: vec![false; n],
        });
        Some(self.files.len() - 1)
    }

    /// `files[k]` のモジュール `m` を本物の HIR に移し、その宣言の範囲の lowering の診断を出す。
    fn take(&mut self, k: usize, m: usize, hir: &mut Hir, diags: &mut DiagSink) {
        let f = &mut self.files[k];
        f.taken[m] = true;
        let def = f.hir.modules[svsim_sema::hir::ModuleId::from_u32(m as u32)].clone();
        let range = def.decl_span;
        for d in &f.diags {
            if d.primary_span()
                .is_some_and(|sp| sp.file == range.file && sp.lo >= range.lo && sp.hi <= range.hi)
            {
                diags.emit(d.clone());
            }
        }
        let name = def.name;
        let id = hir.modules.push(def);
        hir.by_name.insert(name, id);
    }

    /// 読んだライブラリのファイル (読んだ順)。
    pub fn file_ids(&self) -> Vec<svsim_common::source::FileId> {
        self.files.iter().map(|f| f.file).collect()
    }

    /// `-y` のディレクトリで探す候補のパス (指定順)。
    fn y_candidates(&self, name: &str) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for d in &self.cfg.lib_dirs {
            if self.cfg.libext.is_empty() {
                out.push(d.join(name));
            }
            for e in &self.cfg.libext {
                out.push(d.join(format!("{name}{e}")));
            }
        }
        out
    }
}

impl ModuleResolver for LibraryResolver<'_> {
    fn resolve(
        &mut self,
        name: &str,
        hir: &mut Hir,
        interner: &mut Interner,
        diags: &mut DiagSink,
    ) -> bool {
        // (0) 既に読んだファイルにあれば
        let found = self
            .files
            .iter()
            .enumerate()
            .find_map(|(k, f)| f.find(name, interner).map(|m| (k, m)));
        if let Some((k, m)) = found {
            self.take(k, m, hir, diags);
            return true;
        }
        // (1) -v のファイル (指定順。各ファイルは 1 回だけ読む)
        while self.v_next < self.cfg.lib_files.len() {
            let path = self.cfg.lib_files[self.v_next].clone();
            self.v_next += 1;
            if !path.is_file() {
                continue; // check_library_paths が DR0001 を出している
            }
            if let Some(k) = self.load(&path, interner, diags)
                && let Some(m) = self.files[k].find(name, interner)
            {
                self.take(k, m, hir, diags);
                return true;
            }
        }
        // (2) -y のディレクトリ
        for cand in self.y_candidates(name) {
            if !cand.is_file() {
                continue;
            }
            let Some(k) = self.load(&cand, interner, diags) else {
                continue;
            };
            if let Some(m) = self.files[k].find(name, interner) {
                self.take(k, m, hir, diags);
                return true;
            }
        }
        false
    }
}
