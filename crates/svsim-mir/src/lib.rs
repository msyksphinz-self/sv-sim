//! sv-sim の MIR の定義: `VType`、ID 型、命令、`Body`、配置、書式、システムタスク・関数の表、検証器、表示 (M1b)。
//!
//! 設計は `docs/milestones/M1/plan.md` §5 を参照。この crate は**定義だけ**を持ち (Q-3、R-4)、
//! ELAB → MIR の変換は svsim-mirgen が行う。sema・elab・runtime・interp・(M5 の) jit がこの crate に依存する。
//!
//! - [`ids`] — ID 型 (plan.md §5.1。M1-T1)
//! - [`vtype`] — 値の型 [`VType`] (plan.md §4.3、Q-3。M1-T1)
//! - [`ir`]、[`layout`]、[`fmt`]、[`systask`]、[`verify`](mod@verify)、[`print`](mod@print) — M1-T14a
//! - [`sens`] — 連続代入・ポート接続の静的な感度の表 (信号のビットの範囲 → 本体。M2-T11d)
//! - [`net`] — ネットの表 (解決単位・ドライバの枠・ゲート・スイッチ網。`docs/milestones/M2/plan.md` §4。M2-T3a)

#![forbid(unsafe_code)]

pub mod fmt;
pub mod ids;
pub mod ir;
pub mod layout;
pub mod net;
pub mod print;
pub mod sens;
pub mod systask;
pub mod verify;
pub mod vtype;

pub use fmt::{
    ConvSpec, FmtArg, FmtConv, FmtItem, FmtPiece, FmtSyntax, FormatError, FormatErrorKind,
    FormatSpec, ParsedFormat, parse_format, unescape,
};
pub use ids::{
    AutoId, BlockId, CompId, ConstRef, DrivePosId, DriverId, DrvSlotId, FmtId, FuncId, GateId,
    InstId, InstRefId, LocalSigId, MirScopeId, MirSpecId, OverrideSiteId, ProcId, ProcInstId,
    SensId, SignalId, TempId, UnitId,
};
pub use ir::{
    ArgRange, AutoInfo, AutoPlace, BitSel, Block, Body, CallTarget, CaseKind, CodeRef, DebugInfo,
    DriverInfo, DriverKind, EdgeFilter, Func, FuncKind, InitAction, InitFill, Inst, InstInfo,
    InstLoc, InstTarget, Lifetime, MirDesign, MirOp, Operand, OverrideKind, OverrideSite, ParamDir,
    ParamInfo, ParamPlace, Place, Proc, ProcInst, ProcKind, ReduceOp, ScopeInfo, ScopeKind,
    ScopeRef, Sel, SensItem, SensList, SigPlace, SigRef, SignalAlias, SignalInfo, SignalKind,
    SlotEntry, SmallArgs, SpecInfo, Storage, StrRange, SysArg, SysArgRange, SysArgSlot, TempInfo,
    Terminator, TimeExp, Timescale, VarDecl, VcdVarType,
};
pub use layout::{
    ArrayLayout, ConstEntry, ConstPool, ElemPacking, FRAME_HEADER_WORDS, FrameBuilder,
    FrameClasses, FrameLayout, LayoutError,
};
pub use net::{
    BitSens, BitSensTable, CompNode, Component, DelaySpec, DriveTable, DriverSlot, GateInfo,
    GateKind, GateOut, GatePin, NetKind, NetSigInfo, NetTable, NetUnit, ResKind, ResMode, SigSeg,
    SlotFormat, StoreKind, SwitchCtl, SwitchInfo, SwitchKind, SwitchTerm, UnitMember, UnitTap,
};
pub use print::print_design;
pub use sens::{PartReaders, StaticSensTable};
pub use systask::{
    ArgDir, ArgKind, ArgRule, SYS_FUNCS, SYS_TASKS, Support, SysFuncId, SysFuncInfo, SysRet,
    SysTaskId, SysTaskInfo, TaskExec,
};
pub use verify::{VerifyError, VerifyErrorKind, verify};
pub use vtype::VType;
