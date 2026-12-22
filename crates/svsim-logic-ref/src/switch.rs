//! スイッチ網の**古い**参照モデル (M2-T2)。**T11b で消す** (M2-T11b がこのファイルごと消す)。
//!
//! v1.8 までの定義 (源ごとの伝搬) で書いてあり、途中の節点で負けた値も先へ通すので、今の定義
//! (plan (M2) v1.9 以降の §4.9.1) とは値が違うことがある (例 `St1 –tran– supply0 –tran– c`)。
//! 正しい参照モデルは [`crate::switch_net`]。svsim-runtime の T11 のテストが使っている間だけ残す。
//!
//! 古い定義: 各ドライバ源の範囲の**全点**の選び方と、制御 x/z のスイッチの
//! **オン/オフの全組み合わせ**について、曖昧でない網の値を求め、各節点の結果の hull を取る。
//!
//! 曖昧でない網の値 (1 つの選び方について):
//! 1. 源 = HiZ でない点を選んだ節点。源ごとに、オンのスイッチだけを通る経路で各節点に届く
//!    **最も強い強さ** を求める。スイッチを 1 つ通るたびに、`tran`/`tranif` は
//!    [`reduce_nonresistive_level`](crate::strength::reduce_nonresistive_level)、`rtran`/`rtranif` は [`reduce_resistive_level`](crate::strength::reduce_resistive_level) で強さが下がる。
//!    源自身には強さそのままで届く。
//! 2. 各節点の値 = 届いた全源の点 (値の側は源の点の側) を、その節点の配線の種類で
//!    [`comb`] により畳み込んだもの (源の節点番号の順。何も届かなければ HiZ)。
//!
//! 電荷の共有 (trireg、plan §4.9 の 5) はこの定義の外なので扱わない (test-plan §7 の W-11)。
//!
//! 費用は「各節点の範囲の点の数の積 × 2^(制御 x/z のスイッチの数)」に比例する。小さな網
//! (節点 ≤ 6、スイッチ ≤ 6 程度、plan §3.8) だけに使う。

use crate::strength::{RefSVal, RefWired, comb};
pub use crate::switch_net::{RefSwitch, RefSwitchKind};

/// 網の節点 1 個 (古い参照モデル用。**T11b で消す**。新しい形は [`crate::switch_net::RefNetNode`])。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RefNode {
    /// 節点の配線の種類 (節点の値を求める畳み込みに使う)。
    pub kind: RefWired,
    /// 節点自身のドライバの値 (その節点のドライバと暗黙のドライバの組み合わせ。無ければ HiZ)。
    pub own: RefSVal,
}

/// 1 つの源の点 `pos` (符号付きの位置、≠ 0) が、オンの辺 `on` を通って各節点に届く最も強い強さ
/// (届かなければ 0)。
fn reach(n_nodes: usize, on: &[(usize, usize, RefSwitchKind)], src: usize, pos: i8) -> Vec<i8> {
    let mut best = vec![0i8; n_nodes];
    best[src] = pos.abs();
    // 強さは有界で単調に増えるだけなので、変化が無くなるまで緩和すれば最大値に収束する。
    loop {
        let mut changed = false;
        for &(a, b, k) in on {
            for (from, to) in [(a, b), (b, a)] {
                if best[from] > 0 {
                    let cand = k.reduce_level(best[from]);
                    if cand > best[to] {
                        best[to] = cand;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            return best;
        }
    }
}

/// 曖昧でない網の値 (1 つの選び方): `choice[n]` は節点 n の選んだ点 (0 = 駆動しない)。
fn solve_unambiguous(
    nodes: &[RefNode],
    on: &[(usize, usize, RefSwitchKind)],
    choice: &[i8],
) -> Vec<RefSVal> {
    let mut val = vec![RefSVal::HIZ; nodes.len()];
    for (src, &pos) in choice.iter().enumerate() {
        if pos == 0 {
            continue;
        }
        let best = reach(nodes.len(), on, src, pos);
        for (m, &s) in best.iter().enumerate() {
            if s > 0 {
                let arrived = RefSVal::at(pos.signum() * s);
                val[m] = comb(nodes[m].kind, val[m], arrived);
            }
        }
    }
    val
}

/// スイッチ網の古い定義の総当たりの解。**T11b で消す**
/// (代わりは [`crate::switch_net::solve_network_worlds`] と [`crate::switch_net::settle_network`])。
/// 戻り値は節点ごとの値 (節点の番号順)。
///
/// 各節点の `own` の範囲の全点 × 制御 x/z のスイッチのオン/オフの全組み合わせについて
/// 曖昧でない網の値を求め、節点ごとに hull を取る。オフのスイッチは通らない。
///
/// # Panics
/// スイッチの端子が節点の範囲外の場合、または組み合わせの数が 2^32 を超える場合。
pub fn solve_network_bruteforce(nodes: &[RefNode], switches: &[RefSwitch]) -> Vec<RefSVal> {
    for s in switches {
        assert!(
            s.a < nodes.len() && s.b < nodes.len(),
            "switch terminal out of range"
        );
    }
    let mut fixed_on = Vec::new();
    let mut unknown = Vec::new();
    for s in switches {
        match s.kind.conduction(s.ctl) {
            Some(true) => fixed_on.push((s.a, s.b, s.kind)),
            Some(false) => {}
            None => unknown.push((s.a, s.b, s.kind)),
        }
    }
    let point_lists: Vec<Vec<i8>> = nodes.iter().map(|n| n.own.points().collect()).collect();
    let mut total: u64 = 1u64 << unknown.len();
    for l in &point_lists {
        total = total.saturating_mul(l.len() as u64);
    }
    assert!(total <= 1u64 << 32, "network too large for brute force");

    let mut result: Vec<Option<RefSVal>> = vec![None; nodes.len()];
    let mut idx = vec![0usize; nodes.len()];
    loop {
        let choice: Vec<i8> = idx.iter().zip(&point_lists).map(|(&i, l)| l[i]).collect();
        for mask in 0u64..(1u64 << unknown.len()) {
            let mut on = fixed_on.clone();
            for (j, &e) in unknown.iter().enumerate() {
                if mask >> j & 1 == 1 {
                    on.push(e);
                }
            }
            let val = solve_unambiguous(nodes, &on, &choice);
            for (r, v) in result.iter_mut().zip(val) {
                *r = Some(r.map_or(v, |old| old.hull(v)));
            }
        }
        // 混合基数の次の選び方。
        let mut n = 0;
        loop {
            if n == nodes.len() {
                return result
                    .into_iter()
                    .map(|r| r.unwrap_or(RefSVal::HIZ))
                    .collect();
            }
            idx[n] += 1;
            if idx[n] < point_lists[n].len() {
                break;
            }
            idx[n] = 0;
            n += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    //! test-plan §7.2 の W-1〜W-10、W-12 (W-11 は電荷の共有で、この定義の外)。節点はすべて `wire`。
    use super::*;
    use crate::strength::{format_strength, parse_strength};
    use crate::switch_net::{RefNetNode, solve_network_worlds};
    use crate::value::RefLogic;
    use RefLogic::{One as L1, X as LX, Z as LZ, Zero as L0};
    use RefSwitchKind::*;

    fn node(own: &str) -> RefNode {
        RefNode {
            kind: RefWired::Wire,
            own: parse_strength(own),
        }
    }

    fn sw(kind: RefSwitchKind, a: usize, b: usize) -> RefSwitch {
        RefSwitch {
            kind,
            a,
            b,
            ctl: RefLogic::X,
        }
    }

    fn swc(kind: RefSwitchKind, a: usize, b: usize, ctl: RefLogic) -> RefSwitch {
        RefSwitch { kind, a, b, ctl }
    }

    fn check(id: &str, nodes: &[RefNode], switches: &[RefSwitch], want: &[&str]) {
        let got: Vec<String> = solve_network_bruteforce(nodes, switches)
            .into_iter()
            .map(format_strength)
            .collect();
        assert_eq!(got, want, "{id}");
    }

    #[test]
    fn w1_tran_rtran_chain() {
        // a=St1 –tran– b –rtran– c –rtran– d –rtran– e [V-86]。
        let n = [
            node("St1"),
            node("HiZ"),
            node("HiZ"),
            node("HiZ"),
            node("HiZ"),
        ];
        let s = [
            sw(Tran, 0, 1),
            sw(Rtran, 1, 2),
            sw(Rtran, 2, 3),
            sw(Rtran, 3, 4),
        ];
        check("W-1", &n, &s, &["St1", "St1", "Pu1", "We1", "Me1"]);
    }

    #[test]
    fn w2_supply_through_tran_rtran() {
        // a=Su1 (supply1) –tran– b –rtran– c [V-86]。
        let n = [node("Su1"), node("HiZ"), node("HiZ")];
        let s = [sw(Tran, 0, 1), sw(Rtran, 1, 2)];
        check("W-2", &n, &s, &["Su1", "St1", "Pu1"]);
    }

    #[test]
    fn w3_tranif1_with_pulldown() {
        // a=St1 –tranif1(ctl)– b (pulldown)。ctl x/z は [V-87]。
        let n = [node("St1"), node("Pu0")];
        check("W-3 ctl=0", &n, &[swc(Tranif1, 0, 1, L0)], &["St1", "Pu0"]);
        check("W-3 ctl=1", &n, &[swc(Tranif1, 0, 1, L1)], &["St1", "St1"]);
        check("W-3 ctl=x", &n, &[swc(Tranif1, 0, 1, LX)], &["St1", "56X"]);
        check("W-3 ctl=z", &n, &[swc(Tranif1, 0, 1, LZ)], &["St1", "56X"]);
    }

    #[test]
    fn w4_tran_conflict() {
        let n = [node("St0"), node("HiZ"), node("St1")];
        let s = [sw(Tran, 0, 1), sw(Tran, 1, 2)];
        check("W-4", &n, &s, &["StX", "StX", "StX"]);
    }

    #[test]
    fn w5_rtran_then_tran() {
        // [V-86]: a は c の St1 が rtran で Pu1 に下がって St0 に負ける。
        let n = [node("St0"), node("HiZ"), node("St1")];
        let s = [sw(Rtran, 0, 1), sw(Tran, 1, 2)];
        check("W-5", &n, &s, &["St0", "St1", "St1"]);
    }

    #[test]
    fn w6_tranif0_ctl_x() {
        let n = [node("We0"), node("Pu1")];
        check("W-6", &n, &[swc(Tranif0, 0, 1, LX)], &["35X", "Pu1"]);
    }

    #[test]
    fn w7_rtranif1_ctl_x() {
        let n = [node("Su1"), node("HiZ")];
        check("W-7", &n, &[swc(Rtranif1, 0, 1, LX)], &["Su1", "PuH"]);
    }

    #[test]
    fn w8_diamond() {
        // a=St1; a –rtran– b –rtran– d; a –tran– c –rtran– d。節点 a=0, b=1, c=2, d=3。
        let n = [node("St1"), node("HiZ"), node("HiZ"), node("HiZ")];
        let s = [
            sw(Rtran, 0, 1),
            sw(Rtran, 1, 3),
            sw(Tran, 0, 2),
            sw(Rtran, 2, 3),
        ];
        check("W-8", &n, &s, &["St1", "Pu1", "St1", "Pu1"]);
    }

    #[test]
    fn w9_two_tranif_ctl_x() {
        let n = [node("St1"), node("HiZ"), node("We0")];
        let s = [swc(Tranif1, 0, 1, LX), swc(Tranif1, 1, 2, LX)];
        check("W-9", &n, &s, &["St1", "36X", "36X"]);
    }

    #[test]
    fn w10_ambiguous_source() {
        // a=StL (bufif1 の data 0、ctl x) –tran– b=Pu1 [V-81]。
        let n = [node("StL"), node("Pu1")];
        check("W-10", &n, &[sw(Tran, 0, 1)], &["65X", "65X"]);
    }

    #[test]
    fn w12_rtran_with_pullup() {
        // [V-86]: rtran で St0 → Pu0 が b の Pu1 と同じ強さで衝突。
        let n = [node("St0"), node("Pu1")];
        check("W-12", &n, &[sw(Rtran, 0, 1)], &["St0", "PuX"]);
    }

    #[test]
    fn off_switch_and_no_switch() {
        let n = [node("St1"), node("We0")];
        check("off", &n, &[swc(Tranif1, 0, 1, L0)], &["St1", "We0"]);
        check("none", &n, &[], &["St1", "We0"]);
        check("empty", &[], &[], &[]);
    }

    #[test]
    fn wired_kind_of_node_is_used() {
        // 期待値を v1.9 の定義に直した (W-21、旧 StX St0 St1 StX)。`wand` で負けた 1 と `wor` で負けた 0 は
        // 端の節点に戻らない (§4.9.1 (P2)「負けた値は通らない」)。古い関数はこの値を出せないので、
        // 新しい参照モデルで確かめる。
        let net = |own: &str, kind| RefNetNode::new(kind, parse_strength(own));
        let n = [
            net("St0", RefWired::Wire),
            net("HiZ", RefWired::Wand),
            net("HiZ", RefWired::Wor),
            net("St1", RefWired::Wire),
        ];
        let s = [sw(Tran, 0, 1), sw(Tran, 1, 2), sw(Tran, 2, 3)];
        let got: Vec<String> = solve_network_worlds(&n, &s)
            .into_iter()
            .map(format_strength)
            .collect();
        assert_eq!(got, ["St0", "St0", "St1", "St1"]);
    }
}
