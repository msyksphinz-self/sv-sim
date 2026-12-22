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
//! 3. **ドライバ表 v2** ([`DriverTable`]、M2 plan.md §4.1〜§4.8): ドライバ (強度・遅延、ゲート・pull・
//!    スイッチの端子を含む)、ポートのつなぎ方の候補 ([`PortLink`])、手続き的連続代入の対象
//!    ([`OverrideTarget`])、つないだネットのビット範囲ごとの組 ([`NetClass`])。`uwire` と変数の多重
//!    ドライバはここでエラー (`EL0014`〜`EL0016`)。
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
//! - 多重ドライバの判定 (M2 plan.md §4.5、§4.8): 両側がネットのポート接続 (方向は問わない。U-5 の案 a) で
//!   つながるビットを 1 つの組 ([`NetClass`]) にまとめ、組ごとにドライバを数える。ネットは診断しない
//!   (解決する)。範囲は LSB を 0 とする位置で比べ、最長の静的接頭辞 (§11.5.3) までを区別する
//!   (`m[2][i]` は要素 `m[2]` の全体、`m[i]` は `m` の全体)。変数は §6.5 に従い、同じビットの
//!   連続のドライバが 2 つ以上、または連続のドライバと手続きの書き込み (手続き的な `assign` を含む。`force` は含まない) の両方なら誤り。
//! - 幅の違うネット同士の接続は、入力・出力ポートなら連続代入 (M1 と同じ拡張・切り捨て。接続先の全体を
//!   駆動する) [要VCS確認 V-89]、`inout` なら下位の揃うビットだけをつなぐ (余りのビットは未接続)
//!   [要VCS確認 V-88]。
//! - ネット型の違う接続の型は [`dominating_net_kind`] の表 (§23.3.3.7 推定)。3 つ以上つながるときは
//!   インスタンスの前順 (外側が先) に畳み込む。
//! - ゲートの出力・スイッチ・`pullup`/`pulldown` の端子が 2 ビット以上なら、最下位の 1 ビットだけを
//!   駆動する [要VCS確認 V-120]。
//! - `` `unconnected_drive`` は、その指令の下で定義したモジュールのインスタンスの、未接続の入力ポート
//!   だけに効く (トップのポートは対象外) [要VCS確認 V-109]。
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
mod lvsel;
mod modres;
mod nets;
mod walk;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use svsim_common::IndexVec;
use svsim_common::intern::Symbol;
use svsim_common::source::Span;
use svsim_logic::strength::DriveStrength;
use svsim_mir::{TimeExp, Timescale};
use svsim_sema::consteval::ConstValue;
use svsim_sema::hir::{
    DeclId, DeclKind, ExprId, Hir, HirDelay, ModuleDef, ModuleId, NetKind, PortDir, ProcContKind,
    ScopeId, StmtId, SubrId,
};
use svsim_sema::typeck::{ConstId, SubrSig, TExpr, TExprId, TyOptions};
use svsim_sema::types::DeclType;

pub use elab::{elaborate, elaborate_with};
pub use modres::{ModuleResolver, NoResolver, resolve_modules};
pub use nets::dominating_net_kind;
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
    /// ゲートの出力端子 (`writer` のモジュールの `gates[gate].terminals[term]`。§28.3)。
    Gate {
        /// ゲートの番号。
        gate: u32,
        /// 端子の番号。
        term: u32,
    },
    /// `pullup` (`value: true`) / `pulldown` (`value: false`) の定数のドライバ (§28.10)。
    Pull {
        /// ゲートの番号。
        gate: u32,
        /// 駆動する値。
        value: bool,
    },
    /// 双方向スイッチ (`tran` 系) の端子 (§28.8)。ネットの値を伝えるだけで、ドライバの枠は要らない
    /// (スイッチ網の節点になる。M2 plan.md §4.9)。
    Switch {
        /// ゲートの番号。
        gate: u32,
        /// 端子の番号 (0 か 1)。
        term: u32,
    },
    /// `` `unconnected_drive`` による未接続の入力ポートの定数のドライバ (§22.9)。`writer` は親。
    Unconnected {
        /// 子のインスタンス。
        child: InstId,
        /// 子のポートの番号。
        port: u32,
        /// 駆動する値 (`pull1` なら真)。
        value: bool,
    },
}

/// ドライバ 1 個 (左辺値の葉ごと。`assign {a, b} = e;` は 2 個)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Driver {
    /// 駆動される宣言のインスタンス。
    pub inst: InstId,
    /// 駆動される宣言。
    pub decl: DeclId,
    /// 駆動するビットの範囲 (LSB を 0 とする位置、幅。宣言の幅で切ってある)。`None` は全体 (定数でない
    /// 選択を含む)。範囲外の選択などで 1 ビットも駆動しなければ幅 0。
    pub bits: Option<(u32, u32)>,
    /// 駆動する配列の要素の通し番号 ([`svsim_mir::ArrayLayout::linear_index`] と同じ行優先)。`None` は
    /// 全体 (配列でない、または定数でない添字がある)。
    pub elem: Option<u64>,
    /// 書き込みうる配列の要素の範囲 (最初の通し番号, 個数): 最長の静的接頭辞 (§11.5.3)、つまり最初の次元
    /// から続く定数の添字で絞ったもの。`elem` が `Some(e)` なら `(e, 1)`、2 次元の `m[1][i]` なら `m[1]` の
    /// 全要素。`None` は全体 (配列でない、または最初の添字が定数でない)。
    pub elem_range: Option<(u64, u64)>,
    /// 種類。
    pub kind: DriverKind,
    /// 駆動する構文のあるインスタンス。
    pub writer: InstId,
    /// ポートの接続で、両側が宣言の全体 (選択・式でない) (ポートコラプスの候補。§5.6)。
    pub whole_port: bool,
    /// 位置。
    pub span: Span,
    /// 左辺値の葉の番号 (書いた順、0 から。局所番号の規則 (5)、M2 plan.md §4.3)。
    pub leaf: u32,
    /// 左辺値の全体 (連結) の中で、この葉の駆動する先頭のビットの位置 (LSB = 0)。
    pub src_lo: u32,
    /// 駆動強度 (§28.11。既定は補ってある: `pullup` 等は pull、他は strong)。強度を持たない種類
    /// (手続き・MOS・スイッチ) では意味を持たない。
    pub strength: DriveStrength,
    /// 遅延 (連続代入・ネット宣言の代入 §10.3.3、ゲート §28.16)。式は `writer` のモジュールのもの。代入の無い
    /// 宣言の遅延 (ネットの遅延、§6.7) はドライバではなく [`SpecDelays::nets`]。ゲートの値もそちらにある。
    pub delay: Option<HirDelay>,
    /// ポートの接続 (`PortIn`/`PortOut`) なら [`DriverTable::links`] の添字。
    pub link: Option<u32>,
}

/// ネットのビット範囲の先頭 (インスタンスの宣言の、要素とビット)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct NetBits {
    /// インスタンス。
    pub inst: InstId,
    /// 宣言。
    pub decl: DeclId,
    /// 配列のネットの要素の通し番号。`None` は、配列でなければ全体、配列なら他の組に出てこない
    /// 残りの全要素 ([`NetClass`])。
    pub elem: Option<u64>,
    /// 先頭のビット (LSB = 0)。
    pub bit_lo: u32,
}

/// ポートの接続のつなぎ方の候補 (M2 plan.md §4.5)。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum PortLinkKind {
    /// ポートコラプス (格納の共有) の候補: 両側が宣言の全体で、形 (幅・2/4 値・配列) が同じ。
    Collapse {
        /// 親の宣言。
        parent_decl: DeclId,
        /// 子の宣言。
        child_decl: DeclId,
        /// 片側が変数 (入力ポートの親、または出力ポートの子)。まとめるのは、まとめた実体が解決単位に
        /// ならないときだけ (R-4)。組 ([`NetClass`]) ではまとめず、接続を 1 つのドライバとして数える。
        with_var: bool,
    },
    /// 静的な別名の候補: 両側ともネットの左辺値 (名前・定数の選択・連結)。`inout` と、U-5 の案 (a) の
    /// 幅の同じ入力・出力ポート。[`DriverTable::alias_segs`] の範囲に区間がある (幅の違う `inout` は、揃う
    /// 下位のビットだけ)。
    Alias {
        /// [`DriverTable::alias_segs`] の範囲。
        segs: Range<u32>,
    },
    /// 連続代入 (`PortConn`)。親の側が式・変数、片側が変数、または入力・出力で両側の幅が違う
    /// (M1 と同じ拡張・切り捨て [要VCS確認 V-89])。
    Conn,
}

/// ポートの接続 1 個 (インスタンスごと。未接続と空のポートは無い)。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct PortLink {
    /// 親。
    pub parent: InstId,
    /// 子。
    pub child: InstId,
    /// 子のポートの番号。
    pub port: u32,
    /// 方向。
    pub dir: PortDir,
    /// 親の側の式の幅とポートの幅 (違えば余りのビットがある。整数でなければ 0)。
    pub widths: (u32, u32),
    /// 親の側がネットの左辺値 (階層名を含む) (U-5 の材料)。
    pub parent_net_lvalue: bool,
    /// つなぎ方。
    pub kind: PortLinkKind,
    /// 位置。
    pub span: Span,
}

/// 静的な別名の 1 区間: 親の側の `[parent.bit_lo, +width)` と子の側の `[child.bit_lo, +width)` が同じ。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct AliasSeg {
    /// 親の側。
    pub parent: NetBits,
    /// 子の側。
    pub child: NetBits,
    /// 幅 (1 以上)。
    pub width: u32,
}

/// 手続き的連続代入の対象 1 個 (対象の式の葉ごと。§10.6)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct OverrideTarget {
    /// 対象のインスタンス。
    pub inst: InstId,
    /// 対象の宣言。
    pub decl: DeclId,
    /// ビットの範囲 ([`Driver::bits`] と同じ)。
    pub bits: Option<(u32, u32)>,
    /// 要素 ([`Driver::elem`] と同じ)。
    pub elem: Option<u64>,
    /// `assign`/`deassign` か `force`/`release` か。
    pub kind: ProcContKind,
    /// `deassign`/`release` なら真 (これだけなら解決単位は要らない)。
    pub end: bool,
    /// 文のあるインスタンス。
    pub writer: InstId,
    /// 文。
    pub stmt: StmtId,
    /// 対象の式の葉の番号。
    pub leaf: u32,
    /// 位置 (対象の式)。
    pub span: Span,
}

/// 組に寄与するドライバ (`svsim_mir::UnitTap` に対応)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct ClassDriver {
    /// [`DriverTable::drivers`] の添字。
    pub driver: u32,
    /// ドライバの対象の宣言の中の、組のビット 0 に当たるビット。
    pub bit_lo: u32,
}

/// つながったネットのビット範囲の組 (解決単位の候補。M2 plan.md §4.2)。
///
/// 両側がネットのポートの接続 ([`PortLinkKind::Collapse`] (`with_var` でない) と
/// [`PortLinkKind::Alias`]) をまとめた後の、メンバもドライバも同じ最大の連続したビット範囲。設計の全
/// ネットの全ビットが、ちょうど 1 つの組に入る (ドライバの無いビットも)。変数は入らない。
/// 配列のネットは、定数の添字で駆動・接続した要素ごとの組と、残りの全要素の組 (`elem: None`)。
///
/// # 宣言から組を引く
/// メンバに載るのはコラプスの代表 (最も外側の宣言) だけなので、子のポートの宣言は直接は出てこない。
/// 宣言 `(inst, decl)` の要素 `e` のビット `b` の組は、[`DriverTable::net_rep`] で代表 `(i, d)` を求め、
/// メンバのうち `(m.inst, m.decl) == (i, d)`、`m.elem == e` (無ければ `m.elem == None`)、
/// `m.bit_lo <= b < m.bit_lo + width` のものを持つ組である。コラプスした宣言どうしは幅も配列の形も同じ
/// なので、要素とビットの番号はそのまま使える。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct NetClass {
    /// 組の種別 (§23.3.3.7 推定。[`dominating_net_kind`])。
    pub kind: NetKind,
    /// ネットの遅延と電荷強度を取る宣言 (§23.3.3.7 記憶)。`kind` を決めた宣言。ただし、その宣言に遅延も
    /// 電荷強度も無く、内側に同じ型でどちらかを指定した宣言があれば、その (最も外側の) 宣言
    /// [要VCS確認 V-122]。このとき `kind` の綴りは外側のまま (`wire` と `tri` など)。
    pub kind_from: (InstId, DeclId),
    /// ビット数。
    pub width: u32,
    /// [`DriverTable::class_members`] の範囲。格納ごとに 1 個 (コラプスする宣言は、最も外側の 1 個で
    /// 代表する)。同じネットのビットが 2 つ以上入ることもある (`{a, a}` につないだ場合)。
    pub members: Range<u32>,
    /// [`DriverTable::class_drivers`] の範囲。2 個以上なら多重ドライバ (§4.2 の条件 1)。スイッチの端子を
    /// 含み、まとめた接続 (両側がネット) の `PortIn`/`PortOut` は含まない。
    pub drivers: Range<u32>,
}

/// 静的な遅延の値 (§28.16、§6.7)。min:typ:max は選択済み、単位はモジュールの時間単位 (刻みへの変換前)。
#[derive(Clone, Debug, PartialEq)]
pub struct StaticDelay {
    /// 書いた値 (1〜3 個。rise、fall、turnoff (`trireg` の宣言では減衰時間) の順)。
    pub values: Vec<ConstValue>,
}

/// ネットの宣言 `d` に書いた遅延のうち、ネットの遅延 (§6.7) か `trireg` の減衰時間 (§28.16.2) として効くもの。
///
/// 代入のある宣言 `wire #5 w = a;` の遅延はその代入の遅延 (§10.3.3) で、ほかのドライバには掛からないので `None`
/// ([`net_decl_assign_delay`])。同じ宣言文でも宣言子ごとに決まる (`wire #5 w = a, x;` の `x` はネットの遅延)。
/// ただし `trireg #(r, f, decay) t = a;` の 3 番目は減衰時間なので `Some` (効くのは 3 番目だけ)。
pub fn net_delay(m: &ModuleDef, d: DeclId) -> Option<HirDelay> {
    let v = m.net_attrs(d)?.delay?;
    let decay = m.decls[d].kind == DeclKind::Net(NetKind::Trireg) && v.turnoff.is_some();
    (m.decls[d].init.is_none() || decay).then_some(v)
}

/// ネット宣言の代入の遅延 (§10.3.3)。`trireg` の 3 番目 (減衰時間) は除く。
pub fn net_decl_assign_delay(m: &ModuleDef, d: DeclId) -> Option<HirDelay> {
    m.decls[d].init?;
    let mut v = m.net_attrs(d)?.delay?;
    if m.decls[d].kind == DeclKind::Net(NetKind::Trireg) {
        v.turnoff = None;
    }
    Some(v)
}

/// 特殊化 1 個の静的な遅延。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpecDelays {
    /// ネットの遅延 (宣言の順。[`net_delay`] のある宣言だけ)。代入のある `trireg` は減衰だけが効くので、
    /// rise と fall は 0。
    pub nets: Vec<(DeclId, StaticDelay)>,
    /// ゲートの遅延 (`gates` の添字の順)。
    pub gates: Vec<(u32, StaticDelay)>,
}

/// インスタンスの宣言。
pub type NetDecl = (InstId, DeclId);

/// ドライバ表 v2 (M2 plan.md §4.1〜§4.8)。
#[derive(Clone, Debug, Default)]
pub struct DriverTable {
    /// ドライバ ((インスタンス, 宣言) の順)。
    pub drivers: Vec<Driver>,
    /// ポートの接続 (親のインスタンス、子、ポートの順)。
    pub links: Vec<PortLink>,
    /// 静的な別名の区間。
    pub alias_segs: Vec<AliasSeg>,
    /// 手続き的連続代入の対象 ((インスタンス, 宣言) の順)。
    pub overrides: Vec<OverrideTarget>,
    /// ネットの組 (別名の無いネットが宣言の順、その後に別名のあるもの)。
    pub classes: Vec<NetClass>,
    /// 組のメンバ。
    pub class_members: Vec<NetBits>,
    /// 組のドライバ。
    pub class_drivers: Vec<ClassDriver>,
    /// 特殊化ごとの静的な遅延。
    pub delays: IndexVec<SpecId, SpecDelays>,
    /// コラプスで外側の宣言にまとまるネット → 代表 (最も外側の宣言)。キーの順。代表自身は載せない
    /// ([`Self::net_rep`] で引く)。
    pub collapsed: Vec<(NetDecl, NetDecl)>,
}

impl DriverTable {
    /// 両側がネットのコラプス ([`PortLinkKind::Collapse`] で `with_var` でないもの) をまとめた代表 (最も
    /// 外側の宣言)。まとめる相手が無ければ自分自身。[`NetClass`] のメンバはこの代表で書いてある。
    pub fn net_rep(&self, inst: InstId, decl: DeclId) -> NetDecl {
        match self.collapsed.binary_search_by_key(&(inst, decl), |x| x.0) {
            Ok(k) => self.collapsed[k].1,
            Err(_) => (inst, decl),
        }
    }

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

    /// インスタンス `inst` の宣言 `decl` への手続き的連続代入。
    pub fn overrides_of(&self, inst: InstId, decl: DeclId) -> &[OverrideTarget] {
        let key = |d: &OverrideTarget| (d.inst, d.decl);
        let lo = self.overrides.partition_point(|d| key(d) < (inst, decl));
        let hi = self.overrides.partition_point(|d| key(d) <= (inst, decl));
        &self.overrides[lo..hi]
    }

    /// 組のメンバ。
    pub fn members(&self, c: &NetClass) -> &[NetBits] {
        &self.class_members[c.members.start as usize..c.members.end as usize]
    }

    /// 組のドライバ。
    pub fn drivers_of_class(&self, c: &NetClass) -> &[ClassDriver] {
        &self.class_drivers[c.drivers.start as usize..c.drivers.end as usize]
    }

    /// 接続の別名の区間 (別名でなければ空)。
    pub fn segs(&self, l: &PortLink) -> &[AliasSeg] {
        match &l.kind {
            PortLinkKind::Alias { segs } => {
                &self.alias_segs[segs.start as usize..segs.end as usize]
            }
            _ => &[],
        }
    }
}
