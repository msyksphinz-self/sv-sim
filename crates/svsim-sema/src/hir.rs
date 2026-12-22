//! HIR の定義 (plan.md §4.1、M1-T10)。
//!
//! モジュールごとに CST から作る、パラメータ値に依存しない意味表現。名前は解決済み
//! (モジュール内の名前は [`DeclId`]/[`SubrId`] を指す。モジュール外の名前 = 下向きの階層名と、
//! インスタンスのモジュール名はエラボが解決する。plan.md §4.5)。幅は決めない (範囲の式はパラメータに
//! 依存しうる)。型検査 (M1-T11) はこの HIR を変えずに読む前提なので、宣言の型の構文 ([`HirType`])、
//! 式の形 ([`ExprKind`])、ソース位置 (`span`) をすべて残す。
//!
//! # 形の約束
//! - 表はすべてフラット ([`IndexVec`])。木の破棄も再帰しない。
//! - `if`/`else if` の連鎖 (§12.4) は [`StmtKind::If`] の `arms` に平らに並べる (CST では 10 万段の
//!   入れ子になりうる。以降の処理も連鎖を再帰でたどらずに済む。STATUS 2026-12-06 の申し送り)。
//! - 誤り (診断済み) の部分は [`ExprKind::Error`]・[`StmtKind::Error`] にする。誤りの下はたどらない。
//! - `HashMap` は名前の引き当てにだけ使い、反復順を出力に使わない (決定性。順序は `IndexVec` の順)。

use std::collections::HashMap;

use svsim_common::IndexVec;
use svsim_common::intern::Symbol;
use svsim_common::source::{FileId, Span};
use svsim_mir::{SysFuncId, SysTaskId, Timescale};

svsim_common::define_index! {
    /// モジュールの ID ([`Hir::modules`] の添字)。
    pub struct ModuleId;
}
svsim_common::define_index! {
    /// 宣言の ID (モジュールごと。[`ModuleDef::decls`] の添字)。
    pub struct DeclId;
}
svsim_common::define_index! {
    /// 式の ID (モジュールごと。[`ModuleDef::exprs`] の添字)。
    pub struct ExprId;
}
svsim_common::define_index! {
    /// 文の ID (モジュールごと。[`ModuleDef::stmts`] の添字)。
    pub struct StmtId;
}
svsim_common::define_index! {
    /// スコープの ID (モジュールごと。[`ModuleDef::scopes`] の添字。0 はモジュール自身)。
    pub struct ScopeId;
}
svsim_common::define_index! {
    /// 関数・タスクの ID (モジュールごと。[`ModuleDef::subrs`] の添字)。
    pub struct SubrId;
}

/// モジュールのスコープ (どのモジュールでも [`ModuleDef::scopes`] の先頭)。
pub const MODULE_SCOPE: ScopeId = ScopeId::from_u32(0);

// ------------------------------------------------------------------------------------------------
// 設計全体とモジュール
// ------------------------------------------------------------------------------------------------

/// HIR 全体 (全ファイルのモジュール)。
#[derive(Clone, Debug, Default)]
pub struct Hir {
    /// モジュール (入力のファイル順 × ファイルの中の出現順。決定的)。
    pub modules: IndexVec<ModuleId, ModuleDef>,
    /// 名前 → モジュール。引き当て専用 (反復順を使わない)。同じ名前の 2 つ目以降の定義は入らない
    /// (`SM0006`)。
    pub by_name: HashMap<Symbol, ModuleId>,
}

impl Hir {
    /// 名前でモジュールを引く。
    pub fn module_by_name(&self, name: Symbol) -> Option<ModuleId> {
        self.by_name.get(&name).copied()
    }
}

/// `` `default_nettype`` の値 (§22.8)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum NetTypeOrNone {
    /// 暗黙のネットの型。
    Net(NetKind),
    /// `none` (暗黙のネットを作らない)。
    None,
}

/// `` `unconnected_drive`` の値 (§22.9)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum UnconnectedDrive {
    /// `pull0`
    Pull0,
    /// `pull1`
    Pull1,
}

/// モジュールの宣言の位置で有効なコンパイラ指令の状態 (§22。preproc の `DirectiveState` を
/// driver が写したもの。sema は preproc に依存しない、plan.md §2.1)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ModuleDirectives {
    /// `` `timescale`` (§22.7)。無ければ `None` (エラボが既定を決める)。
    pub timescale: Option<Timescale>,
    /// `` `default_nettype`` (§22.8)。
    pub default_nettype: NetTypeOrNone,
    /// `` `celldefine`` の中 (§22.10)。
    pub celldefine: bool,
    /// `` `unconnected_drive`` (§22.9)。
    pub unconnected_drive: Option<UnconnectedDrive>,
}

impl Default for ModuleDirectives {
    fn default() -> Self {
        ModuleDirectives {
            timescale: None,
            default_nettype: NetTypeOrNone::Net(NetKind::Wire),
            celldefine: false,
            unconnected_drive: None,
        }
    }
}

/// ポートの並びの形 (§23.2.2)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PortStyle {
    /// ポートの並びが無い、または `()`。
    None,
    /// 非 ANSI 形式 (§23.2.2.1)。
    NonAnsi,
    /// ANSI 形式 (§23.2.2.2)。
    Ansi,
}

/// モジュール 1 個 (§23.2)。
#[derive(Clone, Debug)]
pub struct ModuleDef {
    /// 名前。
    pub name: Symbol,
    /// 名前の位置。
    pub span: Span,
    /// 宣言全体の位置。
    pub decl_span: Span,
    /// 宣言のあるファイル (コマンドラインのファイル)。
    pub file: FileId,
    /// `macromodule` で宣言した (意味は `module` と同じ)。
    pub is_macromodule: bool,
    /// `` `timescale`` (§22.7)。
    pub timescale: Option<Timescale>,
    /// `` `default_nettype`` (§22.8)。
    pub default_nettype: NetTypeOrNone,
    /// `` `celldefine`` (§22.10)。
    pub celldefine: bool,
    /// `` `unconnected_drive`` (§22.9)。
    pub unconnected_drive: Option<UnconnectedDrive>,
    /// モジュールのパラメータ (`parameter`/`localparam`) を宣言順に (ヘッダが先)。上書きできるのは
    /// `DeclKind::Param { local: false }` のものだけ (位置指定の上書きはこの順で数える、§23.10.2.1)。
    pub params: Vec<DeclId>,
    /// ヘッダにパラメータの並び `#(...)` がある (§6.20.1: このとき本体の `parameter` は `localparam`
    /// として扱い、`local: true` にしてある)。
    pub has_param_port_list: bool,
    /// ポートの並びの形。
    pub port_style: PortStyle,
    /// ポート (並びの順)。
    pub ports: Vec<PortDef>,
    /// 宣言。
    pub decls: IndexVec<DeclId, Decl>,
    /// スコープ。先頭 ([`MODULE_SCOPE`]) はモジュール自身。
    pub scopes: IndexVec<ScopeId, Scope>,
    /// 式。
    pub exprs: IndexVec<ExprId, Expr>,
    /// 文。
    pub stmts: IndexVec<StmtId, Stmt>,
    /// `initial`/`always` (出現順)。
    pub procs: Vec<ProcDef>,
    /// 連続代入 (出現順。`assign a = b, c = d;` は 2 個。ネット宣言の代入 `wire w = e;` は含めず
    /// [`Decl::init`] に置く)。
    pub cont_assigns: Vec<ContAssign>,
    /// モジュールのインスタンス (出現順。`m u1(), u2();` は 2 個)。
    pub instances: Vec<InstanceDef>,
    /// 関数・タスク (出現順)。
    pub subrs: IndexVec<SubrId, SubrDef>,
    /// ゲート・スイッチ・`pullup`/`pulldown` のインスタンス (出現順。`and g1(...), g2(...);` は 2 個。
    /// §28。M2-T5)。
    pub gates: Vec<GateDef>,
    /// ネット宣言の強度・電荷強度・遅延・`vectored`/`scalared` (§6.7。M2-T5)。何も書いていない宣言は
    /// 入らない。宣言 (`decl`) の昇順 ([`ModuleDef::net_attrs`] で引く)。
    pub net_attrs: Vec<NetDeclAttrs>,
}

impl ModuleDef {
    /// ネットの宣言 `d` の強度・遅延など (§6.7)。書いていなければ `None`。
    pub fn net_attrs(&self, d: DeclId) -> Option<&NetDeclAttrs> {
        self.net_attrs
            .binary_search_by_key(&d, |a| a.decl)
            .ok()
            .map(|k| &self.net_attrs[k])
    }

    /// 宣言。
    pub fn decl(&self, d: DeclId) -> &Decl {
        &self.decls[d]
    }
    /// 式。
    pub fn expr(&self, e: ExprId) -> &Expr {
        &self.exprs[e]
    }
    /// 文。
    pub fn stmt(&self, s: StmtId) -> &Stmt {
        &self.stmts[s]
    }
    /// スコープ `scope` から外側へ名前を探す (エラボの下向きの階層名の解決などに使う。
    /// 宣言の位置の規則は見ない)。
    pub fn lookup(&self, mut scope: ScopeId, name: Symbol) -> Option<ScopeItem> {
        loop {
            let s = &self.scopes[scope];
            if let Some(it) = s.get(name) {
                return Some(it);
            }
            scope = s.parent?;
        }
    }
}

// ------------------------------------------------------------------------------------------------
// ポート・宣言・型
// ------------------------------------------------------------------------------------------------

/// ポート・引数の方向 (§23.2.2、§13.3)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PortDir {
    /// `input`
    Input,
    /// `output`
    Output,
    /// `inout`
    Inout,
}

/// モジュールのポート 1 個 (ポートの並びの 1 項目。§23.2.2)。
#[derive(Clone, Debug)]
pub struct PortDef {
    /// 外から見た名前 (ANSI の名前、非 ANSI の `.a(x)` の `a`、単純な `a` の `a`)。
    /// `{a, b}`・`a[3:0]` のような名前の無いポートは `None` (位置指定でだけ接続できる、§23.2.2.1)。
    pub name: Option<Symbol>,
    /// 方向 (構成する宣言の方向)。空のポートは `Input` にしてある (接続されても意味を持たない)。
    pub dir: PortDir,
    /// 中の式 (ポートの宣言への参照。`Name`・選択・連結)。空のポート `(a, , b)` は `None`。
    pub expr: Option<ExprId>,
    /// 単純なポート (`a`、`.a(a)`、ANSI) なら、その宣言。
    pub decl: Option<DeclId>,
    /// 位置。
    pub span: Span,
}

/// 宣言の種類 (§6)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DeclKind {
    /// `parameter` (`local: false`) / `localparam` (`local: true`) (§6.20)。
    Param {
        /// 上書きできない。
        local: bool,
    },
    /// 変数 (`reg`、`integer`、`time`、`real`、`realtime`。§6.8)。関数・タスクの引数と戻り値もこれ。
    Var,
    /// ネット (§6.7)。
    Net(NetKind),
    /// 名前付きイベント `event` (§15.5)。
    Event,
    /// `genvar` (§27.4。M2。HIR には残すが M1 では `UN` 診断済み)。
    Genvar,
}

/// ネットの型 (§6.7、§6.6)。M2 で全部実行する (M1 では `Wire`/`Tri` 以外は `UN0201` だった)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum NetKind {
    /// `wire`
    Wire,
    /// `tri`
    Tri,
    /// `wand`
    Wand,
    /// `wor`
    Wor,
    /// `tri0`
    Tri0,
    /// `tri1`
    Tri1,
    /// `trireg`
    Trireg,
    /// `supply0`
    Supply0,
    /// `supply1`
    Supply1,
    /// `triand`
    Triand,
    /// `trior`
    Trior,
    /// `uwire`
    Uwire,
}

impl NetKind {
    /// M1 で実行できた型 (`wire`/`tri`) なら `true` (M2 ではすべての型を実行する。履歴のために残す)。
    pub fn is_m1(self) -> bool {
        matches!(self, NetKind::Wire | NetKind::Tri)
    }

    /// キーワードの綴り (診断用)。
    pub fn keyword(self) -> &'static str {
        match self {
            NetKind::Wire => "wire",
            NetKind::Tri => "tri",
            NetKind::Wand => "wand",
            NetKind::Wor => "wor",
            NetKind::Tri0 => "tri0",
            NetKind::Tri1 => "tri1",
            NetKind::Trireg => "trireg",
            NetKind::Supply0 => "supply0",
            NetKind::Supply1 => "supply1",
            NetKind::Triand => "triand",
            NetKind::Trior => "trior",
            NetKind::Uwire => "uwire",
        }
    }
}

// ------------------------------------------------------------------------------------------------
// 強度・遅延 (§28.11、§6.7、§10.3.3、§28.16。M2-T5)
// ------------------------------------------------------------------------------------------------

/// 駆動強度の段階 (§28.11、Table 28-7 推定。電荷強度は [`ChargeStrength`])。順序は弱い順。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum StrengthLevel {
    /// `highz0`/`highz1`
    Highz,
    /// `weak0`/`weak1`
    Weak,
    /// `pull0`/`pull1`
    Pull,
    /// `strong0`/`strong1`
    Strong,
    /// `supply0`/`supply1`
    Supply,
}

/// 駆動強度の指定 `(strong0, weak1)` (§28.11、A.2.2.2 drive_strength、ゲートは A.3.1)。
///
/// lowering で検査済み (`SM0025`): 誤った指定は HIR に入れない (`None` にする)。
/// - ネットの宣言・連続代入・`pullup`/`pulldown` 以外のゲートでは `zero` と `one` の両方が `Some`。
///   `(highz0, highz1)`・`(highz1, highz0)` は誤り (§28.3.2 推定)。
/// - `pullup (pull1)` の 1 個の形 (A.3.1 pullup_strength / pulldown_strength) では、`pullup` は `one`
///   だけ、`pulldown` は `zero` だけが `Some`。2 個書いた形は両方 `Some` (使うのは出力の値の側だけ)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DriveStrengthSpec {
    /// 0 を駆動するときの強度 (`strength0`)。
    pub zero: Option<StrengthLevel>,
    /// 1 を駆動するときの強度 (`strength1`)。
    pub one: Option<StrengthLevel>,
    /// 位置 (`( ... )` 全体)。
    pub span: Span,
}

/// 電荷強度 `(small)`・`(medium)`・`(large)` (§28.11、`trireg` だけ。§6.6.4 推定)。書いていなければ
/// `medium` (記憶)。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum ChargeStrength {
    /// `small`
    Small,
    /// `medium`
    Medium,
    /// `large`
    Large,
}

/// 遅延の指定 `#d`・`#(rise, fall)`・`#(rise, fall, turnoff)` (§6.7 ネットの遅延、§10.3.3 連続代入の
/// 遅延、§28.16 ゲートの遅延、A.2.2.3 delay3 / delay2)。各値は min:typ:max
/// ([`ExprKind::MinTypMax`]、§11.11) でありうる。値の型付け・min:typ:max の選択は型検査
/// ([`crate::typeck::TyOptions::delays`])、刻みへの変換はエラボ以降。
///
/// 値の個数の上限 (ゲートの種類ごとに 2 か 3) は lowering で検査済み (`SM0027`)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct HirDelay {
    /// 1 個目 (`#d` ならこれだけ。立ち上がり)。
    pub rise: ExprId,
    /// 2 個目 (立ち下がり)。
    pub fall: Option<ExprId>,
    /// 3 個目 (z への遷移)。
    pub turnoff: Option<ExprId>,
    /// 位置 (`#` から)。
    pub span: Span,
}

impl HirDelay {
    /// 値を順に (1〜3 個)。
    pub fn values(&self) -> impl Iterator<Item = ExprId> + '_ {
        std::iter::once(self.rise)
            .chain(self.fall)
            .chain(self.turnoff)
    }
}

/// `vectored`/`scalared` (§6.9.2 推定)。意味を持たない (読んで無視。plan.md §1.3)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Vectoring {
    /// `vectored`
    Vectored,
    /// `scalared`
    Scalared,
}

/// ネットの宣言に書いた強度・遅延など (§6.7)。1 つの宣言 `wire #5 a, b;` の各宣言子に同じものが付く。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct NetDeclAttrs {
    /// 宣言。
    pub decl: DeclId,
    /// 駆動強度 (§10.3.4 推定: ネットの宣言の代入 `wire (weak0, weak1) w = e;` のドライバの強度)。
    /// 代入の無い宣言子では意味を持たない (`SM0032` の警告済み)。
    pub strength: Option<DriveStrengthSpec>,
    /// 電荷強度 (`trireg` だけ。他の型は `SM0026` 済みで `None`)。
    pub charge: Option<ChargeStrength>,
    /// 宣言の遅延 (§6.7)。初期化子の無い宣言子ではネットの遅延、ある宣言子 (`wire #5 w = a;`) ではその代入の
    /// 遅延になる (§10.3.3 記憶。elab の `net_delay`/`net_decl_assign_delay` が分ける)。
    pub delay: Option<HirDelay>,
    /// `vectored`/`scalared` (意味を持たない)。
    pub vectoring: Option<Vectoring>,
}

/// 寿命 (§6.21、§13.3.1、§13.4.2)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Lifetime {
    /// static (既定)。
    Static,
    /// automatic (automatic の関数・タスクの引数・局所変数と、その中のブロックの変数)。
    Automatic,
}

/// 宣言の役割。
#[derive(Clone, Debug, PartialEq)]
pub enum DeclRole {
    /// 普通の宣言。
    Plain,
    /// モジュールのポート (§23.2.2)。
    Port {
        /// 方向。
        dir: PortDir,
        /// 非 ANSI で、ポート宣言 (`input [7:0] a;`) と別にネット・変数の宣言 (`reg [7:0] a;`) が
        /// あるとき、ポート宣言の側に書いた型 ([`Decl::ty`] はネット・変数の宣言の側)。
        /// 2 つの範囲が同じであることの検査は型検査 (T11) が行う (§23.2.2.1)。
        port_ty: Option<HirType>,
        /// ポート宣言の名前の位置。
        port_span: Span,
    },
    /// 関数・タスクの引数 (§13.3、§13.4)。
    SubrArg {
        /// 関数・タスク。
        subr: SubrId,
        /// 方向。
        dir: PortDir,
        /// 旧形式の引数で、方向の宣言 (`input [7:0] x;`) と別に変数の宣言 (`reg [7:0] x;`) が
        /// あるとき、方向の宣言の側に書いた型 ([`Decl::ty`] は変数の宣言の側)。モジュールの
        /// 非 ANSI のポート (§23.2.2.1) と同じ規則で、範囲の一致は型検査が見る。
        port_ty: Option<HirType>,
    },
    /// 関数の戻り値の変数 (関数名と同じ名前。§13.4.1)。
    SubrReturn(SubrId),
}

/// 宣言 1 個。
#[derive(Clone, Debug)]
pub struct Decl {
    /// 名前。
    pub name: Symbol,
    /// 名前の位置 (暗黙のネットは最初に使った位置)。
    pub span: Span,
    /// 宣言したスコープ。
    pub scope: ScopeId,
    /// 種類。
    pub kind: DeclKind,
    /// 型の構文。
    pub ty: HirType,
    /// 初期値 (変数の `reg a = 1`、ネット宣言の代入 `wire w = e` (§10.3.1)、パラメータの値)。
    pub init: Option<ExprId>,
    /// 寿命。
    pub lifetime: Lifetime,
    /// 役割。
    pub role: DeclRole,
    /// 暗黙のネット (§6.10) なら `true` (1 ビット、`default_nettype` の型)。
    pub implicit: bool,
}

/// 型の基本の部分 (A.2.2.1 の Verilog の部分)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum BaseType {
    /// キーワードなし (ネット、`[7:0]` だけのパラメータ・ポート、型の無いパラメータ)。
    Implicit,
    /// `reg`
    Reg,
    /// `integer`
    Integer,
    /// `time`
    Time,
    /// `real`
    Real,
    /// `realtime`
    Realtime,
}

/// 範囲 `[left : right]` (§7.4)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct HirRange {
    /// 左 (msb、unpacked では先頭の添字)。
    pub left: ExprId,
    /// 右。
    pub right: ExprId,
    /// 位置。
    pub span: Span,
}

/// 宣言の型の構文 (幅はまだ決めない)。
#[derive(Clone, Debug, PartialEq)]
pub struct HirType {
    /// 基本の型。
    pub base: BaseType,
    /// `signed` なら `Some(true)`、`unsigned` なら `Some(false)`、書いていなければ `None`
    /// (既定の符号は型検査が基本の型から決める。`integer` は符号付き、§6.8)。
    pub signing: Option<bool>,
    /// packed の範囲 (Verilog は 1 個まで。2 個以上は `UN`)。
    pub packed: Option<HirRange>,
    /// unpacked の次元 (配列、§7.4)。
    pub unpacked: Vec<HirRange>,
    /// 型の部分の位置 (書いていなければ `None`)。
    pub span: Option<Span>,
}

impl HirType {
    /// 何も書いていない型 (暗黙のネット、型の無いパラメータ)。
    pub fn implicit() -> HirType {
        HirType {
            base: BaseType::Implicit,
            signing: None,
            packed: None,
            unpacked: Vec::new(),
            span: None,
        }
    }
}

// ------------------------------------------------------------------------------------------------
// スコープ
// ------------------------------------------------------------------------------------------------

/// スコープの種類。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ScopeKind {
    /// モジュール。
    Module,
    /// 関数・タスク (§13)。
    Subr(SubrId),
    /// 名前付きブロック (§9.3.4)。
    Block {
        /// `fork ... join` なら `true`。
        fork: bool,
    },
}

/// スコープの中の名前が指すもの (§3.13 のモジュールの名前空間は、宣言・サブルーチン・名前付き
/// ブロック・インスタンスを 1 つにまとめる)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ScopeItem {
    /// 宣言。
    Decl(DeclId),
    /// 関数・タスク。
    Subr(SubrId),
    /// 名前付きブロック。
    Block(ScopeId),
    /// インスタンス ([`ModuleDef::instances`] の添字)。
    Instance(u32),
}

/// スコープ 1 個。
#[derive(Clone, Debug)]
pub struct Scope {
    /// 種類。
    pub kind: ScopeKind,
    /// 外側のスコープ (モジュールは `None`)。
    pub parent: Option<ScopeId>,
    /// 名前 (モジュール・サブルーチン・名前付きブロック)。
    pub name: Option<Symbol>,
    /// 位置 (ブロック・サブルーチン・モジュールの全体)。
    pub span: Span,
    /// このスコープで宣言した宣言 (宣言順)。
    pub decls: Vec<DeclId>,
    /// このスコープの中の宣言の寿命 (automatic のサブルーチンとその中のブロックは `Automatic`)。
    pub lifetime: Lifetime,
    /// 名前の表 (引き当て専用)。
    names: HashMap<Symbol, ScopeItem>,
}

impl Scope {
    /// 空のスコープ。
    pub fn new(
        kind: ScopeKind,
        parent: Option<ScopeId>,
        name: Option<Symbol>,
        span: Span,
        lifetime: Lifetime,
    ) -> Scope {
        Scope {
            kind,
            parent,
            name,
            span,
            decls: Vec::new(),
            lifetime,
            names: HashMap::new(),
        }
    }

    /// このスコープの中だけで名前を引く。
    pub fn get(&self, name: Symbol) -> Option<ScopeItem> {
        self.names.get(&name).copied()
    }

    /// 名前を登録する。既にあれば登録せず、既存のものを返す。
    pub fn insert(&mut self, name: Symbol, item: ScopeItem) -> Result<(), ScopeItem> {
        match self.names.entry(name) {
            std::collections::hash_map::Entry::Occupied(e) => Err(*e.get()),
            std::collections::hash_map::Entry::Vacant(v) => {
                v.insert(item);
                Ok(())
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------
// 式
// ------------------------------------------------------------------------------------------------

/// 式 1 個。
#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    /// 形。
    pub kind: ExprKind,
    /// 位置。
    pub span: Span,
}

/// 基数付き・サイズ付きの整数リテラルの綴り (§5.7.1)。値は型検査 (T11) が
/// `svsim_logic::literal` で求める (リテラルの診断 V-11/V-18/`MAX_WIDTH` は T11)。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IntLit {
    /// `[size] 'base digits` (`size` は 10 進の綴り、`base` は `'sh` のような綴り、`digits` は桁の綴り)。
    Based {
        /// サイズ。
        size: Option<Box<str>>,
        /// 基数 (`'` を含む)。
        base: Box<str>,
        /// 桁。
        digits: Box<str>,
    },
    /// 基数なしの 10 進数 `123`。
    Decimal(Box<str>),
}

/// 単項演算子 (§11.4)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum UnaryOp {
    /// `+`
    Plus,
    /// `-`
    Minus,
    /// `!`
    LogNot,
    /// `~`
    BitNot,
    /// `&` (縮約)
    RedAnd,
    /// `~&`
    RedNand,
    /// `|`
    RedOr,
    /// `~|`
    RedNor,
    /// `^`
    RedXor,
    /// `~^`、`^~`
    RedXnor,
}

/// 2 項演算子 (§11.4。Verilog-2005 の範囲)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum BinaryOp {
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/`
    Div,
    /// `%`
    Mod,
    /// `**`
    Pow,
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `===`
    CaseEq,
    /// `!==`
    CaseNe,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// `&&`
    LogAnd,
    /// `||`
    LogOr,
    /// `&`
    BitAnd,
    /// `|`
    BitOr,
    /// `^`
    BitXor,
    /// `~^`、`^~`
    BitXnor,
    /// `<<`
    Shl,
    /// `>>`
    Shr,
    /// `<<<`
    AShl,
    /// `>>>`
    AShr,
}

/// 部分選択の種類 (§11.5.1)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SliceKind {
    /// `[m:l]`
    Fixed,
    /// `[i+:w]`
    PlusIdx,
    /// `[i-:w]`
    MinusIdx,
}

/// 階層名の 1 要素。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct HierSeg {
    /// 名前。
    pub name: Symbol,
    /// 位置。
    pub span: Span,
}

/// モジュールの中で解決できなかった階層名 (§23.6。エラボが解決する。下向きの参照、自分の
/// モジュール名から始まる参照、トップのモジュール名から始まる参照、上向きの参照 (M2))。
/// 1 要素だけのものは、システムタスクのスコープ引数 (`$dumpvars(0, tb)`) の名前。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HierPath {
    /// 要素。
    pub segs: Vec<HierSeg>,
    /// 先頭の要素が、このモジュールのインスタンスの名前なら、その添字 ([`ModuleDef::instances`])。
    pub first_instance: Option<u32>,
}

/// 呼ぶ関数・タスク。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Callee {
    /// このモジュールの関数・タスク。
    Subr(SubrId),
    /// 下向きの階層名 (`tb.dut.drive`。エラボが解決する)。
    Hier(Box<HierPath>),
}

/// 式の形 (§11)。
#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    /// 整数リテラル (§5.7.1)。
    IntLit(Box<IntLit>),
    /// 実数リテラル (§5.7.2)。
    RealLit {
        /// 値 (`_` を除いて Rust の `f64` として読んだもの。溢れは無限大)。
        value: f64,
        /// 綴り (溢れ・精度の診断用。型検査 T11 が使う)。
        text: Box<str>,
    },
    /// 文字列リテラル (§5.9)。引用符の中の綴り (エスケープは未処理)。
    StrLit(Box<[u8]>),
    /// このモジュールの宣言への参照。
    Name(DeclId),
    /// モジュールの中で解決できなかった階層名 (エラボが解決する)。
    HierName(Box<HierPath>),
    /// 単項演算。
    Unary {
        /// 演算子。
        op: UnaryOp,
        /// 被演算子。
        arg: ExprId,
    },
    /// 2 項演算。
    Binary {
        /// 演算子。
        op: BinaryOp,
        /// 左辺。
        lhs: ExprId,
        /// 右辺。
        rhs: ExprId,
    },
    /// `c ? t : e` (§11.4.11)。
    Cond {
        /// 条件。
        cond: ExprId,
        /// 真のとき。
        then_e: ExprId,
        /// 偽のとき。
        else_e: ExprId,
    },
    /// 連結 `{a, b}` (§11.4.12)。
    Concat(Vec<ExprId>),
    /// 複製 `{n{a, b}}` (§11.4.12.1)。
    Repl {
        /// 回数。
        count: ExprId,
        /// 複製する要素。
        items: Vec<ExprId>,
    },
    /// ビット選択・配列要素 `a[i]` (§11.5.1, §11.5.2)。
    Index {
        /// 選択される式。
        base: ExprId,
        /// 添字。
        index: ExprId,
    },
    /// 部分選択 (§11.5.1)。
    Slice {
        /// 選択される式。
        base: ExprId,
        /// 種類。
        kind: SliceKind,
        /// 左 (`m` または `i`)。
        left: ExprId,
        /// 右 (`l` または `w`)。
        right: ExprId,
    },
    /// min:typ:max (§11.11)。
    MinTypMax {
        /// min。
        min: ExprId,
        /// typ。
        typ: ExprId,
        /// max。
        max: ExprId,
    },
    /// 関数呼び出し (§13.4)。
    Call {
        /// 呼ぶ関数。
        callee: Callee,
        /// 引数。
        args: Vec<ExprId>,
    },
    /// システム関数の呼び出し (§20)。
    SysCall {
        /// 関数。
        func: SysFuncId,
        /// 引数 (空の引数は `None`)。
        args: Vec<Option<ExprId>>,
    },
    /// 誤り (診断済み)。
    Error,
}

// ------------------------------------------------------------------------------------------------
// 文
// ------------------------------------------------------------------------------------------------

/// 文 1 個。
#[derive(Clone, Debug, PartialEq)]
pub struct Stmt {
    /// 形。
    pub kind: StmtKind,
    /// 位置。
    pub span: Span,
}

/// イベント式の辺 (§9.4.2)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Edge {
    /// 値の変化。
    Any,
    /// `posedge`
    Pos,
    /// `negedge`
    Neg,
}

/// イベント式の 1 項目 (§9.4.2)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct EventItem {
    /// 辺。
    pub edge: Edge,
    /// 式。
    pub expr: ExprId,
    /// 位置。
    pub span: Span,
}

/// タイミング制御 (§9.4)。
#[derive(Clone, Debug, PartialEq)]
pub enum Timing {
    /// `#d` (§9.4.1)。値は 1 個 (min:typ:max は [`ExprKind::MinTypMax`])。
    Delay(ExprId),
    /// `@(...)`、`@name` (§9.4.2)。項目は `or`/`,` の並び。
    Event(Vec<EventItem>),
    /// `@*`、`@(*)` (§9.4.2.2)。
    Implicit,
    /// 代入内の `repeat (n) @(...)` (§9.4.5。M1 では `UN`)。
    Repeat {
        /// 回数。
        count: ExprId,
        /// イベント (暗黙のイベント制御なら空)。
        events: Vec<EventItem>,
    },
}

/// `if`/`else if` の 1 本 (§12.4)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct IfArm {
    /// 条件。
    pub cond: ExprId,
    /// 真のときの文。
    pub body: StmtId,
}

/// `case` の種類 (§12.5)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum CaseKind {
    /// `case`
    Case,
    /// `casez`
    Casez,
    /// `casex`
    Casex,
}

/// `case` の項目 (§12.5)。
#[derive(Clone, Debug, PartialEq)]
pub struct CaseItem {
    /// ラベル (`default` は空)。
    pub labels: Vec<ExprId>,
    /// `default` の項目。
    pub is_default: bool,
    /// 文。
    pub body: StmtId,
    /// 位置。
    pub span: Span,
}

/// 文の形 (§9〜§13)。
#[derive(Clone, Debug, PartialEq)]
pub enum StmtKind {
    /// `;`
    Null,
    /// 代入 (§10.4)。`for` の初期化・更新もこれ (`nonblocking: false`、`timing: None`)。
    Assign {
        /// 左辺。
        lhs: ExprId,
        /// 右辺。
        rhs: ExprId,
        /// `<=` なら `true`。
        nonblocking: bool,
        /// 代入内のタイミング制御 (§9.4.5)。
        timing: Option<Timing>,
    },
    /// `begin ... end` / `fork ... join` (§9.3)。
    Block {
        /// 名前付きブロックのスコープ。
        scope: Option<ScopeId>,
        /// `fork` なら `true`。
        par: bool,
        /// 文。
        stmts: Vec<StmtId>,
    },
    /// `if`/`else if`/`else` の連鎖 (§12.4)。CST の入れ子を平らにしたもの。
    If {
        /// 条件と文 (先頭から順に試す)。
        arms: Vec<IfArm>,
        /// 最後の `else` の文。
        else_stmt: Option<StmtId>,
    },
    /// `case`/`casez`/`casex` (§12.5)。
    Case {
        /// 種類。
        kind: CaseKind,
        /// 選択の式。
        sel: ExprId,
        /// 項目 (出現順。`default` も位置どおり)。
        items: Vec<CaseItem>,
    },
    /// `for (init; cond; step) body` (§12.7.1)。`init`/`step` は [`StmtKind::Assign`] の文。
    For {
        /// 初期化。
        init: StmtId,
        /// 条件。
        cond: ExprId,
        /// 更新。
        step: StmtId,
        /// 本体。
        body: StmtId,
    },
    /// `while` (§12.7.3)。
    While {
        /// 条件。
        cond: ExprId,
        /// 本体。
        body: StmtId,
    },
    /// `repeat` (§12.7.2)。
    Repeat {
        /// 回数。
        count: ExprId,
        /// 本体。
        body: StmtId,
    },
    /// `forever` (§12.7.2)。
    Forever {
        /// 本体。
        body: StmtId,
    },
    /// タイミング制御付きの文 `#d s`、`@(...) s` (§9.4)。
    Timed {
        /// タイミング制御。
        control: Timing,
        /// 文。
        body: StmtId,
    },
    /// `wait (c) s` (§9.4.3)。
    Wait {
        /// 条件。
        cond: ExprId,
        /// 文。
        body: StmtId,
    },
    /// `-> ev;` (§15.5.1)。
    Trigger {
        /// イベント。
        target: ExprId,
    },
    /// タスク呼び出し (§13.3)。
    TaskCall {
        /// タスク。
        callee: Callee,
        /// 引数。
        args: Vec<ExprId>,
    },
    /// システムタスクの呼び出し (§20, §21)。
    SysTask {
        /// タスク。
        task: SysTaskId,
        /// 引数 (空の引数は `None`)。
        args: Vec<Option<ExprId>>,
    },
    /// 値を捨てる式の文 (システム関数を文として呼んだもの。`SM0021` の警告済み)。
    ExprStmt(ExprId),
    /// 手続き的連続代入 `assign v = e;` / `force x = e;` (§10.6.1、§10.6.2。M2-T5)。
    /// 左辺の形の規則 (`SM0030`)、automatic 変数の禁止 (`SM0031`)、関数の中の禁止 (`SM0034`) は lowering、選択の定数性
    /// (`SM0126`) と unpacked 配列の全体 (`SM0102`) は型検査が見る。右辺は左辺の型への代入の文脈で型付けする。
    ProcCont {
        /// `assign` か `force` か。
        kind: ProcContKind,
        /// 左辺。
        lhs: ExprId,
        /// 右辺。
        rhs: ExprId,
    },
    /// `deassign v;` / `release x;` (§10.6.1、§10.6.2。M2-T5)。対象の形の規則は [`StmtKind::ProcCont`]
    /// の左辺と同じ。
    ProcContEnd {
        /// `deassign` (`Assign`) か `release` (`Force`) か。
        kind: ProcContKind,
        /// 対象。
        target: ExprId,
    },
    /// 誤り (診断済み)・未対応 (`UN` 済み)。
    Error,
}

/// 手続き的連続代入の種類 (§10.6)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ProcContKind {
    /// `assign`/`deassign` (§10.6.1)。対象は変数 (とその連結) だけ。
    Assign,
    /// `force`/`release` (§10.6.2)。対象は変数全体・ネット・ネットの定数の選択 (とその連結)。
    Force,
}

// ------------------------------------------------------------------------------------------------
// モジュール項目
// ------------------------------------------------------------------------------------------------

/// `initial`/`always` (§9.2)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ProcKind {
    /// `initial`
    Initial,
    /// `always`
    Always,
}

/// 手続き 1 個。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ProcDef {
    /// 種類。
    pub kind: ProcKind,
    /// 本体。
    pub body: StmtId,
    /// 位置。
    pub span: Span,
}

/// 連続代入 1 個 (§10.3)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ContAssign {
    /// 左辺。
    pub lhs: ExprId,
    /// 右辺。
    pub rhs: ExprId,
    /// 位置 (`a = b` の部分)。
    pub span: Span,
    /// 駆動強度 (§10.3.4 推定)。`assign (weak0, weak1) a = b, c = d;` の各代入に同じものが付く。
    /// 書いていなければ `None` (= `(strong0, strong1)`)。
    pub strength: Option<DriveStrengthSpec>,
    /// 遅延 (§10.3.3)。各代入に同じものが付く。値は定数でなくてよい (plan.md §4.11)。
    pub delay: Option<HirDelay>,
}

/// 名前付きの接続 `.a(x)` (§23.3.2.2、§23.10.2.2)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct NamedConn {
    /// ポート・パラメータの名前。
    pub name: Symbol,
    /// 名前の位置。
    pub name_span: Span,
    /// 式 (`.a()` は `None`)。
    pub expr: Option<ExprId>,
    /// 位置。
    pub span: Span,
}

/// 接続の並び (ポートの接続、パラメータの上書き)。位置指定と名前付きは混ぜられない (§23.3.2)。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conns {
    /// 位置指定 (空の接続は `None`)。
    Ordered(Vec<Option<ExprId>>),
    /// 名前付き。
    Named(Vec<NamedConn>),
}

impl Conns {
    /// 接続が 1 つも無い。
    pub fn is_empty(&self) -> bool {
        match self {
            Conns::Ordered(v) => v.is_empty(),
            Conns::Named(v) => v.is_empty(),
        }
    }
}

/// モジュールのインスタンス 1 個 (§23.3)。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstanceDef {
    /// モジュールの名前 (エラボが解決する。前方参照・別ファイル・`-y`/`-v` を許す)。
    pub module: Symbol,
    /// モジュールの名前の位置。
    pub module_span: Span,
    /// インスタンスの名前。UDP の形 (名前なし) は `None` (`SM0011` 済み、またはエラボで検査)。
    pub name: Option<Symbol>,
    /// 名前 (無ければインスタンス全体) の位置。
    pub span: Span,
    /// パラメータの上書き `#(...)` (§23.10.2)。無ければ `None`。
    pub params: Option<Conns>,
    /// ポートの接続。
    pub ports: Conns,
    /// UDP の形の遅延 `m #5 u(...)` の位置 (モジュールには書けない)。
    pub delay: Option<Span>,
    /// UDP の形の駆動強度の位置 (モジュールには書けない)。
    pub strength: Option<Span>,
}

impl InstanceDef {
    /// UDP にしか書けない形 (名前なし、遅延、強度) なら、その説明と位置。
    /// モジュールのインスタンスとして解決したらエラーにする (§23.3、A.4.1.1 は名前が必須で、
    /// 遅延・強度を持たない)。sema は同じ HIR の中のモジュールを検査し、`-y`/`-v` で後から読んだ
    /// モジュールはエラボがこの関数で検査する。
    pub fn udp_only_form(&self) -> Option<(&'static str, Span)> {
        if let Some(s) = self.strength {
            return Some(("a drive strength", s));
        }
        if let Some(s) = self.delay {
            return Some(("a delay", s));
        }
        if self.name.is_none() {
            return Some(("no instance name", self.span));
        }
        None
    }
}

/// ゲート・スイッチの種類 (§28.4〜§28.10、A.3.4 の gatetype のキーワード)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum GateType {
    /// `and` (§28.4)
    And,
    /// `nand`
    Nand,
    /// `or`
    Or,
    /// `nor`
    Nor,
    /// `xor`
    Xor,
    /// `xnor`
    Xnor,
    /// `buf` (§28.5)
    Buf,
    /// `not`
    Not,
    /// `bufif0` (§28.6)
    Bufif0,
    /// `bufif1`
    Bufif1,
    /// `notif0`
    Notif0,
    /// `notif1`
    Notif1,
    /// `nmos` (§28.7)
    Nmos,
    /// `pmos`
    Pmos,
    /// `rnmos`
    Rnmos,
    /// `rpmos`
    Rpmos,
    /// `cmos` (§28.9)
    Cmos,
    /// `rcmos`
    Rcmos,
    /// `pullup` (§28.10)
    Pullup,
    /// `pulldown`
    Pulldown,
    /// `tran` (§28.8)
    Tran,
    /// `rtran`
    Rtran,
    /// `tranif0`
    Tranif0,
    /// `tranif1`
    Tranif1,
    /// `rtranif0`
    Rtranif0,
    /// `rtranif1`
    Rtranif1,
}

/// ゲートの種類の分類 (A.3.1 gate_instantiation の各行。端子の並び・強度・遅延の可否が決まる)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum GateClass {
    /// `and nand or nor xor xnor`: `(out, in, in...)`、強度あり、遅延 2 個まで (n_input_gatetype)。
    NInput,
    /// `buf not`: `(out, out..., in)`、強度あり、遅延 2 個まで (n_output_gatetype)。
    NOutput,
    /// `bufif0 bufif1 notif0 notif1`: `(out, in, enable)`、強度あり、遅延 3 個まで (enable_gatetype)。
    Enable,
    /// `nmos pmos rnmos rpmos`: `(out, in, enable)`、強度なし、遅延 3 個まで (mos_switchtype)。
    Mos,
    /// `cmos rcmos`: `(out, in, ncontrol, pcontrol)`、強度なし、遅延 3 個まで (cmos_switchtype)。
    Cmos,
    /// `pullup pulldown`: `(out)`、強度あり (1 個の形も可)、遅延なし (pull_gate_instance)。
    Pull,
    /// `tran rtran`: `(inout, inout)`、強度なし、遅延なし (pass_switchtype)。
    Pass,
    /// `tranif0 tranif1 rtranif0 rtranif1`: `(inout, inout, enable)`、強度なし、遅延 2 個まで
    /// (pass_en_switchtype。M2 では遅延は `UN0221`)。
    PassEnable,
}

/// ゲートの端子の役割 (§28.3、A.3.3)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TerminalRole {
    /// 出力 (`output_terminal ::= net_lvalue`)。
    Output,
    /// 入力 (`input_terminal ::= expression`)。
    Input,
    /// 双方向 (`inout_terminal ::= net_lvalue`。スイッチの 2 端子)。
    Inout,
    /// 制御 (`enable_terminal`・`ncontrol_terminal`・`pcontrol_terminal ::= expression`)。
    Control,
}

impl GateType {
    /// ゲートのキーワードから。
    pub fn from_keyword(k: svsim_syntax::keywords::Keyword) -> Option<GateType> {
        use svsim_syntax::keywords::Keyword as K;
        Some(match k {
            K::And => GateType::And,
            K::Nand => GateType::Nand,
            K::Or => GateType::Or,
            K::Nor => GateType::Nor,
            K::Xor => GateType::Xor,
            K::Xnor => GateType::Xnor,
            K::Buf => GateType::Buf,
            K::Not => GateType::Not,
            K::Bufif0 => GateType::Bufif0,
            K::Bufif1 => GateType::Bufif1,
            K::Notif0 => GateType::Notif0,
            K::Notif1 => GateType::Notif1,
            K::Nmos => GateType::Nmos,
            K::Pmos => GateType::Pmos,
            K::Rnmos => GateType::Rnmos,
            K::Rpmos => GateType::Rpmos,
            K::Cmos => GateType::Cmos,
            K::Rcmos => GateType::Rcmos,
            K::Pullup => GateType::Pullup,
            K::Pulldown => GateType::Pulldown,
            K::Tran => GateType::Tran,
            K::Rtran => GateType::Rtran,
            K::Tranif0 => GateType::Tranif0,
            K::Tranif1 => GateType::Tranif1,
            K::Rtranif0 => GateType::Rtranif0,
            K::Rtranif1 => GateType::Rtranif1,
            _ => return None,
        })
    }

    /// キーワードの綴り (診断用)。
    pub fn keyword(self) -> &'static str {
        match self {
            GateType::And => "and",
            GateType::Nand => "nand",
            GateType::Or => "or",
            GateType::Nor => "nor",
            GateType::Xor => "xor",
            GateType::Xnor => "xnor",
            GateType::Buf => "buf",
            GateType::Not => "not",
            GateType::Bufif0 => "bufif0",
            GateType::Bufif1 => "bufif1",
            GateType::Notif0 => "notif0",
            GateType::Notif1 => "notif1",
            GateType::Nmos => "nmos",
            GateType::Pmos => "pmos",
            GateType::Rnmos => "rnmos",
            GateType::Rpmos => "rpmos",
            GateType::Cmos => "cmos",
            GateType::Rcmos => "rcmos",
            GateType::Pullup => "pullup",
            GateType::Pulldown => "pulldown",
            GateType::Tran => "tran",
            GateType::Rtran => "rtran",
            GateType::Tranif0 => "tranif0",
            GateType::Tranif1 => "tranif1",
            GateType::Rtranif0 => "rtranif0",
            GateType::Rtranif1 => "rtranif1",
        }
    }

    /// 分類。
    pub fn class(self) -> GateClass {
        use GateType as G;
        match self {
            G::And | G::Nand | G::Or | G::Nor | G::Xor | G::Xnor => GateClass::NInput,
            G::Buf | G::Not => GateClass::NOutput,
            G::Bufif0 | G::Bufif1 | G::Notif0 | G::Notif1 => GateClass::Enable,
            G::Nmos | G::Pmos | G::Rnmos | G::Rpmos => GateClass::Mos,
            G::Cmos | G::Rcmos => GateClass::Cmos,
            G::Pullup | G::Pulldown => GateClass::Pull,
            G::Tran | G::Rtran => GateClass::Pass,
            G::Tranif0 | G::Tranif1 | G::Rtranif0 | G::Rtranif1 => GateClass::PassEnable,
        }
    }

    /// 抵抗性のスイッチ (`r` 付き。§28.14 の強度の減衰) なら `true`。
    pub fn is_resistive(self) -> bool {
        matches!(
            self,
            GateType::Rnmos
                | GateType::Rpmos
                | GateType::Rcmos
                | GateType::Rtran
                | GateType::Rtranif0
                | GateType::Rtranif1
        )
    }
}

impl GateClass {
    /// 駆動強度を書けるか (Table 28-2「Valid gate types for strength specifications」、記憶)。
    pub fn allows_strength(self) -> bool {
        matches!(
            self,
            GateClass::NInput | GateClass::NOutput | GateClass::Enable | GateClass::Pull
        )
    }

    /// 遅延の値の個数の上限 (A.3.1: delay2 は 2、delay3 は 3。`tran`/`rtran`・`pullup`/`pulldown` は 0)。
    pub fn max_delays(self) -> usize {
        match self {
            GateClass::NInput | GateClass::NOutput | GateClass::PassEnable => 2,
            GateClass::Enable | GateClass::Mos | GateClass::Cmos => 3,
            GateClass::Pull | GateClass::Pass => 0,
        }
    }

    /// 端子の個数の範囲 `(最小, 最大)` (A.3.1。最大が `None` なら上限なし)。
    pub fn terminal_count(self) -> (usize, Option<usize>) {
        match self {
            GateClass::NInput | GateClass::NOutput => (2, None),
            GateClass::Enable | GateClass::Mos | GateClass::PassEnable => (3, Some(3)),
            GateClass::Cmos => (4, Some(4)),
            GateClass::Pull => (1, Some(1)),
            GateClass::Pass => (2, Some(2)),
        }
    }

    /// `n` 個の端子のうち `i` 番目 (0 から) の役割 (A.3.1〜A.3.3)。
    pub fn terminal_role(self, i: usize, n: usize) -> TerminalRole {
        match self {
            GateClass::NInput => {
                if i == 0 {
                    TerminalRole::Output
                } else {
                    TerminalRole::Input
                }
            }
            GateClass::NOutput => {
                if i + 1 == n {
                    TerminalRole::Input
                } else {
                    TerminalRole::Output
                }
            }
            GateClass::Enable | GateClass::Mos | GateClass::Cmos => match i {
                0 => TerminalRole::Output,
                1 => TerminalRole::Input,
                _ => TerminalRole::Control,
            },
            GateClass::Pull => TerminalRole::Output,
            GateClass::Pass | GateClass::PassEnable => {
                if i < 2 {
                    TerminalRole::Inout
                } else {
                    TerminalRole::Control
                }
            }
        }
    }
}

/// ゲート・スイッチ・`pullup`/`pulldown` のインスタンス 1 個 (§28.3。M2-T5)。
///
/// lowering で検査済み: 端子の個数 (`SM0028`)、出力・双方向の端子がネットの左辺値の形であること
/// (`SM0029`)、強度の可否と形 (`SM0025`/`SM0026`)、遅延の個数 (`SM0027`)・`tranif` の遅延 (`UN0221`)。
/// 誤りがあっても、端子の個数が正しければ HIR に入れる (誤った強度・遅延は `None`)。
/// 型検査は端子の型付け (出力・双方向は左辺値、入力・制御は自己決定) と、遅延が定数であること
/// (`UN0222`) を見る。端子の式は式のまま (隠れたネットにするのは mirgen。plan.md §4.10)。
/// ゲートの配列 (§28.3.5 推定) は M2b (今は `UN0204` で HIR に入れない)。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateDef {
    /// 種類。
    pub kind: GateType,
    /// インスタンスの名前 (省略可。§28.3.4 推定)。モジュールの名前空間に入る (同じ名前の宣言・
    /// インスタンスとの重複は `SM0003`) が、階層名では参照できない。
    pub name: Option<Symbol>,
    /// 位置 (名前があれば名前、無ければインスタンス全体)。
    pub span: Span,
    /// 駆動強度 (書いていなければ `None` = 既定。`pullup`/`pulldown` は pull、他は strong)。
    pub strength: Option<DriveStrengthSpec>,
    /// 遅延 (§28.16)。
    pub delay: Option<HirDelay>,
    /// 端子の式 (並びの順。役割は [`GateClass::terminal_role`])。端子の未宣言の単純な識別子は暗黙のネット
    /// (§6.10)。誤りの端子は [`ExprKind::Error`]。
    pub terminals: Vec<ExprId>,
}

impl GateDef {
    /// `i` 番目の端子の役割。
    pub fn terminal_role(&self, i: usize) -> TerminalRole {
        self.kind.class().terminal_role(i, self.terminals.len())
    }
}

/// 関数かタスクか。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SubrKind {
    /// `function` (§13.4)。
    Function,
    /// `task` (§13.3)。
    Task,
}

/// 関数・タスク 1 個 (§13)。
#[derive(Clone, Debug, PartialEq)]
pub struct SubrDef {
    /// 名前。
    pub name: Symbol,
    /// 名前の位置。
    pub span: Span,
    /// 宣言全体の位置。
    pub decl_span: Span,
    /// 種類。
    pub kind: SubrKind,
    /// `automatic` なら `Automatic` (§13.3.1、§13.4.2)。
    pub lifetime: Lifetime,
    /// 中のスコープ (引数・戻り値・局所の宣言)。
    pub scope: ScopeId,
    /// 引数 (宣言の順。ANSI はその並び、旧形式は本体の `input` 等の宣言の順)。
    pub args: Vec<DeclId>,
    /// 関数の戻り値の変数 (タスクは `None`)。型は [`Decl::ty`] (書いていなければ 1 ビット)。
    pub ret: Option<DeclId>,
    /// 本体の文。
    pub body: StmtId,
}
