//! `run_func` (plan.md §6.2・§6.6、B-2、M1-T15b): `$strobe`/`$monitor` の合成関数 (§21.2.2、§21.2.3) と
//! 定数でない初期化子 (`InitAction::Run`、§6.8、plan.md §5.5) が interp 経由で動くこと。
//! 合成関数・初期化関数の中から利用者関数を呼ぶ (活性化は `func_stack`。R-7: Rust の再帰を使わない)。

mod exec_common;

use exec_common::*;
use svsim_common::Idx;
use svsim_logic::fmt::FmtRadix;
use svsim_mir::*;
use svsim_runtime::{ExitReason, RuntimeError, SimOptions};

const I32: VType = VType::INTEGER;
const L8: VType = VType::int(8, false, true);

fn bb(i: usize) -> BlockId {
    BlockId::new(i)
}

fn sig(s: LocalSigId) -> Operand {
    Operand::Sig(SigPlace::whole(s))
}

fn auto(id: AutoId) -> Operand {
    Operand::Auto(AutoPlace {
        up: 0,
        id,
        sel: Sel::WHOLE,
    })
}

fn auto_p(id: AutoId) -> Place {
    Place::Auto(AutoPlace {
        up: 0,
        id,
        sel: Sel::WHOLE,
    })
}

fn call(func: FuncId, args: ArgRange, ret: Option<Place>, next: BlockId) -> Terminator {
    Terminator::Call {
        func,
        target: CallTarget::Same,
        args,
        ret,
        outs: vec![],
        next,
    }
}

/// `function [7:0] inc(input [7:0] x); inc = x + 1; endfunction`。static なら引数・戻り値は
/// `SubrStatic` の信号 (Postponed でも書いてよい。N-7)。
fn inc_fn(d: &mut DesignB, lifetime: Lifetime) -> FuncId {
    let one = d.c(L8, 1);
    let mut b = BodyB::new();
    let (xo, xp, rpl, rp) = match lifetime {
        Lifetime::Automatic => {
            let x = b.auto(L8);
            let r = b.auto(L8);
            (auto(x), ParamPlace::Auto(x), auto_p(r), ParamPlace::Auto(r))
        }
        Lifetime::Static => {
            let x = d.subr_static(L8);
            let r = d.subr_static(L8);
            (
                sig(x),
                ParamPlace::Static(x),
                Place::Sig(SigPlace::whole(r)),
                ParamPlace::Static(r),
            )
        }
    };
    b.op(bb(0), rpl, MirOp::Add, &[xo, one], L8);
    b.term(bb(0), Terminator::Return);
    d.subr(
        FuncKind::Function,
        lifetime,
        vec![(ParamDir::Input, L8, xp)],
        Some((L8, rp)),
        b,
    )
}

/// `$strobe("%0d", inc(a))` / `$monitor("%0d", inc(a))` の合成関数 (B-2): 引数を評価して一時値に置き Return。
fn sysargs_fn(d: &mut DesignB, sys: SysTaskId, user: FuncId, a: LocalSigId) -> FuncId {
    let fmt = d.format(&[FmtArg::Literal(b"%0d"), FmtArg::Value], FmtRadix::Dec);
    let mut b = BodyB::new();
    let SysArg::Str(sr) = b.str_arg(b"%0d") else {
        unreachable!()
    };
    let t = b.temp(L8);
    let b1 = b.block();
    let args = b.args(&[sig(a)]);
    b.term(bb(0), call(user, args, Some(Place::Temp(t)), b1));
    b.term(b1, Terminator::Return);
    d.func(
        FuncKind::SysArgs {
            sys,
            fmt: Some(fmt),
            args: vec![
                SysArgSlot::Str(sr),
                SysArgSlot::Val {
                    temp: t,
                    ty: L8,
                    compare: true,
                },
            ],
        },
        b,
    )
}

/// §21.2.2: `a = 1; $strobe("%0d", inc(a)); a = 2;` → Postponed の値で `3`。利用者関数は static
/// (`SubrStatic` への書き込みが Postponed で許される。N-7) と automatic の両方。
#[test]
fn strobe_calls_user_function_in_postponed() {
    for lifetime in [Lifetime::Static, Lifetime::Automatic] {
        let mut d = DesignB::new();
        let a = d.sig(L8);
        let user = inc_fn(&mut d, lifetime);
        let sf = sysargs_fn(&mut d, SysTaskId::Strobe, user, a);
        let (c1, c2) = (d.c(L8, 1), d.c(L8, 2));
        let mut b = BodyB::new();
        b.store(bb(0), SigPlace::whole(a), c1);
        b.push(bb(0), Inst::Strobe { func: sf });
        b.store(bb(0), SigPlace::whole(a), c2);
        d.initial(b);
        let r = run(d.build());
        assert_eq!(r.result.reason, ExitReason::NoEvents, "{lifetime:?}");
        assert_eq!(r.out.stdout_string(), "3\n", "{lifetime:?}");
        assert_eq!(r.sim.frames().live_words(), 0);
    }
}

/// §21.2.3: `$monitor("%0d", inc(a))` は値が変わった時刻だけ表示する。
#[test]
fn monitor_calls_user_function_each_slot() {
    let mut d = DesignB::new();
    let a = d.sig(L8);
    let user = inc_fn(&mut d, Lifetime::Automatic);
    let mf = sysargs_fn(&mut d, SysTaskId::Monitor, user, a);
    let (c1, c5, one) = (d.c(L8, 1), d.c(L8, 5), d.c(I32, 1));
    let mut b = BodyB::new();
    let (b1, b2) = (b.block(), b.block());
    b.store(bb(0), SigPlace::whole(a), c1);
    b.push(bb(0), Inst::Monitor { func: mf });
    b.term(
        bb(0),
        Terminator::Delay {
            amount: one,
            resume: b1,
        },
    );
    b.store(b1, SigPlace::whole(a), c5);
    b.term(
        b1,
        Terminator::Delay {
            amount: one,
            resume: b2,
        },
    );
    b.store(b2, SigPlace::whole(a), c5);
    d.initial(b);
    let r = run(d.build());
    assert_eq!(r.out.stdout_string(), "2\n6\n");
}

/// 合成関数から呼んだ利用者関数の中の `$finish` は `FuncOutcome::Finish` で runtime に伝わる (N-7、§20.2)。
#[test]
fn finish_inside_user_function_in_postponed() {
    let mut d = DesignB::new();
    let a = d.sig(L8);
    let mut b = BodyB::new();
    let x = b.auto(L8);
    let rr = b.auto(L8);
    b.sys_task(bb(0), SysTaskId::Finish, None, &[]);
    b.op(bb(0), auto_p(rr), MirOp::Copy, &[auto(x)], L8);
    b.term(bb(0), Terminator::Return);
    let user = d.subr(
        FuncKind::Function,
        Lifetime::Automatic,
        vec![(ParamDir::Input, L8, ParamPlace::Auto(x))],
        Some((L8, ParamPlace::Auto(rr))),
        b,
    );
    let sf = sysargs_fn(&mut d, SysTaskId::Strobe, user, a);
    let mut b = BodyB::new();
    b.push(bb(0), Inst::Strobe { func: sf });
    d.initial(b);
    let r = run(d.build());
    assert!(
        matches!(r.result.reason, ExitReason::Finish { .. }),
        "{:?}",
        r.result.reason
    );
}

// ---------------------------------------------------------------------------------------------
// InitAction::Run (§6.8、plan.md §5.5)
// ---------------------------------------------------------------------------------------------

/// `function automatic integer f(input integer n); f = (n <= 0) ? 0 : n + f(n-1); endfunction`
fn sum_fn(d: &mut DesignB) -> FuncId {
    let me = d.next_func();
    let (zero, one) = (d.c(I32, 0), d.c(I32, 1));
    let mut b = BodyB::new();
    let n = b.auto(I32);
    let r = b.auto(I32);
    let (c, m, t) = (b.temp(VType::int(1, false, true)), b.temp(I32), b.temp(I32));
    let (b1, b2, b3) = (b.block(), b.block(), b.block());
    b.op(
        bb(0),
        Place::Temp(c),
        MirOp::Le { signed: true },
        &[auto(n), zero],
        VType::int(1, false, true),
    );
    b.term(
        bb(0),
        Terminator::Branch {
            cond: Operand::Temp(c),
            then_: b1,
            else_: b2,
            unknown: None,
        },
    );
    b.op(b1, auto_p(r), MirOp::Copy, &[zero], I32);
    b.term(b1, Terminator::Return);
    b.op(b2, Place::Temp(m), MirOp::Sub, &[auto(n), one], I32);
    let args = b.args(&[Operand::Temp(m)]);
    b.term(b2, call(me, args, Some(Place::Temp(t)), b3));
    b.op(b3, auto_p(r), MirOp::Add, &[auto(n), Operand::Temp(t)], I32);
    b.term(b3, Terminator::Return);
    let f = d.subr(
        FuncKind::Function,
        Lifetime::Automatic,
        vec![(ParamDir::Input, I32, ParamPlace::Auto(n))],
        Some((I32, ParamPlace::Auto(r))),
        b,
    );
    assert_eq!(f, me);
    f
}

/// `integer v = f(n);` の初期化子 (`InitAction::Run` の引数なしの関数が `f(n)` を呼んで `v` に書く)。
fn init_design(n: u64) -> (DesignB, LocalSigId) {
    let mut d = DesignB::new();
    let v = d.sig(I32);
    let f = sum_fn(&mut d);
    let nc = d.c(I32, n);
    let mut b = BodyB::new();
    let t = b.temp(I32);
    let b1 = b.block();
    let args = b.args(&[nc]);
    b.term(bb(0), call(f, args, Some(Place::Temp(t)), b1));
    b.store(b1, SigPlace::whole(v), Operand::Temp(t));
    b.term(b1, Terminator::Return);
    let g = d.func(FuncKind::Function, b);
    d.extra_init.push(InitAction::Run {
        func: g,
        inst: InstId::new(0),
    });
    (d, v)
}

/// 初期化子の関数が利用者関数を呼び、値が時刻 0 の前に入る。
#[test]
fn init_run_calls_user_function() {
    let (d, v) = init_design(10);
    let r = run(d.build());
    assert_eq!(r.result.reason, ExitReason::NoEvents);
    assert_eq!(r.words(v), vec![55, 0]);
    assert_eq!(r.sim.frames().live_words(), 0);
}

/// `initial $strobe("%0d", f(n));` (合成関数の中で `f(n)` を呼ぶ。§21.2.2)。
fn strobe_design(n: u64) -> DesignB {
    let mut d = DesignB::new();
    let f = sum_fn(&mut d);
    let nc = d.c(I32, n);
    let fmt = d.format(&[FmtArg::Literal(b"%0d"), FmtArg::Value], FmtRadix::Dec);
    let mut b = BodyB::new();
    let SysArg::Str(sr) = b.str_arg(b"%0d") else {
        unreachable!()
    };
    let t = b.temp(I32);
    let b1 = b.block();
    let args = b.args(&[nc]);
    b.term(bb(0), call(f, args, Some(Place::Temp(t)), b1));
    b.term(b1, Terminator::Return);
    let sf = d.func(
        FuncKind::SysArgs {
            sys: SysTaskId::Strobe,
            fmt: Some(fmt),
            args: vec![
                SysArgSlot::Str(sr),
                SysArgSlot::Val {
                    temp: t,
                    ty: I32,
                    compare: true,
                },
            ],
        },
        b,
    );
    let mut p = BodyB::new();
    p.push(bb(0), Inst::Strobe { func: sf });
    d.initial(p);
    d
}

/// R-7 / Q-7: `run_func` の中の深さも `--max-call-depth` (`RtCtx::max_call_depth`) で、上限ちょうど
/// (既定 10000) まで許し、+1 で `CallDepth`。深さ 10000 は cargo test の既定のスレッドで実行する
/// (Rust の再帰を使わない)。深さは最下段 (初期化関数・合成関数) を除いた数で、`f(n)` は n + 1 段。
#[test]
fn run_func_depth_limit() {
    let (d, v) = init_design(9999); // f が 10000 段
    let r = run(d.build());
    assert_eq!(r.result.reason, ExitReason::NoEvents);
    assert_eq!(r.words(v), vec![49_995_000, 0]);

    let (d, _) = init_design(10_000);
    let r = run(d.build());
    assert_eq!(
        r.result.reason,
        ExitReason::Error(RuntimeError::CallDepth { limit: 10_000 })
    );
}

/// Q-7: 小さな上限 (`max_call_depth: 50`) で、`InitAction::Run` と `$strobe` の両方の経路の境界
/// (深さ 50 は可、51 はエラー)。
#[test]
fn run_func_depth_limit_small() {
    let opts = SimOptions {
        max_call_depth: 50,
        ..SimOptions::default()
    };
    for (n, ok) in [(49u64, true), (50, false)] {
        // InitAction::Run。
        let (d, v) = init_design(n);
        let r = run_with(d.build(), opts.clone());
        if ok {
            assert_eq!(r.result.reason, ExitReason::NoEvents);
            assert_eq!(r.words(v), vec![n * (n + 1) / 2, 0]);
        } else {
            assert_eq!(
                r.result.reason,
                ExitReason::Error(RuntimeError::CallDepth { limit: 50 })
            );
        }
        // $strobe (Postponed)。
        let r = run_with(strobe_design(n).build(), opts.clone());
        if ok {
            assert_eq!(r.result.reason, ExitReason::NoEvents);
            assert_eq!(r.out.stdout_string(), format!("{}\n", n * (n + 1) / 2));
        } else {
            assert_eq!(
                r.result.reason,
                ExitReason::Error(RuntimeError::CallDepth { limit: 50 })
            );
            assert_eq!(r.out.stdout_string(), "");
        }
    }
}

/// minor-4: 深さの判定は引数の評価・static 引数への書き込み・フレームの確保より前 (`run_func`)。
/// 上限 0 で初期化関数から static 関数 `h(5)` を呼ぶと、`h` の引数 (SubrStatic) は初期値 X のまま。
#[test]
fn run_func_depth_error_writes_nothing() {
    let mut d = DesignB::new();
    let hn = d.subr_static(I32);
    let hr = d.subr_static(I32);
    let mut hb = BodyB::new();
    hb.term(bb(0), Terminator::Return);
    let h = d.subr(
        FuncKind::Function,
        Lifetime::Static,
        vec![(ParamDir::Input, I32, ParamPlace::Static(hn))],
        Some((I32, ParamPlace::Static(hr))),
        hb,
    );
    let five = d.c(I32, 5);
    let mut b = BodyB::new();
    let b1 = b.block();
    let args = b.args(&[five]);
    b.term(bb(0), call(h, args, None, b1));
    b.term(b1, Terminator::Return);
    let g = d.func(FuncKind::Function, b);
    d.extra_init.push(InitAction::Run {
        func: g,
        inst: InstId::new(0),
    });
    let opts = SimOptions {
        max_call_depth: 0,
        ..SimOptions::default()
    };
    let r = run_with(d.build(), opts);
    assert_eq!(
        r.result.reason,
        ExitReason::Error(RuntimeError::CallDepth { limit: 0 })
    );
    assert_eq!(r.bstr(hn), "x".repeat(32));
}
