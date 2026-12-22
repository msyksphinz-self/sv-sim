//! MIR の本体: [`MirDesign`]、[`Proc`]/[`Func`]/[`Body`]/[`Inst`]/[`Terminator`]、[`SensList`]
//! (plan.md §5.1〜§5.6、M1-T14a)。
//!
//! この crate は**定義だけ**を持つ (実行しない。Q-3、R-4)。生成は svsim-mirgen、実行は svsim-interp
//! (と M5 の JIT)、スケジューリングは svsim-runtime。
//!
//! # 規約
//! - 命令の中の信号の参照は特殊化の中の局所番号 [`LocalSigId`] で書き、実行時にインスタンスごとの
//!   `inst_slots` で実体に変える (§5.1)。
//! - 一時値 ([`TempId`]) と automatic 変数 ([`AutoId`]) は活性化ごとのフレームに置く (§5.4、B-1)。
//! - 中断点は終端命令だけ (§5.2)。関数呼び出しも終端命令 [`Terminator::Call`] (R-7)。
//! - 命令の中の `Vec` は MIR を作るときに確保したものを読むだけで、実行時に確保しない。
//!   可変長の引数は [`Body::args`] の範囲 ([`ArgRange`]) で指す。システムタスク・関数の引数は
//!   [`Body::sys_args`] の範囲 ([`SysArgRange`]) で、文字列リテラルは [`Body::strs`] の範囲 ([`StrRange`]) で指す
//!   (M1-T23)。
//! - **[`Place::Sig`] への書き込み** (`Op`/`SysFunc` の `dst`、`Call` の `ret`/`outs`) は
//!   [`Inst::Store`] と同じ意味 (変化の検出と待ち合わせの起動を伴う)。
//! - 型の符号は演算の側 ([`MirOp`] の `signed` 等) が持つ。オペランドの型どうしは符号を無視して比べる
//!   ([`VType::same_shape`]。ポートコラプスで両側の符号が違ってよいため、§5.6、R-22)。

use std::collections::BTreeMap;
use std::ops::Range;

use svsim_common::source::Span;
use svsim_common::{ArenaLayout, IndexVec, Symbol, WordOffset};

use crate::fmt::FormatSpec;
use crate::ids::{
    AutoId, BlockId, ConstRef, DrivePosId, DriverId, FmtId, FuncId, InstId, InstRefId, LocalSigId,
    MirScopeId, MirSpecId, OverrideSiteId, ProcId, ProcInstId, SensId, SignalId, TempId,
};
use crate::layout::{ArrayLayout, ConstPool, FrameLayout};
use crate::net::{NetSigInfo, NetTable, StoreKind};
use crate::systask::{SysFuncId, SysTaskId};
use crate::vtype::VType;

// ---------------------------------------------------------------------------------------------
// 時間の単位
// ---------------------------------------------------------------------------------------------

/// 時間の単位・精度を 10 のべき (秒) で表したもの (§3.14、§22.7)。`1ns` は `TimeExp(-9)`、`100ps` は `TimeExp(-10)`。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct TimeExp(pub i8);

impl TimeExp {
    /// 1 秒。
    pub const S: TimeExp = TimeExp(0);
    /// 1 ミリ秒。
    pub const MS: TimeExp = TimeExp(-3);
    /// 1 マイクロ秒。
    pub const US: TimeExp = TimeExp(-6);
    /// 1 ナノ秒。
    pub const NS: TimeExp = TimeExp(-9);
    /// 1 ピコ秒。
    pub const PS: TimeExp = TimeExp(-12);
    /// 1 フェムト秒。
    pub const FS: TimeExp = TimeExp(-15);

    /// `1s`、`10ns`、`100ps` の形の文字列 (`$printtimescale` や VCD の `$timescale` の表示用)。
    pub fn to_unit_string(self) -> String {
        let e = i32::from(self.0);
        // 単位は 10^(3k) (k = 0, -1, …, -5)。端数は 1/10/100。
        let k = e.div_euclid(3);
        let mul = 10u32.pow(e.rem_euclid(3) as u32);
        let unit = match k {
            0 => "s",
            -1 => "ms",
            -2 => "us",
            -3 => "ns",
            -4 => "ps",
            -5 => "fs",
            _ => return format!("1e{e}s"),
        };
        format!("{mul}{unit}")
    }
}

/// `` `timescale`` の値 (§22.7)。精度は単位以下 (`precision <= unit`)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Timescale {
    /// 時間の単位。
    pub unit: TimeExp,
    /// 精度。
    pub precision: TimeExp,
}

// ---------------------------------------------------------------------------------------------
// 設計全体
// ---------------------------------------------------------------------------------------------

/// MIR の設計全体 (plan.md §5.1)。
#[derive(Clone, Debug)]
pub struct MirDesign {
    /// 信号とサブルーチンの static 変数の `WordArena` の配置。
    pub layout: ArenaLayout,
    /// 実体の信号 (ポートコラプスの後)。
    pub signals: IndexVec<SignalId, SignalInfo>,
    /// 特殊化。
    pub specs: IndexVec<MirSpecId, SpecInfo>,
    /// インスタンス (ELAB の前順)。
    pub insts: IndexVec<InstId, InstInfo>,
    /// `InstInfo.slots` が範囲を指す: (inst, [`LocalSigId`]) → 実体。
    pub inst_slots: Vec<SlotEntry>,
    /// `InstInfo.refs` が範囲を指す: (inst, [`InstRefId`]) → 相手のインスタンス。
    pub inst_refs: Vec<InstId>,
    /// プロセスの本体 (特殊化ごと)。
    pub procs: IndexVec<ProcId, Proc>,
    /// プロセスの実体。§6.5 規則 1 の順に並べる。fork の子 ([`ProcKind::ForkChild`]) は含まない。
    pub proc_insts: IndexVec<ProcInstId, ProcInst>,
    /// 関数・タスク・合成関数の本体 (特殊化ごと)。
    pub funcs: IndexVec<FuncId, Func>,
    /// 感度リスト ([`LocalSigId`] で書く。使う本体の特殊化の番号)。
    pub sens: IndexVec<SensId, SensList>,
    /// 信号 → 静的な感度で起こすプロセスの実体 (連続代入・ポート接続)。`ProcInstId` 順。
    pub static_sens: StaticSensTable,
    /// 定数。
    pub consts: ConstPool,
    /// 事前に解析した書式。
    pub formats: IndexVec<FmtId, FormatSpec>,
    /// 特殊化の中の相対スコープ。
    pub scopes: IndexVec<MirScopeId, ScopeInfo>,
    /// ドライバ (§5.6)。
    pub drivers: IndexVec<DriverId, DriverInfo>,
    /// 時刻 0 の前の初期化 (§5.5)。この順に実行する。
    pub init: Vec<InitAction>,
    /// 全体の精度 (全モジュールの精度の最小、§3.14)。時刻 1 の長さ。
    pub time_precision: TimeExp,
    /// 命令 → ソースの位置。
    pub debug: DebugInfo,
    /// ネットの表 (解決単位・ドライバの枠・ゲート・スイッチ網。インスタンスごとの実体。plan M2 §4.1、
    /// M2-T3a)。単位を作らない設計 (M1 の設計すべて) では空。
    pub nets: NetTable,
}

impl MirDesign {
    /// インスタンス `inst` の局所番号 `s` の実体 (`inst_slots[insts[inst].slots.start + s]`、§5.1)。
    ///
    /// # Panics
    /// 範囲外のとき (検証器を通った MIR では起きない)。
    #[inline]
    pub fn slot(&self, inst: InstId, s: LocalSigId) -> SlotEntry {
        let r = &self.insts[inst].slots;
        debug_assert!(s.as_u32() < r.end - r.start);
        self.inst_slots[(r.start + s.as_u32()) as usize]
    }

    /// インスタンス `inst` の中の下向き参照 `r` の相手のインスタンス。
    #[inline]
    pub fn inst_ref(&self, inst: InstId, r: InstRefId) -> InstId {
        let rr = &self.insts[inst].refs;
        debug_assert!(r.as_u32() < rr.end - rr.start);
        self.inst_refs[(rr.start + r.as_u32()) as usize]
    }

    /// インスタンス `inst` から見た参照 `t` の相手のインスタンス ([`InstTarget::Same`] なら `inst`)。
    #[inline]
    pub fn resolve_inst(&self, inst: InstId, t: InstTarget) -> InstId {
        match t {
            InstTarget::Same => inst,
            InstTarget::Hier(r) => self.inst_ref(inst, r),
        }
    }

    /// コードの本体。
    pub fn body(&self, c: CodeRef) -> &Body {
        match c {
            CodeRef::Proc(p) => &self.procs[p].body,
            CodeRef::Func(f) => &self.funcs[f].body,
        }
    }

    /// コードの特殊化。
    pub fn code_spec(&self, c: CodeRef) -> MirSpecId {
        match c {
            CodeRef::Proc(p) => self.procs[p].spec,
            CodeRef::Func(f) => self.funcs[f].spec,
        }
    }
}

/// 特殊化 (モジュール × パラメータ値) の情報。
#[derive(Clone, Debug)]
pub struct SpecInfo {
    /// モジュール名。
    pub name: Symbol,
    /// 局所番号の数 (§5.1 の番号付け規則)。
    pub n_slots: u32,
    /// 下向き参照の数。
    pub n_refs: u32,
    /// この特殊化のプロセスの本体。
    pub procs: Vec<ProcId>,
    /// この特殊化の関数・タスク (合成関数を含む)。
    pub funcs: Vec<FuncId>,
    /// この特殊化の時間の単位と精度 (遅延の換算に使う)。
    pub timescale: Timescale,
    /// 最上位のスコープ (モジュール自身。`%m` ではインスタンスの階層名になる)。
    pub root_scope: MirScopeId,
    /// 上書き (`force`/`assign`) の位置 (plan M2 §5.1、R-8)。**特殊化ごと**の表で、本体の命令
    /// ([`Inst::Force`] 等) はこの番号で指す。runtime の状態の鍵は `(InstId, OverrideSiteId)`。
    pub overrides: IndexVec<OverrideSiteId, OverrideSite>,
}

/// 上書きの種類 (§10.6)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum OverrideKind {
    /// `force`/`release` (§10.6.2 推定)。対象は変数全体、ネット、ネットの定数のビット・部分選択、
    /// ネットの配列の定数の要素、それらの連結。
    Force,
    /// 手続きの `assign`/`deassign` (§10.6.1 推定)。対象は変数全体とその連結 (選択は不可)。
    Assign,
}

/// 上書きの位置 1 個 (plan M2 §5.1、R-8)。`force`/`assign` の文ごと (と、`release`/`deassign` の文ごと)
/// に 1 個。特殊化ごとの表 [`SpecInfo::overrides`] に置く。
///
/// - `targets` は局所番号 + 定数の選択だけ (動的な添字は無い。`Sel.elem` の添字は `args` の範囲を指し、
///   [`Operand::Const`] だけ)。連結の左辺は先頭が最上位。対象の信号は各インスタンスの `inst_slots` で
///   引いたもので、`StoreKind::Overridable` (mirgen が付ける)。
/// - `release`/`deassign` の文の位置は `body: None`・`sens: None` で、`targets` が解除する対象。
/// - `force`/`assign` の右辺が信号を読まない (定数だけ) なら `body: None`・`sens: None` (m-18)。
///   読むなら `body` は [`ProcKind::Override`] の本体 (entry: `WaitEvent(sens)` → 右辺を評価 →
///   [`Inst::OverrideWrite`] → entry へ) で、`sens` は右辺の感度。
#[derive(Clone, Debug, PartialEq)]
pub struct OverrideSite {
    /// 種類。
    pub kind: OverrideKind,
    /// 対象 (連結の要素の順。先頭が最上位)。
    pub targets: Vec<SigPlace>,
    /// `targets` の `Sel.elem` が指す添字の列 (定数だけ)。plan M2 §5.1 の `OverrideSite` に無い欄
    /// (M2-T3a で追加): 位置は本体の外にあり [`Body::args`] を使えないため。
    pub args: Vec<Operand>,
    /// 右辺の追従の本体 ([`ProcKind::Override`])。
    pub body: Option<ProcId>,
    /// 追従の本体が待つ右辺の感度 (`body` と同時に `Some`)。
    pub sens: Option<SensId>,
    /// 位置。
    pub span: Span,
}

/// インスタンスの情報。
#[derive(Clone, Debug)]
pub struct InstInfo {
    /// 特殊化。
    pub spec: MirSpecId,
    /// 親 (最上位は `None`)。
    pub parent: Option<InstId>,
    /// 階層名 (`tb.dut`)。
    pub hier_name: Symbol,
    /// `inst_slots` の範囲 (長さ = `specs[spec].n_slots`)。
    pub slots: Range<u32>,
    /// `inst_refs` の範囲 (長さ = `specs[spec].n_refs`)。
    pub refs: Range<u32>,
}

/// (inst, 局所番号) の実体。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SlotEntry {
    /// 実体の信号。
    pub sig: SignalId,
    /// `signals[sig].storage.off` の写し (引く回数を 1 回にする)。
    pub off: WordOffset,
}

/// プロセスの実体 = (本体, インスタンス)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ProcInst {
    /// 本体。
    pub proc: ProcId,
    /// インスタンス。
    pub inst: InstId,
}

/// 信号の種類。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SignalKind {
    /// 変数 (`reg`、`integer`、`real` 等)。
    Var,
    /// ネット (`wire`)。
    Net,
    /// 名前付きイベント (§15.5)。
    Event,
    /// static なサブルーチンの引数・戻り値・局所変数 (§5.3)。
    SubrStatic,
    /// ドライバの枠 (plan M2 §4.1。駆動するビットの範囲の幅の隠れた信号)。`store` は
    /// [`StoreKind::DriverSlot`]。VCD には出さない (M2-T14b)。
    DriverSlot,
    /// 隠れたネット (ゲートの入力の式などを受ける合成ネット。plan M2 §4.10)。ネットとして扱い、
    /// VCD には出さない (M2-T14b)。
    Hidden,
}

/// 実体の信号の情報。
#[derive(Clone, Debug)]
pub struct SignalInfo {
    /// 宣言の名前。
    pub name: Symbol,
    /// 宣言したインスタンス (ポートコラプスでは親の側)。
    pub inst: InstId,
    /// 宣言したスコープ。
    pub scope: MirScopeId,
    /// 種類。
    pub kind: SignalKind,
    /// 型 (配列なら要素の型)。
    pub ty: VType,
    /// 置き場所。
    pub storage: Storage,
    /// 宣言の位置。
    pub span: Span,
    /// ポートコラプスで統合した名前 (子のインスタンスと名前、子の宣言。§5.6)。
    pub aliases: Vec<SignalAlias>,
    /// この信号のドライバ。
    pub drivers: Vec<DriverId>,
    /// 宣言の情報 (VCD の `$var` の種類と範囲。§21.7.2.1、M1-T24)。`None` なら VCD は種類を
    /// [`SignalKind`] と型から推測し、範囲を出さない (手で組んだ MIR 用)。
    pub decl: Option<VarDecl>,
    /// 書き込みの扱い (plan M2 §4.1。M1 の信号は [`StoreKind::Plain`])。
    pub store: StoreKind,
    /// ネットの情報 (種別と単位で管理する範囲。plan M2 §4.1)。M1 の信号は `None`。
    pub net: Option<NetSigInfo>,
}

/// ポートコラプスで統合した子の側の名前 (plan.md §5.6)。VCD は子のスコープにこの名前で出す。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SignalAlias {
    /// 子のインスタンス。
    pub inst: InstId,
    /// 子の宣言の名前。
    pub name: Symbol,
    /// 子の宣言の情報 (VCD は子の宣言どおりに `$var` を出す。Icarus と同じ。M1-T24)。`None` は推測。
    pub decl: Option<VarDecl>,
}

/// 宣言の情報 (VCD の `$var` に出すもの。IEEE 1800-2023 §21.7.2.1、M1-T24)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct VarDecl {
    /// VCD の変数の種類 (`var_type`)。
    pub var_type: VcdVarType,
    /// packed の宣言の範囲 `[msb:lsb]` (宣言に書いたとおりの値。`reg [0:7]` なら `(0, 7)`)。スカラ・実数・
    /// イベントは `None` (`$var` に範囲を出さない)。`Some` なら `|msb - lsb| + 1` は型の幅と同じ
    /// (検証器が確かめる)。
    pub range: Option<(i64, i64)>,
}

/// VCD の変数の種類 (§21.7.2.1 の `var_type`)。SystemVerilog の型 (`logic`、`bit`、`int` 等) をどれに
/// 写すかは mirgen が決める (VCD の規格の種類だけを出す)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum VcdVarType {
    /// `event`。
    Event,
    /// `integer`。
    Integer,
    /// `parameter`。
    Parameter,
    /// `real`。
    Real,
    /// `realtime`。
    Realtime,
    /// `reg`。
    Reg,
    /// `supply0`。
    Supply0,
    /// `supply1`。
    Supply1,
    /// `time`。
    Time,
    /// `tri`。
    Tri,
    /// `triand`。
    Triand,
    /// `trior`。
    Trior,
    /// `trireg`。
    Trireg,
    /// `tri0`。
    Tri0,
    /// `tri1`。
    Tri1,
    /// `wand`。
    Wand,
    /// `wire`。
    Wire,
    /// `wor`。
    Wor,
}

impl VcdVarType {
    /// `$var` に書く名前 (§21.7.2.1)。
    pub const fn name(self) -> &'static str {
        match self {
            VcdVarType::Event => "event",
            VcdVarType::Integer => "integer",
            VcdVarType::Parameter => "parameter",
            VcdVarType::Real => "real",
            VcdVarType::Realtime => "realtime",
            VcdVarType::Reg => "reg",
            VcdVarType::Supply0 => "supply0",
            VcdVarType::Supply1 => "supply1",
            VcdVarType::Time => "time",
            VcdVarType::Tri => "tri",
            VcdVarType::Triand => "triand",
            VcdVarType::Trior => "trior",
            VcdVarType::Trireg => "trireg",
            VcdVarType::Tri0 => "tri0",
            VcdVarType::Tri1 => "tri1",
            VcdVarType::Wand => "wand",
            VcdVarType::Wire => "wire",
            VcdVarType::Wor => "wor",
        }
    }
}

impl VarDecl {
    /// 範囲の幅 (`|msb - lsb| + 1`)。範囲が無ければ `None`。
    pub fn range_width(&self) -> Option<u64> {
        self.range.map(|(m, l)| m.abs_diff(l).saturating_add(1))
    }
}

/// 信号の置き場所 (plan.md §5.3)。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Storage {
    /// アリーナの中の先頭のワードオフセット。
    pub off: WordOffset,
    /// unpacked 配列なら配置。
    pub array: Option<ArrayLayout>,
}

/// 静的な感度の表: [`SignalId`] → [`ProcInstId`] の列 (CSR 形式。各列は `ProcInstId` 順)。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct StaticSensTable {
    /// `starts[s]..starts[s+1]` が信号 `s` の範囲 (長さ = 信号の数 + 1。空の表は長さ 0 でもよい)。
    pub starts: Vec<u32>,
    /// プロセスの実体。
    pub procs: Vec<ProcInstId>,
}

impl StaticSensTable {
    /// 信号ごとのリストから作る (各リストは並べ替えて重複を除く)。
    pub fn from_lists(lists: &IndexVec<SignalId, Vec<ProcInstId>>) -> Self {
        let mut starts = Vec::with_capacity(lists.len() + 1);
        let mut procs = Vec::new();
        starts.push(0);
        for l in lists.iter() {
            let mut l = l.clone();
            l.sort_unstable();
            l.dedup();
            procs.extend_from_slice(&l);
            starts.push(procs.len() as u32);
        }
        StaticSensTable { starts, procs }
    }

    /// 信号 `s` で起こすプロセスの実体 (`ProcInstId` 順)。表に無ければ空。
    pub fn get(&self, s: SignalId) -> &[ProcInstId] {
        let i = s.as_u32() as usize;
        if i + 1 >= self.starts.len() {
            return &[];
        }
        &self.procs[self.starts[i] as usize..self.starts[i + 1] as usize]
    }
}

/// スコープの種類。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ScopeKind {
    /// モジュール (特殊化の最上位)。
    Module,
    /// 名前付きブロック (`begin : name`、`fork : name`)。
    Block,
    /// 関数。
    Function,
    /// タスク。
    Task,
}

/// 特殊化の中の相対スコープ (`%m` の表示に使う。§5.1、§21.2.1.6)。
#[derive(Clone, Debug)]
pub struct ScopeInfo {
    /// 特殊化。
    pub spec: MirSpecId,
    /// 外側のスコープ (モジュールのスコープは `None`)。
    pub parent: Option<MirScopeId>,
    /// 名前 (モジュールのスコープは `None`。`%m` ではインスタンスの階層名を使う)。
    pub name: Option<Symbol>,
    /// 種類。
    pub kind: ScopeKind,
}

/// ドライバの種類 (§5.6)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DriverKind {
    /// 連続代入。
    ContAssign,
    /// ポート接続。
    PortConn,
    /// 手続きの書き込み元のプロセス。
    Proc,
}

/// ドライバ (§5.6)。
#[derive(Clone, Debug)]
pub struct DriverInfo {
    /// 駆動する信号。
    pub target: SignalId,
    /// 種類。
    pub kind: DriverKind,
    /// 駆動するプロセスの実体 (あれば)。
    pub proc: Option<ProcInstId>,
    /// 位置。
    pub span: Span,
}

/// 既定の初期値の種類 (§5.3)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum InitFill {
    /// 全ビット X (4 値の変数)。
    X,
    /// 全ビット Z (ドライバの無いネット)。
    Z,
    /// 0 (2 値、実数の 0.0、イベントの世代 0)。アリーナは 0 で始まるので通常は不要。
    Zero,
}

/// 時刻 0 の前の初期化 (§5.5)。**変化事象を起こさない** (R-26)。
#[derive(Clone, Debug)]
pub enum InitAction {
    /// 信号全体 (配列なら全要素) を既定の初期値にする (§5.5 手順 1)。
    Fill {
        /// 信号。
        sig: SignalId,
        /// 値。
        value: InitFill,
    },
    /// 変数宣言の定数の初期化子 (§5.5 手順 2、§6.8)。定数の型は信号の要素の型と同じ形。
    /// `elem` が `Some` なら配列のその通し番号の要素だけ ([`ArrayLayout::elem_offset_linear`])。
    Const {
        /// 信号。
        sig: SignalId,
        /// 配列の要素の通し番号。
        elem: Option<u64>,
        /// 値。
        value: ConstRef,
    },
    /// 定数でない初期化子: 関数 ([`FuncKind::Function`]、引数なし) を `inst` で中断なしに実行する。
    /// 本体の中の書き込みも変化事象を起こさない (runtime の初期化モード)。
    Run {
        /// 関数。
        func: FuncId,
        /// インスタンス。
        inst: InstId,
    },
}

/// 命令の位置 (デバッグ情報のキー)。`index == insts.len()` は終端命令。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct InstLoc {
    /// 本体。
    pub code: CodeRef,
    /// ブロック。
    pub block: BlockId,
    /// ブロックの中の命令の番号 (`insts.len()` なら終端命令)。
    pub index: u32,
}

/// 命令 → ソースの位置の表 (決定的な順の `BTreeMap`)。
#[derive(Clone, Debug, Default)]
pub struct DebugInfo {
    /// 命令の位置 → ソースの位置。
    pub spans: BTreeMap<InstLoc, Span>,
}

impl DebugInfo {
    /// 命令の位置。無ければ `None`。
    pub fn span(&self, loc: InstLoc) -> Option<Span> {
        self.spans.get(&loc).copied()
    }
}

// ---------------------------------------------------------------------------------------------
// プロセスと関数
// ---------------------------------------------------------------------------------------------

/// 本体を持つコードへの参照。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum CodeRef {
    /// プロセスの本体。
    Proc(ProcId),
    /// 関数・タスク・合成関数の本体。
    Func(FuncId),
}

/// プロセスの本体 (§5.2)。
#[derive(Clone, Debug)]
pub struct Proc {
    /// 種類。
    pub kind: ProcKind,
    /// 特殊化。
    pub spec: MirSpecId,
    /// スコープ (`%m` 用)。
    pub scope: MirScopeId,
    /// 本体。
    pub body: Body,
    /// 位置。
    pub span: Span,
}

/// プロセスの種類 (§5.2)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ProcKind {
    /// `initial` (§9.2.1)。
    Initial,
    /// `always` (§9.2.2)。
    Always,
    /// 連続代入 (§10.3)。静的な感度で起こされ、本体は右辺を評価して `Store` し `WaitStatic` に達する。
    ContAssign {
        /// 静的な感度。
        sens: SensId,
    },
    /// ポートコラプスできない接続 (§5.6、§23.3.3)。
    PortConn {
        /// 静的な感度。
        sens: SensId,
    },
    /// fork の子 (§9.3.2)。親のフレームを env として参照する (Q-2)。
    ForkChild {
        /// 親 (この子を `Fork` で起動する本体)。
        parent: CodeRef,
    },
    /// `force`/`assign` の右辺の追従 (plan M2 §5.1)。`Inst::Force`/`Inst::ProcAssign` が切り離したスレッドと
    /// して起動する (時刻 0 には起動しない)。entry: `WaitEvent(site.sens)` → 右辺を評価 →
    /// [`Inst::OverrideWrite`] → entry へ。
    Override {
        /// 上書きの位置 (この本体の特殊化の [`SpecInfo::overrides`] の番号)。
        site: OverrideSiteId,
    },
}

/// サブルーチンの寿命 (§13.3.1, §13.4.2)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Lifetime {
    /// static: 引数・戻り値・局所変数は `SubrStatic` の信号。
    Static,
    /// automatic: 引数・局所変数はフレーム。
    Automatic,
}

/// 引数の方向 (§13.3、§13.4)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ParamDir {
    /// `input`。
    Input,
    /// `output`。
    Output,
    /// `inout`。
    Inout,
}

impl ParamDir {
    /// 呼び出し時に値を渡すか (`input`/`inout`)。
    pub const fn passes_in(self) -> bool {
        matches!(self, ParamDir::Input | ParamDir::Inout)
    }

    /// 戻るときに値を書き戻すか (`output`/`inout`)。
    pub const fn passes_out(self) -> bool {
        matches!(self, ParamDir::Output | ParamDir::Inout)
    }
}

/// 引数・戻り値の置き場所。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ParamPlace {
    /// static のサブルーチン: `SubrStatic` の信号 (関数の特殊化の局所番号)。
    Static(LocalSigId),
    /// automatic のサブルーチン: 呼び出し先のフレームの automatic 変数。
    Auto(AutoId),
}

/// 引数の情報。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ParamInfo {
    /// 名前。
    pub name: Symbol,
    /// 方向。
    pub dir: ParamDir,
    /// 型。
    pub ty: VType,
    /// 置き場所。
    pub place: ParamPlace,
}

/// 関数・タスク・合成関数 (§5.2)。
#[derive(Clone, Debug)]
pub struct Func {
    /// 種類。
    pub kind: FuncKind,
    /// 特殊化。
    pub spec: MirSpecId,
    /// スコープ (`%m` 用)。
    pub scope: MirScopeId,
    /// 本体。
    pub body: Body,
    /// 寿命。
    pub lifetime: Lifetime,
    /// 引数 (宣言の順)。
    pub params: Vec<ParamInfo>,
    /// 戻り値 (関数だけ。`void` やタスクは `None`)。
    pub ret: Option<(VType, ParamPlace)>,
    /// 位置。
    pub span: Span,
}

/// 関数の種類。
#[derive(Clone, Debug, PartialEq)]
pub enum FuncKind {
    /// 関数 (中断しない。§13.4)。
    Function,
    /// タスク (中断しうる。§13.3)。
    Task,
    /// `$strobe`/`$monitor` の呼び出し箇所ごとに合成する、引数を評価するだけの関数 (B-2)。
    /// 本体は引数を評価して temps に置き `Return` する。runtime が Postponed に `run_func` で呼ぶ。
    SysArgs {
        /// 元のシステムタスク (`$strobe` 系か `$monitor` 系)。
        sys: SysTaskId,
        /// 書式。必ず `Some` (検証器が確かめる。M1-T23)。
        fmt: Option<FmtId>,
        /// 引数の値の置き場所 (呼び出しの引数の順)。
        args: Vec<SysArgSlot>,
    },
}

/// 合成関数の引数 1 個 (B-2、N-20)。呼び出しの引数の順に並べる。
///
/// 式の値は本体が評価して一時値に置く ([`SysArgSlot::Val`])。文字列リテラル・スコープ・空の引数は
/// 評価しないので、合成関数の情報として直接持つ (M1-T23)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SysArgSlot {
    /// 式の値。
    Val {
        /// 値を置く一時値。
        temp: TempId,
        /// 型。
        ty: VType,
        /// `$monitor` の比較に含めるか (`$time`/`$stime`/`$realtime` の引数は `false`。mirgen が決める)。
        compare: bool,
    },
    /// 文字列リテラル (合成関数の本体の [`Body::strs`] の範囲。エスケープ処理済み)。
    Str(StrRange),
    /// スコープ (`$strobe(m)` の `m` がモジュールのインスタンスの名前のとき等。§21.2.1.6)。
    /// インスタンスは合成関数を実行するインスタンス (`$strobe` を呼んだインスタンス) から引く。
    Scope(ScopeRef),
    /// 空の引数 (`$strobe(a,,b)`。§21.2.1)。
    Empty,
    /// 強度付きで読む場所 (`%v` の引数。§21.2.1.5 推定、plan M2 §3.7・§7、R-3)。ネットの名前・定数の選択
    /// (階層名を含む)。書式の `%v` に対応する位置にだけ置く (検証器が確かめる)。`$monitor` の比較には
    /// 含めない (4 値の値を比べる。Q-2、V-116)。`Sel.elem` の添字は合成関数の本体の [`Body::args`] の
    /// [`Operand::Const`] だけ。
    StrengthOf {
        /// 場所 (合成関数の特殊化の局所番号)。
        place: SigPlace,
    },
}

impl SysArgSlot {
    /// 値の引数なら (一時値, 型, 比較に含めるか)。
    pub fn as_val(&self) -> Option<(TempId, VType, bool)> {
        match *self {
            SysArgSlot::Val { temp, ty, compare } => Some((temp, ty, compare)),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 本体
// ---------------------------------------------------------------------------------------------

/// 本体 (プロセス・関数ごとに 1 つ。§5.2)。
#[derive(Clone, Debug)]
pub struct Body {
    /// 基本ブロック。
    pub blocks: IndexVec<BlockId, Block>,
    /// 入口。
    pub entry: BlockId,
    /// 一時値 (フレームの中)。
    pub temps: IndexVec<TempId, TempInfo>,
    /// automatic 変数 (フレームの中)。
    pub autos: IndexVec<AutoId, AutoInfo>,
    /// フレームの大きさと区分 (§5.4)。
    pub frame: FrameLayout,
    /// `Op`・`Call`・選択の添字の引数の列 (命令は [`ArgRange`] で指す)。
    pub args: Vec<Operand>,
    /// `SysTask`・`SysFunc` の引数の列 (命令は [`SysArgRange`] で指す。M1-T23)。
    pub sys_args: Vec<SysArg>,
    /// 文字列リテラルのバイト列 (エスケープ処理済み。[`SysArg::Str`]・[`SysArgSlot::Str`] が [`StrRange`] で指す)。
    pub strs: Vec<u8>,
}

/// 一時値の情報。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct TempInfo {
    /// 型。
    pub ty: VType,
    /// フレームの中のワードオフセット (ヘッダを含めた先頭から)。
    pub off: u32,
}

/// automatic 変数の情報。初期値は型で決まる (4 値は X、2 値と実数は 0。§6.21、§5.4)。
#[derive(Clone, Debug)]
pub struct AutoInfo {
    /// 名前 (引数・局所変数。名前の無いものは `None`)。
    pub name: Option<Symbol>,
    /// 型 (配列なら要素の型)。
    pub ty: VType,
    /// フレームの中のワードオフセット。
    pub off: u32,
    /// unpacked 配列なら配置 (`ArrayLayout::elem_offset` の `base` はフレームの中のオフセット)。
    pub array: Option<ArrayLayout>,
}

/// 基本ブロック。
#[derive(Clone, Debug)]
pub struct Block {
    /// 命令。
    pub insts: Vec<Inst>,
    /// 終端命令。
    pub term: Terminator,
}

/// `Body::args` の範囲 `[start, start + len)`。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct ArgRange {
    /// 先頭。
    pub start: u32,
    /// 個数。
    pub len: u32,
}

impl ArgRange {
    /// 空の範囲。
    pub const EMPTY: ArgRange = ArgRange { start: 0, len: 0 };

    /// 範囲を作る。
    pub const fn new(start: u32, len: u32) -> Self {
        ArgRange { start, len }
    }

    /// `args` の中の範囲。範囲外なら `None`。
    pub fn get<'a>(&self, args: &'a [Operand]) -> Option<&'a [Operand]> {
        let s = self.start as usize;
        args.get(s..s.checked_add(self.len as usize)?)
    }

    /// `args` の中の範囲。
    ///
    /// # Panics
    /// 範囲外のとき (検証器を通った MIR では起きない)。
    pub fn slice<'a>(&self, args: &'a [Operand]) -> &'a [Operand] {
        let s = self.start as usize;
        &args[s..s + self.len as usize]
    }
}

/// `Body::sys_args` の範囲 `[start, start + len)` (M1-T23)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct SysArgRange {
    /// 先頭。
    pub start: u32,
    /// 個数。
    pub len: u32,
}

impl SysArgRange {
    /// 空の範囲。
    pub const EMPTY: SysArgRange = SysArgRange { start: 0, len: 0 };

    /// 範囲を作る。
    pub const fn new(start: u32, len: u32) -> Self {
        SysArgRange { start, len }
    }

    /// `args` の中の範囲。範囲外なら `None`。
    pub fn get<'a>(&self, args: &'a [SysArg]) -> Option<&'a [SysArg]> {
        let s = self.start as usize;
        args.get(s..s.checked_add(self.len as usize)?)
    }

    /// `args` の中の範囲。
    ///
    /// # Panics
    /// 範囲外のとき (検証器を通った MIR では起きない)。
    pub fn slice<'a>(&self, args: &'a [SysArg]) -> &'a [SysArg] {
        let s = self.start as usize;
        &args[s..s + self.len as usize]
    }
}

/// `Body::strs` の範囲 `[start, start + len)` (文字列リテラル 1 個。M1-T23)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct StrRange {
    /// 先頭。
    pub start: u32,
    /// バイト数。
    pub len: u32,
}

impl StrRange {
    /// 範囲を作る。
    pub const fn new(start: u32, len: u32) -> Self {
        StrRange { start, len }
    }

    /// `strs` の中のバイト列。範囲外なら `None`。
    pub fn get<'a>(&self, strs: &'a [u8]) -> Option<&'a [u8]> {
        let s = self.start as usize;
        strs.get(s..s.checked_add(self.len as usize)?)
    }
}

/// システムタスク・関数の引数 1 個 (`Inst::SysTask`/`Inst::SysFunc`。M1-T23)。
///
/// 引数の位置ごとの種類はシステムタスクの表 ([`crate::systask::ArgRule::dir_of`]) で決まり、検証器が
/// 確かめる: [`SysArg::Out`] は書き戻しの引数 ([`crate::systask::ArgDir::Out`]) の位置にだけ、
/// [`SysArg::Mem`] はメモリの引数 ([`crate::systask::ArgDir::Mem`]) の位置にだけ置き、その位置には
/// 必ずそれを置く。スコープまたは信号の引数 ([`crate::systask::ArgDir::Ref`]) の位置には
/// [`SysArg::Scope`] か [`SysArg::Sig`] を置く (M1-T24)。
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SysArg {
    /// 式の値 (入力の引数)。unpacked 配列全体の参照は no-op のタスクの引数だけに許す。
    Val(Operand),
    /// 文字列リテラル ([`Body::strs`] の範囲。エスケープ処理済み)。書式として解析したものも、値として
    /// 使うもの (`$display("%s", "abc")`、`$readmemh` のファイル名) も同じ。
    Str(StrRange),
    /// スコープ (`%m` 以外でスコープを指す引数: `$printtimescale(top.u)`、`$dumpvars(1, top)` 等)。
    /// インスタンスの参照付き (M1-T24)。
    Scope(ScopeRef),
    /// 信号そのもの (`$dumpvars(1, top.clk)` の信号の引数。§21.7.1.2、M1-T24)。値を読まない。
    /// スコープまたは信号の引数 ([`crate::systask::ArgDir::Ref`]) の位置と no-op のタスクにだけ置く。
    Sig(SigRef),
    /// 空の引数 (`$display(a,,b)`。§21.2.1)。
    Empty,
    /// 書き戻しの引数 (`$swrite`/`$sformat` の出力先 (§21.3.3)、`$random(seed)` の seed (§20.15.1。inout)、
    /// `$value$plusargs` の変数 (§21.6))。backend は今の値を作業領域に読み、runtime が書いたら書き戻す。
    /// 動的な添字は呼び出しの時点で評価する。
    Out(Place),
    /// メモリ (unpacked 配列の信号) 全体 (`$readmemh`/`$readmemb` の第 2 引数。§21.4)。runtime が要素を書く。
    Mem(LocalSigId),
    /// 強度付きで読む場所 (`%v` の引数。§21.2.1.5 推定、plan M2 §3.7・§7、R-3)。ネットの名前・定数の選択
    /// (階層名を含む)。書式の `%v` に対応する位置にだけ置く (検証器が確かめる)。添字は
    /// [`Operand::Const`] だけ、ビットの選択は静的。runtime には
    /// `SysArgValue::Strength { sig, elem, bit_lo, width }` で渡す (M2-T16a)。
    StrengthOf {
        /// 場所。
        place: SigPlace,
    },
}

/// スコープの引数 (M1-T24): インスタンス `inst` (本体を実行しているインスタンスからの相対) の中の、
/// 特殊化の中のスコープ `scope`。`scope` は相手のインスタンスの特殊化のスコープ (検証器が確かめる)。
/// モジュールのインスタンスそのものは、その特殊化の最上位のスコープ ([`SpecInfo::root_scope`])。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ScopeRef {
    /// インスタンス。
    pub inst: InstTarget,
    /// 相手の特殊化の中のスコープ。
    pub scope: MirScopeId,
}

impl ScopeRef {
    /// 自分のインスタンスの中のスコープ。
    pub const fn same(scope: MirScopeId) -> Self {
        ScopeRef {
            inst: InstTarget::Same,
            scope,
        }
    }
}

/// 信号の引数 (M1-T24): インスタンス `inst` (本体を実行しているインスタンスからの相対) の局所番号
/// `slot` の信号。`slot` は**相手のインスタンスの特殊化の**局所番号 (`inst_slots` を相手のインスタンスで
/// 引く)。選択は持たない (信号全体)。VCD はこの (インスタンス, 信号) から、相手のインスタンスでの名前
/// (宣言またはポートコラプスの別名) を決める。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SigRef {
    /// インスタンス。
    pub inst: InstTarget,
    /// 相手の特殊化の中の局所番号。
    pub slot: LocalSigId,
}

impl SigRef {
    /// 自分のインスタンスの信号。
    pub const fn same(slot: LocalSigId) -> Self {
        SigRef {
            inst: InstTarget::Same,
            slot,
        }
    }
}

/// 演算 ([`Inst::Op`]) の引数。3 個までは命令の中に、それより多ければ `Body::args` の範囲で持つ。
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SmallArgs {
    /// 引数なし。
    Zero,
    /// 1 個。
    One([Operand; 1]),
    /// 2 個。
    Two([Operand; 2]),
    /// 3 個。
    Three([Operand; 3]),
    /// `Body::args` の範囲。
    Range(ArgRange),
}

impl SmallArgs {
    /// 引数の列 (`args` は `Body::args`)。`Range` が範囲外なら `None`。
    pub fn get<'a>(&'a self, args: &'a [Operand]) -> Option<&'a [Operand]> {
        match self {
            SmallArgs::Zero => Some(&[]),
            SmallArgs::One(a) => Some(a),
            SmallArgs::Two(a) => Some(a),
            SmallArgs::Three(a) => Some(a),
            SmallArgs::Range(r) => r.get(args),
        }
    }

    /// 引数の列。
    ///
    /// # Panics
    /// `Range` が範囲外のとき。
    pub fn as_slice<'a>(&'a self, args: &'a [Operand]) -> &'a [Operand] {
        self.get(args)
            .expect("SmallArgs::as_slice: range out of bounds")
    }
}

/// オペランド (読み出し)。
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Operand {
    /// 定数。
    Const(ConstRef),
    /// 信号 (選択付き)。
    Sig(SigPlace),
    /// 一時値。
    Temp(TempId),
    /// automatic 変数 (選択付き)。
    Auto(AutoPlace),
}

/// 書き込み先。[`Place::Sig`] への書き込みは [`Inst::Store`] と同じ意味 (モジュールの doc を参照)。
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    /// 信号。
    Sig(SigPlace),
    /// 一時値。
    Temp(TempId),
    /// automatic 変数。
    Auto(AutoPlace),
}

/// 選択 (§11.5)。まず unpacked 配列の要素 (`elem`)、次にその値の packed のビット範囲 (`bits`)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Sel {
    /// unpacked 配列の要素の添字 (宣言の範囲の値、次元の順) の列。`Body::args` の範囲で、
    /// 各要素は整数の [`Operand::Const`] か [`Operand::Temp`]。`None` なら配列全体 (システムタスクの
    /// 引数だけ) またはスカラ。範囲外・X の添字は、読みは X (2 値は 0)、書きは無視 (§11.5.1、§7.4.6)。
    pub elem: Option<ArgRange>,
    /// packed のビット範囲。
    pub bits: BitSel,
}

impl Sel {
    /// 全体。
    pub const WHOLE: Sel = Sel {
        elem: None,
        bits: BitSel::All,
    };
}

/// packed のビット範囲 (§11.5.1)。ビット位置は宣言の範囲を正規化したもの (LSB = 0) で、mirgen が計算する。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum BitSel {
    /// 全体。
    #[default]
    All,
    /// 静的な範囲 `[lo, lo + width)`。範囲外の部分は X (2 値は 0) として読み、書きは無視。
    Const {
        /// 先頭のビット位置 (負や幅以上もありうる)。
        lo: i64,
        /// 幅 (1 以上)。
        width: u32,
    },
    /// 動的な範囲: 先頭のビット位置 = 一時値 `lo` の値 (整数。符号は一時値の型)。X なら全体が X。
    Dyn {
        /// 先頭のビット位置を持つ一時値。
        lo: TempId,
        /// 幅 (1 以上)。
        width: u32,
    },
}

/// 信号の場所。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SigPlace {
    /// 特殊化の中の局所番号。
    pub slot: LocalSigId,
    /// 選択。
    pub sel: Sel,
}

impl SigPlace {
    /// 全体。
    pub const fn whole(slot: LocalSigId) -> Self {
        SigPlace {
            slot,
            sel: Sel::WHOLE,
        }
    }
}

/// automatic 変数の場所。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct AutoPlace {
    /// env をたどる段数。0 = 自分のフレーム、1 = 親 (fork の子から見た親のフレーム) …。
    pub up: u8,
    /// その段の本体の automatic 変数。
    pub id: AutoId,
    /// 選択。
    pub sel: Sel,
}

/// 縮約演算 (§11.4.9)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ReduceOp {
    /// `&`。
    And,
    /// `~&`。
    Nand,
    /// `|`。
    Or,
    /// `~|`。
    Nor,
    /// `^`。
    Xor,
    /// `~^`、`^~`。
    Xnor,
}

/// エッジの条件 (§9.4.2)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum EdgeFilter {
    /// 任意の変化。
    Any,
    /// `posedge` (LSB の遷移)。
    Pos,
    /// `negedge` (LSB の遷移)。
    Neg,
}

/// 演算 ([`Inst::Op`])。整数の演算は M0 の svsim-logic のカーネル、実数の演算は `f64` で行う。
///
/// 型の規則 (検証器が確かめる。「同じ形」は [`VType::same_shape`] から 2/4 値の差を除いたもの):
/// 結果が 2 値の演算に 4 値のオペランドは渡せない (2 値化は [`MirOp::ToTwoState`] で明示する)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum MirOp {
    /// 写す (1 引数。結果と同じ形)。`$signed`/`$unsigned` (§11.7) もこれ。
    Copy,
    /// `~` (§11.4.8)。
    Not,
    /// 単項 `-` (§11.4.3)。整数か実数。
    Neg,
    /// `+` (§11.4.3)。
    Add,
    /// `-`。
    Sub,
    /// `*`。
    Mul,
    /// `/`。整数なら `signed` で符号付きの割り算 (§11.4.3)。
    Div {
        /// 符号付きか。
        signed: bool,
    },
    /// `%`。整数だけ。
    Rem {
        /// 符号付きか。
        signed: bool,
    },
    /// `**` (§11.4.3、表 11-4)。指数は自己決定 (任意の幅)。
    Pow {
        /// 底が符号付きか。
        base_signed: bool,
        /// 指数が符号付きか。
        exp_signed: bool,
    },
    /// `&`。
    And,
    /// `|`。
    Or,
    /// `^`。
    Xor,
    /// `~^`、`^~`。
    Xnor,
    /// `<<`、`<<<` (§11.4.10)。シフト量は自己決定。
    Shl,
    /// `>>`。
    Shr,
    /// `>>>`。`signed` なら算術シフト。
    Ashr {
        /// 符号付きか。
        signed: bool,
    },
    /// `==` (§11.4.5)。
    Eq,
    /// `!=`。
    Ne,
    /// `===`。
    CaseEq,
    /// `!==`。
    CaseNe,
    /// `<` (§11.4.4)。
    Lt {
        /// 符号付きで比べるか。
        signed: bool,
    },
    /// `<=`。
    Le {
        /// 符号付きで比べるか。
        signed: bool,
    },
    /// `>`。
    Gt {
        /// 符号付きで比べるか。
        signed: bool,
    },
    /// `>=`。
    Ge {
        /// 符号付きで比べるか。
        signed: bool,
    },
    /// `!` (§11.4.7)。
    LogNot,
    /// `&&` (両方を評価する形。短絡は MIR の分岐で表す。R-8)。
    LogAnd,
    /// `||`。
    LogOr,
    /// 真理値 (0/1/X の 1 ビット。§12.4)。
    Truth,
    /// 縮約 (§11.4.9)。
    Reduce(ReduceOp),
    /// `c ? t : f` (両方を評価した形。条件 X ならビットごとの合成。§11.4.11)。引数は `[c, t, f]`。
    Cond,
    /// 連結 `{a, b, …}` (§11.4.12)。先頭の引数が最上位。
    Concat,
    /// 複製 `{n{a}}` (§11.4.12.1)。
    Repl {
        /// 回数。
        count: u32,
    },
    /// 拡張 (`signed` なら符号拡張。§11.8.2)。
    Extend {
        /// 符号拡張か。
        signed: bool,
    },
    /// 切り詰め (下位を残す)。
    Truncate,
    /// 整数 → 実数 (§6.12.1)。
    ToReal {
        /// 符号付きとして変換するか。
        signed: bool,
    },
    /// 実数 → 整数 (四捨五入。§6.12.1)。
    RealToInt,
    /// 2 値 → 4 値。
    ToFourState,
    /// 4 値 → 2 値 (X/Z → 0。§6.11.2)。
    ToTwoState,
    /// `@(式)` の形 2 の一致判定 (§9.4.2、plan.md §5.2): 引数 `[old, new]`。`Any` は `!==`、
    /// `Pos`/`Neg` は LSB の遷移 (M0 `ops::edge`)。結果は 1 ビット 2 値。
    EdgeMatch(EdgeFilter),
}

/// 命令 (§5.2)。
#[derive(Clone, Debug, PartialEq)]
pub enum Inst {
    /// 演算。全オペランドの幅・符号・2/4 値は TExpr から写したもので、実行系は判断しない。
    Op {
        /// 書き込み先。
        dst: Place,
        /// 演算。
        op: MirOp,
        /// 引数。
        args: SmallArgs,
        /// 結果の型 (`dst` の型と同じ形)。
        ty: VType,
    },
    /// 信号への書き込み (変化の検出と待ち合わせの起動を伴う)。
    Store {
        /// 書き込み先。
        dst: SigPlace,
        /// 値 (`dst` と同じ形)。
        src: Operand,
        /// ドライバ。
        driver: Option<DriverId>,
    },
    /// ノンブロッキング代入の予約。値と dst の動的な添字はこの時点で評価済み (§10.4.2、R-27)。
    ScheduleNba {
        /// 書き込み先。
        dst: SigPlace,
        /// 値。
        src: Operand,
        /// 代入内遅延 (§9.4.5)。
        delay: Option<Operand>,
    },
    /// 名前付きイベントの起動 (§15.5.1)。
    Trigger {
        /// イベントの局所番号。
        ev: LocalSigId,
    },
    /// `$display` 等、その場で完結するシステムタスク (§6.4)。
    SysTask {
        /// タスク。
        id: SysTaskId,
        /// 書式。書式付きの引数を取るタスク (表示系、`$swrite`、`$sformat`) では必ず `Some`
        /// (検証器が確かめる)。例外は書式が文字列リテラルでない `$sformat` (§21.3.3。実行時に解析する) だけで、
        /// そのときは `None`。
        fmt: Option<FmtId>,
        /// 引数 ([`Body::sys_args`] の範囲)。
        args: SysArgRange,
    },
    /// システム関数 (`$time`、`$random` 等)。
    SysFunc {
        /// 関数。
        id: SysFuncId,
        /// 結果の書き込み先。
        dst: Place,
        /// 引数 ([`Body::sys_args`] の範囲)。
        args: SysArgRange,
    },
    /// `$strobe`: 合成関数を今のスロットの Postponed に予約する (B-2)。
    Strobe {
        /// 合成関数 ([`FuncKind::SysArgs`])。
        func: FuncId,
    },
    /// `$monitor`: 有効な `$monitor` を置き換える (B-2)。
    Monitor {
        /// 合成関数 ([`FuncKind::SysArgs`])。
        func: FuncId,
    },
    /// 遅延付きの駆動 (連続代入の遅延 `assign #d w = e;`。§10.3.3 推定、plan M2 §4.11・§5.4)。
    /// `ContAssign`/`PortConn` の本体だけに置く。`dst` は局所番号の規則 (5) の駆動の位置で、配列の要素の
    /// 選択を持たない (§4.3。配列のネットの要素はスロットの実体 `SlotEntry.off` が要素の先頭を指す)。
    /// 遅延の値はスコープの時間の単位の値 (整数か実数) で、interp が M1 の `Delay` と同じ換算をして
    /// runtime の `drive_delayed` に渡す (m-9)。`delay` は `[rise, fall, turnoff]` で、`#d` は
    /// `[Some(d), None, None]`、`#(r, f)` は `[Some(r), Some(f), None]`。
    DriveDelayed {
        /// 書き込み先 (規則 (5) の局所番号)。
        dst: SigPlace,
        /// 値 (`dst` と同じ形)。
        src: Operand,
        /// 遅延 `[rise, fall, turnoff]`。
        delay: [Option<Operand>; 3],
    },
    /// 駆動の位置の一部のビットへの書き込み (連続代入・ポート接続の部分選択の左辺。§10.3.2、plan M2 §4.3 の規則
    /// (5)、M2-T14a-slot)。`ContAssign`/`PortConn` の本体だけに置く。
    ///
    /// 本体は特殊化で共有するが、書き込み先のビットの位置はインスタンスごとに違う: ドライバの枠は駆動するビットの
    /// 範囲の幅しか持たないので先頭は 0、ネットに直接書くならネットの中の位置。書くビットは実体の
    /// `[lo, lo + width)` で、`lo` は [`crate::net::DriveTable`] を (インスタンス, `pos`) で引く。範囲は必ず実体に
    /// 収まり、枠ならちょうど枠の全体 (検証器が確かめる。範囲外のビットは mirgen が除いてある)。
    ///
    /// この局所番号は、ほかの命令では使わない (インスタンスごとに実体の幅が違ってよいため)。
    DrivePart {
        /// 駆動の位置 (規則 (5) の局所番号)。
        slot: LocalSigId,
        /// ビットの位置の番号。
        pos: DrivePosId,
        /// 書くビット数 (1 以上)。
        width: u32,
        /// 値 (幅 `width` の符号なし)。
        src: Operand,
        /// 連続代入の遅延 ([`Inst::DriveDelayed`] と同じ形)。
        delay: Option<[Option<Operand>; 3]>,
    },
    /// `force` (§10.6.2 推定、plan M2 §5.1)。右辺はこの場で評価済み (`src`。幅は対象の幅の和)。すぐに効き、
    /// 位置に追従の本体があれば切り離して起動する。
    Force {
        /// 上書きの位置 ([`OverrideKind::Force`])。
        site: OverrideSiteId,
        /// 値。
        src: Operand,
    },
    /// `release` (§10.6.2 推定)。
    Release {
        /// 上書きの位置 ([`OverrideKind::Force`]。対象が解除するビット)。
        site: OverrideSiteId,
    },
    /// 手続きの `assign` (§10.6.1 推定)。
    ProcAssign {
        /// 上書きの位置 ([`OverrideKind::Assign`])。
        site: OverrideSiteId,
        /// 値。
        src: Operand,
    },
    /// `deassign` (§10.6.1 推定)。
    Deassign {
        /// 上書きの位置 ([`OverrideKind::Assign`])。
        site: OverrideSiteId,
    },
    /// 追従の本体 ([`ProcKind::Override`]) が右辺の新しい値を対象に書く。その本体の中だけに置き、
    /// `site` は本体の `site` と同じ。
    OverrideWrite {
        /// 上書きの位置。
        site: OverrideSiteId,
        /// 値。
        src: Operand,
    },
}

/// `case` の種類 (§12.5)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum CaseKind {
    /// `case` (`===` で比べる)。
    Case,
    /// `casez` (Z と `?` を無視)。
    Casez,
    /// `casex` (X と Z を無視)。
    Casex,
}

/// 本体を実行しているインスタンスから見た、別の (または同じ) インスタンスへの参照 (§5.1)。
///
/// 呼び出し先 ([`Terminator::Call`]、[`CallTarget`]) と、システムタスクのスコープ・信号の引数
/// ([`ScopeRef`]、[`SigRef`]。M1-T24) が使う。`Hier(r)` はインスタンスごとの表 `inst_refs` を
/// [`MirDesign::inst_ref`] で引いて相手を決める。MIR の表現は任意の [`InstId`] を許すが、M1 の elab が
/// 作るのは下向きの階層参照 (と、呼び出したインスタンス自身の名前で始まる名前の自分自身。`Same` で表す) だけ
/// (上向き・他のトップからの参照は M2。plan.md §1.3、§4.5)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum InstTarget {
    /// 自分と同じインスタンス。
    Same,
    /// 階層の参照 (`tb.dut.drive(...)`、`$dumpvars(1, top.u1)`。§5.1)。
    Hier(InstRefId),
}

/// 呼び出し先のインスタンス ([`InstTarget`] と同じ。M1-T24 で共通にした)。
pub type CallTarget = InstTarget;

/// 終端命令 (§5.2)。
#[derive(Clone, Debug, PartialEq)]
pub enum Terminator {
    /// 無条件の分岐。
    Jump(BlockId),
    /// `cond` は 1 ビット。`unknown` が `None` なら X/Z は else (§12.4 の真理値)。
    /// `Some(b)` なら X/Z のとき `b` へ (`?:` と `&&`/`||` の X の扱い、R-8)。
    Branch {
        /// 条件 (1 ビット)。
        cond: Operand,
        /// 1 のとき。
        then_: BlockId,
        /// 0 (と `unknown` が `None` なら X/Z) のとき。
        else_: BlockId,
        /// X/Z のとき。
        unknown: Option<BlockId>,
    },
    /// `case` (§12.5)。項目は上から順に比べ、最初に一致した腕へ。どれも一致しなければ `default`。
    Switch {
        /// 種類。
        kind: CaseKind,
        /// 選択の式。
        sel: Operand,
        /// 腕 (項目の列と行き先)。項目は `sel` と同じ形。
        arms: Vec<(Vec<Operand>, BlockId)>,
        /// どれにも一致しないとき。
        default: BlockId,
    },
    /// 関数・タスクの呼び出し (R-7)。`args` は `input`/`inout` の引数を `params` の順に並べたもの。
    /// 戻ったら `ret` と `outs` (`output`/`inout` の引数の番号と書き戻し先) に値を書き、`next` から続ける。
    Call {
        /// 呼び出し先。
        func: FuncId,
        /// 呼び出し先のインスタンス。
        target: CallTarget,
        /// `input`/`inout` の引数 (`params` の順)。
        args: ArgRange,
        /// 戻り値の書き込み先。
        ret: Option<Place>,
        /// `output`/`inout` の書き戻し (`params` の番号、書き込み先)。動的な添字は呼び出し時に評価済み (N-16)。
        outs: Vec<(u32, Place)>,
        /// 戻った後のブロック。
        next: BlockId,
    },
    /// 関数・タスクから戻る。
    Return,
    /// 遅延 (§9.4.1)。`amount` はスコープの時間の単位の値 (整数か実数)。0 なら Inactive (R-14)。
    Delay {
        /// 遅延の値。
        amount: Operand,
        /// 再開ブロック。
        resume: BlockId,
    },
    /// `sens` のどれかの信号が (edge の条件を満たして) 変化したら起きる。
    WaitEvent {
        /// 感度リスト。
        sens: SensId,
        /// 再開ブロック。
        resume: BlockId,
    },
    /// 連続代入・ポート接続の終わり。静的な感度で起こされ、entry から再実行する。
    WaitStatic,
    /// §9.3.2。子 ([`ProcKind::ForkChild`]) を全部起動して中断し、全部終わったら `join` から続ける。
    Fork {
        /// 子 (ソースの順)。
        children: Vec<ProcId>,
        /// 合流後のブロック。
        join: BlockId,
    },
    /// プロセス (`initial`)・fork の子の終わり。
    Halt,
}

impl Terminator {
    /// 中断点か (`Delay`/`WaitEvent`/`WaitStatic`/`Fork`/`Halt`。`Call` はタスクのときだけ中断しうる)。
    pub fn is_suspend_point(&self) -> bool {
        matches!(
            self,
            Terminator::Delay { .. }
                | Terminator::WaitEvent { .. }
                | Terminator::WaitStatic
                | Terminator::Fork { .. }
                | Terminator::Halt
        )
    }

    /// 後続のブロック (決定的な順)。
    pub fn successors(&self) -> Vec<BlockId> {
        match self {
            Terminator::Jump(b) => vec![*b],
            Terminator::Branch {
                then_,
                else_,
                unknown,
                ..
            } => {
                let mut v = vec![*then_, *else_];
                v.extend(unknown);
                v
            }
            Terminator::Switch { arms, default, .. } => {
                let mut v: Vec<BlockId> = arms.iter().map(|(_, b)| *b).collect();
                v.push(*default);
                v
            }
            Terminator::Call { next, .. } => vec![*next],
            Terminator::Delay { resume, .. } | Terminator::WaitEvent { resume, .. } => {
                vec![*resume]
            }
            Terminator::Fork { join, .. } => vec![*join],
            Terminator::Return | Terminator::WaitStatic | Terminator::Halt => vec![],
        }
    }
}

/// 感度リスト (§9.4.2)。信号だけを待てる (N-2)。
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct SensList {
    /// 項目。
    pub items: Vec<SensItem>,
}

/// 感度リストの項目。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SensItem {
    /// 信号の局所番号。
    pub slot: LocalSigId,
    /// エッジの条件。
    pub edge: EdgeFilter,
}

#[cfg(test)]
mod tests {
    use super::*;
    use svsim_common::Idx;

    #[test]
    fn time_exp_unit_string() {
        assert_eq!(TimeExp::NS.to_unit_string(), "1ns");
        assert_eq!(TimeExp(-8).to_unit_string(), "10ns");
        assert_eq!(TimeExp(-10).to_unit_string(), "100ps");
        assert_eq!(TimeExp(2).to_unit_string(), "100s");
        assert_eq!(TimeExp::FS.to_unit_string(), "1fs");
    }

    #[test]
    fn static_sens_csr() {
        let mut l: IndexVec<SignalId, Vec<ProcInstId>> = IndexVec::new();
        l.push(vec![
            ProcInstId::new(3),
            ProcInstId::new(1),
            ProcInstId::new(3),
        ]);
        l.push(vec![]);
        let t = StaticSensTable::from_lists(&l);
        assert_eq!(
            t.get(SignalId::new(0)),
            &[ProcInstId::new(1), ProcInstId::new(3)]
        );
        assert!(t.get(SignalId::new(1)).is_empty());
        assert!(t.get(SignalId::new(7)).is_empty());
    }

    #[test]
    fn arg_range_and_small_args() {
        let ops = [Operand::Temp(TempId::new(0)), Operand::Temp(TempId::new(1))];
        assert_eq!(ArgRange::new(1, 1).get(&ops).unwrap().len(), 1);
        assert!(ArgRange::new(1, 2).get(&ops).is_none());
        let s = SmallArgs::Two([ops[0], ops[1]]);
        assert_eq!(s.as_slice(&[]).len(), 2);
        assert_eq!(SmallArgs::Range(ArgRange::new(0, 2)).as_slice(&ops), &ops);
    }

    #[test]
    fn sys_arg_and_str_ranges() {
        let a = [
            SysArg::Empty,
            SysArg::Scope(ScopeRef::same(MirScopeId::new(0))),
        ];
        assert_eq!(SysArgRange::new(1, 1).get(&a), Some(&a[1..]));
        assert!(SysArgRange::new(1, 2).get(&a).is_none());
        assert_eq!(SysArgRange::new(0, 2).slice(&a).len(), 2);
        assert!(SysArgRange::new(u32::MAX, 2).get(&a).is_none());
        let strs = b"hello.mem";
        assert_eq!(StrRange::new(6, 3).get(strs), Some(&b"mem"[..]));
        assert!(StrRange::new(6, 4).get(strs).is_none());
        let v = SysArgSlot::Val {
            temp: TempId::new(2),
            ty: VType::INTEGER,
            compare: false,
        };
        assert_eq!(v.as_val(), Some((TempId::new(2), VType::INTEGER, false)));
        assert_eq!(SysArgSlot::Empty.as_val(), None);
    }
}
