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
//!   `segs` で覆われる。タップ `(slot, slot_bit_lo)` は昇順で、枠の幅に収まり、`(target, elem, slot_bit_lo)`
//!   のメンバがある。`Strength` ⇔ `strength_off: Some` (アリーナに収まる)、`supply*` は `Strength`
//!   (m-5、TC8 の 14)、網に入った単位は `Strength` (TC8 の 13)、`Res4 { s }` は `s != highz`、
//!   `tri0`/`tri1` の `Res4` は `s >= strong` (§3.4)、`trireg` の電荷強度は電荷強度、`decay` は `trireg` だけ。
//! - 枠: 信号の種類が `DriverSlot` (TC8 の 5)・配列でない・対象の要素と同じ形。`Strength` の形 ⇔
//!   `strength_off: Some`。駆動強度が `(highz0, highz1)` でない。定数は枠と同じ形。
//! - ゲート: 出力が先頭に並び (TC8 の 9: 出力の端子の `out` が `None` は誤り)、種類ごとの端子の数、
//!   `reads_strength` は MOS/cmos のデータ入力だけ。曖昧な出力のゲートは `Strength` の枠に書き、`Direct` は
//!   n 入力ゲートと buf/not だけで、そのビットは単位で管理しない。`Value4` の枠の強度はゲートの強度。
//!   `gate_sens`・`gate_strength_sens` は端子から作った表と同じ。
//! - 網: 節点は `(unit, bit)` の昇順で重複なし、単位の `comp` がその網で、網に入った単位の全ビットが節点。
//!   スイッチの端子が網の節点の範囲、制御は `tranif` だけ。`comp_sens` は制御から作った表と同じ。
//!
//! # 上書きの位置 (`SpecInfo.overrides`、R-8)
//! 対象は局所番号 + 定数の選択 (`Sel.elem` は `OverrideSite.args` の定数、ビットは静的)。`force` の対象は
//! 変数全体・ネット・ネットの定数の選択 (配列のネットの要素を含む)、`assign` は変数全体だけ。全インスタンスで
//! 対象の信号が `StoreKind::Overridable`。`body` と `sens` は両方あるか両方無いかで、`body` は同じ位置の
//! `ProcKind::Override`。`ProcKind::Override` の本体は位置から指され、時刻 0 に起動しない。

use std::ops::Range;

use svsim_common::Idx;
use svsim_logic::strength::Strength;

use super::{BodyCx, BodyRole, Verifier, VerifyErrorKind};
use crate::ids::{CompId, GateId, MirSpecId, OverrideSiteId, SignalId};
use crate::ir::{BitSel, Body, Operand, OverrideKind, ProcKind, SigPlace, SignalInfo, SignalKind};
use crate::net::{
    CsrTable, GateKind, GateOut, ResKind, ResMode, SlotFormat, StoreKind, SwitchKind,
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

impl Verifier<'_> {
    // -----------------------------------------------------------------------------------------
    // ネットの表
    // -----------------------------------------------------------------------------------------

    /// CSR の表の形 (`starts` が空か長さ = 信号の数 + 1、単調、最後 = `items` の長さ、各列が昇順) と、
    /// 作り直した表との一致を確かめる。
    fn check_csr<V: Copy + Ord + Idx>(
        &mut self,
        name: &str,
        t: &CsrTable<SignalId, V>,
        n_vals: usize,
        lists: &[Vec<V>],
    ) {
        use VerifyErrorKind::{NetTable as N, OutOfRange as R};
        let n_sig = self.d.signals.len();
        if t.starts.is_empty() {
            if !t.items.is_empty() {
                self.derr(N, format!("{name}: items without starts"));
            }
        } else if t.starts.len() != n_sig + 1
            || t.starts.last().copied() != Some(t.items.len() as u32)
            || t.starts.windows(2).any(|w| w[0] > w[1])
        {
            self.derr(N, format!("{name}: malformed starts"));
            return;
        }
        if t.items.iter().any(|v| v.index() >= n_vals) {
            self.derr(R, format!("{name}: item out of range"));
        }
        for (i, want) in lists.iter().enumerate() {
            let got = t.get(SignalId::new(i));
            if got.windows(2).any(|w| w[0] >= w[1]) {
                self.derr(N, format!("{name}: list of signal{i} not sorted"));
            }
            if got != want.as_slice() {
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
        d.nets
            .segs_of(&net.segs)
            .iter()
            .any(|g| g.elem == elem && g.sig_bit_lo <= bit && bit - g.sig_bit_lo < g.width)
    }

    pub(super) fn check_nets(&mut self) {
        use VerifyErrorKind::{NetTable as N, OutOfRange as R};
        let d = self.d;
        let n = &d.nets;
        let n_sig = d.signals.len();
        let arena = u64::from(d.layout.len_words());
        let fits = |off: u32, bits: u32| u64::from(off) + u64::from(bits.div_ceil(8)) <= arena;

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
                let has_member = n
                    .members
                    .get(u.members.start as usize..u.members.end as usize)
                    .is_some_and(|ms| {
                        ms.iter().any(|m| {
                            m.sig == sid
                                && m.elem == g.elem
                                && u64::from(m.bit_lo) + u64::from(g.unit_bit_lo)
                                    == u64::from(g.sig_bit_lo)
                        })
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
                    if s == Strength::HighZ {
                        self.derr(N, format!("unit{ui}: Res4 with highz strength"));
                    }
                    match u.kind {
                        ResKind::Supply0 | ResKind::Supply1 => {
                            self.derr(N, format!("unit{ui}: supply net must be Strength (m-5)"))
                        }
                        ResKind::Tri0 | ResKind::Tri1 if s < Strength::Strong => self.derr(
                            N,
                            format!("unit{ui}: tri0/tri1 Res4 needs strength >= strong (§3.4)"),
                        ),
                        _ => {}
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
                    if ms[..k]
                        .iter()
                        .any(|x| x.sig == m.sig && x.elem == m.elem && x.bit_lo == m.bit_lo)
                    {
                        self.derr(N, format!("unit{ui} member {k}: duplicate"));
                    }
                    // メンバの全ビットが信号の範囲 (segs) で覆われる。
                    let covered: u64 = s
                        .net
                        .as_ref()
                        .map(|net| {
                            n.segs_of(&net.segs)
                                .iter()
                                .filter(|g| {
                                    g.unit == uid
                                        && g.elem == m.elem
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
                if ts
                    .windows(2)
                    .any(|w| (w[0].slot, w[0].slot_bit_lo) >= (w[1].slot, w[1].slot_bit_lo))
                {
                    self.derr(N, format!("unit{ui}: taps not sorted by (slot, bit)"));
                }
                let ms = n
                    .members
                    .get(u.members.start as usize..u.members.end as usize)
                    .unwrap_or(&[]);
                for (k, t) in ts.iter().enumerate() {
                    let Some(sl) = n.slots.get(t.slot) else {
                        self.derr(R, format!("unit{ui} tap {k}: slot out of range"));
                        continue;
                    };
                    let sw = d.signals.get(sl.sig).and_then(int_width);
                    if !sw.is_some_and(|w| {
                        u64::from(t.slot_bit_lo) + u64::from(u.width) <= u64::from(w)
                    }) {
                        self.derr(N, format!("unit{ui} tap {k}: bits outside the slot"));
                    }
                    if !ms.iter().any(|m| {
                        m.sig == sl.target && m.elem == sl.elem && m.bit_lo == t.slot_bit_lo
                    }) {
                        self.derr(
                            N,
                            format!(
                                "unit{ui} tap {k}: slot{} target has no member at bit {}",
                                t.slot.as_u32(),
                                t.slot_bit_lo
                            ),
                        );
                    }
                }
            }
        }
        if !disjoint(mem_ranges) || !disjoint(tap_ranges) {
            self.derr(N, "member/tap ranges of different units overlap");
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
            if !s.ty.is_int() || !s.ty.same_shape(t.ty) {
                self.derr(
                    N,
                    format!(
                        "slot{ki}: type {} differs from the target element {}",
                        s.ty, t.ty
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
            if sl.strength.s0 == Strength::HighZ && sl.strength.s1 == Strength::HighZ {
                self.derr(N, format!("slot{ki}: (highz0, highz1) drive strength"));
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
        let mut sens: Vec<Vec<GateId>> = vec![Vec::new(); n_sig];
        let mut ssens: Vec<Vec<GateId>> = vec![Vec::new(); n_sig];
        for (gid, g) in n.gates.iter_enumerated() {
            let gi = gid.as_u32();
            if g.inst.index() >= d.insts.len() {
                self.derr(R, format!("gate{gi}: inst out of range"));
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
                if p.reads_strength != (Some(k) == sidx) {
                    self.derr(
                        N,
                        format!("gate{gi} pin {k}: reads_strength only on the MOS/cmos data input"),
                    );
                }
                match p.out {
                    None => {
                        if let Some(l) = sens.get_mut(p.sig.index()) {
                            l.push(gid);
                        }
                        if p.reads_strength
                            && let Some(l) = ssens.get_mut(p.sig.index())
                        {
                            l.push(gid);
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
                        }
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
                        match sl.format {
                            SlotFormat::Strength => {}
                            SlotFormat::Value4 if g.kind.ambiguous_output() => self.derr(
                                N,
                                format!(
                                    "gate{gi} pin {k}: {} output needs a Strength slot",
                                    g.kind.name()
                                ),
                            ),
                            SlotFormat::Value4 if sl.strength != g.strength => self.derr(
                                N,
                                format!(
                                    "gate{gi} pin {k}: Value4 slot strength differs from the gate"
                                ),
                            ),
                            SlotFormat::Value4 => {}
                        }
                    }
                }
            }
        }
        if !disjoint(pin_ranges) {
            self.derr(N, "pin ranges of different gates overlap");
        }
        for l in sens.iter_mut().chain(ssens.iter_mut()) {
            l.sort_unstable();
            l.dedup();
        }
        self.check_csr("gate_sens", &n.gate_sens, n.gates.len(), &sens);
        self.check_csr(
            "gate_strength_sens",
            &n.gate_strength_sens,
            n.gates.len(),
            &ssens,
        );

        // ---- スイッチ網 ----
        let mut node_ranges = Vec::new();
        let mut sw_ranges = Vec::new();
        let mut csens: Vec<Vec<CompId>> = vec![Vec::new(); n_sig];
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
                if w.a as usize >= nodes.len() || w.b as usize >= nodes.len() {
                    self.derr(
                        R,
                        format!("comp{ci} switch {k}: terminal out of the comp's nodes"),
                    );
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
                            csens[ctl.sig.index()].push(cid);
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
        for l in csens.iter_mut() {
            l.sort_unstable();
            l.dedup();
        }
        self.check_csr("comp_sens", &n.comp_sens, n.comps.len(), &csens);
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
                        if sn.index() >= d.sens.len() {
                            self.derr(R, format!("{where_}: sens out of range"));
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
                    let netlike = is_netlike(v.kind);
                    let shape_ok = match (t.sel.elem, &v.array) {
                        (None, None) => true,
                        (Some(r), Some(a)) => r.len as usize == a.dims.len() && netlike,
                        _ => false,
                    };
                    if !shape_ok {
                        self.derr(
                            O,
                            format!("{where_} target {k}: element select does not match (only net arrays)"),
                        );
                    }
                    let kind_ok = match o.kind {
                        OverrideKind::Assign => {
                            v.kind == SignalKind::Var && t.sel.bits == BitSel::All
                        }
                        OverrideKind::Force => {
                            netlike
                                || (v.kind == SignalKind::Var
                                    && t.sel.bits == BitSel::All
                                    && t.sel.elem.is_none())
                        }
                    };
                    if !kind_ok {
                        self.derr(
                            O,
                            format!(
                                "{where_} target {k}: {:?} of a {:?} is not a valid {:?} target (§10.6)",
                                t.sel, v.kind, o.kind
                            ),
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
                // 全インスタンスで対象の信号が Overridable。
                for (iid, inst) in d.insts.iter_enumerated() {
                    if inst.spec != spec {
                        continue;
                    }
                    for (k, t) in o.targets.iter().enumerate() {
                        let Some(e) = d
                            .inst_slots
                            .get((inst.slots.start + t.slot.as_u32()) as usize)
                        else {
                            continue;
                        };
                        if d.signals
                            .get(e.sig)
                            .is_some_and(|s| s.store != StoreKind::Overridable)
                        {
                            self.derr(
                                O,
                                format!(
                                    "{where_} target {k}: signal{} of inst{} is not Overridable",
                                    e.sig.as_u32(),
                                    iid.as_u32()
                                ),
                            );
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

    /// `Store` の駆動の位置の規則 (§4.3): 規則 (5) の局所番号 (要素を指す駆動の位置) に配列の要素の選択を
    /// 付けない (TC8 の 6)。ドライバの枠の信号を書くのは連続代入・ポート接続の本体だけ。
    ///
    /// M1 の MIR は連続代入で配列のネットの要素を `Store s[c]` (規則 (1) の局所番号 + 要素の選択) で書くので、
    /// 要素の選択そのものはまだ禁止しない。禁止するのは、同じ局所番号を要素の選択なしの駆動の位置
    /// (= 規則 (5) の要素の位置) にも使っている場合だけ。M2-T14a が連続代入を規則 (5) に移したら、
    /// `ContAssign`/`PortConn` の本体の `Store` の要素の選択を無条件に誤りにする (この関数の条件を外す)。
    pub(super) fn check_drive_store(&mut self, cx: &BodyCx<'_>, dst: &SigPlace) {
        let cont = matches!(
            cx.role,
            BodyRole::Proc(ProcKind::ContAssign { .. } | ProcKind::PortConn { .. })
        );
        if cont
            && dst.sel.elem.is_some()
            && self.drive_slots.contains(&(cx.spec, dst.slot.as_u32()))
        {
            self.err_at(
                Some(cx),
                VerifyErrorKind::DriverPlace,
                format!(
                    "driver position s{} has an element select (rule (5) points at the element)",
                    dst.slot.as_u32()
                ),
            );
        }
        if !cont
            && self
                .view(cx.spec, dst.slot)
                .is_some_and(|v| v.kind == SignalKind::DriverSlot)
        {
            self.err_at(
                Some(cx),
                VerifyErrorKind::DriverPlace,
                format!(
                    "driver slot s{} written outside a continuous assignment/port connection",
                    dst.slot.as_u32()
                ),
            );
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
        if !matches!(
            cx.role,
            BodyRole::Proc(ProcKind::ContAssign { .. } | ProcKind::PortConn { .. })
        ) {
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
        let dt = self.sig_ty(cx, dst, false);
        let st = self.operand_ty(cx, src, false);
        self.expect_shape(cx, "DriveDelayed", st, dt);
        let shape_ok = delay[0].is_some() && (delay[1].is_some() || delay[2].is_none());
        if !shape_ok {
            self.err_at(
                Some(cx),
                K::DriverPlace,
                "DriveDelayed delay must be [d], [r, f] or [r, f, t]",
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
