//! M1-TC75 / M1-TC67 (一部): 関数・タスクの呼び出し、フレーム、fork (IEEE 1800-2023 §13、§9.3.2、
//! plan.md §5.4・§6.6、B-1、R-7)。
//!
//! 手で組んだ MIR (検証器を通す) で、B-1 の 5 つの状況 (TC42 の値) を確かめる:
//! (1) automatic の再帰 `f = a + f(n-1)` (呼び出しの前に評価した値がフレームの一時値に残る)、
//! (2) 同じ automatic タスクを 2 プロセスから並行に (`repeat` の回数と代入内遅延の値が呼び出しごと)、
//! (3) static タスクの一時値が呼び出しごと (引数は共有)、(4) automatic タスクの中の fork/join で子が
//! 親の automatic 変数を `AutoPlace { up: 1 }` で読み書き、(5) `?:` の条件が X で両方の枝の関数を呼ぶ。
//! ほかに、output/inout の書き戻し (動的な添字は呼び出し時。[要VCS確認 V-40])、呼び出しの深さの上限
//! (Q-7: 上限ちょうどまで許し +1 でエラー。深さはプロセス本体を除いた呼び出しの数)、フレームの上限。
//!
//! 深さ 10000 の再帰は cargo test の既定のスレッドで実行する (Rust の再帰を使わないので落ちない。R-7)。

mod exec_common;

use exec_common::*;
use svsim_common::Idx;
use svsim_logic::fmt::FmtRadix;
use svsim_mir::*;
use svsim_runtime::{ExitReason, RuntimeError, SimOptions};

const I32: VType = VType::INTEGER;
const L1: VType = VType::int(1, false, true);
const L4: VType = VType::int(4, false, true);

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

fn auto_p(up: u8, id: AutoId) -> Place {
    Place::Auto(AutoPlace {
        up,
        id,
        sel: Sel::WHOLE,
    })
}

fn sigp(s: LocalSigId) -> Place {
    Place::Sig(SigPlace::whole(s))
}

/// `$display(fmt, vals…)` を足す (§21.2.1)。
fn display(d: &mut DesignB, b: &mut BodyB, blk: BlockId, fmt: &[u8], vals: &[Operand]) {
    let mut fa = vec![FmtArg::Literal(fmt)];
    fa.extend(vals.iter().map(|_| FmtArg::Value));
    let f = d.format(&fa, FmtRadix::Dec);
    let mut a = vec![b.str_arg(fmt)];
    a.extend(vals.iter().map(|&v| SysArg::Val(v)));
    b.sys_task(blk, SysTaskId::Display, Some(f), &a);
}

/// `Call` の終端。
fn call(
    func: FuncId,
    args: ArgRange,
    ret: Option<Place>,
    outs: Vec<(u32, Place)>,
    next: BlockId,
) -> Terminator {
    Terminator::Call {
        func,
        target: CallTarget::Same,
        args,
        ret,
        outs,
        next,
    }
}

// ---------------------------------------------------------------------------------------------
// (1) automatic の再帰 (§13.4.2)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Form {
    /// `f = n + f(n-1)`。`n` は呼び出しの前に一時値へ評価する (B-1 の 1)。f(0) = 0。
    AddBefore,
    /// `f = f(n-1) + n`。`n` (automatic) は呼び出しの後に読む。f(0) = 0。
    AddAfter,
    /// `f = n * f(n-1)`。f(0) = 1。
    Mul,
}

/// `function automatic integer f(input integer n); if (n <= 0) f = base; else f = … f(n-1) …; endfunction`
fn rec_fn(d: &mut DesignB, form: Form, lifetime: Lifetime) -> (FuncId, Option<LocalSigId>) {
    let me = d.next_func();
    let mut b = BodyB::new();
    // static のときは引数・戻り値を SubrStatic の信号に置く (§13.4.2: 共有)。
    let (n_op, n_pl, r_pl, sn) = match lifetime {
        Lifetime::Automatic => {
            let n = b.auto(I32);
            let r = b.auto(I32);
            (auto(n), ParamPlace::Auto(n), ParamPlace::Auto(r), None)
        }
        Lifetime::Static => {
            let n = d.subr_static(I32);
            let r = d.subr_static(I32);
            (
                sig(n),
                ParamPlace::Static(n),
                ParamPlace::Static(r),
                Some(n),
            )
        }
    };
    let r_place = match r_pl {
        ParamPlace::Auto(r) => auto_p(0, r),
        ParamPlace::Static(r) => sigp(r),
    };
    let c = b.temp(L1);
    let m = b.temp(I32);
    let a = b.temp(I32);
    let t = b.temp(I32);
    let zero = d.c(I32, 0);
    let one = d.c(I32, 1);
    let (b1, b2, b3) = (b.block(), b.block(), b.block());
    b.op(
        bb(0),
        Place::Temp(c),
        MirOp::Le { signed: true },
        &[n_op, zero],
        L1,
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
    let base = match form {
        Form::Mul => one,
        _ => zero,
    };
    b.op(b1, r_place, MirOp::Copy, &[base], I32);
    b.term(b1, Terminator::Return);
    b.op(b2, Place::Temp(a), MirOp::Copy, &[n_op], I32);
    b.op(b2, Place::Temp(m), MirOp::Sub, &[n_op, one], I32);
    let args = b.args(&[Operand::Temp(m)]);
    b.term(b2, call(me, args, Some(Place::Temp(t)), vec![], b3));
    match form {
        Form::AddBefore => b.op(
            b3,
            r_place,
            MirOp::Add,
            &[Operand::Temp(a), Operand::Temp(t)],
            I32,
        ),
        Form::AddAfter => b.op(b3, r_place, MirOp::Add, &[Operand::Temp(t), n_op], I32),
        Form::Mul => b.op(
            b3,
            r_place,
            MirOp::Mul,
            &[Operand::Temp(a), Operand::Temp(t)],
            I32,
        ),
    }
    b.term(b3, Terminator::Return);
    let f = d.subr(
        FuncKind::Function,
        lifetime,
        vec![(ParamDir::Input, I32, n_pl)],
        Some((I32, r_pl)),
        b,
    );
    assert_eq!(f, me);
    (f, sn)
}

/// `initial res = f(n);` を足して `res` を返す。
fn call_once(d: &mut DesignB, f: FuncId, n: u64) -> LocalSigId {
    let res = d.sig(I32);
    let nc = d.c(I32, n);
    let mut b = BodyB::new();
    let t = b.temp(I32);
    let b1 = b.block();
    let args = b.args(&[nc]);
    b.term(bb(0), call(f, args, Some(Place::Temp(t)), vec![], b1));
    b.store(b1, SigPlace::whole(res), Operand::Temp(t));
    d.initial(b);
    res
}

fn int_of(r: &Run, s: LocalSigId) -> u64 {
    let w = r.words(s);
    assert_eq!(w[1], 0, "value has X/Z bits");
    w[0]
}

/// TC42 (1): `f = n + f(n-1)` で f(10) = 55、f(100) = 5050。`n * f(n-1)` で f(5) = 120。
/// 呼び出しの後で `n` を読む形でも同じ値 (automatic なので `n` は呼び出しごと。§13.4.2)。
#[test]
fn automatic_recursion_values() {
    for (form, n, want) in [
        (Form::AddBefore, 10, 55),
        (Form::AddBefore, 100, 5050),
        (Form::AddAfter, 10, 55),
        (Form::AddAfter, 100, 5050),
        (Form::Mul, 5, 120),
    ] {
        let mut d = DesignB::new();
        let (f, _) = rec_fn(&mut d, form, Lifetime::Automatic);
        let res = call_once(&mut d, f, n);
        let r = run(d.build());
        assert_eq!(r.result.reason, ExitReason::NoEvents);
        assert_eq!(int_of(&r, res), want, "n = {n}");
        // 全フレームが返っている (initial は終わった。plan.md §5.4)。
        assert_eq!(r.sim.frames().live_words(), 0);
    }
}

/// R-7 / TC67: 深さ 10000 (= 既定の `--max-call-depth`) の再帰は正常終了し、10001 は `RT` エラー
/// (終了コード 3)。cargo test の既定のスレッドで実行する (Rust の再帰を使わない)。
/// 深さ = プロセス本体を除いた活性化の数。`initial res = f(n)` は n + 1 段になる。
#[test]
fn recursion_depth_10000_on_default_thread() {
    let mut d = DesignB::new();
    let (f, _) = rec_fn(&mut d, Form::AddBefore, Lifetime::Automatic);
    let res = call_once(&mut d, f, 9999); // 10000 段
    let r = run(d.build());
    assert_eq!(r.result.reason, ExitReason::NoEvents);
    assert_eq!(int_of(&r, res), 49_995_000);

    let mut d = DesignB::new();
    let (f, _) = rec_fn(&mut d, Form::AddBefore, Lifetime::Automatic);
    call_once(&mut d, f, 10_000); // 10001 段
    let r = run(d.build());
    assert_eq!(
        r.result.reason,
        ExitReason::Error(RuntimeError::CallDepth { limit: 10_000 })
    );
    assert_eq!(r.result.exit_code, 3);
}

/// Q-7: 小さな上限 (50) でも、ちょうどまで許し +1 でエラー。
#[test]
fn call_depth_limit_boundary() {
    for (n, ok) in [(49u64, true), (50, false)] {
        let mut d = DesignB::new();
        let (f, _) = rec_fn(&mut d, Form::AddBefore, Lifetime::Automatic);
        let res = call_once(&mut d, f, n);
        let opts = SimOptions {
            max_call_depth: 50,
            ..SimOptions::default()
        };
        let r = run_with(d.build(), opts);
        if ok {
            assert_eq!(r.result.reason, ExitReason::NoEvents);
            assert_eq!(int_of(&r, res), n * (n + 1) / 2);
        } else {
            assert_eq!(
                r.result.reason,
                ExitReason::Error(RuntimeError::CallDepth { limit: 50 })
            );
        }
    }
}

/// R-7 / TC67: `--max-frame-words` を超えるとフレームの確保が `RT` エラー。
#[test]
fn frame_limit_is_runtime_error() {
    let mut d = DesignB::new();
    let (f, _) = rec_fn(&mut d, Form::AddBefore, Lifetime::Automatic);
    call_once(&mut d, f, 100);
    let opts = SimOptions {
        max_frame_words: 1000,
        ..SimOptions::default()
    };
    let r = run_with(d.build(), opts);
    match &r.result.reason {
        ExitReason::Error(RuntimeError::Frame(_)) => {}
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(r.result.exit_code, 3);
}

/// TC67: static 関数の再帰 (深さ 100) は落ちない (値は引数が共有される Verilog の意味論。値は見ない)。
#[test]
fn static_recursion_does_not_crash() {
    let mut d = DesignB::new();
    let (f, sn) = rec_fn(&mut d, Form::AddBefore, Lifetime::Static);
    call_once(&mut d, f, 99);
    let r = run(d.build());
    assert_eq!(r.result.reason, ExitReason::NoEvents);
    // 共有の引数は最後の呼び出し (n = 0) の値。
    assert_eq!(int_of(&r, sn.unwrap()), 0);
    assert_eq!(r.sim.frames().live_words(), 0);
}

// ---------------------------------------------------------------------------------------------
// (2) automatic タスクの並行呼び出し、(3) static タスク
// ---------------------------------------------------------------------------------------------

/// `always begin #5 clk = 1; #5 clk = 0; end` (posedge は 5, 15, 25, …)。
fn clock(d: &mut DesignB) -> LocalSigId {
    let clk = d.sig(L1);
    let (c1, c0, five) = (d.c(L1, 1), d.c(L1, 0), d.c(I32, 5));
    let mut b = BodyB::new();
    let (b1, b2) = (b.block(), b.block());
    b.term(
        bb(0),
        Terminator::Delay {
            amount: five,
            resume: b1,
        },
    );
    b.store(b1, SigPlace::whole(clk), c1);
    b.term(
        b1,
        Terminator::Delay {
            amount: five,
            resume: b2,
        },
    );
    b.store(b2, SigPlace::whole(clk), c0);
    b.term(b2, Terminator::Jump(bb(0)));
    d.always(b);
    clk
}

/// 引数 `n` (オペランド) の回数だけループする部分 (`repeat (n) <wait>`。§12.7.2: 回数は入口で一時値に評価)。
/// `wait` に待ちの終端を作る関数を渡す。戻り値はループの後のブロック。
fn repeat_loop(
    d: &mut DesignB,
    b: &mut BodyB,
    from: BlockId,
    n: Operand,
    wait: impl FnOnce(&mut BodyB, BlockId) -> Terminator,
) -> BlockId {
    let cnt = b.temp(I32);
    let c = b.temp(L1);
    let (zero, one) = (d.c(I32, 0), d.c(I32, 1));
    let (head, body, dec, after) = (b.block(), b.block(), b.block(), b.block());
    b.op(from, Place::Temp(cnt), MirOp::Copy, &[n], I32);
    b.term(from, Terminator::Jump(head));
    b.op(
        head,
        Place::Temp(c),
        MirOp::Gt { signed: true },
        &[Operand::Temp(cnt), zero],
        L1,
    );
    b.term(
        head,
        Terminator::Branch {
            cond: Operand::Temp(c),
            then_: body,
            else_: after,
            unknown: None,
        },
    );
    let t = wait(b, dec);
    b.term(body, t);
    b.op(
        dec,
        Place::Temp(cnt),
        MirOp::Sub,
        &[Operand::Temp(cnt), one],
        I32,
    );
    b.term(dec, Terminator::Jump(head));
    after
}

/// `$display("%0t …", $time, …)` を足す。
fn display_time(d: &mut DesignB, b: &mut BodyB, blk: BlockId, fmt: &[u8], vals: &[Operand]) {
    let tm = b.temp(VType::TIME);
    b.sys_func(blk, SysFuncId::Time, Place::Temp(tm), &[]);
    let mut v = vec![Operand::Temp(tm)];
    v.extend_from_slice(vals);
    display(d, b, blk, fmt, &v);
}

/// TC42 (2): `task automatic wait_n(input integer n, id); repeat (n) @(posedge clk); $display("%0t %0d",
/// $time, id); x = #3 (id + 100); $display("%0t %0d", $time, x); endtask` を `initial wait_n(3, 1)` と
/// `initial wait_n(1, 2)` から同時に。回数と代入内遅延の値は呼び出しごとのフレーム (B-1 の 2)。
#[test]
fn automatic_task_concurrent_calls() {
    let mut d = DesignB::new();
    let clk = clock(&mut d);
    let sens = d.sens(&[(clk.as_u32(), EdgeFilter::Pos)]);
    let mut b = BodyB::new();
    let n = b.auto(I32);
    let id = b.auto(I32);
    let after = repeat_loop(&mut d, &mut b, bb(0), auto(n), |_, dec| {
        Terminator::WaitEvent { sens, resume: dec }
    });
    display_time(&mut d, &mut b, after, b"%0t %0d", &[auto(id)]);
    // 代入内遅延 (§9.4.5): 右辺を一時値に評価 → Delay → 使う。
    let x = b.temp(I32);
    let (hundred, three) = (d.c(I32, 100), d.c(I32, 3));
    b.op(after, Place::Temp(x), MirOp::Add, &[auto(id), hundred], I32);
    let b5 = b.block();
    b.term(
        after,
        Terminator::Delay {
            amount: three,
            resume: b5,
        },
    );
    display_time(&mut d, &mut b, b5, b"%0t %0d", &[Operand::Temp(x)]);
    b.term(b5, Terminator::Return);
    let task = d.subr(
        FuncKind::Task,
        Lifetime::Automatic,
        vec![
            (ParamDir::Input, I32, ParamPlace::Auto(n)),
            (ParamDir::Input, I32, ParamPlace::Auto(id)),
        ],
        None,
        b,
    );
    for (nn, ii) in [(3u64, 1u64), (1, 2)] {
        let (a0, a1) = (d.c(I32, nn), d.c(I32, ii));
        let mut p = BodyB::new();
        let b1 = p.block();
        let args = p.args(&[a0, a1]);
        p.term(bb(0), call(task, args, None, vec![], b1));
        d.initial(p);
    }
    let opts = SimOptions {
        max_time: Some(40),
        ..SimOptions::default()
    };
    let r = run_with(d.build(), opts);
    assert_eq!(r.out.stdout_string(), "5 2\n8 102\n25 1\n28 101\n");
}

/// TC42 (3): static タスク `task t(input integer n); repeat (n) #1; $display("%0t", $time); endtask` を
/// 時刻 0 に `t(3)`、時刻 1 に `t(1)` (別プロセス) → `2` の後に `3`。引数 `n` は共有されるが (§13.3.1)、
/// `repeat` の回数は呼び出しごとの一時値 (B-1 の 2、plan.md §5.4)。
#[test]
fn static_task_temps_are_per_call() {
    let mut d = DesignB::new();
    let n = d.subr_static(I32);
    let one = d.c(I32, 1);
    let mut b = BodyB::new();
    let after = repeat_loop(&mut d, &mut b, bb(0), sig(n), |_, dec| Terminator::Delay {
        amount: one,
        resume: dec,
    });
    display_time(&mut d, &mut b, after, b"%0t", &[]);
    b.term(after, Terminator::Return);
    let task = d.subr(
        FuncKind::Task,
        Lifetime::Static,
        vec![(ParamDir::Input, I32, ParamPlace::Static(n))],
        None,
        b,
    );
    for (delay, nn) in [(0u64, 3u64), (1, 1)] {
        let (dc, a0) = (d.c(I32, delay), d.c(I32, nn));
        let mut p = BodyB::new();
        let (b1, b2) = (p.block(), p.block());
        p.term(
            bb(0),
            Terminator::Delay {
                amount: dc,
                resume: b1,
            },
        );
        let args = p.args(&[a0]);
        p.term(b1, call(task, args, None, vec![], b2));
        d.initial(p);
    }
    let r = run(d.build());
    assert_eq!(r.out.stdout_string(), "2\n3\n");
    // 共有の引数は最後に書いた値 (§13.3.1)。
    assert_eq!(int_of(&r, n), 1);
}

// ---------------------------------------------------------------------------------------------
// (4) automatic タスクの中の fork/join (§9.3.2、Q-2)
// ---------------------------------------------------------------------------------------------

/// `task automatic t(input integer base, output integer sum); integer a, b;
///  fork begin #1 a = base + 1; end begin #2 b = base + 2; end join sum = a + b; endtask`
/// を 2 プロセスから `t(10, r1)`、`t(100, r2)` → r1 = 23、r2 = 203 (TC42 (4))。
fn fork_design(d: &mut DesignB) -> (LocalSigId, LocalSigId) {
    let r1 = d.sig(I32);
    let r2 = d.sig(I32);
    let tid = d.next_func();
    // 親 (タスク) の automatic 変数の番号は本体を作る前に決まる (base, sum, a, b の順)。
    let (base, sum, a, bv) = (
        AutoId::new(0),
        AutoId::new(1),
        AutoId::new(2),
        AutoId::new(3),
    );
    let mut kids = vec![];
    for (delay, k, dst) in [(1u64, 1u64, a), (2, 2, bv)] {
        let (dc, kc) = (d.c(I32, delay), d.c(I32, k));
        let mut c = BodyB::new();
        let b1 = c.block();
        c.term(
            bb(0),
            Terminator::Delay {
                amount: dc,
                resume: b1,
            },
        );
        let base_up = Operand::Auto(AutoPlace {
            up: 1,
            id: base,
            sel: Sel::WHOLE,
        });
        c.op(b1, auto_p(1, dst), MirOp::Add, &[base_up, kc], I32);
        kids.push(d.fork_child(CodeRef::Func(tid), c));
    }
    let mut b = BodyB::new();
    assert_eq!(b.auto(I32), base);
    assert_eq!(b.auto(I32), sum);
    assert_eq!(b.auto(I32), a);
    assert_eq!(b.auto(I32), bv);
    let b1 = b.block();
    b.term(
        bb(0),
        Terminator::Fork {
            children: kids,
            join: b1,
        },
    );
    b.op(b1, auto_p(0, sum), MirOp::Add, &[auto(a), auto(bv)], I32);
    b.term(b1, Terminator::Return);
    let t = d.subr(
        FuncKind::Task,
        Lifetime::Automatic,
        vec![
            (ParamDir::Input, I32, ParamPlace::Auto(base)),
            (ParamDir::Output, I32, ParamPlace::Auto(sum)),
        ],
        None,
        b,
    );
    assert_eq!(t, tid);
    for (v, r) in [(10u64, r1), (100, r2)] {
        let c = d.c(I32, v);
        let mut p = BodyB::new();
        let b1 = p.block();
        let args = p.args(&[c]);
        p.term(bb(0), call(t, args, None, vec![(1, sigp(r))], b1));
        d.initial(p);
    }
    (r1, r2)
}

#[test]
fn fork_in_automatic_task_uses_parent_frame() {
    for order in [
        svsim_runtime::SchedOrder::Fifo,
        svsim_runtime::SchedOrder::Reverse,
    ] {
        let mut d = DesignB::new();
        let (r1, r2) = fork_design(&mut d);
        let opts = SimOptions {
            sched_order: order,
            ..SimOptions::default()
        };
        let r = run_with(d.build(), opts);
        assert_eq!(r.result.reason, ExitReason::NoEvents);
        assert_eq!(r.result.time, 2);
        assert_eq!(int_of(&r, r1), 23);
        assert_eq!(int_of(&r, r2), 203);
        // 子と親のフレームは全部返っている (参照数。plan.md §5.4)。
        assert_eq!(r.sim.frames().live_words(), 0);
    }
}

/// 決定性 (B-5): 同じ設計なら終了時のアリーナとフレームの内容ハッシュが同じ。
#[test]
fn fork_and_calls_are_deterministic() {
    let hashes = || {
        let mut d = DesignB::new();
        fork_design(&mut d);
        let (f, _) = rec_fn(&mut d, Form::AddBefore, Lifetime::Automatic);
        call_once(&mut d, f, 20);
        run(d.build()).sim.content_hashes()
    };
    assert_eq!(hashes(), hashes());
}

// ---------------------------------------------------------------------------------------------
// (5) `?:` の条件が X で両方の枝に関数呼び出し (§11.4.11、R-8)
// ---------------------------------------------------------------------------------------------

/// `function [3:0] f1(input d); cnt = cnt + 1; f1 = 4'b1100; endfunction` (f2 は 4'b1010)。
/// `y = c ? f1(0) : f2(0);` を `Branch { unknown: Some(..) }` で下ろした形。
fn cond_design(c_val: &str) -> (DesignB, LocalSigId, LocalSigId) {
    let mut d = DesignB::new();
    let cnt = d.sig(I32);
    let c = d.sig(L1);
    let y = d.sig(L4);
    let one = d.c(I32, 1);
    let mut fs = vec![];
    for k in ["1100", "1010"] {
        let mut b = BodyB::new();
        let din = b.auto(L1);
        let r = b.auto(L4);
        b.op(bb(0), sigp(cnt), MirOp::Add, &[sig(cnt), one], I32);
        let kc = d.cl(&lv(k), false);
        b.op(bb(0), auto_p(0, r), MirOp::Copy, &[kc], L4);
        b.term(bb(0), Terminator::Return);
        fs.push(d.subr(
            FuncKind::Function,
            Lifetime::Automatic,
            vec![(ParamDir::Input, L1, ParamPlace::Auto(din))],
            Some((L4, ParamPlace::Auto(r))),
            b,
        ));
    }
    let zero = d.c(I32, 0);
    let z1 = d.c(L1, 0);
    let cv = d.cl(&lv(c_val), false);
    let mut b = BodyB::new();
    let (tt, te, t1, t2) = (b.temp(L4), b.temp(L4), b.temp(L4), b.temp(L4));
    let (bt, bt2, be, be2, bx, bx2, bx3) = (
        b.block(),
        b.block(),
        b.block(),
        b.block(),
        b.block(),
        b.block(),
        b.block(),
    );
    b.store(bb(0), SigPlace::whole(cnt), zero);
    b.store(bb(0), SigPlace::whole(c), cv);
    b.term(
        bb(0),
        Terminator::Branch {
            cond: sig(c),
            then_: bt,
            else_: be,
            unknown: Some(bx),
        },
    );
    let a = b.args(&[z1]);
    b.term(bt, call(fs[0], a, Some(Place::Temp(tt)), vec![], bt2));
    b.store(bt2, SigPlace::whole(y), Operand::Temp(tt));
    let a = b.args(&[z1]);
    b.term(be, call(fs[1], a, Some(Place::Temp(te)), vec![], be2));
    b.store(be2, SigPlace::whole(y), Operand::Temp(te));
    let a = b.args(&[z1]);
    b.term(bx, call(fs[0], a, Some(Place::Temp(t1)), vec![], bx2));
    let a = b.args(&[z1]);
    b.term(bx2, call(fs[1], a, Some(Place::Temp(t2)), vec![], bx3));
    b.op(
        bx3,
        sigp(y),
        MirOp::Cond,
        &[sig(c), Operand::Temp(t1), Operand::Temp(t2)],
        L4,
    );
    d.initial(b);
    (d, cnt, y)
}

/// TC42 (5): 条件 X → 両方を呼んで y = 4'b1xx0、cnt は 2 増える。条件 1 → y = 4'b1100、cnt は 1。
#[test]
fn conditional_with_x_calls_both_functions() {
    let (d, cnt, y) = cond_design("x");
    let r = run(d.build());
    assert_eq!(r.bstr(y), "1xx0");
    assert_eq!(int_of(&r, cnt), 2);
    let (d, cnt, y) = cond_design("1");
    let r = run(d.build());
    assert_eq!(r.bstr(y), "1100");
    assert_eq!(int_of(&r, cnt), 1);
}

// ---------------------------------------------------------------------------------------------
// output / inout の書き戻し (§13.3)
// ---------------------------------------------------------------------------------------------

/// N-16 / [要VCS確認 V-40]: `t(mem[i])` の書き戻し先の添字は呼び出し時の値。タスクが時間を消費する間に
/// `i` が変わっても、戻るときは呼び出し時の添字 (mirgen が一時値に評価済み) で書く。
#[test]
fn output_write_back_uses_call_time_index() {
    let mut d = DesignB::new();
    let mem = d.array(I32, vec![(0, 1)]);
    let i = d.sig(I32);
    let (zero, one, five, seven) = (d.c(I32, 0), d.c(I32, 1), d.c(I32, 5), d.c(I32, 7));
    let mut b = BodyB::new();
    let o = b.auto(I32);
    let b1 = b.block();
    b.term(
        bb(0),
        Terminator::Delay {
            amount: five,
            resume: b1,
        },
    );
    b.op(b1, auto_p(0, o), MirOp::Copy, &[seven], I32);
    b.term(b1, Terminator::Return);
    let t = d.subr(
        FuncKind::Task,
        Lifetime::Automatic,
        vec![(ParamDir::Output, I32, ParamPlace::Auto(o))],
        None,
        b,
    );
    let mut p = BodyB::new();
    let ti = p.temp(I32);
    let b1 = p.block();
    p.store(bb(0), SigPlace::whole(i), zero);
    p.op(bb(0), Place::Temp(ti), MirOp::Copy, &[sig(i)], I32);
    let sel = p.elem_sel(&[Operand::Temp(ti)], BitSel::All);
    let dst = Place::Sig(SigPlace { slot: mem, sel });
    p.term(bb(0), call(t, ArgRange::EMPTY, None, vec![(0, dst)], b1));
    d.initial(p);
    let two = d.c(I32, 2);
    let mut q = BodyB::new();
    let b1 = q.block();
    q.term(
        bb(0),
        Terminator::Delay {
            amount: two,
            resume: b1,
        },
    );
    q.store(b1, SigPlace::whole(i), one);
    d.initial(q);
    let r = run(d.build());
    assert_eq!(r.elem_words(mem, &[0]), vec![7, 0]);
    // mem[1] は書かれない (4 値の初期値 X のまま)。
    assert_eq!(
        r.elem_words(mem, &[1]),
        vec![u64::from(u32::MAX), u64::from(u32::MAX)]
    );
}

/// inout (§13.3): 呼び出し時に値を渡し、戻るときに書き戻す。automatic と static の両方。
#[test]
fn inout_round_trip() {
    for lifetime in [Lifetime::Automatic, Lifetime::Static] {
        let mut d = DesignB::new();
        let v = d.sig(I32);
        let (five, one) = (d.c(I32, 5), d.c(I32, 1));
        let mut b = BodyB::new();
        let (xo, xp) = match lifetime {
            Lifetime::Automatic => {
                let x = b.auto(I32);
                (auto(x), ParamPlace::Auto(x))
            }
            Lifetime::Static => {
                let x = d.subr_static(I32);
                (sig(x), ParamPlace::Static(x))
            }
        };
        let xpl = match xp {
            ParamPlace::Auto(x) => auto_p(0, x),
            ParamPlace::Static(x) => sigp(x),
        };
        b.op(bb(0), xpl, MirOp::Add, &[xo, one], I32);
        b.term(bb(0), Terminator::Return);
        let t = d.subr(
            FuncKind::Task,
            lifetime,
            vec![(ParamDir::Inout, I32, xp)],
            None,
            b,
        );
        let mut p = BodyB::new();
        let (b1, b2) = (p.block(), p.block());
        p.store(bb(0), SigPlace::whole(v), five);
        let a = p.args(&[sig(v)]);
        p.term(bb(0), call(t, a, None, vec![(0, sigp(v))], b1));
        let a = p.args(&[sig(v)]);
        p.term(b1, call(t, a, None, vec![(0, sigp(v))], b2));
        d.initial(p);
        let r = run(d.build());
        assert_eq!(int_of(&r, v), 7, "{lifetime:?}");
    }
}

/// §13.4.2 / §6.21: automatic の局所変数は呼び出しのたびに初期値 (4 値は X)。output に何も書かない
/// automatic タスクは X を書き戻す。
#[test]
fn automatic_output_starts_as_x() {
    let mut d = DesignB::new();
    let v = d.sig(I32);
    let five = d.c(I32, 5);
    let mut b = BodyB::new();
    let o = b.auto(I32);
    b.term(bb(0), Terminator::Return);
    let t = d.subr(
        FuncKind::Task,
        Lifetime::Automatic,
        vec![(ParamDir::Output, I32, ParamPlace::Auto(o))],
        None,
        b,
    );
    let mut p = BodyB::new();
    let b1 = p.block();
    p.store(bb(0), SigPlace::whole(v), five);
    p.term(
        bb(0),
        call(t, ArgRange::EMPTY, None, vec![(0, sigp(v))], b1),
    );
    d.initial(p);
    let r = run(d.build());
    assert_eq!(r.bstr(v), "x".repeat(32));
}

// ---------------------------------------------------------------------------------------------
// レビュー対応 (M1-T15b-fix)
// ---------------------------------------------------------------------------------------------

/// minor-4: 深さの判定は引数の評価・static 引数への書き込み・フレームの確保より前 (`run_proc`)。
/// 上限 0 で static 関数 `h(5)` を呼ぶと `CallDepth` になり、`h` の引数 (SubrStatic) は初期値 X のまま。
#[test]
fn depth_error_writes_no_static_argument() {
    let mut d = DesignB::new();
    let hn = d.subr_static(I32);
    let mut hb = BodyB::new();
    hb.term(bb(0), Terminator::Return);
    let h = d.subr(
        FuncKind::Task,
        Lifetime::Static,
        vec![(ParamDir::Input, I32, ParamPlace::Static(hn))],
        None,
        hb,
    );
    let five = d.c(I32, 5);
    let mut p = BodyB::new();
    let b1 = p.block();
    let a = p.args(&[five]);
    p.term(bb(0), call(h, a, None, vec![], b1));
    d.initial(p);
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

/// minor-1 / [要VCS確認 V-46]: 書き戻しは outs (params の順) → 戻り値。`x = f(x)` で output と戻り値が
/// 同じ変数なら戻り値が残る (`function automatic integer f(input integer i, output integer o);
/// o = i + 1; f = i + 10;`、x = 5 → 15)。
#[test]
fn write_back_order_output_then_return() {
    let mut d = DesignB::new();
    let x = d.sig(I32);
    let (one, ten, five) = (d.c(I32, 1), d.c(I32, 10), d.c(I32, 5));
    let mut b = BodyB::new();
    let i = b.auto(I32);
    let o = b.auto(I32);
    let rr = b.auto(I32);
    b.op(bb(0), auto_p(0, o), MirOp::Add, &[auto(i), one], I32);
    b.op(bb(0), auto_p(0, rr), MirOp::Add, &[auto(i), ten], I32);
    b.term(bb(0), Terminator::Return);
    let f = d.subr(
        FuncKind::Function,
        Lifetime::Automatic,
        vec![
            (ParamDir::Input, I32, ParamPlace::Auto(i)),
            (ParamDir::Output, I32, ParamPlace::Auto(o)),
        ],
        Some((I32, ParamPlace::Auto(rr))),
        b,
    );
    let mut p = BodyB::new();
    let b1 = p.block();
    p.store(bb(0), SigPlace::whole(x), five);
    let a = p.args(&[sig(x)]);
    p.term(bb(0), call(f, a, Some(sigp(x)), vec![(1, sigp(x))], b1));
    d.initial(p);
    let r = run(d.build());
    assert_eq!(int_of(&r, x), 15);
}

/// minor-1 / [要VCS確認 V-46]: `t(x, x)` で output 2 つが同じ変数なら後の引数の値が残る
/// (`task automatic t(output integer o1, o2); o1 = 1; o2 = 2;` → x = 2)。
#[test]
fn write_back_order_two_outputs_same_variable() {
    let mut d = DesignB::new();
    let x = d.sig(I32);
    let (one, two) = (d.c(I32, 1), d.c(I32, 2));
    let mut b = BodyB::new();
    let o1 = b.auto(I32);
    let o2 = b.auto(I32);
    b.op(bb(0), auto_p(0, o1), MirOp::Copy, &[one], I32);
    b.op(bb(0), auto_p(0, o2), MirOp::Copy, &[two], I32);
    b.term(bb(0), Terminator::Return);
    let t = d.subr(
        FuncKind::Task,
        Lifetime::Automatic,
        vec![
            (ParamDir::Output, I32, ParamPlace::Auto(o1)),
            (ParamDir::Output, I32, ParamPlace::Auto(o2)),
        ],
        None,
        b,
    );
    let mut p = BodyB::new();
    let b1 = p.block();
    p.term(
        bb(0),
        call(
            t,
            ArgRange::EMPTY,
            None,
            vec![(0, sigp(x)), (1, sigp(x))],
            b1,
        ),
    );
    d.initial(p);
    let r = run(d.build());
    assert_eq!(int_of(&r, x), 2);
}

/// minor-2: 下向きの階層参照による呼び出し (`tb.dut.t(5, r)`、§23.6、`CallTarget::Hier`)。
/// 入力は dut 側のインスタンスの static 引数 (SubrStatic) に書かれ、output は tb 側に戻る。
#[test]
fn hierarchical_call_uses_target_instance() {
    let mut d = DesignB::new();
    let r = d.sig(I32);
    let dut = d.new_spec();
    let n = d.subr_static(I32);
    let o = d.subr_static(I32);
    let one = d.c(I32, 1);
    let mut b = BodyB::new();
    b.op(bb(0), sigp(o), MirOp::Add, &[sig(n), one], I32);
    b.term(bb(0), Terminator::Return);
    let t = d.subr(
        FuncKind::Task,
        Lifetime::Static,
        vec![
            (ParamDir::Input, I32, ParamPlace::Static(n)),
            (ParamDir::Output, I32, ParamPlace::Static(o)),
        ],
        None,
        b,
    );
    d.in_spec(0);
    let rid = d.inst_ref(dut);
    let five = d.c(I32, 5);
    let mut p = BodyB::new();
    let b1 = p.block();
    let a = p.args(&[five]);
    p.term(
        bb(0),
        Terminator::Call {
            func: t,
            target: CallTarget::Hier(rid),
            args: a,
            ret: None,
            outs: vec![(1, sigp(r))],
            next: b1,
        },
    );
    d.initial(p);
    let (gn, go) = (d.global_sig(dut, n), d.global_sig(dut, o));
    let run = run(d.build());
    assert_eq!(run.result.reason, ExitReason::NoEvents);
    assert_eq!(run.sig_words(gn), vec![5, 0]);
    assert_eq!(run.sig_words(go), vec![6, 0]);
    assert_eq!(int_of(&run, r), 6);
}

/// minor-3: タスクの中で中断中のスレッド (活性化 2 段: initial → タスク) と生きている fork の子を含む
/// 時点 (時刻 1) のスナップショットを取り、最後まで実行 → 復元 → もう一度最後まで実行して、結果と
/// `content_hashes` が一致し、フレームが全部返っていること (plan.md §6.3: 状態は添字とワード列だけ)。
#[test]
fn snapshot_with_suspended_task_and_live_fork_child() {
    use std::sync::Arc;
    let mut d = DesignB::new();
    let (r1, r2) = fork_design(&mut d);
    let mut sim = svsim_runtime::Simulation::new(
        Arc::new(d.build()),
        svsim_interp::exec::Interp::new(),
        SimOptions::default(),
        Box::new(svsim_runtime::MemorySink::new()),
    );
    let mid = sim.run_until(1);
    assert!(mid.is_paused());
    // 親のスレッドは活性化 2 段 (initial → タスク) で、時刻 1 の子は終わり、時刻 2 の子が生きている。
    assert!(sim.frames().live_words() > 0);
    let threads: Vec<_> = (0..sim.sched().thread_slots())
        .filter_map(|i| sim.sched().thread(svsim_runtime::ThreadId::new(i)))
        .collect();
    assert_eq!(
        threads.iter().filter(|t| t.stack.len() == 2).count(),
        2,
        "two initial threads suspended inside the task"
    );
    assert_eq!(
        threads
            .iter()
            .filter(|t| t.parent.is_some() && t.stack.len() == 1)
            .count(),
        2,
        "one live fork child per task call"
    );
    let snap = sim.snapshot();
    let res1 = sim.run();
    let h1 = sim.content_hashes();
    let words = |sim: &svsim_runtime::Simulation<svsim_interp::exec::Interp>, s: LocalSigId| {
        let si = &sim.design().signals[SignalId::new(s.index())];
        sim.arena().slice(si.storage.off, 2).to_vec()
    };
    let v1 = (words(&sim, r1), words(&sim, r2));
    assert_eq!(v1, (vec![23, 0], vec![203, 0]));
    assert_eq!(sim.frames().live_words(), 0);
    sim.restore(&snap);
    let res2 = sim.run();
    assert_eq!(res1, res2);
    assert_eq!(sim.content_hashes(), h1);
    assert_eq!((words(&sim, r1), words(&sim, r2)), v1);
    assert_eq!(sim.frames().live_words(), 0);
}

/// fork の子の中の fork (§9.3.2): 孫は `AutoPlace { up: 2 }` でタスクの automatic 変数を読み書きする。
/// `task automatic t(input integer base, output integer sum); integer a;
///  fork begin fork begin #1 a = base + 5; end join end join sum = a; endtask`、t(10, r) → r = 15。
#[test]
fn nested_fork_reaches_grandparent_frame() {
    let mut d = DesignB::new();
    let r = d.sig(I32);
    let tid = d.next_func();
    let (base, sum, a) = (AutoId::new(0), AutoId::new(1), AutoId::new(2));
    let c1 = d.next_proc();
    // 子 c1 → 孫 g の順に足すので、孫の番号は c1 + 1 (子の本体の Fork が先に孫を参照する)。
    let g = ProcId::new(c1.index() + 1);
    let mut cb = BodyB::new();
    let cb1 = cb.block();
    cb.term(
        bb(0),
        Terminator::Fork {
            children: vec![g],
            join: cb1,
        },
    );
    assert_eq!(d.fork_child(CodeRef::Func(tid), cb), c1);
    let (one, five) = (d.c(I32, 1), d.c(I32, 5));
    let mut gb = BodyB::new();
    let gb1 = gb.block();
    gb.term(
        bb(0),
        Terminator::Delay {
            amount: one,
            resume: gb1,
        },
    );
    let base_up2 = Operand::Auto(AutoPlace {
        up: 2,
        id: base,
        sel: Sel::WHOLE,
    });
    gb.op(gb1, auto_p(2, a), MirOp::Add, &[base_up2, five], I32);
    assert_eq!(d.fork_child(CodeRef::Proc(c1), gb), g);
    let mut b = BodyB::new();
    assert_eq!(b.auto(I32), base);
    assert_eq!(b.auto(I32), sum);
    assert_eq!(b.auto(I32), a);
    let b1 = b.block();
    b.term(
        bb(0),
        Terminator::Fork {
            children: vec![c1],
            join: b1,
        },
    );
    b.op(b1, auto_p(0, sum), MirOp::Copy, &[auto(a)], I32);
    b.term(b1, Terminator::Return);
    let t = d.subr(
        FuncKind::Task,
        Lifetime::Automatic,
        vec![
            (ParamDir::Input, I32, ParamPlace::Auto(base)),
            (ParamDir::Output, I32, ParamPlace::Auto(sum)),
        ],
        None,
        b,
    );
    assert_eq!(t, tid);
    let ten = d.c(I32, 10);
    let mut p = BodyB::new();
    let pb1 = p.block();
    let args = p.args(&[ten]);
    p.term(bb(0), call(t, args, None, vec![(1, sigp(r))], pb1));
    d.initial(p);
    let run = run(d.build());
    assert_eq!(run.result.reason, ExitReason::NoEvents);
    assert_eq!(run.result.time, 1);
    assert_eq!(int_of(&run, r), 15);
    assert_eq!(run.sim.frames().live_words(), 0);
}

/// 子が 0 個の fork (§9.3.2、N-6) を automatic タスクの中で: 親はすぐに再開して続きを実行する。
#[test]
fn empty_fork_in_automatic_task() {
    let mut d = DesignB::new();
    let r = d.sig(I32);
    let three = d.c(I32, 3);
    let mut b = BodyB::new();
    let o = b.auto(I32);
    let b1 = b.block();
    b.term(
        bb(0),
        Terminator::Fork {
            children: vec![],
            join: b1,
        },
    );
    b.op(b1, auto_p(0, o), MirOp::Copy, &[three], I32);
    b.term(b1, Terminator::Return);
    let t = d.subr(
        FuncKind::Task,
        Lifetime::Automatic,
        vec![(ParamDir::Output, I32, ParamPlace::Auto(o))],
        None,
        b,
    );
    let mut p = BodyB::new();
    let pb1 = p.block();
    p.term(
        bb(0),
        call(t, ArgRange::EMPTY, None, vec![(0, sigp(r))], pb1),
    );
    d.initial(p);
    let run = run(d.build());
    assert_eq!(run.result.reason, ExitReason::NoEvents);
    assert_eq!(run.result.time, 0);
    assert_eq!(int_of(&run, r), 3);
    assert_eq!(run.sim.frames().live_words(), 0);
}
