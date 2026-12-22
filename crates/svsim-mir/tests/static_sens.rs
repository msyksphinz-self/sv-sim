//! 静的な感度の表 ([`StaticSensTable`]。IEEE 1800-2023 §10.3.2、§11.5.1、M2-T11d): 本体が読むビットの範囲と、検証器が
//! 欠け・余分・範囲の誤りを見つけること。

#[path = "mir_builder.rs"]
mod mir_builder;

use mir_builder::*;
use svsim_common::Idx;
use svsim_mir::*;

const A: u32 = 0; // logic [7:0] a
const M: u32 = 4; // logic [7:0] m [0:3]

fn sid(i: u32) -> SignalId {
    SignalId::from_u32(i)
}
const P0: ProcInstId = ProcInstId::from_u32(0);

/// `s[lo +: width]`。
fn bits(slot: u32, lo: i64, width: u32) -> SigPlace {
    SigPlace {
        slot: s(slot),
        sel: Sel {
            elem: None,
            bits: BitSel::Const { lo, width },
        },
    }
}

/// `proc1` (実体 0) を、`reads` を読む連続代入にした設計。`args` は配列の添字の列。感度は a と m。
fn design(reads: &[SigPlace], args: Vec<Operand>) -> MirDesign {
    let mut d = base().d;
    let mut insts = Vec::new();
    let mut temps = Vec::new();
    for (i, p) in reads.iter().enumerate() {
        let ty = match p.sel.bits {
            BitSel::All => L8,
            BitSel::Const { width, .. } | BitSel::Dyn { width, .. } => {
                VType::int(width, false, true)
            }
        };
        temps.push(ty);
        insts.push(Inst::Op {
            dst: Place::Temp(t(i as u32)),
            op: MirOp::Copy,
            args: SmallArgs::One([Operand::Sig(*p)]),
            ty,
        });
    }
    insts.push(store(1, c(0)));
    // 最後の一時値は動的な添字用。
    temps.push(VType::INTEGER);
    let b = body(vec![blk(insts, Terminator::WaitStatic)], &temps, &[], args);
    d.procs[ProcId::new(1)].body = b;
    d.sens[SensId::new(1)].items = [A, M]
        .map(|i| SensItem {
            slot: s(i),
            edge: EdgeFilter::Any,
        })
        .to_vec();
    d.static_sens = StaticSensTable::build(&d);
    d
}

fn parts(d: &MirDesign, sig: u32) -> Vec<(u64, u64)> {
    let l = d.static_sens.parts(sid(sig));
    l.iter()
        .map(|(r, p)| {
            assert_eq!(p, P0);
            (r.start, r.end)
        })
        .collect()
}

fn messages(d: &MirDesign) -> String {
    let es = verify(d).err().unwrap_or_default();
    let v: Vec<String> = es.iter().map(|e| e.to_string()).collect();
    v.join("\n")
}

#[track_caller]
fn check(d: &MirDesign, sig: u32, whole: bool, want: &[(u64, u64)]) {
    assert_eq!(messages(d), "");
    assert_eq!(!d.static_sens.get(sid(sig)).is_empty(), whole, "whole");
    assert_eq!(parts(d, sig), want);
}

#[test]
fn ranges_of_packed_selects() {
    check(&design(&[bits(A, 3, 1)], vec![]), A, false, &[(3, 4)]);
    // 離れた範囲は別の件、つながった・重なった範囲は 1 件。
    let d = design(&[bits(A, 6, 1), bits(A, 0, 2), bits(A, 1, 2)], vec![]);
    check(&d, A, false, &[(0, 3), (6, 7)]);
    // 範囲外のビットは読まない (§11.5.1)。
    let d = design(&[bits(A, -2, 4), bits(A, 7, 9)], vec![]);
    check(&d, A, false, &[(0, 2), (7, 8)]);
    check(&design(&[bits(A, 8, 1)], vec![]), A, false, &[]);
    // 全体: 1 つの範囲、範囲の和、選択なし。
    check(&design(&[bits(A, 0, 8)], vec![]), A, true, &[]);
    let d = design(&[bits(A, 4, 4), bits(A, 0, 5)], vec![]);
    check(&d, A, true, &[]);
    let whole = SigPlace::whole(s(A));
    check(&design(&[bits(A, 1, 1), whole], vec![]), A, true, &[]);
    // 動的な選択。
    let dynamic = SigPlace {
        slot: s(A),
        sel: Sel {
            elem: None,
            bits: BitSel::Dyn { lo: t(1), width: 1 },
        },
    };
    check(&design(&[dynamic], vec![]), A, true, &[]);
}

#[test]
fn ranges_of_array_elements() {
    let elem = |start, bits| SigPlace {
        slot: s(M),
        sel: Sel {
            elem: Some(ArgRange::new(start, 1)),
            bits,
        },
    };
    let mut d = design(&[], vec![]);
    let k = |d: &mut MirDesign, v| Operand::Const(d.consts.push_u64(VType::INTEGER, v));
    let args = vec![k(&mut d, 2), k(&mut d, 4), tmp(1)];
    let consts = d.consts;
    let run = |p: SigPlace| {
        let mut d = design(&[p], args.clone());
        d.consts = consts.clone();
        d.static_sens = StaticSensTable::build(&d);
        d
    };
    let e2 = 2u64 << 32;
    check(&run(elem(0, BitSel::All)), M, false, &[(e2, e2 + 8)]);
    let part = BitSel::Const { lo: 5, width: 2 };
    check(&run(elem(0, part)), M, false, &[(e2 + 5, e2 + 7)]);
    // 要素が定数なら、ビットが動的でもその要素だけ。
    let part = BitSel::Dyn { lo: t(1), width: 1 };
    check(&run(elem(0, part)), M, false, &[(e2, e2 + 8)]);
    check(&run(elem(1, BitSel::All)), M, false, &[]); // 範囲外
    check(&run(elem(2, BitSel::All)), M, true, &[]); // 動的な添字
}

/// 関数の呼び出しか、値が引数で決まらないシステム関数があれば、感度の信号は全体とみなす。
#[test]
fn calls_read_the_whole_signals() {
    let mut d = design(&[bits(A, 3, 1)], vec![sig(A)]);
    let b = &mut d.procs[ProcId::new(1)].body;
    let end = b.blocks.push(blk(vec![], Terminator::WaitStatic));
    b.blocks[bb(0)].term = Terminator::Call {
        func: FuncId::new(0),
        target: CallTarget::Same,
        args: ArgRange::new(0, 1),
        ret: None,
        outs: vec![],
        next: end,
    };
    d.static_sens = StaticSensTable::build(&d);
    check(&d, A, true, &[]);
    for (id, whole) in [(SysFuncId::Random, true), (SysFuncId::Clog2, false)] {
        let mut d = design(&[bits(A, 3, 1)], vec![]);
        let b = &mut d.procs[ProcId::new(1)].body;
        if !whole {
            b.sys_args = vec![SysArg::Val(Operand::Sig(bits(A, 3, 1)))];
        }
        b.blocks[bb(0)].insts.push(Inst::SysFunc {
            id,
            dst: Place::Temp(t(1)),
            args: SysArgRange::new(0, u32::from(!whole)),
        });
        d.static_sens = StaticSensTable::build(&d);
        check(&d, A, whole, if whole { &[] } else { &[(3, 4)] });
    }
}

/// 起こし漏れは黙って誤った値になるので、表のどの食い違いも見つける。
#[test]
fn verifier_compares_the_table_with_the_bodies() {
    let good = design(&[bits(A, 1, 2), bits(A, 5, 1)], vec![]);
    assert_eq!(messages(&good), "");
    let n = good.signals.len();
    let table = |whole: &[u32], parts: &[(u32, u64, u64)]| {
        let mut d = good.clone();
        d.static_sens = StaticSensTable::from_entries(
            n,
            whole.iter().map(|&s| (sid(s), P0)).collect(),
            parts.iter().map(|&(s, a, b)| (sid(s), P0, a..b)).collect(),
        );
        messages(&d)
    };
    let (ranges, whole) = (
        "readers of bit ranges differ",
        "readers of the whole signal differ",
    );
    assert_eq!(table(&[M], &[(A, 1, 3), (A, 5, 6)]), "");
    // 欠け、狭い範囲、広い範囲、ずれた範囲、余分。
    for p in [
        &[(A, 1, 3)][..],
        &[],
        &[(A, 1, 2), (A, 5, 6)],
        &[(A, 1, 3), (A, 5, 7)],
        &[(A, 0, 2), (A, 5, 6)],
        &[(A, 1, 3), (A, 5, 6), (1, 0, 1)],
    ] {
        assert!(table(&[M], p).contains(ranges), "{p:?}");
    }
    // 信号全体の件にしても誤り。
    assert!(table(&[A, M], &[]).contains(whole));
    // 全体を読むのに範囲だけ、読まない信号の余分。
    let mut d = design(&[SigPlace::whole(s(A))], vec![]);
    d.static_sens = StaticSensTable::from_entries(n, vec![(sid(M), P0)], vec![(sid(A), P0, 0..4)]);
    assert!(messages(&d).contains(whole) && messages(&d).contains(ranges));
    assert!(table(&[M, 1], &[(A, 1, 3), (A, 5, 6)]).contains(whole));

    // 表の形。
    let shape = |f: &dyn Fn(&mut StaticSensTable), msg: &str| {
        let mut d = good.clone();
        f(&mut d.static_sens);
        let m = messages(&d);
        assert!(m.contains(msg), "{msg}: {m}");
    };
    shape(&|t| t.part_max[1] = 3, "wrong range maximum");
    shape(&|t| _ = t.part_max.pop(), "different lengths");
    shape(&|t| t.part_starts[1] = 9, "part_starts has wrong length");
    shape(&|t| _ = t.starts.pop(), "starts has wrong length");
    shape(&|t| t.starts.clear(), "entries without starts");
    shape(&|t| t.part_procs[0] = ProcInstId::new(9), "out of range");
}

/// 本体が読む信号は感度リストに要る (読む側の集め方の食い違いを見つける)。遅延の式の読みは除く (§10.3.3)。
#[test]
fn verifier_finds_reads_missing_from_the_sensitivity_list() {
    let mut d = design(&[bits(A, 3, 1)], vec![]);
    d.sens[SensId::new(1)].items.remove(0);
    d.static_sens = StaticSensTable::build(&d);
    assert!(messages(&d).contains("the body reads s0, which is not in its sens1"));
}

#[test]
fn print_shows_the_ranges() {
    let d = design(&[bits(A, 1, 2)], vec![]);
    let s = print_design(&d, None);
    assert!(s.contains("static_sens sig0[1 +: 2] procinst0\n"), "{s}");
}
