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
//! # 本体側の MIR 生成 (T14c との継ぎ目)
//! 本体 (プロセス・関数の CFG) を作るのは M1-T14c。driver はその呼び出しを [`build_bodies`] の
//! 1 か所にまとめてある。T14c が入るまでは何もしない (本体は [`generate_instances`] が作った枠のまま:
//! プロセスは何もせずに終わる・待つ、関数は何もせずに戻る)。
//!
//! # `-v`/`-y`/`+libext+` (plan.md §7.1、§4.5 段階 1) — 暫定の規則 (報告事項)
//! - エラボが未解決のモジュール名 `m` を見つけたら、(1) `-v` のファイルを指定順に読んで (各ファイルは
//!   1 回だけ読む) `m` を定義するファイルを探し、(2) 無ければ `-y` のディレクトリを指定順に、
//!   `+libext+` の拡張子を指定順に試して `<dir>/<m><ext>` を探す (`+libext+` が無ければ拡張子なしの
//!   `<dir>/<m>`。VCS と同じ)。見つけたファイルは中のモジュールを全部 HIR に足す (同じファイルの
//!   他のモジュールも、後でそのまま使える)。VCS はコマンドラインの `-v`/`-y` の順を混ぜて探すが、
//!   ここでは `-v` を先に探す。
//! - ライブラリのファイルは入力ファイルとは別のプリプロセッサで読む (入力ファイルのマクロ・
//!   `` `timescale`` は引き継がない。`+define+`・`+incdir+` は効く)。\[要VCS確認\]
//! - `-v` のファイルが無いのは使い方の誤り (`DR0001`、終了コード 2)。`-y` のディレクトリが無いのは
//!   警告 (`DR0009`)。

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
use svsim_syntax::ast::AstNode;
use svsim_syntax::ast::module::SourceText;
use svsim_syntax::cst::SyntaxTree;
use svsim_syntax::token::TokenKind;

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
    /// エラボの設定 (`-top`、`-timescale=`、`--lint`)。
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
            && build_bodies(&mut g, e, &mut interner, &mut later)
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
        all.emit(d.clone());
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
pub fn build_bodies(
    gen_: &mut Generated,
    elab: &ElabDesign,
    interner: &mut Interner,
    diags: &mut DiagSink,
) -> bool {
    let _ = interner;
    let before = diags.error_count();
    svsim_mirgen::body::generate_bodies(gen_, elab, diags);
    diags.error_count() == before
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
        if !f.is_file() {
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

/// 読んだライブラリのファイル。
struct LibFile {
    path: PathBuf,
    tree: SyntaxTree,
    table: DirectiveTable,
    /// 定義しているモジュールの名前。
    modules: Vec<String>,
    /// HIR に足したか。
    lowered: bool,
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

    /// ファイルを読んでパースし、`files` に足す (読めなければ `None`)。
    fn load(&mut self, path: &Path, diags: &mut DiagSink) -> Option<usize> {
        if !self.tried.insert(path.to_path_buf()) {
            return self.files.iter().position(|f| f.path == path);
        }
        let (pf, tree) = read_extra_file(&self.cfg.front, self.sm, diags, path)?;
        let table = directive_table(&pf.directive_state);
        let modules = module_names(&tree, self.sm);
        self.files.push(LibFile {
            path: path.to_path_buf(),
            tree,
            table,
            modules,
            lowered: false,
        });
        Some(self.files.len() - 1)
    }

    /// `files[k]` を HIR に足す (1 回だけ)。
    fn lower(&mut self, k: usize, hir: &mut Hir, interner: &mut Interner, diags: &mut DiagSink) {
        let f = &mut self.files[k];
        if f.lowered {
            return;
        }
        f.lowered = true;
        let input = FileInput {
            tree: &f.tree,
            directives: &f.table,
        };
        lower_into(hir, &[input], self.sm, interner, diags);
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
        if let Some(k) = self
            .files
            .iter()
            .position(|f| !f.lowered && f.modules.iter().any(|m| m == name))
        {
            self.lower(k, hir, interner, diags);
            return true;
        }
        // (1) -v のファイル (指定順。各ファイルは 1 回だけ読む)
        while self.v_next < self.cfg.lib_files.len() {
            let path = self.cfg.lib_files[self.v_next].clone();
            self.v_next += 1;
            if !path.is_file() {
                continue; // check_library_paths が DR0001 を出している
            }
            if let Some(k) = self.load(&path, diags)
                && self.files[k].modules.iter().any(|m| m == name)
            {
                self.lower(k, hir, interner, diags);
                return true;
            }
        }
        // (2) -y のディレクトリ
        for cand in self.y_candidates(name) {
            if !cand.is_file() {
                continue;
            }
            let Some(k) = self.load(&cand, diags) else {
                continue;
            };
            if self.files[k].modules.iter().any(|m| m == name) {
                self.lower(k, hir, interner, diags);
                return true;
            }
        }
        false
    }
}

/// CST のモジュールの名前 (エスケープ識別子は先頭の `\` を除く。§5.6.1)。
fn module_names(tree: &SyntaxTree, sm: &SourceMap) -> Vec<String> {
    let Some(st) = SourceText::cast(tree.root()) else {
        return Vec::new();
    };
    st.modules()
        .filter_map(|md| md.name())
        .map(|t| {
            let text = t.text(sm);
            let s = if t.kind() == TokenKind::EscapedIdent && !text.is_empty() {
                &text[1..]
            } else {
                text
            };
            String::from_utf8_lossy(s).into_owned()
        })
        .collect()
}
