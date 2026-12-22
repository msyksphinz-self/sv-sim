//! M2-T1: 強度付きの値のゴールドテスト (test-plan M2-TC13、TC14、TC16、TC17、TC19、§6.2〜§6.4)。
//!
//! 期待値は `docs/milestones/M2/test-plan.md` §5.2 と §6 の表 (plan の文章から独立に計算したもの) を
//! そのまま写した。条番号: 強度 IEEE 1800-2023 §28.11、組み合わせ §28.12 (§28.12.1〜§28.12.4 推定)、
//! 減衰 §28.13・§28.14 (Table 28-8)、ゲート §28.4〜§28.9 (Table 28-3〜28-6)、ネット §6.6 (Table 6-2〜6-4)、
//! `%v` §21.2.1.5 (Table 21-4〜21-6)。記憶に頼った規則は「(記憶)」、暫定は `[要VCS確認 V-n]`。

use svsim_logic::Logic;
use svsim_logic::strength::{
    DriveStrength, GateFn, SVal, SValue, Strength, WiredKind, comb, format_strength, gate_buf,
    gate_bufif, gate_cmos, gate_mos, gate_nary, reduce_nonresistive, reduce_resistive,
    resolve_strength, strength_code,
};

// ===========================================================================
// 記法の補助
// ===========================================================================

/// 尺度の位置の名前 (plan §3.1)。
const NAMES: [&str; 15] = [
    "Su0", "St0", "Pu0", "La0", "We0", "Me0", "Sm0", "HiZ", "Sm1", "Me1", "We1", "La1", "Pu1",
    "St1", "Su1",
];

/// 位置の名前 → 位置。
fn pos(name: &str) -> u8 {
    NAMES
        .iter()
        .position(|&n| n == name)
        .unwrap_or_else(|| panic!("unknown position {name}")) as u8
}

/// `[a, b]` (位置の名前で)。
fn r(a: &str, b: &str) -> SVal {
    SVal::new(pos(a), pos(b))
}

/// 記法: 位置の名前 (点)、または `StX`/`StL`/`StH` の形 (略記 + X/L/H)。
fn v(s: &str) -> SVal {
    if let Some(p) = NAMES.iter().position(|&n| n == s) {
        return SVal::new(p as u8, p as u8);
    }
    let (ab, kind) = s.split_at(2);
    let zero = format!("{ab}0");
    let one = format!("{ab}1");
    match kind {
        "X" => r(&zero, &one),
        "L" => r(&zero, "HiZ"),
        "H" => r("HiZ", &one),
        _ => panic!("bad notation {s}"),
    }
}

fn code(x: SVal) -> String {
    let mut s = String::new();
    format_strength(x, &mut s);
    s
}

use Strength::{HighZ, Pull, Strong, Supply, Weak};

fn ds(s0: Strength, s1: Strength) -> DriveStrength {
    DriveStrength::new(s0, s1)
}

// ===========================================================================
// M2-TC13 尺度・SVal・value_kind・from_logic・to_logic (§28.11、§21.2.1.5)
// ===========================================================================

/// TC13-1: 強度の順序と番号 (§28.11)。
#[test]
fn tc13_strength_order_and_numbers() {
    use Strength::*;
    let order = [HighZ, Small, Medium, Weak, Large, Pull, Strong, Supply];
    for (i, s) in order.iter().enumerate() {
        assert_eq!(s.to_u8(), i as u8);
        assert_eq!(Strength::from_u8(i as u8), Some(*s));
    }
    for w in order.windows(2) {
        assert!(w[0] < w[1]);
    }
    assert_eq!(Strength::ALL, order);
    assert_eq!(Strength::from_u8(8), None);
    assert!(Large.is_charge() && Medium.is_charge() && Small.is_charge());
    assert!(!Weak.is_charge() && !Supply.is_charge() && !HighZ.is_charge());
}

/// TC13-2: `SVal::new(lo, hi)` は `lo ≤ hi ≤ 14` だけ作れる。全 120 通りを列挙できる。
#[test]
fn tc13_sval_construction() {
    let mut n = 0;
    for lo in 0..=15u8 {
        for hi in 0..=15u8 {
            let ok = lo <= hi && hi <= 14;
            assert_eq!(SVal::try_new(lo, hi).is_some(), ok, "[{lo}, {hi}]");
            if let Some(x) = SVal::try_new(lo, hi) {
                assert_eq!((x.lo(), x.hi()), (lo, hi));
                assert_eq!(SVal::from_raw(x.to_raw()), Some(x));
                n += 1;
            }
        }
    }
    assert_eq!(n, 120);
    assert_eq!(SVal::ALL.len(), 120);
    assert_eq!(SVal::HIZ, SVal::new(7, 7));
    assert_eq!(SVal::point(true, HighZ), SVal::HIZ);
    assert_eq!(SVal::point(false, HighZ), SVal::HIZ);
    assert_eq!(SVal::point(false, Supply), v("Su0"));
    assert_eq!(SVal::point(true, Strong), v("St1"));
    assert_eq!(SVal::ST0, v("St0"));
    assert_eq!(SVal::ST1, v("St1"));
    assert_eq!(SVal::STX, v("StX"));
    assert_eq!(SVal::PU0, v("Pu0"));
    assert_eq!(SVal::PU1, v("Pu1"));
    assert_eq!(SVal::SU0, v("Su0"));
    assert_eq!(SVal::SU1, v("Su1"));
}

/// TC13-2: 不正な範囲は `new` が panic する (不正な値を作れない API)。
#[test]
#[should_panic]
fn tc13_sval_new_rejects_lo_gt_hi() {
    let _ = SVal::new(9, 8);
}

/// TC13-2: 位置 > 14 も panic。
#[test]
#[should_panic]
fn tc13_sval_new_rejects_out_of_scale() {
    let _ = SVal::new(3, 15);
}

/// 期待の value_kind (test-plan §6.1 の規則)。
fn expected_kind(lo: u8, hi: u8) -> SValue {
    if hi < 7 {
        SValue::L0
    } else if lo > 7 {
        SValue::L1
    } else if lo == 7 && hi == 7 {
        SValue::Z
    } else if lo < 7 && hi == 7 {
        SValue::L
    } else if lo == 7 && hi > 7 {
        SValue::H
    } else {
        SValue::X
    }
}

/// TC13-3: value_kind の 120 通り (Table 21-4、記憶) と件数の検算。
#[test]
fn tc13_value_kind_all_120() {
    let mut counts = [0usize; 6];
    for x in SVal::ALL {
        let k = x.value_kind();
        assert_eq!(k, expected_kind(x.lo(), x.hi()), "{x:?}");
        let i = match k {
            SValue::L0 => 0,
            SValue::L1 => 1,
            SValue::Z => 2,
            SValue::L => 3,
            SValue::H => 4,
            SValue::X => 5,
        };
        counts[i] += 1;
    }
    // 0: 28、1: 28、Z: 1、L: 7、H: 7、X: 49 (計 120)。
    assert_eq!(counts, [28, 28, 1, 7, 7, 49]);
}

// --- TC13-4: 16 位置 (HiZ0・HiZ1 を分ける、Figure 28-2 (記憶)) との対応 (m-1) ---

/// 16 位置の尺度: 0..=6 = Su0..Sm0、7 = HiZ0、8 = HiZ1、9..=15 = Sm1..Su1。
fn s16(p: u8) -> u8 {
    if p <= 7 { 7 - p } else { p - 8 }
}

/// 16 位置の点どうしの組み合わせ (plan §3.2 の 1 を 16 位置で書いたもの)。
fn comb_point16(k: WiredKind, a: u8, b: u8) -> (u8, u8) {
    let (sa, sb) = (s16(a), s16(b));
    if sa == 0 && sb == 0 {
        return (a.min(b), a.max(b));
    }
    if sa == 0 {
        return (b, b);
    }
    if sb == 0 {
        return (a, a);
    }
    if sa != sb {
        return if sa > sb { (a, a) } else { (b, b) };
    }
    if a == b {
        return (a, a);
    }
    let (p0, p1) = (7 - sa, 8 + sa);
    match k {
        WiredKind::Wire => (p0, p1),
        WiredKind::Wand => (p0, p0),
        WiredKind::Wor => (p1, p1),
    }
}

fn comb16(k: WiredKind, a: (u8, u8), b: (u8, u8)) -> (u8, u8) {
    let mut lo = u8::MAX;
    let mut hi = 0;
    for x in a.0..=a.1 {
        for y in b.0..=b.1 {
            let (l, h) = comb_point16(k, x, y);
            lo = lo.min(l);
            hi = hi.max(h);
        }
    }
    (lo, hi)
}

/// 16 位置 → 15 位置 (HiZ0 と HiZ1 を HiZ に)。
fn to15(p: u8) -> u8 {
    match p {
        0..=6 => p,
        7 | 8 => 7,
        _ => p - 1,
    }
}

fn map16(a: (u8, u8)) -> SVal {
    SVal::new(to15(a.0), to15(a.1))
}

/// 16 位置での value_kind。
fn kind16(a: (u8, u8)) -> SValue {
    let (lo, hi) = a;
    if hi <= 6 {
        SValue::L0
    } else if lo >= 9 {
        SValue::L1
    } else if lo >= 7 && hi <= 8 {
        SValue::Z
    } else if lo <= 6 && hi <= 8 {
        SValue::L
    } else if lo >= 7 {
        SValue::H
    } else {
        SValue::X
    }
}

fn ranges16() -> Vec<(u8, u8)> {
    let mut v = Vec::new();
    for lo in 0..=15u8 {
        for hi in lo..=15u8 {
            v.push((lo, hi));
        }
    }
    v
}

/// TC13-4 (m-1): 16 位置で表した値を 15 位置に写しても、value_kind・端の強度 (`%v`)・`comb` の
/// 結果が変わらない (§28.12、Figure 28-2 (記憶))。
#[test]
fn tc13_sixteen_position_correspondence() {
    let all = ranges16();
    assert_eq!(all.len(), 136);
    for &a in &all {
        let m = map16(a);
        assert_eq!(kind16(a), m.value_kind(), "{a:?}");
        // %v は value_kind と両端の強さで決まる。
        assert_eq!(s16(a.0), m.lo_strength().to_u8(), "{a:?}");
        assert_eq!(s16(a.1), m.hi_strength().to_u8(), "{a:?}");
    }
    for k in WiredKind::ALL {
        for &a in &all {
            for &b in &all {
                assert_eq!(
                    map16(comb16(k, a, b)),
                    comb(k, map16(a), map16(b)),
                    "{k:?} {a:?} {b:?}"
                );
            }
        }
    }
}

/// TC13-5: from_logic の 4 × 25 の全件 (§28.11)。
#[test]
fn tc13_from_logic_all_100() {
    for s0 in Strength::DRIVE {
        for s1 in Strength::DRIVE {
            let d = ds(s0, s1);
            let p0 = SVal::point(false, s0);
            let p1 = SVal::point(true, s1);
            assert_eq!(SVal::from_logic(Logic::L0, d), p0);
            assert_eq!(SVal::from_logic(Logic::L1, d), p1);
            assert_eq!(SVal::from_logic(Logic::Z, d), SVal::HIZ);
            let x = SVal::from_logic(Logic::X, d);
            assert_eq!(x.lo(), p0.lo().min(p1.lo()));
            assert_eq!(x.hi(), p0.hi().max(p1.hi()));
        }
    }
}

/// TC13-5: from_logic の固定の例 (test-plan の表)。
#[test]
fn tc13_from_logic_fixed() {
    use Logic::*;
    let cases: &[(Logic, DriveStrength, &str)] = &[
        (L0, ds(Strong, Strong), "St0"),
        (X, ds(Strong, Strong), "StX"),
        (L1, ds(Strong, HighZ), "HiZ"),
        (X, ds(Strong, HighZ), "StL"),
        (L0, ds(HighZ, Pull), "HiZ"),
        (X, ds(HighZ, Pull), "PuH"),
        (X, ds(Pull, Weak), "53X"),
        (X, ds(Supply, Supply), "SuX"),
    ];
    for &(l, d, want) in cases {
        assert_eq!(code(SVal::from_logic(l, d)), want, "{l:?} {d:?}");
    }
    assert_eq!(SVal::from_logic(X, ds(Strong, HighZ)), r("St0", "HiZ"));
    assert_eq!(SVal::from_logic(X, ds(Pull, Weak)), r("Pu0", "We1"));
    for s0 in Strength::DRIVE {
        for s1 in Strength::DRIVE {
            assert_eq!(SVal::from_logic(Z, ds(s0, s1)), SVal::HIZ);
        }
    }
    // (highz0, highz1) は sema のエラー。渡った場合は panic せず HiZ (strength.rs の doc)。
    for l in Logic::ALL {
        assert_eq!(SVal::from_logic(l, ds(HighZ, HighZ)), SVal::HIZ);
    }
    assert_eq!(DriveStrength::default(), DriveStrength::STRONG);
    assert_eq!(DriveStrength::STRONG, ds(Strong, Strong));
}

/// TC13-6: to_logic。L・H → x は暫定 [要VCS確認 V-79]。
#[test]
fn tc13_to_logic() {
    for x in SVal::ALL {
        let want = match x.value_kind() {
            SValue::L0 => Logic::L0,
            SValue::L1 => Logic::L1,
            SValue::Z => Logic::Z,
            SValue::X | SValue::L | SValue::H => Logic::X,
        };
        assert_eq!(x.to_logic(), want, "{x:?}");
    }
    assert_eq!(v("StL").to_logic(), Logic::X); // [要VCS確認 V-79] 暫定
    assert_eq!(v("PuH").to_logic(), Logic::X); // [要VCS確認 V-79] 暫定
    assert_eq!(v("We0").to_logic(), Logic::L0);
    assert_eq!(v("Su1").to_logic(), Logic::L1);
    assert_eq!(SVal::HIZ.to_logic(), Logic::Z);
    // from_logic → to_logic は 4 値を保つ (駆動強度が HighZ でないとき)。
    for s in [Supply, Strong, Pull, Weak] {
        for l in Logic::ALL {
            assert_eq!(SVal::from_logic(l, DriveStrength::uniform(s)).to_logic(), l);
        }
    }
}

// ===========================================================================
// M2-TC14 comb の固定の例 (test-plan §6.2: 付録 A の 7 例 + E-1〜E-30)
// ===========================================================================

/// (#, 種類, A, B, 結果の範囲, `%v`, 4 値)
type Row = (
    &'static str,
    WiredKind,
    SVal,
    SVal,
    SVal,
    &'static str,
    Logic,
);

fn table_6_2() -> Vec<Row> {
    use Logic::{L0, L1, X, Z};
    use WiredKind::{Wand, Wire, Wor};
    vec![
        // 付録 A (plan §3.2、M2-R §2.2)。
        ("A-1", Wire, v("StX"), v("Pu1"), r("St0", "St1"), "StX", X),
        ("A-2", Wire, v("StL"), v("Pu1"), r("St0", "Pu1"), "65X", X),
        ("A-3", Wire, v("StL"), v("StH"), r("St0", "St1"), "StX", X),
        ("A-4", Wire, v("PuL"), v("WeH"), r("Pu0", "We1"), "53X", X),
        ("A-5", Wand, v("St0"), v("StX"), r("St0", "St0"), "St0", L0),
        // D4-a: [要VCS確認 V-113] 暫定 (集合の定義)。
        ("A-6", Wire, v("PuL"), v("Pu1"), r("Pu0", "Pu1"), "PuX", X),
        // D4-b: [要VCS確認 V-114] 暫定 (集合の定義)。
        (
            "A-7",
            Wire,
            r("St0", "Pu0"),
            v("WeH"),
            r("St0", "Pu0"),
            "650",
            L0,
        ),
        ("E-1", Wire, v("St0"), v("St1"), r("St0", "St1"), "StX", X),
        ("E-2", Wire, v("Su0"), v("St1"), v("Su0"), "Su0", L0),
        ("E-3", Wire, v("Pu0"), v("We1"), v("Pu0"), "Pu0", L0),
        ("E-4", Wand, v("St0"), v("St1"), v("St0"), "St0", L0),
        ("E-5", Wor, v("St0"), v("St1"), v("St1"), "St1", L1),
        // E-6、E-8、E-9: wand/wor の強さの違い・同じ強さ [要VCS確認 V-82] 暫定。
        ("E-6", Wand, v("We0"), v("St1"), v("St1"), "St1", L1),
        ("E-7", Wor, v("We0"), v("St1"), v("St1"), "St1", L1),
        ("E-8", Wand, v("Pu0"), v("Pu1"), v("Pu0"), "Pu0", L0),
        ("E-9", Wor, v("Pu0"), v("Pu1"), v("Pu1"), "Pu1", L1),
        ("E-10", Wand, SVal::HIZ, v("St1"), v("St1"), "St1", L1),
        ("E-11", Wand, v("StX"), v("St1"), r("St0", "St1"), "StX", X),
        ("E-12", Wor, v("StX"), v("St0"), r("St0", "St1"), "StX", X),
        ("E-13", Wor, v("StX"), v("St1"), v("St1"), "St1", L1),
        ("E-14", Wire, v("StL"), v("Pu0"), r("St0", "Pu0"), "650", L0),
        ("E-15", Wire, v("StH"), v("Pu0"), r("Pu0", "St1"), "56X", X),
        // E-16: L の 4 値は x [要VCS確認 V-79] 暫定。
        ("E-16", Wire, v("StL"), v("StL"), v("StL"), "StL", X),
        ("E-17", Wire, v("StH"), v("We0"), r("We0", "St1"), "36X", X),
        ("E-18", Wire, v("PuH"), v("St0"), v("St0"), "St0", L0),
        ("E-19", Wire, v("StL"), v("Su1"), v("Su1"), "Su1", L1),
        (
            "E-20",
            Wire,
            r("Pu0", "Me0"),
            SVal::HIZ,
            r("Pu0", "Me0"),
            "520",
            L0,
        ),
        (
            "E-21",
            Wire,
            r("Pu0", "Me0"),
            v("We1"),
            r("Pu0", "We1"),
            "53X",
            X,
        ),
        (
            "E-22",
            Wire,
            r("St0", "Pu1"),
            v("We0"),
            r("St0", "Pu1"),
            "65X",
            X,
        ),
        ("E-23", Wire, v("StL"), v("PuH"), r("St0", "Pu1"), "65X", X),
        ("E-24", Wand, v("StL"), v("St1"), r("St0", "St1"), "StX", X),
        ("E-25", Wor, v("StL"), v("St1"), v("St1"), "St1", L1),
        ("E-26", Wand, v("StH"), v("St0"), v("St0"), "St0", L0),
        ("E-27", Wor, v("StH"), v("St0"), r("St0", "St1"), "StX", X),
        ("E-28", Wire, v("PuL"), v("Pu0"), v("Pu0"), "Pu0", L0),
        ("E-29", Wire, v("Sm0"), v("Sm1"), r("Sm0", "Sm1"), "SmX", X),
        ("E-30", Wire, SVal::HIZ, SVal::HIZ, SVal::HIZ, "HiZ", Z),
    ]
}

/// TC14: test-plan §6.2 の全行 (付録 A の 7 例 + 30 例)。順序を入れ替えても同じ (交換則)。
/// §28.12 (§28.12.1〜§28.12.4 推定)、§6.6 Table 6-2〜6-4、plan §3.2 (D-4)。
#[test]
fn tc14_comb_fixed_examples() {
    let rows = table_6_2();
    assert_eq!(rows.len(), 37);
    for (id, k, a, b, want, pv, l) in rows {
        let got = comb(k, a, b);
        assert_eq!(got, want, "{id}: {k:?} {a:?} + {b:?}");
        assert_eq!(comb(k, b, a), want, "{id} (swapped)");
        assert_eq!(code(got), pv, "{id}: %v");
        assert_eq!(got.to_logic(), l, "{id}: 4-state");
    }
}

/// 付録 A の 7 例 (plan §3.2 の表と同じ。関数名で個別に追えるように)。
#[test]
fn tc14_comb_appendix_a6_pul_plus_pu1() {
    // [要VCS確認 V-113] 暫定: 集合の定義では PuX。
    assert_eq!(comb(WiredKind::Wire, v("PuL"), v("Pu1")), v("PuX"));
}

/// 付録 A の A-7 (D4-b)。
#[test]
fn tc14_comb_appendix_a7_st0pu0_plus_weh() {
    // [要VCS確認 V-114] 暫定: 集合の定義では [St0, Pu0] (値 0)。
    let got = comb(WiredKind::Wire, r("St0", "Pu0"), v("WeH"));
    assert_eq!(got, r("St0", "Pu0"));
    assert_eq!(got.value_kind(), SValue::L0);
}

/// test-plan §6.3: 3 個以上のドライバ (どの順でも同じ。`resolve_strength` で)。
#[test]
fn tc14_three_or_more_drivers() {
    fn all_orders(k: WiredKind, ds: &[SVal], want: SVal) {
        let n = ds.len();
        let mut idx: Vec<usize> = (0..n).collect();
        // ヒープのアルゴリズムで全順列。
        fn permute(i: usize, idx: &mut Vec<usize>, f: &mut dyn FnMut(&[usize])) {
            if i == idx.len() {
                f(idx);
                return;
            }
            for j in i..idx.len() {
                idx.swap(i, j);
                permute(i + 1, idx, f);
                idx.swap(i, j);
            }
        }
        permute(0, &mut idx, &mut |p| {
            let cols: Vec<[SVal; 1]> = p.iter().map(|&i| [ds[i]]).collect();
            let refs: Vec<&[SVal]> = cols.iter().map(|c| &c[..]).collect();
            let mut out = [SVal::HIZ];
            resolve_strength(k, &refs, &mut out);
            assert_eq!(out[0], want, "{k:?} {p:?}");
        });
    }
    use WiredKind::*;
    all_orders(Wire, &[v("St0"), v("St1"), v("Pu1")], v("StX"));
    // (strong0, highz1) の 1 × 3 + pullup → Pu1。1 個が 0 → St0。1 個が x → 65X。
    let od = ds(Strong, HighZ);
    let one = SVal::from_logic(Logic::L1, od);
    let zero = SVal::from_logic(Logic::L0, od);
    let x = SVal::from_logic(Logic::X, od);
    all_orders(Wire, &[one, one, one, SVal::PU1], v("Pu1"));
    all_orders(Wire, &[one, zero, one, SVal::PU1], v("St0"));
    all_orders(Wire, &[one, x, one, SVal::PU1], r("St0", "Pu1"));
    assert_eq!(code(r("St0", "Pu1")), "65X");
    all_orders(Wand, &[v("St0"), v("We1"), v("StX")], v("St0"));
    all_orders(Wor, &[v("St1"), v("We0"), v("StX")], v("St1"));
    // bufif1 (ctl x, data 0) + bufif1 (ctl x, data 1) + pullup → StX [要VCS確認 V-81] 暫定。
    let b0 = gate_bufif(false, true, Logic::L0, Logic::X, DriveStrength::STRONG);
    let b1 = gate_bufif(false, true, Logic::L1, Logic::X, DriveStrength::STRONG);
    assert_eq!(b0, v("StL"));
    assert_eq!(b1, v("StH"));
    all_orders(Wire, &[b0, b1, SVal::PU1], v("StX"));
}

/// 層 2: ドライバが無ければ HiZ、幅は out.len()。
#[test]
fn tc14_resolve_strength_basic() {
    let mut out = [SVal::ST0; 9];
    resolve_strength(WiredKind::Wire, &[], &mut out);
    assert!(out.iter().all(|&x| x == SVal::HIZ));
    let a: Vec<SVal> = SVal::ALL[..9].to_vec();
    let b: Vec<SVal> = SVal::ALL[100..109].to_vec();
    for k in WiredKind::ALL {
        resolve_strength(k, &[&a, &b], &mut out);
        for i in 0..9 {
            assert_eq!(out[i], comb(k, a[i], b[i]));
        }
        resolve_strength(k, &[&a], &mut out);
        assert_eq!(&out[..], &a[..]);
    }
}

/// 層 2: 幅の違うドライバは panic。
#[test]
#[should_panic(expected = "width mismatch")]
fn tc14_resolve_strength_width_mismatch() {
    let a = [SVal::ST0; 3];
    let mut out = [SVal::HIZ; 4];
    resolve_strength(WiredKind::Wire, &[&a], &mut out);
}

// ===========================================================================
// M2-TC16 強度の減衰 (§28.13、§28.14 Table 28-8)
// ===========================================================================

/// TC16: 全 120 値の両端に表を適用 (記憶)。resistive は暫定 [要VCS確認 V-86]。
#[test]
fn tc16_reduce_all_120() {
    // 強度の番号 → 減衰後の番号。
    let nonres = |s: u8| if s == 7 { 6 } else { s };
    let res = |s: u8| match s {
        7 | 6 => 5, // supply/strong → pull
        5 => 3,     // pull → weak
        4 | 3 => 2, // large/weak → medium
        2 | 1 => 1, // medium/small → small
        _ => 0,     // highz → highz
    };
    let apply = |p: u8, f: &dyn Fn(u8) -> u8| -> u8 {
        if p < 7 {
            7 - f(7 - p)
        } else if p > 7 {
            7 + f(p - 7)
        } else {
            7
        }
    };
    for x in SVal::ALL {
        let n = reduce_nonresistive(x);
        assert_eq!(
            (n.lo(), n.hi()),
            (apply(x.lo(), &nonres), apply(x.hi(), &nonres)),
            "{x:?}"
        );
        let r_ = reduce_resistive(x);
        assert_eq!(
            (r_.lo(), r_.hi()),
            (apply(x.lo(), &res), apply(x.hi(), &res)),
            "{x:?}"
        );
        // 減衰は値の成分を変えない。
        assert_eq!(n.value_kind(), x.value_kind());
        assert_eq!(r_.value_kind(), x.value_kind());
    }
}

/// TC16: 固定の例。
#[test]
fn tc16_reduce_fixed() {
    assert_eq!(reduce_resistive(v("StX")), v("PuX"));
    assert_eq!(reduce_resistive(v("StL")), v("PuL"));
    let got = reduce_resistive(r("Su0", "We1"));
    assert_eq!(got, r("Pu0", "Me1"));
    assert_eq!(code(got), "52X");
    assert_eq!(reduce_nonresistive(v("SuX")), v("StX"));
    assert_eq!(reduce_nonresistive(v("Su1")), v("St1"));
    let table: [(&str, &str, &str); 8] = [
        ("Su1", "St1", "Pu1"),
        ("St1", "St1", "Pu1"),
        ("Pu1", "Pu1", "We1"),
        ("La1", "La1", "Me1"),
        ("We1", "We1", "Me1"),
        ("Me1", "Me1", "Sm1"),
        ("Sm1", "Sm1", "Sm1"),
        ("HiZ", "HiZ", "HiZ"),
    ];
    for (i, n, rr) in table {
        assert_eq!(reduce_nonresistive(v(i)), v(n), "{i}");
        assert_eq!(reduce_resistive(v(i)), v(rr), "{i}");
    }
}

// ===========================================================================
// M2-TC17 ゲートの真理値 (§28.4〜§28.9)
// ===========================================================================

/// 期待の n 入力ゲート (Table 28-3、記憶): z は x。
fn expected_nary(f: GateFn, ins: &[Logic]) -> Logic {
    let known: Vec<Option<bool>> = ins.iter().map(|l| l.to_bool()).collect();
    let base = match f {
        GateFn::And | GateFn::Nand => {
            if known.contains(&Some(false)) {
                Some(false)
            } else if known.iter().all(|k| *k == Some(true)) {
                Some(true)
            } else {
                None
            }
        }
        GateFn::Or | GateFn::Nor => {
            if known.contains(&Some(true)) {
                Some(true)
            } else if known.iter().all(|k| *k == Some(false)) {
                Some(false)
            } else {
                None
            }
        }
        GateFn::Xor | GateFn::Xnor => {
            if known.iter().any(|k| k.is_none()) {
                None
            } else {
                Some(known.iter().filter(|k| **k == Some(true)).count() % 2 == 1)
            }
        }
    };
    let inv = matches!(f, GateFn::Nand | GateFn::Nor | GateFn::Xnor);
    match base {
        None => Logic::X,
        Some(b) => Logic::from(b ^ inv),
    }
}

/// TC17-1: gate_nary の入力 2 個・3 個の 4^n 通り全件 (Table 28-3)。
#[test]
fn tc17_gate_nary_exhaustive() {
    for f in GateFn::ALL {
        for a in Logic::ALL {
            for b in Logic::ALL {
                assert_eq!(
                    gate_nary(f, &[a, b]),
                    expected_nary(f, &[a, b]),
                    "{f:?} {a:?} {b:?}"
                );
                for c in Logic::ALL {
                    let got = gate_nary(f, &[a, b, c]);
                    assert_eq!(got, expected_nary(f, &[a, b, c]), "{f:?} {a:?} {b:?} {c:?}");
                    assert_ne!(got, Logic::Z);
                }
            }
        }
    }
    use GateFn::*;
    use Logic::*;
    assert_eq!(gate_nary(And, &[L0, Z]), L0);
    assert_eq!(gate_nary(And, &[L1, Z]), X);
    assert_eq!(gate_nary(Or, &[L1, X]), L1);
    assert_eq!(gate_nary(Xor, &[L1, Z]), X);
    assert_eq!(gate_nary(Nand, &[L0, X]), L1);
    assert_eq!(gate_nary(Xnor, &[Z, Z]), X);
}

/// TC17-2: gate_buf (Table 28-4)。
#[test]
fn tc17_gate_buf() {
    use Logic::*;
    let buf = [(L0, L0), (L1, L1), (X, X), (Z, X)];
    let not = [(L0, L1), (L1, L0), (X, X), (Z, X)];
    for (i, o) in buf {
        assert_eq!(gate_buf(false, i), o);
    }
    for (i, o) in not {
        assert_eq!(gate_buf(true, i), o);
    }
}

/// TC17-3: gate_bufif の (strong0, strong1) の表 (Table 28-5、記憶)。
#[test]
fn tc17_gate_bufif_table() {
    use Logic::*;
    let ctls = [L0, L1, X, Z];
    // (inv, data, [ctl=0, ctl=1, ctl=x, ctl=z]) for bufif1 / notif1。
    let rows: [(bool, Logic, [&str; 4]); 6] = [
        (false, L0, ["HiZ", "St0", "StL", "StL"]),
        (false, L1, ["HiZ", "St1", "StH", "StH"]),
        (false, X, ["HiZ", "StX", "StX", "StX"]),
        (false, Z, ["HiZ", "StX", "StX", "StX"]),
        (true, L0, ["HiZ", "St1", "StH", "StH"]),
        (true, L1, ["HiZ", "St0", "StL", "StL"]),
    ];
    let st = DriveStrength::STRONG;
    for (inv, data, want) in rows {
        for (i, ctl) in ctls.iter().enumerate() {
            // bufif1 / notif1。
            assert_eq!(
                code(gate_bufif(inv, true, data, *ctl, st)),
                want[i],
                "{inv} {data:?} {ctl:?}"
            );
            // bufif0 / notif0: ctl の 0 と 1 を入れ替え。
            let ctl0 = match ctl {
                L0 => L1,
                L1 => L0,
                o => *o,
            };
            assert_eq!(code(gate_bufif(inv, false, data, ctl0, st)), want[i]);
        }
    }
    // notif1 の data x/z。
    for data in [X, Z] {
        assert_eq!(code(gate_bufif(true, true, data, L1, st)), "StX");
        assert_eq!(code(gate_bufif(true, true, data, X, st)), "StX");
    }
    // 強度の指定付き: bufif1 (pull0, weak1)。
    let pw = ds(Pull, Weak);
    assert_eq!(code(gate_bufif(false, true, L1, X, pw)), "WeH");
    assert_eq!(code(gate_bufif(false, true, L0, X, pw)), "PuL");
}

/// TC17-3: gate_bufif の 4 × 4 × 4 種類の全件を定義 (plan §3.6) と照合。
#[test]
fn tc17_gate_bufif_exhaustive() {
    for inv in [false, true] {
        for ctl_high in [false, true] {
            for data in Logic::ALL {
                for ctl in Logic::ALL {
                    for s0 in Strength::DRIVE {
                        for s1 in Strength::DRIVE {
                            let d = ds(s0, s1);
                            let on = SVal::from_logic(gate_buf(inv, data), d);
                            let want = match ctl.to_bool() {
                                Some(c) if c == ctl_high => on,
                                Some(_) => SVal::HIZ,
                                None => on.hull(SVal::HIZ),
                            };
                            assert_eq!(gate_bufif(inv, ctl_high, data, ctl, d), want);
                        }
                    }
                }
            }
        }
    }
}

/// TC17-4: gate_mos (Table 28-6、記憶。制御 x は暫定、V-87 と同じ考え)。
#[test]
fn tc17_gate_mos_fixed() {
    use Logic::*;
    // (pmos?, resistive, data, ctl, 期待)
    let rows: [(bool, bool, SVal, Logic, &str); 14] = [
        (false, false, v("Su1"), L1, "St1"),
        (false, false, v("Pu1"), L1, "Pu1"),
        (false, false, v("St0"), L0, "HiZ"),
        (false, false, v("St1"), X, "StH"),
        (false, false, v("StX"), Z, "StX"),
        (false, true, v("St0"), L1, "Pu0"),
        (false, true, v("Pu1"), L1, "We1"),
        (false, true, v("We0"), L1, "Me0"),
        (false, true, v("Pu1"), X, "WeH"),
        (true, false, v("St1"), L0, "St1"),
        (true, false, v("St1"), L1, "HiZ"),
        (true, true, v("Su0"), L0, "Pu0"),
        (false, false, SVal::HIZ, L1, "HiZ"),
        (false, false, v("StL"), L1, "StL"),
    ];
    for (pmos, res, data, ctl, want) in rows {
        assert_eq!(
            code(gate_mos(!pmos, res, data, ctl)),
            want,
            "{pmos} {res} {data:?} {ctl:?}"
        );
    }
}

/// TC17-4: gate_mos の全入力を定義と照合。
#[test]
fn tc17_gate_mos_exhaustive() {
    for ctl_high in [false, true] {
        for res in [false, true] {
            for data in SVal::ALL {
                for ctl in Logic::ALL {
                    let pass = if res {
                        reduce_resistive(data)
                    } else {
                        reduce_nonresistive(data)
                    };
                    let want = match ctl.to_bool() {
                        Some(c) if c == ctl_high => pass,
                        Some(_) => SVal::HIZ,
                        None => pass.hull(SVal::HIZ),
                    };
                    assert_eq!(gate_mos(ctl_high, res, data, ctl), want);
                }
            }
        }
    }
}

/// TC17-5: gate_cmos (§28.9)。
#[test]
fn tc17_gate_cmos() {
    use Logic::*;
    let d = v("St1");
    let rows: [(Logic, Logic, &str); 7] = [
        (L1, L0, "St1"),
        (L0, L1, "HiZ"),
        (L1, L1, "St1"),
        (L0, L0, "St1"),
        (X, L1, "StH"),
        (X, L0, "St1"),
        (X, X, "StH"),
    ];
    for (n, p, want) in rows {
        assert_eq!(code(gate_cmos(false, d, n, p)), want, "{n:?} {p:?}");
    }
    assert_eq!(code(gate_cmos(true, d, L1, L0)), "Pu1");
    for data in SVal::ALL {
        for n in Logic::ALL {
            for p in Logic::ALL {
                for res in [false, true] {
                    assert_eq!(
                        gate_cmos(res, data, n, p),
                        comb(
                            WiredKind::Wire,
                            gate_mos(true, res, data, n),
                            gate_mos(false, res, data, p)
                        )
                    );
                }
            }
        }
    }
}

// ===========================================================================
// M2-TC19 %v の書式 (§21.2.1.5、Table 21-4〜21-6。暫定 [要VCS確認 V-80])
// ===========================================================================

/// TC19: test-plan §6.4 の規則と固定の例。
#[test]
fn tc19_format_strength_fixed() {
    let cases: [(SVal, &str); 13] = [
        (SVal::HIZ, "HiZ"),
        (v("Sm0"), "Sm0"),
        (v("Me1"), "Me1"),
        (r("La0", "La1"), "LaX"),
        (r("Su0", "HiZ"), "SuL"),
        (r("HiZ", "Sm1"), "SmH"),
        (r("St0", "We0"), "630"),
        (r("We1", "St1"), "631"), // Q-8 の暫定 (強い方が先)
        (r("Su0", "Su1"), "SuX"),
        (v("St0"), "St0"),
        (v("Pu1"), "Pu1"),
        (v("StL"), "StL"),
        (v("PuH"), "PuH"),
    ];
    for (x, want) in cases {
        assert_eq!(code(x), want, "{x:?}");
        assert_eq!(std::str::from_utf8(&strength_code(x)).unwrap(), want);
    }
    // §6.2 の表の右端の列は tc14_comb_fixed_examples で検査する。
    let mut s = String::from("a ");
    format_strength(SVal::ST1, &mut s);
    assert_eq!(s, "a St1"); // 追記する。
}

/// TC19: 全 120 値で §6.4 の規則 (3 文字、ASCII)。
#[test]
fn tc19_format_strength_all_rules() {
    let ab = |s: u8| Strength::from_u8(s).unwrap().abbrev();
    for x in SVal::ALL {
        let ls = x.lo_strength().to_u8();
        let hs = x.hi_strength().to_u8();
        let want = match x.value_kind() {
            SValue::Z => "HiZ".to_string(),
            SValue::L => format!("{}L", ab(ls)),
            SValue::H => format!("{}H", ab(hs)),
            k => {
                let c = match k {
                    SValue::L0 => '0',
                    SValue::L1 => '1',
                    _ => 'X',
                };
                if ls == hs {
                    format!("{}{c}", ab(ls))
                } else {
                    // 0/1 は強い方が先、X は 0 側・1 側の順 (Q-8)
                    let (a, b) = if c == '1' { (hs, ls) } else { (ls, hs) };
                    format!("{a}{b}{c}")
                }
            }
        };
        assert_eq!(code(x), want, "{x:?}");
        assert_eq!(code(x).len(), 3);
    }
}

/// Table 21-5 (記憶) の略記。
#[test]
fn tc19_abbrev() {
    use Strength::*;
    let t = [
        (Supply, "Su"),
        (Strong, "St"),
        (Pull, "Pu"),
        (Large, "La"),
        (Weak, "We"),
        (Medium, "Me"),
        (Small, "Sm"),
        (HighZ, "Hi"),
    ];
    for (s, a) in t {
        assert_eq!(s.abbrev(), a);
    }
}
