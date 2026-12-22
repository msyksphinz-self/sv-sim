//! スイッチ網の参照モデル (`svsim_logic_ref::switch_net`) のテスト。タスク M2-T11b-ref。
//!
//! - 固定の網: plan (M2) v1.10 §4.9.7 の表と、§13.3 の W-13〜W-42 のうち網だけで値が決まるもの
//!   (期待値は計画の値をそのまま書いた)。W-35〜W-38・W-41 は回路の評価の順序 (§4.9.5) の項目なので入れない。
//! - 乱数の網: 性質の総当たり (方法 1) と単純な経路の列挙 (方法 2) の一致、縮めたネットとの一致 (W-31、E-1)、
//!   検査器が正しい答えを通し、1 節点を変えた答えを拒否すること。
//!
//! 件数の多い版は `cargo test --release -p svsim-logic-ref --test switch_net -- --ignored`。

use svsim_logic_ref::RefLogic::{self, One as L1, X as LX, Z as LZ, Zero as L0};
use svsim_logic_ref::RefSwitchKind::{self, *};
use svsim_logic_ref::RefWired::{self, Wand, Wire, Wor};
use svsim_logic_ref::{
    RefNetNode, RefSVal, RefSwitch, check_all_solutions, explain_solution, format_strength,
    list_path_solutions, parse_strength, settle_network, settle_network_detail, solve_by_merging,
    solve_network_properties, solve_network_worlds, verify_solution,
};

// ---- 網の書き方 ----

fn node(own: &str) -> RefNetNode {
    wired(Wire, own)
}

fn wired(kind: RefWired, own: &str) -> RefNetNode {
    RefNetNode::new(kind, parse_strength(own))
}

/// 駆動の無い `trireg` (`Me1` のように容量と保持の値で書く)。
fn cap(charge: &str) -> RefNetNode {
    cap_driven(charge, "HiZ")
}

fn cap_driven(charge: &str, own: &str) -> RefNetNode {
    let c = parse_strength(charge);
    RefNetNode::trireg(parse_strength(own), c.lo().abs().max(c.hi()), c.to_logic())
}

fn sw(kind: RefSwitchKind, a: usize, b: usize) -> RefSwitch {
    swc(kind, a, b, LX)
}

fn swc(kind: RefSwitchKind, a: usize, b: usize, ctl: RefLogic) -> RefSwitch {
    RefSwitch { kind, a, b, ctl }
}

fn codes(v: &[RefSVal]) -> Vec<String> {
    v.iter().copied().map(format_strength).collect()
}

/// 2 つの方法で解いて、どちらも `want` になることを確かめる。
fn check(id: &str, nodes: &[RefNetNode], switches: &[RefSwitch], want: &[&str]) {
    let v = settle_network(nodes, switches);
    assert_eq!(codes(&v), want, "{id}");
    if nodes.len() <= 4 {
        assert_eq!(
            solve_network_properties(nodes, switches),
            solve_network_worlds(nodes, switches),
            "{id}: two methods"
        );
    }
}

/// 保持の値を次の 4 値に進めた網 (上書きは外す)。
fn next(nodes: &[RefNetNode], switches: &[RefSwitch]) -> Vec<RefNetNode> {
    let held = settle_network_detail(nodes, switches).held;
    nodes
        .iter()
        .zip(held)
        .map(|(n, h)| RefNetNode {
            charge: n.charge.map(|(c, _)| (c, h.expect("trireg"))),
            forced: None,
            ..*n
        })
        .collect()
}

// ---- 固定の網 ----

#[test]
fn w1_to_w12() {
    // §4.9.7 の表 (§28.8、§28.13、§28.14 Table 28-8)。
    let z = node("HiZ");
    check(
        "W-1",
        &[node("St1"), z, z, z, z],
        &[
            sw(Tran, 0, 1),
            sw(Rtran, 1, 2),
            sw(Rtran, 2, 3),
            sw(Rtran, 3, 4),
        ],
        &["St1", "St1", "Pu1", "We1", "Me1"],
    );
    check(
        "W-2",
        &[node("Su1"), z, z],
        &[sw(Tran, 0, 1), sw(Rtran, 1, 2)],
        &["Su1", "St1", "Pu1"],
    );
    for (ctl, b) in [(L0, "Pu0"), (L1, "St1"), (LX, "56X"), (LZ, "56X")] {
        check(
            "W-3",
            &[node("St1"), node("Pu0")],
            &[swc(Tranif1, 0, 1, ctl)],
            &["St1", b],
        );
    }
    let ends = [node("St0"), z, node("St1")];
    check(
        "W-4",
        &ends,
        &[sw(Tran, 0, 1), sw(Tran, 1, 2)],
        &["StX", "StX", "StX"],
    );
    check(
        "W-5",
        &ends,
        &[sw(Rtran, 0, 1), sw(Tran, 1, 2)],
        &["St0", "St1", "St1"],
    );
    check(
        "W-6",
        &[node("We0"), node("Pu1")],
        &[sw(Tranif0, 0, 1)],
        &["35X", "Pu1"],
    );
    check(
        "W-7",
        &[node("Su1"), z],
        &[sw(Rtranif1, 0, 1)],
        &["Su1", "PuH"],
    );
    check(
        "W-8",
        &[node("St1"), z, z, z],
        &[
            sw(Rtran, 0, 1),
            sw(Rtran, 1, 3),
            sw(Tran, 0, 2),
            sw(Rtran, 2, 3),
        ],
        &["St1", "Pu1", "St1", "Pu1"],
    );
    check(
        "W-9",
        &[node("St1"), z, node("We0")],
        &[sw(Tranif1, 0, 1), sw(Tranif1, 1, 2)],
        &["St1", "36X", "36X"],
    );
    check(
        "W-10",
        &[node("StL"), node("Pu1")],
        &[sw(Tran, 0, 1)],
        &["65X", "65X"],
    );
    check(
        "W-12",
        &[node("St0"), node("Pu1")],
        &[sw(Rtran, 0, 1)],
        &["St0", "PuX"],
    );
}

#[test]
fn w11_charge_sharing() {
    // 容量の違う `trireg` の共有 (§4.9.2)。スイッチを切った後の強度は自分の容量。
    let n = [cap("La1"), cap("Sm0")];
    let off = [swc(Tranif1, 0, 1, L0)];
    let on = [swc(Tranif1, 0, 1, L1)];
    check("W-11 off", &n, &off, &["La1", "Sm0"]);
    check("W-11 on", &n, &on, &["La1", "La1"]);
    check("W-11 off again", &next(&n, &on), &off, &["La1", "Sm1"]);
}

#[test]
fn w13_to_w15_supply_does_not_relay_the_loser() {
    // B-1a〜B-1c: supply で負けた値は先へ通らない。
    let z = node("HiZ");
    let tran = [sw(Tran, 0, 1), sw(Tran, 1, 2)];
    let rtran = [sw(Rtran, 0, 1), sw(Rtran, 1, 2)];
    let n = [node("St1"), node("Su0"), z];
    check("W-13", &n, &tran, &["StX", "Su0", "St0"]);
    check(
        "W-14",
        &[node("Su1"), node("Su0"), z],
        &tran,
        &["Su1", "Su0", "St0"],
    );
    check("W-15", &n, &rtran, &["St1", "Su0", "Pu0"]);
}

/// 電源 (節点 0 = supply1、1 = supply0) を共有する CMOS インバータ (`o` = 出力、入力は制御の値)。
fn inverter(o: usize, input: RefLogic) -> [RefSwitch; 2] {
    [swc(Tranif0, 0, o, input), swc(Tranif1, o, 1, input)]
}

#[test]
fn w16_inverters_sharing_the_supplies() {
    // B-1d: 片方の入力の x が、電源を通してもう片方に漏れない。
    let n = [node("Su1"), node("Su0"), node("HiZ"), node("HiZ")];
    for (i1, i2, o1, o2) in [
        (L0, L1, "St1", "St0"),
        (L1, L1, "St0", "St0"),
        (LX, L1, "StX", "St0"),
        (LX, L0, "StX", "St1"),
    ] {
        let s = [inverter(2, i1), inverter(3, i2)].concat();
        check("W-16", &n, &s, &["Su1", "Su0", o1, o2]);
    }
}

#[test]
fn w17_inverter_chain() {
    // B-1e: 前の段の出力が次の段の制御。値が変わらなくなるまで解き直す (輪が無いので順序に依らない)。
    let n = [
        node("Su1"),
        node("Su0"),
        node("HiZ"),
        node("HiZ"),
        node("HiZ"),
    ];
    let mut out = [LX; 3];
    for (input, want) in [(LX, [LX, LX, LX]), (L0, [L1, L0, L1]), (L1, [L0, L1, L0])] {
        loop {
            let s = [inverter(2, input), inverter(3, out[0]), inverter(4, out[1])].concat();
            let v = settle_network(&n, &s);
            let new = [v[2].to_logic(), v[3].to_logic(), v[4].to_logic()];
            if new == out {
                break;
            }
            out = new;
        }
        assert_eq!(out, want, "W-17 input {input:?}");
    }
}

#[test]
fn w18_losing_charge_stays() {
    // B-1f: 2 番目の節点で負けた Sm0 は w に出ない。
    let n = [cap("Me1"), cap("Sm0"), node("HiZ")];
    let s = |ctl| [swc(Tranif1, 0, 1, ctl), sw(Rtran, 1, 2)];
    check("W-18 on", &n, &s(L1), &["Me1", "Me1", "Sm1"]);
    check(
        "W-18 off",
        &next(&n, &s(L1)),
        &s(L0),
        &["Me1", "Sm1", "Sm1"],
    );
}

#[test]
fn w19_loops() {
    let z = node("HiZ");
    let ring = [sw(Tran, 0, 1), sw(Tran, 1, 2), sw(Tran, 2, 0)];
    check("W-19 undriven", &[z, z, z], &ring, &["HiZ", "HiZ", "HiZ"]);
    let ring = [sw(Tran, 0, 1), sw(Rtran, 1, 2), sw(Rtran, 2, 0)];
    check(
        "W-19 driven",
        &[node("St1"), node("We0"), z],
        &ring,
        &["St1", "St1", "Pu1"],
    );
}

#[test]
fn w20_to_w22_wired_nets_between_switches() {
    // (P2): `wand` は 1 を、`wor` は 0 を止める (§28.12.4 推定)。節点の順は a m b c。
    let z = node("HiZ");
    let star = [sw(Tran, 0, 1), sw(Tran, 1, 2), sw(Tran, 1, 3)];
    let n = |kind| [node("St1"), wired(kind, "HiZ"), node("St0"), z];
    check("W-20 wand", &n(Wand), &star, &["StX", "St0", "St0", "St0"]);
    check("W-20 wor", &n(Wor), &star, &["St1", "St1", "StX", "St1"]);

    // 旧定義は StX St0 St1 StX (T2 の `wired_kind_of_node_is_used`)。
    let chain = [sw(Tran, 0, 1), sw(Tran, 1, 2), sw(Tran, 2, 3)];
    let n = |a, b| [node(a), wired(Wand, "HiZ"), wired(Wor, "HiZ"), node(b)];
    check(
        "W-21",
        &n("St0", "St1"),
        &chain,
        &["St0", "St0", "St1", "St1"],
    );
    check("W-21 swapped", &n("St1", "St0"), &chain, &["StX"; 4]);
    // 入れ替えた形は解が 2 つ (§4.9.1「存在と一意性」の 4): 中の 2 つが両方 0 か、両方 1。
    let sols = check_all_solutions(&n("St1", "St0"), &chain);
    assert_eq!(sols, list_path_solutions(&n("St1", "St0"), &chain));
    let mut sols: Vec<Vec<String>> = sols.iter().map(|s| codes(s)).collect();
    sols.sort();
    assert_eq!(
        sols,
        [["St1", "St1", "St1", "StX"], ["StX", "St0", "St0", "St0"]]
    );

    check(
        "W-22",
        &[node("St1"), z, node("St0"), wired(Wand, "HiZ")],
        &star,
        &["StX", "StX", "StX", "St0"],
    );
    check(
        "W-22 StX",
        &[node("StX"), wired(Wand, "HiZ")],
        &[sw(Tran, 0, 1)],
        &["StX", "StX"],
    );
}

#[test]
fn w23_to_w25_ambiguous() {
    let z = node("HiZ");
    check(
        "W-23",
        &[node("St0"), node("Pu1"), node("Pu0")],
        &[sw(Tran, 0, 1), sw(Tranif1, 1, 2)],
        &["St0", "St0", "650"],
    );
    check(
        "W-24",
        &[node("St1"), node("St1"), z],
        &[sw(Tranif1, 0, 2), sw(Tranif0, 2, 1)],
        &["St1", "St1", "StH"],
    );
    check(
        "W-25",
        &[node("SuX"), z],
        &[sw(Tran, 0, 1)],
        &["SuX", "StX"],
    );
}

#[test]
fn w26_override() {
    // §4.9.6 (§10.6.2 推定)。
    let z = node("HiZ");
    let tran = [sw(Tran, 0, 1), sw(Tran, 1, 2)];
    let a = [node("St1"), z.with_force(L0), z];
    check("W-26 a", &a, &tran, &["StX", "St0", "St0"]);
    check(
        "W-26 b",
        &[node("St1"), z.with_force(LZ), node("Pu0")],
        &tran,
        &["St1", "HiZ", "Pu0"],
    );
    check(
        "W-26 c",
        &[node("Pu1"), z.with_force(LX), z],
        &[sw(Tran, 0, 1), sw(Rtran, 1, 2)],
        &["StX", "StX", "PuX"],
    );
    check(
        "W-26 d",
        &[z.with_force(L1), node("St0")],
        &[sw(Tran, 0, 1)],
        &["St1", "StX"],
    );
    check("W-26 e", &next(&a, &tran), &tran, &["St1", "St1", "St1"]);
}

#[test]
fn w27_to_w30_charge() {
    let tran = [sw(Tran, 0, 1)];
    check("W-27", &[cap("Me1"), cap("Me0")], &tran, &["MeX", "MeX"]);
    check(
        "W-27 rtran",
        &[cap("La1"), cap("Me0")],
        &[sw(Rtran, 0, 1)],
        &["La1", "MeX"],
    );

    // W-28: own = [Sm0, We1]。1 回目は LaX と 14X、解き直しが 1 回要る。
    let n = [cap("La1"), RefNetNode::new(Wire, RefSVal::new(-1, 3))];
    assert_eq!(codes(&solve_network_worlds(&n, &tran)), ["LaX", "14X"]);
    check("W-28", &n, &tran, &["LaX", "LaX"]);
    assert_eq!(settle_network_detail(&n, &tran).extra_solves, 1);

    // W-29: [Me1, St1] と [Sm1, St1]。
    let n = [cap_driven("Me1", "StH"), cap("Sm0")];
    assert_eq!(
        settle_network(&n, &tran),
        [RefSVal::new(2, 6), RefSVal::new(1, 6)]
    );

    // W-30: `force` 1 → `release`。z の上書きの後は x を保つ (§4.9.6)。
    let single = [cap("Me0").with_force(L1)];
    check("W-30 single", &next(&single, &[]), &[], &["Me1"]);
    let single = [cap("Me0").with_force(LZ)];
    check("W-30 single z", &next(&single, &[]), &[], &["MeX"]);
    let pair = [cap("Me0").with_force(L1), cap("Sm0")];
    check("W-30 pair", &next(&pair, &tran), &tran, &["Me1", "Me1"]);
}

#[test]
fn charge_conflict_beyond_wor() {
    // 確定した網でも、電荷の衝突の先に `wor`/`wand` があると解き直しで値が変わる (§4.9.2 の「収束」)。
    // 1 回目は 0 と 1 の両方が届いて `wor` が 1 を選ぶ。次の電荷は x になり、両方 0 の世界ができる。
    let n = [cap("Me1"), cap("Me0"), wired(Wor, "HiZ")];
    let s = [sw(Tran, 0, 1), sw(Tran, 1, 2)];
    let once = solve_network_worlds(&n, &s);
    assert_eq!(codes(&once), ["MeX", "MeX", "Me1"]);
    assert!(verify_solution(&n, &s, &once));
    check("settled", &n, &s, &["MeX", "MeX", "MeX"]);
}

#[test]
fn w32_to_w34() {
    check(
        "W-32",
        &[node("Pu1"), node("Pu0"), wired(Wand, "HiZ")],
        &[sw(Tran, 0, 1), sw(Rtran, 1, 2)],
        &["PuX", "PuX", "We0"],
    );
    check(
        "W-33",
        &[node("HiZ").with_force(LX), wired(Wand, "HiZ")],
        &[sw(Tran, 0, 1)],
        &["StX", "StX"],
    );
    check(
        "W-34",
        &[node("SuX"), node("HiZ"), cap("La1")],
        &[sw(Rtran, 0, 1), sw(Rtran, 1, 2)],
        &["SuX", "PuX", "LaX"],
    );
}

#[test]
fn w39_precharge_share_discharge() {
    let n = [cap("Me1"), cap("Sm0")];
    let s = |ctl| [swc(Tranif1, 0, 1, ctl)];
    check("W-39 share", &n, &s(L1), &["Me1", "Me1"]);
    let n = next(&n, &s(L1));
    check("W-39 cut", &n, &s(L0), &["Me1", "Sm1"]);
    let n = [cap_driven("Me1", "St0"), n[1]];
    check("W-39 discharge", &n, &s(L1), &["St0", "St0"]);
}

#[test]
fn w40_pad() {
    // core –tran– pad –rtran– pullup。
    for (core, pad, logic) in [
        ("HiZ", Some("We1"), L1),
        ("St0", Some("St0"), L0),
        ("St1", Some("St1"), L1),
        ("StL", None, LX),
    ] {
        let v = settle_network(
            &[node(core), node("HiZ"), node("Pu1")],
            &[sw(Tran, 0, 1), sw(Rtran, 1, 2)],
        );
        assert_eq!(v[1].to_logic(), logic, "W-40 {core}");
        if let Some(pad) = pad {
            assert_eq!(format_strength(v[1]), pad, "W-40 {core}");
        }
    }
}

#[test]
fn w42_override_of_supply() {
    // 上書きした supply はふつうの節点と同じ (§4.9.6): 値は strong で、先へは減衰して渡る。
    for (v, want) in [
        (L0, ["St0", "St0", "Pu0"]),
        (L1, ["St1", "St1", "Pu1"]),
        (LX, ["StX", "StX", "PuX"]),
        (LZ, ["HiZ", "HiZ", "HiZ"]),
    ] {
        let n = [node("Su0").with_force(v), node("HiZ"), node("HiZ")];
        let s = [sw(Tran, 0, 1), sw(Rtran, 0, 2)];
        check("W-42", &n, &s, &want);
        check("W-42 release", &next(&n, &s), &s, &["Su0", "St0", "Pu0"]);
    }
}

#[test]
fn single_trireg_matches_section_4_7() {
    // スイッチの無い `trireg` は §4.7 の式と同じ (§4.9.2 の 3)。own の全 120 通り × 電荷の全 9 通り。
    let charge = |c: i8, v: RefLogic| match v {
        L0 => RefSVal::at(-c),
        L1 => RefSVal::at(c),
        _ => RefSVal::new(-c, c),
    };
    for own in RefSVal::all() {
        for c in [1, 2, 4] {
            for held in [L0, L1, LX] {
                let kept = charge(c, held);
                let want = if own == RefSVal::HIZ {
                    kept
                } else if own.lo() > 0 || own.hi() < 0 {
                    own
                } else {
                    let ends = [own.lo(), own.hi()].into_iter().filter(|&p| p != 0);
                    let r = ends.fold(kept, |r, p| r.hull(RefSVal::at(p)));
                    r.hull(charge(c, r.to_logic()))
                };
                assert_eq!(
                    settle_network(&[RefNetNode::trireg(own, c, held)], &[]),
                    [want],
                    "own {own:?} charge {kept:?}"
                );
            }
        }
    }
}

// ---- 乱数の網 ----

/// xorshift64*。
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }

    fn chance(&mut self, num: usize, den: usize) -> bool {
        self.below(den) < num
    }
}

/// 乱数の網の作り方。
#[derive(Clone, Copy)]
struct Shape {
    kinds: &'static [RefWired],
    switches: &'static [RefSwitchKind],
    /// 選ぶものの無い網 (own は点、制御・上書き・電荷は 0/1)。
    definite: bool,
    supply: bool,
    charge: bool,
    force: bool,
}

const FULL: Shape = Shape {
    kinds: &[Wire, Wire, Wand, Wor],
    switches: &RefSwitchKind::ALL,
    definite: false,
    supply: true,
    charge: true,
    force: true,
};

fn random_node(r: &mut Rng, sh: Shape) -> RefNetNode {
    let top = if sh.supply { 7 } else { 6 };
    let own = if r.chance(2, 5) {
        RefSVal::HIZ
    } else if sh.definite || r.chance(1, 2) {
        let s = r.pick(&[1, 2, 3, 4, 5, 6, 6, top]);
        RefSVal::at(if r.chance(1, 2) { s } else { -s })
    } else {
        let mut p = || r.below(2 * top as usize + 1) as i8 - top;
        let (a, b) = (p(), p());
        RefSVal::new(a.min(b), a.max(b))
    };
    let mut n = RefNetNode::new(r.pick(sh.kinds), own);
    if sh.charge && n.kind == Wire && r.chance(1, 2) {
        let held: &[RefLogic] = if sh.definite {
            &[L0, L1]
        } else {
            &[L0, L1, LX]
        };
        n.charge = Some((r.pick(&[1, 2, 4]), r.pick(held)));
    }
    if sh.force && r.chance(1, 8) {
        let v: &[RefLogic] = if sh.definite {
            &[L0, L1, LZ]
        } else {
            &RefLogic::ALL
        };
        n.forced = Some(r.pick(v));
    }
    n
}

fn random_net(r: &mut Rng, sh: Shape, n: usize, m: usize) -> (Vec<RefNetNode>, Vec<RefSwitch>) {
    let nodes = (0..n).map(|_| random_node(r, sh)).collect();
    let switches = (0..m)
        .map(|_| RefSwitch {
            kind: r.pick(sh.switches),
            a: r.below(n),
            b: r.below(n),
            ctl: if sh.definite || r.chance(1, 2) {
                r.pick(&[L0, L1])
            } else {
                r.pick(&[LX, LZ])
            },
        })
        .collect();
    (nodes, switches)
}

/// 方法 1 と 2 の解の集合が、確定した網で一致する。解が 2 つ以上あった網の数を返す。
fn compare_solution_sets(seed: u64, count: usize, max_nodes: usize) -> usize {
    let mut r = Rng(seed);
    let sh = Shape {
        definite: true,
        charge: false,
        ..FULL
    };
    let mut multiple = 0;
    for _ in 0..count {
        let n = 1 + r.below(max_nodes);
        let m = r.below(2 * n + 1);
        let (nodes, sws) = random_net(&mut r, sh, n, m);
        let a = check_all_solutions(&nodes, &sws);
        assert_eq!(a, list_path_solutions(&nodes, &sws), "{nodes:?}\n{sws:?}");
        let mixed = [Wand, Wor].map(|k| nodes.iter().any(|n| n.kind == k)) == [true; 2];
        assert!(
            !a.is_empty() && (mixed || a.len() == 1),
            "{nodes:?}\n{sws:?}"
        );
        multiple += usize::from(a.len() > 1);
    }
    multiple
}

/// 方法 1 と 2 の値が、曖昧な値・制御 x/z・電荷・上書きを含む網で一致する。
fn compare_values(seed: u64, count: usize, max_nodes: usize) {
    let mut r = Rng(seed);
    for _ in 0..count {
        let n = 1 + r.below(max_nodes);
        let m = r.below(n + 2);
        let (nodes, sws) = random_net(&mut r, FULL, n, m);
        assert_eq!(
            solve_network_properties(&nodes, &sws),
            solve_network_worlds(&nodes, &sws),
            "{nodes:?}\n{sws:?}"
        );
    }
}

/// W-31 (E-1): 縮めたネットと一致する。
fn compare_merged(seed: u64, count: usize, max_nodes: usize, max_switches: usize) {
    let mut r = Rng(seed);
    for kind in [&[Wire], &[Wand], &[Wor]] {
        let sh = Shape {
            kinds: kind,
            switches: &[Tran, Tranif0, Tranif1],
            definite: false,
            supply: false,
            charge: false,
            force: false,
        };
        for _ in 0..count {
            let n = 1 + r.below(max_nodes);
            let m = r.below(max_switches + 1);
            let (nodes, sws) = random_net(&mut r, sh, n, m);
            assert_eq!(
                solve_by_merging(&nodes, &sws),
                solve_network_worlds(&nodes, &sws),
                "{nodes:?}\n{sws:?}"
            );
        }
    }
}

/// 検査器が、方法 2 の答えを通し、1 節点だけ変えた答えを全部拒否する。
fn compare_checker(seed: u64, count: usize) {
    let mut r = Rng(seed);
    for i in 0..count {
        let sh = Shape {
            kinds: [&[Wire][..], &[Wire, Wand], &[Wire, Wor]][i % 3],
            definite: true,
            ..FULL
        };
        let n = 1 + r.below(6);
        let m = r.below(8);
        let (nodes, sws) = random_net(&mut r, sh, n, m);
        let mut v = solve_network_worlds(&nodes, &sws);
        if sh.kinds == [Wire] {
            assert_eq!(v, settle_network(&nodes, &sws), "{nodes:?}\n{sws:?}");
        }
        assert_eq!(
            explain_solution(&nodes, &sws, &v),
            Ok(()),
            "{nodes:?}\n{sws:?}"
        );
        for n in 0..v.len() {
            let right = v[n];
            for wrong in RefSVal::all().into_iter().filter(|&w| w != right) {
                v[n] = wrong;
                assert!(
                    !verify_solution(&nodes, &sws, &v),
                    "node {n} = {wrong:?} accepted\n{nodes:?}\n{sws:?}"
                );
            }
            v[n] = right;
        }
    }
}

/// 「収束」(§4.9.2): 落ち着いた値を電荷にして解き直しても変わらない。解き直しの最大の回数を返す。
fn check_settling(seed: u64, count: usize, max_nodes: usize, max_switches: usize) -> usize {
    let mut r = Rng(seed);
    let mut most = 0;
    for _ in 0..count {
        let n = 1 + r.below(max_nodes);
        let m = r.below(max_switches + 1);
        let (mut nodes, sws) = random_net(&mut r, FULL, n, m);
        let first = settle_network_detail(&nodes, &sws);
        most = most.max(first.extra_solves);
        for (n, h) in nodes.iter_mut().zip(&first.held) {
            n.charge = n.charge.zip(*h).map(|((c, _), h)| (c, h));
        }
        let again = settle_network_detail(&nodes, &sws);
        assert_eq!(first.values, again.values, "{nodes:?}\n{sws:?}");
    }
    most
}

#[test]
fn solution_sets_agree() {
    compare_solution_sets(1, 1500, 3);
    compare_solution_sets(2, 200, 4);
}

#[test]
fn values_agree() {
    compare_values(3, 1000, 3);
}

#[test]
fn w31_merged_net_agrees() {
    compare_merged(4, 400, 5, 5);
}

#[test]
fn checker_accepts_only_the_solution() {
    compare_checker(5, 300);
}

#[test]
fn settling_is_stable() {
    // 計画の検算 (§4.9.7) では追加 1 回まで。
    assert!(check_settling(6, 400, 4, 5) <= 1);
}

#[test]
fn checker_on_a_large_net() {
    // 小さい網を 200 節点まで並べ、オフのスイッチと z の上書きでつなぎ、節点の番号を混ぜる。
    let mut r = Rng(7);
    let sh = Shape {
        kinds: &[Wire],
        definite: true,
        ..FULL
    };
    let (mut nodes, mut sws, mut values) = (Vec::new(), Vec::new(), Vec::new());
    while nodes.len() < 200 {
        let (n, s) = random_net(&mut r, sh, 5, 6);
        let base = nodes.len();
        values.extend(settle_network(&n, &s));
        nodes.extend(n);
        sws.extend(s.into_iter().map(|s| RefSwitch {
            a: base + s.a,
            b: base + s.b,
            ..s
        }));
    }
    let cut = nodes.len();
    nodes.push(node("St1").with_force(LZ));
    values.push(RefSVal::HIZ);
    for _ in 0..100 {
        sws.push(swc(Tranif1, r.below(cut), r.below(cut), L0));
        sws.push(sw(Tran, r.below(cut), cut));
    }
    let mut place: Vec<usize> = (0..nodes.len()).collect();
    for i in (1..place.len()).rev() {
        place.swap(i, r.below(i + 1));
    }
    let (mut n2, mut v2) = (nodes.clone(), values.clone());
    for (i, &p) in place.iter().enumerate() {
        (n2[p], v2[p]) = (nodes[i], values[i]);
    }
    for s in &mut sws {
        (s.a, s.b) = (place[s.a], place[s.b]);
    }
    assert_eq!(explain_solution(&n2, &sws, &v2), Ok(()));
    for n in 0..v2.len() {
        let right = v2[n];
        for wrong in ["HiZ", "St0", "St1", "StX", "Sm1"].map(parse_strength) {
            v2[n] = wrong;
            assert_eq!(verify_solution(&n2, &sws, &v2), wrong == right, "node {n}");
        }
        v2[n] = right;
    }

    // エコー: 駆動の無い 200 個の `tran` の輪で、全節点が St1 という答え。
    let ring: Vec<RefSwitch> = (0..200).map(|i| sw(Tran, i, (i + 1) % 200)).collect();
    let n = vec![node("HiZ"); 200];
    assert!(verify_solution(&n, &ring, &[RefSVal::HIZ; 200]));
    let err = explain_solution(&n, &ring, &[RefSVal::at(6); 200]).unwrap_err();
    assert!(err.contains("(P3)") || err.contains("(P1)"), "{err}");
}

#[test]
#[ignore = "long: run with --release"]
fn long_random_comparison() {
    let multiple = compare_solution_sets(101, 100_000, 3) + compare_solution_sets(102, 20_000, 4);
    println!("networks with several solutions: {multiple}");
    compare_values(103, 50_000, 3);
    compare_values(104, 2_000, 4);
    compare_merged(105, 30_000, 6, 7);
    compare_checker(106, 20_000);
    let most = check_settling(107, 30_000, 6, 7);
    println!("extra solves: at most {most}");
    assert!(most <= 1);
}
