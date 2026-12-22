//! スイッチ網の参照モデル (IEEE 1800-2023 §28.8、§28.13、§28.14。plan (M2) v1.10 §3.8、§4.9.1、§4.9.2)。
//! タスク M2-T11b-ref。
//!
//! 仕様は plan §4.9.1 の性質 (P1) 強さ、(P2) 側、(P1') 空でない側、(P3) 支え と、§4.9.2 の電荷の規則だけ。
//! 実装の計算法 (§4.9.3〜§4.9.5) と `svsim-runtime` は読まずに書いた。まとめると
//! **「負けた値は通らない。引き分けは両方通る」**。
//!
//! 互いに違う方法で書いた 4 つを持ち、`tests/switch_net.rs` で突き合わせる:
//! 1. **性質の総当たり** [`check_all_solutions`] / [`solve_network_properties`]: 強さと側の全割り当てを作り、
//!    性質の式に代入して残ったものを解とする (節点 ≤ 4)。
//! 2. **世界の列挙** [`solve_network_worlds`] / [`settle_network`]: 単純な経路を全部列挙して解く
//!    (節点 ≤ 6、スイッチ ≤ 7 程度)。差分テストで使うのはこちら。
//! 3. **答えの検査器** [`verify_solution`]: 与えられた値が性質を満たすかだけを調べる (節点 200 程度の確定した網)。
//! 4. **縮めたネット** [`solve_by_merging`]: `tran`/`tranif` だけの網を、つながった節点を 1 本のネットに
//!    縮めて §3.2 の組み合わせで解く。§4.9.1 の定義に依らない基準 (E-1)。
//!
//! 1 と 2 が共有するのは、世界の選び方 (下) と §4.9.2 の 2〜3 の電荷の合わせ方だけ。
//!
//! # 世界 (§4.9.1)
//! 節点の `own` の点 (下端・上端、範囲が HiZ を含めば HiZ)、制御 x/z のスイッチのオン/オフ、値 x の上書きの 0/1
//! を 1 つずつ選んだもの。節点の値は、全世界・全部の解の値の hull。
//!
//! # 節点の扱い
//! - supply は境界にせず、`own` が `Su0`/`Su1` を含むふつうの節点として解く。`tri0`/`tri1` の暗黙のドライバも
//!   `own` に入れて渡す。`trireg` は `kind = Wire` で `charge` を付ける。
//! - 上書き (§4.9.6) された節点は強度 strong の値に固定され、来た値を中継しない。z の上書きは網を切る。

use std::collections::BTreeSet;

use crate::strength::{
    RefSVal, RefStrength, RefWired, from_logic, reduce_nonresistive_level, reduce_resistive_level,
    resolve,
};
use crate::value::RefLogic;

/// 双方向スイッチの種類 (§28.8)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum RefSwitchKind {
    /// `tran` (常にオン、抵抗なし)。
    Tran,
    /// `rtran` (常にオン、抵抗あり)。
    Rtran,
    /// `tranif0` (制御 0 でオン)。
    Tranif0,
    /// `tranif1` (制御 1 でオン)。
    Tranif1,
    /// `rtranif0` (制御 0 でオン、抵抗あり)。
    Rtranif0,
    /// `rtranif1` (制御 1 でオン、抵抗あり)。
    Rtranif1,
}

impl RefSwitchKind {
    /// 6 種類すべて。
    pub const ALL: [RefSwitchKind; 6] = [
        RefSwitchKind::Tran,
        RefSwitchKind::Rtran,
        RefSwitchKind::Tranif0,
        RefSwitchKind::Tranif1,
        RefSwitchKind::Rtranif0,
        RefSwitchKind::Rtranif1,
    ];

    /// 抵抗のある素子 (`r` 付き) なら真 (§28.14)。
    pub fn is_resistive(self) -> bool {
        matches!(
            self,
            RefSwitchKind::Rtran | RefSwitchKind::Rtranif0 | RefSwitchKind::Rtranif1
        )
    }

    /// 1 つ通ったときの強さ (§28.13、§28.14 Table 28-8)。
    pub fn reduce_level(self, s: i8) -> i8 {
        if self.is_resistive() {
            reduce_resistive_level(s)
        } else {
            reduce_nonresistive_level(s)
        }
    }

    /// 制御の値に対する導通: `Some(true)` = オン、`Some(false)` = オフ、`None` = 不定 (制御 x/z)。
    /// `tran`/`rtran` は制御を見ず常にオン。
    pub fn conduction(self, ctl: RefLogic) -> Option<bool> {
        let on_when = match self {
            RefSwitchKind::Tran | RefSwitchKind::Rtran => return Some(true),
            RefSwitchKind::Tranif0 | RefSwitchKind::Rtranif0 => false,
            RefSwitchKind::Tranif1 | RefSwitchKind::Rtranif1 => true,
        };
        match ctl {
            RefLogic::Zero => Some(!on_when),
            RefLogic::One => Some(on_when),
            RefLogic::X | RefLogic::Z => None,
        }
    }
}

/// スイッチ 1 個 (端子は節点の番号)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RefSwitch {
    /// 種類。
    pub kind: RefSwitchKind,
    /// 端子 1 の節点。
    pub a: usize,
    /// 端子 2 の節点。
    pub b: usize,
    /// 制御の値 (`tran`/`rtran` では使わない)。
    pub ctl: RefLogic,
}

/// 網の節点 1 個 (plan §3.8)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RefNetNode {
    /// 配線の種類。`trireg`・`tri0`/`tri1`・`supply*` は `Wire`。
    pub kind: RefWired,
    /// 自分の駆動 (枠と暗黙のドライバの組み合わせ。電荷は入れない。無ければ HiZ)。
    pub own: RefSVal,
    /// `trireg` の容量の強さ (1 = small、2 = medium、4 = large) と保持している値 (0/1/x)。
    pub charge: Option<(i8, RefLogic)>,
    /// `force` などの上書きの値 (§4.9.6)。あるとき `own` は効かない。
    pub forced: Option<RefLogic>,
}

impl RefNetNode {
    /// 電荷も上書きも無い節点。
    pub fn new(kind: RefWired, own: RefSVal) -> RefNetNode {
        RefNetNode {
            kind,
            own,
            charge: None,
            forced: None,
        }
    }

    /// `trireg` の節点 (`cap` = 容量の強さ 1/2/4、`held` = 保持している値)。
    pub fn trireg(own: RefSVal, cap: i8, held: RefLogic) -> RefNetNode {
        RefNetNode {
            charge: Some((cap, held)),
            ..RefNetNode::new(RefWired::Wire, own)
        }
    }

    /// 値 `v` で上書きした節点 (§4.9.6)。
    pub fn with_force(self, v: RefLogic) -> RefNetNode {
        RefNetNode {
            forced: Some(v),
            ..self
        }
    }
}

/// [`settle_network_detail`] の結果。並びはどれも節点の番号順。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RefNetSolution {
    /// 節点の値 (§4.9.2 の 3)。
    pub values: Vec<RefSVal>,
    /// 駆動だけの値 `d(n)` (§4.9.1)。上書きの無い `trireg` で HiZ なら保持の状態 (減衰の起点)。
    pub drive: Vec<RefSVal>,
    /// 駆動されていない世界で見える電荷の値 `c(n)` (§4.9.2 の 2)。そういう世界が無ければ `None`。
    pub shared: Vec<Option<RefSVal>>,
    /// `trireg` が次に保持する 4 値 (`values` の 4 値。z の上書き中は x、§4.9.6)。`trireg` でなければ `None`。
    pub held: Vec<Option<RefLogic>>,
    /// 値が変わった解き直しの回数 (§4.9.2 の「収束」)。
    pub extra_solves: usize,
}

/// 側の集合 (ビット集合)。
type Sides = u8;
const SIDE0: Sides = 1;
const SIDE1: Sides = 2;

fn side_of(pos: i8) -> Sides {
    match pos.signum() {
        -1 => SIDE0,
        1 => SIDE1,
        _ => 0,
    }
}

/// (P2) の表: 同じ強さで来た側の集合から、節点が持つ側の集合。
fn settle_sides(kind: RefWired, arrived: Sides) -> Sides {
    match kind {
        _ if arrived != SIDE0 | SIDE1 => arrived,
        RefWired::Wire => SIDE0 | SIDE1,
        RefWired::Wand => SIDE0,
        RefWired::Wor => SIDE1,
    }
}

/// 確定した網での節点の解 `(S, D)`。
type State = (i8, Sides);

/// 解の値 (§4.9.1): `S = 0` → HiZ、`{0}`/`{1}` → 点、`{0,1}` → `[S の 0, S の 1]`。
fn state_value((s, d): State) -> RefSVal {
    match d {
        0 => RefSVal::HIZ,
        SIDE0 => RefSVal::at(-s),
        SIDE1 => RefSVal::at(s),
        _ => RefSVal::new(-s, s),
    }
}

/// [`state_value`] の逆。確定した網の解になりえない形 (両端の強さが違う範囲) なら `None`。
fn value_state(v: RefSVal) -> Option<State> {
    if v.is_point() {
        Some((v.lo().abs(), side_of(v.lo())))
    } else if v.lo() == -v.hi() {
        Some((v.hi(), SIDE0 | SIDE1))
    } else {
        None
    }
}

/// オンのスイッチ (端子 2 つと種類)。
type Edge = (usize, usize, RefSwitchKind);

/// 確定した網 (1 つの世界)。辺は別に持つ。
struct Definite {
    kind: Vec<RefWired>,
    /// 源の点 (0 = 無し)。
    src: Vec<i8>,
    /// 上書きなどで `src` に固定された節点。`src = 0` なら網から切り離されている。
    fixed: Vec<bool>,
}

fn check_terminals(n_nodes: usize, switches: &[RefSwitch]) {
    for s in switches {
        assert!(
            s.a < n_nodes && s.b < n_nodes,
            "switch terminal out of range"
        );
    }
}

fn check_nodes(nodes: &[RefNetNode]) {
    assert!(nodes.len() <= 16, "network too large for enumeration");
    for n in nodes {
        if let Some((cap, held)) = n.charge {
            assert!(matches!(cap, 1 | 2 | 4), "invalid charge strength {cap}");
            assert!(held != RefLogic::Z, "a trireg cannot hold z");
            assert!(n.kind == RefWired::Wire, "a trireg is a `Wire` node");
        }
    }
}

/// `lists` の各要素から 1 つずつ選んだ組を全部作って `f` に渡す。
fn for_each_choice(lists: &[Vec<i8>], f: &mut impl FnMut(&[i8])) {
    fn rec(lists: &[Vec<i8>], cur: &mut Vec<i8>, f: &mut impl FnMut(&[i8])) {
        if cur.len() == lists.len() {
            return f(cur);
        }
        for &p in &lists[cur.len()] {
            cur.push(p);
            rec(lists, cur, f);
            cur.pop();
        }
    }
    rec(lists, &mut Vec::with_capacity(lists.len()), f);
}

/// 制御 x/z のスイッチのオン/オフの全組について、オンの辺の並びを返す。
fn all_edge_sets(switches: &[RefSwitch]) -> Vec<Vec<Edge>> {
    let mut sets: Vec<Vec<Edge>> = vec![Vec::new()];
    for s in switches {
        let edge = (s.a, s.b, s.kind);
        match s.kind.conduction(s.ctl) {
            Some(false) => {}
            Some(true) => sets.iter_mut().for_each(|v| v.push(edge)),
            None => {
                assert!(sets.len() < 1 << 16, "too many switches with x/z control");
                let mut on = sets.clone();
                on.iter_mut().for_each(|v| v.push(edge));
                sets.append(&mut on);
            }
        }
    }
    sets
}

// ---------------------------------------------------------------------------------------------
// 性質の検査 (方法 1 と検査器が使う)
// ---------------------------------------------------------------------------------------------

/// 辺を両向きにした `(来る側, 着く側, 種類)`。
fn arcs(edges: &[Edge]) -> impl Iterator<Item = Edge> {
    edges.iter().flat_map(|&(a, b, k)| [(a, b, k), (b, a, k)])
}

/// (P1): 各節点の強さが、自分の源と、隣から減衰して来る強さの最大に等しいか。違う節点を返す。
fn violates_p1(net: &Definite, edges: &[Edge], s: &[i8]) -> Option<usize> {
    let mut want: Vec<i8> = net.src.iter().map(|p| p.abs()).collect();
    for (m, n, k) in arcs(edges) {
        if !net.fixed[n] {
            want[n] = want[n].max(k.reduce_level(s[m]));
        }
    }
    (0..s.len()).find(|&n| s[n] != want[n])
}

/// `(S, D)` が (P1')・(P1)・(P2)・(P3) を全部満たすかを、式に代入して調べる。
/// `support = false` なら (P3) を調べない ((P3) が効いていることのテスト用)。
fn check_properties(
    net: &Definite,
    edges: &[Edge],
    sol: &[State],
    support: bool,
) -> Result<(), String> {
    let n_nodes = sol.len();
    let s: Vec<i8> = sol.iter().map(|x| x.0).collect();
    if let Some(n) = (0..n_nodes).find(|&n| (sol[n].0 > 0) != (sol[n].1 != 0)) {
        return Err(format!("node {n}: (P1') strength and sides disagree"));
    }
    if let Some(n) = violates_p1(net, edges, &s) {
        return Err(format!("node {n}: (P1) strength {} is wrong", s[n]));
    }

    // (P2) A(n) = S(n) に等しい強さで来るものの側。
    let mut arrived: Vec<Sides> = (0..n_nodes)
        .map(|n| {
            if net.src[n].abs() == s[n] {
                side_of(net.src[n])
            } else {
                0
            }
        })
        .collect();
    for (m, n, k) in arcs(edges) {
        if !net.fixed[n] && s[n] > 0 && k.reduce_level(s[m]) == s[n] {
            arrived[n] |= sol[m].1;
        }
    }
    for n in 0..n_nodes {
        let want = if net.fixed[n] {
            side_of(net.src[n])
        } else {
            settle_sides(net.kind[n], arrived[n])
        };
        if sol[n].1 != want {
            return Err(format!("node {n}: (P2) the set of sides is wrong"));
        }
    }

    // (P3) 源を 0 段として、(P1) の等号が成り立つ辺で段数を付ける。段数の付かない側はエコー。
    if support {
        let mut numbered: Vec<Sides> = (0..n_nodes)
            .map(|n| {
                if net.src[n].abs() == s[n] {
                    side_of(net.src[n]) & sol[n].1
                } else {
                    0
                }
            })
            .collect();
        loop {
            let prev = numbered.clone();
            for (m, n, k) in arcs(edges) {
                if k.reduce_level(s[m]) == s[n] {
                    numbered[n] |= prev[m] & sol[n].1;
                }
            }
            if numbered == prev {
                break;
            }
        }
        if let Some(n) = (0..n_nodes).find(|&n| numbered[n] != sol[n].1) {
            return Err(format!("node {n}: (P3) a side has no supporting source"));
        }
    }
    Ok(())
}

/// 方法 1: `(S, D)` の全割り当てのうち性質を満たすもの。`S` だけで決まる (P1) を先に調べるが、
/// 値の伝搬や探索はしない。
fn solutions_by_properties(net: &Definite, edges: &[Edge], support: bool) -> Vec<Vec<State>> {
    let n = net.src.len();
    assert!(n <= 4, "network too large for the property enumeration");
    let mut out = Vec::new();
    for_each_choice(&vec![(0..=7).collect(); n], &mut |s| {
        if violates_p1(net, edges, s).is_some() {
            return;
        }
        // (P1') により S = 0 なら空、S > 0 なら空でない 3 通り。
        let sides: Vec<Vec<i8>> = s
            .iter()
            .map(|&s| if s == 0 { vec![0] } else { vec![1, 2, 3] })
            .collect();
        for_each_choice(&sides, &mut |d| {
            let sol: Vec<State> = s.iter().zip(d).map(|(&s, &d)| (s, d as Sides)).collect();
            if check_properties(net, edges, &sol, support).is_ok() {
                out.push(sol);
            }
        });
    });
    out
}

// ---------------------------------------------------------------------------------------------
// 方法 2: 単純な経路の列挙
// ---------------------------------------------------------------------------------------------

/// 単純な経路 (同じ節点を 2 度通らない) 1 本。`parent` は最後の 1 段を除いた経路の番号 (必ず自分より前)。
struct Path {
    parent: Option<(usize, RefSwitchKind)>,
    end: usize,
}

/// 全節点から始まる単純な経路の全部 (長さ 0 の経路を含む)。
fn simple_paths(n_nodes: usize, edges: &[Edge]) -> Vec<Path> {
    fn extend(edges: &[Edge], me: usize, visited: &mut Vec<usize>, out: &mut Vec<Path>) {
        let end = out[me].end;
        for (from, to, k) in arcs(edges) {
            if from == end && !visited.contains(&to) {
                out.push(Path {
                    parent: Some((me, k)),
                    end: to,
                });
                visited.push(to);
                extend(edges, out.len() - 1, visited, out);
                visited.pop();
            }
        }
    }
    let mut out = Vec::new();
    for start in 0..n_nodes {
        out.push(Path {
            parent: None,
            end: start,
        });
        extend(edges, out.len() - 1, &mut vec![start], &mut out);
    }
    out
}

/// 方法 2: 経路の強さの最大が `S`、全節点で `S` に並び `wand`/`wor` で止められない経路の側が `D`。
fn solutions_by_paths(net: &Definite, paths: &[Path]) -> Vec<Vec<State>> {
    let n_nodes = net.src.len();
    // 経路の (終点での強さ, 源の側)。固定された節点には源としてしか現れない (中継しない)。
    let mut carried: Vec<State> = Vec::with_capacity(paths.len());
    let mut s = vec![0i8; n_nodes];
    for p in paths {
        let c = match p.parent {
            None => (net.src[p.end].abs(), side_of(net.src[p.end])),
            Some(_) if net.fixed[p.end] => (0, 0),
            Some((q, k)) => (k.reduce_level(carried[q].0), carried[q].1),
        };
        s[p.end] = s[p.end].max(c.0);
        carried.push(c);
    }

    // `wand`/`wor` の節点の側は {0}/{1} を仮定して全部試し、(P2) と合うものだけを残す。
    let guesses: Vec<Vec<i8>> = (0..n_nodes)
        .map(|n| {
            if net.kind[n] == RefWired::Wire || net.fixed[n] || s[n] == 0 {
                vec![3]
            } else {
                vec![1, 2]
            }
        })
        .collect();
    let mut out = Vec::new();
    let mut passes = vec![false; paths.len()];
    for_each_choice(&guesses, &mut |guess| {
        let mut arrived = vec![0 as Sides; n_nodes];
        for (i, p) in paths.iter().enumerate() {
            let (strength, side) = carried[i];
            let alive =
                strength > 0 && strength == s[p.end] && p.parent.is_none_or(|(q, _)| passes[q]);
            if alive {
                arrived[p.end] |= side;
            }
            passes[i] = alive && guess[p.end] as Sides & side != 0;
        }
        let sol: Vec<State> = (0..n_nodes)
            .map(|n| (s[n], settle_sides(net.kind[n], arrived[n])))
            .collect();
        if (0..n_nodes).all(|n| guess[n] == 3 || sol[n].1 == guess[n] as Sides) {
            out.push(sol);
        }
    });
    out
}

// ---------------------------------------------------------------------------------------------
// 世界の列挙と電荷 (§4.9.1、§4.9.2)
// ---------------------------------------------------------------------------------------------

/// 確定した網の解き方。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Method {
    Properties,
    Paths,
}

/// 1 組のオンの辺と、その単純な経路 (方法 2 だけが使う)。
struct EdgeSet {
    edges: Vec<Edge>,
    paths: Vec<Path>,
}

impl EdgeSet {
    fn solutions(&self, method: Method, net: &Definite) -> Vec<Vec<State>> {
        let sols = match method {
            Method::Properties => solutions_by_properties(net, &self.edges, true),
            Method::Paths => solutions_by_paths(net, &self.paths),
        };
        // §4.9.1「存在と一意性」の 4。
        assert!(!sols.is_empty(), "every network has a solution");
        sols
    }
}

/// 駆動だけの解 (§4.9.2 の 1)。
struct Drive {
    /// `d(n)`。
    value: Vec<RefSVal>,
    /// 辺の組ごとの、「駆動されていない節点」の集合の全種類。
    undriven: Vec<(EdgeSet, BTreeSet<Vec<bool>>)>,
}

fn join(acc: &mut Option<RefSVal>, v: RefSVal) {
    *acc = Some(acc.map_or(v, |old| old.hull(v)));
}

/// 駆動の世界を全部解く。`all_points` なら `own` の範囲の中間の点も選ぶ (中間の点が要らないことのテスト用)。
fn solve_drive(
    method: Method,
    nodes: &[RefNetNode],
    switches: &[RefSwitch],
    all_points: bool,
) -> Drive {
    check_nodes(nodes);
    check_terminals(nodes.len(), switches);
    let choices: Vec<Vec<i8>> = nodes
        .iter()
        .map(|n| match n.forced {
            Some(RefLogic::Zero) => vec![-6],
            Some(RefLogic::One) => vec![6],
            Some(RefLogic::X) => vec![-6, 6],
            Some(RefLogic::Z) => vec![0],
            None => {
                let (lo, hi) = (n.own.lo(), n.own.hi());
                n.own
                    .points()
                    .filter(|&p| all_points || p == lo || p == hi || p == 0)
                    .collect()
            }
        })
        .collect();
    let mut value = vec![None; nodes.len()];
    let mut undriven = Vec::new();
    for edges in all_edge_sets(switches) {
        let paths = match method {
            Method::Paths => simple_paths(nodes.len(), &edges),
            Method::Properties => Vec::new(),
        };
        let set = EdgeSet { edges, paths };
        let mut patterns = BTreeSet::new();
        for_each_choice(&choices, &mut |src| {
            let net = Definite {
                kind: nodes.iter().map(|n| n.kind).collect(),
                src: src.to_vec(),
                fixed: nodes.iter().map(|n| n.forced.is_some()).collect(),
            };
            for sol in set.solutions(method, &net) {
                for (acc, &st) in value.iter_mut().zip(&sol) {
                    join(acc, state_value(st));
                }
                patterns.insert(
                    sol.iter()
                        .zip(nodes)
                        .map(|(st, n)| st.0 == 0 && n.forced.is_none())
                        .collect(),
                );
            }
        });
        undriven.push((set, patterns));
    }
    Drive {
        value: value
            .into_iter()
            .map(|v| v.expect("at least one world"))
            .collect(),
        undriven,
    }
}

/// 電荷の網の解 `c(n)` (§4.9.2 の 2)。`held` は `trireg` の今の電荷。
fn solve_charge(
    method: Method,
    nodes: &[RefNetNode],
    drive: &Drive,
    held: &[Option<RefLogic>],
) -> Vec<Option<RefSVal>> {
    let mut shared = vec![None; nodes.len()];
    for (set, patterns) in &drive.undriven {
        for undriven in patterns {
            let choices: Vec<Vec<i8>> = (0..nodes.len())
                .map(|n| match (undriven[n], nodes[n].charge, held[n]) {
                    (true, Some((cap, _)), Some(v)) => match v {
                        RefLogic::Zero => vec![-cap],
                        RefLogic::One => vec![cap],
                        _ => vec![-cap, cap],
                    },
                    _ => vec![0],
                })
                .collect();
            for_each_choice(&choices, &mut |src| {
                // 駆動されている節点は網から切り離す。
                let net = Definite {
                    kind: nodes.iter().map(|n| n.kind).collect(),
                    src: src.to_vec(),
                    fixed: undriven.iter().map(|&u| !u).collect(),
                };
                for sol in set.solutions(method, &net) {
                    for n in (0..nodes.len()).filter(|&n| undriven[n]) {
                        join(&mut shared[n], state_value(sol[n]));
                    }
                }
            });
        }
    }
    shared
}

/// 駆動の値と電荷の値を合わせる (§4.9.2 の 3)。
fn merge_charge(node: &RefNetNode, d: RefSVal, c: Option<RefSVal>) -> RefSVal {
    let Some(c) = c else { return d };
    if d == RefSVal::HIZ {
        return c;
    }
    let r = [d.lo(), d.hi()]
        .into_iter()
        .filter(|&p| p != 0)
        .fold(c, |acc, p| acc.hull(RefSVal::at(p)));
    match node.charge {
        Some((cap, _)) => r.hull(charge_value(cap, r.to_logic())),
        None => r,
    }
}

/// 4 値 0/1/x を容量の強さで表した値。
fn charge_value(cap: i8, v: RefLogic) -> RefSVal {
    let s = RefStrength::from_level(cap);
    from_logic(v, s, s)
}

/// 値を `trireg` が保持する 4 値にする。z になるのは z の上書きのときだけで、x を保つ (§4.9.6)。
fn held_value(v: RefSVal) -> RefLogic {
    match v.to_logic() {
        RefLogic::Z => RefLogic::X,
        l => l,
    }
}

fn solve_with(
    method: Method,
    nodes: &[RefNetNode],
    switches: &[RefSwitch],
    settle: bool,
) -> RefNetSolution {
    let drive = solve_drive(method, nodes, switches, false);
    let solve = |held: &[Option<RefLogic>]| {
        let shared = solve_charge(method, nodes, &drive, held);
        let values: Vec<RefSVal> = (0..nodes.len())
            .map(|n| merge_charge(&nodes[n], drive.value[n], shared[n]))
            .collect();
        (values, shared)
    };
    let held_of = |values: &[RefSVal]| -> Vec<Option<RefLogic>> {
        nodes
            .iter()
            .zip(values)
            .map(|(n, &v)| n.charge.map(|_| held_value(v)))
            .collect()
    };

    let first: Vec<Option<RefLogic>> = nodes.iter().map(|n| n.charge.map(|c| c.1)).collect();
    let (mut values, mut shared) = solve(&first);
    let mut held = held_of(&values);
    let mut extra_solves = 0;
    loop {
        if !settle {
            break;
        }
        let (v, c) = solve(&held);
        if v == values {
            break;
        }
        extra_solves += 1;
        (values, shared) = (v, c);
        // 2 回目の解き直しからは、前の電荷と新しい 4 値の hull (違えば x) を次の電荷にする。
        for (h, new) in held.iter_mut().zip(held_of(&values)) {
            if *h != new {
                *h = Some(RefLogic::X);
            }
        }
    }
    RefNetSolution {
        held: held_of(&values),
        values,
        drive: drive.value,
        shared,
        extra_solves,
    }
}

/// 与えた電荷での 1 回分の解 (§4.9.2 の 1〜3)。世界の列挙と単純な経路の列挙 (方法 2)。
///
/// 費用は「世界の数 × 経路の数」に比例する。節点 ≤ 6、スイッチ ≤ 7 程度の網に使う。
///
/// # Panics
/// スイッチの端子が範囲外、節点が 16 個より多い、または電荷の指定が正しくない場合。
pub fn solve_network_worlds(nodes: &[RefNetNode], switches: &[RefSwitch]) -> Vec<RefSVal> {
    solve_with(Method::Paths, nodes, switches, false).values
}

/// 電荷が落ち着くまで解き直した解 (§4.9.2 の「収束」)。runtime との差分テストの期待値。
///
/// # Panics
/// [`solve_network_worlds`] と同じ。
pub fn settle_network(nodes: &[RefNetNode], switches: &[RefSwitch]) -> Vec<RefSVal> {
    settle_network_detail(nodes, switches).values
}

/// [`settle_network`] と同じ解を、駆動だけの値・電荷の値・次に保持する 4 値と一緒に返す。
///
/// # Panics
/// [`solve_network_worlds`] と同じ。
pub fn settle_network_detail(nodes: &[RefNetNode], switches: &[RefSwitch]) -> RefNetSolution {
    solve_with(Method::Paths, nodes, switches, true)
}

/// [`solve_network_worlds`] と同じ値を、性質の総当たり (方法 1) で求める。
///
/// # Panics
/// 節点が 4 個より多い場合と、[`solve_network_worlds`] と同じ場合。
pub fn solve_network_properties(nodes: &[RefNetNode], switches: &[RefSwitch]) -> Vec<RefSVal> {
    solve_with(Method::Properties, nodes, switches, false).values
}

/// 確定した網 (選ぶものの無い網) を取り出す。確定していなければ panic。
fn definite(nodes: &[RefNetNode], switches: &[RefSwitch]) -> (Definite, Vec<Edge>) {
    check_terminals(nodes.len(), switches);
    let src = nodes
        .iter()
        .map(|n| match n.forced {
            Some(v) => {
                assert!(v != RefLogic::X, "the network has an x override");
                from_logic(v, RefStrength::Strong, RefStrength::Strong).lo()
            }
            None => {
                assert!(n.own.is_point(), "the network has an ambiguous driver");
                n.own.lo()
            }
        })
        .collect();
    let edges = switches
        .iter()
        .filter(|s| {
            s.kind
                .conduction(s.ctl)
                .expect("the network has an x/z control")
        })
        .map(|s| (s.a, s.b, s.kind))
        .collect();
    let net = Definite {
        kind: nodes.iter().map(|n| n.kind).collect(),
        src,
        fixed: nodes.iter().map(|n| n.forced.is_some()).collect(),
    };
    (net, edges)
}

/// 解の集合を、順序に依らない形にする。
fn solution_set(sols: Vec<Vec<State>>) -> Vec<Vec<RefSVal>> {
    let set: BTreeSet<Vec<State>> = sols.into_iter().collect();
    set.into_iter()
        .map(|sol| sol.into_iter().map(state_value).collect())
        .collect()
}

/// 確定した網の駆動だけの解 (§4.9.1) の全部を、性質の総当たり (方法 1) で求める。電荷は見ない。
///
/// 返す順は [`list_path_solutions`] と同じなので、そのまま比べられる。
///
/// # Panics
/// 節点が 4 個より多い、または網が確定していない (曖昧な `own`、x の上書き、制御 x/z) 場合。
pub fn check_all_solutions(nodes: &[RefNetNode], switches: &[RefSwitch]) -> Vec<Vec<RefSVal>> {
    let (net, edges) = definite(nodes, switches);
    solution_set(solutions_by_properties(&net, &edges, true))
}

/// [`check_all_solutions`] と同じ解の集合を、単純な経路の列挙 (方法 2) で求める。
///
/// # Panics
/// 網が確定していない場合。
pub fn list_path_solutions(nodes: &[RefNetNode], switches: &[RefSwitch]) -> Vec<Vec<RefSVal>> {
    let (net, edges) = definite(nodes, switches);
    solution_set(solutions_by_paths(&net, &simple_paths(nodes.len(), &edges)))
}

/// 答えの検査器 (plan §3.8): 値 `values` が確定した網の解なら真。節点 200 程度の網に使える。
///
/// 解を求めず、与えられた値を性質に代入するだけで確かめる。`wire` 系と `wand` だけ、または `wire` 系と `wor` だけの
/// 網では解が一意 (§4.9.1) なので、真なら値は正しい。電荷 (0/1) と x でない上書きも扱う。
///
/// 確かめるのは与えた電荷での 1 回分の解 ([`solve_network_worlds`])。`wire` 系だけの確定した網では
/// [`settle_network`] の値と同じ。`wand`/`wor` と電荷が両方ある網では、解き直しで値が変わることがある
/// (例 `trireg Me1 –tran– trireg Me0 –tran– wor`: `wor` は 1 回目 `Me1`、電荷が x になった後は `MeX`)。
///
/// # Panics
/// 網が確定していない (曖昧な `own`、x の上書き、制御 x/z、x の電荷)、`wand` と `wor` が両方ある、
/// または `values` の長さが節点の数と違う場合。
pub fn verify_solution(nodes: &[RefNetNode], switches: &[RefSwitch], values: &[RefSVal]) -> bool {
    explain_solution(nodes, switches, values).is_ok()
}

/// [`verify_solution`] と同じ検査をして、合わないときは最初に見つけた違反を返す。
///
/// # Errors
/// `values` が解でない場合、違反した節点と性質の説明。
///
/// # Panics
/// [`verify_solution`] と同じ。
pub fn explain_solution(
    nodes: &[RefNetNode],
    switches: &[RefSwitch],
    values: &[RefSVal],
) -> Result<(), String> {
    assert_eq!(nodes.len(), values.len(), "one value per node");
    assert!(
        !(nodes.iter().any(|n| n.kind == RefWired::Wand)
            && nodes.iter().any(|n| n.kind == RefWired::Wor)),
        "the solution may not be unique with both wand and wor"
    );
    let (net, edges) = definite(nodes, switches);
    let mut states = Vec::with_capacity(values.len());
    for (n, &v) in values.iter().enumerate() {
        states.push(value_state(v).ok_or(format!("node {n}: not a value of a definite network"))?);
    }

    // 駆動が届く節点の印。印の間違いは下の (P1) で必ず見つかる (届くのに S = 0、またはその逆になる)。
    let mut driven: Vec<bool> = net.src.iter().map(|&p| p != 0).collect();
    loop {
        let prev = driven.clone();
        for (m, n, _) in arcs(&edges) {
            driven[n] |= prev[m] && !net.fixed[n];
        }
        if driven == prev {
            break;
        }
    }

    // 1. 駆動だけの解 (§4.9.2 の 1)。駆動されていない節点は HiZ。
    let sol: Vec<State> = (0..nodes.len())
        .map(|n| if driven[n] { states[n] } else { (0, 0) })
        .collect();
    check_properties(&net, &edges, &sol, true).map_err(|e| format!("drive: {e}"))?;

    // 2. 駆動されていない節点だけの、電荷の網の解 (§4.9.2 の 2)。
    let isolated: Vec<bool> = (0..nodes.len())
        .map(|n| driven[n] || net.fixed[n])
        .collect();
    let src = nodes
        .iter()
        .zip(&isolated)
        .map(|(n, &iso)| match n.charge {
            Some((cap, v)) if !iso => {
                let c = charge_value(cap, v);
                assert!(c.is_point(), "the network has an x charge");
                c.lo()
            }
            _ => 0,
        })
        .collect();
    let sol: Vec<State> = (0..nodes.len())
        .map(|n| if driven[n] { (0, 0) } else { states[n] })
        .collect();
    let net = Definite {
        kind: net.kind,
        src,
        fixed: isolated,
    };
    check_properties(&net, &edges, &sol, true).map_err(|e| format!("charge: {e}"))
}

/// 縮めたネットの解 (plan §3.8 の 3、E-1): オンのスイッチでつながった節点を 1 本のネットに縮め、その全ドライバを
/// §3.2 の組み合わせ ([`resolve`]) で解く。制御 x/z はオン/オフの全組の hull。
///
/// 抵抗の無いスイッチだけで supply が無ければ、スイッチは強さを変えないので、つながった節点は 1 本のネットと同じ。
/// §4.9.1 の性質に依らない基準になる。
///
/// # Panics
/// 抵抗のあるスイッチ、supply の強さの `own`、電荷、上書きがある場合、または配線の種類が 1 つでない場合。
pub fn solve_by_merging(nodes: &[RefNetNode], switches: &[RefSwitch]) -> Vec<RefSVal> {
    check_terminals(nodes.len(), switches);
    assert!(
        switches.iter().all(|s| !s.kind.is_resistive()),
        "resistive switches change the strength"
    );
    for n in nodes {
        assert!(n.kind == nodes[0].kind, "more than one kind of net");
        assert!(n.own.lo() > -7 && n.own.hi() < 7, "supply is not allowed");
        assert!(
            n.charge.is_none() && n.forced.is_none(),
            "charge and override are not allowed"
        );
    }
    let mut out = vec![None; nodes.len()];
    for edges in all_edge_sets(switches) {
        // 同じネットの節点には同じ名前 (節点の番号) を付ける。
        let mut net_of: Vec<usize> = (0..nodes.len()).collect();
        for (a, b, _) in edges {
            let (keep, gone) = (net_of[a], net_of[b]);
            for name in &mut net_of {
                if *name == gone {
                    *name = keep;
                }
            }
        }
        for (n, acc) in out.iter_mut().enumerate() {
            let drivers: Vec<RefSVal> = (0..nodes.len())
                .filter(|&m| net_of[m] == net_of[n])
                .map(|m| nodes[m].own)
                .collect();
            join(acc, resolve(nodes[n].kind, &drivers));
        }
    }
    out.into_iter()
        .map(|v| v.expect("at least one switch setting"))
        .collect()
}

#[cfg(test)]
mod tests {
    //! 公開 API から見えない部分のテスト。固定の網と乱数の照合は `tests/switch_net.rs`。
    use super::*;
    use RefSwitchKind::*;

    #[test]
    fn conduction_table() {
        // §28.8: tranif1 は制御 1 でオン、tranif0 は制御 0 でオン、x/z は不定。tran は常にオン。
        use RefLogic::{One, X, Z, Zero};
        assert_eq!(Tranif1.conduction(One), Some(true));
        assert_eq!(Tranif1.conduction(Zero), Some(false));
        assert_eq!(Rtranif0.conduction(Zero), Some(true));
        assert_eq!(Tranif0.conduction(Z), None);
        assert_eq!(Rtran.conduction(X), Some(true));
        assert!(Rtran.is_resistive() && !Tranif1.is_resistive());
    }

    #[test]
    fn support_excludes_echo() {
        // 駆動の無い `tran` の輪 (W-19)。(P3) を外すと「どこからも来ていない値」が解になる。
        let net = Definite {
            kind: vec![RefWired::Wire; 3],
            src: vec![0; 3],
            fixed: vec![false; 3],
        };
        let edges = [(0, 1, Tran), (1, 2, Tran), (2, 0, Tran)];
        assert_eq!(
            solutions_by_properties(&net, &edges, true),
            [vec![(0, 0); 3]]
        );
        // 強さ 1〜6 (7 は `tran` で 6 に下がる) × 側 3 通りと、HiZ。
        assert_eq!(
            solutions_by_properties(&net, &edges, false).len(),
            6 * 3 + 1
        );
    }

    #[test]
    fn simple_paths_of_triangle() {
        // 三角形: 長さ 0 が 3 本、1 が 6 本、2 が 6 本。同じ端子の 2 個のスイッチは別の経路。
        let tri = [(0, 1, Tran), (1, 2, Rtran), (2, 0, Tran)];
        assert_eq!(simple_paths(3, &tri).len(), 15);
        assert_eq!(simple_paths(2, &[(0, 1, Tran), (0, 1, Rtran)]).len(), 6);
        assert_eq!(simple_paths(1, &[(0, 0, Tran)]).len(), 1);
    }

    #[test]
    fn middle_points_are_not_needed() {
        // §4.9.1 の世界は `own` の両端と HiZ だけを選ぶ。範囲の全点を選んでも hull は同じ。
        let all = RefSVal::all();
        let mut seed = 0x5eed_u64;
        let mut rng = |n: usize| {
            // xorshift64
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 20) as usize % n
        };
        for _ in 0..150 {
            let nodes: Vec<RefNetNode> = (0..3)
                .map(|_| RefNetNode::new(RefWired::ALL[rng(3)], all[rng(120)]))
                .collect();
            let sws: Vec<RefSwitch> = (0..3)
                .map(|_| RefSwitch {
                    kind: RefSwitchKind::ALL[rng(6)],
                    a: rng(3),
                    b: rng(3),
                    ctl: RefLogic::ALL[rng(4)],
                })
                .collect();
            assert_eq!(
                solve_drive(Method::Paths, &nodes, &sws, true).value,
                solve_drive(Method::Paths, &nodes, &sws, false).value,
                "{nodes:?} {sws:?}"
            );
        }
    }
}
