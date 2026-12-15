//! M2-T1: 強度の組み合わせの性質 (test-plan M2-TC15、CR-8)。
//!
//! - TC15: `comb` の交換則 (3 種 × 120 × 120) と結合則 (3 種 × 120 × 120 × 120 の全 3 つ組)。
//!   plan §3.2 の 3: これが成り立つので、N 個のドライバは左畳み込みで解いてよい。
//! - CR-8: `resolve_strength` の結果はドライバの順に依らない (proptest)。
//!
//! 条番号: IEEE 1800-2023 §28.12 (組み合わせ)、§6.6。

use proptest::prelude::*;
use svsim_logic::strength::{SVal, WiredKind, comb, resolve_strength};

/// TC15: 交換則 (全 2 つ組)。
#[test]
fn tc15_commutative_all_pairs() {
    for k in WiredKind::ALL {
        for a in SVal::ALL {
            for b in SVal::ALL {
                assert_eq!(comb(k, a, b), comb(k, b, a), "{k:?} {a:?} {b:?}");
            }
        }
    }
}

/// TC15: 結合則 (全 3 つ組、種類ごとに 1,728,000 組)。反例 0 であること。
#[test]
fn tc15_associative_all_triples() {
    for k in WiredKind::ALL {
        let mut bad = 0u64;
        let mut first = None;
        for a in SVal::ALL {
            for b in SVal::ALL {
                let ab = comb(k, a, b);
                for c in SVal::ALL {
                    let l = comb(k, ab, c);
                    let r = comb(k, a, comb(k, b, c));
                    if l != r {
                        bad += 1;
                        first.get_or_insert((a, b, c, l, r));
                    }
                }
            }
        }
        assert_eq!(bad, 0, "{k:?}: associativity counterexample {first:?}");
    }
}

/// HiZ は単位元、結果は入力の範囲の hull の中 (§28.12: 組み合わせは新しい値を作らない。
/// wire の同じ強さの逆の値の X は両端の hull に含まれる)。
#[test]
fn tc15_identity_and_within_hull() {
    for k in WiredKind::ALL {
        for a in SVal::ALL {
            assert_eq!(comb(k, a, SVal::HIZ), a);
            assert_eq!(comb(k, a, a), a, "idempotent {k:?} {a:?}");
            for b in SVal::ALL {
                let c = comb(k, a, b);
                let h = a.hull(b);
                assert!(
                    c.lo() >= h.lo() && c.hi() <= h.hi(),
                    "{k:?} {a:?} {b:?} -> {c:?}"
                );
            }
        }
    }
}

fn sval() -> impl Strategy<Value = SVal> {
    (0usize..120).prop_map(|i| SVal::ALL[i])
}

fn kind() -> impl Strategy<Value = WiredKind> {
    prop::sample::select(&WiredKind::ALL[..])
}

/// 幅 (強度の面は 1 ビット 1 バイト、8 ビット/ワードなので 7/8/9 と 63/64/65 を境界に入れる)。
fn width() -> impl Strategy<Value = usize> {
    prop_oneof![
        prop::sample::select(&[1usize, 7, 8, 9, 63, 64, 65, 128][..]),
        1usize..=200,
    ]
}

proptest! {
    /// CR-8: ドライバの順を変えても同じ (ランダムな置換)。層 2 は層 1 の左畳み込みと同じ。
    #[test]
    fn cr8_resolve_strength_order_independent(
        k in kind(),
        (w, drivers, perm_seed) in width().prop_flat_map(|w| (
            Just(w),
            prop::collection::vec(prop::collection::vec(sval(), w), 1..=6),
            any::<u64>(),
        )),
    ) {
        let refs: Vec<&[SVal]> = drivers.iter().map(|d| &d[..]).collect();
        let mut out = vec![SVal::HIZ; w];
        resolve_strength(k, &refs, &mut out);
        for i in 0..w {
            let mut acc = drivers[0][i];
            for d in &drivers[1..] {
                acc = comb(k, acc, d[i]);
            }
            prop_assert_eq!(out[i], acc);
        }
        // 決定的な置換 (Fisher-Yates、splitmix64)。
        let mut order: Vec<usize> = (0..drivers.len()).collect();
        let mut s = perm_seed;
        for i in (1..order.len()).rev() {
            s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = s;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            order.swap(i, (z % (i as u64 + 1)) as usize);
        }
        let refs2: Vec<&[SVal]> = order.iter().map(|&i| &drivers[i][..]).collect();
        let mut out2 = vec![SVal::HIZ; w];
        resolve_strength(k, &refs2, &mut out2);
        prop_assert_eq!(out, out2);
    }
}
