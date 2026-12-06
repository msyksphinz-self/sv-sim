//! インタプリタの制御: `Branch` (unknown 枝)、`Switch`、`Delay`、`WaitEvent`、`WaitStatic`、`Halt`、
//! NBA、名前付きイベント、システムタスクの引数、燃料、未実装の終端命令 (plan.md §6.6、M1-T15a)。

mod exec_common;

use exec_common::*;
use svsim_common::Idx;
use svsim_logic::LogicVec;
use svsim_mir::*;
use svsim_runtime::{ExitReason, RuntimeError, SimOptions};

const L8: VType = VType::int(8, false, true);
const L1: VType = VType::LOGIC1;

fn bb(i: usize) -> BlockId {
    BlockId::new(i)
}

/// `Branch`: 1 → then、0 → else、X/Z → unknown (あれば) か else (§12.4 の真理値、R-8)。
#[test]
fn branch_takes_unknown_edge_for_x_and_z() {
    for (cond, with_unknown, want) in [
        ("1", true, 1u64),
        ("0", true, 2),
        ("x", true, 3),
        ("z", true, 3),
        ("x", false, 2),
        ("z", false, 2),
        ("1", false, 1),
    ] {
        let mut d = DesignB::new();
        let r = d.sig(L8);
        let c = d.cl(&lv(cond), false);
        let (v1, v2, v3) = (d.c(L8, 1), d.c(L8, 2), d.c(L8, 3));
        let mut b = BodyB::new();
        let (t, f, u) = (b.block(), b.block(), b.block());
        b.term(
            bb(0),
            Terminator::Branch {
                cond: c,
                then_: t,
                else_: f,
                unknown: with_unknown.then_some(u),
            },
        );
        b.store(t, SigPlace::whole(r), v1);
        b.store(f, SigPlace::whole(r), v2);
        b.store(u, SigPlace::whole(r), v3);
        d.initial(b);
        let run = run(d.build());
        assert_eq!(run.result.exit_code, 0);
        assert_eq!(
            run.logic(r).to_u64(),
            Some(want),
            "cond {cond} unknown {with_unknown}"
        );
    }
}

/// `Branch` の条件が信号 (4 値、1 ビット) でも、2 値の条件でも同じ。
#[test]
fn branch_on_signal_and_two_state_cond() {
    let mut d = DesignB::new();
    let c4 = d.sig(L1);
    let c2 = d.sig(VType::int(1, false, false));
    let r = d.sig(L8);
    let one2 = d.c(VType::int(1, false, false), 1);
    let (v1, v2) = (d.c(L8, 10), d.c(L8, 20));
    let mut b = BodyB::new();
    // c4 は初期値 X のまま → else。
    let (t1, f1, t2, f2, end) = (b.block(), b.block(), b.block(), b.block(), b.block());
    b.term(
        bb(0),
        Terminator::Branch {
            cond: Operand::Sig(SigPlace::whole(c4)),
            then_: t1,
            else_: f1,
            unknown: None,
        },
    );
    b.store(t1, SigPlace::whole(r), v1);
    b.term(t1, Terminator::Jump(end));
    b.store(f1, SigPlace::whole(c2), one2);
    b.term(
        f1,
        Terminator::Branch {
            cond: Operand::Sig(SigPlace::whole(c2)),
            then_: t2,
            else_: f2,
            unknown: None,
        },
    );
    b.store(t2, SigPlace::whole(r), v2);
    b.term(t2, Terminator::Jump(end));
    d.initial(b);
    let run = run(d.build());
    assert_eq!(run.logic(r).to_u64(), Some(20));
}

/// `case`/`casez`/`casex` (§12.5、§12.5.1): 上から順に比べ、最初に一致した腕へ。
#[test]
fn switch_case_casez_casex() {
    // (種類, 選択の値, 腕の項目の列, 期待する腕の番号 (default は 99))
    let cases: Vec<(CaseKind, &str, Vec<Vec<&str>>, u64)> = vec![
        // case は === (§12.5): x は x とだけ一致する。
        (CaseKind::Case, "10x1", vec![vec!["1001"], vec!["10x1"]], 1),
        (CaseKind::Case, "10x1", vec![vec!["1001", "1011"]], 99),
        (CaseKind::Case, "1z01", vec![vec!["1x01"], vec!["1z01"]], 1),
        // 1 つの腕に複数の項目。
        (
            CaseKind::Case,
            "0110",
            vec![vec!["0000", "0110"], vec!["0110"]],
            0,
        ),
        // casez (§12.5.1): z は (どちら側でも) 無視する。x は無視しない。
        (CaseKind::Casez, "1011", vec![vec!["0zz1"], vec!["1z11"]], 1),
        (CaseKind::Casez, "10z1", vec![vec!["1001"]], 0),
        (CaseKind::Casez, "10x1", vec![vec!["1001"]], 99),
        // casex: x と z を無視する。
        (CaseKind::Casex, "1x00", vec![vec!["0100"], vec!["1100"]], 1),
        (CaseKind::Casex, "1x00", vec![vec!["1000"], vec!["1100"]], 0),
        (CaseKind::Casex, "1100", vec![vec!["0x00"], vec!["z10z"]], 1),
        (CaseKind::Casex, "1100", vec![vec!["0x00"]], 99),
    ];
    for (kind, sel, arms, want) in cases {
        let mut d = DesignB::new();
        let r = d.sig(L8);
        let s = d.cl(&lv(sel), false);
        let mut b = BodyB::new();
        let mut mir_arms = Vec::new();
        for (k, items) in arms.iter().enumerate() {
            let blk = b.block();
            let v = d.c(L8, k as u64);
            b.store(blk, SigPlace::whole(r), v);
            let ops: Vec<Operand> = items.iter().map(|i| d.cl(&lv(i), false)).collect();
            mir_arms.push((ops, blk));
        }
        let def = b.block();
        let v99 = d.c(L8, 99);
        b.store(def, SigPlace::whole(r), v99);
        b.term(
            bb(0),
            Terminator::Switch {
                kind,
                sel: s,
                arms: mir_arms,
                default: def,
            },
        );
        d.initial(b);
        let run = run(d.build());
        assert_eq!(run.logic(r).to_u64(), Some(want), "{kind:?} {sel} {arms:?}");
    }
}

/// `Switch` の幅 > 64 (層 2) と 2 値の選択・4 値の項目の混在。
#[test]
fn switch_wide_and_mixed() {
    let mut d = DesignB::new();
    let r = d.sig(L8);
    let mut sel = LogicVec::zero(100);
    sel.set_bit(99, svsim_logic::Logic::L1);
    sel.set_bit(70, svsim_logic::Logic::Z);
    let mut item = sel.clone();
    item.set_bit(70, svsim_logic::Logic::L0);
    let s = d.cl(&sel, false);
    let it = d.cl(&item, false);
    let mut b = BodyB::new();
    let (hit, miss, next) = (b.block(), b.block(), b.block());
    let (v1, v2) = (d.c(L8, 1), d.c(L8, 2));
    b.store(hit, SigPlace::whole(r), v1);
    b.term(hit, Terminator::Jump(next));
    b.store(miss, SigPlace::whole(r), v2);
    b.term(miss, Terminator::Jump(next));
    // case では一致しない (z と 0)、casez では一致する。
    b.term(
        bb(0),
        Terminator::Switch {
            kind: CaseKind::Case,
            sel: s,
            arms: vec![(vec![it], miss)],
            default: next,
        },
    );
    let r2 = d.sig(L8);
    let (h2, m2) = (b.block(), b.block());
    b.store(h2, SigPlace::whole(r2), v1);
    b.store(m2, SigPlace::whole(r2), v2);
    b.term(
        next,
        Terminator::Switch {
            kind: CaseKind::Casez,
            sel: s,
            arms: vec![(vec![it], h2)],
            default: m2,
        },
    );
    // 2 値の選択 × 4 値の項目 (同じ幅): 2 値の 0101 は 4 値の 0101 と === で一致する。
    let r3 = d.sig(L8);
    let s2 = d.cb(&bv("0101"), false);
    let i4 = d.cl(&lv("0101"), false);
    let (h3, m3) = (b.block(), b.block());
    b.store(h3, SigPlace::whole(r3), v1);
    b.store(m3, SigPlace::whole(r3), v2);
    b.term(h2, Terminator::Jump(BlockId::new(b.blocks.len())));
    let last = b.block();
    b.term(m2, Terminator::Jump(last));
    b.term(
        last,
        Terminator::Switch {
            kind: CaseKind::Case,
            sel: s2,
            arms: vec![(vec![i4], h3)],
            default: m3,
        },
    );
    d.initial(b);
    let run = run(d.build());
    assert_eq!(run.logic(r).to_u64(), None, "case: no arm runs, r stays X");
    assert_eq!(run.logic(r2).to_u64(), Some(1), "casez matches");
    assert_eq!(run.logic(r3).to_u64(), Some(1), "2-state vs 4-state");
}

/// `Delay` (§9.4.1): 遅延の値はスコープの単位で、精度に丸めて全体の精度の刻みにする (§3.14、§22.7)。
/// X/Z の遅延は 0 [要VCS確認 V-31]。
#[test]
fn delay_converts_units_and_rounds() {
    // (単位, 精度, 全体の精度, 遅延 (整数か実数), 期待する刻み)
    enum Amt {
        I(u64),
        R(f64),
        X,
    }
    let cases = [
        (TimeExp::NS, TimeExp::NS, TimeExp::NS, Amt::I(7), 7u64),
        (TimeExp::NS, TimeExp::PS, TimeExp::PS, Amt::I(3), 3000),
        // 1.2345ns を 1ps に丸めると 1234.5ps → 1235 (半分は 0 から遠い方)。
        (TimeExp::NS, TimeExp::PS, TimeExp::PS, Amt::R(1.2345), 1235),
        // 単位 10ns、精度 1ns: 2.55 → 25.5ns → 26ns → 全体 1ps で 26000。
        (TimeExp(-8), TimeExp::NS, TimeExp::PS, Amt::R(2.55), 26000),
        (TimeExp::NS, TimeExp::NS, TimeExp::NS, Amt::X, 0),
    ];
    for (unit, prec, global, amt, want) in cases {
        let mut d = DesignB::new();
        d.unit = unit;
        d.precision = prec;
        d.global = global;
        let r = d.sig(L8);
        let a = match amt {
            Amt::I(v) => d.c(VType::INTEGER, v),
            Amt::R(v) => d.cr(v),
            Amt::X => d.cl(&lv("x0"), false),
        };
        let one = d.c(L8, 1);
        let mut b = BodyB::new();
        let after = b.block();
        b.term(
            bb(0),
            Terminator::Delay {
                amount: a,
                resume: after,
            },
        );
        b.store(after, SigPlace::whole(r), one);
        d.initial(b);
        let run = run(d.build());
        assert_eq!(run.result.reason, ExitReason::NoEvents);
        assert_eq!(run.result.time, want);
        assert_eq!(run.logic(r).to_u64(), Some(1), "resumed after the delay");
    }
}

/// `WaitEvent` (§9.4.2): 書き込み (`Store`) で値の LSB が posedge になったら再開する。
/// 再開ブロックは `resume`。
#[test]
fn wait_event_resumes_on_posedge() {
    let mut d = DesignB::new();
    let clk = d.sig(L1);
    let r = d.sig(L8);
    let sens = d.sens(&[(clk.as_u32(), EdgeFilter::Pos)]);
    let (c0, c1) = (d.c(L1, 0), d.c(L1, 1));
    let (five, one) = (d.c(VType::INTEGER, 5), d.c(L8, 1));
    // waiter: @(posedge clk) r = 1;
    let mut w = BodyB::new();
    let after = w.block();
    w.term(
        bb(0),
        Terminator::WaitEvent {
            sens,
            resume: after,
        },
    );
    w.store(after, SigPlace::whole(r), one);
    d.initial(w);
    // driver: clk = 0; #5 clk = 1; (X → 0 は posedge ではない)
    let mut g = BodyB::new();
    let b1 = g.block();
    g.store(bb(0), SigPlace::whole(clk), c0);
    g.term(
        bb(0),
        Terminator::Delay {
            amount: five,
            resume: b1,
        },
    );
    g.store(b1, SigPlace::whole(clk), c1);
    d.initial(g);
    let run = run(d.build());
    assert_eq!(run.result.exit_code, 0);
    assert_eq!(run.logic(r).to_u64(), Some(1));
    assert_eq!(run.result.time, 5);
}

/// `WaitStatic` (§10.3): 連続代入の本体は静的な感度で起こされ、入口から再実行する。
#[test]
fn wait_static_reruns_cont_assign() {
    let mut d = DesignB::new();
    let a = d.sig(L8);
    let y = d.sig(L8);
    let sens = d.sens(&[(a.as_u32(), EdgeFilter::Any)]);
    let one = d.c(L8, 1);
    // assign y = a + 1;  (ProcInstId 0)
    let mut ca = BodyB::new();
    ca.op(
        bb(0),
        Place::Sig(SigPlace::whole(y)),
        MirOp::Add,
        &[Operand::Sig(SigPlace::whole(a)), one],
        L8,
    );
    ca.term(bb(0), Terminator::WaitStatic);
    d.proc(ProcKind::ContAssign { sens }, ca);
    d.static_sens(a, 0);
    // initial: a = 5; #1 a = 7;
    let (v5, v7, d1) = (d.c(L8, 5), d.c(L8, 7), d.c(VType::INTEGER, 1));
    let mut b = BodyB::new();
    let b1 = b.block();
    b.store(bb(0), SigPlace::whole(a), v5);
    b.term(
        bb(0),
        Terminator::Delay {
            amount: d1,
            resume: b1,
        },
    );
    b.store(b1, SigPlace::whole(a), v7);
    d.initial(b);
    let run = run(d.build());
    assert_eq!(run.result.exit_code, 0);
    assert_eq!(run.logic(y).to_u64(), Some(8));
}

/// NBA (§10.4.2): 値と dst の動的な添字は予約の時点で評価する (R-27)。代入内遅延 (§9.4.5) は
/// スコープの単位。
#[test]
fn nba_evaluates_index_at_schedule_time() {
    let mut d = DesignB::new();
    let mem = d.array(L8, vec![(0, 3)]);
    let q = d.sig(L8);
    let (i1, i2) = (d.c(VType::INTEGER, 1), d.c(VType::INTEGER, 2));
    let (vaa, v55) = (d.c(L8, 0xaa), d.c(L8, 0x55));
    let ten = d.c(VType::INTEGER, 10);
    let mut b = BodyB::new();
    let t = b.temp(VType::INTEGER);
    let e = bb(0);
    b.op(e, Place::Temp(t), MirOp::Copy, &[i1], VType::INTEGER);
    let sel = b.elem_sel(&[Operand::Temp(t)], BitSel::All);
    b.push(
        e,
        Inst::ScheduleNba {
            dst: SigPlace { slot: mem, sel },
            src: vaa,
            delay: None,
        },
    );
    // 予約の後で添字を変えても、予約した要素 (1) に書く。
    b.op(e, Place::Temp(t), MirOp::Copy, &[i2], VType::INTEGER);
    // 代入内遅延: q <= #10 8'h55。
    b.push(
        e,
        Inst::ScheduleNba {
            dst: SigPlace::whole(q),
            src: v55,
            delay: Some(ten),
        },
    );
    d.initial(b);
    let run = run(d.build());
    assert_eq!(run.result.exit_code, 0);
    assert_eq!(
        LogicVec::from_ref(lref(&run.elem_words(mem, &[1]))).to_u64(),
        Some(0xaa)
    );
    assert!(LogicVec::from_ref(lref(&run.elem_words(mem, &[2]))).has_unknown());
    assert_eq!(run.logic(q).to_u64(), Some(0x55));
    assert_eq!(run.result.time, 10);
}

fn lref(w: &[u64]) -> svsim_logic::LogicRef<'_> {
    svsim_logic::LogicRef::from_planar(8, w)
}

/// 名前付きイベント (§15.5.1): `Trigger` で待っているスレッドが起きる。
#[test]
fn trigger_wakes_waiter() {
    let mut d = DesignB::new();
    let ev = d.event();
    let r = d.sig(L8);
    let sens = d.sens(&[(ev.as_u32(), EdgeFilter::Any)]);
    let (one, d3) = (d.c(L8, 1), d.c(VType::INTEGER, 3));
    let mut w = BodyB::new();
    let after = w.block();
    w.term(
        bb(0),
        Terminator::WaitEvent {
            sens,
            resume: after,
        },
    );
    w.store(after, SigPlace::whole(r), one);
    d.initial(w);
    let mut g = BodyB::new();
    let b1 = g.block();
    g.term(
        bb(0),
        Terminator::Delay {
            amount: d3,
            resume: b1,
        },
    );
    g.push(b1, Inst::Trigger { ev });
    d.initial(g);
    let run = run(d.build());
    assert_eq!(run.logic(r).to_u64(), Some(1));
    assert_eq!(run.result.time, 3);
}

/// システムタスクの引数は値として RtCtx に渡る: `$finish(2)` (§20.2) で終わり、後の命令は実行しない。
#[test]
fn finish_passes_argument_and_stops() {
    let mut d = DesignB::new();
    let r = d.sig(L8);
    let two = d.c(VType::INTEGER, 2);
    let one = d.c(L8, 1);
    let mut b = BodyB::new();
    b.sys_task(bb(0), SysTaskId::Finish, None, &[SysArg::Val(two)]);
    b.store(bb(0), SigPlace::whole(r), one);
    d.initial(b);
    let run = run(d.build());
    assert_eq!(run.result.reason, ExitReason::Finish { verbosity: 2 });
    assert!(
        run.logic(r).has_unknown(),
        "store after $finish must not run"
    );
}

/// システム関数の実行時エラー (未対応の関数) は `Suspend::Error` になり、終了コード 3 で終わる。
#[test]
fn sys_func_error_propagates() {
    let mut d = DesignB::new();
    let r = d.sig(VType::INTEGER);
    let name = d.cl(
        &LogicVec::from_u64(16, u64::from(u16::from_be_bytes(*b"ab"))),
        false,
    );
    let mut b = BodyB::new();
    b.sys_func(
        bb(0),
        SysFuncId::FOpen,
        Place::Sig(SigPlace::whole(r)),
        &[SysArg::Val(name)],
    );
    d.initial(b);
    let run = run(d.build());
    assert_eq!(run.result.exit_code, 3, "{:?}", run.result);
}

/// 燃料 (plan.md §6.6): 0 遅延の無限ループは燃料が尽きて `RT` エラーになる。同じ燃料なら同じ結果。
#[test]
fn fuel_exhaustion_stops_infinite_loop() {
    let build = || {
        let mut d = DesignB::new();
        let a = d.sig(L8);
        let one = d.c(L8, 1);
        let mut b = BodyB::new();
        let lp = b.block();
        b.term(bb(0), Terminator::Jump(lp));
        b.op(
            lp,
            Place::Sig(SigPlace::whole(a)),
            MirOp::Add,
            &[Operand::Sig(SigPlace::whole(a)), one],
            L8,
        );
        b.term(lp, Terminator::Jump(lp));
        d.initial(b);
        (d.build(), a)
    };
    let opts = SimOptions {
        fuel: 1000,
        ..SimOptions::default()
    };
    let (d1, a) = build();
    let r1 = run_with(d1, opts.clone());
    assert_eq!(r1.result.reason, ExitReason::Error(RuntimeError::Fuel));
    assert_eq!(r1.result.exit_code, 3);
    let (d2, _) = build();
    let r2 = run_with(d2, opts);
    assert_eq!(r1.words(a), r2.words(a), "same fuel, same state");
}

/// `Call`/`Return`/`Fork` は M1-T15b の担当: いまは `UN6001` のエラーで止まる。
#[test]
fn call_is_reported_unimplemented() {
    let mut d = DesignB::new();
    let f = d.func(FuncKind::Function, {
        let mut fb = BodyB::new();
        fb.term(bb(0), Terminator::Return);
        fb
    });
    let mut b = BodyB::new();
    let next = b.block();
    b.term(
        bb(0),
        Terminator::Call {
            func: f,
            target: CallTarget::Same,
            args: ArgRange::EMPTY,
            ret: None,
            outs: vec![],
            next,
        },
    );
    d.initial(b);
    let run = run(d.build());
    match &run.result.reason {
        ExitReason::Error(e) => assert_eq!(e.code(), svsim_interp::codes::UN6001),
        other => panic!("unexpected {other:?}"),
    }
}

/// 実数の演算 (§6.12、§11.4.3): 加算・比較、整数 → 実数 (X は 0)、実数 → 整数 (四捨五入、
/// ちょうど半分は 0 から遠い方。§6.12.1)、`?:` の条件が X なら 0.0 (§11.4.11)。
#[test]
fn real_ops() {
    let mut d = DesignB::new();
    let rs = d.sig(VType::Real);
    let ri = d.sig(VType::INTEGER);
    let rn = d.sig(VType::INTEGER);
    let rr = d.sig(VType::Real);
    let rc = d.sig(VType::Real);
    let rl = d.sig(L1);
    let (a, bb_) = (d.cr(1.25), d.cr(1.25));
    let (h, mh) = (d.cr(2.5), d.cr(-1.5));
    let x4 = d.cl(&lv("1x10"), false);
    let cx = d.cl(&lv("x"), false);
    let mut b = BodyB::new();
    let e = bb(0);
    b.op(
        e,
        Place::Sig(SigPlace::whole(rs)),
        MirOp::Add,
        &[a, bb_],
        VType::Real,
    );
    b.op(
        e,
        Place::Sig(SigPlace::whole(ri)),
        MirOp::RealToInt,
        &[h],
        VType::INTEGER,
    );
    b.op(
        e,
        Place::Sig(SigPlace::whole(rn)),
        MirOp::RealToInt,
        &[mh],
        VType::INTEGER,
    );
    b.op(
        e,
        Place::Sig(SigPlace::whole(rr)),
        MirOp::ToReal { signed: false },
        &[x4],
        VType::Real,
    );
    b.op(
        e,
        Place::Sig(SigPlace::whole(rc)),
        MirOp::Cond,
        &[cx, h, mh],
        VType::Real,
    );
    b.op(
        e,
        Place::Sig(SigPlace::whole(rl)),
        MirOp::Lt { signed: true },
        &[mh, h],
        L1,
    );
    d.initial(b);
    let run = run(d.build());
    assert_eq!(run.real(rs), 2.5);
    assert_eq!(run.logic(ri).to_i64(true), Some(3));
    assert_eq!(run.logic(rn).to_i64(true), Some(-2));
    assert_eq!(run.real(rr), 10.0, "4'b1x10 -> 10.0 (X as 0)");
    assert_eq!(run.real(rc), 0.0);
    assert_eq!(run.logic(rl).to_u64(), Some(1));
}

/// 4 値の `?:` (§11.4.11): 条件が X ならビットごとに合成 (両方 0 → 0、両方 1 → 1、それ以外 X)。
/// 幅 ≤ 64 と > 64 で同じ。
#[test]
fn cond_merges_bits_on_unknown() {
    for w in [4u32, 130] {
        let mut d = DesignB::new();
        let ty = VType::int(w, false, true);
        let r = d.sig(ty);
        let t = LogicVec::from_bits_str(&format!("{}1100", "0".repeat(w as usize - 4))).unwrap();
        let f = LogicVec::from_bits_str(&format!("{}1010", "0".repeat(w as usize - 4))).unwrap();
        let (ot, of) = (d.cl(&t, false), d.cl(&f, false));
        let cz = d.cl(&lv("z"), false);
        let mut b = BodyB::new();
        b.op(
            bb(0),
            Place::Sig(SigPlace::whole(r)),
            MirOp::Cond,
            &[cz, ot, of],
            ty,
        );
        d.initial(b);
        let run = run(d.build());
        let s = run.bstr(r);
        assert!(s.ends_with("1xx0"), "w{w}: {s}");
        assert_eq!(s, t.cond_merge(&f).to_bits_string());
    }
}

/// `@(式)` の形 2 の一致判定 (§9.4.2): `Any` は `!==`、`Pos`/`Neg` は LSB の遷移。
#[test]
fn edge_match() {
    let mut d = DesignB::new();
    let cases = [
        (EdgeFilter::Any, "0x", "0x", "0"),
        (EdgeFilter::Any, "0x", "0z", "1"),
        (EdgeFilter::Pos, "10", "01", "1"),
        (EdgeFilter::Pos, "0x", "01", "1"),
        (EdgeFilter::Pos, "01", "00", "0"),
        (EdgeFilter::Neg, "01", "1x", "1"),
        (EdgeFilter::Neg, "00", "11", "0"),
    ];
    let mut b = BodyB::new();
    let mut sigs = Vec::new();
    for (e, old, new, want) in cases {
        let r = d.sig(VType::int(1, false, false));
        let (o, n) = (d.cl(&lv(old), false), d.cl(&lv(new), false));
        b.op(
            bb(0),
            Place::Sig(SigPlace::whole(r)),
            MirOp::EdgeMatch(e),
            &[o, n],
            VType::int(1, false, false),
        );
        sigs.push((r, want, e, old, new));
    }
    d.initial(b);
    let run = run(d.build());
    for (r, want, e, old, new) in sigs {
        assert_eq!(run.bstr(r), want, "{e:?} {old} -> {new}");
    }
}

/// §9.4.1 (TC70): 負の遅延は 64 ビットの 2 の補数を符号なしとして読む。32 ビット符号付きの `-1` は
/// 2^64-1 刻み (時刻 1 から待つと `now + ticks` が溢れ、事象は起きず `RT0008` の警告。N-14)。
/// 符号なしの 32 ビットの 0xffff_ffff はそのままの刻み。幅 65 以上: 上位のワードが 0 でない正の値は
/// MAX (起きない)、上位が 0 ならその値。幅 > 64 の符号付きの負の値は下位 64 ビット。
/// `` `timescale 1ns/100ps`` の `#1.55` は 16 刻み、`#1.54` は 15 刻み (精度に四捨五入。V-31)。
#[test]
fn delay_negative_wide_and_fraction() {
    enum Amt {
        /// (幅, 符号付き, 下位ワード, 上位ワード)
        I(u32, bool, u64, u64),
        R(f64),
    }
    // (単位, 精度, 遅延, 期待する再開の時刻 (None は起きない))
    let cases = [
        (
            TimeExp::NS,
            TimeExp::NS,
            Amt::I(32, true, 0xffff_ffff, 0),
            None,
        ),
        (TimeExp::NS, TimeExp::NS, Amt::I(8, true, 0xff, 0), None),
        // 8 ビットの -2 → 2^64-2 刻み: 時刻 1 + 2^64-2 = 2^64-1 (= SimTime::MAX) は「起きない」側
        // (runtime の wake_time。時刻 0 からの `#(-1)` も同じ扱いにするため)。
        (TimeExp::NS, TimeExp::NS, Amt::I(8, true, 0xfe, 0), None),
        // 8 ビットの -3 → 2^64-3 刻み: 時刻 2^64-2 に起きる。
        (
            TimeExp::NS,
            TimeExp::NS,
            Amt::I(8, true, 0xfd, 0),
            Some(u64::MAX - 1),
        ),
        (
            TimeExp::NS,
            TimeExp::NS,
            Amt::I(32, false, 0xffff_ffff, 0),
            Some(1 + 0xffff_ffffu64),
        ),
        (TimeExp::NS, TimeExp::NS, Amt::I(65, false, 0, 1), None),
        (TimeExp::NS, TimeExp::NS, Amt::I(65, false, 5, 0), Some(6)),
        (TimeExp::NS, TimeExp::NS, Amt::I(70, false, 5, 0), Some(6)),
        // 幅 70 の符号付き -1 → 下位 64 ビット = 2^64-1 → 溢れて起きない。
        (TimeExp::NS, TimeExp::NS, Amt::I(70, true, !0, 0x3f), None),
        // 幅 70 の符号付き -3 → 下位 64 ビット = 2^64-3 → 時刻 2^64-2。
        (
            TimeExp::NS,
            TimeExp::NS,
            Amt::I(70, true, !2, 0x3f),
            Some(u64::MAX - 1),
        ),
        // 幅 70 の符号付き -2^69 (下位 64 ビットが 0): -2^63 より小さいので MAX。
        (TimeExp::NS, TimeExp::NS, Amt::I(70, true, 0, 0x20), None),
        (TimeExp::NS, TimeExp(-10), Amt::R(1.55), Some(10 + 16)),
        (TimeExp::NS, TimeExp(-10), Amt::R(1.54), Some(10 + 15)),
    ];
    for (k, (unit, prec, amt, want)) in cases.into_iter().enumerate() {
        let mut d = DesignB::new();
        d.unit = unit;
        d.precision = prec;
        d.global = prec;
        let r = d.sig(L8);
        let a = match amt {
            Amt::I(w, signed, lo, hi) => {
                let mut v = LogicVec::zero(w);
                for i in 0..w {
                    let word = if i < 64 { lo } else { hi };
                    let bit = (word >> (i % 64)) & 1 == 1;
                    v.set_bit(
                        i,
                        if bit {
                            svsim_logic::Logic::L1
                        } else {
                            svsim_logic::Logic::L0
                        },
                    );
                }
                d.cl(&v, signed)
            }
            Amt::R(v) => d.cr(v),
        };
        // まず 1 単位待つ (時刻 0 からの 2^64-1 は溢れないため)。
        let one_unit = d.c(VType::INTEGER, 1);
        let one = d.c(L8, 1);
        let mut b = BodyB::new();
        let b1 = b.block();
        let b2 = b.block();
        b.term(
            bb(0),
            Terminator::Delay {
                amount: one_unit,
                resume: b1,
            },
        );
        b.term(
            b1,
            Terminator::Delay {
                amount: a,
                resume: b2,
            },
        );
        b.store(b2, SigPlace::whole(r), one);
        d.initial(b);
        let run = run(d.build());
        let start = if prec == TimeExp::NS { 1 } else { 10 };
        match want {
            Some(t) => {
                assert_eq!(run.result.time, t, "case {k}");
                assert_eq!(run.logic(r).to_u64(), Some(1), "case {k}");
            }
            None => {
                assert_eq!(run.result.time, start, "case {k}");
                assert!(run.logic(r).has_unknown(), "case {k}: must not resume");
                let diags = run.out.diags();
                assert_eq!(diags.len(), 1, "case {k}");
                assert_eq!(diags[0].code.0, "RT0008", "case {k}");
            }
        }
    }
}
