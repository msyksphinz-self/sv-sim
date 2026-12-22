//! ネット型の違うポートの接続 (IEEE 1800-2023 §23.3.3.7 推定、M2 plan.md §4.5 の D-3、M2-TC37)。
//! 表は記憶なので、組ごとに VCS で確かめる [要VCS確認 V-88a〜V-88g]。

mod common;

use common::*;
use svsim_elab::dominating_net_kind;
use svsim_sema::hir::NetKind as K;

const KINDS: [K; 8] = [
    K::Wire,
    K::Wand,
    K::Wor,
    K::Trireg,
    K::Tri0,
    K::Tri1,
    K::Supply0,
    K::Supply1,
];

/// M2-TC37 の表。行が内側、列が外側 (`KINDS` の順)。`!` は警告。
const TABLE: [&str; 8] = [
    "wire wand wor trireg tri0 tri1 supply0 supply1",
    "wand wand wor! trireg! tri0! tri1! supply0 supply1",
    "wor wand! wor trireg! tri0! tri1! supply0 supply1",
    "trireg wand! wor! trireg tri0 tri1 supply0 supply1",
    "tri0 wand! wor! tri0 tri0 tri1! supply0 supply1",
    "tri1 wand! wor! tri1 tri0! tri1 supply0 supply1",
    "supply0 supply0 supply0 supply0 supply0 supply0 supply0 supply1!",
    "supply1 supply1 supply1 supply1 supply1 supply1 supply0! supply1",
];

/// 全 64 組を、関数と `inout` のコラプスの設計の両方で確かめる。
#[test]
fn table_23_3_3_7() {
    for (row, &inner) in TABLE.iter().zip(&KINDS) {
        for (cell, &outer) in row.split(' ').zip(&KINDS) {
            let (want, warn) = (cell.trim_end_matches('!'), cell.ends_with('!'));
            let (k, w) = dominating_net_kind(outer, inner);
            let (ik, ok) = (inner.keyword(), outer.keyword());
            assert_eq!((k.keyword(), w), (want, warn), "inner {ik} outer {ok}");

            let e = elab(&format!(
                "module m (p); inout p; {ik} p; endmodule\nmodule top; {ok} n; m u (.p(n)); endmodule\n"
            ));
            e.assert_front_clean();
            let codes: &[&str] = if warn { &["EL0013"] } else { &[] };
            assert_eq!(e.codes(), codes, "{}", e.dump());
            let t = &e.d().drivers;
            assert_eq!(t.classes.len(), 1);
            assert_eq!(t.classes[0].kind.keyword(), want, "inner {ik} outer {ok}");
        }
    }
}

/// 同じ解決の綴り違い (`tri`、`triand`、`trior`) は警告しない (§6.6.1、§6.6.3)。
#[test]
fn synonyms() {
    assert_eq!(dominating_net_kind(K::Tri, K::Wire), (K::Tri, false));
    assert_eq!(dominating_net_kind(K::Wand, K::Triand), (K::Wand, false));
    assert_eq!(dominating_net_kind(K::Trior, K::Wor), (K::Trior, false));
    assert_eq!(dominating_net_kind(K::Tri, K::Triand), (K::Triand, false));
    // uwire (計画に無い組。記憶)。
    assert_eq!(dominating_net_kind(K::Wire, K::Uwire), (K::Uwire, false));
    assert_eq!(dominating_net_kind(K::Wand, K::Uwire), (K::Uwire, true));
    assert_eq!(dominating_net_kind(K::Uwire, K::Tri0), (K::Uwire, true));
    assert_eq!(
        dominating_net_kind(K::Supply0, K::Uwire),
        (K::Supply0, false)
    );
}

/// 型を決めた宣言 (電荷強度・遅延もそこから取る) と、部分選択の別名では、つないだビットだけに
/// 規則が掛かること。
#[test]
fn partial_alias_and_origin() {
    let e = elab(
        "module m (inout p); endmodule\n\
         module n (p); inout p; tri1 p; endmodule\n\
         module top; wire [3:0] b; m u0 (.p(b[0])); n u1 (.p(b[1])); endmodule\n",
    );
    let d = e.assert_clean();
    let (top, u1) = (e.inst("top"), e.inst("top.u1"));
    let t = &d.drivers;
    let at = |bit: u32| {
        t.classes
            .iter()
            .find(|c| {
                t.members(c)
                    .iter()
                    .any(|m| m.inst == top && m.bit_lo <= bit && bit < m.bit_lo + c.width)
            })
            .unwrap()
    };
    assert_eq!(at(0).kind, K::Wire);
    assert_eq!(at(1).kind, K::Tri1);
    assert_eq!(at(1).kind_from, (u1, e.decl(u1, "p")));
    assert_eq!((at(3).kind, at(3).members.len()), (K::Wire, 1));
}
