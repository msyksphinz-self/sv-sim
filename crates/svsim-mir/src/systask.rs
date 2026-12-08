//! システムタスク・関数の表 [`SysTaskId`]/[`SysFuncId`] (IEEE 1800-2023 §20, §21、M1-T14a)。
//!
//! sema (名前の解決、引数の数と種類の検査、`TExpr.effects`)、mirgen (`Inst::SysTask`/`SysFunc`/
//! `Strobe`/`Monitor` への下ろし方)、runtime (実行) が同じ表を引く。
//!
//! - [`Support`] で M1 での扱いを区別する: 実行するもの (plan.md §1.3)、無害な no-op (VCS/Verdi 固有、
//!   PLAN §10.4)、未対応 (sema が `UN` 診断にする。ファイル I/O 等)。
//! - システム関数の [`SysFuncInfo::has_side_effects`] は `TExpr.effects` に入る (N-3)。真のものは
//!   `?:` の選ばれない枝や `&&`/`||` の短絡される右辺で呼ばれない。
//! - 表に無い名前は [`SysTaskId::from_name`]/[`SysFuncId::from_name`] が `None` を返す (sema が診断する)。

use svsim_logic::fmt::FmtRadix;

use crate::vtype::VType;

/// M1 での扱い。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Support {
    /// 実行する (plan.md §1.3)。
    Exec,
    /// 無害な no-op。初めて呼んだときに 1 回だけ注記を出す (VCS/Verdi 固有。PLAN §10.4)。
    NoOp,
    /// 未対応。sema が `UN` 診断にする。`until` は対応予定のマイルストーン。
    Unsupported {
        /// 対応予定 (`"M2"` 等)。
        until: &'static str,
    },
}

/// 引数 1 個の種類。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ArgKind {
    /// 任意の式の値。
    Value,
    /// 整数の式。
    Int,
    /// 実数の式 (整数は実数に変換する)。
    Real,
    /// 整数の定数式 (`$finish(n)`、`$timeformat` の数値)。
    ConstInt,
    /// 文字列 (文字列リテラル、または文字列を入れた整数の式)。
    Str,
    /// 書き込み先の変数 (inout/output。`$random(seed)` の seed、`$value$plusargs` の結果)。
    Lvalue,
    /// unpacked 配列の変数全体 (`$readmemh` のメモリ)。
    Memory,
    /// スコープ (モジュールのインスタンス) または信号の階層名 (`$dumpvars`、`$printtimescale`)。
    ScopeOrSignal,
    /// 書式付きの引数の列 (§21.2.1)。表示系のタスクの引数すべて。[`crate::fmt::FormatSpec::from_args`] で解析する。
    Formatted,
}

/// 引数の受け渡しの向き (MIR の [`crate::ir::SysArg`] の種類を決める。M1-T23)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ArgDir {
    /// 入力 (値・文字列リテラル・スコープ・空の引数)。
    In,
    /// 書き戻し (`SysArg::Out`)。runtime が作業領域に書き、backend が書き戻す。inout (`$random` の seed) も
    /// これ (backend は今の値を作業領域に読んでから渡す)。
    Out,
    /// メモリ全体 (`SysArg::Mem`)。runtime が要素を書く。
    Mem,
    /// スコープまたは信号そのものの参照 (`SysArg::Scope` か `SysArg::Sig`。値を読まない)。
    /// `$dumpvars` のスコープ・信号の引数 (§21.7.1.2)、`$printtimescale` の引数 (§20.4.1)。M1-T24。
    Ref,
}

impl ArgKind {
    /// 受け渡しの向き: [`ArgKind::Lvalue`] は書き戻し、[`ArgKind::Memory`] はメモリ、
    /// [`ArgKind::ScopeOrSignal`] は参照、それ以外は入力。
    pub const fn dir(self) -> ArgDir {
        match self {
            ArgKind::Lvalue => ArgDir::Out,
            ArgKind::Memory => ArgDir::Mem,
            ArgKind::ScopeOrSignal => ArgDir::Ref,
            _ => ArgDir::In,
        }
    }
}

/// 引数の規則。`kinds[i]` が i 番目の引数の種類、`kinds` を超えた分は `rest` (無ければ不可)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ArgRule {
    /// 最小の個数。
    pub min: u8,
    /// 最大の個数 (`None` は上限なし)。
    pub max: Option<u8>,
    /// 先頭からの引数の種類。
    pub kinds: &'static [ArgKind],
    /// 残りの引数の種類。
    pub rest: Option<ArgKind>,
}

impl ArgRule {
    const fn fixed(kinds: &'static [ArgKind]) -> Self {
        ArgRule {
            min: kinds.len() as u8,
            max: Some(kinds.len() as u8),
            kinds,
            rest: None,
        }
    }

    const fn range(min: u8, kinds: &'static [ArgKind]) -> Self {
        ArgRule {
            min,
            max: Some(kinds.len() as u8),
            kinds,
            rest: None,
        }
    }

    const FORMATTED: ArgRule = ArgRule {
        min: 0,
        max: None,
        kinds: &[],
        rest: Some(ArgKind::Formatted),
    };

    const NONE: ArgRule = ArgRule::fixed(&[]);

    /// 引数の個数 `n` を受け付けるか。
    pub fn accepts_count(&self, n: usize) -> bool {
        n >= usize::from(self.min) && self.max.is_none_or(|m| n <= usize::from(m))
    }

    /// i 番目の引数の種類 (受け付けない位置なら `None`)。
    pub fn kind_of(&self, i: usize) -> Option<ArgKind> {
        if self.max.is_some_and(|m| i >= usize::from(m)) {
            return None;
        }
        self.kinds.get(i).copied().or(self.rest)
    }

    /// i 番目の引数の受け渡しの向き (受け付けない位置なら `None`)。
    pub fn dir_of(&self, i: usize) -> Option<ArgDir> {
        self.kind_of(i).map(ArgKind::dir)
    }

    /// 書式付きの引数の列を含むか。
    pub fn is_formatted(&self) -> bool {
        self.format_start().is_some()
    }

    /// 書式付きの引数の列が始まる位置 (`$display` は 0、`$swrite`/`$sformat`/`$fdisplay` は 1)。
    /// [`crate::fmt::FormatSpec`] はこの位置以降の引数を対象にする (`FormatSpec.n_args` = 引数の数 − この値)。
    pub fn format_start(&self) -> Option<usize> {
        self.kinds.iter().position(|k| *k == ArgKind::Formatted).or(
            if self.rest == Some(ArgKind::Formatted) {
                Some(self.kinds.len())
            } else {
                None
            },
        )
    }
}

/// システムタスクの実行の仕方 (mirgen の下ろし方)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TaskExec {
    /// その場で完結する (`Inst::SysTask`)。
    Immediate,
    /// `$strobe` 系: 合成関数 (`FuncKind::SysArgs`) + `Inst::Strobe` (B-2)。
    Strobe,
    /// `$monitor` 系: 合成関数 + `Inst::Monitor` (B-2)。
    Monitor,
}

/// システムタスクの表の 1 行。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SysTaskInfo {
    /// ID。
    pub id: SysTaskId,
    /// 名前 (`$` を含む)。
    pub name: &'static str,
    /// 引数の規則。
    pub args: ArgRule,
    /// M1 での扱い。
    pub support: Support,
    /// 実行の仕方。
    pub exec: TaskExec,
    /// 書式の無い引数の既定の基数 (表示系だけ)。
    pub default_radix: Option<FmtRadix>,
    /// 最後に改行を出すか (`$display` 系、`$strobe` 系、`$monitor` 系)。
    pub newline: bool,
    /// 規格の条。
    pub clause: &'static str,
}

/// システム関数の戻り値の型の規則。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SysRet {
    /// 決まった型。
    Fixed(VType),
    /// 最初の引数と同じ幅・2/4 値で符号付き (`$signed`、§11.7)。
    ArgSigned,
    /// 最初の引数と同じ幅・2/4 値で符号なし (`$unsigned`、§11.7)。
    ArgUnsigned,
}

/// システム関数の表の 1 行。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SysFuncInfo {
    /// ID。
    pub id: SysFuncId,
    /// 名前 (`$` を含む)。
    pub name: &'static str,
    /// 引数の規則。
    pub args: ArgRule,
    /// 戻り値の型。
    pub ret: SysRet,
    /// M1 での扱い。
    pub support: Support,
    /// 副作用を持つか (`$random` の seed の更新、`$value$plusargs` の書き込み。N-3)。
    /// 真なら `TExpr.effects` が真になり、`?:`/`&&`/`||` で評価しない枝では呼ばない。
    pub has_side_effects: bool,
    /// 定数式の中で使えるか (§11.2.1 の定数のシステム関数呼び出し)。
    pub constant: bool,
    /// 規格の条。
    pub clause: &'static str,
}

macro_rules! sys_table {
    (
        $(#[$m:meta])* enum $Id:ident : $Info:ident, $TABLE:ident;
        $( $var:ident = $name:literal => { $($field:ident : $val:expr),* $(,)? } ),* $(,)?
    ) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
        #[repr(u16)]
        pub enum $Id {
            $(
                #[doc = concat!("`", $name, "`")]
                $var,
            )*
        }

        /// 表 (列挙子の順)。
        pub static $TABLE: &[$Info] = &[
            $( $Info { id: $Id::$var, name: $name, $($field: $val),* }, )*
        ];

        impl $Id {
            /// 名前 (`$` を含む) から引く。
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $( $name => Some($Id::$var), )*
                    _ => None,
                }
            }

            /// 表の行。
            pub fn info(self) -> &'static $Info {
                &$TABLE[self as usize]
            }

            /// 名前 (`$` を含む)。
            pub fn name(self) -> &'static str {
                self.info().name
            }

            /// すべての ID (列挙子の順)。
            pub fn all() -> impl Iterator<Item = $Id> {
                $TABLE.iter().map(|i| i.id)
            }
        }
    };
}

use ArgKind as K;

const EXEC: Support = Support::Exec;
const NOOP: Support = Support::NoOp;
const M2: Support = Support::Unsupported { until: "M2" };
const M3: Support = Support::Unsupported { until: "M3" };

const DEC: Option<FmtRadix> = Some(FmtRadix::Dec);
const BIN: Option<FmtRadix> = Some(FmtRadix::Bin);
const OCT: Option<FmtRadix> = Some(FmtRadix::Oct);
const HEX: Option<FmtRadix> = Some(FmtRadix::Hex);

const FMT: ArgRule = ArgRule::FORMATTED;
const IMM: TaskExec = TaskExec::Immediate;

/// ファイル記述子 + 書式付きの引数 (`$fdisplay` 等、M2)。
const FD_FMT: ArgRule = ArgRule {
    min: 1,
    max: None,
    kinds: &[K::Int],
    rest: Some(K::Formatted),
};
/// 出力先の変数 + 書式付きの引数 (`$swrite` 系、§21.3.3)。
const LV_FMT: ArgRule = ArgRule {
    min: 1,
    max: None,
    kinds: &[K::Lvalue],
    rest: Some(K::Formatted),
};
/// `$sformat(out, format, args…)` (§21.3.3): 出力先の変数、書式 (第 2 引数。必須。変数でもよい)、残りの引数。
const SFORMAT: ArgRule = ArgRule {
    min: 2,
    max: None,
    kinds: &[K::Lvalue, K::Formatted],
    rest: Some(K::Formatted),
};
/// `$readmemh(file, mem [, start [, end]])` (§21.4)。
const READMEM: ArgRule = ArgRule::range(2, &[K::Str, K::Memory, K::Int, K::Int]);
/// `$writememh(file, mem [, start [, end]])` (§21.4、M2)。
const WRITEMEM: ArgRule = READMEM;
/// `$dumpvars [(levels [, scope_or_signal …])]` (§21.7.1.2)。
const DUMPVARS: ArgRule = ArgRule {
    min: 0,
    max: None,
    kinds: &[K::ConstInt],
    rest: Some(K::ScopeOrSignal),
};
/// VCS/Verdi のタスクは引数を問わない。
const ANY: ArgRule = ArgRule {
    min: 0,
    max: None,
    kinds: &[],
    rest: Some(K::Value),
};

sys_table! {
    /// システムタスク (§20、§21)。
    enum SysTaskId: SysTaskInfo, SYS_TASKS;
    // ---- 表示 (§21.2) ----
    Display = "$display" => { args: FMT, support: EXEC, exec: IMM, default_radix: DEC, newline: true, clause: "21.2.1" },
    DisplayB = "$displayb" => { args: FMT, support: EXEC, exec: IMM, default_radix: BIN, newline: true, clause: "21.2.1" },
    DisplayO = "$displayo" => { args: FMT, support: EXEC, exec: IMM, default_radix: OCT, newline: true, clause: "21.2.1" },
    DisplayH = "$displayh" => { args: FMT, support: EXEC, exec: IMM, default_radix: HEX, newline: true, clause: "21.2.1" },
    Write = "$write" => { args: FMT, support: EXEC, exec: IMM, default_radix: DEC, newline: false, clause: "21.2.1" },
    WriteB = "$writeb" => { args: FMT, support: EXEC, exec: IMM, default_radix: BIN, newline: false, clause: "21.2.1" },
    WriteO = "$writeo" => { args: FMT, support: EXEC, exec: IMM, default_radix: OCT, newline: false, clause: "21.2.1" },
    WriteH = "$writeh" => { args: FMT, support: EXEC, exec: IMM, default_radix: HEX, newline: false, clause: "21.2.1" },
    Strobe = "$strobe" => { args: FMT, support: EXEC, exec: TaskExec::Strobe, default_radix: DEC, newline: true, clause: "21.2.2" },
    StrobeB = "$strobeb" => { args: FMT, support: EXEC, exec: TaskExec::Strobe, default_radix: BIN, newline: true, clause: "21.2.2" },
    StrobeO = "$strobeo" => { args: FMT, support: EXEC, exec: TaskExec::Strobe, default_radix: OCT, newline: true, clause: "21.2.2" },
    StrobeH = "$strobeh" => { args: FMT, support: EXEC, exec: TaskExec::Strobe, default_radix: HEX, newline: true, clause: "21.2.2" },
    Monitor = "$monitor" => { args: FMT, support: EXEC, exec: TaskExec::Monitor, default_radix: DEC, newline: true, clause: "21.2.3" },
    MonitorB = "$monitorb" => { args: FMT, support: EXEC, exec: TaskExec::Monitor, default_radix: BIN, newline: true, clause: "21.2.3" },
    MonitorO = "$monitoro" => { args: FMT, support: EXEC, exec: TaskExec::Monitor, default_radix: OCT, newline: true, clause: "21.2.3" },
    MonitorH = "$monitorh" => { args: FMT, support: EXEC, exec: TaskExec::Monitor, default_radix: HEX, newline: true, clause: "21.2.3" },
    MonitorOn = "$monitoron" => { args: ArgRule::NONE, support: EXEC, exec: IMM, default_radix: None, newline: false, clause: "21.2.3" },
    MonitorOff = "$monitoroff" => { args: ArgRule::NONE, support: EXEC, exec: IMM, default_radix: None, newline: false, clause: "21.2.3" },
    // ---- 制御 (§20.2) ----
    Finish = "$finish" => { args: ArgRule::range(0, &[K::ConstInt]), support: EXEC, exec: IMM, default_radix: None, newline: false, clause: "20.2" },
    Stop = "$stop" => { args: ArgRule::range(0, &[K::ConstInt]), support: EXEC, exec: IMM, default_radix: None, newline: false, clause: "20.2" },
    // ---- 文字列への書式化 (§21.3.3。plan.md v2.3 で M1 に追加) ----
    SWrite = "$swrite" => { args: LV_FMT, support: EXEC, exec: IMM, default_radix: DEC, newline: false, clause: "21.3.3" },
    SWriteB = "$swriteb" => { args: LV_FMT, support: EXEC, exec: IMM, default_radix: BIN, newline: false, clause: "21.3.3" },
    SWriteO = "$swriteo" => { args: LV_FMT, support: EXEC, exec: IMM, default_radix: OCT, newline: false, clause: "21.3.3" },
    SWriteH = "$swriteh" => { args: LV_FMT, support: EXEC, exec: IMM, default_radix: HEX, newline: false, clause: "21.3.3" },
    SFormat = "$sformat" => { args: SFORMAT, support: EXEC, exec: IMM, default_radix: DEC, newline: false, clause: "21.3.3" },
    // ---- 時間 (§20.4) ----
    TimeFormat = "$timeformat" => { args: ArgRule { min: 0, max: Some(4), kinds: &[K::ConstInt, K::ConstInt, K::Str, K::ConstInt], rest: None }, support: EXEC, exec: IMM, default_radix: None, newline: false, clause: "20.4.2" },
    PrintTimescale = "$printtimescale" => { args: ArgRule::range(0, &[K::ScopeOrSignal]), support: EXEC, exec: IMM, default_radix: None, newline: false, clause: "20.4.1" },
    // ---- メモリ (§21.4) ----
    ReadMemH = "$readmemh" => { args: READMEM, support: EXEC, exec: IMM, default_radix: None, newline: false, clause: "21.4" },
    ReadMemB = "$readmemb" => { args: READMEM, support: EXEC, exec: IMM, default_radix: None, newline: false, clause: "21.4" },
    WriteMemH = "$writememh" => { args: WRITEMEM, support: M2, exec: IMM, default_radix: None, newline: false, clause: "21.5" },
    WriteMemB = "$writememb" => { args: WRITEMEM, support: M2, exec: IMM, default_radix: None, newline: false, clause: "21.5" },
    // ---- VCD (§21.7) ----
    DumpFile = "$dumpfile" => { args: ArgRule::range(0, &[K::Str]), support: EXEC, exec: IMM, default_radix: None, newline: false, clause: "21.7.1.1" },
    DumpVars = "$dumpvars" => { args: DUMPVARS, support: EXEC, exec: IMM, default_radix: None, newline: false, clause: "21.7.1.2" },
    DumpOff = "$dumpoff" => { args: ArgRule::NONE, support: EXEC, exec: IMM, default_radix: None, newline: false, clause: "21.7.1.3" },
    DumpOn = "$dumpon" => { args: ArgRule::NONE, support: EXEC, exec: IMM, default_radix: None, newline: false, clause: "21.7.1.3" },
    DumpAll = "$dumpall" => { args: ArgRule::NONE, support: EXEC, exec: IMM, default_radix: None, newline: false, clause: "21.7.1.4" },
    DumpLimit = "$dumplimit" => { args: ArgRule::fixed(&[K::Int]), support: EXEC, exec: IMM, default_radix: None, newline: false, clause: "21.7.1.5" },
    DumpFlush = "$dumpflush" => { args: ArgRule::NONE, support: EXEC, exec: IMM, default_radix: None, newline: false, clause: "21.7.1.6" },
    // ---- VCS/Verdi 固有 (no-op、PLAN §10.4) ----
    FsdbDumpfile = "$fsdbDumpfile" => { args: ANY, support: NOOP, exec: IMM, default_radix: None, newline: false, clause: "-" },
    FsdbDumpvars = "$fsdbDumpvars" => { args: ANY, support: NOOP, exec: IMM, default_radix: None, newline: false, clause: "-" },
    FsdbDumpon = "$fsdbDumpon" => { args: ANY, support: NOOP, exec: IMM, default_radix: None, newline: false, clause: "-" },
    FsdbDumpoff = "$fsdbDumpoff" => { args: ANY, support: NOOP, exec: IMM, default_radix: None, newline: false, clause: "-" },
    VcdPlusOn = "$vcdpluson" => { args: ANY, support: NOOP, exec: IMM, default_radix: None, newline: false, clause: "-" },
    VcdPlusOff = "$vcdplusoff" => { args: ANY, support: NOOP, exec: IMM, default_radix: None, newline: false, clause: "-" },
    // ---- ファイル I/O・文字列 (§21.3。M2) ----
    FClose = "$fclose" => { args: ArgRule::fixed(&[K::Int]), support: M2, exec: IMM, default_radix: None, newline: false, clause: "21.3.1" },
    FDisplay = "$fdisplay" => { args: FD_FMT, support: M2, exec: IMM, default_radix: DEC, newline: true, clause: "21.3.2" },
    FDisplayB = "$fdisplayb" => { args: FD_FMT, support: M2, exec: IMM, default_radix: BIN, newline: true, clause: "21.3.2" },
    FDisplayO = "$fdisplayo" => { args: FD_FMT, support: M2, exec: IMM, default_radix: OCT, newline: true, clause: "21.3.2" },
    FDisplayH = "$fdisplayh" => { args: FD_FMT, support: M2, exec: IMM, default_radix: HEX, newline: true, clause: "21.3.2" },
    FWrite = "$fwrite" => { args: FD_FMT, support: M2, exec: IMM, default_radix: DEC, newline: false, clause: "21.3.2" },
    FWriteB = "$fwriteb" => { args: FD_FMT, support: M2, exec: IMM, default_radix: BIN, newline: false, clause: "21.3.2" },
    FWriteO = "$fwriteo" => { args: FD_FMT, support: M2, exec: IMM, default_radix: OCT, newline: false, clause: "21.3.2" },
    FWriteH = "$fwriteh" => { args: FD_FMT, support: M2, exec: IMM, default_radix: HEX, newline: false, clause: "21.3.2" },
    FStrobe = "$fstrobe" => { args: FD_FMT, support: M2, exec: IMM, default_radix: DEC, newline: true, clause: "21.3.2" },
    FMonitor = "$fmonitor" => { args: FD_FMT, support: M2, exec: IMM, default_radix: DEC, newline: true, clause: "21.3.2" },
    FFlush = "$fflush" => { args: ArgRule::range(0, &[K::Int]), support: M2, exec: IMM, default_radix: None, newline: false, clause: "21.3.6" },
    // ---- 重大度のタスク (§20.10。M3) ----
    Fatal = "$fatal" => { args: FMT, support: M3, exec: IMM, default_radix: DEC, newline: true, clause: "20.10" },
    Error = "$error" => { args: FMT, support: M3, exec: IMM, default_radix: DEC, newline: true, clause: "20.10" },
    Warning = "$warning" => { args: FMT, support: M3, exec: IMM, default_radix: DEC, newline: true, clause: "20.10" },
    Info = "$info" => { args: FMT, support: M3, exec: IMM, default_radix: DEC, newline: true, clause: "20.10" },
}

sys_table! {
    /// システム関数 (§20、§21)。
    enum SysFuncId: SysFuncInfo, SYS_FUNCS;
    // ---- 時間 (§20.3) ----
    Time = "$time" => { args: ArgRule::NONE, ret: SysRet::Fixed(VType::TIME), support: EXEC, has_side_effects: false, constant: false, clause: "20.3.1" },
    STime = "$stime" => { args: ArgRule::NONE, ret: SysRet::Fixed(VType::int(32, false, true)), support: EXEC, has_side_effects: false, constant: false, clause: "20.3.2" },
    RealTime = "$realtime" => { args: ArgRule::NONE, ret: SysRet::Fixed(VType::Real), support: EXEC, has_side_effects: false, constant: false, clause: "20.3.3" },
    // ---- 変換 (§11.7、§20.5) ----
    Signed = "$signed" => { args: ArgRule::fixed(&[K::Int]), ret: SysRet::ArgSigned, support: EXEC, has_side_effects: false, constant: true, clause: "11.7" },
    Unsigned = "$unsigned" => { args: ArgRule::fixed(&[K::Int]), ret: SysRet::ArgUnsigned, support: EXEC, has_side_effects: false, constant: true, clause: "11.7" },
    RToI = "$rtoi" => { args: ArgRule::fixed(&[K::Real]), ret: SysRet::Fixed(VType::INTEGER), support: EXEC, has_side_effects: false, constant: true, clause: "20.5" },
    IToR = "$itor" => { args: ArgRule::fixed(&[K::Int]), ret: SysRet::Fixed(VType::Real), support: EXEC, has_side_effects: false, constant: true, clause: "20.5" },
    RealToBits = "$realtobits" => { args: ArgRule::fixed(&[K::Real]), ret: SysRet::Fixed(VType::int(64, false, true)), support: EXEC, has_side_effects: false, constant: true, clause: "20.5" },
    BitsToReal = "$bitstoreal" => { args: ArgRule::fixed(&[K::Int]), ret: SysRet::Fixed(VType::Real), support: EXEC, has_side_effects: false, constant: true, clause: "20.5" },
    // ---- 数学 (§20.8) ----
    Clog2 = "$clog2" => { args: ArgRule::fixed(&[K::Int]), ret: SysRet::Fixed(VType::INTEGER), support: EXEC, has_side_effects: false, constant: true, clause: "20.8.1" },
    Ln = "$ln" => { args: ArgRule::fixed(&[K::Real]), ret: SysRet::Fixed(VType::Real), support: M2, has_side_effects: false, constant: true, clause: "20.8.2" },
    Log10 = "$log10" => { args: ArgRule::fixed(&[K::Real]), ret: SysRet::Fixed(VType::Real), support: M2, has_side_effects: false, constant: true, clause: "20.8.2" },
    Exp = "$exp" => { args: ArgRule::fixed(&[K::Real]), ret: SysRet::Fixed(VType::Real), support: M2, has_side_effects: false, constant: true, clause: "20.8.2" },
    Sqrt = "$sqrt" => { args: ArgRule::fixed(&[K::Real]), ret: SysRet::Fixed(VType::Real), support: M2, has_side_effects: false, constant: true, clause: "20.8.2" },
    Pow = "$pow" => { args: ArgRule::fixed(&[K::Real, K::Real]), ret: SysRet::Fixed(VType::Real), support: M2, has_side_effects: false, constant: true, clause: "20.8.2" },
    // ---- 乱数 (§20.15、Annex N) ----
    Random = "$random" => { args: ArgRule::range(0, &[K::Lvalue]), ret: SysRet::Fixed(VType::INTEGER), support: EXEC, has_side_effects: true, constant: false, clause: "20.15.1" },
    Urandom = "$urandom" => { args: ArgRule::range(0, &[K::Lvalue]), ret: SysRet::Fixed(VType::int(32, false, false)), support: M3, has_side_effects: true, constant: false, clause: "18.13.1" },
    UrandomRange = "$urandom_range" => { args: ArgRule::range(1, &[K::Int, K::Int]), ret: SysRet::Fixed(VType::int(32, false, false)), support: M3, has_side_effects: true, constant: false, clause: "18.13.2" },
    // ---- 引数 (§21.6) ----
    TestPlusargs = "$test$plusargs" => { args: ArgRule::fixed(&[K::Str]), ret: SysRet::Fixed(VType::INTEGER), support: EXEC, has_side_effects: false, constant: false, clause: "21.6" },
    ValuePlusargs = "$value$plusargs" => { args: ArgRule::fixed(&[K::Str, K::Lvalue]), ret: SysRet::Fixed(VType::INTEGER), support: EXEC, has_side_effects: true, constant: false, clause: "21.6" },
    // ---- ファイル I/O (§21.3。M2) ----
    FOpen = "$fopen" => { args: ArgRule::range(1, &[K::Str, K::Str]), ret: SysRet::Fixed(VType::INTEGER), support: M2, has_side_effects: true, constant: false, clause: "21.3.1" },
    FGetc = "$fgetc" => { args: ArgRule::fixed(&[K::Int]), ret: SysRet::Fixed(VType::INTEGER), support: M2, has_side_effects: true, constant: false, clause: "21.3.4" },
    FEof = "$feof" => { args: ArgRule::fixed(&[K::Int]), ret: SysRet::Fixed(VType::INTEGER), support: M2, has_side_effects: false, constant: false, clause: "21.3.7" },
    // ---- SV の問い合わせ・ビットベクタ (§20.6、§20.9。M3) ----
    Bits = "$bits" => { args: ArgRule::fixed(&[K::Value]), ret: SysRet::Fixed(VType::INTEGER), support: M3, has_side_effects: false, constant: true, clause: "20.6.2" },
    CountOnes = "$countones" => { args: ArgRule::fixed(&[K::Int]), ret: SysRet::Fixed(VType::INT), support: M3, has_side_effects: false, constant: true, clause: "20.9" },
    OneHot = "$onehot" => { args: ArgRule::fixed(&[K::Int]), ret: SysRet::Fixed(VType::int(1, false, false)), support: M3, has_side_effects: false, constant: true, clause: "20.9" },
    OneHot0 = "$onehot0" => { args: ArgRule::fixed(&[K::Int]), ret: SysRet::Fixed(VType::int(1, false, false)), support: M3, has_side_effects: false, constant: true, clause: "20.9" },
    IsUnknown = "$isunknown" => { args: ArgRule::fixed(&[K::Int]), ret: SysRet::Fixed(VType::int(1, false, false)), support: M3, has_side_effects: false, constant: true, clause: "20.9" },
}

impl SysFuncInfo {
    /// 引数の型 `arg0` (最初の引数) から戻り値の型を決める。`ArgSigned`/`ArgUnsigned` で `arg0` が
    /// 整数でなければ `None`。
    pub fn ret_type(&self, arg0: Option<VType>) -> Option<VType> {
        match self.ret {
            SysRet::Fixed(t) => Some(t),
            SysRet::ArgSigned | SysRet::ArgUnsigned => match arg0? {
                VType::Int {
                    width, four_state, ..
                } => Some(VType::int(
                    width,
                    matches!(self.ret, SysRet::ArgSigned),
                    four_state,
                )),
                _ => None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_order_matches_enum() {
        for (i, t) in SYS_TASKS.iter().enumerate() {
            assert_eq!(t.id as usize, i, "{}", t.name);
        }
        for (i, f) in SYS_FUNCS.iter().enumerate() {
            assert_eq!(f.id as usize, i, "{}", f.name);
        }
    }

    #[test]
    fn lookup_by_name() {
        assert_eq!(SysTaskId::from_name("$display"), Some(SysTaskId::Display));
        assert_eq!(SysFuncId::from_name("$random"), Some(SysFuncId::Random));
        assert_eq!(SysTaskId::from_name("$random"), None);
        assert_eq!(SysFuncId::from_name("$nosuch"), None);
    }

    /// 書き戻し・メモリの引数の位置 (§21.3.3、§20.15.1、§21.6、§21.4。M1-T23)。
    #[test]
    fn arg_directions() {
        let sw = SysTaskId::SWrite.info().args;
        assert_eq!(sw.dir_of(0), Some(ArgDir::Out));
        assert_eq!(sw.dir_of(1), Some(ArgDir::In));
        assert_eq!(SysTaskId::SFormat.info().args.dir_of(0), Some(ArgDir::Out));
        let rm = SysTaskId::ReadMemH.info().args;
        assert_eq!(rm.dir_of(0), Some(ArgDir::In));
        assert_eq!(rm.dir_of(1), Some(ArgDir::Mem));
        assert_eq!(rm.dir_of(4), None);
        assert_eq!(SysFuncId::Random.info().args.dir_of(0), Some(ArgDir::Out));
        let vp = SysFuncId::ValuePlusargs.info().args;
        assert_eq!(
            (vp.dir_of(0), vp.dir_of(1)),
            (Some(ArgDir::In), Some(ArgDir::Out))
        );
        assert_eq!(SysTaskId::Display.info().args.dir_of(7), Some(ArgDir::In));
        // M1-T24: スコープ・信号の引数は参照。
        let dv = SysTaskId::DumpVars.info().args;
        assert_eq!(dv.dir_of(0), Some(ArgDir::In));
        assert_eq!(dv.dir_of(1), Some(ArgDir::Ref));
        assert_eq!(dv.dir_of(9), Some(ArgDir::Ref));
        assert_eq!(
            SysTaskId::PrintTimescale.info().args.dir_of(0),
            Some(ArgDir::Ref)
        );
    }
}
