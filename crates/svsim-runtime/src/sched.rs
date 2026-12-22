//! 層別イベントキューと `SchedState` (IEEE 1800-2023 §4.4, §4.5、plan.md §6.1〜§6.5、M1-T13)。
//!
//! # 状態
//! [`SchedState`] はスケジューラの全状態で、**添字とワード列だけ**で書いてある (ポインタを持たない)。
//! `Clone` で複製でき、M4 は [`crate::FrameArena`]・[`svsim_common::WordArena`] と合わせて直列化できる
//! (plan.md §6.3)。`HashMap` は使わない (反復順が決定的でないため。§13.3 T13)。`BTreeMap` と `Vec` だけ。
//!
//! # 実行順の規則 (plan.md §6.5)
//! 1. 時刻 0 に `proc_insts` の順 (連続代入・ポート接続 → `initial`/`always`) で Active に入れる。
//! 2. Active は FIFO。1 回の書き込みで起きるスレッドは、静的な感度 (`ProcInstId` 順) が先、
//!    動的な待ち合わせ (登録順) が後で、末尾に入れる (R-21)。
//! 3. Inactive・未来の時刻スロットの中も予約した順。
//! 4. NBA は予約した順に一括で反映する (§4.6)。
//! 5. Postponed は `$strobe` を予約順、その後に `$monitor`。
//! 6. fork の子は `spawn` の順で Active の末尾に入る。
//! 7. 逆順モード (N-4): 挿入は通常順と同じで、**Active からの取り出しだけ**を末尾から (LIFO) にする。
//!    shuffle モード (Q-11): Active からの取り出しを、決定的な乱数 (seed から) で選んだ位置にする。
//!    どちらも NBA の反映順と begin-end の中の順は変えない (§4.6)。
//!
//! # M2 の拡張 (docs/milestones/M2/plan.md §4.4、M2-T10)
//! - Active・Inactive・未来のスロットの要素は [`ActiveItem`] (スレッド、ゲート、スイッチ網、遅延の事象)。
//!   規則 7 の取り出しは要素の種類によらない。スレッドだけの設計の順は M1 と同じ。
//! - 規則 1: 連続代入・ポート接続 → 全ゲート (`GateId` 順) → 全スイッチ網 (`CompId` 順) → `initial`/`always`。
//! - 規則 2: 静的な感度 → ゲート → スイッチ網 → 動的な待ち合わせ。
//! - 規則 2 の例外: 同じ区切りで何度も解き直しているスイッチ網は、FIFO のとき先頭に入れる (`COMP_FRONT_AFTER`)。
//! - スレッドの要素は世代を持ち、終わった (強制終了した) スレッドの古い要素は取り出したときに捨てる (m-11)。

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use svsim_common::IndexVec;
use svsim_logic::ops::edge::Edge;
use svsim_mir::{
    BitSens, CompId, EdgeFilter, FuncId, GateId, InstId, MirDesign, ProcInstId, SensId, SignalId,
    VType,
};

use crate::ctx::{ResolvedPlace, RuntimeError, ValueRef};
use crate::frame::{FrameArena, fnv1a_words};
use crate::net::NetScratch;
use crate::net::changed::ChangedBits;
use crate::net::delay::{PendingId, PendingTable};
use crate::net::switch::SwitchTables;
use crate::net::taps::TapIndex;
use crate::r#override::OverrideTable;
use crate::systask::SysState;
use crate::thread::{Thread, ThreadId};
use crate::wait::{WaitEntry, WaitList};

/// 全体の精度 (全モジュールの精度の最小) を 1 とした時刻 (plan.md §6.1)。
pub type SimTime = u64;

/// `now + delay` の再開時刻。溢れるか、結果が [`SimTime::MAX`] なら `None` (事象は起きない、N-14)。
///
/// `SimTime::MAX` を「起きない」側に含めるのは、負の遅延 (§9.4.1: 64 ビットの 2 の補数を符号なしと
/// して読む) の `#(-1)` が時刻 0 からでも溢れと同じ扱いになるようにするため (test-plan TC70)。
pub(crate) fn wake_time(now: SimTime, delay: u64) -> Option<SimTime> {
    now.checked_add(delay).filter(|&t| t != SimTime::MAX)
}

/// IEEE 1800-2023 §4.4 の領域。M1 で使うのは Active, Inactive, Nba, Postponed (plan.md §6.1)。
/// PLI 用の領域 (Pre-Active 等) は M9 で足す。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Region {
    /// §4.4.2.1 (M1 では空)。
    Preponed,
    /// §4.4.2.2。
    Active,
    /// §4.4.2.3 (`#0`)。
    Inactive,
    /// §4.4.2.4 (ノンブロッキング代入の更新)。
    Nba,
    /// §4.4.2.5 (M1 では空)。
    Observed,
    /// §4.4.2.6 (M1 では空)。
    Reactive,
    /// §4.4.2.7 (M1 では空)。
    ReInactive,
    /// §4.4.2.8 (M1 では空)。
    ReNba,
    /// §4.4.2.9 (`$strobe`、`$monitor`。書き込み禁止)。
    Postponed,
}

/// Active からの取り出し方 (plan.md §6.5 規則 7、N-4、Q-11)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum SchedOrder {
    /// 先頭から (FIFO。既定)。
    #[default]
    Fifo,
    /// 末尾から (LIFO)。挿入の順は Fifo と同じ。
    Reverse,
    /// 決定的な乱数で選んだ位置から。同じ seed なら同じ順。
    Shuffle {
        /// 乱数の種 (`u64` の全範囲)。
        seed: u64,
    },
}

impl fmt::Display for SchedOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SchedOrder::Fifo => f.write_str("fifo"),
            SchedOrder::Reverse => f.write_str("reverse"),
            SchedOrder::Shuffle { seed } => write!(f, "shuffle:{seed}"),
        }
    }
}

/// [`SchedOrder`] の文字列 (`--sched-order` の値) の誤り。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ParseSchedOrderError(pub String);

impl fmt::Display for ParseSchedOrderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid scheduling order `{}` (expected fifo, reverse or shuffle:<seed>)",
            self.0
        )
    }
}

impl std::error::Error for ParseSchedOrderError {}

impl FromStr for SchedOrder {
    type Err = ParseSchedOrderError;

    /// `fifo`、`reverse`、`shuffle:<seed>` (seed は 10 進か `0x` で始まる 16 進の `u64`)。
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || ParseSchedOrderError(s.to_string());
        match s {
            "fifo" => Ok(SchedOrder::Fifo),
            "reverse" => Ok(SchedOrder::Reverse),
            _ => {
                let v = s.strip_prefix("shuffle:").ok_or_else(err)?;
                let seed = if let Some(h) = v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
                    if h.is_empty() || h.starts_with('+') {
                        return Err(err());
                    }
                    u64::from_str_radix(h, 16).map_err(|_| err())?
                } else {
                    if v.is_empty() || v.starts_with('+') {
                        return Err(err());
                    }
                    v.parse::<u64>().map_err(|_| err())?
                };
                Ok(SchedOrder::Shuffle { seed })
            }
        }
    }
}

/// Active 領域 (と Inactive、未来のスロットの Active) の要素 (M2 plan §4.4 の 3)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ActiveItem {
    /// スレッドの再開。`generation` は入れたときの ID の枠の世代 ([`SchedState::generation`]) で、
    /// 取り出したときに違えば捨てる (強制終了したスレッドの要素が、ID を再利用した新しいスレッドを
    /// 走らせないため。m-11)。
    Thread {
        /// スレッド。
        th: ThreadId,
        /// 入れたときの世代。
        generation: u64,
    },
    /// ゲートの評価 (§4.10)。
    Gate(GateId),
    /// スイッチ網の再計算 (§4.9)。
    Comp(CompId),
    /// 遅延の事象 (§4.11)。世代が予約の表と違えば取り消されている。
    Pending {
        /// 予約の枠。
        id: PendingId,
        /// 予約したときの世代。
        generation: u64,
    },
}

/// 信号の静的な「見ているもの」の旗 (`static_sens`・`gate_sens`・`comp_sens`・`gate_strength_sens` を
/// まとめたもの。無い表を書き込みのたびに引かないため。m-12)。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct NetWatch(u8);

impl NetWatch {
    /// 静的な感度のプロセスがある。
    pub(crate) const PROC: NetWatch = NetWatch(1);
    /// 4 値の変化で起こすゲートかスイッチ網がある。
    pub(crate) const NET: NetWatch = NetWatch(2);
    /// 強度を読むゲートがある (強度だけの変化で起こす。R-2)。
    pub(crate) const STRENGTH: NetWatch = NetWatch(4);
    /// 信号の一部のビットの読み手がある: 変わったビットの読み手だけを起こす。2 ビット以上か配列の信号で、`NET` がある
    /// (M2-T11c) か、ビットの範囲だけを読む連続代入・ポート接続がある (M2-T11d) とき。スカラの信号や、全体を読む
    /// プロセスだけの信号には付けない (列の全部が読み手なので、変わったビットを求めない)。
    pub(crate) const BITS: NetWatch = NetWatch(8);

    /// 旗 `f` を含むか。
    #[inline]
    pub(crate) const fn contains(self, f: NetWatch) -> bool {
        self.0 & f.0 != 0
    }

    /// 信号ごとの旗を設計の表から作る。
    fn table(design: &MirDesign) -> IndexVec<SignalId, NetWatch> {
        let n = &design.nets;
        design
            .signals
            .iter_enumerated()
            .map(|(s, info)| {
                let mut f = 0;
                let parts = !design.static_sens.parts(s).is_empty();
                if parts {
                    f |= Self::PROC.0 | Self::BITS.0;
                }
                if !design.static_sens.get(s).is_empty() {
                    f |= Self::PROC.0;
                }
                if !n.gate_sens.get(s).is_empty() || !n.comp_sens.get(s).is_empty() {
                    f |= Self::NET.0;
                    if info.storage.array.is_some() || info.ty.width() != Some(1) {
                        f |= Self::BITS.0;
                    }
                }
                if !n.gate_strength_sens.get(s).is_empty() {
                    f |= Self::STRENGTH.0;
                }
                NetWatch(f)
            })
            .collect()
    }
}

/// ノンブロッキング代入の更新 1 件。値は [`SchedState`] のワード列にコピーして持つ (ポインタを持たない)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NbaUpdate {
    /// 書き込み先。
    pub dst: ResolvedPlace,
    /// 値の型。
    pub ty: VType,
    /// 値のワード列の位置 (スロットの値の列の中)。
    pub off: u32,
    /// 値のワード数。
    pub len: u32,
}

/// 未来の時刻スロット (M1。時間ホイールは M5)。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct TimeSlot {
    /// その時刻の Active に入れる要素 (予約順)。
    pub active: Vec<ActiveItem>,
    /// その時刻の NBA 領域で反映する更新 (予約順。代入内遅延 `a <= #d b`)。
    pub nba: Vec<NbaUpdate>,
    /// `nba` の値のワード列。
    pub values: Vec<u64>,
    /// `active` の中の、取り消された遅延の予約の数 ([`SchedState::note_stale_pending`])。
    stale: usize,
}

/// 有効な `$monitor` の状態 (§21.2.3、plan.md §6.4)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MonitorState {
    /// 合成関数 (`FuncKind::SysArgs`)。
    pub func: FuncId,
    /// インスタンス。
    pub inst: InstId,
    /// `$monitoron` (真) / `$monitoroff` (偽)。
    pub enabled: bool,
    /// 前回表示した値 (`SysArgSlot.compare` が真の引数のワード列を連結したもの。N-20)。
    pub prev: Vec<u64>,
    /// `prev` が有効か (偽なら次の Postponed で必ず表示する)。
    pub has_prev: bool,
    /// 値が変わっていなくても次の Postponed で 1 回表示する (`$monitoron`。§21.2.3)。
    pub force: bool,
}

impl MonitorState {
    /// 呼んだ時刻のスロットで最初の表示をする状態 (§21.2.3)。
    pub fn new(func: FuncId, inst: InstId) -> Self {
        MonitorState {
            func,
            inst,
            enabled: true,
            prev: Vec::new(),
            has_prev: false,
            force: false,
        }
    }
}

/// スケジューラの全状態 (plan.md §6.3)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SchedState {
    pub(crate) now: SimTime,
    pub(crate) order: SchedOrder,
    /// shuffle モードの乱数の状態 (splitmix64)。スナップショットに含まれる。
    rng: u64,
    pub(crate) active: VecDeque<ActiveItem>,
    pub(crate) inactive: Vec<ActiveItem>,
    pub(crate) nba: Vec<NbaUpdate>,
    pub(crate) nba_values: Vec<u64>,
    pub(crate) future: BTreeMap<SimTime, TimeSlot>,
    pub(crate) threads: IndexVec<ThreadId, Option<Thread>>,
    /// 空きの ID (LIFO で再利用)。
    pub(crate) free_threads: Vec<ThreadId>,
    /// 待ち合わせの世代。ID の枠ごとで、ID を再利用しても戻さない (N-1)。
    pub(crate) gens: IndexVec<ThreadId, u64>,
    /// 同じスレッドを Active に二重に入れない。
    pub(crate) queued: IndexVec<ThreadId, bool>,
    /// 同じゲートを Active に二重に入れない。
    gate_queued: IndexVec<GateId, bool>,
    /// 同じスイッチ網を Active に二重に入れない。
    comp_queued: IndexVec<CompId, bool>,
    /// 遅延の予約 (M2 plan §4.11)。
    pub(crate) pending: PendingTable,
    /// 上書き (`force`/`assign`) の状態 (M2 plan §5.1)。
    pub(crate) overrides: OverrideTable,
    /// 信号ごとの静的な「見ているもの」の旗 (設計から決まり、変わらない)。
    net_watch: IndexVec<SignalId, NetWatch>,
    /// 終わったスレッド (`initial`) は `None` (N-6)。
    pub(crate) proc_threads: IndexVec<ProcInstId, Option<ThreadId>>,
    pub(crate) waits: IndexVec<SignalId, WaitList>,
    /// このスロットの `$strobe` (予約順)。
    pub(crate) postponed: Vec<(FuncId, InstId)>,
    pub(crate) monitor: Option<MonitorState>,
    /// システムタスクの状態 (`$timeformat` 等。中身は T16)。
    pub(crate) sys: SysState,
    /// 今の時刻のデルタの回数 (N-14)。
    pub(crate) delta: u64,
    /// Active 領域の区切りの番号。スロットの開始とデルタ 1 回ごとに 1 増える (0 は使わない。M1-T28)。
    pub(crate) phase: u64,
    /// スレッドの ID の枠ごとの (最後に実行した区切りの番号, その区切りの中での再実行の回数) (M1-T28)。
    pub(crate) reruns: IndexVec<ThreadId, (u64, u64)>,
    /// ゲートの再実行の回数 (形は `reruns` と同じ。M2 plan §4.4 の 3)。
    gate_reruns: IndexVec<GateId, (u64, u64)>,
    /// スイッチ網の再実行の回数。
    comp_reruns: IndexVec<CompId, (u64, u64)>,
    /// 注記 `RT0020` を出した網 (網ごとに 1 回だけ)。
    pub(crate) comp_wide: IndexVec<CompId, bool>,
    /// スイッチ網ごとの (同じ区切りの再実行の作業量の合計, 大きさ = 節点の数 + スイッチの数)。
    comp_work: IndexVec<CompId, (u64, u64)>,
    /// スイッチ網の辺の表 (設計から決まり、変わらない)。
    pub(crate) switch_tables: Arc<SwitchTables>,
    /// 単位のタップの表 (設計から決まり、変わらない)。
    pub(crate) tap_index: Arc<TapIndex>,
    /// 残りの燃料。
    pub(crate) fuel: u64,
    /// 実行中のスレッド (無ければ [`ThreadId::NONE`])。
    pub(crate) current: ThreadId,
    /// 実行中に強制終了されたスレッド (`current` と同じ。無ければ [`ThreadId::NONE`])。backend が
    /// `Suspend::Done` を返したときに終わる (スロットの境目では必ず `NONE`)。
    pub(crate) doomed: ThreadId,
    /// 初期化 (§5.5) が済んだか。
    pub(crate) started: bool,
    /// 時刻の溢れの警告を出したか (1 回だけ出す。N-14)。
    pub(crate) warned_time_overflow: bool,
    /// 起こすスレッドの作業領域 (中身は呼び出しの間で空)。
    wake_buf: Vec<ThreadId>,
    /// ネットの処理の作業領域 (中身は呼び出しの間で空)。
    pub(crate) scratch: NetScratch,
}

/// 同じ区切りの中での再実行がこの回数を超えたスイッチ網は、[`SchedOrder::Fifo`] のとき Active の先頭に入れる
/// ([`SchedState::enqueue_comp`])。この回数の倍数の再実行のときだけは末尾に入れる。
///
/// - **なぜ先頭か**: スイッチの無いネットは、ドライバの枠を書いたその場で解決する。網の解決は Active の要素なので、
///   たすき掛けの 2 つのゲート (か連続代入) が並んで Active にあると、どちらも古い値を読み、同時に反転し続ける。
///   解決を先頭に入れると、次のゲートは解決後の値を読むので、スイッチの無いネットと同じように落ち着く。
/// - **なぜ最初からでないか**: ふつうの設計の実行順 (挿入順) を変えないため。落ち着く設計の再実行は、ふつう
///   数回で済む。64 は、それより十分に大きく、既定の上限 (`max_delta`) より十分に小さい値として選んだ。
/// - **なぜ倍数のときは末尾か**: 自分を起こし続ける網が先頭を占めると、その発振を止めるはずの他の要素が動けない。
///
/// 「先頭・末尾」と公平さ (ほかの要素もいつかは動ける) の説明は `Fifo` だけの話。`Reverse` は末尾から、`Shuffle` は乱数で
/// 選んだ位置から取り出すので、入れる位置で順番を決められず、いつも末尾に入れる。`Reverse` (LIFO) では、自分を起こし続ける
/// 要素より前に入った要素は、もともと動けない。
const COMP_FRONT_AFTER: u64 = 64;

/// [`comp_work_unit`] の定数: 1 時刻に、大きさ N の網の作業量を少なくとも `4·N²` まで許す。
const COMP_DEPTH_WORK: u128 = 4;

/// 大きさ `size` (N = 節点の数 + スイッチの数) のスイッチ網の再実行を `1 + 作業量 / D` 回と数えるときの
/// `D = max(16, ceil(4·N² / max_delta))` (M2 plan §4.9.5)。1 時刻に許す作業量は約 `max(16·max_delta, 4·N²)`。
///
/// - 回数だけで数えると、大きい網の発振が止まるまでに時間が掛かりすぎる。そこで作業量 16 を再実行 1 回と数える。
/// - ただし発振しない網でも、深さが N に比例する鎖で、1 段を解くのが網全体を解くことになる形 (電源が端子でなく
///   節点のインバータの鎖) は、作業量が N² に比例する。実測で `0.42·N²` (段の並びと `--sched-order` に依らない)。
///   約 10 倍の余裕を取って 4 にした。16 では 1,023 段のリングが止まるまで 9 秒近く掛かった。
fn comp_work_unit(size: u64, max_delta: u64) -> u64 {
    let square = u128::from(size) * u128::from(size);
    let unit = square
        .saturating_mul(COMP_DEPTH_WORK)
        .div_ceil(u128::from(max_delta.max(1)));
    u64::try_from(unit).unwrap_or(u64::MAX).max(16)
}

impl SchedState {
    /// 設計の信号・プロセスの数に合わせて空の状態を作る。
    pub fn new(design: &MirDesign, order: SchedOrder, fuel: u64) -> Self {
        let rng = match order {
            SchedOrder::Shuffle { seed } => seed,
            _ => 0,
        };
        SchedState {
            now: 0,
            order,
            rng,
            active: VecDeque::new(),
            inactive: Vec::new(),
            nba: Vec::new(),
            nba_values: Vec::new(),
            future: BTreeMap::new(),
            threads: IndexVec::new(),
            free_threads: Vec::new(),
            gens: IndexVec::new(),
            queued: IndexVec::new(),
            gate_queued: design.nets.gates.iter().map(|_| false).collect(),
            comp_queued: design.nets.comps.iter().map(|_| false).collect(),
            pending: PendingTable::default(),
            overrides: OverrideTable::default(),
            net_watch: NetWatch::table(design),
            proc_threads: design.proc_insts.iter().map(|_| None).collect(),
            waits: design.signals.iter().map(|_| WaitList::new()).collect(),
            postponed: Vec::new(),
            monitor: None,
            sys: SysState::default(),
            delta: 0,
            phase: 1,
            reruns: IndexVec::new(),
            gate_reruns: design.nets.gates.iter().map(|_| (0, 0)).collect(),
            comp_reruns: design.nets.comps.iter().map(|_| (0, 0)).collect(),
            comp_wide: design.nets.comps.iter().map(|_| false).collect(),
            comp_work: design
                .nets
                .comps
                .iter()
                .map(|c| (0, (c.nodes.len() + c.switches.len()) as u64))
                .collect(),
            switch_tables: Arc::new(SwitchTables::new(design)),
            tap_index: Arc::new(TapIndex::new(design)),
            fuel,
            current: ThreadId::NONE,
            doomed: ThreadId::NONE,
            started: false,
            warned_time_overflow: false,
            wake_buf: Vec::new(),
            scratch: NetScratch::default(),
        }
    }

    // ---- 読み出し (検査・テスト用) ----

    /// 今の時刻。
    pub fn now(&self) -> SimTime {
        self.now
    }

    /// 取り出し方。
    pub fn order(&self) -> SchedOrder {
        self.order
    }

    /// スレッド (終わった ID は `None`)。
    pub fn thread(&self, th: ThreadId) -> Option<&Thread> {
        self.threads.get(th).and_then(|t| t.as_ref())
    }

    /// 作ったことのある ID の数 (`threads` の長さ)。
    pub fn thread_slots(&self) -> usize {
        self.threads.len()
    }

    /// 生きているスレッドの数。
    pub fn live_threads(&self) -> usize {
        self.threads.iter().filter(|t| t.is_some()).count()
    }

    /// ID の枠の待ち合わせの世代 (N-1)。
    pub fn generation(&self, th: ThreadId) -> u64 {
        self.gens.get(th).copied().unwrap_or(0)
    }

    /// 空きの ID (次の `spawn` は末尾を使う)。
    pub fn free_threads(&self) -> &[ThreadId] {
        &self.free_threads
    }

    /// プロセスの実体のスレッド (終わった `initial` は `None`。N-6)。
    pub fn proc_thread(&self, pi: ProcInstId) -> Option<ThreadId> {
        self.proc_threads.get(pi).copied().flatten()
    }

    /// 信号の待ち合わせのリスト (R-2 の検査用)。
    pub fn waits(&self, sig: SignalId) -> &WaitList {
        &self.waits[sig]
    }

    /// Active の中身 (並び順。終わったスレッドの古い要素を含みうる)。
    pub fn active(&self) -> impl ExactSizeIterator<Item = ActiveItem> + '_ {
        self.active.iter().copied()
    }

    /// 今の時刻のデルタの回数。
    pub fn delta(&self) -> u64 {
        self.delta
    }

    /// 残りの燃料。
    pub fn fuel(&self) -> u64 {
        self.fuel
    }

    /// 有効な `$monitor`。
    pub fn monitor(&self) -> Option<&MonitorState> {
        self.monitor.as_ref()
    }

    /// このスロットで予約された `$strobe`。
    pub fn postponed(&self) -> &[(FuncId, InstId)] {
        &self.postponed
    }

    /// 遅延の予約の表。
    pub fn pending(&self) -> &PendingTable {
        &self.pending
    }

    /// 上書きの表。
    pub fn overrides(&self) -> &OverrideTable {
        &self.overrides
    }

    /// 決定性テスト用の要約のハッシュ (m-17): 遅延の予約の表、上書きの表、切り離したスレッドの集合。
    ///
    /// 要約なので、同じハッシュでも状態 (キュー、待ち合わせ、乱数、カウンタなど) が同じとは限らない。完全な一致は
    /// `SchedState` の `==` で見る。
    pub fn content_hash(&self) -> u64 {
        let mut w = Vec::new();
        self.pending.digest(&mut w);
        w.push(u64::MAX);
        self.overrides.digest(&mut w);
        w.push(u64::MAX);
        w.extend(
            self.threads
                .iter_enumerated()
                .filter(|(_, t)| t.as_ref().is_some_and(|t| t.detached))
                .map(|(th, _)| u64::from(th.as_u32())),
        );
        fnv1a_words(&w)
    }

    /// 未来の時刻スロットの時刻 (昇順)。
    pub fn future_times(&self) -> impl Iterator<Item = SimTime> + '_ {
        self.future.keys().copied()
    }

    // ---- スレッド ----

    /// スレッドを作る。空きの ID があれば最後に返したものを使う (LIFO、決定的)。
    pub(crate) fn alloc_thread(&mut self, t: Thread) -> ThreadId {
        if let Some(th) = self.free_threads.pop() {
            self.threads[th] = Some(t);
            // ID を再利用したスレッドは、前のスレッドの再実行の回数を引き継がない (M1-T28)。
            self.reruns[th] = (0, 0);
            th
        } else {
            let th = self.threads.push(Some(t));
            self.gens.push(0);
            self.queued.push(false);
            self.reruns.push((0, 0));
            th
        }
    }

    /// スレッド (生きていること)。
    ///
    /// # Panics
    /// 終わったスレッドのとき (backend の誤り)。
    pub(crate) fn th(&self, th: ThreadId) -> &Thread {
        self.threads[th]
            .as_ref()
            .unwrap_or_else(|| panic!("SchedState: thread {th:?} is not alive"))
    }

    /// スレッド (可変)。
    pub(crate) fn th_mut(&mut self, th: ThreadId) -> &mut Thread {
        self.threads[th]
            .as_mut()
            .unwrap_or_else(|| panic!("SchedState: thread {th:?} is not alive"))
    }

    /// Active の末尾に入れる (既に入っていれば何もしない)。
    ///
    /// # 不変条件: Active のスレッドは待ち合わせの登録を持たない
    /// 登録を持ったまま Active に入れると、取り出される前の変化事象が [`notify_change`](Self::notify_change) で
    /// 世代を進め、Active の要素は古い世代のものとして捨てられる。`queued` は立ったままなので入れ直しもされず、
    /// 起動が失われる。そのため、起こすときは登録を消してから入れ ([`notify_change`](Self::notify_change)、
    /// [`cancel_wakeups`](Self::cancel_wakeups))、Active にあるスレッドは登録しない
    /// ([`register_wait`](Self::register_wait))。未来のスロットと Inactive の要素も同じ。
    pub(crate) fn enqueue(&mut self, th: ThreadId) {
        self.debug_assert_unregistered(th);
        if !self.queued[th] {
            self.queued[th] = true;
            let generation = self.gens[th];
            self.active.push_back(ActiveItem::Thread { th, generation });
        }
    }

    /// [`enqueue`](Self::enqueue) の不変条件の検査 (debug ビルドだけ)。
    #[inline(always)]
    fn debug_assert_unregistered(&self, th: ThreadId) {
        debug_assert!(
            self.th(th).registered.is_empty(),
            "{th:?} is scheduled while it is registered in wait lists"
        );
    }

    /// ゲートの評価を Active の末尾に入れる (既に入っていれば何もしない)。
    pub(crate) fn enqueue_gate(&mut self, g: GateId) {
        if !self.gate_queued[g] {
            self.gate_queued[g] = true;
            self.active.push_back(ActiveItem::Gate(g));
        }
    }

    /// スイッチ網の再計算を Active の末尾に入れる (既に入っていれば何もしない)。`Fifo` で、同じ区切りの再実行が
    /// [`COMP_FRONT_AFTER`] 回を超えた網だけは先頭に入れる。
    pub(crate) fn enqueue_comp(&mut self, c: CompId) {
        if self.comp_queued[c] {
            return;
        }
        self.comp_queued[c] = true;
        let (phase, reruns) = self.comp_reruns[c];
        if self.order == SchedOrder::Fifo
            && phase == self.phase
            && reruns > COMP_FRONT_AFTER
            && !reruns.is_multiple_of(COMP_FRONT_AFTER)
        {
            self.active.push_front(ActiveItem::Comp(c));
        } else {
            self.active.push_back(ActiveItem::Comp(c));
        }
    }

    /// スレッド `th` の今の世代の要素。
    pub(crate) fn thread_item(&self, th: ThreadId) -> ActiveItem {
        ActiveItem::Thread {
            th,
            generation: self.gens[th],
        }
    }

    /// 要素がまだ有効か (スレッドは世代が同じ (m-11)、遅延の事象は取り消されていない)。
    #[inline(always)]
    fn is_live(&self, item: ActiveItem) -> bool {
        item_live(&self.gens, &self.pending, item)
    }

    /// Inactive・未来のスロットから移す要素を Active の末尾に入れる。無効になった要素は捨てる。
    fn enqueue_item(&mut self, item: ActiveItem) {
        if !self.is_live(item) {
            return;
        }
        match item {
            ActiveItem::Thread { th, .. } => self.enqueue(th),
            ActiveItem::Gate(g) => self.enqueue_gate(g),
            ActiveItem::Comp(c) => self.enqueue_comp(c),
            // 有効な要素は予約ごとに 1 つしか無い。
            ActiveItem::Pending { .. } => self.active.push_back(item),
        }
    }

    /// Active から有効な要素を 1 つ取り出す (規則 7)。無効になった要素 (世代の不一致) は捨てて次を取る。
    #[inline]
    pub(crate) fn pop_active(&mut self) -> Option<ActiveItem> {
        loop {
            let item = self.pop_any()?;
            if !self.is_live(item) {
                // 旗は触らない (ID を再利用した新しいスレッドのもの)。
                continue;
            }
            match item {
                ActiveItem::Thread { th, .. } => self.queued[th] = false,
                ActiveItem::Gate(g) => self.gate_queued[g] = false,
                ActiveItem::Comp(c) => self.comp_queued[c] = false,
                ActiveItem::Pending { .. } => {}
            }
            return Some(item);
        }
    }

    /// 取り出し方の規則で 1 つ取り出す (要素の種類・有効かどうかを見ない)。
    #[inline(always)]
    fn pop_any(&mut self) -> Option<ActiveItem> {
        match self.order {
            SchedOrder::Fifo => self.active.pop_front(),
            SchedOrder::Reverse => self.active.pop_back(),
            SchedOrder::Shuffle { .. } => {
                let n = self.active.len();
                if n == 0 {
                    None
                } else {
                    let r = self.next_rand();
                    // [0, n) に一様に写す (乗算の上位)。
                    let i = ((u128::from(r) * n as u128) >> 64) as usize;
                    self.active.remove(i)
                }
            }
        }
    }

    /// splitmix64。
    fn next_rand(&mut self) -> u64 {
        self.rng = self.rng.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// スレッドを終える (`Suspend::Done`。plan.md §6.3)。フレームを返し、世代を進め、ID を空きにする。
    /// fork の子なら親の `join_pending` を 1 減らし、0 になったら親を Active の末尾へ (規則 6)。
    pub(crate) fn finish_thread(&mut self, th: ThreadId, frames: &mut FrameArena) {
        self.cancel_wakeups(th);
        let t = self.threads[th]
            .take()
            .unwrap_or_else(|| panic!("SchedState::finish_thread: {th:?} is not alive"));
        for act in t.stack.iter().rev() {
            if !act.frame.is_none() {
                frames.release(act.frame);
            }
        }
        if self.doomed == th {
            self.doomed = ThreadId::NONE;
        }
        if let Some(pi) = t.proc_inst {
            self.proc_threads[pi] = None;
        }
        if let Some(p) = t.parent {
            let pt = self.th_mut(p);
            debug_assert!(pt.join_pending > 0, "join_pending underflow");
            pt.join_pending = pt.join_pending.saturating_sub(1);
            if pt.join_pending == 0 {
                self.enqueue(p);
            }
        }
        self.free_threads.push(th);
    }

    /// スレッド `th` を起こす予定を全部取り消す: 世代を進めて Active・Inactive・未来のスロットの要素を無効にし
    /// (取り出したときに捨てる。m-11)、待ち合わせの登録を消し、`queued` を戻す。スレッドは生きたままで、
    /// このままでは二度と動かない。
    ///
    /// スレッドを別の場所から続けさせる (`disable`。M2 plan §5.2) ときは、次の順で使う:
    /// 1. 終わらせる子を [`kill_thread`](crate::thread::kill_thread) する。最後の子が終わると親は Active に入る
    ///    ので、取り消しより先に行う。
    /// 2. `cancel_wakeups(th)`。
    /// 3. 活性化を降ろし、`resume` を設定する。
    /// 4. [`enqueue`](Self::enqueue)。2 より後なら、新しい世代の要素が 1 つだけ入る。
    ///
    /// 実行中のスレッドには 4 をしない (backend が続きを実行するので、二重に動いてしまう)。
    ///
    /// # Panics
    /// `th` が生きていないとき。
    pub(crate) fn cancel_wakeups(&mut self, th: ThreadId) {
        self.gens[th] += 1;
        self.queued[th] = false;
        self.clear_registered(th);
    }

    /// スレッド `th` の登録 (世代は進めてあること) を無効として数え、一覧を空にする。
    fn clear_registered(&mut self, th: ThreadId) {
        let mut regs = std::mem::take(&mut self.th_mut(th).registered);
        for &s in &regs {
            self.waits[s].mark_dead();
        }
        // 容量は使い回す (N-12)。
        regs.clear();
        self.th_mut(th).registered = regs;
    }

    // ---- 待ち合わせ ----

    /// `inst` の感度 `sens` の全部の信号を待つ。起こされて Active にあるか、既に登録済みなら何もしない
    /// ([`enqueue`](Self::enqueue) の不変条件)。
    ///
    /// 中断したスレッドがどちらかになっているのは、書く前に登録する追従のスレッドだけ
    /// ([`crate::r#override`]。待つ感度は 1 つなので、登録済みならその感度)。
    pub(crate) fn wait_on(&mut self, design: &MirDesign, th: ThreadId, inst: InstId, sens: SensId) {
        if self.queued[th] || !self.th(th).registered.is_empty() {
            return;
        }
        for item in &design.sens[sens].items {
            let sig = design.slot(inst, item.slot).sig;
            self.register_wait(th, sig, item.edge);
        }
    }

    /// 信号 `sig` の変化を待つ登録を足す (R-2)。Active にあるスレッドは登録しない
    /// ([`enqueue`](Self::enqueue) の不変条件)。
    pub(crate) fn register_wait(&mut self, th: ThreadId, sig: SignalId, edge: EdgeFilter) {
        debug_assert!(!self.queued[th], "{th:?} waits while it is in Active");
        let generation = self.gens[th];
        self.waits[sig].push(
            WaitEntry {
                th,
                generation,
                edge,
            },
            &self.gens,
        );
        self.th_mut(th).registered.push(sig);
    }

    /// 信号 `sig` の静的な「見ているもの」の旗。
    #[inline]
    pub(crate) fn net_watch(&self, sig: SignalId) -> NetWatch {
        self.net_watch[sig]
    }

    /// 信号 `sig` を見ているもの (有効な待ち合わせ、静的な感度、ゲート・スイッチ網) があるか
    /// (plan.md §2.6、M2 の m-12)。
    #[inline]
    pub(crate) fn has_watchers(&self, sig: SignalId) -> bool {
        self.net_watch[sig] != NetWatch::default() || self.waits[sig].live() > 0
    }

    /// 信号 `sig` が変化した (`edge` は LSB の遷移)。静的な感度 (`ProcInstId` 順) → ゲート (`GateId` 順) →
    /// スイッチ網 (`CompId` 順) → 動的な待ち合わせ (登録順) の順に Active の末尾へ入れる (規則 2、R-21、
    /// M2 plan §4.4 の 5)。
    ///
    /// 静的な感度・ゲート・スイッチ網は、変わったビット `bits` を読むものだけを起こす。`None` は全ビットで、旗
    /// [`NetWatch::BITS`] の無い信号に使う。
    pub(crate) fn notify_change(
        &mut self,
        design: &MirDesign,
        sig: SignalId,
        edge: Edge,
        bits: Option<&ChangedBits>,
    ) {
        let watch = self.net_watch[sig];
        if watch.contains(NetWatch::PROC) {
            if let Some(bits) = bits {
                self.wake_procs(design, sig, bits);
            } else {
                debug_assert!(
                    !watch.contains(NetWatch::BITS),
                    "{sig:?} needs the changed bits"
                );
                for &pi in design.static_sens.get(sig) {
                    self.enqueue_proc(pi);
                }
            }
        }
        if watch.contains(NetWatch::NET) {
            let (gates, comps) = (
                design.nets.gate_sens.get(sig),
                design.nets.comp_sens.get(sig),
            );
            if let Some(bits) = bits {
                self.wake_readers(bits, gates, comps);
            } else {
                debug_assert!(
                    !watch.contains(NetWatch::BITS),
                    "{sig:?} needs the changed bits"
                );
                for &g in gates.items {
                    self.enqueue_gate(g);
                }
                for &c in comps.items {
                    self.enqueue_comp(c);
                }
            }
        }
        if self.waits[sig].live() == 0 {
            return;
        }
        let mut woken = std::mem::take(&mut self.wake_buf);
        {
            let Self { waits, gens, .. } = self;
            for e in waits[sig].entries() {
                if gens[e.th] != e.generation {
                    continue;
                }
                let hit = match e.edge {
                    EdgeFilter::Any => true,
                    EdgeFilter::Pos => edge.is_pos(),
                    EdgeFilter::Neg => edge.is_neg(),
                };
                if hit {
                    // 同じスレッドの同じリストの後ろの登録はこれで無効になる。
                    gens[e.th] += 1;
                    woken.push(e.th);
                }
            }
        }
        for &th in &woken {
            self.clear_registered(th);
            self.enqueue(th);
        }
        self.waits[sig].maybe_compact(&self.gens);
        woken.clear();
        self.wake_buf = woken;
    }

    /// プロセスの実体のスレッドを [`enqueue`](Self::enqueue) する (終わっていれば何もしない)。
    #[inline]
    fn enqueue_proc(&mut self, pi: ProcInstId) {
        if let Some(th) = self.proc_threads[pi] {
            self.enqueue(th);
        }
    }

    /// 信号 `sig` の変わったビット `bits` を読む連続代入・ポート接続を `ProcInstId` 順に起こす。
    #[inline(never)] // 範囲の読み手の無い信号の経路 (`notify_change`) を小さく保つ
    fn wake_procs(&mut self, design: &MirDesign, sig: SignalId, bits: &ChangedBits) {
        let mut parts = std::mem::take(&mut self.scratch.procs);
        bits.part_readers(design.static_sens.parts(sig), &mut parts);
        // 全体を読むものと併せる (どちらも昇順)。
        let mut whole = design.static_sens.get(sig).iter().peekable();
        for &pi in &parts {
            while let Some(&w) = whole.next_if(|&&w| w <= pi) {
                self.enqueue_proc(w);
            }
            self.enqueue_proc(pi);
        }
        whole.for_each(|&w| self.enqueue_proc(w));
        parts.clear();
        self.scratch.procs = parts;
    }

    /// 変わったビット `bits` を読むゲート (`GateId` 順)、スイッチ網 (`CompId` 順) を起こす。
    #[inline(never)] // ゲートの無い信号の経路 (`notify_change`) を小さく保つ
    fn wake_readers(
        &mut self,
        bits: &ChangedBits,
        gates: BitSens<'_, GateId>,
        comps: BitSens<'_, CompId>,
    ) {
        let mut v = std::mem::take(&mut self.scratch.gates);
        bits.readers(gates, &mut v);
        for g in v.drain(..) {
            self.enqueue_gate(g);
        }
        self.scratch.gates = v;
        let mut v = std::mem::take(&mut self.scratch.comps);
        bits.readers(comps, &mut v);
        for c in v.drain(..) {
            self.enqueue_comp(c);
        }
        self.scratch.comps = v;
    }

    // ---- 時刻と領域 ----

    /// 時刻 `t` のスロットの Active にスレッドを予約する (規則 3: 予約順)。
    pub(crate) fn schedule_thread_at(&mut self, th: ThreadId, t: SimTime) {
        self.debug_assert_unregistered(th);
        let item = self.thread_item(th);
        self.schedule_item_at(item, t);
    }

    /// 時刻 `t` のスロットの Active に要素を予約する (規則 3: 予約順)。
    pub(crate) fn schedule_item_at(&mut self, item: ActiveItem, t: SimTime) {
        self.future.entry(t).or_default().active.push(item);
    }

    /// 時刻 `t` に予約した遅延の事象を取り消した ([`PendingTable`] の世代は進めてある)。スロットに残る要素を
    /// 数え、スロットの要素の半分を超えたら無効な要素を捨てて詰める。
    ///
    /// これで、取り消した要素の数は常に同じスロットの有効な要素の数以下になり、予約を毎刻み取り消す設計
    /// (`assign #1000000 q = d;` で d が毎刻み変わる) でも状態が増え続けない。費用は取り消し 1 回あたり均して
    /// 定数 (とスロットの検索)。残る要素の順は変わらないので実行順に影響せず、詰める時期も状態だけで決まる。
    pub(crate) fn note_stale_pending(&mut self, t: SimTime) {
        let Self {
            future,
            gens,
            pending,
            ..
        } = self;
        // 今の時刻の要素は Active に移っている (取り出したときに捨てる)。時刻の溢れた予約 (N-14) は要素が無い。
        let Some(slot) = future.get_mut(&t) else {
            return;
        };
        slot.stale += 1;
        if slot.stale * 2 > slot.active.len() {
            slot.active.retain(|&i| item_live(gens, pending, i));
            slot.stale = 0;
            if slot.active.is_empty() && slot.nba.is_empty() {
                future.remove(&t);
            } else if slot.active.len() * 4 < slot.active.capacity() {
                slot.active.shrink_to(slot.active.len() * 2);
            }
        }
    }

    /// NBA の更新を予約する。`at` が `None` なら今のスロットの NBA 領域、`Some(t)` なら時刻 `t` の
    /// スロットの NBA 領域 (代入内遅延)。値はコピーする。
    pub(crate) fn push_nba(&mut self, at: Option<SimTime>, dst: ResolvedPlace, src: ValueRef<'_>) {
        let (list, values) = match at {
            None => (&mut self.nba, &mut self.nba_values),
            Some(t) => {
                let slot = self.future.entry(t).or_default();
                (&mut slot.nba, &mut slot.values)
            }
        };
        let off = values.len() as u32;
        values.extend_from_slice(src.words);
        list.push(NbaUpdate {
            dst,
            ty: src.ty,
            off,
            len: src.words.len() as u32,
        });
    }

    /// 次の時刻スロットの時刻。
    ///
    /// 取り消された要素だけが残ったスロットは捨てる (取り消した予約がシミュレーションの終わりの時刻を
    /// 延ばさないように)。
    pub(crate) fn next_slot_time(&mut self) -> Option<SimTime> {
        loop {
            let (&t, slot) = self.future.first_key_value()?;
            if !slot.nba.is_empty() || slot.active.iter().any(|&i| self.is_live(i)) {
                return Some(t);
            }
            self.future.pop_first();
        }
    }

    /// 時刻 `t` のスロットを始める: そのスロットの Active・NBA を移し、デルタを 0 にする。
    pub(crate) fn begin_slot(&mut self, t: SimTime) {
        debug_assert!(self.active.is_empty() && self.inactive.is_empty() && self.nba.is_empty());
        self.now = t;
        self.delta = 0;
        self.phase += 1;
        if let Some(slot) = self.future.remove(&t) {
            for item in slot.active {
                self.enqueue_item(item);
            }
            self.nba = slot.nba;
            self.nba_values = slot.values;
        }
    }

    /// デルタを 1 回数える。上限 (`max_delta`) を超えたら `Err` (上限ちょうどまで許す。Q-7、N-14)。
    pub(crate) fn bump_delta(&mut self, max_delta: u64) -> Result<(), RuntimeError> {
        self.delta += 1;
        if self.delta > max_delta {
            return Err(RuntimeError::DeltaLimit {
                time: self.now,
                limit: max_delta,
            });
        }
        self.phase += 1;
        Ok(())
    }

    /// Active から取り出した要素 `item` を実行する前に、今の Active 領域の区切りの中での再実行を
    /// 数える (M1-T28)。
    ///
    /// 区切り = スロットの開始、または直前のデルタ ([`bump_delta`](Self::bump_delta)) から、次のデルタ
    /// までの Active 領域。同じ区切りの中で同じスレッドを 2 回目以降に実行することを「再実行」と呼び、
    /// スレッドごとに数える。再実行の回数が `max_delta` を超えたら `Err` (上限ちょうどまで許す。
    /// `--max-delta` の境界 (Q-7) と同じ)。2 つの `always @*` が共有する変数を書き合って、Active 領域の
    /// 中で互いに起こし合う 0 遅延のループ (§4.4.2.2 の Active 領域を出ない。デルタが増えない) を止める。
    ///
    /// 数え方はスレッドの ID と区切りの番号だけで決まるので決定的 (取り出し方 `--sched-order` を変えても、
    /// ループの中の同じスレッドが上限に達する)。費用は実行 1 回ごとに表の 1 要素の比較と加算。
    ///
    /// ゲートとスイッチ網も同じ規則で数える (0 遅延のゲートの発振を止める。M2 plan §4.4 の 3)。遅延の事象は
    /// 必ず後の時刻に起きるので数えない。スイッチ網は `1 + 作業量 / D` 回と数える ([`comp_work_unit`])。割るのは
    /// 作業量の合計: 1 回ごとに割ると、D が 1 回の作業量より大きい網で 0 に切り捨てられる。
    #[inline]
    pub(crate) fn note_run(
        &mut self,
        item: ActiveItem,
        max_delta: u64,
    ) -> Result<(), RuntimeError> {
        let phase = self.phase;
        let e = match item {
            ActiveItem::Thread { th, .. } => &mut self.reruns[th],
            ActiveItem::Gate(g) => &mut self.gate_reruns[g],
            ActiveItem::Comp(c) => &mut self.comp_reruns[c],
            ActiveItem::Pending { .. } => return Ok(()),
        };
        if e.0 != phase {
            *e = (phase, 0);
            if let ActiveItem::Comp(c) = item {
                self.comp_work[c].0 = 0;
            }
            return Ok(());
        }
        e.1 += 1;
        let mut count = e.1;
        if let ActiveItem::Comp(c) = item {
            let (work, size) = self.comp_work[c];
            count = count.saturating_add(work / comp_work_unit(size, max_delta));
        }
        if count > max_delta {
            return Err(RuntimeError::ActiveLimit {
                time: self.now,
                limit: max_delta,
            });
        }
        Ok(())
    }

    /// スイッチ網 `c` を解いた作業量 (節点と辺の延べ数。総当たりの分を含む) を足す。区切りの中の最初の実行は再実行ではないので数えない。
    /// 上限は次の [`note_run`](Self::note_run) が調べる。
    pub(crate) fn note_comp_work(&mut self, c: CompId, work: u64) {
        if self.comp_reruns[c].1 > 0 {
            let w = &mut self.comp_work[c];
            w.0 = w.0.saturating_add(work);
        }
    }

    /// Inactive を全部 Active の末尾に移す (規則 3)。
    pub(crate) fn move_inactive(&mut self) {
        let mut v = std::mem::take(&mut self.inactive);
        for &item in &v {
            self.enqueue_item(item);
        }
        v.clear();
        self.inactive = v;
    }

    /// Active・Inactive・NBA が全部空か。
    pub(crate) fn slot_idle(&self) -> bool {
        self.active.is_empty() && self.inactive.is_empty() && self.nba.is_empty()
    }

    /// 燃料を `n` 減らす。足りなければ 0 にして `Err`。
    pub(crate) fn consume_fuel(&mut self, n: u64) -> Result<(), RuntimeError> {
        match self.fuel.checked_sub(n) {
            Some(f) => {
                self.fuel = f;
                Ok(())
            }
            None => {
                self.fuel = 0;
                Err(RuntimeError::Fuel)
            }
        }
    }

    /// スレッドが Active に入っているか。
    pub fn is_queued(&self, th: ThreadId) -> bool {
        self.queued.get(th).copied().unwrap_or(false)
    }
}

/// 要素がまだ有効か (スレッドは世代が同じ (m-11)、遅延の事象は取り消されていない)。
#[inline(always)]
fn item_live(gens: &IndexVec<ThreadId, u64>, pending: &PendingTable, item: ActiveItem) -> bool {
    match item {
        ActiveItem::Thread { th, generation } => gens[th] == generation,
        ActiveItem::Gate(_) | ActiveItem::Comp(_) => true,
        ActiveItem::Pending { id, generation } => pending.is_live(id, generation),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// M2 plan §4.9.5: 網の作業量を再実行 1 回に換算する単位 `max(16, ceil(4·N² / max_delta))`。桁あふれしない。
    #[test]
    fn comp_work_unit_values() {
        for (size, max_delta, want) in [
            (0, 1_000_000, 16),
            (2_000, 1_000_000, 16),
            (2_001, 1_000_000, 17),
            (100_000, 1_000_000, 40_000),
            (10, 0, 400),
            (u64::MAX, 1, u64::MAX),
        ] {
            assert_eq!(comp_work_unit(size, max_delta), want, "{size} {max_delta}");
        }
    }

    /// §9.4.1 / TC70 / N-14: 時刻 0 からの `#(-1)` (2^64-1 刻み) も起きない。
    #[test]
    fn wake_time_max_never_happens() {
        assert_eq!(wake_time(0, u64::MAX), None);
        assert_eq!(wake_time(1, u64::MAX), None);
        assert_eq!(wake_time(1, u64::MAX - 1), None);
        assert_eq!(wake_time(0, u64::MAX - 1), Some(u64::MAX - 1));
        assert_eq!(wake_time(5, 3), Some(8));
    }

    fn thread() -> Thread {
        Thread {
            stack: Vec::new(),
            parent: None,
            join_pending: 0,
            registered: Vec::new(),
            permanent: false,
            proc_inst: None,
            detached: false,
        }
    }

    /// TC30-1 (m-11): 終わったスレッドの古い要素 (Active・Inactive・未来のスロット) は、ID を再利用した
    /// 新しいスレッドを走らせない。古い要素を捨てるときに新しいスレッドの旗を壊さない。
    #[test]
    fn stale_thread_items_are_dropped() {
        let d = crate::net::empty_design();
        for order in [
            SchedOrder::Fifo,
            SchedOrder::Reverse,
            SchedOrder::Shuffle { seed: 9 },
        ] {
            let mut s = SchedState::new(&d, order, u64::MAX);
            let mut frames = FrameArena::new(1024);
            let a = s.alloc_thread(thread());
            s.enqueue(a);
            let item = s.thread_item(a);
            s.inactive.push(item);
            s.schedule_thread_at(a, 7);
            s.finish_thread(a, &mut frames);
            // 要素が残っているだけの未来のスロットは実行しない。
            assert_eq!(s.clone().next_slot_time(), None, "{order}");

            let b = s.alloc_thread(thread());
            assert_eq!(a, b);
            assert!(!s.is_queued(b));
            s.move_inactive();
            assert_eq!(s.pop_active(), None, "{order}");
            s.enqueue(b);
            // 新しい要素だけが 1 回出る。
            assert!(s.is_queued(b));
            assert_eq!(s.pop_active(), Some(s.thread_item(b)));
            assert_eq!(s.pop_active(), None);
            s.schedule_thread_at(b, 9);
            assert_eq!(s.next_slot_time(), Some(9));
            s.begin_slot(9);
            assert_eq!(s.pop_active(), Some(s.thread_item(b)));

            // 古い要素と新しい要素が同時に Active にあっても、新しい要素は 1 回だけ。
            s.enqueue(b);
            s.finish_thread(b, &mut frames);
            let c = s.alloc_thread(thread());
            s.enqueue(c);
            assert_eq!(s.active().len(), 2);
            assert_eq!(s.pop_active(), Some(s.thread_item(c)));
            assert_eq!(s.pop_active(), None);
        }
    }

    /// [`SchedState::cancel_wakeups`] (`disable` の土台): Active・Inactive・未来の要素と待ち合わせが無効になり、
    /// スレッドは生きたまま、その後の `enqueue` で 1 回だけ動く。その後の待ち合わせも普通に起きる。
    #[test]
    fn cancel_wakeups_then_enqueue_runs_once() {
        let d = crate::net::empty_design();
        let sig = SignalId::from_u32(0);
        for order in [
            SchedOrder::Fifo,
            SchedOrder::Reverse,
            SchedOrder::Shuffle { seed: 3 },
        ] {
            for place in 0..4 {
                let mut s = SchedState::new(&d, order, u64::MAX);
                let th = s.alloc_thread(thread());
                match place {
                    0 => s.enqueue(th),
                    1 => s.inactive.push(s.thread_item(th)),
                    2 => s.schedule_thread_at(th, 7),
                    _ => s.register_wait(th, sig, EdgeFilter::Any),
                }
                s.cancel_wakeups(th);
                assert!(s.thread(th).is_some() && !s.is_queued(th));
                assert!(s.th(th).registered.is_empty());
                assert_eq!(s.waits(sig).live(), 0);
                s.notify_change(&d, sig, Edge::None, None); // 取り消した待ち合わせは起きない
                s.enqueue(th);
                s.move_inactive();
                assert_eq!(s.pop_active(), Some(s.thread_item(th)), "{order} {place}");
                assert_eq!(s.pop_active(), None, "{order} {place}");
                assert_eq!(s.next_slot_time(), None, "{order} {place}");
                s.register_wait(th, sig, EdgeFilter::Any);
                s.notify_change(&d, sig, Edge::None, None);
                s.notify_change(&d, sig, Edge::None, None);
                assert_eq!(s.pop_active(), Some(s.thread_item(th)), "{order} {place}");
                assert_eq!(s.pop_active(), None);
            }
        }
    }

    #[test]
    fn sched_order_parse() {
        assert_eq!("fifo".parse::<SchedOrder>(), Ok(SchedOrder::Fifo));
        assert_eq!("reverse".parse::<SchedOrder>(), Ok(SchedOrder::Reverse));
        assert_eq!(
            "shuffle:18446744073709551615".parse::<SchedOrder>(),
            Ok(SchedOrder::Shuffle { seed: u64::MAX })
        );
        assert_eq!(
            "shuffle:0xdeadbeef".parse::<SchedOrder>(),
            Ok(SchedOrder::Shuffle { seed: 0xdead_beef })
        );
        assert_eq!(
            "shuffle:0".parse::<SchedOrder>(),
            Ok(SchedOrder::Shuffle { seed: 0 })
        );
        for bad in [
            "shuffle:",
            "shuffle:abc",
            "shuffle:-1",
            "shuffle:+1",
            "lifo",
            "shuffle:0x",
        ] {
            assert!(bad.parse::<SchedOrder>().is_err(), "{bad}");
        }
        assert_eq!(SchedOrder::Shuffle { seed: 7 }.to_string(), "shuffle:7");
    }
}
