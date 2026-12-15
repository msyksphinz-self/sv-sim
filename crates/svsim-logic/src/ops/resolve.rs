//! 4 値の高速なネットの解決 (`Res4`。IEEE 1800-2023 §6.6 Table 6-2〜6-6、plan.md (M2) §3.4)。タスク M2-T1。
//!
//! 単位の全ドライバの駆動強度が同じ `(s, s)` で、曖昧な出力 (bufif・MOS) のドライバが無く、
//! スイッチ網に入っていないとき、強度の比較は値を変えないので、4 値のワード並列で解ける。
//! 結果は「[`SVal::from_logic`](crate::strength::SVal::from_logic) →
//! [`resolve_strength`](crate::strength::resolve_strength) →
//! [`SVal::to_logic`](crate::strength::SVal::to_logic)」と一致する (`tests/resolve4.rs` で確かめる)。
//!
//! | 層 | 関数 |
//! |---|---|
//! | 層 1 (幅 ≤ 64) | [`wire_l64`] [`wand_l64`] [`wor_l64`] [`wired_l64`] [`pull_z_l64`] |
//! | 層 2 (任意幅) | [`resolve4`] [`pull_z`] |
//!
//! - `tri0`/`tri1` は `Wire` で解いてから [`pull_z`] (z → 0/1、Table 6-5/6-6)。これを `Res4` で
//!   使ってよいのは `s ≥ strong` のときだけ (`weak` の 1 は暗黙の `Pu0` に負ける。plan §3.4)。
//! - `supply0`/`supply1` は `Res4` にしない (plan §3.4、m-5)。
//! - 層 1 は分岐の無いビット演算。入力が正規化されていれば出力も正規化される (幅の引数は要らない)。
//! - ヒープ確保をしない。

use crate::ops::check_same_width;
use crate::scalar::L64;
use crate::strength::WiredKind;
use crate::view::{LogicMut, LogicRef};

// ===========================================================================
// ワード単位の式 (層 1 と層 2 で共有する)
// ===========================================================================

/// `wire`/`tri` の 2 ドライバ (Table 6-2): 同じ値ならそれ、片方が z なら他方、他は x。
#[inline(always)]
const fn wire_w(aa: u64, ab: u64, ba: u64, bb: u64) -> (u64, u64) {
    let za = ab & !aa;
    let zb = bb & !ba;
    let eq = !(aa ^ ba) & !(ab ^ bb);
    let sel_b = za;
    let sel_a = !za & (zb | eq);
    let x = !za & !zb & !eq;
    (
        (sel_b & ba) | (sel_a & aa) | x,
        (sel_b & bb) | (sel_a & ab) | x,
    )
}

/// `wand`/`triand` の 2 ドライバ (Table 6-3): どちらかが 0 なら 0、z は無視、1 & 1 は 1、他は x。
#[inline(always)]
const fn wand_w(aa: u64, ab: u64, ba: u64, bb: u64) -> (u64, u64) {
    let zero = (!aa & !ab) | (!ba & !bb);
    let both_z = (ab & !aa) & (bb & !ba);
    let has_x = (aa & ab) | (ba & bb);
    (!zero & !both_z, !zero & (both_z | has_x))
}

/// `wor`/`trior` の 2 ドライバ (Table 6-4): どちらかが 1 なら 1、z は無視、0 | 0 は 0、他は x。
#[inline(always)]
const fn wor_w(aa: u64, ab: u64, ba: u64, bb: u64) -> (u64, u64) {
    let one = (aa & !ab) | (ba & !bb);
    let both_z = (ab & !aa) & (bb & !ba);
    let has_x = (aa & ab) | (ba & bb);
    (one | has_x, !one & (both_z | has_x))
}

/// z のビットを `to` にする (`tri0`/`tri1`、Table 6-5/6-6)。
#[inline(always)]
const fn pull_z_w(a: u64, b: u64, to: bool) -> (u64, u64) {
    let z = b & !a;
    let m = (to as u64).wrapping_neg();
    (a | (z & m), b & !z)
}

#[inline(always)]
const fn wired_w(k: WiredKind, aa: u64, ab: u64, ba: u64, bb: u64) -> (u64, u64) {
    match k {
        WiredKind::Wire => wire_w(aa, ab, ba, bb),
        WiredKind::Wand => wand_w(aa, ab, ba, bb),
        WiredKind::Wor => wor_w(aa, ab, ba, bb),
    }
}

// ===========================================================================
// 層 1
// ===========================================================================

/// `wire`/`tri` の 2 ドライバの解決 (§6.6 Table 6-2): `a == b` → a、a = z → b、b = z → a、他は x。
#[inline]
pub const fn wire_l64(a: L64, b: L64) -> L64 {
    let (x, y) = wire_w(a.a, a.b, b.a, b.b);
    L64::new(x, y)
}

/// `wand`/`triand` の 2 ドライバの解決 (§6.6 Table 6-3): どちらかが 0 → 0、z は無視、1 & 1 → 1、他は x。
#[inline]
pub const fn wand_l64(a: L64, b: L64) -> L64 {
    let (x, y) = wand_w(a.a, a.b, b.a, b.b);
    L64::new(x, y)
}

/// `wor`/`trior` の 2 ドライバの解決 (§6.6 Table 6-4): どちらかが 1 → 1、z は無視、0 | 0 → 0、他は x。
#[inline]
pub const fn wor_l64(a: L64, b: L64) -> L64 {
    let (x, y) = wor_w(a.a, a.b, b.a, b.b);
    L64::new(x, y)
}

/// 配線の種類 `k` の 2 ドライバの解決 ([`wire_l64`] / [`wand_l64`] / [`wor_l64`])。
#[inline]
pub const fn wired_l64(k: WiredKind, a: L64, b: L64) -> L64 {
    let (x, y) = wired_w(k, a.a, a.b, b.a, b.b);
    L64::new(x, y)
}

/// `tri0` (`to = false`) / `tri1` (`to = true`): z のビットを 0 / 1 にする (§6.6 Table 6-5/6-6)。
#[inline]
pub const fn pull_z_l64(v: L64, to: bool) -> L64 {
    let (x, y) = pull_z_w(v.a, v.b, to);
    L64::new(x, y)
}

// ===========================================================================
// 層 2
// ===========================================================================

/// 複数のドライバの 4 値の解決 (§6.6 Table 6-2〜6-4)。`out = d0 ⊕ d1 ⊕ …` (`⊕` は `k` の規則)。
/// ドライバが無ければ全ビット z。
///
/// `out` がドライバのどれかと同じ記憶域を指すことは、借用の規則で起きない。
///
/// # Panics
/// ドライバの幅が `out` の幅と違う場合。
pub fn resolve4(k: WiredKind, drivers: &[LogicRef<'_>], mut out: LogicMut<'_>) {
    let w = out.width();
    for d in drivers {
        check_same_width("resolve4", w, d.width());
    }
    let n = out.num_words();
    let (oa, ob) = out.planes_mut();
    match drivers.split_first() {
        None => {
            oa.fill(0);
            ob.fill(!0);
        }
        Some((first, rest)) => {
            oa.copy_from_slice(&first.aval()[..n]);
            ob.copy_from_slice(&first.bval()[..n]);
            for d in rest {
                let it = oa
                    .iter_mut()
                    .zip(ob.iter_mut())
                    .zip(d.aval().iter().zip(d.bval()));
                for ((xa, xb), (&ya, &yb)) in it {
                    let (a, b) = wired_w(k, *xa, *xb, ya, yb);
                    *xa = a;
                    *xb = b;
                }
            }
        }
    }
    out.normalize();
}

/// `tri0` (`to = false`) / `tri1` (`to = true`): `v` の z のビットを 0 / 1 にする (§6.6 Table 6-5/6-6)。
pub fn pull_z(mut v: LogicMut<'_>, to: bool) {
    let (va, vb) = v.planes_mut();
    for (a, b) in va.iter_mut().zip(vb.iter_mut()) {
        let (x, y) = pull_z_w(*a, *b, to);
        *a = x;
        *b = y;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::Logic;

    fn l(v: Logic) -> L64 {
        L64::filled(v, 1)
    }

    /// Table 6-2〜6-4 の全 16 通り (1 ビット)。
    #[test]
    fn truth_tables_1bit() {
        use Logic::*;
        for a in Logic::ALL {
            for b in Logic::ALL {
                let wire = if a == b {
                    a
                } else if a == Z {
                    b
                } else if b == Z {
                    a
                } else {
                    X
                };
                let wand = if a == L0 || b == L0 {
                    L0
                } else if a == Z && b == Z {
                    Z
                } else if (a == L1 || a == Z) && (b == L1 || b == Z) {
                    L1
                } else {
                    X
                };
                let wor = if a == L1 || b == L1 {
                    L1
                } else if a == Z && b == Z {
                    Z
                } else if (a == L0 || a == Z) && (b == L0 || b == Z) {
                    L0
                } else {
                    X
                };
                assert_eq!(wire_l64(l(a), l(b)).bit(0), wire, "wire {a:?} {b:?}");
                assert_eq!(wand_l64(l(a), l(b)).bit(0), wand, "wand {a:?} {b:?}");
                assert_eq!(wor_l64(l(a), l(b)).bit(0), wor, "wor {a:?} {b:?}");
                for r in [
                    wire_l64(l(a), l(b)),
                    wand_l64(l(a), l(b)),
                    wor_l64(l(a), l(b)),
                ] {
                    assert!(r.is_normalized(1));
                }
            }
        }
    }

    #[test]
    fn pull_z_1bit() {
        for v in Logic::ALL {
            let e0 = if v == Logic::Z { Logic::L0 } else { v };
            let e1 = if v == Logic::Z { Logic::L1 } else { v };
            assert_eq!(pull_z_l64(l(v), false).bit(0), e0);
            assert_eq!(pull_z_l64(l(v), true).bit(0), e1);
        }
    }
}
