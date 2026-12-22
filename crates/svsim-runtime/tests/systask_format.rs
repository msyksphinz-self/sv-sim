//! M1-TC69: 表示の書式 (IEEE 1800-2023 §21.2.1、§20.4.2、plan.md §6.4、M1-T16)。
//!
//! `%e %f %g` の期待値は C (glibc) の `printf` の結果 (C は呼ばず、値を直接書く)。暫定の値には
//! `[要VCS確認 V-n]` を付ける。

#[path = "systask_harness.rs"]
mod harness;

use harness::*;
use svsim_common::Idx;
use svsim_logic::fmt::FmtRadix;
use svsim_mir::{InstId, MirScopeId, ScopeKind, ScopeRef, SysTaskId, TimeExp, VType};
use svsim_runtime::systask::format::scope_path;
use svsim_runtime::{FuncOutcome, Suspend};

/// `id` を `vals` (書式の引数の列) で 1 回呼んだときの標準出力。
fn show(id: SysTaskId, vals: Vec<V>) -> String {
    let mut tb = Tb::default();
    let radix = id.info().default_radix.unwrap_or(FmtRadix::Dec);
    let f = tb.format(spec_of(&vals, radix));
    let (d, _) = tb.build();
    run(d, vec![step_task(id, Some(f), vals)], vec![], &[]).stdout()
}

fn disp(vals: Vec<V>) -> String {
    show(SysTaskId::Display, vals)
}

fn u8v(v: u64) -> V {
    V::I(8, false, v, 0)
}

/// §21.2.1.2 表 21-2: `%f %e %g` は C の `printf` と同じ (test-plan TC69 の表の実数の行)。
#[test]
fn tc69_real_conversions() {
    let rows: &[(f64, &str)] = &[
        (1e20, "100000000000000000000.000000 1.000000e+20 1e+20"),
        (0.1, "0.100000 1.000000e-01 0.1"),
        // [要VCS確認 V-26]
        (-0.0, "-0.000000 -0.000000e+00 -0"),
        (1.0 / 3.0, "0.333333 3.333333e-01 0.333333"),
        (1e-7, "0.000000 1.000000e-07 1e-07"),
        (123456789.0, "123456789.000000 1.234568e+08 1.23457e+08"),
    ];
    for &(v, want) in rows {
        let got = disp(vec![V::S("%f %e %g"), V::R(v), V::R(v), V::R(v)]);
        assert_eq!(got, format!("{want}\n"), "{v:?}");
    }
}

#[test]
#[allow(clippy::approx_constant)] // 3.14159 は test-plan TC69 の入力値。
fn tc69_real_width_precision() {
    assert_eq!(
        disp(vec![
            V::S("[%10.3f][%-10.3f]"),
            V::R(3.14159),
            V::R(3.14159)
        ]),
        "[     3.142][3.142     ]\n"
    );
    assert_eq!(
        disp(vec![V::S("%.3e,%10.2e"), V::R(12345.678), V::R(-1.5)]),
        "1.235e+04, -1.50e+00\n"
    );
    assert_eq!(
        disp(vec![
            V::S("%g/%g/%g/%g"),
            V::R(100000.0),
            V::R(1000000.0),
            V::R(1e-4),
            V::R(1e-5)
        ]),
        "100000/1e+06/0.0001/1e-05\n"
    );
    // 設計集 display_formats の行 (Icarus の期待出力と同じ値)。
    assert_eq!(
        disp(vec![
            V::S("w=[%10.3f] p=[%.2f] e3=[%.3e] g=[%g] [%g] [%g]"),
            V::R(3.14159),
            V::R(3.14159),
            V::R(12345.678),
            V::R(0.0001),
            V::R(1.0e10),
            V::R(100.0)
        ]),
        "w=[     3.142] p=[3.14] e3=[1.235e+04] g=[0.0001] [1e+10] [100]\n"
    );
}

/// M0 §3.9 の整数の表示 (§21.2.1.2〜§21.2.1.4)。
#[test]
fn tc69_integer_conversions() {
    assert_eq!(
        disp(vec![
            V::S("[%d][%0d][%5d][%05d][%h][%b][%o]"),
            u8v(5),
            u8v(5),
            u8v(5),
            V::I(8, true, 0xfb, 0),
            u8v(5),
            V::I(4, false, 5, 0),
            V::I(6, false, 7, 0)
        ]),
        // %05d の負数は符号を先頭に置いて 0 で埋める [要VCS確認 V-7]。
        "[  5][5][    5][-0005][05][0101][07]\n"
    );
    // 設計集 display_formats の行。
    assert_eq!(
        disp(vec![
            V::S("s8: [%d] [%0d] [%5d] [%h] [%b]"),
            V::I(8, true, 0xfb, 0),
            V::I(8, true, 0xfb, 0),
            V::I(8, true, 0xfb, 0),
            V::I(8, true, 0xfb, 0),
            V::I(8, true, 0xfb, 0),
        ]),
        "s8: [  -5] [-5] [   -5] [fb] [11111011]\n"
    );
    assert_eq!(
        disp(vec![
            V::S("xz: b=%b h=%h o=%o"),
            V::I(16, false, 0b0000_1101_0000_1111, 0b0000_0100_1111_1111),
            V::I(16, false, 0b0000_1101_0000_1111, 0b0000_0100_1111_1111),
            V::I(16, false, 0b0000_1101_0000_1111, 0b0000_0100_1111_1111),
        ]),
        "xz: b=00001x01zzzzxxxx h=0Xzx o=00XZXx\n"
    );
    // 2 値・65 ビット以上 (層 2 の表示)。
    assert_eq!(
        disp(vec![V::S("%0d %h"), V::B(70, false, 7), V::B(70, false, 7)]),
        "7 000000000000000007\n"
    );
    // 旗 `-` は整数にも許す (T14a の決定)。
    assert_eq!(
        disp(vec![V::S("[%-5d][%-d]"), u8v(5), u8v(7)]),
        "[5    ][7  ]\n"
    );
}

/// 書式の無い引数は既定の基数の自動幅 (§21.2.1) [要VCS確認 V-23]。
#[test]
fn tc69_unformatted_args() {
    // $display(5): 32 ビット符号付きの自動幅は 11 文字。
    assert_eq!(disp(vec![V::I(32, true, 5, 0)]), "          5\n");
    assert_eq!(disp(vec![u8v(5)]), "  5\n");
    assert_eq!(show(SysTaskId::DisplayH, vec![u8v(5)]), "05\n");
    assert_eq!(
        show(SysTaskId::DisplayB, vec![V::I(3, false, 5, 0)]),
        "101\n"
    );
    assert_eq!(show(SysTaskId::DisplayO, vec![u8v(8)]), "010\n");
    assert_eq!(disp(vec![V::S("a"), V::I(1, false, 1, 1)]), "ax\n");
    // 書式の無い実数は %g 相当 [要VCS確認 V-26]。
    assert_eq!(disp(vec![V::R(1.5)]), "1.5\n");
    // 空の引数は空白 1 文字 (T14a の決定)。
    assert_eq!(disp(vec![u8v(1), V::E, u8v(2)]), "  1   2\n");
}

/// `%d` に実数: 整数に丸める。幅の指定が無ければ最小の表示 (M1-T16 の決定) [要VCS確認 V-26]。
#[test]
fn tc69_real_to_integer_conversion() {
    assert_eq!(disp(vec![V::S("%d"), V::R(2.7)]), "3\n");
    assert_eq!(disp(vec![V::S("%d"), V::R(-2.5)]), "-3\n");
    assert_eq!(disp(vec![V::S("[%4d]"), V::R(2.5)]), "[   3]\n");
    assert_eq!(disp(vec![V::S("%h"), V::R(255.0)]), "ff\n");
    // 整数を %f で: 実数に変換する (§6.12.1)。
    assert_eq!(disp(vec![V::S("%f"), u8v(3)]), "3.000000\n");
    assert_eq!(disp(vec![V::S("%.1f"), V::I(8, true, 0xff, 0)]), "-1.0\n");
}

/// `%s`、`%c` [要VCS確認 V-34]。
#[test]
fn tc69_strings_and_chars() {
    // reg [8*4:1] s = "ab" → 先頭の 0 のバイトは空白。
    assert_eq!(
        disp(vec![V::S("[%s]"), V::I(32, false, 0x6162, 0)]),
        "[  ab]\n"
    );
    assert_eq!(
        disp(vec![V::S("[%0s]"), V::I(32, false, 0x6162, 0)]),
        "[ab]\n"
    );
    assert_eq!(
        disp(vec![V::S("%c%c"), u8v(0x41), V::I(16, false, 0x4142, 0)]),
        "AB\n"
    );
    // 文字列リテラルの引数 (§21.2.1)。
    assert_eq!(
        disp(vec![V::S("literal=%s"), V::S("a string")]),
        "literal=a string\n"
    );
    assert_eq!(
        disp(vec![V::S("[%5s][%-5s]"), V::S("ab"), V::S("cd")]),
        "[   ab][cd   ]\n"
    );
    // "hello" を 40 ビットに。
    assert_eq!(
        disp(vec![V::S("s=%s"), V::I(40, false, 0x68656c6c6f, 0)]),
        "s=hello\n"
    );
}

/// エスケープ (§5.9.1 表 5-1) と `%%`、`$write` (改行なし)。
#[test]
fn tc69_escapes_and_write() {
    assert_eq!(
        disp(vec![V::S(r#"%%|\n|\t|\\|\"|\101"#)]),
        "%|\n|\t|\\|\"|A\n"
    );
    let mut tb = Tb::default();
    let f1 = tb.format(spec_of(&[V::S("w1 ")], FmtRadix::Dec));
    let f2 = tb.format(spec_of(&[V::S("w2=%0d"), u8v(42)], FmtRadix::Dec));
    let f3 = tb.format(spec_of(&[V::S(" end")], FmtRadix::Dec));
    let (d, _) = tb.build();
    let r = run(
        d,
        vec![
            step_task(SysTaskId::Write, Some(f1), vec![V::S("w1 ")]),
            step_task(SysTaskId::Write, Some(f2), vec![V::S("w2=%0d"), u8v(42)]),
            step_task(SysTaskId::Display, Some(f3), vec![V::S(" end")]),
            step_task(SysTaskId::WriteH, Some(f2), vec![V::S("w2=%0d"), u8v(42)]),
        ],
        vec![],
        &[],
    );
    assert_eq!(r.stdout(), "w1 w2=42 end\nw2=42");
}

/// `%m` (§21.2.1.6): インスタンスの階層名 + 名前付きブロック・タスクの名前 [要VCS確認 V-33]。
#[test]
fn tc69_module_path() {
    let mut tb = Tb {
        inst_name: "top.u1".into(),
        ..Tb::default()
    };
    tb.scopes = vec![
        ("blk".into(), 0, ScopeKind::Block),
        ("t".into(), 0, ScopeKind::Task),
        ("inner".into(), 1, ScopeKind::Block),
    ];
    let f = tb.format(spec_of(&[V::S("[%m]")], FmtRadix::Dec));
    let (d, names) = tb.build();
    let i0 = InstId::new(0);
    let sc = |i: usize| MirScopeId::new(i);
    assert_eq!(scope_path(&d, i0, sc(0), Some(&names)), "top.u1");
    assert_eq!(scope_path(&d, i0, sc(1), Some(&names)), "top.u1.blk");
    assert_eq!(scope_path(&d, i0, sc(2), Some(&names)), "top.u1.t");
    assert_eq!(scope_path(&d, i0, sc(3), Some(&names)), "top.u1.blk.inner");
    // 名前の表が無ければ `sym#<番号>`。
    let sym = |s: &str| format!("sym#{}", names.get(s).unwrap().as_u32());
    let want = format!("[{}.{}]\n", sym("top.u1"), sym("blk"));
    let step = || -> Step {
        Box::new(move |cx| {
            task_in(cx, SysTaskId::Display, 1, Some(f), &[V::S("[%m]")]);
            None
        })
    };
    let r = run(d.clone(), vec![step()], vec![], &[]);
    assert_eq!(r.stdout(), want);
    // 名前の表があれば階層名 (M1-T23)。
    let r = run_named(d, vec![step()], vec![], &[], names);
    assert_eq!(r.stdout(), "[top.u1.blk]\n");
}

/// `%t` と `$timeformat` (§20.4.2、§21.2.1.2)。
#[test]
fn tc69_time_format() {
    // 既定: 単位 = 全体の精度 (1ps)、小数 0 桁、幅 20。10ns → 10000 [要VCS確認 V-20]。
    let mut tb = Tb::default().timescale(TimeExp::NS, TimeExp::PS);
    let ft = tb.format(spec_of(&[V::S("[%t]"), u8v(0)], FmtRadix::Dec));
    let f0 = tb.format(spec_of(&[V::S("[%0t]"), u8v(0)], FmtRadix::Dec));
    let (d, _) = tb.build();
    let t10 = V::I(64, false, 10, 0);
    let neg9 = V::I(32, true, (-9i64 as u64) & 0xffff_ffff, 0);
    let r = run(
        d,
        vec![
            step_task(
                SysTaskId::Display,
                Some(ft),
                vec![V::S("[%t]"), t10.clone()],
            ),
            step_task(
                SysTaskId::Display,
                Some(f0),
                vec![V::S("[%0t]"), t10.clone()],
            ),
            step_task(
                SysTaskId::TimeFormat,
                None,
                vec![
                    neg9,
                    V::I(32, true, 2, 0),
                    V::S(" ns"),
                    V::I(32, true, 10, 0),
                ],
            ),
            step_task(
                SysTaskId::Display,
                Some(ft),
                vec![V::S("[%t]"), t10.clone()],
            ),
            step_task(SysTaskId::Display, Some(ft), vec![V::S("[%t]"), V::R(2.5)]),
            step_task(
                SysTaskId::Display,
                Some(ft),
                vec![V::S("[%t]"), V::I(64, false, u64::MAX, u64::MAX)],
            ),
        ],
        vec![],
        &[],
    );
    assert_eq!(
        r.stdout(),
        "[               10000]\n[10000]\n[  10.00 ns]\n[   2.50 ns]\n[      x ns]\n"
    );
}

/// `$strobe` (§21.2.2): Postponed の時点の値を書式で表示する。
#[test]
fn strobe_uses_format_and_postponed_value() {
    let mut tb = Tb::default().sig(VType::int(8, false, true));
    let f = tb.format(spec_of(&[V::S("s=%b"), u8v(0)], FmtRadix::Dec));
    // 合成関数の引数: [0] 書式の文字列 (使わない)、[1] 値。
    tb.funcs.push((
        SysTaskId::Strobe,
        Some(f),
        vec![
            (VType::int(8, false, true), false),
            (VType::int(8, false, true), true),
        ],
    ));
    let fd = tb.format(spec_of(&[V::S("d")], FmtRadix::Dec));
    let (d, _) = tb.build();
    let r = run(
        d,
        vec![
            step_store(0, u8v(0)),
            Box::new(|cx| {
                cx.strobe(svsim_mir::FuncId::new(0), InstId::new(0));
                None
            }),
            step_store(0, u8v(5)),
            step_task(SysTaskId::Display, Some(fd), vec![V::S("d")]),
        ],
        vec![vec![fstep_copy(1, 0)]],
        &[],
    );
    assert_eq!(r.stdout(), "d\ns=00000101\n");
}

/// `$monitor` (§21.2.3、test-plan E-4): `$time` (`compare = false`) の変化では表示しない。
/// 同じスロットで 3 回変わっても最終値で 1 回 [要VCS確認 V-28]。
#[test]
fn monitor_formats_with_time() {
    let l1 = VType::LOGIC1;
    let mut tb = Tb::default().sig(l1);
    let f = tb.format(spec_of(
        &[
            V::S("%0t a=%b"),
            V::I(64, false, 0, 0),
            V::I(1, false, 0, 0),
        ],
        FmtRadix::Dec,
    ));
    tb.funcs.push((
        SysTaskId::Monitor,
        Some(f),
        vec![(l1, false), (VType::TIME, false), (l1, true)],
    ));
    let (d, _) = tb.build();
    let a = |v| V::I(1, false, v, 0);
    let r = run(
        d,
        vec![
            Box::new(|cx| {
                cx.monitor(svsim_mir::FuncId::new(0), InstId::new(0));
                None
            }),
            step_store(0, a(0)),
            step_delay(5),
            step_store(0, a(1)),
            step_store(0, a(0)),
            step_store(0, a(1)),
            step_delay(5),
            step_store(0, a(1)),
            step_delay(5),
        ],
        vec![vec![fstep_time(1), fstep_copy(2, 0)]],
        &[],
    );
    assert_eq!(r.stdout(), "0 a=0\n5 a=1\n");
}

/// `$strobeh` の書式の無い引数は 16 進 (§21.2.2)。合成関数の中の `$finish` (N-7) は表示しない。
#[test]
fn strobe_radix_and_finish_in_func() {
    let mut tb = Tb::default().sig(VType::int(8, false, true));
    let f = tb.format(spec_of(&[u8v(0)], FmtRadix::Hex));
    tb.funcs.push((
        SysTaskId::StrobeH,
        Some(f),
        vec![(VType::int(8, false, true), true)],
    ));
    tb.funcs.push((
        SysTaskId::Strobe,
        Some(f),
        vec![(VType::int(8, false, true), true)],
    ));
    let (d, _) = tb.build();
    let r = run(
        d,
        vec![
            step_store(0, u8v(0xab)),
            Box::new(|cx| {
                cx.strobe(svsim_mir::FuncId::new(0), InstId::new(0));
                cx.strobe(svsim_mir::FuncId::new(1), InstId::new(0));
                None
            }),
            step_delay(1),
            Box::new(|_| Some(Suspend::Done)),
        ],
        vec![
            vec![fstep_copy(0, 0)],
            vec![Box::new(|_, _, _| {
                Some(FuncOutcome::Finish { verbosity: 1 })
            })],
        ],
        &[],
    );
    assert_eq!(r.stdout(), "ab\n");
    assert_eq!(r.result.time, 0);
}

/// 書式 (`FormatSpec`) の無い表示系の呼び出しは RT0009 (検証器が拒否する MIR。M1-T23 で簡易表示を削除)。
#[test]
fn display_without_format_spec_is_error() {
    let (d, _) = Tb::default().build();
    let r = run(
        d,
        vec![step_task(SysTaskId::Display, None, vec![u8v(3)])],
        vec![],
        &[],
    );
    assert_eq!(r.result.exit_code, 3);
    assert!(matches!(
        r.result.reason,
        svsim_runtime::ExitReason::Error(ref e) if e.code().0 == "RT0009"
    ));
    assert_eq!(r.stdout(), "");
}

/// `$strobe` の合成関数の文字列・空・スコープの引数 (`SysArgSlot::Str`/`Empty`/`Scope`。M1-T23):
/// `$strobe("v=%0d %s|", v, "lit", , top)`。
#[test]
fn strobe_with_string_empty_and_scope_slots() {
    use svsim_mir::{FuncKind, StrRange, SysArgSlot};
    let mut tb = Tb::default().sig(VType::int(8, false, true));
    let f = tb.format(spec_of(
        &[V::S("v=%0d %s|"), u8v(0), V::S("lit"), V::E, u8v(0)],
        FmtRadix::Dec,
    ));
    tb.funcs.push((
        SysTaskId::Strobe,
        Some(f),
        vec![(VType::int(8, false, true), true)],
    ));
    let (mut d, names) = tb.build();
    let func = &mut d.funcs[svsim_mir::FuncId::new(0)];
    func.body.strs = b"v=%0d %s|lit".to_vec();
    let FuncKind::SysArgs { args, .. } = &mut func.kind else {
        panic!()
    };
    let v = args[0];
    *args = vec![
        SysArgSlot::Str(StrRange::new(0, 9)),
        v,
        SysArgSlot::Str(StrRange::new(9, 3)),
        SysArgSlot::Empty,
        SysArgSlot::Scope(ScopeRef::same(MirScopeId::new(0))),
    ];
    let r = run_named(
        d,
        vec![
            step_store(0, u8v(7)),
            Box::new(|cx| {
                cx.strobe(svsim_mir::FuncId::new(0), InstId::new(0));
                None
            }),
        ],
        vec![vec![fstep_copy(0, 0)]],
        &[],
        names,
    );
    assert_eq!(r.stdout(), "v=7 lit| top\n");
}

/// `%v` (§21.2.1.5): 値の引数は「4 値 + strong」(z は `HiZ`)、ベクタは MSB から空白区切り (暫定 V-80)、文字列
/// リテラルは §5.9 の整数。幅は空白を足す。
#[test]
fn strength_of_values() {
    let mut tb = Tb::default();
    let vals = vec![V::S("%v|%V|%4v|%-4v|"), u8v(5), u8v(0), V::S("A"), V::E];
    let f = tb.format(spec_of(&vals, FmtRadix::Dec));
    let (d, _) = tb.build();
    let r = run(
        d,
        vec![step_task(SysTaskId::Display, Some(f), vals)],
        vec![],
        &[],
    );
    assert_eq!(r.result.exit_code, 0);
    assert_eq!(
        r.stdout(),
        "St0 St0 St0 St0 St0 St1 St0 St1|St0 St0 St0 St0 St0 St0 St0 St0|\
         St0 St1 St0 St0 St0 St0 St0 St1| |\n"
    );
}

/// まだ実行しない変換指定 (`%u` 等) は実行時エラー (sema が先に `UN` にする)。
#[test]
fn unsupported_conversion_is_error() {
    let mut tb = Tb::default();
    let f = tb.format(spec_of(&[V::S("%u"), u8v(1)], FmtRadix::Dec));
    let (d, _) = tb.build();
    let r = run(
        d,
        vec![step_task(
            SysTaskId::Display,
            Some(f),
            vec![V::S("%u"), u8v(1)],
        )],
        vec![],
        &[],
    );
    assert_eq!(r.result.exit_code, 3);
    assert_eq!(r.stdout(), "");
}
