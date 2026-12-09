//! sv-sim のプリプロセッサ: コンパイラ指令、マクロ、include、条件 (IEEE 1800-2023 §22、M1a)。
//!
//! 設計は `docs/milestones/M1/plan.md` §3.2 を参照。svsim-syntax の字句解析器を駆動して
//! [`TokenStream`] を出す。
//!
//! # 使い方
//! ```
//! use svsim_common::diag::DiagSink;
//! use svsim_common::source::{FileOrigin, SourceMap};
//! use svsim_preproc::{PreprocOptions, Preprocessor, render_spellings};
//!
//! let mut sm = SourceMap::new();
//! let f = sm.add_file(
//!     FileOrigin::Virtual { name: "a.sv".into() },
//!     b"`define W 8\nreg [`W-1:0] r;\n".to_vec(),
//! );
//! let mut diags = DiagSink::new();
//! let mut pp = Preprocessor::new(PreprocOptions::default(), &mut sm, &mut diags);
//! let out = pp.process_source(f);
//! drop(pp);
//! assert_eq!(render_spellings(&sm, &out.tokens), "reg [ 8 - 1 : 0 ] r ;");
//! assert!(!diags.has_errors());
//! ```
//!
//! # ロスレス
//! 指令、マクロの使用、偽の条件の中のテキストはトリビアとして次のトークンに付ける。展開で作った
//! トークンには展開 ID ([`ExpnId`]) と [`svsim_syntax::token::TokenFlags::FROM_EXPANSION`] を付ける。
//! ファイル F (include したファイルを含む) の再構成 [`TokenStream::reconstruct`] は F の元のバイト列と
//! 一致する (受け入れ基準 S-3)。
//!
//! # 規格で確認できていない点 (実装の選択。報告事項)
//! - 実引数は置換の前に展開しない (読み直しで展開する)。連結 ` `` ` は置換の後、`` `"...`" `` は連結の後。
//! - `` `"...`" `` の中の空白はそのまま、改行・注釈は空白 1 個。実引数の前後の空白は捨てる。
//! - コマンドラインの `+define+NAME` (値なし) の本体は空。コマンドラインの定義の本体のキーワードは
//!   使用位置の表で決める (定義位置が無いため)。
//! - include したファイルの既定のキーワード表は、コマンドラインのファイルのものを引き継ぐ。

#![forbid(unsafe_code)]

pub mod codes;
mod directives;
mod engine;
mod expand;
pub mod include;
pub mod options;
pub mod render;
pub mod state;

use std::fmt;
use std::path::PathBuf;

use svsim_common::IndexVec;
use svsim_common::source::{FileId, SourceMap, Span};
use svsim_syntax::keywords::KeywordVersion;
use svsim_syntax::token::{ExpnId, TokenStream};

pub use engine::{PREDEFINED_COVERAGE_MACROS, Preprocessor};
pub use options::{PreprocOptions, ReadHook, default_keywords_for_path, sverilog_keywords};
pub use render::{render_include_trace, render_spellings, render_text, render_tokens};
pub use state::{
    DefaultNettype, DirectiveState, DirectiveStateTable, IncludeTrace, PragmaRecord, TimeUnit,
    TimeValue, Timescale, UnconnectedDrive,
};

/// マクロ展開 1 回の記録 (展開表の 1 行。plan.md §3.2)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Expansion {
    /// 定義の名前の位置 (`` `define FOO`` の `FOO`)。`` `__FILE__``/`` `__LINE__`` は使用位置。
    pub macro_name: Span,
    /// 使用位置 (`` `FOO(a, b)`` の全体。引数の並びが同じファイルにあるとき)。
    pub call_site: Span,
    /// 定義の位置 (`` `define`` から本体の終わりまで)。
    pub def_site: Span,
    /// 外側の展開。最上位なら [`ExpnId::NONE`]。
    pub parent: ExpnId,
}

/// コマンドラインの 1 ファイルのプリプロセスの結果。
#[derive(Clone, Debug)]
pub struct PreprocessedFile {
    /// ファイル。
    pub file: FileId,
    /// トークン列 (include の中身を含む。[`svsim_syntax::token::TokenKind::Eof`] で終わる)。
    pub tokens: TokenStream,
    /// 展開表 (トークンの `expn` の添字)。
    pub expansions: IndexVec<ExpnId, Expansion>,
    /// トークン位置 → `` `timescale`` 等の状態。
    pub directive_state: DirectiveStateTable,
    /// `` `pragma`` の記録 (§22.11)。
    pub pragmas: Vec<PragmaRecord>,
    /// include の探索の記録 (`trace_includes` のときだけ)。
    pub includes: Vec<IncludeTrace>,
    /// 燃料が尽きて途中で打ち切った (PP0007)。残りのテキストは読み飛ばしたトリビアになる。
    pub fuel_exhausted: bool,
}

/// 定義済みのマクロの情報 ([`PreprocState`])。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MacroInfo {
    /// 名前。
    pub name: String,
    /// 仮引数の名前 (引数なしのマクロは `None`)。
    pub params: Option<Vec<String>>,
    /// 本体の綴り (空白 1 個区切り)。
    pub body: String,
    /// 定義の位置。
    pub def_site: Span,
}

/// プリプロセッサの終わりの状態 ([`Preprocessor::finish`]。デバッグ・テスト用)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PreprocState {
    /// 定義済みのマクロ (名前の順)。
    pub macros: Vec<MacroInfo>,
    /// 指令の状態。
    pub directive_state: DirectiveState,
    /// 閉じていない `` `begin_keywords`` の版 (外側から)。
    pub keyword_stack: Vec<KeywordVersion>,
}

/// ファイルが読めないときの誤り。
#[derive(Debug)]
pub enum PreprocError {
    /// 読み込みの誤り。
    Io {
        /// パス。
        path: PathBuf,
        /// 誤り。
        error: std::io::Error,
    },
    /// 4 GiB 以上のファイル (plan.md §7.1 R-24)。
    TooLarge {
        /// パス。
        path: PathBuf,
        /// 大きさ (バイト)。
        size: u64,
    },
    /// 読み込みのフック ([`ReadHook`]) が拒否した (チェックアウトの外を指す等)。
    Rejected {
        /// パス。
        path: PathBuf,
        /// フックの返した理由。
        message: String,
    },
}

impl fmt::Display for PreprocError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PreprocError::Io { path, error } => write!(f, "{}: {error}", path.display()),
            PreprocError::TooLarge { path, size } => write!(
                f,
                "{}: file too large ({size} bytes; the limit is 4 GiB)",
                path.display()
            ),
            PreprocError::Rejected { path, message } => {
                write!(f, "{}: {message}", path.display())
            }
        }
    }
}

impl std::error::Error for PreprocError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            PreprocError::Io { error, .. } => Some(error),
            PreprocError::TooLarge { .. } | PreprocError::Rejected { .. } => None,
        }
    }
}

/// 展開 `expn` の入れ子の注記 (内側から)。`render_human` の書式 (名前付き) で、最大
/// [`svsim_common::diag::MAX_EXPANSION_NOTES`] 段、それより深い分は件数の注記 1 個にまとめる
/// (plan.md §3.3)。パーサ等が展開の中のトークンの診断に付ける。
pub fn expansion_notes(
    sm: &SourceMap,
    table: &IndexVec<ExpnId, Expansion>,
    expn: ExpnId,
) -> Vec<String> {
    engine::expansion_notes_impl(sm, table, expn)
}
