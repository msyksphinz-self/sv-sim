//! 上書きの状態の単体テスト (IEEE 1800-2023 §10.6、plan M2 §5.1、M2-T12。test-plan M2-TC32〜TC35 の runtime の
//! 部分と境界)。文の意味の通しの確認 (TC32・TC33 の Verilog) は svsim-interp の `exec_override`。

mod net_common;

use std::sync::Arc;

use net_common::*;
use svsim_common::Idx;
use svsim_logic::strength::Strength::*;
use svsim_mir::*;
use svsim_runtime::*;

const ORDERS: [SchedOrder; 3] = [
    SchedOrder::Fifo,
    SchedOrder::Reverse,
    SchedOrder::Shuffle { seed: 11 },
];
const I0: InstId = InstId::from_u32(0);

/// 上書きの対象: (信号, 要素の添字, ビットの範囲 (先頭, 幅)。`None` は全体)。
type Target = (usize, Option<u64>, Option<(i64, u32)>);

fn all(s: usize) -> Target {
    (s, None, None)
}
fn bits(s: usize, lo: i64, w: u32) -> Target {
    (s, None, Some((lo, w)))
}

/// 上書きの位置の記述: 種類、対象、追従の右辺の信号 (その感度の番号と、値の計算)。
struct Site {
    kind: OverrideKind,
    targets: Vec<Target>,
    follow: Option<(usize, Step)>,
}

fn f(targets: &[Target]) -> Site {
    Site {
        kind: OverrideKind::Force,
        targets: targets.to_vec(),
        follow: None,
    }
}
fn a(targets: &[Target]) -> Site {
    Site {
        kind: OverrideKind::Assign,
        ..f(targets)
    }
}
impl Site {
    /// 感度 `sens` で起き、`step` (`override_write` を呼ぶ) を実行する追従の本体を付ける。
    fn follow(mut self, sens: usize, step: Step) -> Self {
        self.follow = Some((sens, step));
        self
    }
}

/// `nets` の設計に上書きの位置 (番号は並びの順) を足す。追従の本体は `progs` の後ろに足す。
fn sim_ov(
    nets: &Nets,
    mut progs: Vec<Vec<Step>>,
    sites: Vec<Site>,
    order: SchedOrder,
) -> Simulation<StepBackend> {
    let mut d = nets.build();
    let span = d.signals[sid(0)].span;
    for (k, s) in sites.into_iter().enumerate() {
        let site = OverrideSiteId::new(k);
        let mut args = vec![];
        let targets = s
            .targets
            .iter()
            .map(|&(sig, elem, sel)| {
                d.signals[sid(sig)].store = StoreKind::Overridable;
                let elem = elem.map(|e| {
                    let at = args.len() as u32;
                    let c = d.consts.push_u64(VType::int(32, false, false), e);
                    args.push(Operand::Const(c));
                    ArgRange::new(at, 1)
                });
                let bits = sel.map_or(BitSel::All, |(lo, width)| BitSel::Const { lo, width });
                SigPlace {
                    slot: LocalSigId::new(sig),
                    sel: Sel { elem, bits },
                }
            })
            .collect();
        let mut body = None;
        let mut sens = None;
        if let Some((sn, step)) = s.follow {
            let sn = SensId::new(sn);
            let mut p = d.procs[ProcId::new(0)].clone();
            p.kind = ProcKind::Override { site };
            let bb = BlockId::new;
            p.body.blocks[bb(0)].term = Terminator::WaitEvent {
                sens: sn,
                resume: bb(1),
            };
            p.body.blocks.push(Block {
                insts: vec![],
                term: Terminator::Jump(bb(0)),
            });
            let id = d.procs.push(p);
            d.specs[MirSpecId::new(0)].procs.push(id);
            assert_eq!(progs.len(), id.index());
            // モックの本体: ブロック 0 = 待つ、ブロック 1 = 書いてブロック 0 へ。
            progs.push(vec![
                wait(sn.index()),
                net_common::step(move |cx| {
                    let r = step(cx);
                    cx.set_resume(cx.current(), BlockId::new(0));
                    r
                }),
            ]);
            body = Some(id);
            sens = Some(sn);
        }
        d.specs[MirSpecId::new(0)].overrides.push(OverrideSite {
            kind: s.kind,
            targets,
            args,
            body,
            sens,
            span,
        });
    }
    // 対象と単位を共有する信号も Overridable (検証器の条件)。
    loop {
        let shared: Vec<SignalId> = d
            .nets
            .units
            .indices()
            .flat_map(|u| {
                let ms = d.nets.unit_members(u);
                let over = |m: &&UnitMember| d.signals[m.sig].store == StoreKind::Overridable;
                let any = ms.iter().any(|m| over(&m));
                ms.iter().filter(move |m| any && !over(m)).map(|m| m.sig)
            })
            .collect();
        if shared.is_empty() {
            break;
        }
        for s in shared {
            d.signals[s].store = StoreKind::Overridable;
        }
    }
    if let Err(e) = verify(&d) {
        panic!("invalid MIR: {e:#?}");
    }
    Simulation::new(
        Arc::new(d),
        StepBackend { progs },
        SimOptions {
            sched_order: order,
            ..SimOptions::default()
        },
        Box::new(MemorySink::new()),
    )
}

/// 値を取る文。
#[derive(Clone, Copy)]
enum Go {
    Force,
    Assign,
    /// 追従の本体の `OverrideWrite`。
    Write,
}
impl Go {
    fn run(self, cx: &mut RtCtx<'_>, site: usize, v: ValueRef<'_>) {
        let site = OverrideSiteId::new(site);
        match self {
            Go::Force => cx.force(I0, site, v),
            Go::Assign => cx.proc_assign(I0, site, v),
            Go::Write => cx.override_write(I0, site, v),
        }
        .unwrap();
    }
}

/// 幅 `w` (≤ 64) の値 (aval, bval) を渡す文。
fn stmt(go: Go, site: usize, w: u32, v: (u64, u64)) -> Step {
    step(move |cx| {
        let val = [v.0, v.1];
        go.run(cx, site, ValueRef::new(VType::int(w, false, true), &val));
        None
    })
}
fn force(site: usize, w: u32, a: u64) -> Step {
    stmt(Go::Force, site, w, (a, 0))
}
fn assign(site: usize, w: u32, a: u64) -> Step {
    stmt(Go::Assign, site, w, (a, 0))
}
fn release(site: usize) -> Step {
    step(move |cx| {
        cx.release(I0, OverrideSiteId::new(site)).unwrap();
        None
    })
}
fn deassign(site: usize) -> Step {
    step(move |cx| {
        cx.deassign(I0, OverrideSiteId::new(site)).unwrap();
        None
    })
}
/// 右辺 = 信号 `rhs` 全体 (4 値) として、位置 `site` を実行・追従するステップ。
fn from_sig(go: Go, site: usize, rhs: usize) -> Step {
    step(move |cx| {
        let i = &cx.design().signals[sid(rhs)];
        let w = cx
            .arena()
            .slice(i.storage.off, i.ty.storage_words())
            .to_vec();
        go.run(cx, site, ValueRef::new(i.ty, &w));
        None
    })
}
/// 信号の値 (`%b`) を記録する。
fn rd(t: &Trace, sig: usize) -> Step {
    let t = t.clone();
    step(move |cx| {
        t.borrow_mut().push(bin(cx.design(), cx.arena(), sig));
        None
    })
}
fn detached(cx: &Simulation<StepBackend>) -> usize {
    (0..cx.sched().thread_slots())
        .filter(|&i| {
            cx.sched()
                .thread(ThreadId::new(i))
                .is_some_and(|t| t.detached)
        })
        .count()
}

/// 4 ビットのネット 0 (枠 1 つ、`mode`) と `extra` の信号。
fn net4(mode: ResMode, strength: DriveStrength, spec: Spec) -> (Nets, usize) {
    let mut n = Nets::new(spec);
    let k = n.slot(0, strength);
    n.units
        .push(Unit::new(ResKind::Wire, mode, 4, 0, 0).taps(&[(k, 0)]));
    let s = n.slot_sig(k);
    (n, s)
}

/// §10.6.2: 重なる部分 `force`。後の `force` が重なりを取り、`release` は対象のビットだけを戻す。
/// 枠の変化は `force` の間も溜まる。`Res4` と `Strength` の両方。
#[test]
fn partial_forces_overlap() {
    for mode in [ResMode::Res4 { s: Strong }, ResMode::Strength] {
        for order in ORDERS {
            let t = trace();
            let (n, d) = net4(mode, ST, Spec::default().sig(SignalKind::Net, L4).initial());
            let sites = vec![
                f(&[bits(0, 0, 3)]),
                f(&[bits(0, 1, 1)]),
                f(&[bits(0, 2, 9)]), // 上の 7 ビットは範囲外
                f(&[all(0)]),
            ];
            let r = || rd(&t, 0);
            let prog = vec![
                st(d, 0, 4, 0, 0),
                force(0, 3, 0b111),
                r(), // 0111
                force(1, 1, 0),
                r(), // 0101
                st(d, 0, 4, 0b1010, 0),
                r(), // 1101
                release(1),
                r(), // 1111 (ビット 1 だけが枠の値 1)
                st(d, 0, 4, 0, 0),
                r(), // 0101
                force(2, 9, 0b0_0000_0010),
                r(), // 1001
                release(0),
                r(), // 1000 (対象 [2:0] は位置 2 のビット 2 も含む)
                release(3),
                r(), // 0000
                release(3),
                r(), // 0000
            ];
            let mut s = sim_ov(&n, vec![prog], sites, order);
            run_ok(&mut s);
            assert_eq!(
                *t.borrow(),
                [
                    "0111", "0101", "1101", "1111", "0101", "1001", "1000", "0000", "0000"
                ],
                "{mode:?} {order}"
            );
            assert!(s.sched().overrides().is_empty());
        }
    }
}

/// §10.6.2、plan §7: `force` の値の強度は strong (x・z も)、`release` でドライバの強度に戻る。
/// 4 値が変わらない `force` は `@` を起こさない (Q-2)。
#[test]
fn forced_strength_and_events() {
    let t = trace();
    let (n, d) = net4(
        ResMode::Strength,
        ds(Weak, Weak),
        Spec::default()
            .sig(SignalKind::Net, L4)
            .initial()
            .initial()
            .sens(&[(0, EdgeFilter::Any)]),
    );
    let prog = vec![
        st(d, 0, 4, 1, 0),
        delay(1),
        show(&t, 0),
        force(0, 4, 1), // 4 値は同じ
        show(&t, 0),
        delay(1),
        stmt(Go::Force, 0, 4, (0, 1)),
        show(&t, 0),
        delay(1),
        stmt(Go::Force, 0, 4, (1, 1)),
        show(&t, 0),
        delay(1),
        release(0),
        show(&t, 0),
    ];
    let w = watcher(&t, "n", 0, 0, 5);
    let mut s = sim_ov(&n, vec![prog, w], vec![f(&[all(0)])], SchedOrder::Fifo);
    run_ok(&mut s);
    assert_eq!(
        *t.borrow(),
        [
            "1 0001/We1",
            "1 0001/St1",
            "2 000z/HiZ",
            "2 n=000z",
            "3 000x/StX",
            "3 n=000x",
            "4 0001/We1",
            "4 n=0001",
        ]
    );
}

/// 連結の左辺 (先頭が最上位、§11.4.12) の追従: 一部を別の `force` が取っても残りには追従し、
/// 最後のビットを失ったときに追従のスレッドが終わる。TC35 の 1 と 3 (スレッドの数) も見る。
#[test]
fn concat_follower_lives_until_last_bit() {
    for order in ORDERS {
        let t = trace();
        // 0・1 = 対象、2 = 右辺 (8 ビット)。
        let n = Nets::new(
            Spec::default()
                .var(L4)
                .var(L4)
                .var(L8)
                .initial()
                .sens(&[(2, EdgeFilter::Any)]),
        );
        let sites = vec![
            f(&[all(0), all(1)]).follow(0, from_sig(Go::Write, 0, 2)),
            f(&[all(0)]),
            f(&[all(1)]),
        ];
        let both = |v: &mut Vec<Step>| v.extend([rd(&t, 0), rd(&t, 1)]);
        let mut p = vec![st(2, 0, 8, 0x12, 0), from_sig(Go::Force, 0, 2)];
        both(&mut p); // 1, 2
        p.extend([st(2, 0, 8, 0x34, 0), delay(1)]);
        both(&mut p); // 3, 4
        p.extend([force(1, 4, 0xf), st(2, 0, 8, 0x56, 0), delay(1)]);
        both(&mut p); // f, 6
        p.push(delay(1)); // 時刻 2 → 3
        p.extend([force(2, 4, 0xe), st(2, 0, 8, 0x78, 0), delay(1)]);
        both(&mut p); // f, e
        let mut s = sim_ov(&n, vec![p], sites, order);
        s.run_until(2);
        assert_eq!(detached(&s), 1, "{order}");
        let fol = s.sched().overrides().follower((I0, OverrideSiteId::new(0)));
        assert!(fol.is_some());
        s.run_until(3);
        assert_eq!(detached(&s), 0, "{order}");
        run_ok(&mut s);
        assert_eq!(
            *t.borrow(),
            [
                "0001", "0010", "0011", "0100", "1111", "0110", "1111", "1110"
            ],
            "{order}"
        );
        assert_eq!(s.frames().live_words(), 0);
    }
}

/// TC35 の 3: 同じ対象への再 `force` で古い右辺に追従しない。起こされて Active に入った後で終わる場合も。
/// 同じ文の再実行では追従のスレッドは 1 つのまま。
#[test]
fn reforce_stops_the_old_follower() {
    for order in ORDERS {
        let t = trace();
        let n = Nets::new(
            Spec::default()
                .var(L4)
                .var(L4)
                .var(L4)
                .initial()
                .sens(&[(1, EdgeFilter::Any)])
                .sens(&[(2, EdgeFilter::Any)]),
        );
        let sites = vec![
            f(&[all(0)]).follow(0, from_sig(Go::Write, 0, 1)),
            f(&[all(0)]).follow(1, from_sig(Go::Write, 1, 2)),
        ];
        let prog = vec![
            st(1, 0, 4, 1, 0),
            st(2, 0, 4, 2, 0),
            from_sig(Go::Force, 0, 1),
            st(1, 0, 4, 9, 0), // 古い追従が Active に入る
            from_sig(Go::Force, 1, 2),
            delay(1),
            rd(&t, 0), // 2
            st(1, 0, 4, 8, 0),
            delay(1),
            rd(&t, 0), // 2
            st(2, 0, 4, 5, 0),
            from_sig(Go::Force, 1, 2),
            from_sig(Go::Force, 1, 2),
            st(2, 0, 4, 6, 0),
            delay(1),
            rd(&t, 0), // 6
        ];
        let mut s = sim_ov(&n, vec![prog], sites, order);
        run_ok(&mut s);
        assert_eq!(*t.borrow(), ["0010", "0010", "0110"], "{order}");
        assert_eq!(detached(&s), 1);
    }
}

/// V-124: `force a = ~a;` は連続代入 `assign a = ~a;` と同じく、再実行の上限で止まる (RT0002)。a が x なら
/// 変わらないので止まらない。手続きの `assign` も同じ。
#[test]
fn self_inverting_override_hits_the_rerun_limit() {
    let inv = |go: Go| {
        step(move |cx| {
            let off = cx.design().signals[sid(0)].storage.off;
            let w = cx.arena().slice(off, 2);
            let v = [!w[0] & 1 | w[1], w[1]];
            go.run(cx, 0, ValueRef::new(L1, &v));
            None
        })
    };
    let n = Nets::new(
        Spec::default()
            .var(L1)
            .initial()
            .sens(&[(0, EdgeFilter::Any)]),
    );
    for order in ORDERS {
        for (site, go) in [(f(&[all(0)]), Go::Force), (a(&[all(0)]), Go::Assign)] {
            let sites = vec![site.follow(0, inv(Go::Write))];
            let prog = vec![inv(go), delay(1), rd(&trace(), 0)];
            let start = |v: char| [vec![st1(0, v)], prog.clone()].concat();
            let mut s = sim_ov(&n, vec![start('0')], sites, order);
            let limit = s.options().max_delta;
            assert_eq!(
                s.run().reason,
                ExitReason::Error(RuntimeError::ActiveLimit { time: 0, limit }),
                "{order}"
            );
            let site = match go {
                Go::Force => f(&[all(0)]),
                _ => a(&[all(0)]),
            };
            let sites = vec![site.follow(0, inv(Go::Write))];
            let mut s = sim_ov(&n, vec![start('x')], sites, order);
            run_ok(&mut s);
            assert_eq!(bin(s.design(), s.arena(), 0), "x");
        }
    }
}

/// V-124: `force {a, b} = {b, c};` は変わらなくなるまで評価し直すので、a も c に追従する (`force b = c;` と
/// `force a = b;` に分けたときと同じ)。追従の書き込みの途中で起こされても、次の変化を落とさない。
#[test]
fn overlapping_target_and_source_converge() {
    let l2 = VType::int(2, false, true);
    let n = Nets::new(
        Spec::default()
            .var(L1)
            .var(L1)
            .var(L1)
            .initial()
            .sens(&[(1, EdgeFilter::Any), (2, EdgeFilter::Any)]),
    );
    let go = |go: Go| {
        step(move |cx| {
            let bit = |s: usize| {
                let off = cx.design().signals[sid(s)].storage.off;
                let w = cx.arena().slice(off, 2);
                (w[0], w[1])
            };
            let (b, c) = (bit(1), bit(2));
            let v = [b.0 << 1 | c.0, b.1 << 1 | c.1];
            go.run(cx, 0, ValueRef::new(l2, &v));
            None
        })
    };
    for order in ORDERS {
        let t = trace();
        let mut prog = vec![st1(0, '0'), st1(1, '0'), st1(2, '1'), go(Go::Force)];
        prog.extend([rd(&t, 0), rd(&t, 1)]); // 最初の値は 1 回だけ評価したもの
        for v in ['1', '0', 'x', 'z', '1'] {
            prog.extend([st1(2, v), delay(1), rd(&t, 0), rd(&t, 1)]);
        }
        let site = f(&[all(0), all(1)]).follow(0, go(Go::Write));
        let mut s = sim_ov(&n, vec![prog], vec![site], order);
        run_ok(&mut s);
        assert_eq!(
            *t.borrow(),
            ["0", "1", "1", "1", "0", "0", "x", "x", "z", "z", "1", "1"],
            "{order}"
        );
    }
}

/// V-90: 単位のメンバが複数のネット (`bus[2]` と `p` が `inout` でつながっている) への `force` は、どちらの名前で
/// 書いても全メンバに効く。強度、別の名前での `release`、枠の変化、追従、部分の置き換えも見る。
#[test]
fn force_reaches_every_alias() {
    for mode in [ResMode::Res4 { s: Strong }, ResMode::Strength] {
        for order in ORDERS {
            let t = trace();
            // 0 = bus、1 = p、2 = 右辺。
            let mut n = Nets::new(
                Spec::default()
                    .sig(SignalKind::Net, L4)
                    .sig(SignalKind::Net, L1)
                    .var(L1)
                    .initial()
                    .sens(&[(2, EdgeFilter::Any)]),
            );
            let (kb, kp) = (n.slot(0, ST), n.slot(1, ST));
            for (lo, w) in [(0, 2), (2, 1), (3, 1)] {
                let mut u = Unit::new(ResKind::Wire, mode, w, 0, lo).taps(&[(kb, lo)]);
                if lo == 2 {
                    u.members.push((1, None, 0));
                    u.taps.push((kp, 0));
                }
                n.units.push(u);
            }
            let (db, dp) = (n.slot_sig(kb), n.slot_sig(kp));
            let sites = vec![
                f(&[all(1)]),
                f(&[all(0)]),
                f(&[bits(0, 2, 1)]).follow(0, from_sig(Go::Write, 2, 2)),
            ];
            let r = || {
                let t = t.clone();
                step(move |cx| {
                    let v = |s| bin(cx.design(), cx.arena(), s);
                    let (b, p) = (
                        cx.strength_of(sid(0), None, 2),
                        cx.strength_of(sid(1), None, 0),
                    );
                    assert_eq!(b, p);
                    t.borrow_mut().push(format!("{} {}", v(0), v(1)));
                    None
                })
            };
            let prog = vec![
                st(db, 0, 4, 0, 0b0100), // bus の枠は 0z00
                st1(dp, '0'),
                force(0, 1, 1),
                r(), // 0100 1
                st1(dp, 'z'),
                st(db, 0, 4, 0b1011, 0),
                r(), // 1111 1
                force(1, 4, 0b0001),
                r(), // 0001 0
                release(0),
                r(), // 0001 0: bus[2] だけがドライバの値 0 に戻る
                st1(dp, '1'),
                r(), // 0x01 x
                release(1),
                r(), // 1x11 x
                st1(2, '0'),
                from_sig(Go::Force, 2, 2),
                r(), // 1011 0
                st1(2, '1'),
                delay(1),
                r(), // 1111 1
                force(0, 1, 0),
                st1(2, '0'),
                st1(2, '1'),
                delay(1),
                r(), // 1011 0: 追従の持ち分はもう無い
                release(2),
                r(), // 1x11 x
            ];
            let mut s = sim_ov(&n, vec![prog], sites, order);
            run_ok(&mut s);
            assert_eq!(
                *t.borrow(),
                [
                    "0100 1", "1111 1", "0001 0", "0001 0", "0x01 x", "1x11 x", "1011 0", "1111 1",
                    "1011 0", "1x11 x"
                ],
                "{mode:?} {order}"
            );
            assert!(s.sched().overrides().is_empty());
            assert_eq!(detached(&s), 0);
        }
    }
}

/// V-90: 同じ信号のビットが 1 つの単位に 2 回入る (`n[0]` と `n[2]` がつながっている)。片方への `force` はもう
/// 片方にも効く。左辺の複数のビットが同じ単位のビットに当たれば、右辺の下位のビットを使う。
#[test]
fn force_on_a_net_connected_to_itself() {
    for order in ORDERS {
        let t = trace();
        let mut n = Nets::new(Spec::default().sig(SignalKind::Net, L4).initial());
        let k = n.slot(0, ST);
        let res4 = ResMode::Res4 { s: Strong };
        let mut u = Unit::new(ResKind::Wire, res4, 1, 0, 0).taps(&[(k, 0), (k, 2)]);
        u.members.push((0, None, 2));
        n.units.push(u);
        for lo in [1, 3] {
            n.units
                .push(Unit::new(ResKind::Wire, res4, 1, 0, lo).taps(&[(k, lo)]));
        }
        let d = n.slot_sig(k);
        let sites = vec![
            f(&[bits(0, 2, 2)]),
            f(&[all(0)]),
            f(&[bits(0, 0, 1)]),
            f(&[all(0), all(0)]),
        ];
        let r = || rd(&t, 0);
        let prog = vec![
            st(d, 0, 4, 0, 0),
            force(0, 2, 0b11),
            r(), // 1101
            release(2),
            r(), // 1000
            force(1, 4, 0b0110),
            r(), // 0010: ビット 0 が右辺のビット 0 (0) を取り、ビット 2 もそれに従う
            force(3, 8, 0b0000_1001),
            r(), // 1101: 同じ信号を 2 回書いた左辺は下位の側
            release(1),
            r(), // 0000
        ];
        let mut s = sim_ov(&n, vec![prog], sites, order);
        run_ok(&mut s);
        assert_eq!(
            *t.borrow(),
            ["1101", "1000", "0010", "1101", "0000"],
            "{order}"
        );
        assert!(s.sched().overrides().is_empty());
    }
}

/// 64 ビットを超える値・2 値・実数の変数への `force`/`assign` (§6.11.2: 2 値には X/Z が 0 で入る)。
#[test]
fn wide_two_state_and_real_targets() {
    let l100 = VType::int(100, false, true);
    let b8 = VType::int(8, false, false);
    let n = Nets::new(Spec::default().var(l100).var(b8).var(VType::Real).initial());
    let sites = vec![
        f(&[all(1), all(0)]),
        a(&[all(1)]),
        f(&[all(2)]),
        a(&[all(2)]),
        f(&[all(1)]),
    ];
    let word = |cx: &RtCtx<'_>, s: usize, n: u32| {
        let off = cx.design().signals[sid(s)].storage.off;
        cx.arena().slice(off, n).to_vec()
    };
    let main = step(move |cx| {
        let site = OverrideSiteId::new;
        // {b8, l100}: 8 ビットの方は 1x1x_0101 → 1010_0101。
        let lo = 0x0123_4567_89ab_cdef_u64;
        let v = VType::int(108, false, true);
        let a = [lo, (0b1111_0101 << 36) | 0xf_0000_000f, 0, 0b0101 << 40];
        cx.force(I0, site(0), ValueRef::new(v, &a)).unwrap();
        assert_eq!(word(cx, 0, 4), [lo, 0xf_0000_000f, 0, 0]);
        assert_eq!(word(cx, 1, 1), [0b1010_0101]);
        put(cx, 0, 0, 64, 0, 0);
        assert_eq!(word(cx, 0, 1), [lo]);
        // assign の値も 2 値にして覚える。
        cx.proc_assign(I0, site(1), ValueRef::new(L8, &[0xff, 0x0f]))
            .unwrap();
        cx.release(I0, site(4)).unwrap();
        assert_eq!(word(cx, 1, 1), [0xf0]);
        // 実数。
        let real = |x: f64| [x.to_bits()];
        let set = |cx: &mut RtCtx<'_>, x| {
            let p = ResolvedPlace {
                width: 1,
                ..ResolvedPlace::whole(cx.design(), sid(2))
            };
            cx.store(p, ValueRef::new(VType::Real, &real(x))).unwrap();
        };
        let get = |cx: &RtCtx<'_>| f64::from_bits(word(cx, 2, 1)[0]);
        cx.force(I0, site(2), ValueRef::new(VType::Real, &real(1.5)))
            .unwrap();
        set(cx, 9.0);
        assert_eq!(get(cx), 1.5);
        cx.proc_assign(I0, site(3), ValueRef::new(VType::Real, &real(2.5)))
            .unwrap();
        assert_eq!(get(cx), 1.5);
        cx.release(I0, site(2)).unwrap();
        assert_eq!(get(cx), 2.5);
        set(cx, 9.0);
        cx.deassign(I0, site(3)).unwrap();
        assert_eq!(get(cx), 2.5);
        set(cx, 9.0);
        assert_eq!(get(cx), 9.0);
        None
    });
    let mut s = sim_ov(&n, vec![vec![main]], sites, SchedOrder::Fifo);
    run_ok(&mut s);
}

/// 配列のネットの 1 要素への `force` (§10.6.2、R-7): ほかの要素には効かない。
#[test]
fn array_element_force() {
    let t = trace();
    let mut n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, L4)
            .var(VType::int(64 * 8, false, false)) // 配列の残りの要素の場所
            .initial(),
    );
    n.arrays = vec![(0, 3)];
    for e in 0..3 {
        let k = n.slot(0, ST);
        n.slots[k as usize].elem = Some(e);
        let mut u = Unit::new(ResKind::Wire, ResMode::Res4 { s: Strong }, 4, 0, 0).taps(&[(k, 0)]);
        u.members = vec![(0, Some(e), 0)];
        n.units.push(u);
    }
    let slots: Vec<usize> = (0..3).map(|k| n.slot_sig(k)).collect();
    let t2 = t.clone();
    let read = step(move |cx| {
        let i = &cx.design().signals[sid(0)];
        let arr = i.storage.array.as_ref().unwrap();
        let v: Vec<u64> = (0..3)
            .map(|e| {
                let off = arr.elem_offset_linear(i.storage.off, e).unwrap();
                cx.arena().slice(off, 1)[0]
            })
            .collect();
        let st = pv(cx.strength_of(sid(0), Some(1), 0));
        t2.borrow_mut().push(format!("{v:x?} {st}"));
        None
    });
    let drive = |v: u64| {
        let slots = slots.clone();
        step(move |cx| {
            for (e, &s) in slots.iter().enumerate() {
                put(cx, s, 0, 4, v + e as u64, 0);
            }
            None
        })
    };
    let sites = vec![
        f(&[(0, Some(1), Some((1, 2)))]),
        f(&[(0, Some(1), None)]),
        f(&[(0, Some(7), None)]), // 範囲外の要素: 何もしない
    ];
    let prog = vec![
        drive(0),
        force(0, 2, 0b11),
        read.clone(),
        drive(8),
        read.clone(),
        force(2, 4, 0xf),
        read.clone(),
        release(1),
        read,
    ];
    let mut s = sim_ov(&n, vec![prog], sites, SchedOrder::Fifo);
    run_ok(&mut s);
    assert_eq!(
        *t.borrow(),
        [
            "[0, 7, 2] St1",
            "[8, f, a] St1",
            "[8, f, a] St1",
            "[8, 9, a] St1"
        ]
    );
}

/// ネットの遅延 (§6.7、強度の単位) と `force`: 予約は `force` の間も進み、`release` は解決済みの値に戻る。
#[test]
fn force_over_a_delayed_net() {
    let t = trace();
    let (mut n, d) = net4(
        ResMode::Strength,
        ST,
        Spec::default().sig(SignalKind::Net, L4).initial(),
    );
    n.units[0].delay = Some(DelaySpec::uniform(5));
    let r = || rd(&t, 0);
    let prog = vec![
        st(d, 0, 4, 1, 0),
        delay(10),
        r(), // 0001
        force(0, 4, 0xf),
        st(d, 0, 4, 2, 0), // 15 に 2
        delay(2),
        release(0),
        r(), // 0001 (12: まだ古い値)
        delay(4),
        r(),               // 0010 (16)
        st(d, 0, 4, 4, 0), // 21 に 4
        force(0, 4, 0xf),
        delay(6),
        r(), // 1111 (22)
        release(0),
        r(), // 0100
    ];
    let mut s = sim_ov(&n, vec![prog], vec![f(&[all(0)])], SchedOrder::Fifo);
    run_ok(&mut s);
    assert_eq!(*t.borrow(), ["0001", "0001", "0010", "1111", "0100"]);
}

/// m-17: 上書きの値・持ち主・`assign` の値が内容ハッシュに入る (アリーナが同じでも)。復元で戻る。
#[test]
fn content_hash_and_snapshot() {
    let n = Nets::new(Spec::default().var(L4).initial());
    let mk = |first: Step, second: Step| {
        let sites = vec![f(&[all(0)]), f(&[all(0)]), a(&[all(0)])];
        let prog = vec![first, second, delay(5), release(0), deassign(2)];
        sim_ov(&n, vec![prog], sites, SchedOrder::Fifo)
    };
    let nop = || step(|_| None);
    let cases = [
        (force(0, 4, 3), nop()),
        (force(1, 4, 3), nop()),
        (st(0, 0, 4, 3, 0), nop()),
        (assign(2, 4, 3), nop()),
        (assign(2, 4, 3), force(0, 4, 3)),
        (assign(2, 4, 7), force(0, 4, 3)),
    ];
    let mut seen = Vec::new();
    for (i, (p, q)) in cases.iter().enumerate() {
        let mut s = mk(p.clone(), q.clone());
        s.run_until(0);
        let h = s.content_hashes();
        assert!(!seen.contains(&h.sched), "case {i}");
        seen.push(h.sched);
        let snap = s.snapshot();
        run_ok(&mut s);
        let end = bin(s.design(), s.arena(), 0);
        assert_eq!(end, if i == 5 { "0111" } else { "0011" });
        s.restore(&snap);
        assert_eq!(s.sched(), snap.sched());
        assert_eq!(s.content_hashes(), h);
        run_ok(&mut s);
        assert_eq!(bin(s.design(), s.arena(), 0), end);
    }
}

/// Postponed 領域 (§4.4.2.9、N-7) では上書きの文は `RT0005`、切り離したスレッドの起動は `RT0031`。
#[test]
fn postponed_rejects_overrides() {
    struct P {
        ran: bool,
    }
    impl Backend for P {
        fn run_proc(&mut self, _: ThreadId, cx: &mut RtCtx<'_>) -> Suspend {
            cx.strobe(FuncId::new(0), I0);
            Suspend::Done
        }
        fn run_func(
            &mut self,
            _: FuncId,
            _: InstId,
            _: FrameRef,
            cx: &mut RtCtx<'_>,
        ) -> Result<FuncOutcome, RuntimeError> {
            self.ran = true;
            let (s0, s1) = (OverrideSiteId::new(0), OverrideSiteId::new(1));
            let v = ValueRef::new(L4, &[1, 0]);
            for r in [
                cx.force(I0, s0, v),
                cx.release(I0, s0),
                cx.proc_assign(I0, s1, v),
                cx.deassign(I0, s1),
            ] {
                assert_eq!(r.unwrap_err().code().0, "RT0005");
            }
            let e = cx.spawn_detached(I0, ProcId::new(0), &[]).unwrap_err();
            assert_eq!(e.code().0, "RT0031");
            Ok(FuncOutcome::Done)
        }
    }
    let n = Nets::new(
        Spec::default()
            .var(L4)
            .initial()
            .func(net_common::common::FSpec::SysArgs {
                sys: SysTaskId::Strobe,
                args: vec![(L4, true)],
            }),
    );
    let d = sim_ov(
        &n,
        vec![vec![]],
        vec![f(&[all(0)]), a(&[all(0)])],
        SchedOrder::Fifo,
    )
    .design()
    .clone();
    let mut s = Simulation::new(
        d,
        P { ran: false },
        SimOptions::default(),
        Box::new(MemorySink::new()),
    );
    assert_eq!(s.run().reason, ExitReason::NoEvents);
    assert!(s.backend().ran);
    assert!(s.sched().overrides().is_empty());
}

/// R-2: `force` → `release` で強度だけが変わる (We1 ⇔ St1) とき、そのネットをデータに持つ MOS の出力の強度が
/// 追従する。4 値は変わらないので `@` は起きない (Q-2)。
#[test]
fn strength_only_force_and_release_reach_mos_gates() {
    for order in ORDERS {
        let t = trace();
        // 信号 0 = n (We のドライバ)、1 = nmos の出力、2 = 制御。
        let mut n = Nets::new(
            Spec::default()
                .sig(SignalKind::Net, L1)
                .sig(SignalKind::Net, L1)
                .var(L1)
                .initial()
                .initial()
                .sens(&[(0, EdgeFilter::Any), (1, EdgeFilter::Any)]),
        );
        let d = n.slot(0, ds(Weak, Weak));
        let o = n.slot_with(1, SlotFormat::Strength, ST);
        for (sig, k) in [(0, d), (1, o)] {
            n.units
                .push(Unit::new(ResKind::Wire, ResMode::Strength, 1, sig, 0).taps(&[(k, 0)]));
        }
        let pin = |sig, out, reads_strength| GatePin {
            sig: sid(sig),
            elem: None,
            bit: 0,
            out,
            reads_strength,
        };
        n.gates.push((
            GateKind::Mos {
                ctl_high: true,
                resistive: false,
            },
            vec![
                pin(1, Some(GateOut::Slot(DrvSlotId::from_u32(o))), false),
                pin(0, None, true),
                pin(2, None, false),
            ],
            None,
        ));
        let prog = vec![
            st1(2, '1'),
            st1(n.slot_sig(d), '1'),
            delay(1),
            show(&t, 1),
            force(0, 1, 1),
            delay(1),
            show(&t, 1),
            release(0),
            delay(1),
            show(&t, 1),
        ];
        let w = watcher(&t, "n", 0, 0, 5);
        run_ok(&mut sim_ov(&n, vec![prog, w], vec![f(&[all(0)])], order));
        let t = t.borrow();
        let late: Vec<_> = t.iter().filter(|l| !l.starts_with("0 ")).collect();
        assert_eq!(late, ["1 1/We1", "2 1/St1", "3 1/We1"], "{order}");
    }
}

/// 1 本のネット 0 (幅 4) だけの設計: 単独の単位か、`tranif1` の自己ループのある網の節点。
fn alone_or_in_network(kind: ResKind, networked: bool) -> (Nets, usize) {
    let mut n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, L4)
            .var(L1) // スイッチの制御 (x のまま。自己ループなので値に効かない)
            .var(L4) // 追従の右辺
            .initial()
            .initial()
            .sens(&[(0, EdgeFilter::Any)])
            .sens(&[(2, EdgeFilter::Any)]),
    );
    let k = n.slot(0, ST);
    let mut u = Unit::new(kind, ResMode::Strength, 4, 0, 0).taps(&[(k, 0)]);
    if networked {
        u.comp = Some(0);
        let kind = SwitchKind::Tranif {
            ctl_high: true,
            resistive: false,
        };
        let ctl = SwitchCtl {
            sig: sid(1),
            elem: None,
            bit: 0,
        };
        n.comps.push(vec![(kind, 0, 0, Some(ctl))]);
    }
    n.units.push(u);
    let d = n.slot_sig(k);
    (n, d)
}

const TRIREG: ResKind = ResKind::Trireg { charge: Medium };

/// §10.6.2、plan §4.9.6 (W-30): 駆動の無い `trireg` の `release` は、上書きの最後の 4 値を電荷として保つ (z は x)。
/// 駆動があればその値。ビットごと。スイッチの有無で変わらない。[要VCS確認 V-125]
#[test]
fn released_trireg_keeps_the_forced_value() {
    for networked in [false, true] {
        for order in ORDERS {
            let t = trace();
            let (n, d) = alone_or_in_network(TRIREG, networked);
            let prog = vec![
                st(d, 0, 4, 0b0110, 0),
                delay(1),
                st(d, 0, 3, 0, 0b111), // ビット 3 だけ駆動を続ける
                delay(1),
                show(&t, 0),
                force(0, 4, 0b1001),
                show(&t, 0),
                release(0),
                show(&t, 0), // ビット 3 は駆動の 0
                stmt(Go::Force, 1, 2, (0b01, 0b10)),
                show(&t, 0),
                release(1),
                show(&t, 0), // [1:0] = z1 → x1
                force(0, 4, 0),
                from_sig(Go::Write, 0, 2), // 追従の値 (変数の初期値 x) が最後の値
                release(0),
                show(&t, 0),
                delay(1),
                show(&t, 0),
            ];
            let sites = vec![f(&[all(0)]), f(&[bits(0, 0, 2)])];
            run_ok(&mut sim_ov(&n, vec![prog, vec![]], sites, order));
            assert_eq!(
                *t.borrow(),
                [
                    "2 0110/Me0",
                    "2 1001/St1",
                    "2 0001/Me1",
                    "2 00z1/St1",
                    "2 00x1/Me1",
                    "2 0xxx/MeX",
                    "3 0xxx/MeX"
                ],
                "{networked} {order}"
            );
        }
    }
}

/// plan §4.9.6: `force` の間は減衰しない。減衰の起点は `release` の時刻。
#[test]
fn decay_starts_at_release() {
    for networked in [false, true] {
        let t = trace();
        let (mut n, d) = alone_or_in_network(TRIREG, networked);
        n.units[0].decay = Some(10);
        let prog = vec![
            st(d, 0, 4, 0, 0),
            delay(1),
            st(d, 0, 4, 0, 0xf), // 11 に減衰
            delay(5),
            force(0, 1, 1), // ビット 0 の減衰を取り消す
            delay(24),
            release(0), // 30。ビット 0 は 40 に減衰
        ];
        let w = watcher(&t, "t", 0, 0, 9);
        let mut s = sim_ov(
            &n,
            vec![prog, w],
            vec![f(&[bits(0, 0, 1)])],
            SchedOrder::Fifo,
        );
        run_ok(&mut s);
        // 時刻 0 の値は、待ち始めた後に解かれる網のときだけ見える。
        t.borrow_mut().retain(|l| !l.starts_with("0 "));
        assert_eq!(
            *t.borrow(),
            ["6 t=0001", "11 t=xxx1", "40 t=xxxx"],
            "{networked}"
        );
    }
}

/// plan §4.9.5、§4.9.6: 遅延のあるネット。予約した値は上書き中のビットに書かれない。`release` の値は、網の中なら
/// 今の駆動で解いた値 (遅延なし)、単独のネットなら遅延を通った今の値 (M2-T12)。
#[test]
fn release_of_a_delayed_net() {
    for networked in [false, true] {
        let t = trace();
        let (mut n, d) = alone_or_in_network(ResKind::Wire, networked);
        n.units[0].delay = Some(DelaySpec {
            rise: 5,
            fall: 5,
            turnoff: None,
        });
        let prog = vec![
            st(d, 0, 4, 0, 0),
            delay(10),              // 5: 0000
            st(d, 0, 4, 0b1111, 0), // 15 に届く
            delay(1),
            force(0, 2, 0b10),
            show(&t, 0), // 11: 0010
            delay(6),
            show(&t, 0),            // 17: 1110 (上書き中の 2 ビットは変わらない)
            st(d, 0, 4, 0b0001, 0), // 22 に届く
            delay(1),
            release(0),
            show(&t, 0), // 18: 解放した 2 ビットだけが変わる
            delay(5),
            show(&t, 0), // 23: 0001
        ];
        let sites = vec![f(&[bits(0, 0, 2)])];
        run_ok(&mut sim_ov(&n, vec![prog, vec![]], sites, SchedOrder::Fifo));
        assert_eq!(
            *t.borrow(),
            [
                "11 0010/St0",
                "17 1110/St0",
                if networked {
                    "18 1101/St1"
                } else {
                    "18 1111/St1"
                },
                "23 0001/St1"
            ],
            "{networked}"
        );
    }
}
