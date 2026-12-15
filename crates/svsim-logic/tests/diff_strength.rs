//! M2-T2: 強度付きの値の差分テスト (plan (M2) §3.8、test-plan M2-TC20)。
//!
//! 本体 `svsim_logic::strength` / `svsim_logic::ops::resolve` の公開 API と、参照モデル
//! `svsim_logic_ref::strength` (「取りうる値の集合」の定義の総当たり、表を使わない) を比べる。
//!
//! | 対象 | 件数 |
//! |---|---|
//! | `comb` (§28.12) | 3 種 × 120 × 120 の全件 |
//! | 交換則・結合則 (plan §3.2 の 3) | 3 種 × 120^2 / 120^3 の全件 |
//! | `from_logic` (§28.11) | 4 × 25 の全件 |
//! | `value_kind` / `to_logic` / `hull` / `point` | 120 / 120 / 120 × 120 / 2 × 8 の全件 |
//! | `reduce_*` (§28.13、§28.14) | 120 × 2 の全件 |
//! | `gate_*` (§28.4〜§28.9) | 入力の全件 (n 入力は n = 1..=4) |
//! | `resolve_strength` (層 2) | 幅 1/7/8/9/63/64/65/128/1000 × ドライバ 0〜6 × 3 種のランダム |
//! | `resolve4` / `pull_z` (層 2)、`*_l64` (層 1) (§6.6 Table 6-2〜6-6) | 同上のランダム |
//! | `format_strength` (§21.2.1.5) | 120 の全件 (補助) |
//! | 付録 A の 7 例 | 固定 |
//!
//! 食い違いは件数と最初の数件を出して失敗させる (表で許すことはしない)。

mod common;

use common::{SplitMix64, logic_to_ref};
use svsim_logic::ops::resolve::{
    pull_z, pull_z_l64, resolve4, wand_l64, wire_l64, wired_l64, wor_l64,
};
use svsim_logic::strength::{
    DriveStrength, GateFn, SVal, SValue, Strength, WiredKind, comb, format_strength, gate_buf,
    gate_bufif, gate_cmos, gate_mos, gate_nary, reduce_nonresistive, reduce_resistive,
    resolve_strength,
};
use svsim_logic::{L64, Logic, LogicVec};
use svsim_logic_ref as r;
use svsim_logic_ref::{RefGateFn, RefLogic, RefSVal, RefSValue, RefStrength, RefWired};

// ===========================================================================
// 変換
// ===========================================================================

fn to_body(v: RefSVal) -> SVal {
    SVal::new(v.plan_lo(), v.plan_hi())
}

fn to_ref(v: SVal) -> RefSVal {
    RefSVal::from_plan(v.lo(), v.hi())
}

fn kind_to_ref(k: WiredKind) -> RefWired {
    match k {
        WiredKind::Wire => RefWired::Wire,
        WiredKind::Wand => RefWired::Wand,
        WiredKind::Wor => RefWired::Wor,
    }
}

fn strength_to_ref(s: Strength) -> RefStrength {
    RefStrength::from_level(i8::try_from(s.to_u8()).unwrap())
}

fn svalue_to_ref(v: SValue) -> RefSValue {
    match v {
        SValue::L0 => RefSValue::Zero,
        SValue::L1 => RefSValue::One,
        SValue::X => RefSValue::X,
        SValue::Z => RefSValue::Z,
        SValue::L => RefSValue::L,
        SValue::H => RefSValue::H,
    }
}

fn gate_to_ref(f: GateFn) -> RefGateFn {
    match f {
        GateFn::And => RefGateFn::And,
        GateFn::Nand => RefGateFn::Nand,
        GateFn::Or => RefGateFn::Or,
        GateFn::Nor => RefGateFn::Nor,
        GateFn::Xor => RefGateFn::Xor,
        GateFn::Xnor => RefGateFn::Xnor,
    }
}

fn fmt(v: RefSVal) -> String {
    r::format_strength(v)
}

/// 食い違いを集める。最後に [`Mismatches::finish`] で件数を出して、0 でなければ失敗する。
struct Mismatches {
    name: &'static str,
    total: u64,
    bad: u64,
    examples: Vec<String>,
}

impl Mismatches {
    fn new(name: &'static str) -> Self {
        Mismatches {
            name,
            total: 0,
            bad: 0,
            examples: Vec::new(),
        }
    }

    fn check<T: PartialEq + std::fmt::Debug>(
        &mut self,
        got: T,
        want: T,
        ctx: impl FnOnce() -> String,
    ) {
        self.total += 1;
        if got != want {
            self.bad += 1;
            if self.examples.len() < 20 {
                self.examples
                    .push(format!("{}: body {got:?} != ref {want:?}", ctx()));
            }
        }
    }

    fn finish(self) {
        eprintln!(
            "[diff_strength] {}: {} cases, {} match, {} mismatch",
            self.name,
            self.total,
            self.total - self.bad,
            self.bad
        );
        assert!(
            self.bad == 0,
            "{}: {} of {} cases differ:\n{}",
            self.name,
            self.bad,
            self.total,
            self.examples.join("\n")
        );
    }
}

/// 本体の `SVal::ALL` の添字 (表の検査用)。
fn body_index(v: SVal) -> usize {
    SVal::ALL.iter().position(|&x| x == v).unwrap()
}

// ===========================================================================
// 値の表現 (§28.11、plan §3.1)
// ===========================================================================

#[test]
fn tc20_sval_representation() {
    let mut m = Mismatches::new("SVal::ALL / lo / hi");
    let ref_all = RefSVal::all();
    m.check(SVal::ALL.len(), ref_all.len(), || "len".into());
    for (i, (&b, &rv)) in SVal::ALL.iter().zip(&ref_all).enumerate() {
        m.check(to_ref(b), rv, || format!("ALL[{i}]"));
        m.check(to_body(rv), b, || format!("roundtrip ALL[{i}]"));
    }
    m.check(to_ref(SVal::HIZ), RefSVal::HIZ, || "HIZ".into());
    m.finish();

    let mut m = Mismatches::new("SVal::point (§28.11)");
    for v in [false, true] {
        for s in Strength::ALL {
            m.check(
                to_ref(SVal::point(v, s)),
                RefSVal::point(v, strength_to_ref(s)),
                || format!("point({v}, {s:?})"),
            );
        }
    }
    m.finish();

    let mut m = Mismatches::new("value_kind / to_logic (Table 21-4)");
    for &b in &SVal::ALL {
        let rv = to_ref(b);
        m.check(svalue_to_ref(b.value_kind()), rv.value_kind(), || fmt(rv));
        m.check(logic_to_ref(b.to_logic()), rv.to_logic(), || fmt(rv));
    }
    m.finish();

    let mut m = Mismatches::new("hull");
    for &a in &SVal::ALL {
        for &b in &SVal::ALL {
            m.check(to_ref(a.hull(b)), to_ref(a).hull(to_ref(b)), || {
                format!("{} hull {}", fmt(to_ref(a)), fmt(to_ref(b)))
            });
        }
    }
    m.finish();
}

#[test]
fn tc20_from_logic_all() {
    // §28.11: 4 値 × 駆動強度 25 通り (s0, s1 ∈ {supply, strong, pull, weak, highz})。
    let mut m = Mismatches::new("from_logic 4 x 25");
    for v in Logic::ALL {
        for s0 in Strength::DRIVE {
            for s1 in Strength::DRIVE {
                let got = SVal::from_logic(v, DriveStrength::new(s0, s1));
                let want = r::from_logic(logic_to_ref(v), strength_to_ref(s0), strength_to_ref(s1));
                m.check(to_ref(got), want, || format!("{v:?} ({s0:?}, {s1:?})"));
            }
        }
    }
    assert_eq!(m.total, 100);
    m.finish();
}

// ===========================================================================
// 組み合わせ (§28.12、plan §3.2、D-4)
// ===========================================================================

#[test]
fn tc20_comb_all_pairs() {
    let mut m = Mismatches::new("comb 3 x 120 x 120");
    for k in WiredKind::ALL {
        let rk = kind_to_ref(k);
        for &a in &SVal::ALL {
            for &b in &SVal::ALL {
                let want = r::comb(rk, to_ref(a), to_ref(b));
                m.check(to_ref(comb(k, a, b)), want, || {
                    format!("{k:?} {} + {}", fmt(to_ref(a)), fmt(to_ref(b)))
                });
            }
        }
    }
    assert_eq!(m.total, 3 * 120 * 120);
    m.finish();
}

#[test]
fn tc20_comb_commutative_associative_all_triples() {
    // plan §3.2 の 3: 交換則 (120^2) と結合則 (120^3) を、本体の `comb` で全件確かめる。
    // 本体の `comb` は上のテストで参照モデルと全件一致を確かめるので、参照モデルについても同じ結論になる。
    // 本体の `comb` を 120 × 120 の表に写してから引く (debug ビルドでも数秒で終わるように)。
    let mut comm = Mismatches::new("comb commutativity (all pairs)");
    let mut assoc = Mismatches::new("comb associativity (all triples)");
    for k in WiredKind::ALL {
        let mut t = vec![[0u8; 120]; 120];
        for (i, &a) in SVal::ALL.iter().enumerate() {
            for (j, &b) in SVal::ALL.iter().enumerate() {
                t[i][j] = u8::try_from(body_index(comb(k, a, b))).unwrap();
            }
        }
        for (i, row) in t.iter().enumerate() {
            for (j, &ij) in row.iter().enumerate() {
                comm.check(ij, t[j][i], || format!("{k:?} ({i}, {j})"));
            }
        }
        for (i, row) in t.iter().enumerate() {
            for (j, &ij) in row.iter().enumerate() {
                let ij = usize::from(ij);
                for (l, &jl) in t[j].iter().enumerate() {
                    assoc.check(t[ij][l], t[i][usize::from(jl)], || {
                        format!("{k:?} ({i}, {j}, {l})")
                    });
                }
            }
        }
    }
    comm.finish();
    assoc.finish();
}

/// plan 付録 A の 7 例 (A-6 は [要VCS確認 V-113]、A-7 は [要VCS確認 V-114])。
#[test]
fn tc20_appendix_a() {
    let p = r::parse_strength;
    let rows: [(&str, WiredKind, &str, &str, &str); 7] = [
        ("A-1", WiredKind::Wire, "StX", "Pu1", "StX"),
        ("A-2", WiredKind::Wire, "StL", "Pu1", "65X"),
        ("A-3", WiredKind::Wire, "StL", "StH", "StX"),
        ("A-4", WiredKind::Wire, "PuL", "WeH", "53X"),
        ("A-5", WiredKind::Wand, "St0", "StX", "St0"),
        ("A-6", WiredKind::Wire, "PuL", "Pu1", "PuX"),
        ("A-7", WiredKind::Wire, "650", "WeH", "650"),
    ];
    let mut m = Mismatches::new("appendix A");
    for (id, k, a, b, want) in rows {
        let (ra, rb) = (p(a), p(b));
        // 本体と参照モデルの両方が付録 A の値。
        m.check(
            fmt(to_ref(comb(k, to_body(ra), to_body(rb)))),
            want.to_string(),
            || format!("{id} body"),
        );
        m.check(
            fmt(to_ref(comb(k, to_body(rb), to_body(ra)))),
            want.to_string(),
            || format!("{id} body (swapped)"),
        );
        m.check(
            fmt(r::comb(kind_to_ref(k), ra, rb)),
            want.to_string(),
            || format!("{id} ref"),
        );
    }
    m.finish();
}

// ===========================================================================
// 減衰 (§28.13、§28.14 Table 28-8)
// ===========================================================================

#[test]
fn tc20_reduce_all() {
    let mut m = Mismatches::new("reduce_* 120 x 2");
    for &v in &SVal::ALL {
        let rv = to_ref(v);
        m.check(
            to_ref(reduce_nonresistive(v)),
            r::reduce_nonresistive(rv),
            || format!("nonresistive {}", fmt(rv)),
        );
        m.check(to_ref(reduce_resistive(v)), r::reduce_resistive(rv), || {
            format!("resistive {}", fmt(rv))
        });
    }
    m.finish();
}

// ===========================================================================
// ゲート (§28.4〜§28.9)
// ===========================================================================

#[test]
fn tc20_gates_all_inputs() {
    // n 入力ゲート (Table 28-3): n = 1..=4 の 4^n 通り。
    let mut m = Mismatches::new("gate_nary (n = 1..=4)");
    for f in GateFn::ALL {
        for n in 1..=4u32 {
            for code in 0..4usize.pow(n) {
                let inputs: Vec<Logic> =
                    (0..n).map(|i| Logic::ALL[(code >> (2 * i)) & 3]).collect();
                let rin: Vec<RefLogic> = inputs.iter().map(|&x| logic_to_ref(x)).collect();
                m.check(
                    logic_to_ref(gate_nary(f, &inputs)),
                    r::gate_nary(gate_to_ref(f), &rin),
                    || format!("{f:?} {inputs:?}"),
                );
            }
        }
    }
    m.finish();

    // buf/not (Table 28-4)。
    let mut m = Mismatches::new("gate_buf");
    for inv in [false, true] {
        for a in Logic::ALL {
            m.check(
                logic_to_ref(gate_buf(inv, a)),
                r::gate_buf(inv, logic_to_ref(a)),
                || format!("inv={inv} {a:?}"),
            );
        }
    }
    m.finish();

    // bufif/notif (Table 28-5): 2 × 2 × 4 × 4 × 25。
    let mut m = Mismatches::new("gate_bufif");
    for inv in [false, true] {
        for ctl_high in [false, true] {
            for data in Logic::ALL {
                for ctl in Logic::ALL {
                    for s0 in Strength::DRIVE {
                        for s1 in Strength::DRIVE {
                            let got =
                                gate_bufif(inv, ctl_high, data, ctl, DriveStrength::new(s0, s1));
                            let want = r::gate_bufif(
                                inv,
                                ctl_high,
                                logic_to_ref(data),
                                logic_to_ref(ctl),
                                strength_to_ref(s0),
                                strength_to_ref(s1),
                            );
                            m.check(to_ref(got), want, || {
                                format!(
                                    "inv={inv} high={ctl_high} {data:?} {ctl:?} ({s0:?}, {s1:?})"
                                )
                            });
                        }
                    }
                }
            }
        }
    }
    m.finish();

    // MOS (Table 28-6): 2 × 2 × 120 × 4。
    let mut m = Mismatches::new("gate_mos");
    for ctl_high in [false, true] {
        for resistive in [false, true] {
            for &data in &SVal::ALL {
                for ctl in Logic::ALL {
                    let want = r::gate_mos(ctl_high, resistive, to_ref(data), logic_to_ref(ctl));
                    m.check(
                        to_ref(gate_mos(ctl_high, resistive, data, ctl)),
                        want,
                        || {
                            format!(
                                "high={ctl_high} r={resistive} {} {ctl:?}",
                                fmt(to_ref(data))
                            )
                        },
                    );
                }
            }
        }
    }
    m.finish();

    // cmos (§28.9): 2 × 120 × 4 × 4。
    let mut m = Mismatches::new("gate_cmos");
    for resistive in [false, true] {
        for &data in &SVal::ALL {
            for nctl in Logic::ALL {
                for pctl in Logic::ALL {
                    let want = r::gate_cmos(
                        resistive,
                        to_ref(data),
                        logic_to_ref(nctl),
                        logic_to_ref(pctl),
                    );
                    m.check(to_ref(gate_cmos(resistive, data, nctl, pctl)), want, || {
                        format!("r={resistive} {} {nctl:?} {pctl:?}", fmt(to_ref(data)))
                    });
                }
            }
        }
    }
    m.finish();
}

// ===========================================================================
// 層 2 の解決 (§28.12、§6.6)
// ===========================================================================

/// 強度の面は 1 ビット 1 バイトで 8 ビット/ワード、4 値の面は 64 ビット/ワード。両方の境界を入れる。
const WIDTHS: [usize; 9] = [1, 7, 8, 9, 63, 64, 65, 128, 1000];

/// ランダムな強度付きの値。半分は点 (HiZ を含む)、残りは 120 通りから一様。
fn random_sval(rng: &mut SplitMix64) -> SVal {
    let r = rng.next_u64();
    if r.is_multiple_of(2) {
        let pos = u8::try_from((r >> 8) % 15).unwrap();
        SVal::new(pos, pos)
    } else {
        SVal::ALL[usize::try_from((r >> 8) % 120).unwrap()]
    }
}

#[test]
fn tc20_resolve_strength_random() {
    let mut m = Mismatches::new("resolve_strength (random)");
    let mut rng = SplitMix64(0x5354_5245_4e47_5448);
    for k in WiredKind::ALL {
        for &w in &WIDTHS {
            for n in 0..=6usize {
                for _rep in 0..8 {
                    let drivers: Vec<Vec<SVal>> = (0..n)
                        .map(|_| (0..w).map(|_| random_sval(&mut rng)).collect())
                        .collect();
                    let views: Vec<&[SVal]> = drivers.iter().map(Vec::as_slice).collect();
                    let mut out = vec![SVal::ST0; w];
                    resolve_strength(k, &views, &mut out);
                    let rdrv: Vec<Vec<RefSVal>> = drivers
                        .iter()
                        .map(|d| d.iter().map(|&v| to_ref(v)).collect())
                        .collect();
                    let want = r::resolve_bits(kind_to_ref(k), &rdrv, w);
                    for i in 0..w {
                        m.check(to_ref(out[i]), want[i], || {
                            let ins: Vec<String> =
                                drivers.iter().map(|d| fmt(to_ref(d[i]))).collect();
                            format!("{k:?} w={w} bit {i}: {ins:?}")
                        });
                    }
                }
            }
        }
    }
    m.finish();
}

/// ランダムな 4 値のベクタ (各ビット 0/1/x/z、z を多めに)。
fn random_logic_vec(rng: &mut SplitMix64, w: usize) -> LogicVec {
    let mut v = LogicVec::zero(u32::try_from(w).unwrap());
    for i in 0..w {
        let b = match rng.next_u64() % 8 {
            0..=2 => Logic::L0,
            3..=5 => Logic::L1,
            6 => Logic::X,
            _ => Logic::Z,
        };
        v.set_bit(u32::try_from(i).unwrap(), b);
    }
    v
}

#[test]
fn tc20_resolve4_and_pull_z_random() {
    // §6.6 Table 6-2〜6-6。参照は「strong で強度付きにして解き、4 値に戻す」(plan §3.4 の等価性の定義)。
    let mut m4 = Mismatches::new("resolve4 (random)");
    let mut mp = Mismatches::new("pull_z after resolve4(Wire) (random)");
    let mut rng = SplitMix64(0x5245_534f_4c56_4534);
    for k in WiredKind::ALL {
        for &w in &WIDTHS {
            for n in 0..=6usize {
                for _rep in 0..8 {
                    let drivers: Vec<LogicVec> =
                        (0..n).map(|_| random_logic_vec(&mut rng, w)).collect();
                    let views: Vec<_> = drivers.iter().map(LogicVec::as_ref).collect();
                    let mut out = LogicVec::zero(u32::try_from(w).unwrap());
                    resolve4(k, &views, out.as_mut());
                    let mut pulled = [out.clone(), out.clone()];
                    for (to, pv) in [false, true].into_iter().zip(pulled.iter_mut()) {
                        pull_z(pv.as_mut(), to);
                    }
                    for i in 0..w {
                        let bit = u32::try_from(i).unwrap();
                        let rin: Vec<RefLogic> =
                            drivers.iter().map(|d| logic_to_ref(d.bit(bit))).collect();
                        m4.check(
                            logic_to_ref(out.bit(bit)),
                            r::resolve_logic(kind_to_ref(k), &rin),
                            || format!("{k:?} w={w} bit {i}: {rin:?}"),
                        );
                        if k == WiredKind::Wire {
                            for (to, pv) in [false, true].into_iter().zip(&pulled) {
                                mp.check(
                                    logic_to_ref(pv.bit(bit)),
                                    r::resolve_logic_pull(&rin, to),
                                    || format!("tri{} w={w} bit {i}: {rin:?}", u8::from(to)),
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    m4.finish();
    mp.finish();
}

#[test]
fn tc20_resolve_l64_random() {
    // 層 1 (L64、幅 ≤ 64): wire/wand/wor/wired/pull_z。
    let mut m = Mismatches::new("*_l64 (random)");
    let mut rng = SplitMix64(0x4c36_345f_5245_534f);
    for &w in &[1usize, 7, 8, 9, 63, 64] {
        for _rep in 0..64 {
            let a = random_logic_vec(&mut rng, w);
            let b = random_logic_vec(&mut rng, w);
            let (la, lb) = (L64::load(a.as_ref()), L64::load(b.as_ref()));
            for k in WiredKind::ALL {
                let direct = match k {
                    WiredKind::Wire => wire_l64(la, lb),
                    WiredKind::Wand => wand_l64(la, lb),
                    WiredKind::Wor => wor_l64(la, lb),
                };
                let generic = wired_l64(k, la, lb);
                for i in 0..w {
                    let bit = u32::try_from(i).unwrap();
                    let rin = [logic_to_ref(a.bit(bit)), logic_to_ref(b.bit(bit))];
                    let want = r::resolve_logic(kind_to_ref(k), &rin);
                    m.check(logic_to_ref(direct.bit(bit)), want, || {
                        format!("{k:?}_l64 w={w} bit {i}: {rin:?}")
                    });
                    m.check(logic_to_ref(generic.bit(bit)), want, || {
                        format!("wired_l64 {k:?} w={w} bit {i}: {rin:?}")
                    });
                }
            }
            for to in [false, true] {
                let got = pull_z_l64(la, to);
                for i in 0..w {
                    let bit = u32::try_from(i).unwrap();
                    let rin = [logic_to_ref(a.bit(bit))];
                    m.check(
                        logic_to_ref(got.bit(bit)),
                        r::resolve_logic_pull(&rin, to),
                        || format!("pull_z_l64 to={to} w={w} bit {i}: {rin:?}"),
                    );
                }
            }
        }
    }
    m.finish();
}

// ===========================================================================
// `%v` の書式 (§21.2.1.5、補助)
// ===========================================================================

#[test]
fn tc20_format_strength_all() {
    let mut m = Mismatches::new("format_strength 120");
    for &v in &SVal::ALL {
        let mut s = String::new();
        format_strength(v, &mut s);
        m.check(s, fmt(to_ref(v)), || format!("{v:?}"));
    }
    m.finish();
}
