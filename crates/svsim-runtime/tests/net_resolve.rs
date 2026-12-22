//! 解決単位の解決 (IEEE 1800-2023 §6.6、§28.12、§28.15。plan M2 §3.3、§3.4、§4.1〜§4.4、§4.12。
//! test-plan M2-TC22、TC23、TC29、TC31)。

mod net_common;

use net_common::*;
use svsim_common::Interner;
use svsim_logic::strength::Strength::*;
use svsim_mir::*;
use svsim_runtime::*;

const ME: ResKind = ResKind::Trireg { charge: Medium };

/// 1 ビットのドライバ (強度、値) を `perm` の順に枠にして、強度の単位の (4 値, %v) を求める。
/// 幅 `w` の全ビットに同じ値を書く。`alt` なら奇数番目の枠を `SlotFormat::Strength` にする。
fn resolve(kind: ResKind, w: u32, drv: &[(DriveStrength, char)], alt: bool) -> String {
    let ty = VType::int(w, false, true);
    let mut n = Nets::new(Spec::default().sig(SignalKind::Net, ty).initial());
    let mut prog = vec![];
    let mut taps = vec![];
    for (i, &(s, _)) in drv.iter().enumerate() {
        let f = if alt && i % 2 == 1 {
            SlotFormat::Strength
        } else {
            SlotFormat::Value4
        };
        taps.push((n.slot_with(0, f, s), 0));
    }
    n.units
        .push(Unit::new(kind, ResMode::Strength, w, 0, 0).taps(&taps));
    let ones = (1u64 << w) - 1;
    for (i, &(_, v)) in drv.iter().enumerate() {
        let (a, b) = bit_of(v);
        prog.push(st(n.slot_sig(i as u32), 0, w, a * ones, b * ones));
    }
    let t = trace();
    prog.push(show(&t, 0));
    run_ok(&mut sim(&n, vec![prog]));
    let s = t.borrow()[0].clone();
    s.strip_prefix("0 ").unwrap().to_string()
}

fn permutations(v: &[(DriveStrength, char)]) -> Vec<Vec<(DriveStrength, char)>> {
    if v.len() <= 1 {
        return vec![v.to_vec()];
    }
    let mut out = vec![];
    for i in 0..v.len() {
        let mut rest = v.to_vec();
        let x = rest.remove(i);
        for mut p in permutations(&rest) {
            p.insert(0, x);
            out.push(p);
        }
    }
    out
}

/// TC22: 種別ごとの解決 (Table 6-2〜6-6、§28.12.4、§28.15) と、枠の順に依らないこと (CR-8)。
#[test]
fn kinds_table_all_orders() {
    let pu = ds(Pull, Pull);
    let we = ds(Weak, Weak);
    let z = (ST, 'z');
    type Row<'a> = (ResKind, &'a [(DriveStrength, char)], char, &'a str);
    let rows: &[Row<'_>] = &[
        (ResKind::Wire, &[(ST, '0'), (ST, '1'), z], 'x', "StX"),
        (ResKind::Wire, &[(ST, '0'), (pu, '1'), z, z], '0', "St0"),
        (ResKind::Wire, &[z, z], 'z', "HiZ"),
        (ResKind::Wire, &[], 'z', "HiZ"),
        (ResKind::Wand, &[(ST, '0'), (ST, '1'), z], '0', "St0"),
        (ResKind::Wor, &[(ST, '0'), (ST, '1'), z], '1', "St1"),
        (ResKind::Wand, &[(we, '0'), (ST, '1')], '1', "St1"),
        (ResKind::Tri0, &[z], '0', "Pu0"),
        (ResKind::Tri1, &[z, z], '1', "Pu1"),
        (ResKind::Tri0, &[(we, '1')], '0', "Pu0"),
        (ResKind::Tri1, &[(ST, '0'), z], '0', "St0"),
        (ResKind::Supply0, &[(ST, '1'), (ST, '0')], '0', "Su0"),
        (ResKind::Supply1, &[], '1', "Su1"),
        // 4 ドライバ (24 通り)。
        (
            ResKind::Wire,
            &[(we, '0'), (pu, '1'), (ST, 'z'), (we, '1')],
            '1',
            "Pu1",
        ),
        (
            ResKind::Wire,
            &[(ST, 'x'), (pu, '1'), (we, '0'), z],
            'x',
            "StX",
        ),
    ];
    for (kind, drv, v, pct) in rows {
        for p in permutations(drv) {
            for w in [1u32, 8] {
                for alt in [false, true] {
                    let want = format!("{}/{pct}", v.to_string().repeat(w as usize));
                    assert_eq!(
                        resolve(*kind, w, &p, alt),
                        want,
                        "{kind:?} {p:?} w={w} {alt}"
                    );
                }
            }
        }
    }
}

/// (強度の片側が highz) `assign (strong0, highz1) w = x` は StL → 4 値では x (§28.11、V-79)。
#[test]
fn highz_side_is_ambiguous() {
    let d = ds(Strong, HighZ);
    assert_eq!(resolve(ResKind::Wire, 1, &[(d, 'x')], false), "x/StL");
    assert_eq!(resolve(ResKind::Wire, 1, &[(d, '1')], false), "z/HiZ");
    // open-drain + pullup (I2C の形)。
    let pu = ds(Pull, Pull);
    assert_eq!(
        resolve(ResKind::Wire, 1, &[(d, '1'), (pu, '1')], false),
        "1/Pu1"
    );
}

/// 決定的な乱数。
fn rng(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

/// `Res4` と `Strength` の単位は、同じ入力で同じ 4 値になる (plan §3.4)。幅 130 への部分書き込みで、毎回
/// 全ビットを比べる (書いた範囲だけを解いても全体の結果と同じこと = R-7 の正しさ)。
#[test]
fn res4_matches_strength_random_partial_writes() {
    for kind in [
        ResKind::Wire,
        ResKind::Wand,
        ResKind::Wor,
        ResKind::Tri0,
        ResKind::Tri1,
    ] {
        let ty = VType::int(130, false, true);
        // 0: Res4、1: Strength。
        let mut n = Nets::new(
            Spec::default()
                .sig(SignalKind::Net, ty)
                .sig(SignalKind::Net, ty)
                .initial(),
        );
        let taps: Vec<Vec<(u32, u32)>> = (0..2)
            .map(|s| (0..3).map(|_| (n.slot(s, ST), 0)).collect())
            .collect();
        n.units
            .push(Unit::new(kind, ResMode::Res4 { s: Strong }, 130, 0, 0).taps(&taps[0]));
        n.units
            .push(Unit::new(kind, ResMode::Strength, 130, 1, 0).taps(&taps[1]));
        let mut seed = 0x1234_5678_9abc_def1;
        let mut prog = vec![];
        for _ in 0..400 {
            let k = rng(&mut seed) as u32 % 3;
            let lo = rng(&mut seed) as u32 % 130;
            let w = (1 + rng(&mut seed) as u32 % 64).min(130 - lo);
            let m = if w == 64 { u64::MAX } else { (1 << w) - 1 };
            let (a, b) = (rng(&mut seed) & m, rng(&mut seed) & m);
            for sig in [n.slot_sig(k), n.slot_sig(k + 3)] {
                prog.push(st(sig, lo, w, a, b));
            }
            prog.push(step(|cx| {
                let v0 = bin(cx.design(), cx.arena(), 0);
                assert_eq!(v0, bin(cx.design(), cx.arena(), 1));
                for i in 0..130 {
                    // `Res4` の強度の読み出しも強度の単位と同じ (s = strong)。
                    let (p, q) = (
                        cx.strength_of(sid(0), None, i),
                        cx.strength_of(sid(1), None, i),
                    );
                    assert_eq!(pv(p), pv(q), "bit {i}");
                }
                None
            }));
        }
        run_ok(&mut sim(&n, vec![prog]));
    }
}

/// TC23-1: 部分代入の枠は駆動するビットだけを持ち、ほかのビットには寄与しない (z)。
#[test]
fn partial_driver_slot() {
    let mut n = Nets::new(Spec::default().sig(SignalKind::Net, L8).initial());
    let (a, b) = (n.slot(0, ST), n.slot(0, ST));
    n.slots[a as usize].bits = Some((0, 4));
    n.units.push(
        Unit::new(ResKind::Wire, ResMode::Res4 { s: Strong }, 8, 0, 0).taps(&[(a, 0), (b, 0)]),
    );
    let t = trace();
    let prog = vec![
        st(n.slot_sig(a), 0, 4, 0b1010, 0),
        st(n.slot_sig(b), 0, 8, 0b1100_1100, 0),
        show(&t, 0),
        st(n.slot_sig(b), 0, 8, 0, 0xff),
        show(&t, 0),
    ];
    run_ok(&mut sim(&n, vec![prog]));
    assert_eq!(*t.borrow(), ["0 11001xx0/St0", "0 zzzz1010/St0"]);
}

/// TC23-3/5: 単位の範囲と直接の範囲の両方に掛かるドライバと、変化の検出。解く範囲が書いたビットだけなこと
/// (TC23-2) は、メンバの値に細工する必要があるので `src/net/mod.rs` の単体テストで確かめる。
#[test]
fn unit_and_direct_ranges() {
    // 信号 0 は [0,4) = 単位 0 (枠 a だけ)、[4,8) = 単位 1 (枠 a と b)、[8,1024) は直接。
    let ty = VType::int(1024, false, true);
    let mut n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, ty)
            .initial()
            .initial()
            .sens(&[(0, EdgeFilter::Any)]),
    );
    let (a, b) = (n.slot(0, ST), n.slot(0, ST));
    n.slots[a as usize].bits = Some((0, 8));
    // 枠 b のビット 0 は信号 0 のビット 4。
    n.slots[b as usize].bits = Some((4, 8));
    let r4 = ResMode::Res4 { s: Strong };
    n.units
        .push(Unit::new(ResKind::Wire, r4, 4, 0, 0).taps(&[(a, 0)]));
    n.units
        .push(Unit::new(ResKind::Wire, r4, 4, 0, 4).taps(&[(a, 4), (b, 4)]));
    let t = trace();
    let low = |t: &Trace| {
        let t = t.clone();
        step(move |cx| {
            let s = bin(cx.design(), cx.arena(), 0);
            t.borrow_mut()
                .push(format!("{} {}", cx.now(), &s[1024 - 10..]));
            None
        })
    };
    let sa = n.slot_sig(a);
    let prog = vec![
        // 直接のビット。
        st(0, 8, 2, 0b10, 0),
        st(sa, 0, 8, 0x0f, 0),
        st(n.slot_sig(b), 0, 4, 0, 0xf),
        low(&t),
        delay(1),
        // ビット 5 だけ。
        st(sa, 5, 1, 1, 0),
        low(&t),
        delay(1),
        // 単位 1 の外 (ビット 2) だけ。
        st(sa, 2, 1, 0, 0),
        low(&t),
        delay(1),
        // 同じ値 → 読み手を起こさない。
        st(sa, 0, 8, 0b0010_1011, 0),
        // b が 0 を足しても、ビット 4 の結果 (0) は変わらない → 起こさない (TC23-5)。
        st(n.slot_sig(b), 0, 1, 0, 0),
        delay(1),
        // ビット 5 は 1 と 0 の衝突で x → 起こす。
        st(n.slot_sig(b), 1, 1, 0, 0),
    ];
    let mut w = vec![];
    for _ in 0..5 {
        w.push(wait(0));
        w.push(log(&t, "@n"));
    }
    run_ok(&mut sim(&n, vec![prog, w]));
    assert_eq!(
        *t.borrow(),
        [
            "0 1000001111",
            "1 1000101111",
            "1 @n",
            "2 1000101011",
            "2 @n",
            "4 @n"
        ]
    );
}

/// TC23-4: 配列のネットは要素ごと。要素 5 だけが単位で、要素 6 は直接。
#[test]
fn array_element_unit() {
    let mut n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, L8)
            .var(VType::int(64 * 14, false, false)) // 要素 1〜7 の格納 (0 で始まる)
            .initial(),
    );
    n.arrays.push((0, 8));
    for _ in 0..2 {
        let k = n.slot(0, ST);
        n.slots[k as usize].elem = Some(5);
    }
    let mut u = Unit::new(ResKind::Wand, ResMode::Strength, 8, 0, 0).taps(&[(0, 0), (1, 0)]);
    u.members = vec![(0, Some(5), 0)];
    n.units.push(u);
    let t = trace();
    let t2 = t.clone();
    let rd = step(move |cx| {
        let d = cx.design();
        let st = &d.signals[sid(0)].storage;
        let e = |i| {
            let o = st.array.as_ref().unwrap().elem_offset_linear(st.off, i);
            let w = cx.arena().slice(o.unwrap(), 2);
            format!("{:x},{:x}", w[0], w[1])
        };
        t2.borrow_mut().push(format!(
            "{} {} {} {}",
            e(4),
            e(5),
            e(6),
            pv(cx.strength_of(sid(0), Some(5), 7))
        ));
        None
    });
    let prog = vec![
        st(n.slot_sig(0), 0, 8, 0xf0, 0),
        st(n.slot_sig(1), 0, 8, 0xcc, 0),
        step(|cx| {
            let d = cx.design();
            let s = &d.signals[sid(0)].storage;
            let off = s.array.as_ref().unwrap().elem_offset_linear(s.off, 6);
            let p = ResolvedPlace {
                sig: sid(0),
                off: off.unwrap(),
                bit_lo: 0,
                width: 8,
            };
            cx.store(p, ValueRef::new(L8, &[0x55, 0])).unwrap();
            None
        }),
        rd,
    ];
    run_ok(&mut sim(&n, vec![prog]));
    assert_eq!(*t.borrow(), ["0,0 c0,0 55,0 St1"]);
}

/// 静的な別名 (§4.5): 1 つの単位が 2 つの信号の範囲をメンバに持つ。どちらの枠から書いても両方に見える。
#[test]
fn aliased_members() {
    let mut n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, L8)
            .sig(SignalKind::Net, L4)
            .initial()
            .initial()
            .initial()
            .sens(&[(0, EdgeFilter::Any)])
            .sens(&[(1, EdgeFilter::Pos)]),
    );
    let (a, b) = (n.slot(0, ST), n.slot(1, ST));
    let mut u = Unit::new(ResKind::Wire, ResMode::Strength, 4, 0, 2).taps(&[(a, 2), (b, 0)]);
    u.members.push((1, None, 0));
    n.units.push(u);
    let t = trace();
    let prog = vec![
        st(n.slot_sig(a), 2, 4, 0, 0xf),
        st(n.slot_sig(b), 0, 4, 0b0110, 0),
        show(&t, 1),
        delay(5),
        st(n.slot_sig(b), 0, 4, 0, 0xf),
        st(n.slot_sig(a), 2, 4, 0b0101, 0),
        show(&t, 1),
        show(&t, 0),
    ];
    let mut s = sim(
        &n,
        vec![
            prog,
            vec![wait(0), log(&t, "@8")],
            vec![wait(1), log(&t, "pos4")],
        ],
    );
    run_ok(&mut s);
    assert_eq!(
        *t.borrow(),
        [
            "0 0110/St0",
            "5 0101/St1",
            "5 xx0101xx/StX", // 単位の外のビットは誰も駆動していない (この設計の初期値 X のまま)
            "5 @8",
            "5 pos4"
        ]
    );
}

/// TC29-1/2/5: 初期化モードで解くので、tri1・supply・pullup の値は時刻 0 の最初の文で読め、posedge は
/// 起きない (V-118)。枠の初期値はプロセスのドライバが X、ドライバの無いネットは Z、trireg は X。
#[test]
fn time_zero_values() {
    let mut spec = Spec::default();
    for _ in 0..7 {
        spec = spec.sig(SignalKind::Net, L1);
    }
    let mut n = Nets::new(
        spec.initial()
            .proc(ProcKind::Always)
            .sens(&[(0, EdgeFilter::Pos), (3, EdgeFilter::Pos)]),
    );
    let s = ResMode::Strength;
    let u = |k, sig| Unit::new(k, s, 1, sig, 0);
    n.units.push(u(ResKind::Tri1, 0));
    n.units.push(u(ResKind::Tri0, 1));
    n.units.push(u(ResKind::Supply1, 2));
    // pullup (強度の枠の定数)。
    let p = n.slot_with(3, SlotFormat::Strength, ds(Pull, Pull));
    n.slots[p as usize].constant = Some((1, 0));
    n.units.push(u(ResKind::Wire, 3).taps(&[(p, 0)]));
    // まだ書いていないプロセスのドライバ。
    let q = n.slot(4, ST);
    n.units.push(u(ResKind::Wire, 4).taps(&[(q, 0)]));
    n.units.push(u(ResKind::Wire, 5));
    n.units.push(u(ME, 6));
    let t = trace();
    let prog = (0..7).map(|i| show(&t, i)).collect();
    run_ok(&mut sim(&n, vec![prog, vec![wait(0), log(&t, "posedge")]]));
    assert_eq!(
        *t.borrow(),
        [
            "0 1/Pu1", "0 0/Pu0", "0 1/Su1", "0 1/Pu1", "0 x/StX", "0 z/HiZ", "0 x/MeX"
        ]
    );
}

/// TC31: `strength_of` の値の出所 (plan §3.4、§7、m-5)。
#[test]
fn strength_of_sources() {
    let mut n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, L1) // Res4 { weak }
            .sig(SignalKind::Net, L1) // 単位でないネット
            .var(VType::int(1, false, false)) // 2 値の変数
            .sig(SignalKind::Net, L1) // Res4 の tri0
            .initial(),
    );
    let a = n.slot(0, ds(Weak, Weak));
    let c = n.slot(3, ST);
    n.units
        .push(Unit::new(ResKind::Wire, ResMode::Res4 { s: Weak }, 1, 0, 0).taps(&[(a, 0)]));
    n.units
        .push(Unit::new(ResKind::Tri0, ResMode::Res4 { s: Strong }, 1, 3, 0).taps(&[(c, 0)]));
    let t = trace();
    let v = |sig: usize| {
        let t = t.clone();
        step(move |cx| {
            t.borrow_mut().push(pv(cx.strength_of(sid(sig), None, 0)));
            None
        })
    };
    let prog = vec![
        st1(n.slot_sig(a), '1'),
        v(0),
        st1(n.slot_sig(a), 'z'),
        v(0),
        st1(n.slot_sig(a), 'x'),
        v(0),
        st1(1, '0'),
        v(1),
        st1(1, 'z'),
        v(1),
        st1(2, '1'),
        v(2),
        st1(n.slot_sig(c), 'z'),
        v(3),
        st1(n.slot_sig(c), '0'),
        v(3),
        v(n.slot_sig(a)),
    ];
    run_ok(&mut sim(&n, vec![prog]));
    assert_eq!(
        *t.borrow(),
        [
            "We1", "HiZ", "WeX", "St0", "HiZ", "St1", "Pu0", "St0", "WeX"
        ]
    );
}

/// 複数の取り出し順 (fifo/reverse/shuffle) で解決の結果が同じことを確かめる (CR-8、DET-1)。
#[test]
fn result_is_order_independent() {
    let mk = |order| {
        let mut spec = Spec::default().sig(SignalKind::Net, L8);
        for _ in 0..4 {
            spec = spec.initial();
        }
        let mut n = Nets::new(spec);
        let taps: Vec<_> = (0..4).map(|_| (n.slot(0, ST), 0)).collect();
        n.units
            .push(Unit::new(ResKind::Wor, ResMode::Res4 { s: Strong }, 8, 0, 0).taps(&taps));
        let progs = (0..4u32)
            .map(|k| {
                let s = n.slot_sig(k);
                vec![
                    st(s, 0, 8, 1 << k, 0),
                    delay(3),
                    st(s, 0, 8, 3 << k, 0x80 >> k),
                ]
            })
            .collect();
        let mut s = sim_with(&n, progs, order);
        let r = s.run_until(2);
        assert!(r.is_paused());
        let v = bin(s.design(), s.arena(), 0);
        run_ok(&mut s);
        (v, bin(s.design(), s.arena(), 0), s.content_hashes())
    };
    let base = mk(SchedOrder::Fifo);
    assert_eq!(base.0, "00001111");
    for o in [
        SchedOrder::Reverse,
        SchedOrder::Shuffle { seed: 1 },
        SchedOrder::Shuffle { seed: 0xdead_beef },
    ] {
        assert_eq!(mk(o).1, base.1, "{o}");
    }
    assert_eq!(mk(SchedOrder::Fifo), base);
}

/// §21.7.1.2: ソースに無い信号 (ドライバの枠 `w$drv0`・`w$drv1` と、ゲートの入力の式などの隠れたネット) は、全体の
/// `$dumpvars` に出ず、信号として指定しても出せない。隠れたネットにつながったポートの名前 (別名) は出る。
#[test]
fn hidden_signals_are_not_dumped() {
    let mut n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, L4)
            .sig(SignalKind::Hidden, L1)
            .sig(SignalKind::Hidden, L1)
            .initial(),
    );
    let (k0, k1) = (n.slot(0, ST), n.slot(0, ST));
    let mode = ResMode::Res4 { s: Strong };
    n.units
        .push(Unit::new(ResKind::Wire, mode, 4, 0, 0).taps(&[(k0, 0), (k1, 0)]));
    let (s0, s1) = (n.slot_sig(k0), n.slot_sig(k1));
    let mut d = n.build();
    let mut names = Interner::new();
    d.insts[InstId::from_u32(0)].hier_name = names.intern("top");
    for (i, name) in [
        (0, "w"),
        (1, "g$in0"),
        (2, "g$in1"),
        (s0, "w$drv0"),
        (s1, "w$drv1"),
    ] {
        d.signals[sid(i)].name = names.intern(name);
    }
    d.signals[sid(2)].aliases.push(SignalAlias {
        inst: InstId::from_u32(0),
        name: names.intern("port"),
        decl: None,
    });
    let prog = vec![
        st(s0, 0, 4, 5, 0),
        st(s1, 0, 4, 0, 0xf), // zzzz
        delay(1),
        st(s1, 0, 4, 6, 0),
        delay(1),
    ];
    let mut s = Simulation::new(
        std::sync::Arc::new(d),
        StepBackend { progs: vec![prog] },
        SimOptions::default(),
        Box::new(MemorySink::new()),
    );
    let vcd = svsim_runtime::vcd::MemoryVcd::new();
    let d = s.design().clone();
    s.vcd_mut().set_opener(Box::new(vcd.clone()));
    s.vcd_mut().dump_all(&d, Some(&names), "a.vcd");
    for hidden in [s0, 1] {
        let target = svsim_runtime::vcd::DumpTarget::Signal {
            inst: InstId::from_u32(0),
            sig: sid(hidden),
        };
        let warns = s.vcd_mut().dumpvars(&d, Some(&names), 0, &[target]);
        assert_eq!(warns.len(), 1, "{warns:?}");
    }
    run_ok(&mut s);
    let text = vcd.get_string("a.vcd").unwrap();
    let vars: Vec<&str> = text.lines().filter(|l| l.starts_with("$var")).collect();
    assert_eq!(vars, ["$var wire 4 ! w $end", "$var wire 1 # port $end"]);
    assert!(!text.contains("$drv"), "{text}");
    assert!(text.contains("b101 !") && text.contains("b1xx !"), "{text}");
}
