//! スコープ・信号の引数 (M1-T24) のインタプリタでの解決: MIR の `ScopeRef`/`SigRef` のインスタンスの参照
//! (`InstTarget::Hier` → `inst_refs`) を実行しているインスタンスから解決して runtime に渡す。
//! `$dumpvars` (§21.7.1.2)、`$printtimescale` (§20.4.1)、`$strobe` の合成関数のスコープ (§21.2.2)。

#![allow(missing_docs)]

mod exec_common;

use std::sync::Arc;

use exec_common::*;
use svsim_common::{Idx, Interner};
use svsim_interp::exec::Interp;
use svsim_logic::fmt::FmtRadix;
use svsim_mir::*;
use svsim_runtime::vcd::MemoryVcd;
use svsim_runtime::{MemorySink, SimOptions, Simulation};

const L1: VType = VType::LOGIC1;
const L8: VType = VType::int(8, false, true);

fn bb(i: usize) -> BlockId {
    BlockId::new(i)
}

/// top (信号 s0) と、同じモジュール (特殊化 1) の 2 つのインスタンス `top.u1` (s1)・`top.u2` (s2)。
/// top の本体から `r0` が u1、`r1` が u2 を指す。`body` は top の initial の本体を作る
/// (引数は (r0, r1, 特殊化 1 のモジュールのスコープ))。
struct Two {
    design: MirDesign,
    names: Interner,
}

fn two_instances(
    body: impl FnOnce(&mut DesignB, InstRefId, InstRefId, MirScopeId) -> BodyB,
) -> Two {
    let mut d = DesignB::new();
    d.sig(L1); // s0 (top)
    let sp1 = d.new_spec();
    d.sig(L8); // s1 (u1)
    let sp2 = d.new_spec();
    d.sig(L8); // s2 (u2。build で特殊化 1 にする)
    d.in_spec(0);
    let r0 = d.inst_ref(sp1);
    let r1 = d.inst_ref(sp2);
    // 名前付きスコープが無いので、特殊化 k の最上位のスコープは MirScopeId(k)。
    let root1 = MirScopeId::new(1);
    let b = body(&mut d, r0, r1, root1);
    d.initial(b);
    // inst2 (top.u2) を特殊化 1 のインスタンスにする (同じモジュールの 2 つ目のインスタンス)。
    d.shared_specs.push((2, sp1));
    let (design, names, _) = d.build_full();
    Two { design, names }
}

struct Out {
    stdout: String,
    vcd: String,
    diags: Vec<String>,
}

fn run_two(t: Two) -> Out {
    let out = MemorySink::new();
    let vcd = MemoryVcd::new();
    let mut sim = Simulation::new(
        Arc::new(t.design),
        Interp::new(),
        SimOptions::default(),
        Box::new(out.clone()),
    );
    sim.set_interner(Arc::new(t.names));
    sim.vcd_mut().set_opener(Box::new(vcd.clone()));
    sim.run();
    Out {
        stdout: out.stdout_string(),
        vcd: vcd.get_string("dump.vcd").unwrap_or_default(),
        diags: out.diags().iter().map(|d| format!("{d:?}")).collect(),
    }
}

fn header(vcd: &str) -> String {
    vcd.lines()
        .filter(|l| l.starts_with("$scope") || l.starts_with("$var") || l.starts_with("$upscope"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `$dumpvars(0, top.u2)`: 同じ特殊化の u1 ではなく、参照が指す u2 だけを出す (§21.7.1.2)。
#[test]
fn dumpvars_scope_reference_selects_one_instance() {
    for (pick_u2, want) in [(true, "u2"), (false, "u1")] {
        let t = two_instances(|d, r0, r1, root1| {
            let mut b = BodyB::new();
            let lv = d.c(VType::INTEGER, 0);
            b.sys_task(
                bb(0),
                SysTaskId::DumpVars,
                None,
                &[
                    SysArg::Val(lv),
                    SysArg::Scope(ScopeRef {
                        inst: InstTarget::Hier(if pick_u2 { r1 } else { r0 }),
                        scope: root1,
                    }),
                ],
            );
            b
        });
        let o = run_two(t);
        assert!(o.diags.is_empty(), "{:?}", o.diags);
        let code = if pick_u2 { "#" } else { "\"" };
        let name = if pick_u2 { "s2" } else { "s1" };
        assert_eq!(
            header(&o.vcd),
            format!(
                "$scope module top $end\n$scope module {want} $end\n$var reg 8 {code} {name} $end\n\
$upscope $end\n$upscope $end"
            ),
            "{}",
            o.vcd
        );
    }
}

/// `$dumpvars(1, top.clk, top.u2.x)`: 信号の引数 (自分のインスタンスと参照先のインスタンス) はその変数だけ。
#[test]
fn dumpvars_signal_references() {
    let t = two_instances(|d, _r0, r1, _| {
        let mut b = BodyB::new();
        let lv = d.c(VType::INTEGER, 1);
        b.sys_task(
            bb(0),
            SysTaskId::DumpVars,
            None,
            &[
                SysArg::Val(lv),
                SysArg::Sig(SigRef::same(LocalSigId::new(0))),
                SysArg::Sig(SigRef {
                    inst: InstTarget::Hier(r1),
                    slot: LocalSigId::new(0),
                }),
            ],
        );
        b
    });
    let o = run_two(t);
    assert!(o.diags.is_empty(), "{:?}", o.diags);
    assert_eq!(
        header(&o.vcd),
        "$scope module top $end\n$var reg 1 ! s0 $end\n$scope module u2 $end\n\
$var reg 8 # s2 $end\n$upscope $end\n$upscope $end"
    );
}

/// `$printtimescale(top.u2)` (§20.4.1) は参照先のインスタンスの階層名。`$strobe` の合成関数のスコープの
/// 引数も、合成関数を実行するインスタンスから解決する (§21.2.2)。
#[test]
fn printtimescale_and_strobe_scope_references() {
    let t = two_instances(|d, _r0, r1, root1| {
        let target = ScopeRef {
            inst: InstTarget::Hier(r1),
            scope: root1,
        };
        // $strobe(top.u2) の合成関数 (本体は Return だけ)。
        let fmt = d.format(&[FmtArg::Value], FmtRadix::Dec);
        let mut fb = BodyB::new();
        fb.term(bb(0), Terminator::Return);
        let sf = d.func(
            FuncKind::SysArgs {
                sys: SysTaskId::Strobe,
                fmt: Some(fmt),
                args: vec![SysArgSlot::Scope(target)],
            },
            fb,
        );
        let mut b = BodyB::new();
        b.sys_task(
            bb(0),
            SysTaskId::PrintTimescale,
            None,
            &[SysArg::Scope(target)],
        );
        b.push(bb(0), Inst::Strobe { func: sf });
        b
    });
    let o = run_two(t);
    assert!(o.diags.is_empty(), "{:?}", o.diags);
    assert_eq!(o.stdout, "Time scale of (top.u2) is 1ns / 1ns\ntop.u2\n");
}
