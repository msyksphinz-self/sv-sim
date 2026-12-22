//! ゲートの評価 (IEEE 1800-2023 §28.3〜§28.7、§28.9 (記憶)、`docs/milestones/M2/plan.md` §4.10。M2-T11)。
//!
//! 入力が変わったゲートは `ActiveItem::Gate` として Active に入り、`eval` が全部の入力を読み直して出力を
//! 求める。遅延が無ければその場で `commit`、あれば慣性遅延で予約する (§28.16、plan §4.11)。
//! 起動・二重に入れない旗・再実行の上限 (0 遅延の発振) は `sched.rs`/`sim.rs` が持つ。
//!
//! - 入力は 4 値で読む。MOS/cmos のデータだけは強度付き (`RtCtx::strength_of`): 強度の単位は強度の面、`Res4`
//!   は「4 値 + s」、単位でない信号は「4 値 + strong」。
//! - 真理値は [`svsim_logic::strength`] の層 1 の関数 (plan §3.6)。n 入力ゲートと buf/not の出力は、4 値に
//!   ゲートの駆動強度を付けたもの (§28.3.2 推定)。

use svsim_logic::strength::{SVal, gate_buf, gate_bufif, gate_cmos, gate_mos, gate_nary};
use svsim_logic::{L64, Logic};
use svsim_mir::{GateId, GateInfo, GateKind, GateOut, GatePin, VType};

use super::delay::PendingKey;
use super::{bit_place, delay, drive_slot_strength, read_logic};
use crate::ctx::{RtCtx, RuntimeError, ValueRef};

/// ヒープを使わずに読む入力の数の上限 (n 入力ゲート)。
const INLINE_INPUTS: usize = 16;

/// ゲート `g` を評価する (`ActiveItem::Gate`): 入力を読んで出力を求め、遅延が無ければ [`commit`]、
/// あれば予約する。
pub(crate) fn eval(cx: &mut RtCtx<'_>, g: GateId) -> Result<(), RuntimeError> {
    let design = cx.design;
    let info = &design.nets.gates[g];
    let (outs, ins) = split_pins(design.nets.pins(g));
    if info.delay.is_some() {
        // 期限が今の時刻の予約を先に反映する。入力と今の出力はこの後で読む (出力が自分の入力でもよいように)。
        delay::flush_due(cx, PendingKey::Gate(g))?;
    }
    let new = output(cx, info, ins);
    match &info.delay {
        Some(spec) if !spec.is_zero() => {
            // 出力が複数 (buf/not) なら、どれか 1 つでも `new` と違えば「今の出力と違う」。
            let current = outs
                .iter()
                .map(|p| output_now(cx, info, p))
                .find(|&v| v != new)
                .unwrap_or(new);
            if delay::schedule_gate(cx, g, spec, new, current) {
                commit(cx, g, new)?;
            }
            Ok(())
        }
        _ => commit(cx, g, new),
    }
}

/// ゲート `g` の出力 (全部の出力の端子) に値 `v` を書く。遅延の予約の時刻が来たときに `net::delay` も呼ぶ。
pub(crate) fn commit(cx: &mut RtCtx<'_>, g: GateId, v: SVal) -> Result<(), RuntimeError> {
    let design = cx.design;
    let (outs, _) = split_pins(design.nets.pins(g));
    for p in outs {
        match p.out {
            Some(GateOut::Slot(k)) => drive_slot_strength(cx, k, p.bit, v)?,
            // `split_pins` が分けた出力なので、枠でなければ直接。
            _ => {
                let Some(dst) = bit_place(design, p.sig, p.elem, p.bit, 1) else {
                    debug_assert!(false, "gate output outside the signal (verified MIR)");
                    continue;
                };
                let l = L64::filled(v.to_logic(), 1);
                cx.store(dst, ValueRef::new(VType::LOGIC1, &[l.a, l.b]))?;
            }
        }
    }
    Ok(())
}

/// 端子を出力と入力に分ける (出力が先。検証器が確かめる)。
fn split_pins(pins: &[GatePin]) -> (&[GatePin], &[GatePin]) {
    pins.split_at(pins.partition_point(|p| p.out.is_some()))
}

/// 入力から出力の値を求める (plan §3.6)。
fn output(cx: &RtCtx<'_>, info: &GateInfo, ins: &[GatePin]) -> SVal {
    let logic = |i: usize| read_logic(cx, ins[i].sig, ins[i].elem, ins[i].bit);
    let strength = |i: usize| cx.strength_of(ins[i].sig, ins[i].elem, ins[i].bit);
    match info.kind {
        // §28.4 Table 28-3。
        GateKind::Nary(f) => {
            let v = if ins.len() <= INLINE_INPUTS {
                let mut buf = [Logic::X; INLINE_INPUTS];
                for (i, b) in buf[..ins.len()].iter_mut().enumerate() {
                    *b = logic(i);
                }
                gate_nary(f, &buf[..ins.len()])
            } else {
                gate_nary(f, &(0..ins.len()).map(logic).collect::<Vec<_>>())
            };
            SVal::from_logic(v, info.strength)
        }
        // §28.5 Table 28-4。
        GateKind::Buf { inv } => SVal::from_logic(gate_buf(inv, logic(0)), info.strength),
        // §28.6 Table 28-5。
        GateKind::Bufif { inv, ctl_high } => {
            gate_bufif(inv, ctl_high, logic(0), logic(1), info.strength)
        }
        // §28.7 Table 28-6。
        GateKind::Mos {
            ctl_high,
            resistive,
        } => gate_mos(ctl_high, resistive, strength(0), logic(1)),
        // §28.9: 端子は (データ, nmos の制御, pmos の制御)。
        GateKind::Cmos { resistive } => gate_cmos(resistive, strength(0), logic(1), logic(2)),
    }
}

/// 出力の端子 `p` に今出している値 (ネットの解決後の値ではなく、このゲートのドライバの値)。
fn output_now(cx: &RtCtx<'_>, info: &GateInfo, p: &GatePin) -> SVal {
    match p.out {
        Some(GateOut::Slot(k)) => cx.strength_of(cx.design.nets.slots[k].sig, None, p.bit),
        _ => SVal::from_logic(read_logic(cx, p.sig, p.elem, p.bit), info.strength),
    }
}
