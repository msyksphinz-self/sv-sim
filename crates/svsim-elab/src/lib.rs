//! sv-sim のエラボレーション: インスタンス木、パラメータの確定、ポート、階層名、ドライバ表
//! (IEEE 1800-2023 §23、M1b。設計は `docs/milestones/M1/plan.md` §4.5)。
//!
//! # 流れ
//! 0. **モジュールの解決** ([`resolve_modules`]): 設計の中のインスタンスのモジュール名を HIR で引き、
//!    無ければ `-y`/`-v` のフック ([`ModuleResolver`]) で探して HIR に足す。フックで足したモジュールの
//!    インスタンスの形 (UDP の形) もここで検査する (`SM0011`、STATUS「T12 への申し送り」)。
//!    HIR の表を書き換えるのはこの段階だけ (段階 1 の型検査の文脈が HIR を借りるため、段階 1 の前に
//!    済ませる。plan.md §4.5 は「段階 1 の中で解決」と書くが、意味は同じ: 段階 1 で辿りうる名前を全部
//!    先に解決する)。
//! 1. **段階 1 (木とパラメータ)**: トップから前順 (DFS) にインスタンス木を作る。パラメータの上書きの式を
//!    親の型検査の文脈 ([`TyCx`](svsim_sema::typeck::TyCx)) で型付けして定数評価し、子のパラメータ・宣言の
//!    型・ポートの型を求めて特殊化 ([`Specialization`]) を決める。パラメータ値の列が同じインスタンスは
//!    同じ特殊化を使う (§23.10.2、§6.20.2、plan.md §5.1)。再帰的なインスタンス化と燃料はここで検出する。
//! 2. **段階 2 (本体)** (R-23): 全特殊化の本体を型検査する。下向きの階層名はインスタンス木から解決して
//!    ([`HierTarget`])、その型を [`HierTypes`](svsim_sema::typeck::HierTypes) で型検査に渡す。親の側の
//!    ポートの接続の式とパラメータの上書きの式も親の文脈で型付けする。
//! 3. **ドライバ表** ([`DriverTable`]、plan.md §5.6) と、ネットの多重ドライバの検出 (`UN0302`)。
//! 4. **timescale** (§3.14、§22.7): モジュールごとの単位・精度と、設計全体の精度 (最小)。
//!
//! # 規格で決まらず暫定で決めたこと (報告事項)
//! - `--top` が無いときのトップは、HIR のどのモジュールからもインスタンス化されないモジュール (名前の
//!   バイト順)。`-y`/`-v` で読んだモジュールはトップにしない。インスタンス化として数えるのは、
//!   ライブラリでないモジュールと、そこから辿れるライブラリのモジュールの中のものだけ。自分自身の
//!   インスタンスは数えない。トップが 1 つも無ければ (相互再帰だけの設計)、インスタンス化の閉路を
//!   探して `EL0002`。
//! - 階層名の 1 つ目の名前の探し方: (1) 参照の位置のスコープから外へ (名前付きブロック・関数・タスク・
//!   インスタンス)、(2) 自分のモジュールの名前なら自分のインスタンス、(3) それ以外で、祖先の
//!   インスタンスのモジュールの名前か、トップのモジュールの名前なら上向き・別のトップの参照として
//!   `UN0301` (M2)、(4) どれでもなければ `EL0008`。
//! - 多重ドライバの判定 (plan.md §5.6): ポートで「名前全体」同士をつないだ宣言を 1 つの組にまとめ
//!   (ポートコラプスの候補)、組の中のドライバ (連続代入、ネット宣言の代入、式でつないだポート、
//!   手続きで書かれる変数は 1 つと数える) のビットの範囲が重なれば `UN0302`。範囲は LSB をそろえた
//!   位置で比べ、定数の部分選択・ビット選択と定数の添字の配列要素だけを区別する (それ以外は全体)。
//!   定数式の添字 (`m[I-1]`) は型検査が定数に畳み込むので要素として区別される。
//!   幅の違う名前全体同士のポート接続も 1 つの組にまとめ、ポートの接続は接続先の全体を駆動する
//!   連続代入とみなす (§23.3.3)。したがって、子の出力 `[3:0]` を親の `[7:0] b` に名前全体で
//!   つなぎ、親で `assign b[7:4] = ...` とすると `UN0302` になる [要VCS確認 V-55]。
//! - パラメータの上書きの式は、子のパラメータに型・範囲があればその型への代入として親の文脈で
//!   評価する (§6.20.2、§10.8)。[要VCS確認 V-56]
//! - `$fsdbDumpvars` 等の no-op のシステムタスクの引数は解決しない (no-op なので使わない。型検査も
//!   値として型付けしない)。
//! - 段階 1 の型検査の診断は捨て、段階 2 で同じ式を型付けして出す。同じ診断 (同じ位置・同じ文言) は
//!   1 回だけ出す (同じモジュールの特殊化が 2 つあっても 1 回)。
//!
//! # 深さと規模
//! インスタンス木の深さに比例して Rust のスタックを使う処理は無い (木は作業用の列で前順に作る)。
//! [`Instance::hier_name`] はインスタンスごとに完全な文字列を持つので、全体で O(インスタンス数 ×
//! 深さ) の文字を使う (深い木では O(深さ²)。M10 の大規模設計で見直す)。

#![forbid(unsafe_code)]

pub mod codes;
mod diags;
mod drivers;
mod elab;
mod hier;
mod modres;
mod walk;

use std::collections::HashMap;
use std::sync::Arc;

use svsim_common::IndexVec;
use svsim_common::intern::Symbol;
use svsim_common::source::Span;
use svsim_mir::{TimeExp, Timescale};
use svsim_sema::consteval::ConstValue;
use svsim_sema::hir::{DeclId, ExprId, Hir, ModuleId, PortDir, ScopeId, StmtId, SubrId};
use svsim_sema::typeck::{ConstId, SubrSig, TExpr, TExprId, TyOptions};
use svsim_sema::types::DeclType;

pub use elab::{elaborate, elaborate_with};
pub use modres::{ModuleResolver, NoResolver, resolve_modules};
pub use svsim_mir::InstId;

svsim_common::define_index! {
    /// 特殊化 (モジュール × パラメータ値) の ID ([`ElabDesign::specs`] の添字。初めて現れた順)。
    pub struct SpecId;
}

/// エラボの設定 (plan.md §4.5)。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElabOptions {
    /// `--top` で指定したトップのモジュール (指定の順)。空ならインスタンス化されないモジュール全部 (§23.3.1)。
    pub tops: Vec<String>,
    /// `--timescale` (`` `timescale`` の無いモジュールに使う。§3.14.2.3)。`None` なら 1s/1s
    /// (暫定 [要VCS確認 V-19])。
    pub default_timescale: Option<Timescale>,
    /// インスタンスの数の上限 (燃料)。超えたら `EL0003`。
    pub fuel: u64,
    /// 型検査と定数評価の設定。
    pub ty: TyOptions,
}

impl Default for ElabOptions {
    fn default() -> Self {
        ElabOptions {
            tops: Vec::new(),
            default_timescale: None,
            fuel: 10_000_000,
            ty: TyOptions::default(),
        }
    }
}

/// `` `timescale`` も `--timescale` も無いモジュールの単位・精度 (暫定 1s/1s、[要VCS確認 V-19])。
pub const DEFAULT_TIMESCALE: Timescale = Timescale {
    unit: TimeExp::S,
    precision: TimeExp::S,
};

/// エラボの結果 (plan.md §4.5)。
#[derive(Clone, Debug)]
pub struct ElabDesign {
    /// HIR (`-y`/`-v` で足したモジュールを含む)。
    pub hir: Arc<Hir>,
    /// 特殊化 (初めて現れた順。インスタンスの前順で決まるので決定的)。
    pub specs: IndexVec<SpecId, Specialization>,
    /// インスタンス (前順 (DFS) の番号。トップの順 × 各トップの木の前順。子はモジュールの中の出現順)。
    pub insts: IndexVec<InstId, Instance>,
    /// トップのインスタンス (トップの順)。
    pub tops: Vec<InstId>,
    /// 設計全体の時間の精度 (全特殊化の精度の最小。§3.14.2.3)。
    pub time_precision: TimeExp,
    /// ドライバ表 (plan.md §5.6)。
    pub drivers: DriverTable,
}

impl ElabDesign {
    /// インスタンス `inst` の特殊化。
    pub fn spec_of(&self, inst: InstId) -> &Specialization {
        &self.specs[self.insts[inst].spec]
    }

    /// インスタンス `inst` の子のうち、モジュールの `instances[def]` から作ったもの。
    pub fn child(&self, inst: InstId, def: u32) -> InstId {
        self.insts[inst].children[def as usize]
    }

    /// インスタンス `inst` の子 `def` (`instances[def]`) のポートの接続 (子のポートの順)。
    /// 式は `inst` の特殊化の型付きの木 ([`TypedModule::root`]) で引く。
    pub fn port_conns(&self, inst: InstId, def: u32) -> &[PortConn] {
        &self.spec_of(inst).children[def as usize].port_conns
    }

    /// インスタンス `inst` から見た階層参照 `key` の解決先 (無ければ `None`)。
    pub fn hier_target(&self, inst: InstId, key: SiteKey) -> Option<HierTarget> {
        let sp = self.spec_of(inst);
        let k = *sp.site_index.get(&key)?;
        Some(self.insts[inst].hier_refs[k as usize])
    }
}

/// 特殊化 1 個 (モジュール × パラメータ値。plan.md §4.5、§5.1)。
#[derive(Clone, Debug)]
pub struct Specialization {
    /// モジュール。
    pub module: ModuleId,
    /// 上書きしたパラメータとその値 (上書きの式の値そのもの。型への変換前)。
    pub overrides: Vec<(DeclId, ConstValue)>,
    /// モジュールのパラメータ (`ModuleDef::params` の順) の確定した値 (型への変換後)。
    pub params: Vec<(DeclId, ConstValue)>,
    /// 型検査の結果。
    pub typed: TypedModule,
    /// ポート (`ModuleDef::ports` の順)。
    pub ports: Vec<PortInfo>,
    /// モジュールのインスタンス (`ModuleDef::instances` の順) ごとの、子の特殊化とポートの接続。
    pub children: Vec<ChildSpec>,
    /// 階層参照の位置 (キー ([`SiteKey`]) の順。[`Instance::hier_refs`] はこれと同じ順に解決先を持つ)。
    ///
    /// **この順が mirgen の階層参照の局所番号の基準** (plan.md §5.1 規則 (3)): `SiteKind::Value` と
    /// `SiteKind::Memory` の位置だけに、この順で局所番号 (`LocalSigId`) を 1 つずつ振る。同じ解決先を
    /// 複数の位置が参照しても位置ごとに 1 つ (重複を許す)。
    pub hier_sites: Vec<HierSite>,
    /// [`Self::hier_sites`] の引き当て (キー → 添字)。
    pub site_index: HashMap<SiteKey, u32>,
    /// 単位と精度 (`` `timescale``、無ければ `--timescale`、それも無ければ [`DEFAULT_TIMESCALE`])。
    pub timescale: Timescale,
    /// モジュールに `` `timescale`` が書いてあった。
    pub has_timescale: bool,
    /// この特殊化のインスタンス (前順)。
    pub insts: Vec<InstId>,
}

/// 子のインスタンス 1 個の特殊化と接続 (親の特殊化ごとに共通。§23.3.2)。
#[derive(Clone, Debug)]
pub struct ChildSpec {
    /// 子の特殊化。
    pub spec: SpecId,
    /// ポートの接続 (子のポートの順に 1 個ずつ。接続の無いポートも `expr: None` で並ぶ)。
    pub port_conns: Vec<PortConn>,
}

/// ポート 1 個 (§23.2.2)。
#[derive(Clone, Debug, PartialEq)]
pub struct PortInfo {
    /// 外から見た名前 (名前の無いポートは `None`)。
    pub name: Option<Symbol>,
    /// 方向。
    pub dir: PortDir,
    /// 型 (単純なポートは宣言の型、式のポートは式の型)。
    pub ty: svsim_mir::VType,
    /// 単純なポートなら、その宣言。
    pub decl: Option<DeclId>,
    /// ポートの中の式 (`ModuleDef::ports[i].expr`)。空のポートは `None`。
    pub expr: Option<ExprId>,
}

/// ポートの接続 1 個 (§23.3.2、§23.3.3)。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortConn {
    /// 子のポートの番号 (`ModuleDef::ports` の添字)。
    pub port: u32,
    /// ポートの方向。
    pub dir: PortDir,
    /// 親の側の式 (親のモジュールの式。型付きの木は親の特殊化の [`TypedModule::root`])。
    /// 接続が無い (`.a()`、位置指定の空、名前付きで書かれていない) なら `None`。
    pub expr: Option<ExprId>,
    /// 接続の位置 (接続が無ければインスタンスの位置)。
    pub span: Span,
}

/// 型検査の結果 (特殊化 1 個分。`TyCx` から取り出したもの。plan.md §4.3)。
#[derive(Clone, Debug, Default)]
pub struct TypedModule {
    /// 型付きの式。
    pub texprs: IndexVec<TExprId, TExpr>,
    /// 定数。
    pub consts: IndexVec<ConstId, ConstValue>,
    /// HIR の式 (`ExprId` の添字) → 型付きの木 (文の位置にある式だけ)。
    pub roots: Vec<Option<TExprId>>,
    /// 宣言の型。
    pub decl_types: IndexVec<DeclId, DeclType>,
    /// パラメータの値 (`DeclId` の添字。パラメータ以外は `None`)。
    pub param_values: Vec<Option<ConstValue>>,
    /// 関数・タスクの型。
    pub subr_sigs: IndexVec<SubrId, SubrSig>,
}

impl TypedModule {
    /// HIR の式 `e` の型付きの木。
    pub fn root(&self, e: ExprId) -> Option<TExprId> {
        self.roots
            .get(svsim_common::Idx::index(e))
            .copied()
            .flatten()
    }
    /// 型付きの式。
    pub fn texpr(&self, id: TExprId) -> &TExpr {
        &self.texprs[id]
    }
    /// 宣言の型。
    pub fn decl_type(&self, d: DeclId) -> &DeclType {
        &self.decl_types[d]
    }
    /// パラメータの値。
    pub fn param_value(&self, d: DeclId) -> Option<&ConstValue> {
        self.param_values
            .get(svsim_common::Idx::index(d))
            .and_then(Option::as_ref)
    }
}

/// インスタンス 1 個 (plan.md §4.5)。
#[derive(Clone, Debug)]
pub struct Instance {
    /// インスタンスの名前 (トップはモジュールの名前)。
    pub name: Symbol,
    /// 特殊化。
    pub spec: SpecId,
    /// 親 (トップは `None`)。
    pub parent: Option<InstId>,
    /// 親のモジュールの `instances` の添字 (トップは `None`)。
    pub def: Option<u32>,
    /// 子 (モジュールの `instances` の順。`children[k]` が `instances[k]` から作った子)。
    pub children: Vec<InstId>,
    /// 特殊化の階層参照 ([`Specialization::hier_sites`]) ごとの、このインスタンスから見た解決先。
    pub hier_refs: Vec<HierTarget>,
    /// 階層名 (`tb.dut`)。インスタンスごとに完全な文字列を持つ (深い木では全体で O(深さ²) の
    /// 文字。M10 で見直す)。
    pub hier_name: String,
    /// 位置 (インスタンスの名前。トップはモジュールの名前)。
    pub span: Span,
    /// 深さ (トップは 0)。
    pub depth: u32,
}

/// 階層参照の位置のキー。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum SiteKey {
    /// 式 (`ExprKind::HierName` の式、または `Callee::Hier` の関数呼び出しの式。
    /// 型付きの木の `TExprKind::Hier(e)`・`TCallee::Hier(e)` の `e`)。
    Expr(ExprId),
    /// `Callee::Hier` のタスク呼び出しの文。
    TaskCall(StmtId),
}

/// 階層参照の使われ方。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SiteKind {
    /// 値・書き込み先 (`tb.dut.cnt`、`-> u.ev`)。解決先は信号。
    Value,
    /// システムタスクのメモリの引数 (`$readmemh("f", u.mem)`)。解決先は信号 (配列)。
    Memory,
    /// 関数呼び出し (`u.f(x)`)。解決先は関数。
    Call,
    /// タスク呼び出し (`u.t(x);`)。解決先はタスク。
    TaskCall,
    /// システムタスクのスコープ・信号の引数 (`$dumpvars(1, top.u1)`。表の `ArgKind::ScopeOrSignal`)。
    /// 解決先はスコープか信号 (`scope_only` ならスコープだけ: `$printtimescale`、§20.4.1)。
    ScopeArg {
        /// スコープだけを許す。
        scope_only: bool,
    },
}

/// 階層参照の位置 1 個。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HierSite {
    /// キー。
    pub key: SiteKey,
    /// 使われ方。
    pub kind: SiteKind,
    /// 参照の位置のスコープ (1 つ目の名前を探し始めるスコープ)。
    pub scope: ScopeId,
    /// 位置。
    pub span: Span,
}

/// 階層参照の解決先 (plan.md §4.5。M1 は下向きだけ)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum HierTarget {
    /// インスタンス `inst` の宣言 `decl` (変数・ネット・名前付きイベント)。値の参照にも、システムタスクの
    /// 信号の引数にも使う (どちらにするかは mirgen が使う場所で決める)。
    Signal {
        /// インスタンス。
        inst: InstId,
        /// 宣言。
        decl: DeclId,
    },
    /// インスタンス `inst` の関数・タスク。
    Subr {
        /// インスタンス。
        inst: InstId,
        /// 関数・タスク。
        subr: SubrId,
    },
    /// インスタンス `inst` (`scope: None`) か、その中のスコープ (名前付きブロック、関数・タスク)。
    Scope {
        /// インスタンス。
        inst: InstId,
        /// スコープ (`None` はモジュール自身)。
        scope: Option<ScopeId>,
    },
    /// 解決できなかった (診断済み)。エラボが成功した設計には現れない。
    Error,
}

/// ドライバの種類 (plan.md §5.6)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DriverKind {
    /// 連続代入 (`writer` のモジュールの `cont_assigns[i]`。§10.3)。
    ContAssign(u32),
    /// ネット宣言の代入 `wire w = e;` (§10.3.1)。
    NetDeclAssign,
    /// 入力ポートの接続 (親 → 子)。駆動されるのは子のポートの宣言。`writer` は親。
    PortIn {
        /// 子のインスタンス。
        child: InstId,
        /// 子のポートの番号。
        port: u32,
    },
    /// 出力ポートの接続 (子 → 親)。駆動されるのは親の側の式の宣言。`writer` は親。
    PortOut {
        /// 子のインスタンス。
        child: InstId,
        /// 子のポートの番号。
        port: u32,
    },
    /// 手続き (`writer` のモジュールの `procs[i]`) からの書き込み (変数)。
    Proc(u32),
    /// 関数・タスク (`writer` のモジュールの関数・タスク) の中からの書き込み (変数)。
    /// どのプロセスの書き込みかは呼び出し方で決まるので、ここでは結び付けない。プロセスへの
    /// 結び付けは mirgen/M2 が呼び出しのグラフから求める前提 (plan.md §5.6)。
    Subr(SubrId),
}

/// ドライバ 1 個。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Driver {
    /// 駆動される宣言のインスタンス。
    pub inst: InstId,
    /// 駆動される宣言。
    pub decl: DeclId,
    /// 駆動するビットの範囲 (LSB を 0 とする位置、幅)。`None` は全体。
    pub bits: Option<(u32, u32)>,
    /// 駆動する配列の要素 (宣言の添字の値)。`None` は全体 (配列でない、または添字が定数でない)。
    pub elem: Option<i64>,
    /// 種類。
    pub kind: DriverKind,
    /// 駆動する構文のあるインスタンス。
    pub writer: InstId,
    /// ポートの接続で、両側が宣言の全体 (選択・式でない) (ポートコラプスの候補。§5.6)。
    pub whole_port: bool,
    /// 位置。
    pub span: Span,
}

/// ドライバ表 (plan.md §5.6)。(インスタンス, 宣言) の順に並べてある。
#[derive(Clone, Debug, Default)]
pub struct DriverTable {
    /// ドライバ。
    pub drivers: Vec<Driver>,
}

impl DriverTable {
    /// インスタンス `inst` の宣言 `decl` のドライバ。
    pub fn of(&self, inst: InstId, decl: DeclId) -> &[Driver] {
        let lo = self
            .drivers
            .partition_point(|d| (d.inst, d.decl) < (inst, decl));
        let hi = self
            .drivers
            .partition_point(|d| (d.inst, d.decl) <= (inst, decl));
        &self.drivers[lo..hi]
    }
}
