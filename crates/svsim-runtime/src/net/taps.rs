//! 単位のタップ (ドライバの枠) の、ビットの位置からの検索 (M2 plan §4.4 の 1、R-7、M2-T11e)。
//!
//! 遅延・減衰のある単位はビットごとに分けない (plan §4.2) ので、ゲート N 個がベクタの 1 ビットずつを駆動すると、1 つの
//! 単位にタップが N 個ある。1 ビットを解くのに全部のタップを調べないよう、64 ビットの区画ごとに、掛かるタップの番号を
//! 持つ。

use std::collections::BTreeMap;

use svsim_mir::{MirDesign, NetUnit, UnitId, UnitTap};

/// タップがこの数以下の単位では、表を使わず全部を調べる。
const FEW_TAPS: usize = 8;

/// 区画の幅 (ビット)。
const CHUNK: u32 = 64;

/// 起動時に MIR から作る表 (状態ではないので、中身は変わらない)。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct TapIndex {
    /// 表を持つ単位だけ。
    units: BTreeMap<UnitId, Chunks>,
}

/// 単位 1 つの表 (CSR 形式)。
#[derive(Clone, PartialEq, Eq, Debug)]
struct Chunks {
    /// 区画 `c` に掛かるタップは `taps[starts[c]..starts[c + 1]]` (昇順)。
    starts: Vec<u32>,
    /// [`MirDesign`] の単位のタップの中の番号。
    taps: Vec<u32>,
}

impl Chunks {
    fn new(width: u32, taps: &[UnitTap]) -> Self {
        let n = width.div_ceil(CHUNK) as usize;
        let chunks = |t: &UnitTap| {
            let last = (t.unit_bit_lo + t.width - 1).min(width - 1);
            (t.unit_bit_lo / CHUNK) as usize..=(last / CHUNK) as usize
        };
        let mut starts = vec![0u32; n + 1];
        for c in taps.iter().flat_map(chunks) {
            starts[c + 1] += 1;
        }
        for c in 0..n {
            starts[c + 1] += starts[c];
        }
        let mut next = starts.clone();
        let mut out = vec![0u32; starts[n] as usize];
        for (i, t) in taps.iter().enumerate() {
            for c in chunks(t) {
                out[next[c] as usize] = i as u32;
                next[c] += 1;
            }
        }
        Chunks { starts, taps: out }
    }

    #[inline]
    fn overlapping(
        &self,
        taps: &[UnitTap],
        lo: u32,
        n: u32,
        mut f: impl FnMut(&UnitTap, u32, u32, u32),
    ) {
        let hi = lo + n;
        let mut s = lo;
        while s < hi {
            let c = s / CHUNK;
            let e = hi.min((c + 1) * CHUNK);
            let r = self.starts[c as usize] as usize..self.starts[c as usize + 1] as usize;
            for &i in &self.taps[r] {
                let t = &taps[i as usize];
                if let Some((at, slo, m)) = t.overlap(s, e - s) {
                    f(t, s - lo + at, slo, m);
                }
            }
            s = e;
        }
    }
}

impl TapIndex {
    pub(crate) fn new(design: &MirDesign) -> Self {
        let nets = &design.nets;
        // 全部のタップが単位の全ビットに掛かるなら、調べる数は減らない。
        let wants = |u: UnitId, unit: &NetUnit| {
            let taps = nets.unit_taps(u);
            taps.len() > FEW_TAPS && taps.iter().any(|t| t.width < unit.width)
        };
        let units = nets
            .units
            .iter_enumerated()
            .filter(|(u, unit)| wants(*u, unit))
            .map(|(u, unit)| (u, Chunks::new(unit.width, nets.unit_taps(u))))
            .collect();
        TapIndex { units }
    }

    /// 単位 `u` のビット `[lo, lo + n)` に寄与するタップごとに `f(タップ, 範囲の先頭からのずれ, 枠の先頭のビット, ビット数)`
    /// を呼ぶ。1 つのビットについて見ると、呼ぶ順はタップの順 (同じタップを区画ごとに分けて呼ぶことがある)。
    #[inline]
    pub(crate) fn overlapping(
        &self,
        design: &MirDesign,
        u: UnitId,
        lo: u32,
        n: u32,
        mut f: impl FnMut(&UnitTap, u32, u32, u32),
    ) {
        let taps = design.nets.unit_taps(u);
        let index = match taps.len() > FEW_TAPS {
            true => self.units.get(&u),
            false => None,
        };
        let Some(ix) = index else {
            for t in taps {
                if let Some((at, slo, m)) = t.overlap(lo, n) {
                    f(t, at, slo, m);
                }
            }
            return;
        };
        ix.overlapping(taps, lo, n, f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svsim_common::Idx;
    use svsim_mir::DrvSlotId;

    /// ビットごとに見たタップの列 (順を含む) が、全部を調べるときと同じ。
    #[test]
    fn overlapping_matches_a_linear_search() {
        let mut x = 0x9e37_79b9_7f4a_7c15_u64;
        let mut rnd = move |n: u32| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            ((x >> 11) % u64::from(n)) as u32
        };
        for round in 0..400 {
            let width = [1, 64, 65, 200][round % 4];
            let taps: Vec<UnitTap> = (0..rnd(70))
                .map(|k| {
                    let lo = rnd(width);
                    let most = [1, 5, width][rnd(3) as usize].min(width - lo);
                    UnitTap {
                        slot: DrvSlotId::new(k as usize),
                        slot_bit_lo: rnd(100),
                        unit_bit_lo: lo,
                        width: 1 + rnd(most),
                    }
                })
                .collect();
            let ix = Chunks::new(width, &taps);
            for _ in 0..20 {
                let lo = rnd(width);
                let n = 1 + rnd(width - lo);
                let mut got = vec![Vec::new(); n as usize];
                ix.overlapping(&taps, lo, n, |t, at, slo, m| {
                    for i in 0..m {
                        got[(at + i) as usize].push((t.slot, slo + i));
                    }
                });
                for (b, got) in (lo..).zip(got) {
                    let want: Vec<_> = taps
                        .iter()
                        .filter_map(|t| t.overlap(b, 1).map(|(_, slo, _)| (t.slot, slo)))
                        .collect();
                    assert_eq!(got, want);
                }
            }
        }
    }
}
