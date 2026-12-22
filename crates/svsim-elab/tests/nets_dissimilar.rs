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

/// 型が同じネットの遅延・電荷強度は、外側に指定が無ければ内側の宣言から取る (§23.3.3.7 推定、M2 plan.md
/// §4.5 の v1.4) [要VCS確認 V-122]。
#[test]
fn delay_and_charge_come_from_the_inner_net() {
    // (外側の宣言, 中間のポートの宣言, 内側のポートの宣言, 取る先, 型)
    for (outer, mid, inner, from, kind) in [
        ("wire n", "wire p", "wire p", "top", "wire"),
        ("wire n", "wire p", "wire #5 p", "top.m.i", "wire"),
        ("wire n", "wire #3 p", "wire #5 p", "top.m", "wire"),
        ("wire #1 n", "wire #3 p", "wire #5 p", "top", "wire"),
        // 綴り違いは同じ型 (§6.6.1)。型の綴りは外側のまま。
        ("wire n", "tri #3 p", "wire p", "top.m", "wire"),
        (
            "trireg n",
            "trireg (small) p",
            "trireg #(1,1,9) p",
            "top.m",
            "trireg",
        ),
        // 型を決めるのが内側なら、比べる相手はその宣言。
        ("wire n", "wand p", "wand #5 p", "top.m.i", "wand"),
        ("wire n", "wire #5 p", "wand p", "top.m.i", "wand"),
        // 従う側の型の遅延は使わない。
        ("supply0 n", "wire #5 p", "wire p", "top", "supply0"),
    ] {
        let e = elab(&format!(
            "module i (p); inout p; {inner}; endmodule\n\
             module m (p); inout p; {mid}; i i (.p(p)); endmodule\n\
             module top; {outer}; m m (.p(n)); endmodule\n"
        ));
        let d = e.assert_clean();
        let c = &d.drivers.classes[0];
        let got = &d.insts[c.kind_from.0].hier_name;
        assert_eq!(
            (got.as_str(), c.kind.keyword()),
            (from, kind),
            "{outer} / {mid} / {inner}"
        );
    }
}

/// `EL0013` のラベル: 祖先と子孫なら外側・内側、兄弟の子どうし (親は `wire`) なら内外を言わない。
#[test]
fn warning_labels() {
    let m = "module a (p); inout p; wor p; endmodule\nmodule b (p); inout p; wand p; endmodule\n";
    let labels = |src: &str| -> Vec<String> {
        let e = elab(&format!("{m}{src}"));
        assert_eq!(e.codes(), ["EL0013"], "{}", e.dump());
        e.diags[0]
            .labels
            .iter()
            .map(|l| l.message.clone())
            .collect()
    };
    assert_eq!(
        labels("module top; wand n; a x (.p(n)); endmodule\n"),
        ["inner net", "outer net"]
    );
    assert_eq!(
        labels("module top; wire n; a x (.p(n)); b y (.p(n)); endmodule\n"),
        ["one of the connected nets", "the other connected net"]
    );
}
