//! MIR の検証器の M2 の部分 (M2-T3a。`docs/milestones/M2/plan.md` §4.1〜§4.3、§4.9〜§4.11、§5.1、§7)。
//!
//! # ネットの表 ([`NetTable`])
//! - 範囲: 各表の範囲 (`members`/`taps`/`segs`/`pins`/`nodes`/`switches`) が表の中、番号 (`UnitId`・
//!   `DrvSlotId`・`CompId`・`SignalId`・`InstId`・`DriverId`・`ConstRef`) が範囲の中
//!   ([`VerifyErrorKind::OutOfRange`])。同じ表を指す範囲どうしは重ならない。
//! - 信号: `StoreKind::DriverSlot(k)` ⇔ 種類 `DriverSlot` で `slots[k].sig` が自分。単位で管理する範囲
//!   (`net.segs`) を持つ信号は `Unit` か `Overridable`、`Unit` は範囲を持つ。`Overridable` は変数・ネット。
//!   `net` を持てるのはネット・隠れたネット・変数。
//! - 信号の範囲 ([`crate::net::SigSeg`]): 要素の有無が信号の形と合い、ビットが信号と単位に収まり、
//!   `(elem, sig_bit_lo)` の昇順で重ならず、同じ単位のメンバ `(sig, elem, sig_bit_lo - unit_bit_lo)` がある。
//! - 単位: 幅 1 以上、メンバ 1 個以上。メンバのビット `[bit_lo, bit_lo + width)` と要素が信号に収まり
//!   (TC8 の 2・3)、メンバの信号の `store` は `Unit`/`Overridable`、メンバの全ビットがその信号の
//!   `segs` で覆われる。タップ `(slot, slot_bit_lo, unit_bit_lo)` は昇順で、枠と単位の幅に収まり、同じビットに当たる
//!   枠の対象のメンバがある。`Strength` ⇔ `strength_off: Some` (アリーナに収まる)、`supply*` は `Strength`
//!   (m-5、TC8 の 14)、`trireg` も `Strength` (§4.7、v1.3)、網に入った単位は `Strength` (TC8 の 13)、
//!   `Res4 { s }` は `s` が駆動強度 (highz・電荷強度でない) で全タップの枠が `Value4`・強度 `(s, s)`、
//!   `tri0`/`tri1` の `Res4` は `s >= strong` (§3.4)、`trireg` の電荷強度は電荷強度、`decay` は `trireg` だけ。
//!   0 でないネットの遅延がある単位は、`tri0`/`tri1` か、`Overridable` のメンバがあれば `Strength` (v1.6):
//!   `Res4` は強度と `release` の後の値をドライバの枠から求め直すので、遅延の途中の「今の値」が分からない。
//! - 枠: 信号の種類が `DriverSlot` (TC8 の 5)・配列でない・整数で 2/4 値が対象と同じ・ビット
//!   `[bit_lo, bit_lo + 枠の幅)` が対象に収まる。`Strength` の形 ⇔
//!   `strength_off: Some`。駆動強度が `(highz0, highz1)` でなく、電荷強度を含まない (ゲートも同じ)。定数は枠と
//!   同じ形。タップが 1 個以上。書かれるビット (駆動の位置・ゲートの出力) はタップで覆われ、同じビットの書き手は
//!   1 つ、定数の枠では 0。プロセスと n 入力ゲート・buf/not が書く枠は `Value4`。静的な感度を持たない。
//! - 強度の面どうし、強度の面と信号の格納は、アリーナの区間が重ならない。
//! - ゲート: 出力が先頭に並び (TC8 の 9: 出力の端子の `out` が `None` は誤り)、種類ごとの端子の数、
//!   `reads_strength` は MOS/cmos のデータ入力だけ。曖昧な出力のゲートは `Strength` の枠に書き、`Direct` は
//!   n 入力ゲートと buf/not だけで、そのビットは単位で管理しない。ゲートが書く枠の強度 (`DriverSlot::strength`)
//!   は、枠の形によらずゲートの強度と同じ (電源の端子の判定が枠の強度を見るため)。MOS/cmos は駆動強度を指定できず
//!   (§28.7)、出力の強度はデータで決まるので、どちらの欄も**既定の `(strong0, strong1)`** を規約にする。§28.13、
//!   §28.14 で supply は strong 以下に下がるため、これは出力の強さの上限でもある (反対の側が supply にならない)。
//!   `gate_sens`・`gate_strength_sens` は、端子の (信号, ビット) から作った表と同じ (欠け・余分・並び順。M2-T11c)。
//! - 網: 節点は `(unit, bit)` の昇順で重複なし、単位の `comp` がその網で、網に入った単位の全ビットが節点。
//!   スイッチの端子は網の節点の範囲か電源 ([`SwitchTerm::Rail`]) で、両端とも電源のものは無い。制御は `tranif`
//!   だけ。`comp_sens` は、制御の (信号, ビット) から作った表と同じ。
//! - 電源の端子: 単位が `supply0`/`supply1`・`comp: None`・ビットが単位の幅の中で、値が `Su0`/`Su1` に確定する
//!   (反対の側の強度が supply の枠のタップが無く、メンバの信号が `Overridable` でない。plan §4.9.4)。
//!
//! # 上書きの位置 (`SpecInfo.overrides`、R-8)
//! 対象は局所番号 + 定数の選択 (`Sel.elem` は `OverrideSite.args` の定数、ビットは静的)。`force` の対象は
//! 変数全体・ネット・ネットの定数の選択 (配列のネットの要素を含む)、`assign` は変数全体だけ。全インスタンスで
//! 対象の信号が `StoreKind::Overridable`。`force` の対象のビットの単位は、全メンバの信号が `Overridable`
//! (runtime が別名に広げる。V-90)。`body` と `sens` は両方あるか両方無いかで、`body` は同じ位置の
//! `ProcKind::Override` で、その `WaitEvent` の感度は `sens` と同じ。`ProcKind::Override` の本体は位置から指され、
//! 時刻 0 に起動しない。
//! `force`/`release` の対象のネットのビットは、全インスタンスで単位に管理される (§4.2 の 6)。対象が変数なら、
//! 連続のドライバ (連続代入・ポート接続・ゲート) が直接書いていてはいけない (§5.1: 連続のドライバを持つ変数は
//! ネットと同じ扱いで、ドライバの値を枠に残す)。手続きだけが書く変数は単位を持たなくてよい。
//!
//! # 本体の書き込み (M2-T3a-fix)
//! 書き込みごとに、特殊化の**全インスタンス**で `inst_slots` を引く。実体がネット・変数なら、書くビット範囲が
//! 単位の `segs` と重なってはいけない (単位のビットを書くのは runtime の解決だけ。[`StoreKind::Unit`])。実体が枠なら
//! 上の枠の規則。単位の無い設計 (M1 の MIR) ではどちらも対象が無く、調べない。
//!
//! 連続の駆動 (連続代入・ポート接続・ゲートの `Direct` の出力) が直接書くビットの書き手は 1 つ (単位の無い設計でも)。
//! 複数のドライバは枠に書いて、単位の解決で合わせる (§4.1)。
//!
//! 連続代入・ポート接続の書き込み先は規則 (5) の駆動の位置で、配列の要素の選択を持たない。
//!
//! # 部分選択の駆動の位置 ([`crate::ir::Inst::DrivePart`]、M2-T14a-slot)
//! 特殊化の全インスタンスで、`NetTable.drives` に位置があり、書くビットが実体に収まり (枠ならちょうど枠の全体)、
//! 上の「本体の書き込み」の規則を満たす。幅は命令が持つので、全インスタンスで同じ。その局所番号は `DrivePart`
//! 以外で使わず (実体の幅がインスタンスごとに違うため)、1 つの位置を使う `DrivePart` は特殊化で 1 個だけ。`Store`/`DriveDelayed` の定数の選択のビットは対象の
//! ビットなので、対象の一部しか持たない枠には使えない。
//!
//! # 検証器で区別できないもの
//! 規則 (5) の局所番号が配列のネットの要素 `k` を指すつもりで `SlotEntry.off` に配列の先頭を入れた (要素の指定
//! 忘れ) 場合、要素 0 を指す正しい位置と同じ形なので見つけられない (mirgen のゴールドで確かめる)。
//!
//! 対象に直接書く `DrivePart` の位置 (`NetTable.drives`) や `Store` の定数の選択が違うビットを指していても、信号の
//! 範囲の中で、単位の管理するビットにも、ほかの連続の書き手のビットにも掛からなければ見つけられない (誰も書かない
//! ビットが残るだけで、正しい設計にもそういうビットはある。設計集の出力で確かめる)。

use std::collections::BTreeSet;
use std::ops::Range;

use svsim_common::Idx;
use svsim_logic::ops::select::{Index, index_value, index_value2};
use svsim_logic::strength::{DriveStrength, Strength};

use super::{BodyCx, BodyRole, Verifier, VerifyErrorKind};
use crate::ids::{
    CompId, DrivePosId, DrvSlotId, GateId, InstId, LocalSigId, MirSpecId, OverrideSiteId,
    ProcInstId, SignalId, UnitId,
};
use crate::ir::{
    BitSel, Body, CodeRef, Operand, OverrideKind, OverrideSite, ProcKind, SigPlace, SignalInfo,
    SignalKind, SlotEntry, Terminator,
};
use crate::net::{
    BitSensTable, GateKind, GateOut, ResKind, ResMode, SigSeg, SlotFormat, StoreKind, SwitchKind,
    SwitchTerm, UnitTap, overlapping_segs, sens_pos,
};
use crate::vtype::VType;

/// 要素の有無が信号の形と合い、範囲の中か。
fn elem_ok(s: &SignalInfo, elem: Option<u64>) -> bool {
    match (elem, &s.storage.array) {
        (None, None) => true,
        (Some(e), Some(a)) => a.elem_count().is_some_and(|n| e < n),
        _ => false,
    }
}

/// 整数の信号の幅 (要素の幅)。
fn int_width(s: &SignalInfo) -> Option<u32> {
    match s.ty {
        VType::Int { width, .. } => Some(width),
        _ => None,
    }
}

/// 範囲 `r` が長さ `len` の表の中か。
fn range_in(r: &Range<u32>, len: usize) -> bool {
    r.start <= r.end && r.end as usize <= len
}

/// 範囲どうしが重ならないか (空の範囲は無視)。
fn disjoint(mut v: Vec<Range<u32>>) -> bool {
    v.retain(|r| r.start < r.end);
    v.sort_by_key(|r| (r.start, r.end));
    v.windows(2).all(|w| w[0].end <= w[1].start)
}

/// ネットのように扱う信号の種類 (ネット・隠れたネット)。
fn is_netlike(k: SignalKind) -> bool {
    matches!(k, SignalKind::Net | SignalKind::Hidden)
}

/// 駆動強度として正しいか: `(highz0, highz1)` でなく、電荷強度 (`trireg` だけ。§28.11) を含まない。
fn drive_strength_ok(s: DriveStrength) -> bool {
    !(s.s0 == Strength::HighZ && s.s1 == Strength::HighZ) && !s.s0.is_charge() && !s.s1.is_charge()
}

/// `segs` が要素 `elem` のビット `[lo, hi)` を全部覆うか。
fn segs_cover(segs: &[SigSeg], elem: Option<u64>, lo: u32, hi: u32) -> bool {
    let mut at = u64::from(lo);
    for g in overlapping_segs(segs, elem, lo, hi) {
        if u64::from(g.sig_bit_lo) > at {
            return false;
        }
        at = at.max(u64::from(g.sig_bit_lo) + u64::from(g.width));
    }
    at >= u64::from(hi)
}

/// 連続代入・ポート接続の本体か。
fn is_cont(cx: &BodyCx<'_>) -> bool {
    matches!(
        cx.role,
        BodyRole::Proc(ProcKind::ContAssign { .. } | ProcKind::PortConn { .. })
    )
}

/// 局所番号・信号の印: ドライバの枠。
const DRV: u8 = 1;
/// 印: 単位で管理する範囲を持つ。
const SEGS: u8 = 2;
/// 印: `force`/`release` の対象の変数。
const FORCED_VAR: u8 = 4;

/// ネットの検査の索引 (全インスタンスを何度もなめないため)。
#[derive(Default)]
pub(super) struct NetIndex {
    /// 特殊化ごとのインスタンス (信号表の範囲が正しいものだけ)。
    spec_insts: Vec<Vec<InstId>>,
    /// 特殊化・局所番号ごとの印: 全インスタンスの実体の信号の印の和 (インスタンスの並びに依存しない)。
    slot_flags: Vec<Vec<u8>>,
    /// 信号ごとの印。
    sig_flags: Vec<u8>,
    /// プロセスの本体ごとの実体。
    proc_insts: Vec<Vec<ProcInstId>>,
    /// 枠のタップが覆うビット `(枠, 先頭, 終わり)`。昇順で、つながる範囲はまとめてある。
    cover: Vec<(u32, u64, u64)>,
    /// 連続の駆動 (駆動の位置とゲートの出力) の書き込み (最後に書き手の重複を調べる)。
    writes: Vec<DriveWrite>,
    /// `DrivePart` が使った (特殊化, 位置)。
    part_pos: BTreeSet<(MirSpecId, DrivePosId)>,
}

/// 枠の書き手。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Writer {
    /// ゲートの端子 (`gate_pins` の中のゲートの端子の番号)。
    Gate(GateId, u32),
    /// 駆動の位置: プロセスの実体と局所番号 (連結の左辺の葉はそれぞれ別のドライバ)。
    Proc(ProcInstId, LocalSigId),
}

/// 連続の駆動が書く所。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum DriveTarget {
    Slot(DrvSlotId),
    /// 直接書くネット・変数 (の要素)。
    Direct(SignalId, Option<u64>),
}

impl std::fmt::Display for DriveTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DriveTarget::Slot(k) => write!(f, "slot{}", k.as_u32()),
            DriveTarget::Direct(s, None) => write!(f, "signal{}", s.as_u32()),
            DriveTarget::Direct(s, Some(e)) => write!(f, "signal{}[{e}]", s.as_u32()),
        }
    }
}

/// 書き込み先のビット `[lo, hi)` への書き込み。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct DriveWrite {
    target: DriveTarget,
    writer: Writer,
    lo: u32,
    hi: u32,
}

/// 書き込み先の要素。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ElemSel {
    /// 1 個 (配列でなければ `None`)。
    One(Option<u64>),
    /// 静的に決まらない (どの要素かもしれない)。
    Any,
}

impl Verifier<'_> {
    // -----------------------------------------------------------------------------------------
    // 索引と、本体の書き込み・読み出しの規則 (M2-T3a-fix)
    // -----------------------------------------------------------------------------------------

    /// [`NetIndex`] を作る。
    pub(super) fn build_net_index(&mut self) {
        let d = self.d;
        let mut ix = NetIndex {
            spec_insts: vec![Vec::new(); d.specs.len()],
            slot_flags: vec![Vec::new(); d.specs.len()],
            sig_flags: Vec::with_capacity(d.signals.len()),
            proc_insts: vec![Vec::new(); d.procs.len()],
            ..NetIndex::default()
        };
        for (iid, inst) in d.insts.iter_enumerated() {
            let Some(spec) = d.specs.get(inst.spec) else {
                continue;
            };
            let sl = &inst.slots;
            if sl.start <= sl.end
                && sl.end - sl.start == spec.n_slots
                && sl.end as usize <= d.inst_slots.len()
            {
                ix.spec_insts[inst.spec.index()].push(iid);
            }
        }
        for s in d.signals.iter() {
            let mut f = 0;
            if s.kind == SignalKind::DriverSlot || matches!(s.store, StoreKind::DriverSlot(_)) {
                f |= DRV;
            }
            if s.net.as_ref().is_some_and(|n| n.segs.start < n.segs.end) {
                f |= SEGS;
            }
            ix.sig_flags.push(f);
        }
        for (spec, sp) in d.specs.iter_enumerated() {
            for o in sp.overrides.iter() {
                if o.kind != OverrideKind::Force {
                    continue;
                }
                for &iid in &ix.spec_insts[spec.index()] {
                    for t in &o.targets {
                        if let Some(e) = self.entry(iid, t.slot)
                            && d.signals
                                .get(e.sig)
                                .is_some_and(|s| s.kind == SignalKind::Var)
                        {
                            ix.sig_flags[e.sig.index()] |= FORCED_VAR;
                        }
                    }
                }
            }
        }
        for (k, insts) in ix.spec_insts.iter().enumerate() {
            let fl = &mut ix.slot_flags[k];
            // 部分選択の駆動の位置は、全インスタンスで直接書くときも、ほかの使い方をしてはいけない。
            let spec = MirSpecId::new(k);
            fl.resize(d.specs[spec].n_slots as usize, 0);
            for &(_, s) in self.part_slots.range((spec, 0)..=(spec, u32::MAX)) {
                if let Some(f) = fl.get_mut(s as usize) {
                    *f |= DRV;
                }
            }
            for &iid in insts {
                let sl = &d.insts[iid].slots;
                let es = &d.inst_slots[sl.start as usize..sl.end as usize];
                for (f, e) in fl.iter_mut().zip(es) {
                    *f |= ix.sig_flags.get(e.sig.index()).copied().unwrap_or(0);
                }
            }
        }
        for (i, pi) in d.proc_insts.iter_enumerated() {
            if let Some(l) = ix.proc_insts.get_mut(pi.proc.index()) {
                l.push(i);
            }
        }
        let mut cover: Vec<(u32, u64, u64)> = Vec::with_capacity(d.nets.taps.len());
        for u in d.nets.units.iter() {
            let ts = d.nets.taps.get(u.taps.start as usize..u.taps.end as usize);
            for t in ts.unwrap_or(&[]) {
                let lo = u64::from(t.slot_bit_lo);
                cover.push((t.slot.as_u32(), lo, lo + u64::from(t.width)));
            }
        }
        cover.sort_unstable();
        for c in cover {
            match ix.cover.last_mut() {
                Some(l) if l.0 == c.0 && c.1 <= l.2 => l.2 = l.2.max(c.2),
                _ => ix.cover.push(c),
            }
        }
        self.net_ix = ix;
    }

    /// インスタンス `inst` の局所番号 `s` の実体 (範囲外なら `None`)。
    fn entry(&self, inst: InstId, s: LocalSigId) -> Option<SlotEntry> {
        let r = &self.d.insts[inst].slots;
        let i = r.start.checked_add(s.as_u32()).filter(|&i| i < r.end)?;
        self.d.inst_slots.get(i as usize).copied()
    }

    fn slot_flags(&self, spec: MirSpecId, s: LocalSigId) -> u8 {
        let l = self.net_ix.slot_flags.get(spec.index());
        l.and_then(|l| l.get(s.index())).copied().unwrap_or(0)
    }

    fn sig_flags(&self, s: SignalId) -> u8 {
        self.net_ix.sig_flags.get(s.index()).copied().unwrap_or(0)
    }

    /// どれかのインスタンスでドライバの枠になる局所番号か。
    pub(super) fn is_driver_slot(&self, spec: MirSpecId, s: LocalSigId) -> bool {
        self.slot_flags(spec, s) & DRV != 0
    }

    /// 枠になりうる局所番号を駆動の位置の書き込み先以外で使っていないか (§4.3: 読む側は規則 (1) の局所番号で
    /// 解決後の値を読む)。
    pub(super) fn check_not_driver_slot(&mut self, cx: &BodyCx<'_>, s: LocalSigId, what: &str) {
        if self.is_driver_slot(cx.spec, s) {
            self.err_at(
                Some(cx),
                VerifyErrorKind::DriverPlace,
                format!("driver slot s{} used as {what}", s.as_u32()),
            );
        }
    }

    /// 枠 `k` のビット `[lo, hi)` がタップで覆われるか。
    fn slot_covered(&self, k: DrvSlotId, lo: u32, hi: u32) -> bool {
        let c = &self.net_ix.cover;
        let i = c.partition_point(|c| (c.0, c.2) <= (k.as_u32(), u64::from(lo)));
        c.get(i)
            .is_some_and(|c| c.0 == k.as_u32() && c.1 <= u64::from(lo) && u64::from(hi) <= c.2)
    }

    /// 定数の添字の値 (interp と同じ読み方。§11.5.1)。X/Z なら `Unknown`。
    fn const_index(&self, c: crate::ids::ConstRef) -> Index {
        let k = &self.d.consts;
        if !k.contains(c) {
            return Index::Unknown;
        }
        let signed = matches!(k.ty(c), VType::Int { signed: true, .. });
        match (k.logic(c), k.bits(c)) {
            (Some(v), _) => index_value(v, signed),
            (_, Some(v)) => index_value2(v, signed),
            _ => Index::Unknown,
        }
    }

    /// 実体 `e` に場所 `p` を当てはめたときの要素とビット範囲 `[lo, hi)`。何も書かない (添字が範囲外・X。
    /// §11.5.1) か、形の誤り (別の検査が報告する) なら `None`。`args` は `p.sel.elem` が指す列。
    fn touched(
        &self,
        spec: MirSpecId,
        e: SlotEntry,
        p: &SigPlace,
        args: &[Operand],
    ) -> Option<(ElemSel, u32, u32)> {
        let s = self.d.signals.get(e.sig)?;
        let w = int_width(s)?;
        let elem = match (&s.storage.array, p.sel.elem) {
            (None, None) => ElemSel::One(None),
            (None, Some(_)) => return None,
            (Some(a), Some(r)) => {
                let mut idx = Vec::with_capacity(r.len as usize);
                let mut known = true;
                for op in r.get(args)? {
                    match op {
                        Operand::Const(c) => match self.const_index(*c) {
                            Index::Value(v) => idx.push(v),
                            Index::Unknown => return None,
                        },
                        _ => known = false,
                    }
                }
                if known {
                    ElemSel::One(Some(a.linear_index(&idx)?))
                } else {
                    ElemSel::Any
                }
            }
            // 規則 (5) の駆動の位置: `off` が要素の先頭を指す。
            (Some(a), None) if self.drive_slots.contains(&(spec, p.slot.as_u32())) => {
                let rel = e.off.0.checked_sub(s.storage.off.0)?;
                ElemSel::One(Some(u64::from(rel.checked_div(a.elem_words)?)))
            }
            (Some(_), None) => ElemSel::Any,
        };
        let (lo, hi) = match p.sel.bits {
            BitSel::All | BitSel::Dyn { .. } => (0, w),
            BitSel::Const { lo, width } => {
                let clip = |x: i64| x.clamp(0, i64::from(w)) as u32;
                (clip(lo), clip(lo.saturating_add(i64::from(width))))
            }
        };
        (lo < hi).then_some((elem, lo, hi))
    }

    /// 本体の信号への書き込み (モジュールの doc の「本体の書き込み」)。`drive` は駆動の位置
    /// (`ContAssign`/`PortConn` の本体の `Store`/`DriveDelayed`) か。誤りは最初の 1 インスタンスだけ報告する。
    pub(super) fn check_sig_write(&mut self, cx: &BodyCx<'_>, dst: &SigPlace, drive: bool) {
        use VerifyErrorKind::DriverPlace as P;
        if drive {
            self.record_writers(cx, dst, |_, _| None);
        }
        let fl = self.slot_flags(cx.spec, dst.slot);
        if fl == 0 {
            return;
        }
        let ls = dst.slot.as_u32();
        if fl & DRV != 0 && !drive {
            self.err_at(
                Some(cx),
                P,
                format!(
                    "driver slot s{ls} written outside a continuous assignment/port connection"
                ),
            );
            return;
        }
        for i in 0..self.net_ix.spec_insts[cx.spec.index()].len() {
            let iid = self.net_ix.spec_insts[cx.spec.index()][i];
            if let Err(m) = self.write_ok(cx, iid, dst) {
                self.err_at(Some(cx), P, format!("s{ls} in inst{}: {m}", iid.as_u32()));
                break;
            }
        }
    }

    /// 駆動の位置 `dst` の書き手を記録する (動くのは `proc_insts` にある実体だけ)。`range` はインスタンスから書く
    /// ビットを求める (`None` なら `dst` のビット)。
    fn record_writers(
        &mut self,
        cx: &BodyCx<'_>,
        dst: &SigPlace,
        range: impl Fn(&Self, InstId) -> Option<(u32, u32)>,
    ) {
        let CodeRef::Proc(p) = cx.code else { return };
        for i in 0..self.net_ix.proc_insts[p.index()].len() {
            let pi = self.net_ix.proc_insts[p.index()][i];
            let inst = self.d.proc_insts[pi].inst;
            if inst.index() < self.d.insts.len()
                && let Some(e) = self.entry(inst, dst.slot)
                && let Some(s) = self.d.signals.get(e.sig)
                && let Some((elem, lo, hi)) = self.touched(cx.spec, e, dst, &cx.body().args)
            {
                let target = match (s.store, elem) {
                    (StoreKind::DriverSlot(k), _) => DriveTarget::Slot(k),
                    (_, ElemSel::One(el)) => DriveTarget::Direct(e.sig, el),
                    (_, ElemSel::Any) => continue,
                };
                let (lo, hi) = range(self, inst).unwrap_or((lo, hi));
                let writer = Writer::Proc(pi, dst.slot);
                self.net_ix.writes.push(DriveWrite {
                    target,
                    writer,
                    lo,
                    hi,
                });
            }
        }
    }

    /// インスタンス `inst` での書き込みの検査。
    fn write_ok(&self, cx: &BodyCx<'_>, inst: InstId, dst: &SigPlace) -> Result<(), String> {
        let d = self.d;
        let Some(e) = self.entry(inst, dst.slot) else {
            return Ok(());
        };
        if self.sig_flags(e.sig) == 0 {
            return Ok(());
        }
        let Some((elem, lo, hi)) = self.touched(cx.spec, e, dst, &cx.body().args) else {
            return Ok(());
        };
        if let StoreKind::DriverSlot(k) = d.signals[e.sig].store
            && dst.sel.bits != BitSel::All
            && let Some(sl) = d.nets.slots.get(k)
            && d.signals.get(sl.target).and_then(int_width) != int_width(&d.signals[e.sig])
        {
            return Err(format!(
                "bit select on slot{}, which holds only a part of its target (use DrivePart)",
                k.as_u32()
            ));
        }
        self.bits_ok(cx, e, elem, lo, hi)
    }

    /// 実体 `e` (の要素 `elem`) のビット `[lo, hi)` に書いてよいか。
    fn bits_ok(
        &self,
        cx: &BodyCx<'_>,
        e: SlotEntry,
        elem: ElemSel,
        lo: u32,
        hi: u32,
    ) -> Result<(), String> {
        let d = self.d;
        let s = &d.signals[e.sig];
        let sn = e.sig.as_u32();
        if let StoreKind::DriverSlot(k) = s.store {
            let kn = k.as_u32();
            let Some(sl) = d.nets.slots.get(k) else {
                return Ok(());
            };
            if sl.format != SlotFormat::Value4 {
                return Err(format!(
                    "process drives slot{kn} whose format is {:?} (needs Value4)",
                    sl.format
                ));
            }
            if sl.constant.is_some() {
                return Err(format!("process drives the constant slot{kn}"));
            }
            if !self.slot_covered(k, lo, hi) {
                return Err(format!(
                    "bits [{lo}, {hi}) of slot{kn} are not all tapped by units"
                ));
            }
            return Ok(());
        }
        if let Some(net) = &s.net {
            let segs = d.nets.segs_of(&net.segs);
            let hit = match elem {
                ElemSel::One(el) => !overlapping_segs(segs, el, lo, hi).is_empty(),
                ElemSel::Any => segs.iter().any(|g| {
                    g.sig_bit_lo < hi && u64::from(g.sig_bit_lo) + u64::from(g.width) > lo.into()
                }),
            };
            if hit {
                return Err(format!(
                    "bits [{lo}, {hi}) of signal{sn} overlap unit-managed bits (only the \
                     resolution writes them; drive through a driver slot)"
                ));
            }
        }
        if is_cont(cx) && self.sig_flags(e.sig) & FORCED_VAR != 0 {
            return Err(format!(
                "variable signal{sn} is a force/release target, so its continuous driver must go \
                 through a driver slot (§5.1)"
            ));
        }
        Ok(())
    }

    /// 枠・直接書く信号の同じビットの連続の書き手が 1 つか (プロセスの実体・ゲートの出力の端子)。全本体の検査の後に
    /// 呼ぶ。書き込みの数 N に対して O(N log N)。
    pub(super) fn check_slot_writers(&mut self) {
        // 書き手ごとに範囲をまとめる (同じ駆動の位置が分岐ごとに `Store` を持つのは書き手 1 つ)。
        let mut v = std::mem::take(&mut self.net_ix.writes);
        v.sort_unstable();
        v.dedup_by(|b, a| {
            let same = a.target == b.target && a.writer == b.writer && b.lo <= a.hi;
            if same {
                a.hi = a.hi.max(b.hi);
            }
            same
        });
        v.sort_unstable_by_key(|w| (w.target, w.lo, w.hi, w.writer));
        let mut last: Option<DriveWrite> = None;
        for w in v {
            match last {
                Some(l) if l.target == w.target && w.lo < l.hi => {
                    self.derr(
                        VerifyErrorKind::NetTable,
                        format!(
                            "{} bit {}: written by both {:?} and {:?} (one writer per bit)",
                            w.target, w.lo, l.writer, w.writer
                        ),
                    );
                    if w.hi > l.hi {
                        last = Some(w);
                    }
                }
                _ => last = Some(w),
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // ネットの表
    // -----------------------------------------------------------------------------------------

    /// 感度の表の形 (`starts` が空か長さ = 信号の数 + 1、0 から単調に `items` の長さまで、`at` と `items` の長さが
    /// 同じ、各列が `(位置, 読み手)` の昇順で重複なし) と、端子・制御から作り直した組 `want` との一致を確かめる。
    ///
    /// 組が 1 つでも欠けると、その読み手は変化しても起きず、黙って誤った結果になるので、必ず全部を比べる。
    fn check_bit_sens<V: Copy + Ord + Idx>(
        &mut self,
        name: &str,
        t: &BitSensTable<V>,
        n_vals: usize,
        mut want: Vec<(SignalId, u64, V)>,
    ) {
        use VerifyErrorKind::{NetTable as N, OutOfRange as R};
        let n_sig = self.d.signals.len();
        if t.at.len() != t.items.len() {
            self.derr(N, format!("{name}: bit positions do not match the items"));
            return;
        }
        if t.starts.is_empty() {
            if !t.items.is_empty() {
                self.derr(N, format!("{name}: items without starts"));
            }
        } else if t.starts.len() != n_sig + 1
            || t.starts[0] != 0
            || t.starts.last().copied() != Some(t.items.len() as u32)
            || t.starts.windows(2).any(|w| w[0] > w[1])
        {
            self.derr(N, format!("{name}: malformed starts"));
            return;
        }
        if t.items.iter().any(|v| v.index() >= n_vals) {
            self.derr(R, format!("{name}: item out of range"));
        }
        want.sort_unstable();
        want.dedup();
        let mut rest = &want[..];
        for sig in self.d.signals.indices() {
            let i = sig.as_u32();
            let n = rest.partition_point(|e| e.0 <= sig);
            let (want, next) = rest.split_at(n);
            rest = next;
            let l = t.get(sig);
            let got = || l.at.iter().copied().zip(l.items.iter().copied());
            if !got().is_sorted_by(|a, b| a < b) {
                self.derr(
                    N,
                    format!("{name}: list of signal{i} not sorted by (bit, reader)"),
                );
            }
            if !got().eq(want.iter().map(|e| (e.1, e.2))) {
                self.derr(
                    N,
                    format!("{name}: list of signal{i} differs from the pins/switches"),
                );
            }
        }
    }

    /// 信号 `sig` (の要素 `elem`) のビット `bit` が単位で管理されるか。
    fn bit_in_unit(&self, sig: SignalId, elem: Option<u64>, bit: u32) -> bool {
        let d = self.d;
        let Some(net) = d.signals.get(sig).and_then(|s| s.net.as_ref()) else {
            return false;
        };
        !overlapping_segs(d.nets.segs_of(&net.segs), elem, bit, bit.saturating_add(1)).is_empty()
    }

    pub(super) fn check_nets(&mut self) {
        use VerifyErrorKind::{NetTable as N, OutOfRange as R};
        let d = self.d;
        let n = &d.nets;
        let n_sig = d.signals.len();
        let arena = u64::from(d.layout.len_words());
        let fits = |off: u32, bits: u32| u64::from(off) + u64::from(bits.div_ceil(8)) <= arena;

        // メンバの索引 (単位, 信号, 要素, 先頭のビット) (昇順。二分探索で引く)。
        let mut member_ix: Vec<(UnitId, SignalId, Option<u64>, u64)> = Vec::new();
        for (uid, u) in n.units.iter_enumerated() {
            let ms = n
                .members
                .get(u.members.start as usize..u.members.end as usize);
            for m in ms.unwrap_or(&[]) {
                member_ix.push((uid, m.sig, m.elem, u64::from(m.bit_lo)));
            }
        }
        member_ix.sort_unstable();
        for w in member_ix.windows(2) {
            if w[0] == w[1] {
                self.derr(
                    N,
                    format!(
                        "unit{}: duplicate member signal{}",
                        w[0].0.as_u32(),
                        w[0].1.as_u32()
                    ),
                );
            }
        }

        // ---- 信号 ----
        let mut seg_ranges = Vec::new();
        for (sid, s) in d.signals.iter_enumerated() {
            let i = sid.as_u32();
            let has_segs = s.net.as_ref().is_some_and(|x| x.segs.start < x.segs.end);
            match s.store {
                StoreKind::DriverSlot(k) => {
                    if s.kind != SignalKind::DriverSlot {
                        self.derr(N, format!("signal{i}: store DriverSlot on a {:?}", s.kind));
                    }
                    match n.slots.get(k) {
                        None => self.derr(R, format!("signal{i}: driver slot out of range")),
                        Some(sl) if sl.sig != sid => self.derr(
                            N,
                            format!("signal{i}: slot{} has another signal", k.as_u32()),
                        ),
                        _ => {}
                    }
                }
                _ if s.kind == SignalKind::DriverSlot => {
                    self.derr(
                        N,
                        format!("signal{i}: DriverSlot signal without store DriverSlot"),
                    );
                }
                StoreKind::Unit if !has_segs => {
                    self.derr(N, format!("signal{i}: store Unit without unit segments"));
                }
                StoreKind::Plain if has_segs => {
                    self.derr(N, format!("signal{i}: unit segments with store Plain"));
                }
                StoreKind::Overridable
                    if !matches!(
                        s.kind,
                        SignalKind::Var | SignalKind::Net | SignalKind::Hidden
                    ) =>
                {
                    self.derr(N, format!("signal{i}: {:?} cannot be overridable", s.kind));
                }
                _ => {}
            }
            if s.kind == SignalKind::DriverSlot && s.storage.array.is_some() {
                self.derr(N, format!("signal{i}: driver slot must not be an array"));
            }
            let Some(net) = &s.net else { continue };
            if !matches!(
                s.kind,
                SignalKind::Net | SignalKind::Hidden | SignalKind::Var
            ) {
                self.derr(N, format!("signal{i}: net info on a {:?}", s.kind));
            }
            if !range_in(&net.segs, n.sig_segs.len()) {
                self.derr(R, format!("signal{i}: segs out of range"));
                continue;
            }
            seg_ranges.push(net.segs.clone());
            let segs = n.segs_of(&net.segs);
            let w = int_width(s);
            for (k, g) in segs.iter().enumerate() {
                let Some(u) = n.units.get(g.unit) else {
                    self.derr(R, format!("signal{i} seg {k}: unit out of range"));
                    continue;
                };
                let ok = g.width >= 1
                    && elem_ok(s, g.elem)
                    && w.is_some_and(|w| {
                        u64::from(g.sig_bit_lo) + u64::from(g.width) <= u64::from(w)
                    })
                    && u64::from(g.unit_bit_lo) + u64::from(g.width) <= u64::from(u.width);
                if !ok {
                    self.derr(
                        N,
                        format!("signal{i} seg {k}: does not fit the signal/unit"),
                    );
                    continue;
                }
                let has_member = g.sig_bit_lo.checked_sub(g.unit_bit_lo).is_some_and(|lo| {
                    member_ix
                        .binary_search(&(g.unit, sid, g.elem, u64::from(lo)))
                        .is_ok()
                });
                if !has_member {
                    self.derr(
                        N,
                        format!(
                            "signal{i} seg {k}: unit{} has no matching member",
                            g.unit.as_u32()
                        ),
                    );
                }
            }
            for (k, w2) in segs.windows(2).enumerate() {
                let (a, b) = (&w2[0], &w2[1]);
                let ordered = (a.elem, a.sig_bit_lo) < (b.elem, b.sig_bit_lo);
                let overlap = a.elem == b.elem
                    && u64::from(a.sig_bit_lo) + u64::from(a.width) > u64::from(b.sig_bit_lo);
                if !ordered || overlap {
                    self.derr(
                        N,
                        format!("signal{i} segs {k}/{}: not sorted or overlapping", k + 1),
                    );
                }
            }
        }
        for i in 0..n_sig {
            let sg = SignalId::new(i);
            let st = &d.static_sens.starts;
            if self.sig_flags(sg) & DRV != 0 && st.get(i) != st.get(i + 1) {
                self.derr(N, format!("signal{i}: driver slot has static sensitivity"));
            }
        }
        if !disjoint(seg_ranges) {
            self.derr(N, "segs ranges of different signals overlap");
        }

        // ---- 単位 ----
        let mut mem_ranges = Vec::new();
        let mut tap_ranges = Vec::new();
        for (uid, u) in n.units.iter_enumerated() {
            let ui = uid.as_u32();
            if u.width == 0 {
                self.derr(N, format!("unit{ui}: zero width"));
            }
            match u.mode {
                ResMode::Strength => match u.strength_off {
                    None => self.derr(N, format!("unit{ui}: Strength without strength plane")),
                    Some(off) if !fits(off.0, u.width) => {
                        self.derr(R, format!("unit{ui}: strength plane outside the arena"))
                    }
                    _ => {}
                },
                ResMode::Res4 { s } => {
                    if u.strength_off.is_some() {
                        self.derr(N, format!("unit{ui}: Res4 with a strength plane"));
                    }
                    if !drive_strength_ok(DriveStrength::uniform(s)) {
                        self.derr(N, format!("unit{ui}: Res4 with strength {s:?}"));
                    }
                    match u.kind {
                        ResKind::Trireg { .. } => self.derr(
                            N,
                            format!("unit{ui}: trireg must be Strength (§4.7, plan v1.3)"),
                        ),
                        ResKind::Supply0 | ResKind::Supply1 => {
                            self.derr(N, format!("unit{ui}: supply net must be Strength (m-5)"))
                        }
                        ResKind::Tri0 | ResKind::Tri1 if s < Strength::Strong => self.derr(
                            N,
                            format!("unit{ui}: tri0/tri1 Res4 needs strength >= strong (§3.4)"),
                        ),
                        _ => {}
                    }
                    if u.delay.is_some_and(|d| !d.is_zero()) {
                        // plan v1.6 (マネージャ決定 2026-12-22)。
                        if matches!(u.kind, ResKind::Tri0 | ResKind::Tri1) {
                            self.derr(
                                N,
                                format!("unit{ui}: delayed tri0/tri1 must be Strength (plan v1.6)"),
                            );
                        }
                        let ms = n
                            .members
                            .get(u.members.start as usize..u.members.end as usize);
                        if ms.unwrap_or(&[]).iter().any(|m| {
                            d.signals
                                .get(m.sig)
                                .is_some_and(|s| s.store == StoreKind::Overridable)
                        }) {
                            self.derr(
                                N,
                                format!(
                                    "unit{ui}: delayed unit with an Overridable member must be \
                                     Strength (plan v1.6)"
                                ),
                            );
                        }
                    }
                    if u.comp.is_some() {
                        self.derr(
                            N,
                            format!("unit{ui}: unit in a switch network must be Strength"),
                        );
                    }
                }
            }
            if let ResKind::Trireg { charge } = u.kind {
                if !charge.is_charge() {
                    self.derr(N, format!("unit{ui}: trireg charge strength {charge:?}"));
                }
            } else if u.decay.is_some() {
                self.derr(N, format!("unit{ui}: decay on a non-trireg unit"));
            }
            if let Some(c) = u.comp
                && c.index() >= n.comps.len()
            {
                self.derr(R, format!("unit{ui}: comp out of range"));
            }
            // メンバ
            if !range_in(&u.members, n.members.len()) {
                self.derr(R, format!("unit{ui}: members out of range"));
            } else {
                mem_ranges.push(u.members.clone());
                let ms = &n.members[u.members.start as usize..u.members.end as usize];
                if ms.is_empty() {
                    self.derr(N, format!("unit{ui}: no members"));
                }
                for (k, m) in ms.iter().enumerate() {
                    let Some(s) = d.signals.get(m.sig) else {
                        self.derr(R, format!("unit{ui} member {k}: signal out of range"));
                        continue;
                    };
                    if !matches!(
                        s.kind,
                        SignalKind::Net | SignalKind::Hidden | SignalKind::Var
                    ) {
                        self.derr(N, format!("unit{ui} member {k}: {:?} signal", s.kind));
                    }
                    if !matches!(s.store, StoreKind::Unit | StoreKind::Overridable) {
                        self.derr(
                            N,
                            format!(
                                "unit{ui} member {k}: store {:?} (needs Unit/Overridable)",
                                s.store
                            ),
                        );
                    }
                    if !elem_ok(s, m.elem) {
                        self.derr(
                            N,
                            format!("unit{ui} member {k}: element {:?} does not match", m.elem),
                        );
                    }
                    let fits_sig = matches!(
                        s.ty,
                        VType::Int {
                            four_state: true,
                            ..
                        }
                    ) && int_width(s)
                        .is_some_and(|w| u64::from(m.bit_lo) + u64::from(u.width) <= u64::from(w));
                    if !fits_sig {
                        self.derr(
                            N,
                            format!(
                                "unit{ui} member {k}: bits [{}, +{}) outside signal{} ({})",
                                m.bit_lo,
                                u.width,
                                m.sig.as_u32(),
                                s.ty
                            ),
                        );
                    }
                    // メンバの全ビットが信号の範囲 (segs) で覆われる。
                    let covered: u64 = s
                        .net
                        .as_ref()
                        .map(|net| {
                            let hi = m.bit_lo.saturating_add(u.width);
                            overlapping_segs(n.segs_of(&net.segs), m.elem, m.bit_lo, hi)
                                .iter()
                                .filter(|g| {
                                    g.unit == uid
                                        && u64::from(g.sig_bit_lo)
                                            == u64::from(m.bit_lo) + u64::from(g.unit_bit_lo)
                                })
                                .map(|g| u64::from(g.width))
                                .sum()
                        })
                        .unwrap_or(0);
                    if covered != u64::from(u.width) {
                        self.derr(
                            N,
                            format!(
                                "unit{ui} member {k}: signal{} segs cover {covered} of {} bits",
                                m.sig.as_u32(),
                                u.width
                            ),
                        );
                    }
                }
            }
            // タップ
            if !range_in(&u.taps, n.taps.len()) {
                self.derr(R, format!("unit{ui}: taps out of range"));
            } else {
                tap_ranges.push(u.taps.clone());
                let ts = &n.taps[u.taps.start as usize..u.taps.end as usize];
                let key = |t: &UnitTap| (t.slot, t.slot_bit_lo, t.unit_bit_lo);
                if ts.windows(2).any(|w| key(&w[0]) >= key(&w[1])) {
                    self.derr(N, format!("unit{ui}: taps not sorted by (slot, bit)"));
                }
                for (k, t) in ts.iter().enumerate() {
                    let Some(sl) = n.slots.get(t.slot) else {
                        self.derr(R, format!("unit{ui} tap {k}: slot out of range"));
                        continue;
                    };
                    let sw = d.signals.get(sl.sig).and_then(int_width);
                    let end = |lo: u32| u64::from(lo) + u64::from(t.width);
                    if !sw.is_some_and(|w| end(t.slot_bit_lo) <= u64::from(w)) {
                        self.derr(N, format!("unit{ui} tap {k}: bits outside the slot"));
                    }
                    if t.width == 0 || end(t.unit_bit_lo) > u64::from(u.width) {
                        self.derr(N, format!("unit{ui} tap {k}: bits outside the unit"));
                    }
                    if let ResMode::Res4 { s } = u.mode
                        && (sl.format != SlotFormat::Value4
                            || sl.strength != DriveStrength::uniform(s))
                    {
                        self.derr(
                            N,
                            format!(
                                "unit{ui} tap {k}: slot{} is {:?} {:?}, but Res4 needs Value4 \
                                 ({s:?}, {s:?}) (§3.4)",
                                t.slot.as_u32(),
                                sl.format,
                                sl.strength
                            ),
                        );
                    }
                    // 対象のビット `sl.bit_lo + slot_bit_lo` が単位のビット `unit_bit_lo` のメンバ。
                    let bit = u64::from(sl.bit_lo) + u64::from(t.slot_bit_lo);
                    let hit = bit.checked_sub(u64::from(t.unit_bit_lo)).is_some_and(|lo| {
                        let key = (uid, sl.target, sl.elem, lo);
                        member_ix.binary_search(&key).is_ok()
                    });
                    if !hit {
                        self.derr(
                            N,
                            format!(
                                "unit{ui} tap {k}: slot{} target has no member at bit {bit}",
                                t.slot.as_u32()
                            ),
                        );
                    }
                }
            }
        }
        if !disjoint(mem_ranges) || !disjoint(tap_ranges) {
            self.derr(N, "member/tap ranges of different units overlap");
        }

        // ---- 駆動の位置のビット (特殊化の全インスタンスで同じ数) ----
        let dr = &n.drives;
        if (dr.starts.is_empty() && !dr.bit_lo.is_empty())
            || (!dr.starts.is_empty()
                && (dr.starts.len() != d.insts.len() + 1
                    || dr.starts[0] != 0
                    || dr.starts.last().copied() != Some(dr.bit_lo.len() as u32)
                    || dr.starts.windows(2).any(|w| w[0] > w[1])))
        {
            self.derr(N, "drives: malformed starts");
        }
        for k in 0..self.net_ix.spec_insts.len() {
            let v = &self.net_ix.spec_insts[k];
            let len = |i: &InstId| dr.of(*i).len();
            if let Some(i) = v.iter().find(|i| len(i) != len(&v[0])).copied() {
                self.derr(
                    N,
                    format!(
                        "drives: inst{} has another number of bit positions than the other \
                         instances of spec{k}",
                        i.as_u32()
                    ),
                );
            }
        }

        // ---- 枠 ----
        for (k, sl) in n.slots.iter_enumerated() {
            let ki = k.as_u32();
            let (Some(s), Some(t)) = (d.signals.get(sl.sig), d.signals.get(sl.target)) else {
                self.derr(R, format!("slot{ki}: signal out of range"));
                continue;
            };
            if s.kind != SignalKind::DriverSlot || s.store != StoreKind::DriverSlot(k) {
                self.derr(
                    N,
                    format!(
                        "slot{ki}: signal{} is {:?}/{:?} (needs DriverSlot/DriverSlot(slot{ki}))",
                        sl.sig.as_u32(),
                        s.kind,
                        s.store
                    ),
                );
            }
            if !matches!(
                t.kind,
                SignalKind::Net | SignalKind::Hidden | SignalKind::Var
            ) {
                self.derr(N, format!("slot{ki}: target is a {:?}", t.kind));
            }
            if !elem_ok(t, sl.elem) {
                self.derr(
                    N,
                    format!("slot{ki}: element {:?} does not match the target", sl.elem),
                );
            }
            let fits_target = match (s.ty, t.ty) {
                (
                    VType::Int {
                        width: w,
                        four_state: f,
                        ..
                    },
                    VType::Int {
                        width: tw,
                        four_state: tf,
                        ..
                    },
                ) => f == tf && u64::from(sl.bit_lo) + u64::from(w) <= u64::from(tw),
                _ => false,
            };
            if !fits_target {
                self.derr(
                    N,
                    format!(
                        "slot{ki}: {} at bit {} does not fit the target element {}",
                        s.ty, sl.bit_lo, t.ty
                    ),
                );
            }
            match (sl.format, sl.strength_off) {
                (SlotFormat::Value4, None) => {}
                (SlotFormat::Strength, Some(off)) => {
                    if !int_width(s).is_some_and(|w| fits(off.0, w)) {
                        self.derr(R, format!("slot{ki}: strength plane outside the arena"));
                    }
                }
                _ => self.derr(
                    N,
                    format!("slot{ki}: strength plane does not match the format"),
                ),
            }
            if !drive_strength_ok(sl.strength) {
                self.derr(
                    N,
                    format!("slot{ki}: {:?} is not a drive strength", sl.strength),
                );
            }
            let c = &self.net_ix.cover;
            if c.get(c.partition_point(|c| c.0 < ki))
                .is_none_or(|c| c.0 != ki)
            {
                self.derr(N, format!("slot{ki}: tapped by no unit"));
            }
            if sl.driver.is_some_and(|x| x.index() >= d.drivers.len()) {
                self.derr(R, format!("slot{ki}: driver out of range"));
            }
            if let Some(c) = sl.constant {
                if !d.consts.contains(c) {
                    self.derr(R, format!("slot{ki}: constant out of range"));
                } else if !d.consts.ty(c).same_shape(s.ty) {
                    self.derr(N, format!("slot{ki}: constant type differs from the slot"));
                }
            }
        }

        // ---- ゲート ----
        let mut pin_ranges = Vec::new();
        // (信号, 位置, ゲート) の組。範囲外の信号・ビットの端子は別の誤りにする。
        let mut sens: Vec<(SignalId, u64, GateId)> = Vec::new();
        let mut ssens: Vec<(SignalId, u64, GateId)> = Vec::new();
        for (gid, g) in n.gates.iter_enumerated() {
            let gi = gid.as_u32();
            if g.inst.index() >= d.insts.len() {
                self.derr(R, format!("gate{gi}: inst out of range"));
            }
            if !drive_strength_ok(g.strength) {
                self.derr(
                    N,
                    format!("gate{gi}: {:?} is not a drive strength", g.strength),
                );
            }
            if matches!(g.kind, GateKind::Mos { .. } | GateKind::Cmos { .. })
                && g.strength != DriveStrength::STRONG
            {
                self.derr(
                    N,
                    format!(
                        "gate{gi}: {} strength must be (strong0, strong1)",
                        g.kind.name()
                    ),
                );
            }
            if !range_in(&g.pins, n.gate_pins.len()) {
                self.derr(R, format!("gate{gi}: pins out of range"));
                continue;
            }
            pin_ranges.push(g.pins.clone());
            let pins = &n.gate_pins[g.pins.start as usize..g.pins.end as usize];
            let n_out = pins.iter().take_while(|p| p.out.is_some()).count();
            if pins[n_out..].iter().any(|p| p.out.is_some()) {
                self.derr(N, format!("gate{gi}: output pins must come first"));
            }
            let n_in = pins.len() - n_out;
            let ok = match g.kind {
                GateKind::Nary(_) => n_out == 1 && n_in >= 1,
                GateKind::Buf { .. } => n_out >= 1 && n_in == 1,
                GateKind::Bufif { .. } | GateKind::Mos { .. } => n_out == 1 && n_in == 2,
                GateKind::Cmos { .. } => n_out == 1 && n_in == 3,
            };
            if !ok {
                self.derr(
                    N,
                    format!(
                        "gate{gi}: {} with {n_out} output(s) and {n_in} input(s)",
                        g.kind.name()
                    ),
                );
            }
            let sidx = g.kind.strength_input().map(|x| x + n_out);
            for (k, p) in pins.iter().enumerate() {
                let Some(s) = d.signals.get(p.sig) else {
                    self.derr(R, format!("gate{gi} pin {k}: signal out of range"));
                    continue;
                };
                if !elem_ok(s, p.elem) || !int_width(s).is_some_and(|w| p.bit < w) {
                    self.derr(
                        N,
                        format!("gate{gi} pin {k}: element/bit outside the signal"),
                    );
                }
                if self.sig_flags(p.sig) & DRV != 0 {
                    self.derr(
                        N,
                        format!("gate{gi} pin {k}: connected to a driver slot signal"),
                    );
                }
                if p.reads_strength != (Some(k) == sidx) {
                    self.derr(
                        N,
                        format!("gate{gi} pin {k}: reads_strength only on the MOS/cmos data input"),
                    );
                }
                match p.out {
                    None => {
                        let e = (p.sig, sens_pos(p.elem, p.bit), gid);
                        sens.push(e);
                        if p.reads_strength {
                            ssens.push(e);
                        }
                    }
                    Some(GateOut::Direct) => {
                        if g.kind.ambiguous_output() {
                            self.derr(
                                N,
                                format!(
                                    "gate{gi} pin {k}: {} output must go to a Strength slot",
                                    g.kind.name()
                                ),
                            );
                        }
                        if self.bit_in_unit(p.sig, p.elem, p.bit) {
                            self.derr(
                                N,
                                format!("gate{gi} pin {k}: direct output to a unit-managed bit"),
                            );
                        } else if self.sig_flags(p.sig) & FORCED_VAR != 0 {
                            self.derr(
                                N,
                                format!(
                                    "gate{gi} pin {k}: direct output to a force/release target \
                                     variable (§5.1)"
                                ),
                            );
                        }
                        self.net_ix.writes.push(DriveWrite {
                            target: DriveTarget::Direct(p.sig, p.elem),
                            writer: Writer::Gate(gid, k as u32),
                            lo: p.bit,
                            hi: p.bit.saturating_add(1),
                        });
                    }
                    Some(GateOut::Slot(sk)) => {
                        let Some(sl) = n.slots.get(sk) else {
                            self.derr(R, format!("gate{gi} pin {k}: slot out of range"));
                            continue;
                        };
                        if sl.target != p.sig || sl.elem != p.elem {
                            self.derr(
                                N,
                                format!("gate{gi} pin {k}: slot{} drives another net", sk.as_u32()),
                            );
                        }
                        if sl.constant.is_some() {
                            self.derr(
                                N,
                                format!(
                                    "gate{gi} pin {k}: output to the constant slot{}",
                                    sk.as_u32()
                                ),
                            );
                        }
                        // 端子のビットは対象のビット (枠のビットではない)。
                        let at = p.bit.checked_sub(sl.bit_lo);
                        match at.filter(|&b| self.slot_covered(sk, b, b.saturating_add(1))) {
                            None => self.derr(
                                N,
                                format!(
                                    "gate{gi} pin {k}: bit {} is not a tapped bit of slot{}",
                                    p.bit,
                                    sk.as_u32()
                                ),
                            ),
                            Some(lo) => self.net_ix.writes.push(DriveWrite {
                                target: DriveTarget::Slot(sk),
                                writer: Writer::Gate(gid, k as u32),
                                lo,
                                hi: lo + 1,
                            }),
                        }
                        match sl.format {
                            SlotFormat::Strength if g.kind.ambiguous_output() => {}
                            SlotFormat::Strength => self.derr(
                                N,
                                format!(
                                    "gate{gi} pin {k}: {} output needs a Value4 slot",
                                    g.kind.name()
                                ),
                            ),
                            SlotFormat::Value4 if g.kind.ambiguous_output() => self.derr(
                                N,
                                format!(
                                    "gate{gi} pin {k}: {} output needs a Strength slot",
                                    g.kind.name()
                                ),
                            ),
                            SlotFormat::Value4 => {}
                        }
                        // `rail_ok` は枠の強度だけを見る。
                        if sl.strength != g.strength {
                            self.derr(
                                N,
                                format!(
                                    "gate{gi} pin {k}: {:?} slot strength differs from the gate",
                                    sl.format
                                ),
                            );
                        }
                    }
                }
            }
        }
        if !disjoint(pin_ranges) {
            self.derr(N, "pin ranges of different gates overlap");
        }
        self.check_bit_sens("gate_sens", &n.gate_sens, n.gates.len(), sens);
        self.check_bit_sens(
            "gate_strength_sens",
            &n.gate_strength_sens,
            n.gates.len(),
            ssens,
        );

        // ---- スイッチ網 ----
        let mut node_ranges = Vec::new();
        let mut sw_ranges = Vec::new();
        let mut csens: Vec<(SignalId, u64, CompId)> = Vec::new();
        let mut node_count: Vec<u64> = vec![0; n.units.len()];
        for (cid, c) in n.comps.iter_enumerated() {
            let ci = cid.as_u32();
            if !range_in(&c.nodes, n.comp_nodes.len()) || !range_in(&c.switches, n.switches.len()) {
                self.derr(R, format!("comp{ci}: nodes/switches out of range"));
                continue;
            }
            node_ranges.push(c.nodes.clone());
            sw_ranges.push(c.switches.clone());
            let nodes = &n.comp_nodes[c.nodes.start as usize..c.nodes.end as usize];
            if nodes.is_empty() {
                self.derr(N, format!("comp{ci}: no nodes"));
            }
            if nodes.windows(2).any(|w| w[0] >= w[1]) {
                self.derr(N, format!("comp{ci}: nodes not sorted or duplicated"));
            }
            for (k, x) in nodes.iter().enumerate() {
                let Some(u) = n.units.get(x.unit) else {
                    self.derr(R, format!("comp{ci} node {k}: unit out of range"));
                    continue;
                };
                if x.bit >= u.width || u.comp != Some(cid) {
                    self.derr(
                        N,
                        format!(
                            "comp{ci} node {k}: bit outside unit{} or unit not in this comp",
                            x.unit.as_u32()
                        ),
                    );
                } else {
                    node_count[x.unit.index()] += 1;
                }
            }
            let sws = &n.switches[c.switches.start as usize..c.switches.end as usize];
            for (k, w) in sws.iter().enumerate() {
                for t in [w.a, w.b] {
                    match t {
                        SwitchTerm::Node(i) if i as usize >= nodes.len() => self.derr(
                            R,
                            format!("comp{ci} switch {k}: terminal out of the comp's nodes"),
                        ),
                        SwitchTerm::Node(_) => {}
                        SwitchTerm::Rail { unit, bit } => {
                            if let Err((kind, why)) = self.rail_ok(unit, bit) {
                                self.derr(
                                    kind,
                                    format!(
                                        "comp{ci} switch {k}: rail unit{}: {why}",
                                        unit.as_u32()
                                    ),
                                );
                            }
                        }
                    }
                }
                if let (SwitchTerm::Rail { .. }, SwitchTerm::Rail { .. }) = (w.a, w.b) {
                    self.derr(N, format!("comp{ci} switch {k}: both terminals are rails"));
                }
                if w.inst.index() >= d.insts.len() {
                    self.derr(R, format!("comp{ci} switch {k}: inst out of range"));
                }
                match (w.kind, w.ctl) {
                    (SwitchKind::Tran { .. }, None) => {}
                    (SwitchKind::Tranif { .. }, Some(ctl)) => match d.signals.get(ctl.sig) {
                        None => self.derr(R, format!("comp{ci} switch {k}: control out of range")),
                        Some(s) => {
                            if !elem_ok(s, ctl.elem) || !int_width(s).is_some_and(|wd| ctl.bit < wd)
                            {
                                self.derr(
                                    N,
                                    format!("comp{ci} switch {k}: control bit outside the signal"),
                                );
                            }
                            if self.sig_flags(ctl.sig) & DRV != 0 {
                                self.derr(
                                    N,
                                    format!("comp{ci} switch {k}: control is a driver slot signal"),
                                );
                            }
                            csens.push((ctl.sig, sens_pos(ctl.elem, ctl.bit), cid));
                        }
                    },
                    _ => self.derr(
                        N,
                        format!("comp{ci} switch {k}: control only (and always) on tranif"),
                    ),
                }
            }
        }
        if !disjoint(node_ranges) || !disjoint(sw_ranges) {
            self.derr(N, "node/switch ranges of different comps overlap");
        }
        for (uid, u) in n.units.iter_enumerated() {
            if u.comp.is_some_and(|c| c.index() < n.comps.len())
                && node_count[uid.index()] != u64::from(u.width)
            {
                self.derr(
                    N,
                    format!(
                        "unit{}: {} of {} bits are nodes of its comp (all bits must be)",
                        uid.as_u32(),
                        node_count[uid.index()],
                        u.width
                    ),
                );
            }
        }
        self.check_bit_sens("comp_sens", &n.comp_sens, n.comps.len(), csens);
        self.check_plane_overlap();
    }

    /// 単位のビットをスイッチの電源の端子 ([`SwitchTerm::Rail`]) にできるか (plan §4.9.4)。
    fn rail_ok(&self, unit: UnitId, bit: u32) -> Result<(), (VerifyErrorKind, &'static str)> {
        let (d, n) = (self.d, &self.d.nets);
        let net = |why| Err((VerifyErrorKind::NetTable, why));
        let Some(u) = n.units.get(unit) else {
            return Err((VerifyErrorKind::OutOfRange, "unit out of range"));
        };
        let supply1 = match u.kind {
            ResKind::Supply0 => false,
            ResKind::Supply1 => true,
            _ => return net("not a supply net"),
        };
        if u.mode != ResMode::Strength {
            return net("not Strength");
        }
        if u.comp.is_some() {
            return net("the unit is in a switch network (use a node)");
        }
        if bit >= u.width {
            return net("bit outside the unit");
        }
        // (a) 反対の側を supply の強さで駆動しうる枠 (値が SuX になりうる)。
        let taps = n.taps.get(u.taps.start as usize..u.taps.end as usize);
        let opposed = |t: &UnitTap| {
            n.slots.get(t.slot).is_some_and(|s| {
                let opposite = if supply1 {
                    s.strength.s0
                } else {
                    s.strength.s1
                };
                opposite == Strength::Supply
            })
        };
        if taps.unwrap_or(&[]).iter().any(opposed) {
            return net("a driver of the opposite value has supply strength");
        }
        // (b) force の対象。
        let members = n
            .members
            .get(u.members.start as usize..u.members.end as usize);
        if members.unwrap_or(&[]).iter().any(|m| {
            d.signals
                .get(m.sig)
                .is_some_and(|s| s.store == StoreKind::Overridable)
        }) {
            return net("the net can be forced");
        }
        Ok(())
    }

    /// 強度の面どうし、強度の面と信号の格納が、アリーナで重ならないか (先頭の順に 1 回なめる)。
    fn check_plane_overlap(&mut self) {
        let d = self.d;
        // (先頭, 終わり, 面か, 種類と番号)
        let mut v: Vec<(u64, u64, bool, &str, u32)> = Vec::new();
        let plane = |off: u32, bits: u32| {
            let a = u64::from(off);
            (a, a + u64::from(bits.div_ceil(8)))
        };
        for (i, u) in d.nets.units.iter_enumerated() {
            if let Some(o) = u.strength_off {
                let (a, b) = plane(o.0, u.width);
                v.push((a, b, true, "unit", i.as_u32()));
            }
        }
        for (i, s) in d.nets.slots.iter_enumerated() {
            if let Some(o) = s.strength_off
                && let Some(w) = d.signals.get(s.sig).and_then(int_width)
            {
                let (a, b) = plane(o.0, w);
                v.push((a, b, true, "slot", i.as_u32()));
            }
        }
        if v.is_empty() {
            return;
        }
        for (i, s) in d.signals.iter_enumerated() {
            let words = match &s.storage.array {
                Some(a) => a.total_words().unwrap_or(0),
                None => s.ty.storage_words(),
            };
            let a = u64::from(s.storage.off.0);
            v.push((a, a + u64::from(words), false, "signal", i.as_u32()));
        }
        v.retain(|x| x.0 < x.1);
        v.sort_unstable();
        // これまでで終わりが最も後ろの面・信号の格納。
        let mut last: [Option<(u64, &str, u32)>; 2] = [None, None];
        for (a, b, is_plane, what, id) in v {
            for (k, l) in last.iter().enumerate() {
                // 信号どうしは調べない。
                if let Some((end, w2, id2)) = *l
                    && a < end
                    && (is_plane || k == 1)
                {
                    self.derr(
                        VerifyErrorKind::NetTable,
                        format!(
                            "strength plane overlap: {what}{id} at @{a} and {w2}{id2} (ends at @{end})"
                        ),
                    );
                }
            }
            let l = &mut last[usize::from(is_plane)];
            if l.is_none_or(|x| x.0 < b) {
                *l = Some((b, what, id));
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // 上書きの位置 (R-8)
    // -----------------------------------------------------------------------------------------

    pub(super) fn check_overrides(&mut self) {
        use VerifyErrorKind::{OutOfRange as R, Override as O};
        let d = self.d;
        for (spec, sp) in d.specs.iter_enumerated() {
            for (site, o) in sp.overrides.iter_enumerated() {
                let si = site.as_u32();
                let where_ = format!("spec{} override{si}", spec.as_u32());
                if o.targets.is_empty() {
                    self.derr(O, format!("{where_}: no targets"));
                }
                match (o.body, o.sens) {
                    (None, None) => {}
                    (Some(p), Some(sn)) => {
                        match d.procs.get(p) {
                            None => self.derr(R, format!("{where_}: body out of range")),
                            Some(pp)
                                if pp.spec != spec
                                    || pp.kind != (ProcKind::Override { site }) =>
                            {
                                self.derr(
                                    O,
                                    format!(
                                        "{where_}: body proc{} is not ProcKind::Override of this site",
                                        p.as_u32()
                                    ),
                                )
                            }
                            _ => {}
                        }
                        match d.sens.get(sn) {
                            None => self.derr(R, format!("{where_}: sens out of range")),
                            Some(list) => {
                                for it in &list.items {
                                    if it.slot.as_u32() >= sp.n_slots {
                                        self.derr(R, format!("{where_}: sens slot out of range"));
                                    } else if self.is_driver_slot(spec, it.slot) {
                                        self.derr(
                                            VerifyErrorKind::DriverPlace,
                                            format!(
                                                "{where_}: sensitivity to driver slot s{}",
                                                it.slot.as_u32()
                                            ),
                                        );
                                    }
                                }
                                // 本体が待つ感度は位置の感度と同じ (§5.1)。番号が違っても中身が同じならよい。
                                let mut waits = d
                                    .procs
                                    .get(p)
                                    .into_iter()
                                    .flat_map(|pp| pp.body.blocks.iter())
                                    .filter_map(|b| match b.term {
                                        Terminator::WaitEvent { sens, .. } => Some(sens),
                                        _ => None,
                                    })
                                    .peekable();
                                if d.procs.get(p).is_some()
                                    && (waits.peek().is_none()
                                        || waits.any(|x| d.sens.get(x) != Some(list)))
                                {
                                    self.derr(
                                        O,
                                        format!(
                                            "{where_}: body proc{} does not wait on sens{}",
                                            p.as_u32(),
                                            sn.as_u32()
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    _ => self.derr(
                        O,
                        format!("{where_}: body and sens must be both set or both unset"),
                    ),
                }
                // 対象の型 (幅の和)。
                let mut total: u64 = 0;
                let mut real = false;
                let mut ok_ty = true;
                for (k, t) in o.targets.iter().enumerate() {
                    if t.slot.as_u32() >= sp.n_slots {
                        self.derr(R, format!("{where_} target {k}: slot out of range"));
                        ok_ty = false;
                        continue;
                    }
                    if matches!(t.sel.bits, BitSel::Dyn { .. }) {
                        self.derr(O, format!("{where_} target {k}: dynamic bit select"));
                    }
                    if let Some(r) = t.sel.elem {
                        match r.get(&o.args) {
                            None => self
                                .derr(R, format!("{where_} target {k}: index range out of args")),
                            Some(idx) => {
                                let all_const = idx.iter().all(|x| {
                                    matches!(x, Operand::Const(c) if d.consts.contains(*c) && d.consts.ty(*c).is_int())
                                });
                                if !all_const {
                                    self.derr(
                                        O,
                                        format!("{where_} target {k}: non-constant index"),
                                    );
                                }
                            }
                        }
                    }
                    let Some(v) = self.view(spec, t.slot).cloned() else {
                        ok_ty = false;
                        continue;
                    };
                    let shape_ok = match (t.sel.elem, &v.array) {
                        (None, None) => true,
                        (Some(r), Some(a)) => r.len as usize == a.dims.len(),
                        _ => false,
                    };
                    if !shape_ok {
                        self.derr(
                            O,
                            format!("{where_} target {k}: element select does not match (only net arrays)"),
                        );
                    }
                    match (v.ty, t.sel.bits) {
                        (VType::Real, BitSel::All) => real = true,
                        (VType::Int { width, .. }, BitSel::All) => total += u64::from(width),
                        (VType::Int { .. }, BitSel::Const { width, .. }) => {
                            total += u64::from(width)
                        }
                        _ => {
                            self.derr(O, format!("{where_} target {k}: type {}", v.ty));
                            ok_ty = false;
                        }
                    }
                }
                if real && o.targets.len() != 1 {
                    self.derr(O, format!("{where_}: real target in a concatenation"));
                    ok_ty = false;
                }
                if ok_ty && !o.targets.is_empty() {
                    let ty = if real {
                        VType::Real
                    } else {
                        match u32::try_from(total) {
                            Ok(w) => VType::int(w, false, true),
                            Err(_) => {
                                self.derr(O, format!("{where_}: targets too wide"));
                                continue;
                            }
                        }
                    };
                    self.override_widths.insert((spec, site), ty);
                }
                // 全インスタンスで、対象の種類が正しく、Overridable で、ネットなら単位が管理する。
                for (k, t) in o.targets.iter().enumerate() {
                    for i in 0..self.net_ix.spec_insts[spec.index()].len() {
                        let iid = self.net_ix.spec_insts[spec.index()][i];
                        if let Err(m) = self.override_target_ok(spec, iid, o, t) {
                            self.derr(
                                O,
                                format!("{where_} target {k} in inst{}: {m}", iid.as_u32()),
                            );
                            break;
                        }
                    }
                }
            }
        }
        // `ProcKind::Override` の本体は位置から指される。
        for (p, pp) in d.procs.iter_enumerated() {
            if let ProcKind::Override { site } = pp.kind {
                let ok = d
                    .specs
                    .get(pp.spec)
                    .and_then(|sp| sp.overrides.get(site))
                    .is_some_and(|o| o.body == Some(p));
                if !ok {
                    self.derr(
                        O,
                        format!(
                            "proc{}: Override site{} is not a site of its spec pointing back to it",
                            p.as_u32(),
                            site.as_u32()
                        ),
                    );
                }
            }
        }
    }

    /// インスタンス `inst` での上書きの対象の検査 (§10.6、plan M2 §5.1)。
    fn override_target_ok(
        &self,
        spec: MirSpecId,
        inst: InstId,
        o: &OverrideSite,
        t: &SigPlace,
    ) -> Result<(), String> {
        let d = self.d;
        let Some(e) = self.entry(inst, t.slot) else {
            return Ok(());
        };
        let Some(s) = d.signals.get(e.sig) else {
            return Ok(());
        };
        let sn = e.sig.as_u32();
        let netlike = is_netlike(s.kind);
        let whole_var = s.kind == SignalKind::Var && t.sel == crate::ir::Sel::WHOLE;
        let kind_ok = whole_var || (netlike && o.kind == OverrideKind::Force);
        if !kind_ok {
            return Err(format!(
                "{:?} of signal{sn} ({:?}) is not a valid {:?} target (§10.6)",
                t.sel, s.kind, o.kind
            ));
        }
        if s.store != StoreKind::Overridable {
            return Err(format!("signal{sn} is not Overridable"));
        }
        // §4.2 の 6: 解放したときに戻す値を枠に残すため、対象のネットのビットは単位で管理する。
        // 変数の連続のドライバは `write_ok` とゲートの検査が確かめる。
        if (netlike || o.kind == OverrideKind::Force)
            && let Some((ElemSel::One(elem), lo, hi)) = self.touched(spec, e, t, &o.args)
        {
            let segs = s.net.as_ref().map_or(&[][..], |x| d.nets.segs_of(&x.segs));
            if netlike && !segs_cover(segs, elem, lo, hi) {
                return Err(format!(
                    "bits [{lo}, {hi}) of net signal{sn} are not all unit-managed (§4.2)"
                ));
            }
            // runtime は `force` を単位の全メンバに広げる (V-90)。
            for g in overlapping_segs(segs, elem, lo, hi) {
                let members = d.nets.units.get(g.unit).and_then(|u| {
                    let r = u.members.start as usize..u.members.end as usize;
                    d.nets.members.get(r)
                });
                for m in members.unwrap_or(&[]) {
                    let plain = d
                        .signals
                        .get(m.sig)
                        .is_some_and(|s| s.store != StoreKind::Overridable);
                    if plain {
                        return Err(format!(
                            "signal{} shares unit{} with signal{sn} and is not Overridable",
                            m.sig.as_u32(),
                            g.unit.as_u32()
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // 本体の命令
    // -----------------------------------------------------------------------------------------

    /// `%v` の引数の場所 (R-3): 局所番号が範囲の中、要素の添字は定数、ビットは静的、整数の値。
    pub(super) fn strength_place_ok(
        &self,
        spec: MirSpecId,
        body: &Body,
        place: &SigPlace,
    ) -> Result<(), (VerifyErrorKind, String)> {
        use VerifyErrorKind::{OutOfRange as R, SysArgKind as A};
        let d = self.d;
        if place.slot.as_u32() >= d.specs[spec].n_slots {
            return Err((
                R,
                format!("StrengthOf slot s{} out of range", place.slot.as_u32()),
            ));
        }
        if self.is_driver_slot(spec, place.slot) {
            return Err((
                VerifyErrorKind::DriverPlace,
                format!("StrengthOf driver slot s{}", place.slot.as_u32()),
            ));
        }
        if matches!(place.sel.bits, BitSel::Dyn { .. }) {
            return Err((A, "StrengthOf with a dynamic bit select".into()));
        }
        if let Some(r) = place.sel.elem {
            let Some(idx) = r.get(&body.args) else {
                return Err((R, "StrengthOf index range out of Body::args".into()));
            };
            if !idx.iter().all(|x| matches!(x, Operand::Const(c) if d.consts.contains(*c) && d.consts.ty(*c).is_int())) {
                return Err((A, "StrengthOf with a non-constant index".into()));
            }
        }
        if let Some(v) = self.view(spec, place.slot) {
            if !v.ty.is_int() || v.kind == SignalKind::Event {
                return Err((A, format!("StrengthOf of a {:?} {}", v.kind, v.ty)));
            }
            let shape_ok = match (place.sel.elem, &v.array) {
                (None, None) => true,
                (Some(r), Some(a)) => r.len as usize == a.dims.len(),
                _ => false,
            };
            if !shape_ok {
                return Err((
                    A,
                    "StrengthOf element select does not match the array".into(),
                ));
            }
        }
        Ok(())
    }

    /// 本体の `Store` の規則 (§4.3)。連続代入・ポート接続の書き込み先は規則 (5) の駆動の位置で、配列の要素の選択を
    /// 付けない (要素は `SlotEntry.off` が指す。TC8 の 6)。書き込み先そのものの検査は [`Self::check_sig_write`]。
    pub(super) fn check_drive_store(&mut self, cx: &BodyCx<'_>, dst: &SigPlace) {
        let cont = is_cont(cx);
        if cont && dst.sel.elem.is_some() {
            self.err_at(
                Some(cx),
                VerifyErrorKind::DriverPlace,
                format!(
                    "driver position s{} has an element select (rule (5) points at the element)",
                    dst.slot.as_u32()
                ),
            );
        }
        self.check_not_part(cx, dst.slot);
        self.check_sig_write(cx, dst, cont);
    }

    /// `DrivePart` の書き込み先を `Store`/`DriveDelayed` に使っていないか。
    fn check_not_part(&mut self, cx: &BodyCx<'_>, s: LocalSigId) {
        if self.part_slots.contains(&(cx.spec, s.as_u32())) {
            self.err_at(
                Some(cx),
                VerifyErrorKind::DriverPlace,
                format!("s{} is also the destination of a DrivePart", s.as_u32()),
            );
        }
    }

    /// `DrivePart` (モジュールの doc の「部分選択の駆動の位置」)。誤りは最初の 1 インスタンスだけ報告する。
    pub(super) fn check_drive_part(
        &mut self,
        cx: &BodyCx<'_>,
        slot: LocalSigId,
        pos: DrivePosId,
        width: u32,
        src: &Operand,
        delay: Option<&[Option<Operand>; 3]>,
    ) {
        use VerifyErrorKind as K;
        let ls = slot.as_u32();
        if !is_cont(cx) {
            self.err_at(
                Some(cx),
                K::DriverPlace,
                "DrivePart outside a continuous assignment/port connection body",
            );
        }
        if width == 0 {
            self.err_at(Some(cx), K::DriverPlace, "zero-width DrivePart");
        }
        // 範囲外の局所番号はここで報告する。
        let four = match self.slot_ty(cx, slot) {
            Some(VType::Int { four_state, .. }) => Some(four_state),
            Some(t) => {
                self.err_at(Some(cx), K::TypeMismatch, format!("DrivePart of {t}"));
                None
            }
            None => None,
        };
        let st = self.operand_ty(cx, src, false);
        let dt = four.map(|f| VType::int(width, false, f));
        self.expect_shape(cx, "DrivePart", st, dt);
        if let Some(d) = delay {
            self.check_delay_ops(cx, "DrivePart", d);
        }
        if !self.net_ix.part_pos.insert((cx.spec, pos)) {
            let m = format!("bit position p{} is used twice", pos.as_u32());
            self.err_at(Some(cx), K::DriverPlace, m);
        }
        for i in 0..self.net_ix.spec_insts[cx.spec.index()].len() {
            let iid = self.net_ix.spec_insts[cx.spec.index()][i];
            if let Err((k, m)) = self.part_ok(cx, iid, slot, pos, width) {
                self.err_at(Some(cx), k, format!("s{ls} in inst{}: {m}", iid.as_u32()));
                return;
            }
        }
        self.record_writers(cx, &SigPlace::whole(slot), |v, inst| {
            let lo = *v.d.nets.drives.of(inst).get(pos.index())?;
            Some((lo, lo.checked_add(width)?))
        });
    }

    /// インスタンス `inst` での `DrivePart` の書き込み先の検査。
    fn part_ok(
        &self,
        cx: &BodyCx<'_>,
        inst: InstId,
        slot: LocalSigId,
        pos: DrivePosId,
        width: u32,
    ) -> Result<(), (VerifyErrorKind, String)> {
        use VerifyErrorKind as K;
        let d = self.d;
        let Some(&lo) = d.nets.drives.of(inst).get(pos.index()) else {
            let m = format!("no bit position p{}", pos.as_u32());
            return Err((K::OutOfRange, m));
        };
        // 局所番号・実体・型の誤りは別の検査が報告する。
        let Some(e) = self.entry(inst, slot) else {
            return Ok(());
        };
        let Some(sw) = d.signals.get(e.sig).and_then(int_width) else {
            return Ok(());
        };
        let bad = |m| Err((K::DriverPlace, m));
        let hi = match lo.checked_add(width) {
            Some(hi) if hi <= sw => hi,
            _ => {
                return bad(format!(
                    "bits [{lo}, +{width}) outside signal{} ({sw} bits)",
                    e.sig.as_u32()
                ));
            }
        };
        if matches!(d.signals[e.sig].store, StoreKind::DriverSlot(_)) && (lo, hi) != (0, sw) {
            return bad(format!(
                "bits [{lo}, {hi}) are not the whole driver slot ({sw} bits)"
            ));
        }
        let Some((elem, ..)) = self.touched(cx.spec, e, &SigPlace::whole(slot), &[]) else {
            return Ok(());
        };
        self.bits_ok(cx, e, elem, lo, hi)
            .map_err(|m| (K::DriverPlace, m))
    }

    /// 遅延のオペランドの形と型 (§10.3.3)。
    fn check_delay_ops(&mut self, cx: &BodyCx<'_>, what: &str, delay: &[Option<Operand>; 3]) {
        use VerifyErrorKind as K;
        if delay[0].is_none() || (delay[1].is_none() && delay[2].is_some()) {
            self.err_at(
                Some(cx),
                K::DriverPlace,
                format!("{what} delay must be [d], [r, f] or [r, f, t]"),
            );
        }
        for dl in delay.iter().flatten() {
            if let Some(t) = self.operand_ty(cx, dl, false)
                && !matches!(t, VType::Int { .. } | VType::Real)
            {
                self.err_at(Some(cx), K::TypeMismatch, format!("delay type {t}"));
            }
        }
    }

    /// `DriveDelayed` (§4.11、§5.4)。
    pub(super) fn check_drive_delayed(
        &mut self,
        cx: &BodyCx<'_>,
        dst: &SigPlace,
        src: &Operand,
        delay: &[Option<Operand>; 3],
    ) {
        use VerifyErrorKind as K;
        if !is_cont(cx) {
            self.err_at(
                Some(cx),
                K::DriverPlace,
                "DriveDelayed outside a continuous assignment/port connection body",
            );
        }
        if dst.sel.elem.is_some() {
            self.err_at(
                Some(cx),
                K::DriverPlace,
                format!("DriveDelayed s{} has an element select", dst.slot.as_u32()),
            );
        }
        self.check_not_part(cx, dst.slot);
        self.check_sig_write(cx, dst, is_cont(cx));
        let dt = self.sig_ty(cx, dst, false);
        let st = self.operand_ty(cx, src, false);
        self.expect_shape(cx, "DriveDelayed", st, dt);
        self.check_delay_ops(cx, "DriveDelayed", delay);
    }

    /// `Force`/`Release`/`ProcAssign`/`Deassign`/`OverrideWrite` の位置と値。`want` が `None` なら種類を問わない。
    pub(super) fn check_override_inst(
        &mut self,
        cx: &BodyCx<'_>,
        site: OverrideSiteId,
        want: Option<OverrideKind>,
        src: Option<&Operand>,
    ) {
        use VerifyErrorKind as K;
        if cx.is_sysargs() {
            self.err_at(
                Some(cx),
                K::SysArgsSideEffect,
                "force/assign in SysArgs body",
            );
        }
        let Some(o) = self.d.specs[cx.spec].overrides.get(site) else {
            self.err_at(
                Some(cx),
                K::OutOfRange,
                format!("override site{} out of range of the spec", site.as_u32()),
            );
            if let Some(s) = src {
                self.operand_ty(cx, s, false);
            }
            return;
        };
        if let Some(w) = want
            && o.kind != w
        {
            self.err_at(
                Some(cx),
                K::Override,
                format!(
                    "site{} is {:?}, instruction needs {w:?}",
                    site.as_u32(),
                    o.kind
                ),
            );
        }
        if let Some(s) = src {
            let st = self.operand_ty(cx, s, false);
            let want_ty = self.override_widths.get(&(cx.spec, site)).copied();
            if let (Some(a), Some(b)) = (st, want_ty)
                && !a.same_shape(b)
                && !(a.is_int() && b.is_int() && a.width() == b.width())
            {
                self.err_at(
                    Some(cx),
                    K::Override,
                    format!(
                        "value {a} does not match the targets of site{} ({b})",
                        site.as_u32()
                    ),
                );
            }
        }
    }
}
