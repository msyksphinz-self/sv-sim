//! パーサの基盤: カーソル、期待、回復、イベント、深さの上限 (plan.md §3.5、M1-T4)。
//!
//! # 構成 (並列実装のための分割、plan.md §3.5)
//! - `mod.rs` (この file、T4): [`Parser`] (カーソル・先読み・期待・回復・燃料・入れ子の深さ・
//!   式の木の深さ・エラーの上限)、イベントとマーカ、[`parse_file`]。
//! - [`expr`] (T5): 式、範囲、リテラル、連結、呼び出し、min:typ:max、遅延。
//! - [`types`] (T5): データ型、ネット型、宣言、パラメータ。
//! - [`attr`] (T5): 属性 `(* ... *)`。
//! - [`stmt`] (T6a): 文、タイミング制御。
//! - [`module`] (T6b): 最上位、モジュール、ポート、インスタンス、generate、ゲート、関数・タスク、
//!   specify/specparam の読み飛ばし。
//!
//! # 書き方の約束 (下位モジュール向け)
//! - 木は直接作らない。[`Parser::start`] で [`Marker`] を取り、[`Marker::complete`] で閉じる。
//!   Pratt で左辺を後から包むときは [`CompletedMarker::precede`] を使う。
//! - 属性を前置できる構文は、呼び出し側が `start` してから [`attr::attributes`] を読み、
//!   その `Marker` を構文の関数に渡す (属性はその構文のノードの先頭の子になる。syntax_kind.rs の doc)。
//! - 式のノードは [`Parser::complete_expr`] で閉じる (式の木の深さ `max_expr_depth` を数える。N-5)。
//! - 再帰の入口は [`Parser::nested`] で包む (`max_nesting`、R-7)。数えるのは**構文の入れ子 1 段に
//!   つき 1 回**: 括弧の式 `(`、連結・複製 `{`、`begin`/`fork` のブロック、本体に文を持つ複合文
//!   (`if`・`case`・ループ・タイミング制御付きの文 等)、generate のブロック。単純な文 (代入・呼び出し) と、
//!   Pratt のループで作る演算子の連鎖では数えない (連鎖の深さは `max_expr_depth` が見る)。
//!   こうすると「括弧・`begin`・`if` を `max_nesting` 段ちょうど」が上限内に収まる (test-plan TC32)。
//!   `else if` の連鎖 (§12.4) はループで読み、連鎖全体で 1 段に数える (stmt.rs の `if_body`)。
//! - 1 段あたりの Rust のスタックの使用量は、debug ビルドで 3 KiB 程度までに抑えること
//!   (2 MiB のスタックで 512 段 + 余裕。`tests/cst_parser.rs` の小さな文法の実測は約 1.7 KiB/段)。
//! - 期待したトークンは [`Parser::expect_punct`] 等で読む。閉じ記号なら「挿入したことにして」続く。
//! - それ以外の誤りは [`Parser::err_recover`] / [`Parser::err_and_bump`] で `Error` ノードにして回復する。
//!   SystemVerilog 等の未対応の構文は [`Parser::unsupported`] で `UN0001` を出し `Unsupported` ノードにする。
//! - ループは必ずトークンを消費するか、抜けるようにする (保険として燃料と無進行の検出がある)。
//! - 燃料切れ・エラー上限で打ち切ると、先読みは [`TokenKind::Eof`] を返すようになる。
//!   呼び出し側は普通にファイルの終わりとして扱えばよい (残りのトークンは [`parse_file`] が
//!   `Error` ノードにまとめる)。

pub mod attr;
pub mod expr;
pub mod module;
pub mod stmt;
pub mod types;

use std::cell::Cell;
use std::num::NonZeroU32;

use svsim_common::diag::{DiagCode, DiagSink, Diagnostic, FixIt, Label};
use svsim_common::source::{FileId, Span};

use crate::cst::{SyntaxTree, SyntaxTreeBuilder};
use crate::keywords::{Keyword, KeywordVersion};
use crate::syntax_kind::SyntaxKind;
use crate::token::{Punct, Token, TokenFlags, TokenKind, TokenStream};
use crate::trivia::TriviaKind;

// ------------------------------------------------------------------------------------------------
// 診断コード
// ------------------------------------------------------------------------------------------------
// [要マネージャ判断] 本来は `codes.rs` に置く (plan.md §2.7)。M1-T4 の変更範囲に codes.rs が
// 無いのでここに置いた。codes.rs に移して `codes::ALL` に並べること。

/// 予期しないトークン (構文エラー一般)。読み飛ばしたトークンは `Error` ノードにする (plan.md §3.5 回復 2)。
pub const SY0001: DiagCode = DiagCode("SY0001");
/// 期待した閉じ記号 (`;` `)` `end` 等) が無い。挿入したことにして続ける (fix-it 付き。plan.md §3.5 回復 1)。
pub const SY0002: DiagCode = DiagCode("SY0002");
/// 入れ子が深すぎる (`max_nesting`、R-7)。その構文を `Error` ノードにして閉じ記号まで読み飛ばす。
pub const SY0003: DiagCode = DiagCode("SY0003");
/// 式の木が深すぎる (`max_expr_depth`、N-5)。その式を `Error` ノードにする。
pub const SY0004: DiagCode = DiagCode("SY0004");
/// 1 ファイルの構文エラーが `max_errors_per_file` を超えたので打ち切った (plan.md §3.5 回復 4)。
pub const SY0005: DiagCode = DiagCode("SY0005");
/// 燃料切れ (または無進行の検出) でパースを打ち切った (plan.md §3.5)。コーパスの時間切れの判定に使う。
pub const SY0006: DiagCode = DiagCode("SY0006");
/// 警告: Verilog (1364) のキーワード表の下の空の項目 `;` (モジュール項目・generate の項目・最上位の位置)。
/// IEEE 1800-2023 では合法 (A.1.11 package_or_generate_item_declaration の `;`) だが 1364-2005 の文法
/// (A.1.3 description、A.1.5 module_item / module_or_generate_item) には無い。主要なツールは
/// 1364 のモードでも受理するので、警告にとどめて受理する (M1-T6d、V-48)。[`ParseOptions::keyword_version`]
/// が SystemVerilog (1800) なら診断なしで受理する。
pub const SY0007: DiagCode = DiagCode("SY0007");
/// 未対応の構文 (SystemVerilog の構文、UDP、`config` 等。plan.md §1.3, §3.5)。メッセージに回す先を書く。
pub const UN0001: DiagCode = DiagCode("UN0001");

/// このモジュールの診断コード (codes.rs に移すまでの仮の表)。
pub const CODES: &[DiagCode] = &[
    SY0001, SY0002, SY0003, SY0004, SY0005, SY0006, SY0007, UN0001,
];

// ------------------------------------------------------------------------------------------------
// 入力と設定
// ------------------------------------------------------------------------------------------------

/// パーサの入力: プリプロセス済みのトークン列 (svsim-preproc の `PreprocessedFile` から作る)。
///
/// svsim-preproc は svsim-syntax に依存するので、パーサはこの借用のビューだけを受け取る (plan.md §2.1)。
#[derive(Clone, Copy, Debug)]
pub struct PreprocessedTokens<'a> {
    /// パースするファイル (コマンドラインのファイル)。
    pub file: FileId,
    /// トークン列。[`TokenKind::Eof`] で終わる約束。
    pub tokens: &'a TokenStream,
}

/// パーサの設定 (plan.md §3.5)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ParseOptions {
    /// 燃料: 先読み 1 回ごとに 1 減らし、0 で打ち切る (`SY0006`)。無限ループの保険と、コーパスの
    /// 時間切れの判定に使う (壁時計を使わない)。既定 [`ParseOptions::DEFAULT_FUEL`]。
    pub fuel: u64,
    /// 入れ子の深さの上限 (括弧、式、文、ブロック、generate の入れ子を合わせて数える。R-7)。
    /// 既定 [`ParseOptions::DEFAULT_MAX_NESTING`]。
    pub max_nesting: u32,
    /// 式の木の深さの上限 (括弧の入れ子に加え、2 項演算の左結合の連鎖 `a+b+c+…` の長さも数える。N-5)。
    /// 既定 2048。
    pub max_expr_depth: u32,
    /// 1 ファイルの構文エラー (`SY`/`UN`) の上限。既定 100。超えたら `SY0005` を 1 件出して打ち切る。
    pub max_errors_per_file: u32,
    /// ファイルのキーワード表の版 (`.sv`・`-sverilog` なら 1800-2023、それ以外は 1364-2005。
    /// svsim-preproc の `default_keywords` と同じ決め方)。既定は 1800-2023 (プリプロセッサの既定と同じ)。
    ///
    /// トークンの種類から分からない文法の差にだけ使う: 空の項目 `;` は SystemVerilog なら診断なし、
    /// Verilog なら警告 `SY0007` (M1-T6d)。ファイルの途中の `` `begin_keywords`` の区間は反映しない
    /// (ファイルの先頭の版で決める)。
    pub keyword_version: KeywordVersion,
}

impl ParseOptions {
    /// 燃料の既定値。先読みはトークン 1 個あたり数回〜数十回なので、数千万トークン (数百万行) まで足りる。
    /// driver は入力の大きさに応じて増やしてよい。
    pub const DEFAULT_FUEL: u64 = 1 << 30;
    /// `max_nesting` の既定値。cargo test の既定の 2 MiB のスタックのスレッドで、上限ちょうどの
    /// 入れ子が debug ビルドで通ることを確かめて決めた (R-7)。
    ///
    /// M1-T6c の再測定 (本物の文法、モジュールの文脈、debug ビルド、`tests/nesting.rs` の `stack_probe` で
    /// 上限ちょうどの入れ子が通る最小のスタックを二分探索): 512 段で、文 (`begin`・`if`・ループ・
    /// タイミング制御) が約 0.60〜0.66 MiB (約 1.2〜1.3 KiB/段)、`case` と generate の構文が約 0.72〜1.07 MiB
    /// (約 1.4〜2.1 KiB/段)、式 (括弧・連結・選択・呼び出し) とインスタンスの接続・ポートの並びが約
    /// 1.04〜1.18 MiB (約 2.1〜2.3 KiB/段)。最悪 (呼び出し `f(f(...))`) で 2 MiB に対して約 1.7 倍の余裕が
    /// あるので 512 のままとする。
    pub const DEFAULT_MAX_NESTING: u32 = 512;
    /// `max_expr_depth` の既定値 (N-5)。
    pub const DEFAULT_MAX_EXPR_DEPTH: u32 = 2048;
    /// `max_errors_per_file` の既定値。
    pub const DEFAULT_MAX_ERRORS_PER_FILE: u32 = 100;
}

impl Default for ParseOptions {
    fn default() -> Self {
        ParseOptions {
            fuel: Self::DEFAULT_FUEL,
            max_nesting: Self::DEFAULT_MAX_NESTING,
            max_expr_depth: Self::DEFAULT_MAX_EXPR_DEPTH,
            max_errors_per_file: Self::DEFAULT_MAX_ERRORS_PER_FILE,
            keyword_version: KeywordVersion::V1800_2023,
        }
    }
}

/// 1 ファイルをパースする (plan.md §3.5)。
///
/// 必ず木を返す (panic しない)。入力の全トークンが木に入る (ロスレス、S-3)。
/// 構文エラーは `diags` に出し、読み飛ばしたトークンは `Error` ノードにする。
pub fn parse_file(
    input: PreprocessedTokens<'_>,
    opts: &ParseOptions,
    diags: &mut DiagSink,
) -> SyntaxTree {
    parse_with(input, opts, diags, |p| {
        while !p.at_eof() {
            let before = p.token_pos();
            module::description(p);
            if p.token_pos() == before && !p.at_eof() {
                // 進まなかった (description の不具合の保険)。1 トークン読み飛ばす。
                p.err_and_bump("expected a module or other top-level item");
            }
        }
    })
}

/// 文法 `grammar` でパースする ([`parse_file`] の中身。テストで部分的な文法を試すのにも使う)。
///
/// 根の `SourceText` ノードを開いてから `grammar` を 1 回呼ぶ。`grammar` が読み残したトークン
/// (打ち切りの後の残りを含む) は `Error` ノードにまとめ、最後に `Eof` を根の子にする。
/// 打ち切りで読み残した場合を除き、読み残しには `SY0001` を出す。
pub fn parse_with(
    input: PreprocessedTokens<'_>,
    opts: &ParseOptions,
    diags: &mut DiagSink,
    grammar: impl FnOnce(&mut Parser<'_>),
) -> SyntaxTree {
    let mut p = Parser::new(input, opts, diags);
    let root = p.start();
    grammar(&mut p);
    p.attach_rest();
    root.complete(&mut p, SyntaxKind::SourceText);
    p.finish()
}

// ------------------------------------------------------------------------------------------------
// トークンの集合
// ------------------------------------------------------------------------------------------------

/// トークンの種類の集合 (同期集合などに使う)。`const` で作れる。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct TokenSet {
    kw: [u64; 4],
    punct: [u64; 2],
    other: u32,
}

impl TokenSet {
    /// 空集合。
    pub const EMPTY: TokenSet = TokenSet {
        kw: [0; 4],
        punct: [0; 2],
        other: 0,
    };

    /// 種類の並びから作る。
    pub const fn new(kinds: &[TokenKind]) -> TokenSet {
        let mut s = TokenSet::EMPTY;
        let mut i = 0;
        while i < kinds.len() {
            s = s.with(kinds[i]);
            i += 1;
        }
        s
    }

    /// キーワードの並びから作る。
    pub const fn keywords(kws: &[Keyword]) -> TokenSet {
        let mut s = TokenSet::EMPTY;
        let mut i = 0;
        while i < kws.len() {
            s = s.with(TokenKind::Kw(kws[i]));
            i += 1;
        }
        s
    }

    /// 記号の並びから作る。
    pub const fn puncts(ps: &[Punct]) -> TokenSet {
        let mut s = TokenSet::EMPTY;
        let mut i = 0;
        while i < ps.len() {
            s = s.with(TokenKind::Punct(ps[i]));
            i += 1;
        }
        s
    }

    /// `k` を加えた集合。
    pub const fn with(mut self, k: TokenKind) -> TokenSet {
        match k {
            TokenKind::Kw(kw) => {
                let b = kw as usize;
                self.kw[b / 64] |= 1 << (b % 64);
            }
            TokenKind::Punct(p) => {
                let b = p as usize;
                self.punct[b / 64] |= 1 << (b % 64);
            }
            other => self.other |= 1 << other_bit(other),
        }
        self
    }

    /// 和集合。
    pub const fn union(self, o: TokenSet) -> TokenSet {
        TokenSet {
            kw: [
                self.kw[0] | o.kw[0],
                self.kw[1] | o.kw[1],
                self.kw[2] | o.kw[2],
                self.kw[3] | o.kw[3],
            ],
            punct: [self.punct[0] | o.punct[0], self.punct[1] | o.punct[1]],
            other: self.other | o.other,
        }
    }

    /// `k` を含めば `true`。
    pub const fn contains(&self, k: TokenKind) -> bool {
        match k {
            TokenKind::Kw(kw) => {
                let b = kw as usize;
                self.kw[b / 64] & (1 << (b % 64)) != 0
            }
            TokenKind::Punct(p) => {
                let b = p as usize;
                self.punct[b / 64] & (1 << (b % 64)) != 0
            }
            other => self.other & (1 << other_bit(other)) != 0,
        }
    }
}

/// キーワード・記号以外の種類のビット位置。
const fn other_bit(k: TokenKind) -> u32 {
    match k {
        TokenKind::Ident => 0,
        TokenKind::EscapedIdent => 1,
        TokenKind::SystemIdent => 2,
        TokenKind::IntSize => 3,
        TokenKind::IntBase => 4,
        TokenKind::IntDigits => 5,
        TokenKind::UnbasedUnsized => 6,
        TokenKind::UnsizedDecimal => 7,
        TokenKind::RealLit => 8,
        TokenKind::TimeLit => 9,
        TokenKind::StringLit => 10,
        TokenKind::Directive => 11,
        TokenKind::MacroUsage => 12,
        TokenKind::Unknown => 13,
        TokenKind::Eof => 14,
        // Kw / Punct は呼び出し側で分けている。
        TokenKind::Kw(_) | TokenKind::Punct(_) => 31,
    }
}

/// 回復の同期集合の部品 (plan.md §3.5 回復 2)。下位モジュールはこれを組み合わせて使ってよい。
pub mod sync {
    use super::TokenSet;
    use crate::keywords::Keyword as K;
    use crate::token::Punct as P;

    /// 最上位の項目の始まり (A.1.2 description。未対応のものを含む)。
    pub const TOP_START: TokenSet = TokenSet::keywords(&[
        K::Module,
        K::Macromodule,
        K::Primitive,
        K::Config,
        K::Package,
        K::Interface,
        K::Program,
        K::Class,
        K::Checker,
    ]);

    /// モジュール項目の始まりのキーワード (A.1.4。未対応の SystemVerilog のものを一部含む)。
    pub const ITEM_START: TokenSet = TokenSet::keywords(&[
        // 宣言 (§6)
        K::Wire,
        K::Tri,
        K::Wand,
        K::Wor,
        K::Tri0,
        K::Tri1,
        K::Trireg,
        K::Supply0,
        K::Supply1,
        K::Triand,
        K::Trior,
        K::Uwire,
        K::Reg,
        K::Integer,
        K::Time,
        K::Real,
        K::Realtime,
        K::Event,
        K::Parameter,
        K::Localparam,
        K::Genvar,
        K::Specparam,
        K::Input,
        K::Output,
        K::Inout,
        // 項目
        K::Assign,
        K::Initial,
        K::Always,
        K::Function,
        K::Task,
        K::Generate,
        K::Defparam,
        K::Specify,
        // ゲート (§28)
        K::And,
        K::Nand,
        K::Or,
        K::Nor,
        K::Xor,
        K::Xnor,
        K::Buf,
        K::Not,
        K::Bufif0,
        K::Bufif1,
        K::Notif0,
        K::Notif1,
        K::Pullup,
        K::Pulldown,
        K::Nmos,
        K::Pmos,
        K::Cmos,
        K::Rnmos,
        K::Rpmos,
        K::Rcmos,
        K::Tran,
        K::Rtran,
        K::Tranif0,
        K::Tranif1,
        K::Rtranif0,
        K::Rtranif1,
        // SystemVerilog (UN で回復する)
        K::AlwaysFf,
        K::AlwaysComb,
        K::AlwaysLatch,
        K::Logic,
        K::Bit,
        K::Int,
        K::Typedef,
    ]);

    /// 文の始まりのキーワードと記号 (A.6.4)。
    pub const STMT_START: TokenSet = TokenSet::keywords(&[
        K::Begin,
        K::Fork,
        K::If,
        K::Case,
        K::Casez,
        K::Casex,
        K::For,
        K::While,
        K::Repeat,
        K::Forever,
        K::Wait,
        K::Disable,
        K::Assign,
        K::Deassign,
        K::Force,
        K::Release,
    ])
    .union(TokenSet::puncts(&[P::Hash, P::At, P::MinusGt]));

    /// ブロック・構文の終わりのキーワード。回復で読み飛ばしを止める位置。
    pub const BLOCK_END: TokenSet = TokenSet::keywords(&[
        K::End,
        K::Join,
        K::Endcase,
        K::Endmodule,
        K::Endfunction,
        K::Endtask,
        K::Endgenerate,
        K::Endspecify,
        K::Endprimitive,
        K::Endconfig,
    ]);

    /// 読み飛ばしの後に止まる (消費する) 記号 `;`。
    pub const SEMI: TokenSet = TokenSet::puncts(&[P::Semi]);
}

// ------------------------------------------------------------------------------------------------
// イベントとマーカ
// ------------------------------------------------------------------------------------------------

/// 木の構築のイベント (plan.md §3.4)。
#[derive(Clone, Copy, Debug)]
enum Event {
    /// ノードを開く。`kind == None` は破棄したマーカ。`forward_parent` は、このノードを後から
    /// 包んだ ([`CompletedMarker::precede`]) ノードの Start イベントへの相対位置。
    Start {
        kind: Option<SyntaxKind>,
        forward_parent: Option<NonZeroU32>,
    },
    /// 次のトークンを付ける。
    Token,
    /// ノードを閉じる。
    Finish,
    /// 処理済み (forward_parent で先に開いた Start)。
    Done,
}

/// 開いたノード。[`Marker::complete`] で閉じるか [`Marker::abandon`] で捨てる。
#[must_use = "a Marker must be completed or abandoned"]
#[derive(Debug)]
pub struct Marker {
    event: u32,
    token: u32,
}

impl Marker {
    /// 種類 `kind` で閉じる。
    pub fn complete(self, p: &mut Parser<'_>, kind: SyntaxKind) -> CompletedMarker {
        match &mut p.events[self.event as usize] {
            Event::Start { kind: k, .. } => *k = Some(kind),
            _ => unreachable!("marker does not point at a Start event"),
        }
        p.events.push(Event::Finish);
        CompletedMarker {
            event: self.event,
            token: self.token,
            kind,
        }
    }

    /// 捨てる (ノードを作らない。開いた後に付けたトークン・子ノードは親の子になる)。
    pub fn abandon(self, p: &mut Parser<'_>) {
        let i = self.event as usize;
        if i + 1 == p.events.len() {
            p.events.pop();
        } else {
            match &mut p.events[i] {
                Event::Start { kind, .. } => *kind = None,
                _ => unreachable!("marker does not point at a Start event"),
            }
        }
    }
}

/// 閉じたノード。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CompletedMarker {
    event: u32,
    token: u32,
    kind: SyntaxKind,
}

impl CompletedMarker {
    /// このノードを子として包む新しいノードを開く (Pratt の左辺、後置の選択など)。
    pub fn precede(self, p: &mut Parser<'_>) -> Marker {
        let mut new = p.start();
        let rel = new.event - self.event;
        match &mut p.events[self.event as usize] {
            Event::Start { forward_parent, .. } => {
                *forward_parent = Some(NonZeroU32::new(rel).expect("precede: same event"));
            }
            _ => unreachable!("marker does not point at a Start event"),
        }
        // 包むノードは、包まれるノードの最初のトークンから始まる。
        new.token = self.token;
        new
    }

    /// 種類を変える。
    pub fn change_kind(&mut self, p: &mut Parser<'_>, kind: SyntaxKind) {
        match &mut p.events[self.event as usize] {
            Event::Start { kind: k, .. } => *k = Some(kind),
            _ => unreachable!("marker does not point at a Start event"),
        }
        self.kind = kind;
    }

    /// 種類。
    pub fn kind(self) -> SyntaxKind {
        self.kind
    }
}

/// 閉じた式のノードと、その木の深さ (葉 = 1、子の深さの最大 + 1。N-5)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CompletedExpr {
    /// ノード。
    pub marker: CompletedMarker,
    /// 木の深さ。`max_expr_depth` を超えたもの (`Error` にしたもの) は超えた値のまま持つ
    /// (外側の式も `Error` にし、診断は最初の 1 回だけにするため)。
    pub depth: u32,
}

impl CompletedExpr {
    /// [`CompletedMarker::precede`]。
    pub fn precede(self, p: &mut Parser<'_>) -> Marker {
        self.marker.precede(p)
    }
}

// ------------------------------------------------------------------------------------------------
// パーサ
// ------------------------------------------------------------------------------------------------

/// 打ち切りの理由。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stop {
    Fuel,
    Stall,
    ErrorLimit,
}

/// 無進行 (トークンを消費しない先読み) の回数の上限。正しい文法では入れ子の深さ × 数十回で収まる。
const STALL_LIMIT: u32 = 1 << 22;

/// パーサの状態 (カーソル、イベント、診断、上限)。下位モジュールの関数が受け取る。
///
/// crate の外からは [`parse_file`] (と、テスト用の [`parse_with`]) を使う。
pub struct Parser<'a> {
    file: FileId,
    stream: &'a TokenStream,
    tokens: &'a [Token],
    /// 次のトークンの添字。
    pos: usize,
    /// 最初の Eof の添字 (無ければトークンの個数)。
    eof: usize,
    events: Vec<Event>,
    opts: ParseOptions,
    diags: &'a mut DiagSink,
    fuel: Cell<u64>,
    stall: Cell<u32>,
    stop: Cell<Option<Stop>>,
    stop_reported: bool,
    nesting: u32,
    errors: u32,
    /// 回復の後、トークンを 1 つ正常に消費するまで `true` (新しい構文エラーを出さない。回復 3)。
    recovering: bool,
    /// `generate ... endgenerate` の領域の中なら `true` (module.rs が使う。領域の入れ子の検出と、
    /// 領域の中の裸の `begin` の受理。1364-2005 §12.4、1364-2001 互換)。
    in_generate_region: bool,
}

impl<'a> Parser<'a> {
    fn new(input: PreprocessedTokens<'a>, opts: &ParseOptions, diags: &'a mut DiagSink) -> Self {
        let tokens = input.tokens.tokens();
        let eof = tokens
            .iter()
            .position(|t| t.kind == TokenKind::Eof)
            .unwrap_or(tokens.len());
        Parser {
            file: input.file,
            stream: input.tokens,
            tokens,
            pos: 0,
            eof,
            events: Vec::new(),
            opts: *opts,
            diags,
            fuel: Cell::new(opts.fuel),
            stall: Cell::new(0),
            stop: Cell::new(None),
            stop_reported: false,
            nesting: 0,
            errors: 0,
            recovering: false,
            in_generate_region: false,
        }
    }

    // -------------------------------------------------------------------- 状態

    /// 設定。
    pub fn options(&self) -> &ParseOptions {
        &self.opts
    }

    /// パースしているファイル。
    pub fn file(&self) -> FileId {
        self.file
    }

    /// 次のトークンの添字 (進んだかどうかの判定に使う)。
    pub fn token_pos(&self) -> usize {
        self.pos
    }

    /// 今の入れ子の深さ。
    pub fn nesting_depth(&self) -> u32 {
        self.nesting
    }

    /// このファイルで出した構文エラーの件数。
    pub fn error_count(&self) -> u32 {
        self.errors
    }

    /// 打ち切った (燃料切れ・エラー上限) なら `true`。
    pub fn is_stopped(&self) -> bool {
        self.stop.get().is_some()
    }

    /// 回復中 (新しい構文エラーを出さない状態) なら `true`。
    pub fn is_recovering(&self) -> bool {
        self.recovering
    }

    /// 回復中の状態を解く (次の構文エラーを報告する)。未対応の構文 1 つを読み飛ばし終えた後など、
    /// 読み飛ばしたトークンが「正常な消費」に当たる場合に使う (回復 3 の「回復」ではないとき)。
    pub fn end_recovery(&mut self) {
        self.recovering = false;
    }

    /// `generate ... endgenerate` の領域の中なら `true`。
    pub fn in_generate_region(&self) -> bool {
        self.in_generate_region
    }

    /// 領域の中かどうかを設定し、前の値を返す (領域を読み終えたら前の値に戻すこと)。
    pub fn set_in_generate_region(&mut self, v: bool) -> bool {
        std::mem::replace(&mut self.in_generate_region, v)
    }

    // -------------------------------------------------------------------- 先読み

    /// 燃料と無進行の検出。
    fn tick(&self) {
        let f = self.fuel.get();
        if f == 0 {
            self.stop.set(Some(Stop::Fuel));
            return;
        }
        self.fuel.set(f - 1);
        let s = self.stall.get() + 1;
        self.stall.set(s);
        if s > STALL_LIMIT {
            self.stop.set(Some(Stop::Stall));
        }
    }

    /// `n` 個先のトークン (0 = 次のトークン)。ファイルの終わりより先・打ち切りの後は `None`。
    pub fn nth_token(&self, n: usize) -> Option<&'a Token> {
        if self.stop.get().is_some() {
            return None;
        }
        self.tick();
        if self.stop.get().is_some() {
            return None;
        }
        let i = self.pos.saturating_add(n);
        if i < self.eof {
            Some(&self.tokens[i])
        } else {
            None
        }
    }

    /// `n` 個先のトークンの種類。ファイルの終わりより先・打ち切りの後は [`TokenKind::Eof`]。
    pub fn nth(&self, n: usize) -> TokenKind {
        self.nth_token(n).map_or(TokenKind::Eof, |t| t.kind)
    }

    /// 次のトークンの種類。
    pub fn current(&self) -> TokenKind {
        self.nth(0)
    }

    /// `n` 個先のトークンの属性 (`(*` が続けて書かれているか等の判断用)。
    pub fn nth_flags(&self, n: usize) -> TokenFlags {
        self.nth_token(n).map_or(TokenFlags::NONE, |t| t.flags)
    }

    /// `n` 個先のトークンが、その前のトークンと空白・改行・コメントを挟まずに並んでいるか (間にあってよいのは
    /// マクロの使用だけ)。マクロ展開で 2 つ以上のトークンに分かれた数値の桁 (`` 8'h`V`` の `1F` → `1` と `F`)
    /// を 1 つにまとめるときに使う (§5.7.1、§22.5.1)。
    pub fn nth_glued(&self, n: usize) -> bool {
        self.nth_token(n).is_some_and(|t| {
            self.stream
                .leading(t)
                .iter()
                .all(|x| x.kind == TriviaKind::MacroUsage)
        })
    }

    /// 次のトークンが `kind` なら `true`。
    pub fn at(&self, kind: TokenKind) -> bool {
        self.current() == kind
    }

    /// `n` 個先のトークンが `kind` なら `true`。
    pub fn nth_at(&self, n: usize, kind: TokenKind) -> bool {
        self.nth(n) == kind
    }

    /// 次のトークンが記号 `p` なら `true`。
    pub fn at_punct(&self, p: Punct) -> bool {
        self.at(TokenKind::Punct(p))
    }

    /// 次のトークンがキーワード `k` なら `true`。
    pub fn at_kw(&self, k: Keyword) -> bool {
        self.at(TokenKind::Kw(k))
    }

    /// 次のトークンが集合 `set` に入っていれば `true`。
    pub fn at_set(&self, set: TokenSet) -> bool {
        set.contains(self.current())
    }

    /// 次のトークンが識別子 (単純・エスケープ。§5.6) なら `true`。
    pub fn at_ident(&self) -> bool {
        matches!(self.current(), TokenKind::Ident | TokenKind::EscapedIdent)
    }

    /// ファイルの終わり (または打ち切りの後) なら `true`。
    pub fn at_eof(&self) -> bool {
        self.current() == TokenKind::Eof
    }

    /// 次のトークンの位置。ファイルの終わりでは Eof の位置 (打ち切りの後も実際の次のトークンの位置)。
    pub fn current_span(&self) -> Span {
        match self.tokens.get(self.pos.min(self.eof)) {
            Some(t) => t.span,
            None => self.prev_span().unwrap_or(Span::new(self.file, 0, 0)),
        }
    }

    /// 最後に消費したトークンの位置。
    pub fn prev_span(&self) -> Option<Span> {
        self.pos.checked_sub(1).map(|i| self.tokens[i].span)
    }

    // -------------------------------------------------------------------- 消費

    /// 次のトークンを今のノードの子にする (正常な消費。回復中の状態を解く)。
    /// ファイルの終わり・打ち切りの後は何もしない。
    pub fn bump(&mut self) {
        if self.bump_raw() {
            self.recovering = false;
        }
    }

    /// 次のトークンを付ける (回復中の状態は変えない)。付けたら `true`。
    fn bump_raw(&mut self) -> bool {
        if self.stop.get().is_some() || self.pos >= self.eof {
            return false;
        }
        self.events.push(Event::Token);
        self.pos += 1;
        self.stall.set(0);
        true
    }

    /// 次のトークンが `kind` なら消費して `true`。
    pub fn eat(&mut self, kind: TokenKind) -> bool {
        if self.at(kind) {
            self.bump();
            true
        } else {
            false
        }
    }

    /// 次のトークンが記号 `p` なら消費して `true`。
    pub fn eat_punct(&mut self, p: Punct) -> bool {
        self.eat(TokenKind::Punct(p))
    }

    /// 次のトークンがキーワード `k` なら消費して `true`。
    pub fn eat_kw(&mut self, k: Keyword) -> bool {
        self.eat(TokenKind::Kw(k))
    }

    /// 次のトークンが `kind` なら消費して `true`。そうでなければ診断を出して `false` (消費しない)。
    ///
    /// `kind` が閉じ記号 ([`is_closer`]: `;` `)` `]` `}` `end` `endmodule` 等) なら、
    /// 「挿入したことにして」続けるための `SY0002` (fix-it 付き) を出す (plan.md §3.5 回復 1)。
    /// それ以外は `SY0001`。呼び出し側は必要なら [`Parser::err_recover`] で回復する。
    pub fn expect(&mut self, kind: TokenKind) -> bool {
        if self.eat(kind) {
            return true;
        }
        let what = describe_kind(kind);
        if is_closer(kind) {
            let at = self
                .prev_span()
                .map_or(self.current_span(), |s| Span::new(s.file, s.hi, s.hi));
            let d = Diagnostic::error(format!("missing {what}"))
                .with_code(SY0002)
                .with_label(Label::primary(at, format!("expected {what} here")))
                .with_fixit(FixIt {
                    span: at,
                    replacement: kind_spelling(kind).to_string(),
                    message: format!("insert {what}"),
                });
            self.emit_error(d);
        } else {
            let found = describe_kind(self.current());
            self.error(format!("expected {what}, found {found}"));
        }
        false
    }

    /// [`Parser::expect`] の記号版。
    pub fn expect_punct(&mut self, p: Punct) -> bool {
        self.expect(TokenKind::Punct(p))
    }

    /// [`Parser::expect`] のキーワード版。
    pub fn expect_kw(&mut self, k: Keyword) -> bool {
        self.expect(TokenKind::Kw(k))
    }

    /// 識別子 (単純・エスケープ) を期待する。無ければ `SY0001` を出して `false` (消費しない)。
    ///
    /// ただし、閉じ記号でないキーワードの直後が `;` `,` `=` `)` なら、キーワードを識別子に使った誤り
    /// (`reg module;`、`input begin,` 等。§5.6.2 キーワードは識別子にできない) とみなし、`SY0001` を出して
    /// そのキーワードを `Error` ノードにして読み、識別子があったものとして `true` を返す
    /// (呼び出し側は続き (範囲・`=` 等) を普通に読める。`module` が次のモジュールの始まりと
    /// 誤解されて木が割れないように。M1-T6c)。
    pub fn expect_ident(&mut self) -> bool {
        self.expect_ident_or_misused_kw(TokenSet::puncts(&[
            Punct::Semi,
            Punct::Comma,
            Punct::Eq,
            Punct::RParen,
        ]))
    }

    /// 名前付きの接続・ポート `.name(` の名前の位置で識別子を期待する ([`Parser::expect_ident`] の
    /// 専用版)。キーワードの直後が `(` でも、キーワードを識別子に使った誤り (`.begin(x)`) とみなして
    /// `Error` にし、`true` を返す (一般の `expect_ident` は `(` を見ない: `begin (` 等を誤って
    /// 食べないため。M1-T6c)。
    pub fn expect_port_name(&mut self) -> bool {
        self.expect_ident_or_misused_kw(TokenSet::puncts(&[Punct::LParen]))
    }

    /// 識別子を期待する。閉じ記号でないキーワードの直後が `follow` のトークンなら、キーワードを
    /// 識別子に使った誤りとして `Error` ノードにし `true` を返す。
    fn expect_ident_or_misused_kw(&mut self, follow: TokenSet) -> bool {
        if self.at_ident() {
            self.bump();
            true
        } else if let TokenKind::Kw(kw) = self.current()
            && !is_closer(self.current())
            && follow.contains(self.nth(1))
        {
            self.error(format!(
                "expected an identifier, found keyword `{}` (keywords cannot be used as identifiers)",
                kw.as_str()
            ));
            let m = self.start();
            self.bump_raw();
            m.complete(self, SyntaxKind::Error);
            true
        } else {
            let found = describe_kind(self.current());
            self.error(format!("expected an identifier, found {found}"));
            false
        }
    }

    // -------------------------------------------------------------------- ノード

    /// ノードを開く。
    pub fn start(&mut self) -> Marker {
        let event = u32::try_from(self.events.len()).expect("too many parser events");
        self.events.push(Event::Start {
            kind: None,
            forward_parent: None,
        });
        Marker {
            event,
            token: self.pos as u32,
        }
    }

    /// 式のノードを閉じ、木の深さを検査する (N-5)。
    ///
    /// `child_depth` は子の式の深さの最大 (葉なら 0)。深さ = `child_depth + 1` が
    /// `max_expr_depth` を超えたら、種類を `Error` に変え、子がまだ上限内なら (= 最初に超えた
    /// ノードなら) `SY0004` を 1 件出す。
    pub fn complete_expr(
        &mut self,
        m: Marker,
        kind: SyntaxKind,
        child_depth: u32,
    ) -> CompletedExpr {
        let depth = child_depth.saturating_add(1);
        let max = self.opts.max_expr_depth;
        let start_tok = m.token as usize;
        let mut cm = m.complete(self, kind);
        if depth > max {
            cm.change_kind(self, SyntaxKind::Error);
            if child_depth <= max {
                let span = self.span_from(start_tok);
                let d = Diagnostic::error(format!(
                    "expression is nested too deeply (more than {max} levels)"
                ))
                .with_code(SY0004)
                .with_label(Label::primary(span, ""));
                self.emit_error(d);
            }
        }
        CompletedExpr { marker: cm, depth }
    }

    /// トークン `start` から最後に消費したトークンまでの位置 (別ファイルなら `start` の位置)。
    fn span_from(&self, start: usize) -> Span {
        let Some(first) = self.tokens.get(start).filter(|_| start < self.pos) else {
            return self.current_span();
        };
        let first = first.span;
        match self.prev_span() {
            Some(last) if last.file == first.file && last.hi >= first.lo => {
                Span::new(first.file, first.lo, last.hi)
            }
            _ => first,
        }
    }

    /// 入れ子 1 段 (R-7)。深さが `max_nesting` 未満なら 1 段深くして `f` を呼ぶ。
    ///
    /// 上限に達していたら `SY0003` を出し、次の構文を閉じ記号まで読み飛ばして ([`Parser::skip_balanced`])
    /// `Error` ノードにし、`Err` でそのノードを返す (`f` は呼ばない。Rust のスタックを溢れさせない)。
    /// 構文が `if` で始まるなら (`if` 文、if の generate)、続く `else` の枝も同じ `Error` に読み込む
    /// (§12.4、§27.5。`else` が外側に残って誤りが連鎖しないように)。
    pub fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> Result<T, CompletedMarker> {
        if self.nesting >= self.opts.max_nesting {
            let max = self.opts.max_nesting;
            let d = Diagnostic::error(format!("nesting is too deep (more than {max} levels)"))
                .with_code(SY0003)
                .with_label(Label::primary(self.current_span(), ""));
            self.emit_error(d);
            let is_if = self.at_kw(Keyword::If);
            let m = self.start();
            self.skip_balanced();
            while is_if && self.at_kw(Keyword::Else) {
                self.bump_raw();
                self.skip_balanced();
            }
            return Err(m.complete(self, SyntaxKind::Error));
        }
        self.nesting += 1;
        let r = f(self);
        self.nesting -= 1;
        Ok(r)
    }

    // -------------------------------------------------------------------- 診断と回復

    /// 構文エラーを出す (回復中・打ち切りの後は出さない)。件数が `max_errors_per_file` を超えたら
    /// 代わりに `SY0005` を出して打ち切る。出したら `true`。
    pub fn emit_error(&mut self, d: Diagnostic) -> bool {
        if self.stop.get().is_some() || self.recovering {
            return false;
        }
        self.recovering = true;
        if self.errors >= self.opts.max_errors_per_file {
            let max = self.opts.max_errors_per_file;
            self.diags.emit(
                Diagnostic::error(format!(
                    "too many syntax errors in this file (more than {max}); parsing stopped"
                ))
                .with_code(SY0005)
                .with_label(Label::primary(self.current_span(), "")),
            );
            self.stop.set(Some(Stop::ErrorLimit));
            self.stop_reported = true;
            return false;
        }
        self.errors += 1;
        self.diags.emit(d);
        true
    }

    /// 警告を出す (打ち切りの後は出さない)。構文エラーの件数に数えず、回復の状態も変えない。
    pub fn emit_warning(&mut self, d: Diagnostic) {
        if self.stop.get().is_none() {
            self.diags.emit(d);
        }
    }

    /// 次のトークンの位置に `SY0001` を出す。
    pub fn error(&mut self, msg: impl Into<String>) -> bool {
        let d = Diagnostic::error(msg)
            .with_code(SY0001)
            .with_label(Label::primary(self.current_span(), ""));
        self.emit_error(d)
    }

    /// `SY0001` を出し、次のトークン 1 個を `Error` ノードにする (ファイルの終わりでは空の `Error`)。
    pub fn err_and_bump(&mut self, msg: impl Into<String>) -> CompletedMarker {
        self.error(msg);
        let m = self.start();
        self.bump_raw();
        m.complete(self, SyntaxKind::Error)
    }

    /// トークンを `Error` ノードにまとめて読み飛ばす。`stop_before` のトークンの手前、または
    /// `stop_after` のトークンを消費した直後、またはファイルの終わりで止まる。
    /// 1 個も読み飛ばさなければノードを作らず `None`。
    pub fn skip_until(
        &mut self,
        stop_before: TokenSet,
        stop_after: TokenSet,
    ) -> Option<CompletedMarker> {
        if self.at_eof() || self.at_set(stop_before) {
            return None;
        }
        let m = self.start();
        while !self.at_eof() && !self.at_set(stop_before) {
            let k = self.current();
            self.bump_raw();
            if stop_after.contains(k) {
                break;
            }
        }
        Some(m.complete(self, SyntaxKind::Error))
    }

    /// `SY0001` を出してから [`Parser::skip_until`] で回復する (plan.md §3.5 回復 2)。
    pub fn err_recover(
        &mut self,
        msg: impl Into<String>,
        stop_before: TokenSet,
        stop_after: TokenSet,
    ) -> Option<CompletedMarker> {
        self.error(msg);
        self.skip_until(stop_before, stop_after)
    }

    /// 未対応の構文 (plan.md §1.3, §3.5): 次のトークンの位置に `UN0001`
    /// (「`what` は `milestone` で対応」) を出し、[`Parser::skip_until`] と同じ規則で読み飛ばして
    /// `Unsupported` ノードにする (少なくとも 1 トークン読み飛ばす。ファイルの終わりでは空)。
    pub fn unsupported(
        &mut self,
        what: &str,
        milestone: &str,
        stop_before: TokenSet,
        stop_after: TokenSet,
    ) -> CompletedMarker {
        let d = Diagnostic::error(format!(
            "{what} is not supported yet (planned for {milestone})"
        ))
        .with_code(UN0001)
        .with_label(Label::primary(self.current_span(), ""));
        self.emit_error(d);
        let m = self.start();
        let mut first = true;
        while !self.at_eof() && (first || !self.at_set(stop_before)) {
            first = false;
            let k = self.current();
            self.bump_raw();
            if stop_after.contains(k) {
                break;
            }
        }
        m.complete(self, SyntaxKind::Unsupported)
    }

    /// 次の構文 1 つを括弧の対応をとりながら読み飛ばす (現在のノードの子にする。回復中の状態は変えない)。
    ///
    /// 開き (`(` `[` `{` `begin` `fork` `case` `casez` `casex` `generate` `specify`) で 1 段深く、
    /// 閉じ ([`is_closer`] のうち `;` 以外) で 1 段浅くなる。止まる位置:
    /// - 開きで始まったら、それに対応する閉じを消費した直後。
    /// - 深さ 0 の `;` を消費した直後。
    /// - 深さ 0 の閉じの手前 (外側の構文のもの)。
    /// - 開きで始まらなかった場合、ブロックの閉じ (`end` 等) で深さ 0 に戻った直後
    ///   (次が `else` でなければ。`if (a) begin ... end` の形)。
    /// - ファイルの終わり。
    pub fn skip_balanced(&mut self) {
        let starts_with_open = is_opener(self.current());
        let mut depth: u32 = 0;
        while !self.at_eof() {
            let k = self.current();
            if is_opener(k) {
                depth += 1;
                self.bump_raw();
            } else if is_closer(k) && k != TokenKind::Punct(Punct::Semi) {
                if depth == 0 {
                    break;
                }
                depth -= 1;
                self.bump_raw();
                if depth == 0
                    && (starts_with_open || (k.keyword().is_some() && !self.at_kw(Keyword::Else)))
                {
                    break;
                }
            } else {
                self.bump_raw();
                if depth == 0 && k == TokenKind::Punct(Punct::Semi) {
                    break;
                }
            }
        }
    }

    // -------------------------------------------------------------------- 終わり

    /// 読み残したトークンを `Error` ノードにまとめ、`Eof` と (あれば) その後のトークンを付ける。
    fn attach_rest(&mut self) {
        let stopped = self.stop.get();
        if stopped.is_none() && self.pos < self.eof {
            self.error("unexpected tokens at the end of the file");
        }
        if let Some(reason) = stopped
            && !self.stop_reported
        {
            self.stop_reported = true;
            let msg = match reason {
                Stop::Fuel => "parser ran out of fuel; parsing stopped",
                Stop::Stall => "parser made no progress; parsing stopped",
                Stop::ErrorLimit => unreachable!("reported when stopping"),
            };
            self.diags.emit(
                Diagnostic::error(msg)
                    .with_code(SY0006)
                    .with_label(Label::primary(self.current_span(), "")),
            );
        }
        // 打ち切りを解いて残りを付ける。
        self.stop.set(None);
        if self.pos < self.eof {
            let m = self.start();
            while self.pos < self.eof {
                self.bump_raw();
            }
            m.complete(self, SyntaxKind::Error);
        }
        if self.pos < self.tokens.len() {
            // Eof
            self.events.push(Event::Token);
            self.pos += 1;
        }
        if self.pos < self.tokens.len() {
            // Eof の後のトークン (TokenStream の約束違反の保険)。
            let m = self.start();
            while self.pos < self.tokens.len() {
                self.events.push(Event::Token);
                self.pos += 1;
            }
            m.complete(self, SyntaxKind::Error);
        }
    }

    /// イベント列から木を作る。
    fn finish(mut self) -> SyntaxTree {
        let mut b = SyntaxTreeBuilder::new(self.file, self.stream);
        let mut kinds: Vec<SyntaxKind> = Vec::new();
        for i in 0..self.events.len() {
            match std::mem::replace(&mut self.events[i], Event::Done) {
                Event::Start {
                    kind,
                    forward_parent,
                } => {
                    kinds.clear();
                    kinds.extend(kind);
                    let mut idx = i;
                    let mut fp = forward_parent;
                    while let Some(off) = fp {
                        idx += off.get() as usize;
                        match std::mem::replace(&mut self.events[idx], Event::Done) {
                            Event::Start {
                                kind,
                                forward_parent,
                            } => {
                                kinds.extend(kind);
                                fp = forward_parent;
                            }
                            _ => unreachable!("forward_parent must point at a Start event"),
                        }
                    }
                    for &k in kinds.iter().rev() {
                        b.start_node(k);
                    }
                }
                Event::Token => b.token(),
                Event::Finish => b.finish_node(),
                Event::Done => {}
            }
        }
        b.finish()
    }
}

// ------------------------------------------------------------------------------------------------
// トークンの分類
// ------------------------------------------------------------------------------------------------

/// 閉じ記号 (期待して無ければ挿入したことにする。plan.md §3.5 回復 1)。
pub fn is_closer(k: TokenKind) -> bool {
    use Keyword as K;
    match k {
        TokenKind::Punct(p) => matches!(
            p,
            Punct::Semi | Punct::RParen | Punct::RBracket | Punct::RBrace
        ),
        TokenKind::Kw(kw) => matches!(
            kw,
            K::End
                | K::Join
                | K::Endcase
                | K::Endmodule
                | K::Endfunction
                | K::Endtask
                | K::Endgenerate
                | K::Endspecify
                | K::Endprimitive
                | K::Endconfig
                | K::Endtable
        ),
        _ => false,
    }
}

/// `n` 番目のトークンから始まる `[...]` の組 (0 個以上) を先読みで飛ばした後の位置。
pub fn skip_brackets_ahead(p: &Parser<'_>, mut n: usize) -> usize {
    while p.nth_at(n, TokenKind::Punct(Punct::LBracket)) {
        let mut depth = 0u32;
        loop {
            match p.nth(n) {
                TokenKind::Eof | TokenKind::Punct(Punct::Semi) => return n,
                TokenKind::Punct(Punct::LBracket) => depth += 1,
                TokenKind::Punct(Punct::RBracket) => {
                    depth -= 1;
                    if depth == 0 {
                        n += 1;
                        break;
                    }
                }
                _ => {}
            }
            n += 1;
        }
    }
    n
}

/// SystemVerilog の代入演算子 `+=` `-=` 等 (§11.4.1) なら `true`。stmt.rs と module.rs が使う。
pub fn is_assign_op(k: TokenKind) -> bool {
    matches!(
        k,
        TokenKind::Punct(
            Punct::PlusEq
                | Punct::MinusEq
                | Punct::StarEq
                | Punct::SlashEq
                | Punct::PercentEq
                | Punct::AmpEq
                | Punct::PipeEq
                | Punct::CaretEq
                | Punct::ShlEq
                | Punct::ShrEq
                | Punct::AShlEq
                | Punct::AShrEq
        )
    )
}

/// 開き記号 ([`Parser::skip_balanced`] の深さの数え方)。
pub fn is_opener(k: TokenKind) -> bool {
    use Keyword as K;
    match k {
        TokenKind::Punct(p) => matches!(p, Punct::LParen | Punct::LBracket | Punct::LBrace),
        TokenKind::Kw(kw) => matches!(
            kw,
            K::Begin | K::Fork | K::Case | K::Casez | K::Casex | K::Generate | K::Specify
        ),
        _ => false,
    }
}

/// 診断のメッセージ用のトークンの種類の表記。
pub fn describe_kind(k: TokenKind) -> String {
    match k {
        TokenKind::Kw(kw) => format!("`{}`", kw.as_str()),
        TokenKind::Punct(p) => format!("`{}`", p.as_str()),
        TokenKind::Ident | TokenKind::EscapedIdent => "an identifier".to_string(),
        TokenKind::SystemIdent => "a system task or function name".to_string(),
        TokenKind::IntSize
        | TokenKind::IntBase
        | TokenKind::IntDigits
        | TokenKind::UnbasedUnsized
        | TokenKind::UnsizedDecimal
        | TokenKind::RealLit => "a number".to_string(),
        TokenKind::TimeLit => "a time literal".to_string(),
        TokenKind::StringLit => "a string".to_string(),
        TokenKind::Directive => "a compiler directive".to_string(),
        TokenKind::MacroUsage => "a macro usage".to_string(),
        TokenKind::Unknown => "an invalid character".to_string(),
        TokenKind::Eof => "end of file".to_string(),
    }
}

/// fix-it に使う綴り (キーワード・記号のみ。それ以外は空)。
fn kind_spelling(k: TokenKind) -> &'static str {
    match k {
        TokenKind::Kw(kw) => kw.as_str(),
        TokenKind::Punct(p) => p.as_str(),
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keywords::KeywordVersion;
    use crate::lexer::lex_file;
    use svsim_common::source::{FileOrigin, SourceMap};

    #[test]
    fn token_set_fits_and_works() {
        assert!(Keyword::all().len() <= 256);
        assert!(Punct::ALL.len() <= 128);
        let s = TokenSet::new(&[
            TokenKind::Ident,
            TokenKind::Eof,
            TokenKind::Kw(Keyword::Wire),
            TokenKind::Punct(Punct::Semi),
        ]);
        assert!(s.contains(TokenKind::Ident));
        assert!(s.contains(TokenKind::Eof));
        assert!(s.contains(TokenKind::Kw(Keyword::Wire)));
        assert!(!s.contains(TokenKind::Kw(Keyword::Reg)));
        assert!(s.contains(TokenKind::Punct(Punct::Semi)));
        assert!(!s.contains(TokenKind::Punct(Punct::Comma)));
        assert!(!s.contains(TokenKind::StringLit));
        // 全キーワード・全記号を区別できる。
        for k in Keyword::all() {
            let one = TokenSet::keywords(&[k]);
            assert_eq!(
                Keyword::all()
                    .filter(|&x| one.contains(TokenKind::Kw(x)))
                    .count(),
                1
            );
        }
        for &p in Punct::ALL {
            let one = TokenSet::puncts(&[p]);
            assert_eq!(
                Punct::ALL
                    .iter()
                    .filter(|&&x| one.contains(TokenKind::Punct(x)))
                    .count(),
                1
            );
        }
        let u = sync::SEMI.union(sync::BLOCK_END);
        assert!(u.contains(TokenKind::Kw(Keyword::End)));
        assert!(u.contains(TokenKind::Punct(Punct::Semi)));
    }

    #[test]
    fn codes_well_formed_and_distinct_from_lexer_codes() {
        // parser のコードはすべて codes::ALL に登録されていること (一意性は codes 側のテストで検査)。
        for c in CODES {
            assert_eq!(c.0.len(), 6);
            assert!(
                crate::codes::ALL.contains(c),
                "{} is not in codes::ALL",
                c.0
            );
        }
    }

    fn lex(src: &str) -> (SourceMap, FileId, TokenStream) {
        let mut sm = SourceMap::new();
        let f = sm.add_file(
            FileOrigin::Virtual { name: "t.v".into() },
            src.as_bytes().to_vec(),
        );
        let mut d = DiagSink::new();
        let ts = lex_file(src.as_bytes(), f, Some(KeywordVersion::V1364_2005), &mut d);
        (sm, f, ts)
    }

    /// precede と abandon のイベントが正しく木になる。
    #[test]
    fn precede_and_abandon() {
        let (sm, f, ts) = lex("a + b + c");
        let mut d = DiagSink::new();
        let t = parse_with(
            PreprocessedTokens {
                file: f,
                tokens: &ts,
            },
            &ParseOptions::default(),
            &mut d,
            |p| {
                let junk = p.start();
                junk.abandon(p);
                let m = p.start();
                p.bump();
                let mut lhs = p.complete_expr(m, SyntaxKind::NameExpr, 0);
                while p.at_punct(Punct::Plus) {
                    let m = lhs.precede(p);
                    p.bump();
                    let r = p.start();
                    // 途中で捨てるマーカ (トークンは親に付く)
                    let skip = p.start();
                    p.bump();
                    skip.abandon(p);
                    let rhs = p.complete_expr(r, SyntaxKind::NameExpr, 0);
                    lhs = p.complete_expr(m, SyntaxKind::BinaryExpr, lhs.depth.max(rhs.depth));
                }
                assert_eq!(lhs.depth, 3);
            },
        );
        assert!(d.is_empty());
        assert_eq!(
            t.to_sexpr(t.root_id()),
            "(SourceText (BinaryExpr (BinaryExpr (NameExpr Ident) '+' (NameExpr Ident)) '+' (NameExpr Ident)) Eof)"
        );
        assert_eq!(t.text_of(t.root_id(), &sm), b"a + b + c");
    }
}
