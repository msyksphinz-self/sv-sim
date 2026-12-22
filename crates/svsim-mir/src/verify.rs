//! MIR の検証器 (plan.md §5.7、M1-T14a)。
//!
//! mirgen が作ったすべての MIR に対してテストで走らせる (T14c)。検査項目:
//! - 表の整合: インスタンスの信号表 (`inst_slots`/`inst_refs`) の長さと範囲、`SlotEntry.off` の写し、
//!   特殊化・スコープ・プロセスの実体・静的な感度・ドライバ・初期化の参照の範囲 ([`VerifyErrorKind::Structure`]、
//!   [`VerifyErrorKind::OutOfRange`])。
//! - 静的な感度の表が、感度リストと本体から作り直した表と同じ (欠け・余分・ビットの範囲)。連続代入・ポート接続の
//!   本体が読む信号が感度リストにある (M2-T11d)。
//! - 本体の中の参照の範囲: ブロック、一時値、automatic 変数、スロット、感度リスト、関数、書式、定数、
//!   `Body::args` の範囲 ([`VerifyErrorKind::OutOfRange`])。
//! - 命令の型と幅の整合 ([`VerifyErrorKind::TypeMismatch`])。型は符号を無視して比べる ([`VType::same_shape`])。
//! - 関数 (`FuncKind::Function`) と `SysArgs` の本体に中断点 (`Delay`/`WaitEvent`/`Fork`/タスクの `Call`) が無い
//!   (§5.2。[`VerifyErrorKind::SuspendInFunction`])。
//! - `SysArgs` の本体に `Store` (`SubrStatic` 以外の信号へ。`Place::Sig` への書き込みを含む)・`ScheduleNba`・
//!   `Trigger`・`Strobe`・`Monitor` が無い (B-2。[`VerifyErrorKind::SysArgsSideEffect`])。
//! - `AutoPlace.up` が env の段数を超えない ([`VerifyErrorKind::AutoUpTooDeep`])。
//! - `Call` の引数の数と型が `Func.params` と合う ([`VerifyErrorKind::CallArity`]、[`VerifyErrorKind::CallArgType`])。
//! - `WaitStatic` は `ContAssign`/`PortConn` の本体だけ、`Return` は `Func` の本体だけ、`Halt` は `Proc` の本体だけ、
//!   `Fork.children` の各 `Proc` が `ForkChild` でその `parent` が自分 (N-13)。
//! - システムタスク・関数の引数の数と書式、`Strobe`/`Monitor` の相手が合成関数であること。
//! - システムタスク・関数の引数の種類 ([`VerifyErrorKind::SysArgKind`]。M1-T23): [`SysArg::Out`] は表の
//!   書き戻しの位置 ([`ArgDir::Out`]) にだけ、[`SysArg::Mem`] はメモリの位置 ([`ArgDir::Mem`]) にだけ置き、
//!   その位置には必ずそれを置く。`Mem` の信号は unpacked 配列。スコープまたは信号の引数の位置
//!   ([`ArgDir::Ref`]。M1-T24) には `Scope` か `Sig` を置き (`$printtimescale` は `Scope` だけ)、`Sig` はその位置
//!   (と no-op のタスク) にだけ、
//!   `Scope` はその位置か書式付きの引数の位置にだけ置く。`Str` は文字列・書式付き・値の引数、`Empty` は
//!   書式付きの引数 (と no-op のタスク) の位置だけ。配列全体の `Val` は no-op のタスクだけ。文字列の範囲は
//!   `Body::strs` の中。
//! - スコープ・信号の引数の参照 ([`ScopeRef`]・[`SigRef`]。M1-T24): `InstTarget::Hier` の番号が特殊化の
//!   `n_refs` の中、相手のインスタンスの特殊化がどのインスタンスから見ても同じで、スコープはその特殊化の
//!   スコープ、局所番号はその特殊化の `n_slots` の中。信号の参照の解決先の信号は、相手のインスタンスで名前を
//!   持つ (宣言したインスタンスか、ポートコラプスの別名のインスタンス)。
//! - 信号の宣言の情報 ([`VarDecl`]。M1-T24): 範囲の幅が型の幅と同じ、`event` は event の信号だけ、
//!   `real`/`realtime` は実数の信号だけ。ポートコラプスの別名のインスタンスが範囲の中。
//! - 書式付きの引数を取るタスク (表示系、`$swrite`、`$sformat`、`$strobe`/`$monitor` の合成関数) は
//!   `FormatSpec` を持つ ([`VerifyErrorKind::SysCallArgs`])。例外は書式の引数が文字列リテラルでない
//!   `$sformat` (§21.3.3。実行時に解析する) で、このときは `fmt: None` でなければならない。
//!
//!
//! M2 (M2-T3a、`docs/milestones/M2/plan.md` §4・§5・§7) の検査 (詳細は `verify_net.rs` の doc):
//! - ネットの表 ([`crate::net::NetTable`]) の範囲と整合 ([`VerifyErrorKind::NetTable`])、信号の
//!   [`crate::net::StoreKind`] と種類の整合、感度の表 (`gate_sens` 等) がゲート・スイッチから作った表と同じ。
//! - 局所番号の規則 (5) の駆動の位置 (`ContAssign`/`PortConn` の本体の `Store` の `dst`、`DriveDelayed` の
//!   `dst`) が配列の要素の選択を持たない。配列のネットの要素を指す駆動の位置は、`SlotEntry.off` が要素の
//!   先頭を指し、型は要素の型 ([`VerifyErrorKind::DriverPlace`])。
//! - **どれかのインスタンスで**ドライバの枠になる局所番号は、駆動の位置の書き込み先としてだけ使う (読み出し・感度・
//!   `StrengthOf`・上書きの対象・他の書き込みは誤り)。単位で管理するビットは本体から直接書かない
//!   (全インスタンスで `inst_slots` を引いて確かめる。M2-T3a-fix)。
//! - 上書きの位置 (`SpecInfo.overrides`) の対象・本体・感度、`Force`/`Release`/`ProcAssign`/`Deassign` の
//!   位置の範囲と種類、値の幅 ([`VerifyErrorKind::Override`])、`OverrideWrite` は同じ位置の
//!   `ProcKind::Override` の本体だけ ([`VerifyErrorKind::MisplacedOverrideWrite`])。
//! - `SysArg::StrengthOf`/`SysArgSlot::StrengthOf` は書式の `%v` に対応する位置だけで、場所は定数の選択だけ
//!   ([`VerifyErrorKind::SysArgKind`])。
//!
//! `sens` が空の `WaitEvent` (`wait (0)` 等) はエラーにしない (mirgen が警告を出す。N-2)。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use svsim_common::{Idx, IndexVec};

use crate::fmt::{FmtConv, FmtItem};
use crate::ids::{BlockId, InstId, LocalSigId, MirSpecId, OverrideSiteId, SensId, TempId};
use crate::ids::{FmtId, MirScopeId};
use crate::ir::{
    AutoPlace, BitSel, Body, CallTarget, CodeRef, FuncKind, InitAction, Inst, InstTarget, Lifetime,
    MirDesign, MirOp, Operand, OverrideKind, ParamPlace, Place, ProcKind, ScopeRef, Sel, SigPlace,
    SigRef, SignalKind, StrRange, SysArg, SysArgSlot, Terminator, VarDecl, VcdVarType,
};
use crate::layout::{ArrayLayout, FRAME_HEADER_WORDS};
use crate::sens::{BodyReads, StaticSensTable};
use crate::systask::{ArgDir, ArgKind, ArgRule, Support, SysTaskId, TaskExec};
use crate::vtype::VType;

#[path = "verify_net.rs"]
mod nets;

/// 検証の誤りの種類 (テストはこれで照合する)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum VerifyErrorKind {
    /// 表の不整合。
    Structure,
    /// 参照が範囲外。
    OutOfRange,
    /// 型・幅の不一致。
    TypeMismatch,
    /// 関数・`SysArgs` の本体に中断点。
    SuspendInFunction,
    /// `SysArgs` の本体に禁止された副作用。
    SysArgsSideEffect,
    /// `AutoPlace.up` が env の段数を超える。
    AutoUpTooDeep,
    /// `Call` の引数の数が合わない (戻り値の有無を含む)。
    CallArity,
    /// `Call` の引数・戻り値・書き戻しの型が合わない、または書き戻しの番号が不正。
    CallArgType,
    /// `WaitStatic` が `ContAssign`/`PortConn` 以外の本体にある。
    MisplacedWaitStatic,
    /// `Return` が `Proc` の本体にある。
    MisplacedReturn,
    /// `Halt` が `Func` の本体にある。
    MisplacedHalt,
    /// `Fork.children` の子が `ForkChild` でない。
    ForkChildNotChild,
    /// `Fork.children` の子の `parent` が自分でない。
    ForkChildWrongParent,
    /// システムタスク・関数の引数の数・書式が表と合わない。
    SysCallArgs,
    /// `Strobe`/`Monitor` の相手が合成関数でない、または表示系のタスクの下ろし方が違う。
    StrobeTarget,
    /// システムタスク・関数の引数の種類 ([`SysArg`]) が表の位置の種類と合わない (M1-T23)。
    /// `StrengthOf` が `%v` 以外の位置にある、またはその場所の選択が定数でない (M2-T3a)。
    SysArgKind,
    /// ネットの表 (`NetTable`) の不整合、信号の `StoreKind` と種類の不整合 (範囲外の番号は
    /// [`VerifyErrorKind::OutOfRange`])。M2-T3a。
    NetTable,
    /// 駆動の位置 (局所番号の規則 (5)) の誤り: 配列の要素の選択がある、`DriveDelayed` が連続代入の本体の外、
    /// ドライバの枠の信号を駆動の位置の外で使う (読み書き・感度)、単位で管理するビットを直接書く、枠の
    /// 書き方の誤り (タップの無いビット・定数や `Strength` の枠)、遅延の形の誤り (M2-T3a、T3a-fix)。
    DriverPlace,
    /// 上書きの位置 (`SpecInfo.overrides`) の不整合、命令と位置の種類・値の幅の不一致 (M2-T3a)。
    Override,
    /// `OverrideWrite` が同じ位置の `ProcKind::Override` の本体の外にある (M2-T3a)。
    MisplacedOverrideWrite,
}

/// 検証の誤り 1 件。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct VerifyError {
    /// 本体 (表の誤りは `None`)。
    pub code: Option<CodeRef>,
    /// ブロック。
    pub block: Option<BlockId>,
    /// ブロックの中の命令の番号 (`insts.len()` は終端命令)。
    pub index: Option<u32>,
    /// 種類。
    pub kind: VerifyErrorKind,
    /// 説明。
    pub detail: String,
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.code {
            Some(CodeRef::Proc(p)) => write!(f, "proc{}", p.as_u32())?,
            Some(CodeRef::Func(x)) => write!(f, "func{}", x.as_u32())?,
            None => write!(f, "design")?,
        }
        if let Some(b) = self.block {
            write!(f, " bb{}", b.as_u32())?;
        }
        if let Some(i) = self.index {
            write!(f, "[{i}]")?;
        }
        write!(f, ": {:?}: {}", self.kind, self.detail)
    }
}

/// 設計全体を検証する。誤りがあれば全部 (見つけた順。決定的) を返す。
pub fn verify(d: &MirDesign) -> Result<(), Vec<VerifyError>> {
    let mut v = Verifier {
        d,
        errs: Vec::new(),
        slot_views: IndexVec::new(),
        ref_specs: BTreeMap::new(),
        drive_slots: collect_drive_slots(d),
        part_slots: collect_part_slots(d),
        override_widths: BTreeMap::new(),
        net_ix: nets::NetIndex::default(),
    };
    v.check_tables();
    for (p, _) in d.procs.iter_enumerated() {
        v.check_code(CodeRef::Proc(p));
    }
    for (f, _) in d.funcs.iter_enumerated() {
        v.check_code(CodeRef::Func(f));
    }
    v.check_slot_writers();
    v.check_static_sens();
    if v.errs.is_empty() {
        Ok(())
    } else {
        Err(v.errs)
    }
}

/// 特殊化の中の局所番号から見た信号 (最初のインスタンスの実体から作る)。
#[derive(Clone, Debug)]
struct SlotView {
    ty: VType,
    kind: SignalKind,
    array: Option<ArrayLayout>,
}

struct Verifier<'a> {
    d: &'a MirDesign,
    errs: Vec<VerifyError>,
    /// 特殊化ごとの局所番号の見え方 (インスタンスが無い特殊化は `None`: 型の検査を省く)。
    slot_views: IndexVec<MirSpecId, Option<Vec<SlotView>>>,
    /// (特殊化, 参照の番号) → 相手のインスタンスの特殊化 (その特殊化の全インスタンスから見て。表の検査で
    /// 1 回だけ作る)。無いキーは相手が無い (インスタンスが無い特殊化、または表の範囲の誤り)。
    ref_specs: BTreeMap<(MirSpecId, u32), RefSpec>,
    /// 駆動の位置 (局所番号の規則 (5)) として使う (特殊化, 局所番号): `ContAssign`/`PortConn` の本体の
    /// `Store` の `dst` と、`DriveDelayed` の `dst` (要素の選択を持たないもの) (M2-T3a、M2-T14a)。配列の信号なら
    /// 要素を指す (要素の型で見る)。
    drive_slots: BTreeSet<(MirSpecId, u32)>,
    /// `DrivePart` の書き込み先の (特殊化, 局所番号) (M2-T14a-slot。`drive_slots` にも入る)。実体の幅は
    /// インスタンスごとに違ってよい。
    part_slots: BTreeSet<(MirSpecId, u32)>,
    /// (特殊化, 上書きの位置) → 値の型 (対象の幅の和。実数の対象 1 個なら `real`)。表の検査で作る。
    override_widths: BTreeMap<(MirSpecId, OverrideSiteId), VType>,
    /// ネットの検査の索引 (M2-T3a-fix。表の検査の始めに 1 回だけ作る)。
    net_ix: nets::NetIndex,
}

/// 駆動の位置として使う (特殊化, 局所番号) を集める (M2-T3a)。
fn collect_drive_slots(d: &MirDesign) -> BTreeSet<(MirSpecId, u32)> {
    let mut out = BTreeSet::new();
    let mut scan = |spec: MirSpecId, body: &Body, cont: bool| {
        for b in body.blocks.iter() {
            for i in &b.insts {
                // 連続代入・ポート接続の `Store` の書き込み先は、すべて規則 (5) の駆動の位置 (M2-T14a)。要素の
                // 選択を持つものもここに数えるので、`check_drive_store` が誤りにする。
                match i {
                    Inst::Store { dst, .. } if cont => {
                        out.insert((spec, dst.slot.as_u32()));
                    }
                    Inst::DriveDelayed { dst, .. } if dst.sel.elem.is_none() => {
                        out.insert((spec, dst.slot.as_u32()));
                    }
                    Inst::DrivePart { slot, .. } => {
                        out.insert((spec, slot.as_u32()));
                    }
                    _ => {}
                }
            }
        }
    };
    for p in d.procs.iter() {
        let cont = matches!(
            p.kind,
            ProcKind::ContAssign { .. } | ProcKind::PortConn { .. }
        );
        scan(p.spec, &p.body, cont);
    }
    for f in d.funcs.iter() {
        scan(f.spec, &f.body, false);
    }
    out
}

/// `DrivePart` の書き込み先の (特殊化, 局所番号) を集める (M2-T14a-slot)。
fn collect_part_slots(d: &MirDesign) -> BTreeSet<(MirSpecId, u32)> {
    let bodies = d.procs.iter().map(|p| (p.spec, &p.body));
    bodies
        .chain(d.funcs.iter().map(|f| (f.spec, &f.body)))
        .flat_map(|(spec, b)| b.blocks.iter().map(move |b| (spec, b)))
        .flat_map(|(spec, b)| b.insts.iter().map(move |i| (spec, i)))
        .filter_map(|(spec, i)| match i {
            Inst::DrivePart { slot, .. } => Some((spec, slot.as_u32())),
            _ => None,
        })
        .collect()
}

/// `%v` に対応する引数の番号 (書式の引数の番号に `start` を足したもの。M2-T3a、R-3)。
fn strength_positions(spec: &crate::fmt::FormatSpec, start: usize) -> Vec<usize> {
    spec.items
        .iter()
        .filter_map(|it| match it {
            FmtItem::Conv { spec, arg: Some(a) } if spec.conv == FmtConv::Strength => {
                Some(*a as usize + start)
            }
            _ => None,
        })
        .collect()
}

/// 参照の相手の特殊化 (M1-T24)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RefSpec {
    /// 全インスタンスから見て同じ特殊化。
    One(MirSpecId),
    /// インスタンスによって相手の特殊化が違う (最初に違ったインスタンス)。
    Mixed(InstId),
}

/// 本体の検査の文脈。
#[derive(Clone, Copy)]
enum BodyRole<'a> {
    Proc(ProcKind),
    Func(&'a FuncKind),
}

struct BodyCx<'a> {
    code: CodeRef,
    spec: MirSpecId,
    role: BodyRole<'a>,
    /// env の鎖: [0] は自分の本体、[1] は親 (fork の子の親) …。
    chain: Vec<&'a Body>,
    block: BlockId,
    index: u32,
}

impl BodyCx<'_> {
    fn body(&self) -> &Body {
        self.chain[0]
    }

    /// 関数 (`Function`) か `SysArgs` の本体か (中断してはいけない)。
    fn no_suspend(&self) -> bool {
        matches!(
            self.role,
            BodyRole::Func(FuncKind::Function | FuncKind::SysArgs { .. })
        )
    }

    fn is_sysargs(&self) -> bool {
        matches!(self.role, BodyRole::Func(FuncKind::SysArgs { .. }))
    }
}

fn int_parts(t: VType) -> Option<(u32, bool)> {
    match t {
        VType::Int {
            width, four_state, ..
        } => Some((width, four_state)),
        _ => None,
    }
}

/// 整数どうしで幅が同じで、4 値のオペランドを 2 値の結果に入れていない。
fn compat(arg: VType, res: VType) -> bool {
    match (int_parts(arg), int_parts(res)) {
        (Some((wa, fa)), Some((wr, fr))) => wa == wr && (!fa || fr),
        _ => false,
    }
}

fn is_num(t: VType) -> bool {
    matches!(t, VType::Int { .. } | VType::Real)
}

/// 1 ビットの結果で、4 値のオペランドがあれば 4 値。
fn bool_result(args: &[VType], res: VType) -> Result<(), String> {
    match int_parts(res) {
        Some((1, four)) => {
            if !four && args.iter().any(|a| a.is_four_state()) {
                Err(format!("2-state 1-bit result {res} with 4-state operand"))
            } else {
                Ok(())
            }
        }
        _ => Err(format!("result must be 1-bit integer, got {res}")),
    }
}

/// 演算の型の規則 (ir.rs の [`MirOp`] の doc)。
fn check_op(op: MirOp, a: &[VType], res: VType) -> Result<(), String> {
    let arity = |n: usize| -> Result<(), String> {
        if a.len() == n {
            Ok(())
        } else {
            Err(format!("{op:?} takes {n} operand(s), got {}", a.len()))
        }
    };
    let all_compat = || -> Result<(), String> {
        if a.iter().all(|&t| compat(t, res)) {
            Ok(())
        } else {
            Err(format!(
                "{op:?}: operands {a:?} incompatible with result {res}"
            ))
        }
    };
    let arith = || -> Result<(), String> {
        if res == VType::Real && a.iter().all(|&t| t == VType::Real) {
            Ok(())
        } else {
            all_compat()
        }
    };
    match op {
        MirOp::Copy => {
            arity(1)?;
            if a[0].same_shape(res) {
                Ok(())
            } else {
                Err(format!("Copy {} -> {res}", a[0]))
            }
        }
        MirOp::Not => {
            arity(1)?;
            all_compat()
        }
        MirOp::Neg => {
            arity(1)?;
            arith()
        }
        MirOp::Add | MirOp::Sub | MirOp::Mul | MirOp::Div { .. } => {
            arity(2)?;
            arith()
        }
        MirOp::Rem { .. } | MirOp::And | MirOp::Or | MirOp::Xor | MirOp::Xnor => {
            arity(2)?;
            all_compat()
        }
        MirOp::Pow { .. } => {
            arity(2)?;
            if res == VType::Real {
                return if a[0] == VType::Real && a[1] == VType::Real {
                    Ok(())
                } else {
                    Err("real ** needs real operands".into())
                };
            }
            if !compat(a[0], res)
                || !a[1].is_int()
                || (a[1].is_four_state() && !res.is_four_state())
            {
                return Err(format!("Pow: {a:?} -> {res}"));
            }
            Ok(())
        }
        MirOp::Shl | MirOp::Shr | MirOp::Ashr { .. } => {
            arity(2)?;
            if !compat(a[0], res)
                || !a[1].is_int()
                || (a[1].is_four_state() && !res.is_four_state())
            {
                return Err(format!("shift: {a:?} -> {res}"));
            }
            Ok(())
        }
        MirOp::Eq
        | MirOp::Ne
        | MirOp::Lt { .. }
        | MirOp::Le { .. }
        | MirOp::Gt { .. }
        | MirOp::Ge { .. } => {
            arity(2)?;
            let ok = (a[0] == VType::Real && a[1] == VType::Real)
                || matches!((a[0].width(), a[1].width()), (Some(x), Some(y)) if x == y);
            if !ok {
                return Err(format!("compare operands differ: {} vs {}", a[0], a[1]));
            }
            bool_result(a, res)
        }
        MirOp::CaseEq | MirOp::CaseNe => {
            arity(2)?;
            if !matches!((a[0].width(), a[1].width()), (Some(x), Some(y)) if x == y) {
                return Err(format!(
                    "case equality operands differ: {} vs {}",
                    a[0], a[1]
                ));
            }
            match res.width() {
                Some(1) => Ok(()),
                _ => Err(format!("case equality result must be 1-bit, got {res}")),
            }
        }
        MirOp::LogNot | MirOp::Truth => {
            arity(1)?;
            if !is_num(a[0]) {
                return Err(format!("{op:?} operand {}", a[0]));
            }
            bool_result(a, res)
        }
        MirOp::LogAnd | MirOp::LogOr => {
            arity(2)?;
            if !a.iter().all(|&t| is_num(t)) {
                return Err(format!("{op:?} operands {a:?}"));
            }
            bool_result(a, res)
        }
        MirOp::Reduce(_) => {
            arity(1)?;
            if !a[0].is_int() {
                return Err(format!("reduction operand {}", a[0]));
            }
            bool_result(a, res)
        }
        MirOp::Cond => {
            arity(3)?;
            if !is_num(a[0]) {
                return Err(format!("condition {}", a[0]));
            }
            if a[0].is_four_state() && res.is_int() && !res.is_four_state() {
                return Err("4-state condition with 2-state result".into());
            }
            if res == VType::Real && a[1] == VType::Real && a[2] == VType::Real {
                return Ok(());
            }
            if compat(a[1], res) && compat(a[2], res) {
                Ok(())
            } else {
                Err(format!("?: arms {} / {} -> {res}", a[1], a[2]))
            }
        }
        MirOp::Concat => {
            if a.is_empty() {
                return Err("empty concatenation".into());
            }
            let mut sum: u64 = 0;
            for &t in a {
                let Some((w, f)) = int_parts(t) else {
                    return Err(format!("concat operand {t}"));
                };
                if f && !res.is_four_state() {
                    return Err("4-state concat operand with 2-state result".into());
                }
                sum += u64::from(w);
            }
            if res.width().map(u64::from) == Some(sum) {
                Ok(())
            } else {
                Err(format!("concat width {sum} vs result {res}"))
            }
        }
        MirOp::Repl { count } => {
            arity(1)?;
            let Some((w, f)) = int_parts(a[0]) else {
                return Err(format!("replication operand {}", a[0]));
            };
            if count == 0 || (f && !res.is_four_state()) {
                return Err(format!("replication count {count} / {} -> {res}", a[0]));
            }
            if res.width().map(u64::from) == Some(u64::from(w) * u64::from(count)) {
                Ok(())
            } else {
                Err(format!("replication width {w}x{count} vs {res}"))
            }
        }
        MirOp::Extend { .. } | MirOp::Truncate => {
            arity(1)?;
            match (int_parts(a[0]), int_parts(res)) {
                (Some((wa, fa)), Some((wr, fr))) if !fa || fr => {
                    let ok = if matches!(op, MirOp::Truncate) {
                        wr <= wa
                    } else {
                        wr >= wa
                    };
                    if ok {
                        Ok(())
                    } else {
                        Err(format!("{op:?} {} -> {res}", a[0]))
                    }
                }
                _ => Err(format!("{op:?} {} -> {res}", a[0])),
            }
        }
        MirOp::ToReal { .. } => {
            arity(1)?;
            if a[0].is_int() && res == VType::Real {
                Ok(())
            } else {
                Err(format!("ToReal {} -> {res}", a[0]))
            }
        }
        MirOp::RealToInt => {
            arity(1)?;
            if a[0] == VType::Real && res.is_int() {
                Ok(())
            } else {
                Err(format!("RealToInt {} -> {res}", a[0]))
            }
        }
        MirOp::ToFourState | MirOp::ToTwoState => {
            arity(1)?;
            let want4 = matches!(op, MirOp::ToFourState);
            match (int_parts(a[0]), int_parts(res)) {
                (Some((wa, _)), Some((wr, fr))) if wa == wr && fr == want4 => Ok(()),
                _ => Err(format!("{op:?} {} -> {res}", a[0])),
            }
        }
        MirOp::EdgeMatch(_) => {
            arity(2)?;
            if a[0].is_int() && a[0].same_shape(a[1]) && res.width() == Some(1) {
                Ok(())
            } else {
                Err(format!("EdgeMatch {a:?} -> {res}"))
            }
        }
    }
}

/// 宣言の情報が型と合うか (M1-T24)。
fn decl_ok(dc: &VarDecl, ty: VType) -> Result<(), String> {
    let is_event = dc.var_type == VcdVarType::Event;
    if is_event != (ty == VType::Event) {
        return Err(format!("var type {:?} with type {ty}", dc.var_type));
    }
    let is_real = matches!(dc.var_type, VcdVarType::Real | VcdVarType::Realtime);
    if is_real != (ty == VType::Real) {
        return Err(format!("var type {:?} with type {ty}", dc.var_type));
    }
    if let Some(w) = dc.range_width() {
        match ty.width() {
            Some(tw) if u64::from(tw) == w => {}
            _ => {
                return Err(format!(
                    "range {:?} (width {w}) does not match type {ty}",
                    dc.range
                ));
            }
        }
    }
    Ok(())
}

impl<'a> Verifier<'a> {
    fn err_at(
        &mut self,
        cx: Option<&BodyCx<'_>>,
        kind: VerifyErrorKind,
        detail: impl Into<String>,
    ) {
        let (code, block, index) = match cx {
            Some(c) => (Some(c.code), Some(c.block), Some(c.index)),
            None => (None, None, None),
        };
        self.errs.push(VerifyError {
            code,
            block,
            index,
            kind,
            detail: detail.into(),
        });
    }

    fn derr(&mut self, kind: VerifyErrorKind, detail: impl Into<String>) {
        self.err_at(None, kind, detail);
    }

    // -----------------------------------------------------------------------------------------
    // 表
    // -----------------------------------------------------------------------------------------

    fn check_tables(&mut self) {
        use VerifyErrorKind::{OutOfRange as R, Structure as S};
        let d = self.d;
        let n_sig = d.signals.len();

        for (sid, s) in d.specs.iter_enumerated() {
            for &p in &s.procs {
                match d.procs.get(p) {
                    None => self.derr(
                        R,
                        format!("spec{} lists missing proc{}", sid.as_u32(), p.as_u32()),
                    ),
                    Some(pp) if pp.spec != sid => self.derr(
                        S,
                        format!(
                            "proc{} listed in spec{} belongs to another spec",
                            p.as_u32(),
                            sid.as_u32()
                        ),
                    ),
                    _ => {}
                }
            }
            for &f in &s.funcs {
                match d.funcs.get(f) {
                    None => self.derr(
                        R,
                        format!("spec{} lists missing func{}", sid.as_u32(), f.as_u32()),
                    ),
                    Some(ff) if ff.spec != sid => self.derr(
                        S,
                        format!(
                            "func{} listed in spec{} belongs to another spec",
                            f.as_u32(),
                            sid.as_u32()
                        ),
                    ),
                    _ => {}
                }
            }
            match d.scopes.get(s.root_scope) {
                None => self.derr(R, format!("spec{} root scope out of range", sid.as_u32())),
                Some(sc) if sc.spec != sid || sc.parent.is_some() => self.derr(
                    S,
                    format!(
                        "spec{} root scope is not a top scope of the spec",
                        sid.as_u32()
                    ),
                ),
                _ => {}
            }
        }
        for (i, sc) in d.scopes.iter_enumerated() {
            if sc.spec.index() >= d.specs.len() {
                self.derr(R, format!("scope{} spec out of range", i.as_u32()));
            }
            if let Some(p) = sc.parent
                && p.index() >= d.scopes.len()
            {
                self.derr(R, format!("scope{} parent out of range", i.as_u32()));
            }
        }
        for (i, s) in d.signals.iter_enumerated() {
            if s.inst.index() >= d.insts.len() || s.scope.index() >= d.scopes.len() {
                self.derr(R, format!("signal{} inst/scope out of range", i.as_u32()));
            }
            if s.drivers.iter().any(|x| x.index() >= d.drivers.len()) {
                self.derr(R, format!("signal{} driver out of range", i.as_u32()));
            }
            if let Some(a) = &s.storage.array
                && let Err(e) = a.total_words()
            {
                self.derr(S, format!("signal{} array layout: {e}", i.as_u32()));
            }
            if matches!(s.kind, SignalKind::Event) != matches!(s.ty, VType::Event) {
                self.derr(
                    S,
                    format!("signal{} kind {:?} with type {}", i.as_u32(), s.kind, s.ty),
                );
            }
            if let Some(dc) = &s.decl
                && let Err(e) = decl_ok(dc, s.ty)
            {
                self.derr(S, format!("signal{} decl: {e}", i.as_u32()));
            }
            for (k, a) in s.aliases.iter().enumerate() {
                if a.inst.index() >= d.insts.len() {
                    self.derr(
                        R,
                        format!("signal{} alias {k} inst out of range", i.as_u32()),
                    );
                }
                if let Some(dc) = &a.decl
                    && let Err(e) = decl_ok(dc, s.ty)
                {
                    self.derr(S, format!("signal{} alias {k} decl: {e}", i.as_u32()));
                }
            }
        }
        for (i, s) in d.inst_slots.iter().enumerate() {
            if d.signals.get(s.sig).is_none() {
                self.derr(R, format!("inst_slots[{i}] signal out of range"));
            }
        }
        for (i, r) in d.inst_refs.iter().enumerate() {
            if r.index() >= d.insts.len() {
                self.derr(R, format!("inst_refs[{i}] out of range"));
            }
        }
        for (iid, inst) in d.insts.iter_enumerated() {
            let Some(spec) = d.specs.get(inst.spec) else {
                self.derr(R, format!("inst{} spec out of range", iid.as_u32()));
                continue;
            };
            if let Some(p) = inst.parent
                && p >= iid
            {
                self.derr(
                    S,
                    format!("inst{} parent is not before it (pre-order)", iid.as_u32()),
                );
            }
            let sl = &inst.slots;
            if sl.end < sl.start
                || sl.end - sl.start != spec.n_slots
                || sl.end as usize > d.inst_slots.len()
            {
                self.derr(
                    S,
                    format!(
                        "inst{} slot range {:?} does not match n_slots {}",
                        iid.as_u32(),
                        sl,
                        spec.n_slots
                    ),
                );
            }
            let rr = &inst.refs;
            if rr.end < rr.start
                || rr.end - rr.start != spec.n_refs
                || rr.end as usize > d.inst_refs.len()
            {
                self.derr(
                    S,
                    format!(
                        "inst{} ref range {:?} does not match n_refs {}",
                        iid.as_u32(),
                        rr,
                        spec.n_refs
                    ),
                );
            }
        }
        // 局所番号の見え方 (特殊化ごと)。
        self.slot_views = d.specs.iter().map(|_| None).collect();
        for (iid, inst) in d.insts.iter_enumerated() {
            let Some(spec) = d.specs.get(inst.spec) else {
                continue;
            };
            let sl = &inst.slots;
            if sl.end < sl.start
                || sl.end - sl.start != spec.n_slots
                || sl.end as usize > d.inst_slots.len()
            {
                continue;
            }
            // 実体の `off` の写し。駆動の位置 (規則 (5)) で配列の信号なら、要素の先頭を指してよい
            // (その局所番号は要素の型で見る。plan M2 §4.3、M2-T3a)。
            let mut view: Vec<SlotView> = Vec::with_capacity(spec.n_slots as usize);
            let mut bad_sig = false;
            for (k, e) in d.inst_slots[sl.start as usize..sl.end as usize]
                .iter()
                .enumerate()
            {
                let Some(s) = d.signals.get(e.sig) else {
                    bad_sig = true;
                    continue;
                };
                let drive = self.drive_slots.contains(&(inst.spec, k as u32));
                match (&s.storage.array, drive) {
                    (Some(arr), true) => {
                        let ok = e.off.0 >= s.storage.off.0
                            && arr.elem_words > 0
                            && (e.off.0 - s.storage.off.0) % arr.elem_words == 0
                            && arr.elem_count().is_some_and(|n| {
                                u64::from((e.off.0 - s.storage.off.0) / arr.elem_words) < n
                            });
                        if !ok {
                            self.derr(
                                S,
                                format!(
                                    "inst{} slot {k}: driver position off is not an element of \
                                     signal{}",
                                    iid.as_u32(),
                                    e.sig.as_u32()
                                ),
                            );
                        }
                        view.push(SlotView {
                            ty: s.ty,
                            kind: s.kind,
                            array: None,
                        });
                    }
                    _ => {
                        if s.storage.off != e.off {
                            self.derr(
                                S,
                                format!(
                                    "inst_slots[{}].off differs from signal{}.storage.off",
                                    sl.start as usize + k,
                                    e.sig.as_u32()
                                ),
                            );
                        }
                        view.push(SlotView {
                            ty: s.ty,
                            kind: s.kind,
                            array: s.storage.array.clone(),
                        });
                    }
                }
            }
            if bad_sig {
                continue;
            }
            let mut mismatch = Vec::new();
            match &self.slot_views[inst.spec] {
                None => self.slot_views[inst.spec] = Some(view),
                Some(prev) => {
                    for (k, (a, b)) in prev.iter().zip(view.iter()).enumerate() {
                        let same_arr = match (&a.array, &b.array) {
                            (None, None) => true,
                            (Some(x), Some(y)) => x.dims == y.dims && x.elem_words == y.elem_words,
                            _ => false,
                        };
                        // 部分選択の駆動の位置は、枠 (駆動する幅) かネット (全幅) か、インスタンスごとに違う
                        // (`check_drive_part` が範囲を確かめる)。
                        let part = self.part_slots.contains(&(inst.spec, k as u32));
                        let same_ty = match (int_parts(a.ty), int_parts(b.ty)) {
                            (Some(x), Some(y)) if part => x.1 == y.1,
                            _ => a.ty.same_shape(b.ty),
                        };
                        if !same_ty || !same_arr {
                            mismatch.push(k);
                        }
                    }
                }
            }
            for k in mismatch {
                self.derr(
                    S,
                    format!(
                        "inst{} slot {k}: shape differs from other instances of the same spec",
                        iid.as_u32()
                    ),
                );
            }
        }
        // (特殊化, 参照) → 相手の特殊化 (n-1: 本体の検査で何度も全インスタンスをなめないため)。
        let mut ref_specs: BTreeMap<(MirSpecId, u32), RefSpec> = BTreeMap::new();
        for (iid, inst) in d.insts.iter_enumerated() {
            let Some(spec) = d.specs.get(inst.spec) else {
                continue;
            };
            for r in 0..spec.n_refs {
                let k = (inst.refs.start + r) as usize;
                // 表の範囲の誤りは上で報告した。
                let Some(ts) = d
                    .inst_refs
                    .get(k)
                    .and_then(|&t| d.insts.get(t))
                    .map(|t| t.spec)
                else {
                    continue;
                };
                ref_specs
                    .entry((inst.spec, r))
                    .and_modify(|e| {
                        if *e == RefSpec::One(ts) || matches!(e, RefSpec::Mixed(_)) {
                            return;
                        }
                        *e = RefSpec::Mixed(iid);
                    })
                    .or_insert(RefSpec::One(ts));
            }
        }
        self.ref_specs = ref_specs;
        for (i, pi) in d.proc_insts.iter_enumerated() {
            match (d.procs.get(pi.proc), d.insts.get(pi.inst)) {
                (Some(p), Some(inst)) => {
                    if p.spec != inst.spec {
                        self.derr(
                            S,
                            format!(
                                "proc_insts[{}]: proc spec differs from inst spec",
                                i.as_u32()
                            ),
                        );
                    }
                    if matches!(p.kind, ProcKind::ForkChild { .. }) {
                        self.derr(
                            S,
                            format!(
                                "proc_insts[{}]: fork child must not be started at time 0",
                                i.as_u32()
                            ),
                        );
                    }
                    if matches!(p.kind, ProcKind::Override { .. }) {
                        self.derr(
                            VerifyErrorKind::Override,
                            format!(
                                "proc_insts[{}]: override follower must not be started at time 0",
                                i.as_u32()
                            ),
                        );
                    }
                }
                _ => self.derr(R, format!("proc_insts[{}] out of range", i.as_u32())),
            }
        }
        for (i, dr) in d.drivers.iter_enumerated() {
            if dr.target.index() >= n_sig
                || dr.proc.is_some_and(|p| p.index() >= d.proc_insts.len())
            {
                self.derr(R, format!("driver{} out of range", i.as_u32()));
            }
        }
        for (i, a) in d.init.iter().enumerate() {
            match a {
                InitAction::Fill { sig, .. } => {
                    if sig.index() >= n_sig {
                        self.derr(R, format!("init[{i}] signal out of range"));
                    }
                }
                InitAction::Const { sig, elem, value } => {
                    let (Some(s), true) = (d.signals.get(*sig), d.consts.contains(*value)) else {
                        self.derr(R, format!("init[{i}] signal/const out of range"));
                        continue;
                    };
                    if !d.consts.ty(*value).same_shape(s.ty) {
                        self.derr(
                            VerifyErrorKind::TypeMismatch,
                            format!("init[{i}] constant type differs from signal"),
                        );
                    }
                    match (elem, &s.storage.array) {
                        (None, None) => {}
                        (Some(e), Some(arr)) if arr.elem_count().is_some_and(|n| *e < n) => {}
                        _ => self.derr(S, format!("init[{i}] element does not match array shape")),
                    }
                }
                InitAction::Run { func, inst } => {
                    match (d.funcs.get(*func), d.insts.get(*inst)) {
                        (Some(f), Some(n)) => {
                            if f.kind != FuncKind::Function
                                || !f.params.is_empty()
                                || f.spec != n.spec
                            {
                                self.derr(S, format!("init[{i}] must run a parameterless function of the inst's spec"));
                            }
                        }
                        _ => self.derr(R, format!("init[{i}] func/inst out of range")),
                    }
                }
            }
        }
        // M2-T3a: ネットの表と上書きの位置。
        self.build_net_index();
        self.check_nets();
        self.check_overrides();
    }

    /// 静的な感度の表 ([`StaticSensTable`]。M2-T11d)。形 (長さ、単調、並び順、区間の木) と、感度リストと本体から
    /// 作り直した表との一致 (欠け・余分・範囲) を確かめる。
    ///
    /// 件が 1 つでも欠けるか範囲が狭いと、読む信号が変わっても起きず、黙って誤った結果になるので、必ず全部を比べる。
    /// 本体が読むのに感度リストに無い信号も、同じ理由で誤りにする (遅延の式の読みは感度に入らないので、遅延を持つ
    /// 本体は除く。§10.3.3)。
    fn check_static_sens(&mut self) {
        use VerifyErrorKind::{OutOfRange as R, Structure as S};
        let d = self.d;
        let t = &d.static_sens;
        let n_sig = d.signals.len();
        let n_parts = t.part_procs.len();
        if [&t.part_lo, &t.part_hi, &t.part_max]
            .iter()
            .any(|v| v.len() != n_parts)
        {
            self.derr(S, "static_sens: part columns have different lengths");
            return;
        }
        for (name, starts, n) in [
            ("starts", &t.starts, t.procs.len()),
            ("part_starts", &t.part_starts, n_parts),
        ] {
            if starts.is_empty() && n > 0 {
                self.derr(S, format!("static_sens: entries without {name}"));
                return;
            }
            let ok = starts.is_empty()
                || starts.len() == n_sig + 1
                    && starts[0] == 0
                    && starts[n_sig] as usize == n
                    && starts.is_sorted();
            if !ok {
                self.derr(
                    S,
                    format!("static_sens.{name} has wrong length or is not monotone"),
                );
                return;
            }
        }
        if (t.procs.iter().chain(&t.part_procs)).any(|p| p.index() >= d.proc_insts.len()) {
            self.derr(R, "static_sens proc out of range");
            return;
        }
        for (i, p) in d.procs.iter_enumerated() {
            let (ProcKind::ContAssign { sens } | ProcKind::PortConn { sens }) = p.kind else {
                continue;
            };
            let (Some(list), reads) = (d.sens.get(sens), BodyReads::of(&p.body)) else {
                self.derr(R, format!("proc{}: sens out of range", i.as_u32()));
                continue;
            };
            let mut listed: Vec<LocalSigId> = list.items.iter().map(|it| it.slot).collect();
            listed.sort_unstable();
            let missing = (reads.places.iter()).find(|r| listed.binary_search(&r.0).is_err());
            if let (Some((s, _)), false) = (missing, reads.delayed) {
                self.derr(
                    S,
                    format!(
                        "proc{}: the body reads s{}, which is not in its sens{}",
                        i.as_u32(),
                        s.as_u32(),
                        sens.as_u32()
                    ),
                );
            }
        }
        // 上の誤りがあると表を作り直せないことがある。
        if !self.errs.is_empty() {
            return;
        }
        let mut unread = Vec::new();
        let want = StaticSensTable::build_with(d, &mut unread);
        unread.sort_unstable();
        for sig in d.signals.indices() {
            let i = sig.as_u32();
            let l = t.get(sig);
            if l.windows(2).any(|x| x[0] >= x[1]) {
                self.derr(
                    S,
                    format!("static_sens of signal{i} not sorted by ProcInstId"),
                );
            }
            // 本体が読まない信号の件は、欠けていてもよい (本体を入れる前の設計)。
            let optional =
                |p| unread.binary_search(&(sig, p)).is_ok() && l.binary_search(&p).is_err();
            let need = want.get(sig).iter().filter(|&&p| !optional(p));
            if !l.iter().eq(need) {
                self.derr(
                    S,
                    format!(
                        "static_sens of signal{i}: readers of the whole signal differ from the bodies"
                    ),
                );
            }
            let (got, want) = (t.parts(sig), want.parts(sig));
            if !got.iter().eq(want.iter()) {
                self.derr(
                    S,
                    format!(
                        "static_sens of signal{i}: readers of bit ranges differ from the bodies"
                    ),
                );
            } else if got.max != want.max {
                self.derr(
                    S,
                    format!("static_sens of signal{i}: wrong range maximum (part_max)"),
                );
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // 本体
    // -----------------------------------------------------------------------------------------

    fn check_code(&mut self, code: CodeRef) {
        let d = self.d;
        let (spec, role, body) = match code {
            CodeRef::Proc(p) => (
                d.procs[p].spec,
                BodyRole::Proc(d.procs[p].kind),
                &d.procs[p].body,
            ),
            CodeRef::Func(f) => (
                d.funcs[f].spec,
                BodyRole::Func(&d.funcs[f].kind),
                &d.funcs[f].body,
            ),
        };
        if spec.index() >= d.specs.len() {
            self.derr(
                VerifyErrorKind::OutOfRange,
                format!("{code:?} spec out of range"),
            );
            return;
        }
        let scope = match code {
            CodeRef::Proc(p) => d.procs[p].scope,
            CodeRef::Func(f) => d.funcs[f].scope,
        };
        if scope.index() >= d.scopes.len() {
            self.derr(
                VerifyErrorKind::OutOfRange,
                format!("{code:?} scope out of range"),
            );
        }
        // env の鎖 (fork の子 → 親 → …)。
        let mut chain = vec![body];
        let mut cur = role;
        let mut guard = 0usize;
        while let BodyRole::Proc(ProcKind::ForkChild { parent }) = cur {
            guard += 1;
            if guard > d.procs.len() + 1 || chain.len() > usize::from(u8::MAX) {
                self.derr(
                    VerifyErrorKind::Structure,
                    format!("{code:?}: fork parent chain has a cycle"),
                );
                break;
            }
            match parent {
                CodeRef::Proc(p) if p.index() < d.procs.len() => {
                    chain.push(&d.procs[p].body);
                    cur = BodyRole::Proc(d.procs[p].kind);
                }
                CodeRef::Func(f) if f.index() < d.funcs.len() => {
                    chain.push(&d.funcs[f].body);
                    cur = BodyRole::Func(&d.funcs[f].kind);
                }
                _ => {
                    self.derr(
                        VerifyErrorKind::OutOfRange,
                        format!("{code:?}: fork parent out of range"),
                    );
                    break;
                }
            }
        }
        let mut cx = BodyCx {
            code,
            spec,
            role,
            chain,
            block: BlockId::new(0),
            index: 0,
        };
        self.check_body_frame(&cx);
        match role {
            BodyRole::Proc(ProcKind::ContAssign { sens } | ProcKind::PortConn { sens }) => {
                self.check_sens(&cx, sens);
            }
            BodyRole::Func(k) => self.check_func_header(&cx, code, k),
            _ => {}
        }
        for (b, blk) in body.blocks.iter_enumerated() {
            cx.block = b;
            for (i, inst) in blk.insts.iter().enumerate() {
                cx.index = i as u32;
                self.check_inst(&cx, inst);
            }
            cx.index = blk.insts.len() as u32;
            self.check_term(&cx, &blk.term);
        }
    }

    fn check_body_frame(&mut self, cx: &BodyCx<'_>) {
        let body = cx.body();
        if body.blocks.is_empty() || body.entry.index() >= body.blocks.len() {
            self.err_at(
                None,
                VerifyErrorKind::OutOfRange,
                format!("{:?}: entry block out of range", cx.code),
            );
        }
        let fw = body.frame.words;
        if fw < FRAME_HEADER_WORDS {
            self.err_at(
                None,
                VerifyErrorKind::Structure,
                format!("{:?}: frame smaller than header", cx.code),
            );
        }
        let fits = |off: u32, words: u32| {
            off >= FRAME_HEADER_WORDS && u64::from(off) + u64::from(words) <= u64::from(fw)
        };
        for (t, ti) in body.temps.iter_enumerated() {
            if !fits(ti.off, ti.ty.storage_words()) {
                self.err_at(
                    None,
                    VerifyErrorKind::Structure,
                    format!("{:?}: temp t{} outside frame", cx.code, t.as_u32()),
                );
            }
        }
        for (a, ai) in body.autos.iter_enumerated() {
            let words = match &ai.array {
                Some(arr) => arr.total_words().unwrap_or(u32::MAX),
                None => ai.ty.storage_words(),
            };
            if !fits(ai.off, words) {
                self.err_at(
                    None,
                    VerifyErrorKind::Structure,
                    format!("{:?}: auto a{} outside frame", cx.code, a.as_u32()),
                );
            }
        }
    }

    fn check_func_header(&mut self, cx: &BodyCx<'_>, code: CodeRef, kind: &FuncKind) {
        let CodeRef::Func(fid) = code else { return };
        let f = &self.d.funcs[fid];
        let mut places: Vec<(VType, ParamPlace)> =
            f.params.iter().map(|p| (p.ty, p.place)).collect();
        places.extend(f.ret);
        for (ty, place) in places {
            let pty = match place {
                ParamPlace::Static(s) => {
                    if f.lifetime != Lifetime::Static {
                        self.err_at(
                            None,
                            VerifyErrorKind::Structure,
                            format!("func{}: static place in automatic function", fid.as_u32()),
                        );
                    }
                    self.check_not_driver_slot(cx, s, "a parameter place");
                    self.slot_ty(cx, s)
                }
                ParamPlace::Auto(a) => {
                    if f.lifetime != Lifetime::Automatic {
                        self.err_at(
                            None,
                            VerifyErrorKind::Structure,
                            format!("func{}: auto place in static function", fid.as_u32()),
                        );
                    }
                    match f.body.autos.get(a) {
                        Some(ai) => Some(ai.ty),
                        None => {
                            self.err_at(
                                None,
                                VerifyErrorKind::OutOfRange,
                                format!(
                                    "func{}: param auto a{} out of range",
                                    fid.as_u32(),
                                    a.as_u32()
                                ),
                            );
                            None
                        }
                    }
                }
            };
            if let Some(pty) = pty
                && !pty.same_shape(ty)
            {
                self.err_at(
                    None,
                    VerifyErrorKind::TypeMismatch,
                    format!("func{}: param type {ty} vs place {pty}", fid.as_u32()),
                );
            }
        }
        if let FuncKind::SysArgs { sys, fmt, args } = kind {
            if matches!(sys.info().exec, TaskExec::Immediate) {
                self.err_at(
                    None,
                    VerifyErrorKind::StrobeTarget,
                    format!(
                        "func{}: SysArgs for non-strobe/monitor task {}",
                        fid.as_u32(),
                        sys.name()
                    ),
                );
            }
            match fmt {
                Some(fm) => match self.d.formats.get(*fm) {
                    None => self.err_at(
                        None,
                        VerifyErrorKind::OutOfRange,
                        format!("func{}: format out of range", fid.as_u32()),
                    ),
                    Some(spec) if spec.n_args as usize != args.len() => self.err_at(
                        None,
                        VerifyErrorKind::SysCallArgs,
                        format!(
                            "func{}: format expects {} args, SysArgs has {}",
                            fid.as_u32(),
                            spec.n_args,
                            args.len()
                        ),
                    ),
                    _ => {}
                },
                // mirgen は表示系のタスクに必ず書式を付ける (M1-T23)。
                None => self.err_at(
                    None,
                    VerifyErrorKind::SysCallArgs,
                    format!("func{}: {} needs a FormatSpec", fid.as_u32(), sys.name()),
                ),
            }
            for a in args {
                match *a {
                    SysArgSlot::Val { temp, ty, .. } => match f.body.temps.get(temp) {
                        None => self.err_at(
                            None,
                            VerifyErrorKind::OutOfRange,
                            format!("func{}: SysArgs temp out of range", fid.as_u32()),
                        ),
                        Some(t) if !t.ty.same_shape(ty) => self.err_at(
                            None,
                            VerifyErrorKind::TypeMismatch,
                            format!("func{}: SysArgs slot type", fid.as_u32()),
                        ),
                        _ => {}
                    },
                    SysArgSlot::Str(r) => {
                        if !self.str_ok(&f.body, r) {
                            self.err_at(
                                None,
                                VerifyErrorKind::OutOfRange,
                                format!("func{}: SysArgs string out of Body::strs", fid.as_u32()),
                            );
                        }
                    }
                    SysArgSlot::Scope(sc) => {
                        if let Err((k, e)) = self.scope_ref_ok(f.spec, sc) {
                            self.err_at(None, k, format!("func{}: SysArgs {e}", fid.as_u32()));
                        }
                    }
                    SysArgSlot::Empty => {}
                    SysArgSlot::StrengthOf { place } => {
                        if let Err((k, e)) = self.strength_place_ok(f.spec, &f.body, &place) {
                            self.err_at(None, k, format!("func{}: SysArgs {e}", fid.as_u32()));
                        }
                    }
                }
            }
            // `StrengthOf` は `%v` に対応する位置だけ (R-3)。
            let vpos = fmt
                .and_then(|fm| self.d.formats.get(fm))
                .map(|sp| strength_positions(sp, 0))
                .unwrap_or_default();
            for (i, a) in args.iter().enumerate() {
                if matches!(a, SysArgSlot::StrengthOf { .. }) && !vpos.contains(&i) {
                    self.err_at(
                        None,
                        VerifyErrorKind::SysArgKind,
                        format!(
                            "func{}: SysArgs argument {i} is StrengthOf but not a %v argument",
                            fid.as_u32()
                        ),
                    );
                }
            }
            if !f.params.is_empty() || f.ret.is_some() {
                self.err_at(
                    None,
                    VerifyErrorKind::Structure,
                    format!("func{}: SysArgs must not have params", fid.as_u32()),
                );
            }
        }
    }

    fn check_sens(&mut self, cx: &BodyCx<'_>, sens: SensId) {
        let Some(list) = self.d.sens.get(sens) else {
            self.err_at(
                Some(cx),
                VerifyErrorKind::OutOfRange,
                format!("sens{} out of range", sens.as_u32()),
            );
            return;
        };
        let n = self.d.specs[cx.spec].n_slots;
        for it in &list.items {
            if it.slot.as_u32() >= n {
                self.err_at(
                    Some(cx),
                    VerifyErrorKind::OutOfRange,
                    format!(
                        "sens{}: slot s{} out of range",
                        sens.as_u32(),
                        it.slot.as_u32()
                    ),
                );
            }
            self.check_not_driver_slot(cx, it.slot, "a sensitivity item");
        }
    }

    // ---- 型の取得 ----

    fn view(&self, spec: MirSpecId, s: LocalSigId) -> Option<&SlotView> {
        self.slot_views.get(spec)?.as_ref()?.get(s.index())
    }

    /// スロットの (要素の) 型。範囲外は誤りを記録して `None`。
    fn slot_ty(&mut self, cx: &BodyCx<'_>, s: LocalSigId) -> Option<VType> {
        if s.as_u32() >= self.d.specs[cx.spec].n_slots {
            self.err_at(
                Some(cx),
                VerifyErrorKind::OutOfRange,
                format!("slot s{} out of range", s.as_u32()),
            );
            return None;
        }
        self.view(cx.spec, s).map(|v| v.ty)
    }

    fn temp_ty(&mut self, cx: &BodyCx<'_>, t: TempId) -> Option<VType> {
        match cx.body().temps.get(t) {
            Some(ti) => Some(ti.ty),
            None => {
                self.err_at(
                    Some(cx),
                    VerifyErrorKind::OutOfRange,
                    format!("temp t{} out of range", t.as_u32()),
                );
                None
            }
        }
    }

    /// 選択を適用した型。`base` は要素の型、`array` は配列の配置。
    fn sel_ty(
        &mut self,
        cx: &BodyCx<'_>,
        base: Option<VType>,
        array: Option<Option<&ArrayLayout>>,
        sel: &Sel,
        allow_array: bool,
    ) -> Option<VType> {
        let mut ty = base;
        if let Some(r) = sel.elem {
            match r.get(&cx.body().args) {
                None => {
                    self.err_at(
                        Some(cx),
                        VerifyErrorKind::OutOfRange,
                        "element index range out of Body::args",
                    );
                    ty = None;
                }
                Some(idx) => {
                    for op in idx {
                        let t = match op {
                            Operand::Const(c) => {
                                if self.d.consts.contains(*c) {
                                    Some(self.d.consts.ty(*c))
                                } else {
                                    self.err_at(
                                        Some(cx),
                                        VerifyErrorKind::OutOfRange,
                                        "const out of range",
                                    );
                                    None
                                }
                            }
                            Operand::Temp(t) => self.temp_ty(cx, *t),
                            _ => {
                                self.err_at(
                                    Some(cx),
                                    VerifyErrorKind::TypeMismatch,
                                    "element index must be a const or temp",
                                );
                                None
                            }
                        };
                        if let Some(t) = t
                            && !t.is_int()
                        {
                            self.err_at(
                                Some(cx),
                                VerifyErrorKind::TypeMismatch,
                                format!("element index type {t}"),
                            );
                        }
                    }
                    match array {
                        Some(None) => {
                            self.err_at(
                                Some(cx),
                                VerifyErrorKind::TypeMismatch,
                                "element select on a non-array",
                            );
                            ty = None;
                        }
                        Some(Some(arr)) if arr.dims.len() != idx.len() => {
                            self.err_at(
                                Some(cx),
                                VerifyErrorKind::TypeMismatch,
                                format!("{} indices for {}-dim array", idx.len(), arr.dims.len()),
                            );
                        }
                        _ => {}
                    }
                }
            }
        } else if let Some(Some(_)) = array {
            if !allow_array {
                self.err_at(
                    Some(cx),
                    VerifyErrorKind::TypeMismatch,
                    "whole unpacked array used as a value",
                );
            }
            return None;
        }
        match sel.bits {
            BitSel::All => ty,
            BitSel::Const { width, .. } | BitSel::Dyn { width, .. } => {
                if let BitSel::Dyn { lo, .. } = sel.bits
                    && let Some(t) = self.temp_ty(cx, lo)
                    && !t.is_int()
                {
                    self.err_at(
                        Some(cx),
                        VerifyErrorKind::TypeMismatch,
                        format!("bit select index type {t}"),
                    );
                }
                if width == 0 {
                    self.err_at(
                        Some(cx),
                        VerifyErrorKind::TypeMismatch,
                        "zero-width bit select",
                    );
                }
                match ty {
                    Some(VType::Int { four_state, .. }) => {
                        Some(VType::int(width, false, four_state))
                    }
                    Some(t) => {
                        self.err_at(
                            Some(cx),
                            VerifyErrorKind::TypeMismatch,
                            format!("bit select of {t}"),
                        );
                        None
                    }
                    None => None,
                }
            }
        }
    }

    fn sig_ty(&mut self, cx: &BodyCx<'_>, p: &SigPlace, allow_array: bool) -> Option<VType> {
        if p.slot.as_u32() >= self.d.specs[cx.spec].n_slots {
            self.err_at(
                Some(cx),
                VerifyErrorKind::OutOfRange,
                format!("slot s{} out of range", p.slot.as_u32()),
            );
            return None;
        }
        let v = self.view(cx.spec, p.slot).cloned();
        match v {
            Some(v) => self.sel_ty(cx, Some(v.ty), Some(v.array.as_ref()), &p.sel, allow_array),
            None => self.sel_ty(cx, None, None, &p.sel, allow_array),
        }
    }

    fn auto_ty(&mut self, cx: &BodyCx<'_>, p: &AutoPlace, allow_array: bool) -> Option<VType> {
        let up = usize::from(p.up);
        if up >= cx.chain.len() {
            self.err_at(
                Some(cx),
                VerifyErrorKind::AutoUpTooDeep,
                format!(
                    "AutoPlace.up = {} but env depth is {}",
                    p.up,
                    cx.chain.len() - 1
                ),
            );
            return None;
        }
        let Some(ai) = cx.chain[up].autos.get(p.id) else {
            self.err_at(
                Some(cx),
                VerifyErrorKind::OutOfRange,
                format!("auto a{} (up {}) out of range", p.id.as_u32(), p.up),
            );
            return None;
        };
        let (ty, arr) = (ai.ty, ai.array.clone());
        self.sel_ty(cx, Some(ty), Some(arr.as_ref()), &p.sel, allow_array)
    }

    fn operand_ty(&mut self, cx: &BodyCx<'_>, op: &Operand, allow_array: bool) -> Option<VType> {
        match op {
            Operand::Const(c) => {
                if self.d.consts.contains(*c) {
                    Some(self.d.consts.ty(*c))
                } else {
                    self.err_at(
                        Some(cx),
                        VerifyErrorKind::OutOfRange,
                        format!("const c{} out of range", c.as_u32()),
                    );
                    None
                }
            }
            Operand::Sig(p) => {
                self.check_not_driver_slot(cx, p.slot, "an operand");
                self.sig_ty(cx, p, allow_array)
            }
            Operand::Temp(t) => self.temp_ty(cx, *t),
            Operand::Auto(p) => self.auto_ty(cx, p, allow_array),
        }
    }

    fn place_ty(&mut self, cx: &BodyCx<'_>, p: &Place) -> Option<VType> {
        match p {
            Place::Sig(s) => {
                if cx.is_sysargs() {
                    self.check_sysargs_store(cx, s.slot);
                }
                self.check_sig_write(cx, s, false);
                self.sig_ty(cx, s, false)
            }
            Place::Temp(t) => self.temp_ty(cx, *t),
            Place::Auto(a) => self.auto_ty(cx, a, false),
        }
    }

    fn check_sysargs_store(&mut self, cx: &BodyCx<'_>, s: LocalSigId) {
        let kind = self.view(cx.spec, s).map(|v| v.kind);
        if kind != Some(SignalKind::SubrStatic) {
            self.err_at(
                Some(cx),
                VerifyErrorKind::SysArgsSideEffect,
                format!("SysArgs body writes non-SubrStatic signal s{}", s.as_u32()),
            );
        }
    }

    fn expect_shape(
        &mut self,
        cx: &BodyCx<'_>,
        what: &str,
        got: Option<VType>,
        want: Option<VType>,
    ) {
        if let (Some(g), Some(w)) = (got, want)
            && !g.same_shape(w)
        {
            self.err_at(
                Some(cx),
                VerifyErrorKind::TypeMismatch,
                format!("{what}: {g} vs {w}"),
            );
        }
    }

    fn str_ok(&self, body: &Body, r: StrRange) -> bool {
        r.get(&body.strs).is_some()
    }

    fn scope_ok(&self, s: MirScopeId) -> bool {
        s.index() < self.d.scopes.len()
    }

    /// 特殊化 `spec` の本体から見た参照 `t` の相手の特殊化 (M1-T24)。`Hier` は `spec` の全インスタンス
    /// から見た相手が同じ特殊化であること。`spec` のインスタンスが無ければ `Ok(None)` (検査を省く)。
    fn target_spec(
        &self,
        spec: MirSpecId,
        t: InstTarget,
    ) -> Result<Option<MirSpecId>, (VerifyErrorKind, String)> {
        match t {
            InstTarget::Same => Ok(Some(spec)),
            InstTarget::Hier(r) => {
                if r.as_u32() >= self.d.specs[spec].n_refs {
                    return Err((
                        VerifyErrorKind::OutOfRange,
                        format!("inst ref r{} out of range", r.as_u32()),
                    ));
                }
                match self.ref_specs.get(&(spec, r.as_u32())) {
                    None => Ok(None),
                    Some(RefSpec::One(ts)) => Ok(Some(*ts)),
                    Some(RefSpec::Mixed(iid)) => Err((
                        VerifyErrorKind::Structure,
                        format!(
                            "inst{}: ref r{} targets an instance of another spec than other \
                             instances do",
                            iid.as_u32(),
                            r.as_u32()
                        ),
                    )),
                }
            }
        }
    }

    /// スコープの引数 (M1-T24): スコープが範囲の中で、相手のインスタンスの特殊化のスコープ。
    fn scope_ref_ok(&self, spec: MirSpecId, r: ScopeRef) -> Result<(), (VerifyErrorKind, String)> {
        if !self.scope_ok(r.scope) {
            return Err((VerifyErrorKind::OutOfRange, "scope out of range".into()));
        }
        if let Some(ts) = self.target_spec(spec, r.inst)?
            && self.d.scopes[r.scope].spec != ts
        {
            return Err((
                VerifyErrorKind::Structure,
                format!(
                    "scope{} is not a scope of the target instance's spec{}",
                    r.scope.as_u32(),
                    ts.as_u32()
                ),
            ));
        }
        Ok(())
    }

    /// 信号の引数 (M1-T24): 局所番号が相手のインスタンスの特殊化の `n_slots` の中。
    ///
    /// 可視性 (M1-T24 レビュー M-1): `spec` の全インスタンスについて、相手のインスタンス `target` の
    /// 局所番号 `slot` の信号が `target` で名前を持つこと (宣言したインスタンスが `target`、または
    /// `target` のポートコラプスの別名を持つ)。VCD はその名前で `$var` を出すため。
    fn sig_ref_ok(&self, spec: MirSpecId, r: SigRef) -> Result<(), (VerifyErrorKind, String)> {
        let d = self.d;
        let Some(ts) = self.target_spec(spec, r.inst)? else {
            return Ok(());
        };
        if r.slot.as_u32() >= d.specs[ts].n_slots {
            return Err((
                VerifyErrorKind::OutOfRange,
                format!(
                    "slot s{} out of range of the target spec{}",
                    r.slot.as_u32(),
                    ts.as_u32()
                ),
            ));
        }
        for (iid, inst) in d.insts.iter_enumerated() {
            if inst.spec != spec {
                continue;
            }
            let target = match r.inst {
                InstTarget::Same => Some(iid),
                InstTarget::Hier(rr) => d
                    .inst_refs
                    .get((inst.refs.start + rr.as_u32()) as usize)
                    .copied(),
            };
            let Some(target) = target else { continue };
            let Some(ti) = d.insts.get(target) else {
                continue;
            };
            let Some(e) = d
                .inst_slots
                .get((ti.slots.start + r.slot.as_u32()) as usize)
            else {
                continue;
            };
            let Some(si) = d.signals.get(e.sig) else {
                continue;
            };
            if si.kind == SignalKind::DriverSlot {
                return Err((
                    VerifyErrorKind::DriverPlace,
                    format!(
                        "signal reference s{} is a driver slot in inst{}",
                        r.slot.as_u32(),
                        target.as_u32()
                    ),
                ));
            }
            if si.inst != target && !si.aliases.iter().any(|a| a.inst == target) {
                return Err((
                    VerifyErrorKind::Structure,
                    format!(
                        "inst{}: signal reference s{} resolves to signal{} that has no name in \
                         inst{}",
                        iid.as_u32(),
                        r.slot.as_u32(),
                        e.sig.as_u32(),
                        target.as_u32()
                    ),
                ));
            }
        }
        Ok(())
    }

    /// システムタスク・関数の引数の列を検査する (M1-T23)。戻り値は各引数の値の型
    /// (`Val` と `Out` だけ。他は `None`)。
    fn check_sys_args(
        &mut self,
        cx: &BodyCx<'_>,
        name: &str,
        rule: &ArgRule,
        noop: bool,
        args: &[SysArg],
        vpos: &[usize],
    ) -> Vec<Option<VType>> {
        use VerifyErrorKind as K;
        let mut tys = Vec::with_capacity(args.len());
        if !rule.accepts_count(args.len()) {
            self.err_at(
                Some(cx),
                K::SysCallArgs,
                format!("{name}: {} arguments", args.len()),
            );
        }
        for (i, a) in args.iter().enumerate() {
            let kind = rule.kind_of(i);
            let dir = kind.map(ArgKind::dir);
            let bad = |v: &mut Self, what: &str| {
                v.err_at(
                    Some(cx),
                    K::SysArgKind,
                    format!("{name}: argument {i} cannot be {what} (expects {kind:?})"),
                )
            };
            // 書き戻し・メモリ・参照の位置には必ずそれを置く。
            match (dir, a) {
                // §20.4.1: `$printtimescale` の引数はモジュールのスコープだけ (信号は取らない。m-1)。
                (_, SysArg::Sig(_)) if name == SysTaskId::PrintTimescale.name() => {
                    bad(self, "a signal reference ($printtimescale takes a scope)")
                }
                (Some(ArgDir::Out), SysArg::Out(_))
                | (Some(ArgDir::Mem), SysArg::Mem(_))
                | (Some(ArgDir::Ref), SysArg::Scope(_) | SysArg::Sig(_)) => {}
                (Some(ArgDir::Out), _) => bad(self, "an input (needs SysArg::Out)"),
                (Some(ArgDir::Mem), _) => bad(self, "an input (needs SysArg::Mem)"),
                (Some(ArgDir::Ref), _) if !noop => {
                    bad(self, "a value (needs SysArg::Scope or SysArg::Sig)")
                }
                (_, SysArg::Out(_)) => bad(self, "an output (SysArg::Out)"),
                (_, SysArg::Mem(_)) => bad(self, "a memory (SysArg::Mem)"),
                (_, SysArg::Sig(_)) if !noop => bad(self, "a signal reference (SysArg::Sig)"),
                _ => {}
            }
            let ty = match a {
                SysArg::Val(o) => self.operand_ty(cx, o, noop),
                SysArg::Sig(r) => {
                    if let Err((k, e)) = self.sig_ref_ok(cx.spec, *r) {
                        self.err_at(Some(cx), k, format!("{name}: argument {i}: {e}"));
                    }
                    None
                }
                SysArg::Out(p) => self.place_ty(cx, p),
                SysArg::Str(r) => {
                    if !self.str_ok(cx.body(), *r) {
                        self.err_at(Some(cx), K::OutOfRange, "string range out of Body::strs");
                    }
                    let ok = noop
                        || matches!(
                            kind,
                            Some(ArgKind::Str | ArgKind::Formatted | ArgKind::Value)
                        );
                    if !ok {
                        bad(self, "a string literal");
                    }
                    None
                }
                SysArg::Scope(sc) => {
                    if let Err((k, e)) = self.scope_ref_ok(cx.spec, *sc) {
                        self.err_at(Some(cx), k, format!("{name}: argument {i}: {e}"));
                    }
                    let ok =
                        noop || matches!(kind, Some(ArgKind::ScopeOrSignal | ArgKind::Formatted));
                    if !ok {
                        bad(self, "a scope");
                    }
                    None
                }
                SysArg::Empty => {
                    if !(noop || kind == Some(ArgKind::Formatted)) {
                        bad(self, "empty");
                    }
                    None
                }
                SysArg::StrengthOf { place } => {
                    if !vpos.contains(&i) {
                        bad(self, "StrengthOf (only a %v argument)");
                    }
                    if let Err((k, e)) = self.strength_place_ok(cx.spec, cx.body(), place) {
                        self.err_at(Some(cx), k, format!("{name}: argument {i}: {e}"));
                    }
                    None
                }
                SysArg::Mem(slot) => {
                    self.check_not_driver_slot(cx, *slot, "a memory argument");
                    if slot.as_u32() >= self.d.specs[cx.spec].n_slots {
                        self.err_at(
                            Some(cx),
                            K::OutOfRange,
                            format!("slot s{} out of range", slot.as_u32()),
                        );
                    } else if let Some(v) = self.view(cx.spec, *slot)
                        && v.array.is_none()
                    {
                        self.err_at(
                            Some(cx),
                            K::SysArgKind,
                            format!(
                                "{name}: argument {i}: s{} is not a memory (unpacked array)",
                                slot.as_u32()
                            ),
                        );
                    }
                    None
                }
            };
            tys.push(ty);
        }
        tys
    }

    /// 書式の検査 (`fmt` と表の書式付きの引数の位置、`FormatSpec.n_args`)。
    fn check_sys_fmt(
        &mut self,
        cx: &BodyCx<'_>,
        id: SysTaskId,
        fmt: Option<FmtId>,
        args: &[SysArg],
    ) {
        use VerifyErrorKind as K;
        let info = id.info();
        match (fmt, info.args.format_start()) {
            (Some(f), Some(start)) => match self.d.formats.get(f) {
                None => self.err_at(Some(cx), K::OutOfRange, "format out of range"),
                Some(spec) => {
                    if spec.n_args as usize + start != args.len() {
                        self.err_at(
                            Some(cx),
                            K::SysCallArgs,
                            format!(
                                "{}: format has {} args, call has {}",
                                info.name,
                                spec.n_args,
                                args.len()
                            ),
                        );
                    }
                }
            },
            (Some(_), None) => {
                self.err_at(
                    Some(cx),
                    K::SysCallArgs,
                    format!("{} takes no format", info.name),
                );
            }
            (None, Some(start)) => {
                // 書式が文字列リテラルでない `$sformat` (§21.3.3) だけは実行時に解析する。
                let runtime_fmt =
                    id == SysTaskId::SFormat && matches!(args.get(start), Some(SysArg::Val(_)));
                if !runtime_fmt && info.support != Support::NoOp {
                    self.err_at(
                        Some(cx),
                        K::SysCallArgs,
                        format!("{} needs a FormatSpec", info.name),
                    );
                }
            }
            (None, None) => {}
        }
        if id == SysTaskId::SFormat && fmt.is_some() && matches!(args.get(1), Some(SysArg::Val(_)))
        {
            self.err_at(
                Some(cx),
                K::SysCallArgs,
                "$sformat with a non-literal format must have fmt: None (parsed at run time)",
            );
        }
    }

    fn args_of<'b>(&mut self, cx: &'b BodyCx<'_>, r: crate::ir::ArgRange) -> Option<&'b [Operand]> {
        let a = r.get(&cx.chain[0].args);
        if a.is_none() {
            self.err_at(
                Some(cx),
                VerifyErrorKind::OutOfRange,
                format!("argument range {}..+{} out of Body::args", r.start, r.len),
            );
        }
        a
    }

    // ---- 命令 ----

    fn check_inst(&mut self, cx: &BodyCx<'_>, inst: &Inst) {
        use VerifyErrorKind as K;
        match inst {
            Inst::Op { dst, op, args, ty } => {
                let Some(ops) = args.get(&cx.chain[0].args) else {
                    self.err_at(
                        Some(cx),
                        K::OutOfRange,
                        "Op argument range out of Body::args",
                    );
                    return;
                };
                let tys: Vec<Option<VType>> =
                    ops.iter().map(|o| self.operand_ty(cx, o, false)).collect();
                let dt = self.place_ty(cx, dst);
                self.expect_shape(cx, "Op dst", dt, Some(*ty));
                if let Some(tys) = tys.into_iter().collect::<Option<Vec<_>>>()
                    && let Err(e) = check_op(*op, &tys, *ty)
                {
                    self.err_at(Some(cx), K::TypeMismatch, e);
                }
            }
            Inst::Store { dst, src, driver } => {
                if cx.is_sysargs() {
                    self.check_sysargs_store(cx, dst.slot);
                }
                self.check_drive_store(cx, dst);
                let dt = self.sig_ty(cx, dst, false);
                let st = self.operand_ty(cx, src, false);
                self.expect_shape(cx, "Store", st, dt);
                if driver.is_some_and(|x| x.index() >= self.d.drivers.len()) {
                    self.err_at(Some(cx), K::OutOfRange, "driver out of range");
                }
            }
            Inst::ScheduleNba { dst, src, delay } => {
                if cx.is_sysargs() {
                    self.err_at(
                        Some(cx),
                        K::SysArgsSideEffect,
                        "ScheduleNba in SysArgs body",
                    );
                }
                self.check_sig_write(cx, dst, false);
                let dt = self.sig_ty(cx, dst, false);
                let st = self.operand_ty(cx, src, false);
                self.expect_shape(cx, "ScheduleNba", st, dt);
                if let Some(dl) = delay
                    && let Some(t) = self.operand_ty(cx, dl, false)
                    && !is_num(t)
                {
                    self.err_at(Some(cx), K::TypeMismatch, format!("NBA delay type {t}"));
                }
            }
            Inst::Trigger { ev } => {
                if cx.is_sysargs() {
                    self.err_at(Some(cx), K::SysArgsSideEffect, "Trigger in SysArgs body");
                }
                if let Some(t) = self.slot_ty(cx, *ev)
                    && t != VType::Event
                {
                    self.err_at(
                        Some(cx),
                        K::TypeMismatch,
                        format!("Trigger of non-event ({t})"),
                    );
                }
            }
            Inst::SysTask { id, fmt, args } => {
                let info = id.info();
                if !matches!(info.exec, TaskExec::Immediate) {
                    self.err_at(
                        Some(cx),
                        K::StrobeTarget,
                        format!("{} must be lowered to Strobe/Monitor", info.name),
                    );
                }
                let Some(sargs) = args.get(&cx.chain[0].sys_args) else {
                    self.err_at(
                        Some(cx),
                        K::OutOfRange,
                        format!(
                            "sys argument range {}..+{} out of Body::sys_args",
                            args.start, args.len
                        ),
                    );
                    return;
                };
                let noop = info.support == Support::NoOp;
                let vpos = match (fmt, info.args.format_start()) {
                    (Some(f), Some(start)) => self
                        .d
                        .formats
                        .get(*f)
                        .map(|sp| strength_positions(sp, start))
                        .unwrap_or_default(),
                    _ => Vec::new(),
                };
                self.check_sys_args(cx, info.name, &info.args, noop, sargs, &vpos);
                self.check_sys_fmt(cx, *id, *fmt, sargs);
            }
            Inst::SysFunc { id, dst, args } => {
                let info = id.info();
                let Some(sargs) = args.get(&cx.chain[0].sys_args) else {
                    self.err_at(
                        Some(cx),
                        K::OutOfRange,
                        format!(
                            "sys argument range {}..+{} out of Body::sys_args",
                            args.start, args.len
                        ),
                    );
                    return;
                };
                let tys = self.check_sys_args(cx, info.name, &info.args, false, sargs, &[]);
                let dt = self.place_ty(cx, dst);
                let arg0 = tys.first().copied().flatten();
                if tys.is_empty() || arg0.is_some() {
                    match info.ret_type(arg0) {
                        Some(rt) => self.expect_shape(cx, info.name, dt, Some(rt)),
                        None => self.err_at(
                            Some(cx),
                            K::TypeMismatch,
                            format!("{}: bad argument type", info.name),
                        ),
                    }
                }
            }
            Inst::Strobe { func } | Inst::Monitor { func } => {
                if cx.is_sysargs() {
                    self.err_at(
                        Some(cx),
                        K::SysArgsSideEffect,
                        "Strobe/Monitor in SysArgs body",
                    );
                }
                let want = if matches!(inst, Inst::Strobe { .. }) {
                    TaskExec::Strobe
                } else {
                    TaskExec::Monitor
                };
                match self.d.funcs.get(*func) {
                    None => {
                        self.err_at(Some(cx), K::OutOfRange, "Strobe/Monitor func out of range")
                    }
                    Some(f) => {
                        let ok = matches!(&f.kind, FuncKind::SysArgs { sys, .. } if sys.info().exec == want);
                        if !ok {
                            self.err_at(
                                Some(cx),
                                K::StrobeTarget,
                                format!("func{} is not a {want:?} SysArgs", func.as_u32()),
                            );
                        }
                        if f.spec != cx.spec {
                            self.err_at(
                                Some(cx),
                                K::Structure,
                                "Strobe/Monitor func of another spec",
                            );
                        }
                    }
                }
            }
            Inst::DriveDelayed { dst, src, delay } => self.check_drive_delayed(cx, dst, src, delay),
            Inst::DrivePart {
                slot,
                pos,
                width,
                src,
                delay,
            } => self.check_drive_part(cx, *slot, *pos, *width, src, delay.as_ref()),
            Inst::Force { site, src } => {
                self.check_override_inst(cx, *site, Some(OverrideKind::Force), Some(src))
            }
            Inst::Release { site } => {
                self.check_override_inst(cx, *site, Some(OverrideKind::Force), None)
            }
            Inst::ProcAssign { site, src } => {
                self.check_override_inst(cx, *site, Some(OverrideKind::Assign), Some(src))
            }
            Inst::Deassign { site } => {
                self.check_override_inst(cx, *site, Some(OverrideKind::Assign), None)
            }
            Inst::OverrideWrite { site, src } => {
                if !matches!(cx.role, BodyRole::Proc(ProcKind::Override { site: s }) if s == *site)
                {
                    self.err_at(
                        Some(cx),
                        K::MisplacedOverrideWrite,
                        format!(
                            "OverrideWrite site{} outside the ProcKind::Override body of that site",
                            site.as_u32()
                        ),
                    );
                }
                self.check_override_inst(cx, *site, None, Some(src));
            }
        }
    }

    fn check_block(&mut self, cx: &BodyCx<'_>, b: BlockId) {
        if b.index() >= cx.body().blocks.len() {
            self.err_at(
                Some(cx),
                VerifyErrorKind::OutOfRange,
                format!("block bb{} out of range", b.as_u32()),
            );
        }
    }

    fn suspend_here(&mut self, cx: &BodyCx<'_>, what: &str) {
        if cx.no_suspend() {
            self.err_at(
                Some(cx),
                VerifyErrorKind::SuspendInFunction,
                format!("{what} in function/SysArgs body"),
            );
        }
    }

    fn check_term(&mut self, cx: &BodyCx<'_>, t: &Terminator) {
        use VerifyErrorKind as K;
        for s in t.successors() {
            self.check_block(cx, s);
        }
        match t {
            Terminator::Jump(_) => {}
            Terminator::Branch { cond, .. } => {
                if let Some(ct) = self.operand_ty(cx, cond, false)
                    && ct.width() != Some(1)
                {
                    self.err_at(
                        Some(cx),
                        K::TypeMismatch,
                        format!("branch condition must be 1-bit, got {ct}"),
                    );
                }
            }
            Terminator::Switch { sel, arms, .. } => {
                let st = self.operand_ty(cx, sel, false);
                for (items, _) in arms {
                    for it in items {
                        let ty = self.operand_ty(cx, it, false);
                        if let (Some(a), Some(b)) = (st, ty) {
                            let ok = (a == VType::Real && b == VType::Real)
                                || matches!((a.width(), b.width()), (Some(x), Some(y)) if x == y);
                            if !ok {
                                self.err_at(
                                    Some(cx),
                                    K::TypeMismatch,
                                    format!("case item {b} vs selector {a}"),
                                );
                            }
                        }
                    }
                }
            }
            Terminator::Call {
                func,
                target,
                args,
                ret,
                outs,
                ..
            } => self.check_call(cx, *func, *target, *args, ret.as_ref(), outs),
            Terminator::Return => {
                if !matches!(cx.role, BodyRole::Func(_)) {
                    self.err_at(Some(cx), K::MisplacedReturn, "Return in a process body");
                }
            }
            Terminator::Delay { amount, .. } => {
                self.suspend_here(cx, "Delay");
                if let Some(at) = self.operand_ty(cx, amount, false)
                    && !is_num(at)
                {
                    self.err_at(Some(cx), K::TypeMismatch, format!("delay type {at}"));
                }
            }
            Terminator::WaitEvent { sens, .. } => {
                self.suspend_here(cx, "WaitEvent");
                self.check_sens(cx, *sens);
            }
            Terminator::WaitStatic => {
                if !matches!(
                    cx.role,
                    BodyRole::Proc(ProcKind::ContAssign { .. } | ProcKind::PortConn { .. })
                ) {
                    self.err_at(
                        Some(cx),
                        K::MisplacedWaitStatic,
                        "WaitStatic outside ContAssign/PortConn body",
                    );
                }
            }
            Terminator::Fork { children, .. } => {
                self.suspend_here(cx, "Fork");
                for &c in children {
                    match self.d.procs.get(c) {
                        None => self.err_at(
                            Some(cx),
                            K::OutOfRange,
                            format!("fork child proc{} out of range", c.as_u32()),
                        ),
                        Some(p) => match p.kind {
                            ProcKind::ForkChild { parent } => {
                                if parent != cx.code {
                                    self.err_at(
                                        Some(cx),
                                        K::ForkChildWrongParent,
                                        format!(
                                            "fork child proc{} has parent {parent:?}",
                                            c.as_u32()
                                        ),
                                    );
                                }
                                if p.spec != cx.spec {
                                    self.err_at(
                                        Some(cx),
                                        K::Structure,
                                        "fork child of another spec",
                                    );
                                }
                            }
                            _ => self.err_at(
                                Some(cx),
                                K::ForkChildNotChild,
                                format!("fork child proc{} is {:?}", c.as_u32(), p.kind),
                            ),
                        },
                    }
                }
            }
            Terminator::Halt => {
                if !matches!(cx.role, BodyRole::Proc(_)) {
                    self.err_at(Some(cx), K::MisplacedHalt, "Halt in a function/task body");
                }
            }
        }
    }

    fn check_call(
        &mut self,
        cx: &BodyCx<'_>,
        func: crate::ids::FuncId,
        target: CallTarget,
        args: crate::ir::ArgRange,
        ret: Option<&Place>,
        outs: &[(u32, Place)],
    ) {
        use VerifyErrorKind as K;
        let d = self.d;
        let Some(f) = d.funcs.get(func) else {
            self.err_at(
                Some(cx),
                K::OutOfRange,
                format!("call of func{} out of range", func.as_u32()),
            );
            return;
        };
        match &f.kind {
            FuncKind::SysArgs { .. } => {
                self.err_at(
                    Some(cx),
                    K::StrobeTarget,
                    "SysArgs function is called only by the runtime",
                );
                return;
            }
            FuncKind::Task => self.suspend_here(cx, "task call"),
            FuncKind::Function => {}
        }
        match target {
            CallTarget::Same => {
                if f.spec != cx.spec {
                    self.err_at(
                        Some(cx),
                        K::Structure,
                        "Call(Same) of a function of another spec",
                    );
                }
            }
            CallTarget::Hier(r) => match self.target_spec(cx.spec, target) {
                Err((k, e)) => self.err_at(Some(cx), k, e),
                Ok(Some(ts)) if ts != f.spec => self.err_at(
                    Some(cx),
                    K::Structure,
                    format!(
                        "hierarchical call target r{} has a different spec",
                        r.as_u32()
                    ),
                ),
                Ok(_) => {}
            },
        }
        let Some(ops) = self.args_of(cx, args) else {
            return;
        };
        let ins: Vec<_> = f.params.iter().filter(|p| p.dir.passes_in()).collect();
        if ops.len() != ins.len() {
            self.err_at(
                Some(cx),
                K::CallArity,
                format!(
                    "call of func{}: {} arguments for {} input/inout params",
                    func.as_u32(),
                    ops.len(),
                    ins.len()
                ),
            );
        } else {
            for (i, (o, p)) in ops.iter().zip(ins.iter()).enumerate() {
                if let Some(t) = self.operand_ty(cx, o, false)
                    && !t.same_shape(p.ty)
                {
                    self.err_at(
                        Some(cx),
                        K::CallArgType,
                        format!("argument {i}: {t} vs param {}", p.ty),
                    );
                }
            }
        }
        match (ret, f.ret) {
            (Some(_), None) => self.err_at(
                Some(cx),
                K::CallArity,
                "return value of a function without one",
            ),
            (Some(p), Some((rt, _))) => {
                if let Some(t) = self.place_ty(cx, p)
                    && !t.same_shape(rt)
                {
                    self.err_at(
                        Some(cx),
                        K::CallArgType,
                        format!("return place {t} vs {rt}"),
                    );
                }
            }
            _ => {}
        }
        let mut seen = vec![false; f.params.len()];
        for (k, p) in outs {
            let Some(param) = f.params.get(*k as usize) else {
                self.err_at(
                    Some(cx),
                    K::CallArgType,
                    format!("output index {k} out of range"),
                );
                continue;
            };
            if !param.dir.passes_out() {
                self.err_at(
                    Some(cx),
                    K::CallArgType,
                    format!("param {k} is not output/inout"),
                );
            }
            if std::mem::replace(&mut seen[*k as usize], true) {
                self.err_at(
                    Some(cx),
                    K::CallArgType,
                    format!("param {k} written back twice"),
                );
            }
            if let Some(t) = self.place_ty(cx, p)
                && !t.same_shape(param.ty)
            {
                self.err_at(
                    Some(cx),
                    K::CallArgType,
                    format!("output {k}: place {t} vs param {}", param.ty),
                );
            }
        }
    }
}
