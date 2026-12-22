//! プリプロセッサの中核: トークンの供給源のスタック、トリビアの組み立て、出力 (plan.md §3.2)。
//!
//! # しくみ
//! - ファイルは読み込み時に全体を字句解析して [`TokList`] にする (字句解析器は文脈を持たないので、
//!   1 トークンずつ読むのと同じ結果になる)。字句解析の診断はトークンごとに取っておき、そのトークンを
//!   有効な区間で読んだときにだけ出す (偽の条件の中の誤りは診断しない。§22.6)。
//! - 供給源はスタック ([`Frame`]) で、ファイル (include で積む) とマクロ展開 (展開で積む) がある。
//!   マクロ展開は**明示的なスタック**で行い、Rust の再帰を使わない (R-7)。例外は `` `"...`" `` の中の
//!   埋め込みマクロの展開で、これは入れ子の上限 ([`MAX_STRINGIFY_DEPTH`]) 付きの再帰にする。
//! - 出力しないファイル由来のトークン (指令、マクロの使用、偽の区間) は、その綴りを
//!   [`TriviaKind::Directive`]・[`TriviaKind::MacroUsage`]・[`TriviaKind::DisabledText`] のトリビアにして
//!   次に出力するトークンに付ける (ロスレス。隣り合う同じ種類のものは 1 個にまとめる)。
//!   展開で作ったトークンとそのトリビアには展開 ID を付けるので、
//!   [`TokenStream::reconstruct`] は元のファイルのバイト列だけを並べる。

use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use svsim_common::IndexVec;
use svsim_common::diag::{
    DiagCode, DiagSink, Diagnostic, Label, MAX_EXPANSION_NOTES, Severity, macro_expansion_note,
    omitted_expansions_note,
};
use svsim_common::index::Idx;
use svsim_common::source::{FileId, FileOrigin, SourceMap, Span};
use svsim_syntax::keywords::{Keyword, KeywordVersion, keyword};
use svsim_syntax::lexer::Lexer;
use svsim_syntax::token::{ExpnId, Punct, TokenFlags, TokenKind, TokenStream};
use svsim_syntax::trivia::{Trivia, TriviaKind};

use crate::codes;
use crate::options::PreprocOptions;
use crate::state::{DirectiveState, DirectiveStateTable, IncludeTrace, PragmaRecord};
use crate::{Expansion, MacroInfo, PreprocError, PreprocState, PreprocessedFile};

/// `` `"...`" `` の中の埋め込みマクロの展開 (Rust の再帰になる) の入れ子の上限。
pub(crate) const MAX_STRINGIFY_DEPTH: u32 = 16;

/// [`XTok::x`]: 種類 (キーワードかどうか) が決まっている (マクロ本体のトークン。Q-1)。
pub(crate) const X_DECIDED: u8 = 1;
/// [`XTok::x`]: 空の実引数の目印 (連結 ` `` ` の相手が空のときのため。出力前に取り除く)。
pub(crate) const X_PLACEMARKER: u8 = 2;

/// 処理中のトークン。先行トリビアは持ち主の [`TokList`] のトリビア配列の範囲。
#[derive(Clone, Copy, Debug)]
pub(crate) struct XTok {
    pub kind: TokenKind,
    pub span: Span,
    pub flags: TokenFlags,
    pub x: u8,
    pub tv_start: u32,
    pub tv_len: u32,
}

impl XTok {
    pub fn new(kind: TokenKind, span: Span, flags: TokenFlags, x: u8) -> Self {
        XTok {
            kind,
            span,
            flags,
            x,
            tv_start: 0,
            tv_len: 0,
        }
    }

    pub fn is_placemarker(&self) -> bool {
        self.x & X_PLACEMARKER != 0
    }
}

/// トークンとトリビアの列。
#[derive(Clone, Default, Debug)]
pub(crate) struct TokList {
    pub toks: Vec<XTok>,
    pub trivia: Vec<Trivia>,
}

impl TokList {
    /// `t` を先行トリビア `tv` 付きで積む。`expn` が `Some` ならトリビアの展開 ID をそれにする。
    pub fn push(&mut self, mut t: XTok, tv: &[Trivia], expn: Option<ExpnId>) {
        t.tv_start = self.trivia.len() as u32;
        t.tv_len = tv.len() as u32;
        for x in tv {
            let mut x = *x;
            if let Some(e) = expn {
                x.expn = e;
            }
            self.trivia.push(x);
        }
        self.toks.push(t);
    }

    pub fn trivia_of(&self, t: &XTok) -> &[Trivia] {
        &self.trivia[t.tv_start as usize..(t.tv_start + t.tv_len) as usize]
    }
}

/// マクロの仮引数。
#[derive(Clone, Debug)]
pub(crate) struct Param {
    pub name: Vec<u8>,
    pub default: Option<TokList>,
}

/// マクロの定義 (§22.5.1)。本体は定義時のキーワード表で種類を決めたトークン列 (Q-1)。
#[derive(Clone, Debug)]
pub(crate) struct MacroDef {
    pub name: Vec<u8>,
    pub name_span: Span,
    pub def_span: Span,
    pub params: Option<Vec<Param>>,
    pub body: TokList,
    /// 本体の各トークンが仮引数なら、その番号。違えば `u32::MAX`。
    pub formal_of: Vec<u32>,
}

/// 条件コンパイルの入れ子 1 段 (§22.6)。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cond {
    pub span: Span,
    pub parent_active: bool,
    pub active: bool,
    pub any_taken: bool,
    pub seen_else: bool,
}

/// ファイルの供給源の情報。
#[derive(Debug)]
pub(crate) struct FileFrame {
    pub file: FileId,
    pub include: bool,
    /// この供給源に入ったときの条件の入れ子の深さ。
    pub cond_base: usize,
    /// トークンごとの字句解析の診断 (`diag_start[i]..diag_start[i+1]`)。
    pub diag_start: Vec<u32>,
    pub diags: Vec<Diagnostic>,
}

#[derive(Debug)]
pub(crate) enum FrameKind {
    File(Box<FileFrame>),
    Expn(ExpnId),
    /// `` `"...`" `` の中の展開の終わりの印。
    Barrier,
}

#[derive(Debug)]
pub(crate) struct Frame {
    pub kind: FrameKind,
    pub list: TokList,
    pub pos: usize,
}

/// 読んだトークンの出どころ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Src {
    File { file: FileId, include: bool },
    Expn(ExpnId),
}

/// 読んだトークン (先行トリビアは [`Preprocessor::cur_triv`])。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pulled {
    pub tok: XTok,
    pub src: Src,
}

impl Pulled {
    pub fn expn(&self) -> ExpnId {
        match self.src {
            Src::Expn(e) => e,
            Src::File { .. } => ExpnId::NONE,
        }
    }
}

/// [`Preprocessor::peek`] の範囲。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PeekMode {
    /// 同じ行 (ファイルのトークンは行頭でないもの)。尽きたマクロ展開は越える。
    SameLine,
    /// 今の供給源だけ (マクロ展開の中の `` `define`` の本体)。ファイルなら同じ行。
    Frame,
    /// 行を越える。尽きたマクロ展開も越える (ファイルの終わりで止まる)。
    Any,
}

/// 展開の内部情報 (公開の [`Expansion`] と同じ添字)。
#[derive(Clone, Copy, Debug)]
pub(crate) struct ExpnInfo {
    pub depth: u32,
    pub top: ExpnId,
}

/// 出力するトークン。
#[derive(Clone, Copy, Debug)]
pub(crate) struct OutTok {
    pub kind: TokenKind,
    pub span: Span,
    pub expn: ExpnId,
    pub flags: TokenFlags,
}

/// 設計要素の種類 (`` `resetall`` の位置の検査用。§22.3)。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DesignElem {
    Module,
    Interface,
    Program,
    Package,
    Primitive,
    Checker,
    Config,
}

/// 出力したキーワードから、今が設計要素の中かを追う (§22.3 の `` `resetall`` の検査だけに使う)。
#[derive(Clone, Debug, Default)]
pub(crate) struct DesignTracker {
    stack: Vec<DesignElem>,
    prev: Option<Keyword>,
    /// 直前のキーワードで積んだなら `true` (`interface class` の取り消し用)。
    pushed_by_prev: bool,
}

impl DesignTracker {
    fn on_token(&mut self, kind: TokenKind) {
        let TokenKind::Kw(k) = kind else {
            self.prev = None;
            self.pushed_by_prev = false;
            return;
        };
        use DesignElem as D;
        let prev = self.prev;
        let mut pushed = false;
        let open = match k {
            Keyword::Module | Keyword::Macromodule => Some(D::Module),
            Keyword::Interface => Some(D::Interface),
            Keyword::Program => Some(D::Program),
            Keyword::Package => Some(D::Package),
            Keyword::Primitive => Some(D::Primitive),
            Keyword::Checker => Some(D::Checker),
            Keyword::Config => Some(D::Config),
            _ => None,
        };
        let close = match k {
            Keyword::Endmodule => Some(D::Module),
            Keyword::Endinterface => Some(D::Interface),
            Keyword::Endprogram => Some(D::Program),
            Keyword::Endpackage => Some(D::Package),
            Keyword::Endprimitive => Some(D::Primitive),
            Keyword::Endchecker => Some(D::Checker),
            Keyword::Endconfig => Some(D::Config),
            _ => None,
        };
        if let Some(d) = open {
            // `extern module`、`virtual interface` は宣言ではない。
            if !matches!(prev, Some(Keyword::Extern) | Some(Keyword::Virtual)) {
                self.stack.push(d);
                pushed = true;
            }
        } else if let Some(d) = close {
            while let Some(top) = self.stack.pop() {
                if top == d {
                    break;
                }
            }
        } else if k == Keyword::Class && prev == Some(Keyword::Interface) && self.pushed_by_prev {
            // `interface class` (§8.26) は設計要素ではない。
            self.stack.pop();
        }
        self.prev = Some(k);
        self.pushed_by_prev = pushed;
    }

    pub fn inside(&self) -> bool {
        !self.stack.is_empty()
    }
}

/// 1 ファイル (コマンドラインの 1 ファイル) の処理中の出力。
pub(crate) struct FileOut {
    pub ts: TokenStream,
    pub expansions: IndexVec<ExpnId, Expansion>,
    pub expn_info: Vec<ExpnInfo>,
    /// 今の最上位の展開とその仮想ファイル (R-16)。
    pub vfile: Option<(ExpnId, FileId)>,
    pub dir_table: DirectiveStateTable,
    pub pragmas: Vec<PragmaRecord>,
    pub includes: Vec<IncludeTrace>,
    /// 未定義のマクロ名 → `undef_list` の添字 (R-31)。
    pub undef: HashMap<Vec<u8>, usize>,
    pub undef_list: Vec<(Diagnostic, u32)>,
    pub default_ver: KeywordVersion,
    pub design: DesignTracker,
    /// 展開の深さの誤りで打ち切った最上位の展開。
    pub aborted_top: Option<ExpnId>,
}

impl FileOut {
    fn new(state: DirectiveState, default_ver: KeywordVersion) -> Self {
        FileOut {
            ts: TokenStream::new(),
            expansions: IndexVec::new(),
            expn_info: Vec::new(),
            vfile: None,
            dir_table: DirectiveStateTable::new(state),
            pragmas: Vec::new(),
            includes: Vec::new(),
            undef: HashMap::new(),
            undef_list: Vec::new(),
            default_ver,
            design: DesignTracker::default(),
            aborted_top: None,
        }
    }
}

/// プリプロセッサ (IEEE 1800-2023 §22、plan.md §3.2)。
///
/// コマンドラインのファイルを [`Preprocessor::process_file`] で順に処理する。マクロ定義と指令の状態
/// (`` `timescale`` 等) は次のファイルに引き継ぐ (§22.5.1, §3.12.1)。
pub struct Preprocessor<'a> {
    pub(crate) opts: PreprocOptions,
    pub(crate) sm: &'a mut SourceMap,
    pub(crate) diags: &'a mut DiagSink,
    pub(crate) macros: HashMap<Vec<u8>, Rc<MacroDef>>,
    pub(crate) state: DirectiveState,
    pub(crate) kw_stack: Vec<(KeywordVersion, Span)>,
    pub(crate) conds: Vec<Cond>,
    pub(crate) frames: Vec<Frame>,
    /// 直前に読んだトークンの先行トリビア。
    pub(crate) cur_triv: Vec<Trivia>,
    /// 次に出力するトークンに付けるトリビア。
    pub(crate) pending: Vec<Trivia>,
    pub(crate) fuel_left: u64,
    pub(crate) fuel_exhausted: bool,
    pub(crate) stringify_depth: u32,
    /// コマンドラインの定義を処理中 (本体のキーワードを使用位置で決める)。
    pub(crate) cmdline: bool,
    /// 読むトークンの字句解析の診断を出さない (マクロ本体の `'h v` の `v` が仮引数のとき。
    /// [`Preprocessor::define`])。
    pub(crate) mute_lex: bool,
    pub(crate) out: FileOut,
}

/// ファイルを字句解析して供給源にする。
pub(crate) fn lex_frame(sm: &SourceMap, file: FileId, include: bool, cond_base: usize) -> Frame {
    let text = sm.file(file).text();
    let mut lx = Lexer::new(text, file);
    let mut list = TokList::default();
    let mut diag_start = Vec::new();
    let mut diags = Vec::new();
    loop {
        let mut sink = DiagSink::new();
        let t = lx.next_raw(&mut sink);
        diag_start.push(diags.len() as u32);
        diags.extend(sink.into_sorted());
        list.push(
            XTok::new(t.kind, t.span, t.flags, 0),
            lx.leading_trivia(),
            None,
        );
        if t.kind == TokenKind::Eof {
            break;
        }
    }
    diag_start.push(diags.len() as u32);
    Frame {
        kind: FrameKind::File(Box::new(FileFrame {
            file,
            include,
            cond_base,
            diag_start,
            diags,
        })),
        list,
        pos: 0,
    }
}

/// §20.14 (カバレッジ制御関数) の定義済みマクロ `SV_COV_*` の名前と値。
///
/// 値は規格の §20.14 の一覧 (`` `define SV_COV_START 0`` 等) による。記憶に基づく (VCS 確認候補)。
pub const PREDEFINED_COVERAGE_MACROS: &[(&str, &str)] = &[
    // カバレッジ制御 (§20.14.1 `$coverage_control` の control_constant)
    ("SV_COV_START", "0"),
    ("SV_COV_STOP", "1"),
    ("SV_COV_RESET", "2"),
    ("SV_COV_CHECK", "3"),
    // 範囲 (scope_def)
    ("SV_COV_MODULE", "10"),
    ("SV_COV_HIER", "11"),
    // カバレッジの種類 (coverage_type)
    ("SV_COV_ASSERTION", "20"),
    ("SV_COV_FSM_STATE", "21"),
    ("SV_COV_STATEMENT", "22"),
    ("SV_COV_TOGGLE", "23"),
    // 結果の状態
    ("SV_COV_OVERFLOW", "-2"),
    ("SV_COV_ERROR", "-1"),
    ("SV_COV_NOCOV", "0"),
    ("SV_COV_OK", "1"),
    ("SV_COV_PARTIAL", "2"),
];

/// 定義済みマクロを `` `define`` の行として並べた仮想ファイルの内容。
fn predefined_macros_text() -> Vec<u8> {
    let mut text = Vec::new();
    for (name, val) in PREDEFINED_COVERAGE_MACROS {
        text.extend_from_slice(format!("`define {name} {val}\n").as_bytes());
    }
    text
}

impl<'a> Preprocessor<'a> {
    /// プリプロセッサを作る。§20.14 の定義済みマクロ ([`PREDEFINED_COVERAGE_MACROS`]、仮想ファイル
    /// `<built-in>`) と、コマンドラインの定義 (`opts.defines`) をここで処理する
    /// (仮想ファイル `<command line>` に `` `define`` の行として書く)。
    pub fn new(opts: PreprocOptions, sm: &'a mut SourceMap, diags: &'a mut DiagSink) -> Self {
        let fuel = opts.fuel;
        let mut pp = Preprocessor {
            opts,
            sm,
            diags,
            macros: HashMap::new(),
            state: DirectiveState::default(),
            kw_stack: Vec::new(),
            conds: Vec::new(),
            frames: Vec::new(),
            cur_triv: Vec::new(),
            pending: Vec::new(),
            fuel_left: fuel,
            fuel_exhausted: false,
            stringify_depth: 0,
            cmdline: false,
            mute_lex: false,
            out: FileOut::new(DirectiveState::default(), KeywordVersion::V1800_2023),
        };
        // §20.14: カバレッジ制御の定義済みマクロ (仮想ファイル `<built-in>`)。コマンドラインの定義より先に
        // 処理するので、`+define+` やソースの `` `define``/`` `undef`` で上書き・削除できる (普通のマクロと同じ)。
        let f = pp.sm.add_file(
            FileOrigin::Virtual {
                name: "<built-in>".into(),
            },
            predefined_macros_text(),
        );
        pp.cmdline = true;
        let _ = pp.process_source(f);
        pp.cmdline = false;
        if !pp.opts.defines.is_empty() {
            let mut text = Vec::new();
            for (name, val) in &pp.opts.defines {
                text.extend_from_slice(b"`define ");
                text.extend_from_slice(name.as_bytes());
                if let Some(v) = val {
                    text.push(b' ');
                    // 値の中の改行は行の継続にする。
                    for &b in v.as_bytes() {
                        if b == b'\n' {
                            text.extend_from_slice(b"\\\n");
                        } else {
                            text.push(b);
                        }
                    }
                }
                text.push(b'\n');
            }
            let f = pp.sm.add_file(
                FileOrigin::Virtual {
                    name: "<command line>".into(),
                },
                text,
            );
            pp.cmdline = true;
            let _ = pp.process_source(f);
            pp.cmdline = false;
        }
        pp
    }

    /// コマンドラインの 1 ファイルを読んで処理する。マクロや指令の状態は次のファイルに引き継ぐ
    /// (§22.5.1, §3.12.1)。
    ///
    /// # Errors
    /// ファイルが読めない、または 4 GiB 以上のとき。
    pub fn process_file(&mut self, path: &Path) -> Result<PreprocessedFile, PreprocError> {
        let text = read_source(path, self.opts.read_hook.as_ref())?;
        let id = self.sm.add_file(FileOrigin::Disk(path.to_path_buf()), text);
        Ok(self.process_source(id))
    }

    /// 登録済みのファイル `file` を処理する ([`Preprocessor::process_file`] の、読み込み済みの版)。
    /// 既定のキーワード表は、ファイルの表示名をパスとみなして `default_keywords` で決める。
    pub fn process_source(&mut self, file: FileId) -> PreprocessedFile {
        let name = match self.sm.file(file).origin() {
            FileOrigin::Disk(p) => p.clone(),
            FileOrigin::Include { path, .. } => path.clone(),
            _ => self.sm.file(file).display_name().into(),
        };
        let default_ver = (self.opts.default_keywords)(&name);
        self.out = FileOut::new(self.state, default_ver);
        self.pending.clear();
        self.conds.clear();
        self.frames.clear();
        self.frames.push(lex_frame(self.sm, file, false, 0));

        while let Some(o) = self.next_out() {
            self.emit(o);
        }
        if self.fuel_exhausted {
            self.skip_remaining_files();
        }
        self.frames.clear();
        self.conds.clear();
        let len = self.sm.file(file).len();
        let pending = std::mem::take(&mut self.pending);
        self.out.ts.push(
            TokenKind::Eof,
            Span::new(file, len, len),
            ExpnId::NONE,
            TokenFlags::NONE,
            &pending,
        );
        self.flush_undefined();
        let out = std::mem::replace(
            &mut self.out,
            FileOut::new(self.state, KeywordVersion::V1800_2023),
        );
        PreprocessedFile {
            file,
            tokens: out.ts,
            expansions: out.expansions,
            directive_state: out.dir_table,
            pragmas: out.pragmas,
            includes: out.includes,
            fuel_exhausted: self.fuel_exhausted,
        }
    }

    /// 終わりの状態 (定義済みのマクロ等。デバッグ・テスト用)。
    pub fn finish(self) -> PreprocState {
        let mut macros: Vec<MacroInfo> = self
            .macros
            .values()
            .map(|d| MacroInfo {
                name: String::from_utf8_lossy(&d.name).into_owned(),
                params: d.params.as_ref().map(|ps| {
                    ps.iter()
                        .map(|p| String::from_utf8_lossy(&p.name).into_owned())
                        .collect()
                }),
                body: spell_list(self.sm, &d.body),
                def_site: d.def_span,
            })
            .collect();
        macros.sort_by(|a, b| a.name.cmp(&b.name));
        PreprocState {
            macros,
            directive_state: self.state,
            keyword_stack: self.kw_stack.iter().map(|k| k.0).collect(),
        }
    }

    // ---------------------------------------------------------------------------------------------
    // 供給源

    /// 今の位置で有効なキーワード表 (§22.14)。
    pub(crate) fn cur_ver(&self) -> KeywordVersion {
        self.kw_stack
            .last()
            .map(|k| k.0)
            .unwrap_or(self.out.default_ver)
    }

    /// 今の区間が有効か (§22.6)。
    pub(crate) fn active(&self) -> bool {
        self.conds.last().is_none_or(|c| c.active)
    }

    pub(crate) fn spelling(&self, span: Span) -> &[u8] {
        self.sm.snippet(span)
    }

    /// 一番内側のファイルの供給源。
    pub(crate) fn innermost_file(&self) -> Option<&FileFrame> {
        self.frames.iter().rev().find_map(|f| match &f.kind {
            FrameKind::File(ff) => Some(&**ff),
            _ => None,
        })
    }

    /// 次のトークンを読む。尽きたマクロ展開は捨て、ファイルの終わりでは条件の閉じ忘れを検査して
    /// 供給源を外す。一番外のファイルの終わりか、`` `"...`" `` の展開の終わりの印で `None`。
    pub(crate) fn next_raw(&mut self) -> Option<Pulled> {
        loop {
            let active = self.active();
            let top = self.frames.last_mut()?;
            match &top.kind {
                FrameKind::Barrier => return None,
                FrameKind::Expn(e) => {
                    let e = *e;
                    if top.pos >= top.list.toks.len() {
                        self.frames.pop();
                        continue;
                    }
                    let tok = top.list.toks[top.pos];
                    top.pos += 1;
                    self.cur_triv.clear();
                    self.cur_triv.extend_from_slice(top.list.trivia_of(&tok));
                    return Some(Pulled {
                        tok,
                        src: Src::Expn(e),
                    });
                }
                FrameKind::File(ff) => {
                    let pos = top.pos;
                    let tok = top.list.toks[pos];
                    let src = Src::File {
                        file: ff.file,
                        include: ff.include,
                    };
                    if active && !self.mute_lex {
                        let (a, b) = (ff.diag_start[pos] as usize, ff.diag_start[pos + 1] as usize);
                        if a < b {
                            let ds: Vec<Diagnostic> = ff.diags[a..b].to_vec();
                            let notes = if ff.include {
                                include_notes(self.sm, ff.file)
                            } else {
                                Vec::new()
                            };
                            for mut d in ds {
                                d.notes.extend(notes.iter().cloned());
                                self.diags.emit(d);
                            }
                        }
                    }
                    self.cur_triv.clear();
                    self.cur_triv.extend_from_slice(top.list.trivia_of(&tok));
                    if tok.kind != TokenKind::Eof {
                        top.pos += 1;
                        return Some(Pulled { tok, src });
                    }
                    // ファイルの終わり: 末尾のトリビアは次の出力トークンへ。
                    let cond_base = ff.cond_base;
                    self.pending.extend_from_slice(&self.cur_triv);
                    while self.conds.len() > cond_base {
                        let c = self.conds.pop().expect("cond");
                        self.error(
                            codes::PP0012,
                            c.span,
                            "missing `endif for this conditional directive (§22.6)",
                            ExpnId::NONE,
                        );
                    }
                    let was_bottom = self.frames.len() == 1;
                    self.frames.pop();
                    if was_bottom {
                        return None;
                    }
                }
            }
        }
    }

    /// 次のトークンを読まずに見る。`mode` の範囲を出たら `None`。
    pub(crate) fn peek(&mut self, mode: PeekMode) -> Option<(XTok, Src)> {
        loop {
            let top = self.frames.last()?;
            match &top.kind {
                FrameKind::Barrier => return None,
                FrameKind::Expn(e) => {
                    if top.pos >= top.list.toks.len() {
                        if mode == PeekMode::Frame {
                            return None;
                        }
                        self.frames.pop();
                        continue;
                    }
                    return Some((top.list.toks[top.pos], Src::Expn(*e)));
                }
                FrameKind::File(ff) => {
                    let tok = top.list.toks[top.pos];
                    if tok.kind == TokenKind::Eof
                        || (mode != PeekMode::Any && tok.flags.contains(TokenFlags::AT_LINE_START))
                    {
                        return None;
                    }
                    return Some((
                        tok,
                        Src::File {
                            file: ff.file,
                            include: ff.include,
                        },
                    ));
                }
            }
        }
    }

    /// [`Preprocessor::peek`] で見たトークンを読む。
    pub(crate) fn consume(&mut self) -> Pulled {
        self.next_raw().expect("consume after successful peek")
    }

    /// `mode` の範囲にトークンがあれば読み、ファイル由来なら `kind` のトリビアに吸収する。
    pub(crate) fn take(&mut self, mode: PeekMode, kind: TriviaKind) -> Option<Pulled> {
        self.peek(mode)?;
        let p = self.consume();
        self.absorb(kind, &p, false);
        Some(p)
    }

    /// 読んだトークン `p` (先行トリビアは `cur_triv`) を出力せずに、ファイル由来ならその綴りを
    /// `kind` のトリビアにする。`first` でなければ、直前の同じ種類のトリビアと隣り合うとき 1 個にまとめる
    /// (間の先行トリビアも含める)。展開由来のものは捨てる (元のファイルのテキストではない)。
    pub(crate) fn absorb(&mut self, kind: TriviaKind, p: &Pulled, first: bool) {
        let Src::File { file, .. } = p.src else {
            // 展開由来: テキストは捨てるが、先頭の空白 (展開 ID 付き) は間隔の情報として残す。
            if first {
                self.pending.extend_from_slice(&self.cur_triv);
            }
            return;
        };
        if !first {
            let lo = self.cur_triv.first().map_or(p.tok.span.lo, |t| t.span.lo);
            if let Some(last) = self.pending.last_mut()
                && last.kind == kind
                && last.span.file == file
                && last.span.hi == lo
                && last.expn.is_none()
            {
                last.span.hi = p.tok.span.hi;
                return;
            }
        }
        self.pending.extend_from_slice(&self.cur_triv);
        if let Some(last) = self.pending.last_mut()
            && last.kind == kind
            && last.span.file == file
            && last.span.hi == p.tok.span.lo
            && last.expn.is_none()
        {
            last.span.hi = p.tok.span.hi;
            return;
        }
        self.pending.push(Trivia::new(kind, p.tok.span));
    }

    /// 同じ行 (または同じ供給源) の残りを読み飛ばす (指令の誤りの後)。
    pub(crate) fn skip_rest(&mut self, mode: PeekMode) {
        while self.take(mode, TriviaKind::Directive).is_some() {}
    }

    /// 燃料切れの後、残っているファイルの供給源の残りを読み飛ばしたテキストにする (ロスレスを保つ)。
    fn skip_remaining_files(&mut self) {
        while let Some(fr) = self.frames.pop() {
            let FrameKind::File(ff) = &fr.kind else {
                continue;
            };
            let file = ff.file;
            for tok in &fr.list.toks[fr.pos..] {
                self.pending.extend_from_slice(fr.list.trivia_of(tok));
                if tok.kind != TokenKind::Eof {
                    let sp = tok.span;
                    match self.pending.last_mut() {
                        Some(last)
                            if last.kind == TriviaKind::SkippedTokens
                                && last.span.file == file
                                && last.span.hi == sp.lo =>
                        {
                            last.span.hi = sp.hi;
                        }
                        _ => self
                            .pending
                            .push(Trivia::new(TriviaKind::SkippedTokens, sp)),
                    }
                }
            }
        }
    }

    // ---------------------------------------------------------------------------------------------
    // 主ループ

    /// 次の出力トークン (展開済み、指令は処理済み)。終わり・燃料切れ・`` `"...`" `` の展開の終わりで `None`。
    pub(crate) fn next_out(&mut self) -> Option<OutTok> {
        loop {
            if self.fuel_exhausted {
                return None;
            }
            let p = self.next_raw()?;
            if self.fuel_left == 0 {
                self.fuel_exhausted = true;
                self.error(
                    codes::PP0007,
                    p.tok.span,
                    format!(
                        "preprocessing stopped: fuel ({} tokens) exhausted",
                        self.opts.fuel
                    ),
                    p.expn(),
                );
                // 読んだトークンをファイルのテキストとして残す。
                self.absorb(TriviaKind::SkippedTokens, &p, true);
                return None;
            }
            self.fuel_left -= 1;
            if !self.active() {
                self.inactive_token(p);
                continue;
            }
            match p.tok.kind {
                TokenKind::Directive => {
                    if self.stringify_depth > 0 && !self.is_builtin(&p) {
                        return Some(self.out_token(p));
                    }
                    self.directive(p);
                }
                TokenKind::MacroUsage => self.expand(p),
                TokenKind::Punct(
                    Punct::MacroPaste | Punct::MacroQuote | Punct::MacroEscapedQuote,
                ) if matches!(p.src, Src::File { .. }) => {
                    self.error(
                        codes::PP0026,
                        p.tok.span,
                        "this token is only allowed in the text of a macro definition (§22.5.1)",
                        ExpnId::NONE,
                    );
                    self.absorb(TriviaKind::SkippedTokens, &p, true);
                }
                _ => return Some(self.out_token(p)),
            }
        }
    }

    /// 読んだトークンを出力の形にする (先行トリビアは `pending` へ。キーワード化。Q-1)。
    pub(crate) fn out_token(&mut self, p: Pulled) -> OutTok {
        self.pending.extend_from_slice(&self.cur_triv);
        let mut kind = p.tok.kind;
        if kind == TokenKind::Ident
            && p.tok.x & X_DECIDED == 0
            && let Some(k) = keyword(self.spelling(p.tok.span), self.cur_ver())
        {
            kind = TokenKind::Kw(k);
        }
        let mut flags = keep_flags(
            p.tok.flags,
            TokenFlags::SPACE_BEFORE | TokenFlags::MALFORMED,
        );
        let expn = p.expn();
        match p.src {
            Src::File { include, .. } => {
                flags |= keep_flags(p.tok.flags, TokenFlags::AT_LINE_START);
                if include {
                    flags |= TokenFlags::FROM_INCLUDE;
                }
            }
            Src::Expn(_) => {
                flags |= TokenFlags::FROM_EXPANSION;
                if self.innermost_file().is_some_and(|f| f.include) {
                    flags |= TokenFlags::FROM_INCLUDE;
                }
            }
        }
        for t in &self.pending {
            match t.kind {
                TriviaKind::Newline => {
                    flags |= TokenFlags::AT_LINE_START | TokenFlags::SPACE_BEFORE
                }
                TriviaKind::MacroUsage => {}
                _ => flags |= TokenFlags::SPACE_BEFORE,
            }
        }
        OutTok {
            kind,
            span: p.tok.span,
            expn,
            flags,
        }
    }

    /// 出力トークンを列に積む。
    fn emit(&mut self, o: OutTok) {
        self.out.design.on_token(o.kind);
        self.out
            .ts
            .push(o.kind, o.span, o.expn, o.flags, &self.pending);
        self.pending.clear();
    }

    /// 偽の区間のトークン (§22.6)。条件の指令だけを処理し、残りは無効テキストにする。
    fn inactive_token(&mut self, p: Pulled) {
        if p.tok.kind == TokenKind::Directive {
            use svsim_syntax::token::DirectiveKind as D;
            let name = self.spelling(p.tok.span)[1..].to_vec();
            if let Some(k @ (D::Ifdef | D::Ifndef | D::Elsif | D::Else | D::Endif)) =
                svsim_syntax::token::directive_kind(&name)
            {
                self.absorb(TriviaKind::Directive, &p, true);
                self.conditional(k, p);
                return;
            }
        }
        self.absorb(TriviaKind::DisabledText, &p, false);
    }

    // ---------------------------------------------------------------------------------------------
    // 展開表と仮想ファイル

    /// 展開を表に足す。
    pub(crate) fn new_expansion(&mut self, e: Expansion, depth: u32) -> ExpnId {
        let parent = e.parent;
        let id = self.out.expansions.push(e);
        let top = if parent.is_none() {
            id
        } else {
            self.out.expn_info[parent.index()].top
        };
        self.out.expn_info.push(ExpnInfo { depth, top });
        id
    }

    /// 展開 `id` の最上位の展開の仮想ファイル (無ければ作る。R-16)。
    pub(crate) fn vfile_for(&mut self, id: ExpnId) -> FileId {
        let top = self.out.expn_info[id.index()].top;
        if let Some((t, f)) = self.out.vfile
            && t == top
        {
            return f;
        }
        let e = &self.out.expansions[top];
        let f = self.sm.add_file(
            FileOrigin::MacroExpansion {
                call_site: e.call_site,
                def_site: e.def_site,
            },
            Vec::new(),
        );
        self.out.vfile = Some((top, f));
        f
    }

    /// `text` を展開 `id` の仮想ファイルに追記して字句解析し直す (連結・文字列化の結果。§22.5.1)。
    /// キーワードは今の位置の表で決める (Q-1: 連結の結果は使用位置の版)。
    pub(crate) fn relex(&mut self, text: &[u8], id: ExpnId) -> TokList {
        let vf = self.vfile_for(id);
        let span = self.sm.append_line(vf, text);
        let ver = self.cur_ver();
        let mut list = TokList::default();
        let mut sink = DiagSink::new();
        {
            let src = self.sm.snippet(span);
            let mut lx = Lexer::new(src, vf);
            let shift = |s: Span| Span::new(vf, s.lo + span.lo, s.hi + span.lo);
            loop {
                let t = lx.next_raw(&mut sink);
                if t.kind == TokenKind::Eof {
                    break;
                }
                let mut kind = t.kind;
                if kind == TokenKind::Ident
                    && let Some(k) = keyword(lx.spelling(t.span), ver)
                {
                    kind = TokenKind::Kw(k);
                }
                let tv: Vec<Trivia> = lx
                    .leading_trivia()
                    .iter()
                    .map(|x| Trivia {
                        kind: x.kind,
                        span: shift(x.span),
                        expn: id,
                    })
                    .collect();
                list.push(
                    XTok::new(
                        kind,
                        shift(t.span),
                        keep_flags(t.flags, TokenFlags::SPACE_BEFORE | TokenFlags::MALFORMED),
                        X_DECIDED,
                    ),
                    &tv,
                    Some(id),
                );
            }
        }
        for mut d in sink.into_sorted() {
            for l in &mut d.labels {
                if l.span.file == vf {
                    l.span = Span::new(vf, l.span.lo + span.lo, l.span.hi + span.lo);
                }
            }
            self.diags.emit(d);
        }
        list
    }

    // ---------------------------------------------------------------------------------------------
    // 診断

    /// 展開 `expn` の入れ子の注記 (内側から。最大 [`MAX_EXPANSION_NOTES`] 段)。
    pub(crate) fn expansion_notes(&self, expn: ExpnId) -> Vec<String> {
        crate::expansion_notes(self.sm, &self.out.expansions, expn)
    }

    /// 診断を出す。`span` が展開の仮想ファイルの外で、`expn` が展開の中なら、展開の注記を付ける
    /// (仮想ファイルの中の位置の注記は `render_human` が付ける)。
    pub(crate) fn diag(
        &mut self,
        severity: Severity,
        code: DiagCode,
        span: Span,
        msg: impl Into<String>,
        expn: ExpnId,
    ) {
        let mut d = Diagnostic::new(severity, msg)
            .with_code(code)
            .with_label(Label::primary(span, ""));
        d.notes = self.context_notes(span, expn);
        self.diags.emit(d);
    }

    /// 診断の注記: 展開の入れ子 (`span` が展開の仮想ファイルの外のとき。仮想ファイルの中の位置の
    /// 注記は `render_human` が付ける) と、`span` のファイルの include の連鎖。
    pub(crate) fn context_notes(&self, span: Span, expn: ExpnId) -> Vec<String> {
        let mut notes = Vec::new();
        if !matches!(
            self.sm.file(span.file).origin(),
            FileOrigin::MacroExpansion { .. }
        ) {
            notes.extend(self.expansion_notes(expn));
        }
        notes.extend(include_notes(self.sm, span.file));
        notes
    }

    /// エラーを出す。
    pub(crate) fn error(
        &mut self,
        code: DiagCode,
        span: Span,
        msg: impl Into<String>,
        expn: ExpnId,
    ) {
        self.diag(Severity::Error, code, span, msg, expn);
    }

    /// 未定義のマクロの使用 (R-31: 同じ名前は 1 ファイルにつき最初の 1 回だけ出し、残りは件数にする)。
    pub(crate) fn undefined_macro(&mut self, name: &[u8], span: Span, expn: ExpnId) {
        if let Some(&i) = self.out.undef.get(name) {
            self.out.undef_list[i].1 += 1;
            return;
        }
        let mut d = Diagnostic::error(format!(
            "undefined macro `{}` (§22.5.1)",
            String::from_utf8_lossy(name)
        ))
        .with_code(codes::PP0001)
        .with_label(Label::primary(span, ""));
        d.notes = self.context_notes(span, expn);
        self.out
            .undef
            .insert(name.to_vec(), self.out.undef_list.len());
        self.out.undef_list.push((d, 1));
    }

    fn flush_undefined(&mut self) {
        for (mut d, n) in std::mem::take(&mut self.out.undef_list) {
            if n > 1 {
                let more = n - 1;
                d = d.with_note(format!(
                    "the same undefined macro is used {more} more time{} in this file (not reported again)",
                    if more == 1 { "" } else { "s" }
                ));
            }
            self.diags.emit(d);
        }
        self.out.undef.clear();
    }

    /// 状態の変化を記録する (次に出力するトークンの添字から)。
    pub(crate) fn record_state(&mut self) {
        let idx = self.out.ts.len() as u32;
        self.out.dir_table.record(idx, self.state);
    }
}

/// `f` のうち `mask` のビットだけを残す。
pub(crate) fn keep_flags(f: TokenFlags, mask: TokenFlags) -> TokenFlags {
    let mut out = TokenFlags::NONE;
    for flag in [
        TokenFlags::AT_LINE_START,
        TokenFlags::SPACE_BEFORE,
        TokenFlags::FROM_EXPANSION,
        TokenFlags::FROM_INCLUDE,
        TokenFlags::MALFORMED,
    ] {
        if mask.contains(flag) && f.contains(flag) {
            out |= flag;
        }
    }
    out
}

/// ファイルを読む (4 GiB 以上は誤り。plan.md §7.1 R-24)。`hook` があればそれで読む
/// ([`crate::options::ReadHook`]。拒否は [`PreprocError::Rejected`])。
pub(crate) fn read_source(
    path: &Path,
    hook: Option<&crate::options::ReadHook>,
) -> Result<Vec<u8>, PreprocError> {
    if let Ok(m) = std::fs::metadata(path)
        && m.len() > u64::from(u32::MAX)
    {
        return Err(PreprocError::TooLarge {
            path: path.to_path_buf(),
            size: m.len(),
        });
    }
    if let Some(h) = hook {
        return (h.0)(path).map_err(|message| PreprocError::Rejected {
            path: path.to_path_buf(),
            message,
        });
    }
    std::fs::read(path).map_err(|error| PreprocError::Io {
        path: path.to_path_buf(),
        error,
    })
}

/// トークン列の綴りを空白 1 個で区切って並べる。
pub(crate) fn spell_list(sm: &SourceMap, l: &TokList) -> String {
    let mut s = String::new();
    for t in &l.toks {
        if t.is_placemarker() {
            continue;
        }
        if !s.is_empty() {
            s.push(' ');
        }
        s.push_str(&String::from_utf8_lossy(sm.snippet(t.span)));
    }
    s
}

/// `file` が include したファイルなら、include の位置の注記を内側から並べる
/// (最大 [`MAX_EXPANSION_NOTES`] 段、それより深い分は件数の注記 1 個)。
pub(crate) fn include_notes(sm: &SourceMap, file: FileId) -> Vec<String> {
    let mut notes = Vec::new();
    let mut omitted = 0usize;
    let mut f = file;
    while let FileOrigin::Include { from, .. } = sm.file(f).origin() {
        if notes.len() < MAX_EXPANSION_NOTES {
            let loc = sm.presented_location(from.file, from.lo);
            notes.push(format!("in the file included at {loc}"));
        } else {
            omitted += 1;
        }
        // include する側は自分より前に登録したファイル (連鎖は必ず終わる)。
        if from.file >= f {
            break;
        }
        f = from.file;
    }
    if omitted > 0 {
        notes.push(format!("... and {omitted} more include levels"));
    }
    notes
}

/// 展開の注記 (共通部分)。
pub(crate) fn expansion_notes_impl(
    sm: &SourceMap,
    table: &IndexVec<ExpnId, Expansion>,
    expn: ExpnId,
) -> Vec<String> {
    let mut notes = Vec::new();
    let mut omitted = 0usize;
    let mut e = expn;
    // 親は自分より前に作るので、添字は減っていく (無限にたどらない)。
    while !e.is_none() {
        let Some(x) = table.get(e) else { break };
        if notes.len() < MAX_EXPANSION_NOTES {
            let name = String::from_utf8_lossy(sm.snippet(x.macro_name)).into_owned();
            let name = name.strip_prefix('`').unwrap_or(&name).to_string();
            notes.push(macro_expansion_note(
                sm,
                Some(&name),
                x.call_site,
                x.def_site,
            ));
        } else {
            omitted += 1;
        }
        if !x.parent.is_none() && x.parent >= e {
            break;
        }
        e = x.parent;
    }
    if omitted > 0 {
        notes.push(omitted_expansions_note(omitted));
    }
    notes
}
