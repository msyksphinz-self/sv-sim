//! M2-T1: 4 値の高速な解決 `Res4` (`ops::resolve`) のテスト (test-plan M2-TC18)。
//!
//! 1. 2 入力の真理値表 (層 1・層 2、IEEE 1800-2023 §6.6 Table 6-2〜6-6)。
//! 2. 層 2 (幅 1/63/64/65/128/1000、ドライバ 1〜8) がビットごとに層 1 と一致 (proptest)。境界の入力。
//! 3. 等価性 (plan §3.4): 全ドライバが同じ駆動強度 `(s, s)` のとき、`resolve4` =
//!    `to_logic(resolve_strength(from_logic(…)))`。`tri0`/`tri1` は `s ≥ strong` のときだけ等価で、
//!    `weak`/`pull` では等価でない反例がある ([要VCS確認 V-83])。
//! 4. `Res4 { s }` の強度 (m-5): 「4 値 + s」、`tri0`/`tri1` の z → 0/1 のビットは Pu0/Pu1。

use proptest::prelude::*;
use svsim_logic::ops::resolve::{
    pull_z, pull_z_l64, resolve4, wand_l64, wire_l64, wired_l64, wor_l64,
};
use svsim_logic::strength::{DriveStrength, SVal, Strength, WiredKind, resolve_strength};
use svsim_logic::{L64, Logic, LogicRef, LogicVec};

fn one(v: Logic) -> L64 {
    L64::filled(v, 1)
}

fn vec1(v: Logic) -> LogicVec {
    LogicVec::filled(1, v)
}

/// 層 2 で 1 ビットを解く。
fn resolve1(k: WiredKind, ds: &[Logic]) -> Logic {
    let vs: Vec<LogicVec> = ds.iter().map(|&d| vec1(d)).collect();
    let refs: Vec<LogicRef<'_>> = vs.iter().map(|v| v.as_ref()).collect();
    let mut out = LogicVec::zero(1);
    resolve4(k, &refs, out.as_mut());
    out.bit(0)
}

/// TC18-1: test-plan の 2 入力の表 (wire/tri、wand/triand、wor/trior、tri0、tri1)。
#[test]
fn tc18_truth_table() {
    use Logic::{L0, L1, X, Z};
    // (a, b, wire, wand, wor, tri0, tri1)
    let rows = [
        (L0, L0, L0, L0, L0, L0, L0),
        (L0, L1, X, L0, L1, X, X),
        (L0, X, X, L0, X, X, X),
        (L0, Z, L0, L0, L0, L0, L0),
        (L1, L1, L1, L1, L1, L1, L1),
        (L1, X, X, X, L1, X, X),
        (L1, Z, L1, L1, L1, L1, L1),
        (X, X, X, X, X, X, X),
        (X, Z, X, X, X, X, X),
        (Z, Z, Z, Z, Z, L0, L1),
    ];
    for (a, b, wire, wand, wor, tri0, tri1) in rows {
        for (x, y) in [(a, b), (b, a)] {
            // 層 1。
            assert_eq!(wire_l64(one(x), one(y)).bit(0), wire, "wire {x:?} {y:?}");
            assert_eq!(wand_l64(one(x), one(y)).bit(0), wand, "wand {x:?} {y:?}");
            assert_eq!(wor_l64(one(x), one(y)).bit(0), wor, "wor {x:?} {y:?}");
            assert_eq!(pull_z_l64(wire_l64(one(x), one(y)), false).bit(0), tri0);
            assert_eq!(pull_z_l64(wire_l64(one(x), one(y)), true).bit(0), tri1);
            assert_eq!(wired_l64(WiredKind::Wire, one(x), one(y)).bit(0), wire);
            assert_eq!(wired_l64(WiredKind::Wand, one(x), one(y)).bit(0), wand);
            assert_eq!(wired_l64(WiredKind::Wor, one(x), one(y)).bit(0), wor);
            // 層 2。
            assert_eq!(resolve1(WiredKind::Wire, &[x, y]), wire);
            assert_eq!(resolve1(WiredKind::Wand, &[x, y]), wand);
            assert_eq!(resolve1(WiredKind::Wor, &[x, y]), wor);
            let mut t0 = vec1(wire);
            pull_z(t0.as_mut(), false);
            assert_eq!(t0.bit(0), tri0);
            let mut t1 = vec1(wire);
            pull_z(t1.as_mut(), true);
            assert_eq!(t1.bit(0), tri1);
        }
    }
}

/// ドライバが無ければ全ビット z (§6.6: 駆動されないネットは z)。
#[test]
fn tc18_no_driver_is_z() {
    for w in [1u32, 64, 65, 1000] {
        let mut out = LogicVec::zero(w);
        resolve4(WiredKind::Wire, &[], out.as_mut());
        assert_eq!(out.to_bits_string(), "z".repeat(w as usize));
        assert!(out.as_ref().is_normalized());
    }
}

/// 幅の違うドライバは panic。
#[test]
#[should_panic(expected = "width mismatch")]
fn tc18_width_mismatch_panics() {
    let a = LogicVec::zero(8);
    let mut out = LogicVec::zero(9);
    resolve4(WiredKind::Wire, &[a.as_ref()], out.as_mut());
}

/// TC18-2 の境界: 幅 64 の最上位ビットと 65 の 65 番目のビットだけが違う入力。
#[test]
fn tc18_word_boundary() {
    for w in [64u32, 65] {
        let a = LogicVec::zero(w);
        let mut b = LogicVec::zero(w);
        b.set_bit(w - 1, Logic::L1);
        let mut out = LogicVec::zero(w);
        resolve4(WiredKind::Wire, &[a.as_ref(), b.as_ref()], out.as_mut());
        for i in 0..w {
            let want = if i == w - 1 { Logic::X } else { Logic::L0 };
            assert_eq!(out.bit(i), want, "w={w} bit {i}");
        }
        assert!(out.as_ref().is_normalized());
        let mut c = LogicVec::filled(w, Logic::Z);
        c.set_bit(w - 1, Logic::L1);
        resolve4(WiredKind::Wand, &[a.as_ref(), c.as_ref()], out.as_mut());
        assert_eq!(out.bit(w - 1), Logic::L0);
        resolve4(WiredKind::Wor, &[a.as_ref(), c.as_ref()], out.as_mut());
        assert_eq!(out.bit(w - 1), Logic::L1);
        assert_eq!(out.bit(0), Logic::L0);
    }
}

// ===========================================================================
// proptest
// ===========================================================================

fn logic() -> impl Strategy<Value = Logic> {
    prop_oneof![
        3 => Just(Logic::L0),
        3 => Just(Logic::L1),
        3 => Just(Logic::Z),
        1 => Just(Logic::X),
    ]
}

fn kind() -> impl Strategy<Value = WiredKind> {
    prop::sample::select(&WiredKind::ALL[..])
}

fn width() -> impl Strategy<Value = u32> {
    prop_oneof![
        prop::sample::select(&[1u32, 63, 64, 65, 128, 1000][..]),
        1u32..=200,
    ]
}

/// 幅 `w` のドライバ 1〜8 個 (ビットの並び)。
fn drivers() -> impl Strategy<Value = (u32, Vec<Vec<Logic>>)> {
    width().prop_flat_map(|w| {
        (
            Just(w),
            prop::collection::vec(prop::collection::vec(logic(), w as usize), 1..=8),
        )
    })
}

fn to_vec(bits: &[Logic]) -> LogicVec {
    let mut v = LogicVec::zero(bits.len() as u32);
    for (i, &b) in bits.iter().enumerate() {
        v.set_bit(i as u32, b);
    }
    v
}

fn run_resolve4(k: WiredKind, w: u32, ds: &[Vec<Logic>]) -> LogicVec {
    let vs: Vec<LogicVec> = ds.iter().map(|d| to_vec(d)).collect();
    let refs: Vec<LogicRef<'_>> = vs.iter().map(|v| v.as_ref()).collect();
    let mut out = LogicVec::filled(w, Logic::X);
    resolve4(k, &refs, out.as_mut());
    out
}

/// 強度の経路: from_logic(…, (s, s)) → resolve_strength (+ 暗黙のドライバ) → SVal。
fn run_strength(k: WiredKind, s: Strength, ds: &[Vec<Logic>], implicit: Option<SVal>) -> Vec<SVal> {
    let w = ds[0].len();
    let d = DriveStrength::uniform(s);
    let mut cols: Vec<Vec<SVal>> = ds
        .iter()
        .map(|bits| bits.iter().map(|&b| SVal::from_logic(b, d)).collect())
        .collect();
    if let Some(p) = implicit {
        cols.push(vec![p; w]);
    }
    let refs: Vec<&[SVal]> = cols.iter().map(|c| &c[..]).collect();
    let mut out = vec![SVal::HIZ; w];
    resolve_strength(k, &refs, &mut out);
    out
}

proptest! {
    /// TC18-2: 層 2 がビットごとに層 1 (2 ドライバの左畳み込み) と一致。出力は正規化される。
    #[test]
    fn tc18_layer2_matches_layer1((w, ds) in drivers(), k in kind()) {
        let out = run_resolve4(k, w, &ds);
        prop_assert!(out.as_ref().is_normalized());
        for i in 0..w as usize {
            let mut acc = one(ds[0][i]);
            for d in &ds[1..] {
                acc = wired_l64(k, acc, one(d[i]));
            }
            prop_assert!(acc.is_normalized(1));
            prop_assert_eq!(out.bit(i as u32), acc.bit(0), "bit {}", i);
        }
        // 幅 ≤ 64 なら層 1 をワードのまま畳み込んでも同じ。
        if w <= 64 {
            let mut acc = L64::load(to_vec(&ds[0]).as_ref());
            for d in &ds[1..] {
                acc = wired_l64(k, acc, L64::load(to_vec(d).as_ref()));
            }
            prop_assert!(acc.is_normalized(w));
            prop_assert_eq!(acc, L64::load(out.as_ref()));
        }
    }

    /// TC18-3: 等価性 (plan §3.4)。同じ駆動強度 (s, s) で、resolve4 = to_logic(resolve_strength(from_logic))。
    #[test]
    fn tc18_equivalence_with_strength(
        (w, ds) in drivers(),
        k in kind(),
        s in prop::sample::select(&[Strength::Supply, Strength::Strong, Strength::Pull, Strength::Weak][..]),
    ) {
        let fast = run_resolve4(k, w, &ds);
        let slow = run_strength(k, s, &ds, None);
        for (i, &sv) in slow.iter().enumerate() {
            prop_assert_eq!(fast.bit(i as u32), sv.to_logic(), "bit {}", i);
            // m-5: Res4 { s } の強度は「4 値 + s」。
            prop_assert_eq!(sv, SVal::from_logic(fast.bit(i as u32), DriveStrength::uniform(s)));
        }
    }

    /// TC18-3/4: tri0/tri1 は s ≥ strong のとき、「wire で解いて pull_z」= 「暗黙の Pu0/Pu1 を足して
    /// 強度で解く」(§28.15.1 推定)。z → 0/1 になったビットの強度は Pu0/Pu1 (m-5)。
    #[test]
    fn tc18_tri0_tri1_equivalence_strong(
        (w, ds) in drivers(),
        to in any::<bool>(),
        s in prop::sample::select(&[Strength::Supply, Strength::Strong][..]),
    ) {
        let mut fast = run_resolve4(WiredKind::Wire, w, &ds);
        let before = fast.clone();
        pull_z(fast.as_mut(), to);
        prop_assert!(fast.as_ref().is_normalized());
        let pull = if to { SVal::PU1 } else { SVal::PU0 };
        let slow = run_strength(WiredKind::Wire, s, &ds, Some(pull));
        for (i, &sv) in slow.iter().enumerate() {
            let b = i as u32;
            prop_assert_eq!(fast.bit(b), sv.to_logic(), "bit {}", i);
            let want = if before.bit(b) == Logic::Z {
                pull
            } else {
                SVal::from_logic(before.bit(b), DriveStrength::uniform(s))
            };
            prop_assert_eq!(sv, want, "strength of bit {}", i);
        }
    }
}

/// TC18-3: tri0/tri1 は s = weak/pull では Res4 と等価でない (反例。plan §3.4、[要VCS確認 V-83])。
#[test]
fn tc18_tri0_weak_not_equivalent() {
    // weak1 のドライバ 1 個の tri0: 4 値の規則では 1、強度の規則では Pu0 に負けて 0。
    let ds = vec![vec![Logic::L1]];
    let mut fast = run_resolve4(WiredKind::Wire, 1, &ds);
    pull_z(fast.as_mut(), false);
    assert_eq!(fast.bit(0), Logic::L1);
    let slow = run_strength(WiredKind::Wire, Strength::Weak, &ds, Some(SVal::PU0));
    assert_eq!(slow[0], SVal::PU0);
    assert_eq!(slow[0].to_logic(), Logic::L0);
    // pull1 のドライバ 1 個の tri0: 強度の規則では PuX (x)。
    let slow = run_strength(WiredKind::Wire, Strength::Pull, &ds, Some(SVal::PU0));
    assert_eq!(slow[0].to_logic(), Logic::X);
    // tri1 の weak0 も同様。
    let ds = vec![vec![Logic::L0]];
    let mut fast = run_resolve4(WiredKind::Wire, 1, &ds);
    pull_z(fast.as_mut(), true);
    assert_eq!(fast.bit(0), Logic::L0);
    let slow = run_strength(WiredKind::Wire, Strength::Weak, &ds, Some(SVal::PU1));
    assert_eq!(slow[0].to_logic(), Logic::L1);
}

/// TC18-3: 全 4 値の 1〜3 ドライバの全組み合わせで等価性 (網羅)。
#[test]
fn tc18_equivalence_exhaustive_small() {
    let strengths = [
        Strength::Supply,
        Strength::Strong,
        Strength::Pull,
        Strength::Weak,
    ];
    for k in WiredKind::ALL {
        for s in strengths {
            for n in 1..=3usize {
                for code in 0..4usize.pow(n as u32) {
                    let ds: Vec<Vec<Logic>> = (0..n)
                        .map(|j| vec![Logic::ALL[(code >> (2 * j)) & 3]])
                        .collect();
                    let fast = run_resolve4(k, 1, &ds);
                    let slow = run_strength(k, s, &ds, None);
                    assert_eq!(fast.bit(0), slow[0].to_logic(), "{k:?} {s:?} {ds:?}");
                }
            }
        }
    }
}
