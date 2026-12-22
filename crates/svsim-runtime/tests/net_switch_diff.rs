//! 乱数のスイッチ網を MIR から組んで実行し、参照モデル (`svsim_logic_ref::switch_net`、plan M2 §3.8) と比べる
//! (test-plan M2-TC21、R-6、plan §13.3 の T11b の 2〜4)。計算の核だけの差分 (件数はこちらが多い) は
//! `src/net/switch_tests.rs`。
//!
//! 長い版: `cargo test --release -p svsim-runtime --test net_switch_diff -- --ignored`。

mod net_common;

use net_common::reference::{can_be_rail, run};
use svsim_logic_ref::strength::{RefSVal, RefWired};
use svsim_logic_ref::value::RefLogic;
use svsim_logic_ref::{
    RefNetNode, RefSwitch, RefSwitchKind, settle_network, settle_network_detail,
};
use svsim_runtime::SchedOrder;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n as u64) as usize
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len())]
    }
}

const LOGIC: [RefLogic; 4] = [RefLogic::Zero, RefLogic::One, RefLogic::X, RefLogic::Z];

/// 節点 1〜6、スイッチ 0〜7。3 つに 2 つは強さを 1〜3 種に絞る。確定した電源 (`Rail` にできる節点) を多めに混ぜる。
fn random_net(r: &mut Rng) -> (Vec<RefNetNode>, Vec<RefSwitch>) {
    let n = 1 + r.below(6);
    let levels: Vec<i8> = if r.below(3) == 0 {
        (1..=7).collect()
    } else {
        (0..1 + r.below(3)).map(|_| 1 + r.below(7) as i8).collect()
    };
    let nodes = (0..n)
        .map(|_| {
            if r.below(4) == 0 {
                return RefNetNode::new(RefWired::Wire, RefSVal::at(r.pick(&[7, -7])));
            }
            let kind = r.pick(&[
                RefWired::Wire,
                RefWired::Wire,
                RefWired::Wand,
                RefWired::Wor,
            ]);
            let a = r.pick(&levels) * r.pick(&[1, -1]);
            let b = r.pick(&levels) * r.pick(&[1, 0, -1]);
            let own = match r.below(4) {
                0 | 1 => RefSVal::HIZ,
                2 => RefSVal::at(a),
                _ => RefSVal::new(a.min(b), a.max(b)),
            };
            let mut node = RefNetNode::new(kind, own);
            if kind == RefWired::Wire && r.below(2) == 0 {
                node.charge = Some((r.pick(&[1, 2, 4]), r.pick(&LOGIC[..3])));
            }
            if r.below(8) == 0 {
                node.forced = Some(r.pick(&LOGIC));
            }
            node
        })
        .collect();
    let sws = (0..r.below(8))
        .map(|_| RefSwitch {
            kind: r.pick(&RefSwitchKind::ALL),
            a: r.below(n),
            b: r.below(n),
            ctl: r.pick(&LOGIC),
        })
        .collect();
    (nodes, sws)
}

/// 値の一致、解き直しても変わらないこと、`release` の後の値 (§4.9.6: trireg は上書きの最後の値を電荷にする)。
fn compare(count: usize, seed: u64) {
    let mut r = Rng(seed);
    let (mut with_rail, mut released) = (0, 0);
    for case in 0..count {
        let (nodes, sws) = random_net(&mut r);
        let want = settle_network_detail(&nodes, &sws);
        let mut after = nodes.clone();
        for (n, h) in after.iter_mut().zip(&want.held) {
            let held = match n.forced.take() {
                Some(RefLogic::Z) => Some(RefLogic::X),
                Some(v) => Some(v),
                None => *h,
            };
            n.charge = n.charge.zip(held).map(|((c, _), h)| (c, h));
        }
        let after = settle_network(&after, &sws);
        let rails = r.below(2) == 0;
        with_rail += usize::from(rails && nodes.iter().any(can_be_rail));
        let order = r.pick(&[
            SchedOrder::Fifo,
            SchedOrder::Reverse,
            SchedOrder::Shuffle { seed: case as u64 },
        ]);
        for (i, v) in run(&nodes, &sws, rails, order).iter().enumerate() {
            let want = if i < 3 { &want.values } else { &after };
            assert_eq!(
                v, want,
                "case {case}, read {i}, rails {rails}, {order}\n{nodes:?}\n{sws:?}"
            );
            released += usize::from(i == 3);
        }
    }
    println!("{count} networks, {with_rail} with rails, {released} released");
    assert!(with_rail * 4 > count && released * 10 > count);
}

#[test]
fn matches_the_reference() {
    compare(3_000, 0x11b_1001);
}

#[test]
#[ignore = "long: 150k networks; run with --release"]
fn matches_the_reference_long() {
    compare(150_000, 0x11b_1002);
}
