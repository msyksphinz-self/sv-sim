//! システムタスク・関数 (M1-T16): `$finish`/`$stop` (§20.2、TC54)、時間 (§20.3、§20.4、TC70)、
//! `$random` (§20.15.1、Annex N、TC71)、`$readmemh`/`$readmemb` (§21.4、TC72)、plusargs (§21.6)、
//! `$swrite`/`$sformat` (§21.3.3)、変換 (§11.7、§20.5、§20.8.1)、VCS 固有タスクの no-op。

#[path = "systask_harness.rs"]
mod harness;

use std::cell::RefCell;
use std::rc::Rc;

use harness::*;
use svsim_common::Idx;
use svsim_common::diag::Severity;
use svsim_logic::fmt::FmtRadix;
use svsim_mir::{InstId, MirScopeId, SignalId, SysFuncId, SysTaskId, TimeExp, VType};
use svsim_runtime::systask::codes;
use svsim_runtime::{ExitReason, RtCtx, SysArgValue, SysOutcome, ValueMut};

type Log = Rc<RefCell<Vec<String>>>;

fn log() -> Log {
    Rc::new(RefCell::new(Vec::new()))
}

fn i32v(v: i64) -> V {
    V::I(32, true, (v as u64) & 0xffff_ffff, 0)
}

fn s32(w: &[u64]) -> i64 {
    i64::from(w[0] as u32 as i32)
}

/// `sys_func` を呼んで結果のワード列を返す。
fn func(cx: &mut RtCtx<'_>, id: SysFuncId, ty: VType, vals: &[V]) -> Vec<u64> {
    let mut w = vec![0u64; ty.storage_words() as usize];
    with_args(vals, |a| {
        cx.sys_func(id, InstId::new(0), a, &mut [], ValueMut::new(ty, &mut w))
            .unwrap()
    });
    w
}

// ---------------------------------------------------------------------------------------------
// $finish / $stop (§20.2)
// ---------------------------------------------------------------------------------------------

/// `$finish(n)`: 0 は何も表示しない、1 (既定) と 2 は sv-sim 形式の 1 行 (test-plan E-29)。
#[test]
fn finish_verbosity() {
    for (args, want) in [
        (vec![], "$finish called at 2 (?)\n"),
        (vec![i32v(0)], ""),
        (vec![i32v(1)], "$finish called at 2 (?)\n"),
        (vec![i32v(2)], "$finish called at 2 (?)\n"),
    ] {
        let mut tb = Tb::default();
        let f = tb.format(spec_of(&[V::S("after")], FmtRadix::Dec));
        let (d, _) = tb.build();
        let n = args.len();
        let r = run(
            d,
            vec![
                step_delay(2),
                step_task(SysTaskId::Finish, None, args),
                step_task(SysTaskId::Display, Some(f), vec![V::S("after")]),
            ],
            vec![],
            &[],
        );
        assert_eq!(r.stdout(), want, "{n}");
        assert!(matches!(r.result.reason, ExitReason::Finish { .. }));
        assert_eq!((r.result.time, r.result.exit_code), (2, 0));
    }
}

/// `$finish`/`$stop` の位置はソースの表があれば `<file>:<line>` (§20.2、M1-T23)。
#[test]
fn finish_location_with_source_map() {
    use svsim_common::source::{FileOrigin, SourceMap, Span};
    let mut sm = SourceMap::new();
    let file = sm.add_file(
        FileOrigin::Virtual {
            name: "tb.v".into(),
        },
        b"module top;\ninitial begin\n  #2 $finish;\nend\nendmodule\n".to_vec(),
    );
    let (mut d, _) = Tb::default().build();
    d.debug.spans.insert(loc(), Span::new(file, 29, 36));
    let r = run_full(
        d,
        vec![step_delay(2), step_task(SysTaskId::Finish, None, vec![])],
        vec![],
        &[],
        None,
        Some(sm),
    );
    assert_eq!(r.stdout(), "$finish called at 2 (tb.v:3)\n");
    // ソースの表が無ければ仮の表示。
    let (mut d, _) = Tb::default().build();
    d.debug.spans.insert(loc(), Span::new(file, 29, 36));
    let r = run(
        d,
        vec![step_task(SysTaskId::Stop, None, vec![])],
        vec![],
        &[],
    );
    assert_eq!(r.stdout(), "$stop called at 0 (file#0@29)\n");
}

/// `$stop`: バッチでは停止の旨を表示して終了コード 0 [要VCS確認 V-24]。
#[test]
fn stop_in_batch() {
    let (d, _) = Tb::default().build();
    let r = run(
        d,
        vec![step_delay(3), step_task(SysTaskId::Stop, None, vec![])],
        vec![],
        &[],
    );
    assert_eq!(r.stdout(), "$stop called at 3 (?)\n");
    assert_eq!((r.result.reason, r.result.exit_code), (ExitReason::Stop, 0));
}

// ---------------------------------------------------------------------------------------------
// 時間 (§20.3、§20.4)
// ---------------------------------------------------------------------------------------------

/// `timescale 1ns/100ps` で時刻 1.6ns: `$time` = 2、`$stime` = 2、`$realtime` = 1.6 [要VCS確認 V-32]。
#[test]
fn time_functions_use_module_unit() {
    let (d, _) = Tb::default().timescale(TimeExp::NS, TimeExp(-10)).build();
    let l = log();
    let l2 = l.clone();
    let r = run(
        d,
        vec![
            step_delay(16),
            Box::new(move |cx| {
                let t = func(cx, SysFuncId::Time, VType::TIME, &[]);
                let st = func(cx, SysFuncId::STime, VType::int(32, false, true), &[]);
                let rt = func(cx, SysFuncId::RealTime, VType::Real, &[]);
                l2.borrow_mut()
                    .push(format!("{:?} {:?} {}", t, st, f64::from_bits(rt[0])));
                None
            }),
        ],
        vec![],
        &[],
    );
    assert_eq!(r.result.exit_code, 0);
    assert_eq!(*l.borrow(), vec!["[2, 0] [2, 0] 1.6".to_string()]);
}

fn printtimescale_steps() -> Vec<Step> {
    vec![
        step_task(SysTaskId::PrintTimescale, None, vec![]),
        Box::new(|cx| {
            cx.sys_task(
                SysTaskId::PrintTimescale,
                InstId::new(0),
                MirScopeId::new(0),
                loc(),
                None,
                &[SysArgValue::Scope {
                    inst: InstId::new(0),
                    scope: MirScopeId::new(0),
                }],
                &mut [],
            );
            None
        }),
    ]
}

/// `$printtimescale` (§20.4.1)。書式は `Time scale of (<名前>) is <単位> / <精度>` (暫定。TC70 で記録)。
/// 名前の表を与えれば名前 (M1-T23)、与えなければ `sym#<番号>`。スコープの引数はインスタンス付きなので
/// (M1-T24)、引数ありでもインスタンスの階層名を出す。
#[test]
fn printtimescale_output() {
    let (d, names) = Tb::default().timescale(TimeExp(-8), TimeExp::PS).build();
    let top = names.get("top").unwrap().as_u32();
    let r = run(d, printtimescale_steps(), vec![], &[]);
    assert_eq!(
        r.stdout(),
        format!(
            "Time scale of (sym#{top}) is 10ns / 1ps\nTime scale of (sym#{top}) is 10ns / 1ps\n"
        )
    );
    let (d, names) = Tb::default().timescale(TimeExp(-8), TimeExp::PS).build();
    let r = run_named(d, printtimescale_steps(), vec![], &[], names);
    assert_eq!(
        r.stdout(),
        "Time scale of (top) is 10ns / 1ps\nTime scale of (top) is 10ns / 1ps\n"
    );
}

/// `$timeformat` の単位が範囲外なら警告して無視する (§20.4.2)。
#[test]
fn timeformat_bad_units_warns() {
    let mut tb = Tb::default();
    let f = tb.format(spec_of(
        &[V::S("[%t]"), V::I(64, false, 0, 0)],
        FmtRadix::Dec,
    ));
    let (d, _) = tb.build();
    let r = run(
        d,
        vec![
            step_task(SysTaskId::TimeFormat, None, vec![i32v(5)]),
            step_task(
                SysTaskId::Display,
                Some(f),
                vec![V::S("[%t]"), V::I(64, false, 7, 0)],
            ),
        ],
        vec![],
        &[],
    );
    assert_eq!(r.stdout(), "[                   7]\n");
    let d = r.out.diags();
    assert_eq!(d.len(), 1);
    assert_eq!(
        (d[0].code, d[0].severity),
        (codes::RT0106, Severity::Warning)
    );
}

// ---------------------------------------------------------------------------------------------
// $random (§20.15.1、Annex N)
// ---------------------------------------------------------------------------------------------

/// seed なしの `$random` は内部の seed (初期値 0) を使う。系列は決定的 [要VCS確認 V-21]。
#[test]
fn random_without_seed_is_deterministic() {
    let get = || {
        let (d, _) = Tb::default().build();
        let l = log();
        let l2 = l.clone();
        run(
            d,
            vec![Box::new(move |cx| {
                for _ in 0..3 {
                    let w = func(cx, SysFuncId::Random, VType::INTEGER, &[]);
                    l2.borrow_mut().push(s32(&w).to_string());
                }
                None
            })],
            vec![],
            &[],
        );
        l.borrow().clone()
    };
    let a = get();
    assert_eq!(a, vec!["303379748", "-1064739199", "-2071669239"]);
    assert_eq!(get(), a);
}

/// seed なしの `$random` の内部の seed はスナップショットで復元される (TC71 (3)、TC64)。
#[test]
fn random_seed_is_in_snapshot() {
    let (d, _) = Tb::default().build();
    let l = log();
    let step = |l: Log| -> Step {
        Box::new(move |cx| {
            let w = func(cx, SysFuncId::Random, VType::INTEGER, &[]);
            l.borrow_mut().push(s32(&w).to_string());
            None
        })
    };
    let out = svsim_runtime::MemorySink::new();
    let mut sim = svsim_runtime::Simulation::new(
        std::sync::Arc::new(d),
        Steps {
            proc: vec![step(l.clone()), step_delay(1), step(l.clone())],
            funcs: vec![],
        },
        svsim_runtime::SimOptions::default(),
        Box::new(out),
    );
    sim.run_until(0);
    let snap = sim.snapshot();
    sim.run();
    sim.restore(&snap);
    sim.run();
    let v = l.borrow().clone();
    assert_eq!(v.len(), 3);
    assert_eq!(v[1], v[2]);
    assert_eq!(v[0], "303379748");
}

/// `$random(seed)` (seed は inout。§20.15.1): seed は書き戻しの引数 (M1-T23)。
/// 期待値は設計集 random_seed の Icarus の期待出力 [要VCS確認 V-21]。
#[test]
fn random_with_seed_updates_seed() {
    let (d, _) = Tb::default().build();
    let l = log();
    let l2 = l.clone();
    run(
        d,
        vec![Box::new(move |cx| {
            let mut seed = vec![0u64, 0];
            for _ in 0..3 {
                let (r, wrote, out) = func_out(
                    cx,
                    SysFuncId::Random,
                    VType::INTEGER,
                    &[V::E],
                    0,
                    VType::INTEGER,
                    &seed,
                );
                assert!(wrote);
                seed = out;
                l2.borrow_mut().push(format!("{} {}", s32(&r), s32(&seed)));
            }
            // seed の位置が書き戻しの引数でなければ RT0009。
            let mut r = vec![0u64; 2];
            let e = with_args(&[i32v(1)], |a| {
                cx.sys_func(
                    SysFuncId::Random,
                    InstId::new(0),
                    a,
                    &mut [],
                    ValueMut::new(VType::INTEGER, &mut r),
                )
            })
            .unwrap_err();
            l2.borrow_mut().push(e.code().0.to_string());
            None
        })],
        vec![],
        &[],
    );
    assert_eq!(
        *l.borrow(),
        vec![
            "303379748 -1844104698",
            "-1064739199 1082744015",
            "-2071669239 75814084",
            "RT0009",
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// plusargs (§21.6)
// ---------------------------------------------------------------------------------------------

/// `+foo +bar=5`: `$test$plusargs("foo")` → 1、`("baz")` → 0、`$value$plusargs("bar=%d", v)` → 1 で v = 5、
/// `%h`/`%s` も、無いときは 0 で v は変えない (test-plan TC63 の plusargs の行)。
#[test]
fn plusargs_test_and_value() {
    let (d, _) = Tb::default().build();
    let l = log();
    let l2 = l.clone();
    run(
        d,
        vec![Box::new(move |cx| {
            for name in ["foo", "baz", "ba"] {
                let w = func(cx, SysFuncId::TestPlusargs, VType::INTEGER, &[V::S(name)]);
                l2.borrow_mut().push(format!("test {name} {}", w[0]));
            }
            for (f, ty) in [
                ("bar=%d", VType::INTEGER),
                ("hx=%h", VType::INTEGER),
                ("name=%s", VType::int(32, false, true)),
                ("r=%f", VType::Real),
                ("nope=%d", VType::INTEGER),
            ] {
                let cur = vec![7u64; ty.storage_words() as usize];
                let (r, wrote, out) = func_out(
                    cx,
                    SysFuncId::ValuePlusargs,
                    VType::INTEGER,
                    &[V::S(f), V::E],
                    1,
                    ty,
                    &cur,
                );
                l2.borrow_mut()
                    .push(format!("value {f} {} {wrote} {:x?}", r[0], out));
            }
            None
        })],
        vec![],
        &["foo", "bar=5", "hx=ff", "name=ab", "r=2.5"],
    );
    assert_eq!(
        *l.borrow(),
        vec![
            "test foo 1",
            "test baz 0",
            "test ba 1",
            "value bar=%d 1 true [5, 0]",
            "value hx=%h 1 true [ff, 0]",
            "value name=%s 1 true [6162, 0]",
            "value r=%f 1 true [4004000000000000]",
            "value nope=%d 0 false [7, 7]",
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// $swrite / $sformat (§21.3.3)
// ---------------------------------------------------------------------------------------------

/// 結果の文字列 (ワード列から、先頭の 0 のバイトを除く)。
fn text_of(w: &[u64], width: u32) -> String {
    let n = (width / 8) as usize;
    let mut b = Vec::new();
    for i in (0..n).rev() {
        b.push((w[i / 8] >> ((i % 8) * 8)) as u8);
    }
    let s: Vec<u8> = b.into_iter().skip_while(|&c| c == 0).collect();
    String::from_utf8(s).unwrap()
}

/// 設計集 sformat_swrite の行 (`%5o` 以外は Icarus の期待出力と同じ値)。
#[test]
fn swrite_and_sformat() {
    let mut tb = Tb::default();
    let v = V::I(8, false, 0xa5, 0);
    let f1 = tb.format(spec_of(
        &[V::S("v=%h, d=%04d"), v.clone(), v.clone()],
        FmtRadix::Dec,
    ));
    let f2 = tb.format(spec_of(
        &[V::S("o%5o"), V::I(12, false, 0o7654, 0)],
        FmtRadix::Oct,
    ));
    let f3 = tb.format(spec_of(
        &[V::S("%s%s"), V::S("abc"), V::S("defghijkl")],
        FmtRadix::Dec,
    ));
    let (d, _) = tb.build();
    let l = log();
    let l2 = l.clone();
    let call =
        move |cx: &mut RtCtx<'_>, id: SysTaskId, fmt: Option<u32>, vals: &[V], width: u32| {
            let ty = VType::int(width, false, true);
            let cur = vec![0u64; ty.storage_words() as usize];
            let (r, wrote, out) = task_out(cx, id, fmt, vals, 0, ty, &cur);
            assert_eq!(r, SysOutcome::Continue);
            assert!(wrote);
            text_of(&out, width)
        };
    run(
        d,
        vec![Box::new(move |cx| {
            let lv = V::E; // 出力先 (値は使わない)
            let p = |s: String| l2.borrow_mut().push(s);
            p(call(
                cx,
                SysTaskId::SFormat,
                Some(f1),
                &[lv.clone(), V::S("v=%h, d=%04d"), v.clone(), v.clone()],
                96,
            ));
            // 実行時の書式の誤り: 警告して出力先を変えない (書き戻さない)。
            let bad = b"%q";
            let mut out = vec![0u64; 2];
            let bw = [
                u64::from_be_bytes([0, 0, 0, 0, 0, bad[0], bad[1], 0]) >> 8,
                0,
            ];
            let a = [
                SysArgValue::Out(0),
                SysArgValue::Value(svsim_runtime::ValueRef::new(
                    VType::int(16, false, true),
                    &bw,
                )),
            ];
            let mut outs = [svsim_runtime::SysOut::new(ValueMut::new(
                VType::int(32, false, true),
                &mut out,
            ))];
            let r = cx.sys_task(
                SysTaskId::SFormat,
                InstId::new(0),
                MirScopeId::new(0),
                loc(),
                None,
                &a,
                &mut outs,
            );
            assert_eq!((r, outs[0].written), (SysOutcome::Continue, false));
            p(call(
                cx,
                SysTaskId::SWriteO,
                Some(f2),
                &[lv.clone(), V::S("o%5o"), V::I(12, false, 0o7654, 0)],
                48,
            ));
            p(call(
                cx,
                SysTaskId::SWrite,
                Some(f3),
                &[lv.clone(), V::S("%s%s"), V::S("abc"), V::S("defghijkl")],
                96,
            ));
            // 書式を変数に入れる (実行時に解析する。§21.3.3: 第 2 引数だけが書式)。
            let words = {
                let mut w = vec![0u64; 4];
                for (k, &c) in b"i=%02d sq=%04d".iter().rev().enumerate() {
                    w[k / 8] |= u64::from(c) << (8 * (k % 8));
                }
                w
            };
            let ty = VType::int(112, false, true);
            let mut out = vec![0u64; 4];
            let args_words = [V::I(32, true, 3, 0).words(), V::I(32, true, 9, 0).words()];
            let a = [
                SysArgValue::Out(0),
                SysArgValue::Value(svsim_runtime::ValueRef::new(ty, &words)),
                SysArgValue::Value(svsim_runtime::ValueRef::new(VType::INTEGER, &args_words[0])),
                SysArgValue::Value(svsim_runtime::ValueRef::new(VType::INTEGER, &args_words[1])),
            ];
            let mut outs = [svsim_runtime::SysOut::new(ValueMut::new(
                VType::int(96, false, true),
                &mut out,
            ))];
            let r = cx.sys_task(
                SysTaskId::SFormat,
                InstId::new(0),
                MirScopeId::new(0),
                loc(),
                None,
                &a,
                &mut outs,
            );
            assert_eq!(r, SysOutcome::Continue);
            p(text_of(&out, 96));
            // 出力先が狭ければ先頭の文字を切り詰める (§21.3.3、§11.10.1)。
            p(call(
                cx,
                SysTaskId::SFormat,
                Some(f1),
                &[lv.clone(), V::S("v=%h, d=%04d"), v.clone(), v.clone()],
                32,
            ));
            // 出力先が書き戻しの引数でなければ RT0009。
            match task(
                cx,
                SysTaskId::SWrite,
                Some(f3),
                &[lv, V::S("%s%s"), V::S("a"), V::S("b")],
            ) {
                SysOutcome::Error(e) => p(e.code().0.to_string()),
                o => p(format!("{o:?}")),
            }
            None
        })],
        vec![],
        &[],
    );
    assert_eq!(
        *l.borrow(),
        vec![
            "v=a5, d=0165",
            // M0 §3.9 規則 5: `%5o` は 0 で埋める (Icarus は空白で `o 7654`。M1-T16 の報告の懸念事項)。
            "o07654",
            "abcdefghijkl",
            "i=03 sq=0009",
            "0165",
            "RT0009",
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// 変換・数学 (§11.7、§20.5、§20.8.1)
// ---------------------------------------------------------------------------------------------

#[test]
fn conversion_functions() {
    let (d, _) = Tb::default().build();
    let l = log();
    let l2 = l.clone();
    run(
        d,
        vec![Box::new(move |cx| {
            let p = |s: String| l2.borrow_mut().push(s);
            let w = func(cx, SysFuncId::RToI, VType::INTEGER, &[V::R(2.9)]);
            p(format!("rtoi {}", s32(&w)));
            let w = func(cx, SysFuncId::RToI, VType::INTEGER, &[V::R(-2.9)]);
            p(format!("rtoi {}", s32(&w)));
            let w = func(cx, SysFuncId::IToR, VType::Real, &[i32v(-3)]);
            p(format!("itor {}", f64::from_bits(w[0])));
            let w = func(
                cx,
                SysFuncId::RealToBits,
                VType::int(64, false, false),
                &[V::R(1.5)],
            );
            p(format!("realtobits {:x}", w[0]));
            let w = func(
                cx,
                SysFuncId::BitsToReal,
                VType::Real,
                &[V::B(64, false, 1.5f64.to_bits())],
            );
            p(format!("bitstoreal {}", f64::from_bits(w[0])));
            let w = func(
                cx,
                SysFuncId::Clog2,
                VType::INTEGER,
                &[V::I(8, false, 5, 0)],
            );
            p(format!("clog2 {:?}", w));
            let w = func(
                cx,
                SysFuncId::Clog2,
                VType::INTEGER,
                &[V::I(8, false, 1, 1)],
            );
            p(format!("clog2x {:x?}", w));
            let w = func(
                cx,
                SysFuncId::Signed,
                VType::int(8, true, true),
                &[V::I(8, false, 0xfb, 0)],
            );
            p(format!("signed {:x?}", w));
            None
        })],
        vec![],
        &[],
    );
    assert_eq!(
        *l.borrow(),
        vec![
            "rtoi 2",
            "rtoi -2",
            "itor -3",
            "realtobits 3ff8000000000000",
            "bitstoreal 1.5",
            "clog2 [3, 0]",
            "clog2x [ffffffff, ffffffff]",
            "signed [fb, 0]",
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// $readmemh / $readmemb (§21.4)
// ---------------------------------------------------------------------------------------------

/// テスト用のファイルを書いてパスを返す。
fn tmpfile(name: &str, text: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("systask_readmem");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p.to_string_lossy().into_owned()
}

/// メモリ `reg [7:0] m [0:7]` (信号 0) に `$readmemh`/`$readmemb` を実行した結果。
fn readmem(id: SysTaskId, file: &str, range: &[i64]) -> Run {
    let (d, _) = Tb::default().mem(VType::int(8, false, true), 0, 7).build();
    let file = file.to_string();
    let mut vals = vec![V::S(Box::leak(file.into_boxed_str())), V::E];
    vals.extend(range.iter().map(|&v| i32v(v)));
    run(
        d,
        vec![Box::new(move |cx| {
            let r = with_args(&vals, |a| {
                let mut a = a.to_vec();
                a[1] = SysArgValue::Mem(SignalId::new(0));
                cx.sys_task(
                    id,
                    InstId::new(0),
                    MirScopeId::new(0),
                    loc(),
                    None,
                    &a,
                    &mut [],
                )
            });
            assert_eq!(r, SysOutcome::Continue);
            None
        })],
        vec![],
        &[],
    )
}

/// 要素の表示 (`0a`、`xx` 等。4 値の 8 ビット)。
fn elems(r: &Run) -> Vec<String> {
    (0..8)
        .map(|i| {
            let w = r.elem(0, i);
            let mut s = String::new();
            for nib in [1, 0] {
                let a = (w[0] >> (4 * nib)) & 0xf;
                let b = (w[1] >> (4 * nib)) & 0xf;
                s.push(match (a, b) {
                    (_, 0) => char::from_digit(a as u32, 16).unwrap(),
                    (0xf, 0xf) => 'x',
                    (0, 0xf) => 'z',
                    _ => '?',
                });
            }
            s
        })
        .collect()
}

/// 注釈・`@アドレス`・`_` (test-plan TC72 の 1 行目)。書かれていない要素は X のまま。
#[test]
fn readmemh_basic() {
    let f = tmpfile("basic.hex", "// c\n0a 0B\n/* c */ @4 ff\n1_0\n");
    let r = readmem(SysTaskId::ReadMemH, &f, &[]);
    assert_eq!(
        elems(&r),
        vec!["0a", "0b", "xx", "xx", "ff", "10", "xx", "xx"]
    );
    assert!(r.out.diags().is_empty());
}

/// x/z の数字: `x z 1x` → `xx`、`zz`、`1x` [要VCS確認 V-35]。`$readmemb` の `1010_0101` → `a5`。
#[test]
fn readmem_xz_and_binary() {
    let f = tmpfile("xz.hex", "x z 1x\n");
    let r = readmem(SysTaskId::ReadMemH, &f, &[]);
    assert_eq!(&elems(&r)[..3], &["xx", "zz", "1x"]);
    let f = tmpfile("b.bin", "1010_0101\n");
    let r = readmem(SysTaskId::ReadMemB, &f, &[]);
    assert_eq!(elems(&r)[0], "a5");
}

/// 開始・終了アドレス: 2〜5 だけ。開始 > 終了なら添字を減らしながら読む (§21.4)。
#[test]
fn readmem_range() {
    let f = tmpfile("r4.hex", "01 02 03 04\n");
    let r = readmem(SysTaskId::ReadMemH, &f, &[2, 5]);
    assert_eq!(
        elems(&r),
        vec!["xx", "xx", "01", "02", "03", "04", "xx", "xx"]
    );
    assert!(r.out.diags().is_empty());
    let r = readmem(SysTaskId::ReadMemH, &f, &[5, 2]);
    assert_eq!(
        elems(&r),
        vec!["xx", "xx", "04", "03", "02", "01", "xx", "xx"]
    );
    // 開始だけ: そこから上へ。
    let r = readmem(SysTaskId::ReadMemH, &f, &[6]);
    assert_eq!(&elems(&r)[5..], &["xx", "01", "02"]);
    assert_eq!(r.out.diags()[0].code, codes::RT0103);
}

/// データが範囲より少ない: 足りない要素は不変 + 警告 [要VCS確認 V-35]。
#[test]
fn readmem_fewer_words_warns() {
    let f = tmpfile("r2.hex", "01 02\n");
    let r = readmem(SysTaskId::ReadMemH, &f, &[2, 5]);
    assert_eq!(&elems(&r)[2..6], &["01", "02", "xx", "xx"]);
    let d = r.out.diags();
    assert_eq!(d.len(), 1);
    assert_eq!(
        (d[0].code, d[0].severity),
        (codes::RT0104, Severity::Warning)
    );
}

/// アドレスが範囲外 (`@100`): 警告して無視 [要VCS確認 V-35]。
#[test]
fn readmem_address_out_of_range() {
    let f = tmpfile("oor.hex", "01\n@100 02 03\n@7 04\n");
    let r = readmem(SysTaskId::ReadMemH, &f, &[]);
    assert_eq!(
        elems(&r),
        vec!["01", "xx", "xx", "xx", "xx", "xx", "xx", "04"]
    );
    let d = r.out.diags();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].code, codes::RT0103);
}

/// ファイルが無い: 警告を出し、メモリは変更しない。シミュレーションは続き終了コード 0 (Q-8 決定)。
/// ファイルの書式の誤りも警告してメモリを変えない。
#[test]
fn readmem_missing_or_bad_file() {
    let r = readmem(
        SysTaskId::ReadMemH,
        "/nonexistent/sv-sim/systask/none.hex",
        &[],
    );
    assert_eq!(elems(&r), vec!["xx"; 8]);
    let d = r.out.diags();
    assert_eq!(d.len(), 1);
    assert_eq!(
        (d[0].code, d[0].severity),
        (codes::RT0101, Severity::Warning)
    );
    assert_eq!(r.result.exit_code, 0);
    let f = tmpfile("bad.hex", "01 02\n0g\n");
    let r = readmem(SysTaskId::ReadMemH, &f, &[]);
    assert_eq!(elems(&r), vec!["xx"; 8]);
    assert_eq!(r.out.diags()[0].code, codes::RT0102);
    assert!(r.out.diags()[0].message.contains("line 2"));
}

/// メモリの位置が `SysArgValue::Mem` でなければ RT0009 (MIR の検証器が拒否するもの)。
#[test]
fn readmem_without_memory_argument_is_error() {
    let (d, _) = Tb::default().build();
    let r = run(
        d,
        vec![step_task(
            SysTaskId::ReadMemH,
            None,
            vec![V::S("f.hex"), V::E],
        )],
        vec![],
        &[],
    );
    assert_eq!(r.result.exit_code, 3);
    assert!(matches!(r.result.reason, ExitReason::Error(ref e) if e.code().0 == "RT0009"));
}

/// 極端な開始・終了アドレス (i64 の両端、32 ビットを超える値): 溢れずに警告して戻る (m-4)。
#[test]
fn readmem_extreme_addresses() {
    let f = tmpfile("ext.hex", "01 02\n");
    for range in [
        vec![i64::MAX],
        vec![i64::MIN],
        vec![i64::MIN, i64::MAX],
        vec![i64::MAX, i64::MIN],
        vec![1 << 40, 1 << 41],
    ] {
        let (d, _) = Tb::default().mem(VType::int(8, false, true), 0, 7).build();
        let f2 = f.clone();
        let r = run(
            d,
            vec![Box::new(move |cx| {
                // 64 ビットの開始・終了 (i32v では入らないので 64 ビット符号付き)。
                let vals: Vec<V> = std::iter::once(V::S(Box::leak(f2.clone().into_boxed_str())))
                    .chain(std::iter::once(V::E))
                    .chain(range.iter().map(|&v| V::I(64, true, v as u64, 0)))
                    .collect();
                let r = with_args(&vals, |a| {
                    let mut a = a.to_vec();
                    a[1] = SysArgValue::Mem(SignalId::new(0));
                    cx.sys_task(
                        SysTaskId::ReadMemH,
                        InstId::new(0),
                        MirScopeId::new(0),
                        loc(),
                        None,
                        &a,
                        &mut [],
                    )
                });
                assert_eq!(r, SysOutcome::Continue);
                None
            })],
            vec![],
            &[],
        );
        assert_eq!(r.result.exit_code, 0);
        assert_eq!(r.out.diags()[0].code, codes::RT0103);
    }
    // [MIN:MAX] は配列全体を含む: 0 から読む (範囲の警告は出る)。
}

/// §21.4: タスクとファイルの両方にアドレスがあり、ファイルの `@addr` がタスクの範囲の外ならエラーを出して
/// ロードを打ち切る (それまでに書いた要素は残す。m-5、[要VCS確認 V-35])。
#[test]
fn readmem_file_address_outside_task_range() {
    let f = tmpfile("tr.hex", "@2 01 02\n@6 03\n@3 04\n");
    let r = readmem(SysTaskId::ReadMemH, &f, &[2, 4]);
    assert_eq!(
        elems(&r),
        vec!["xx", "xx", "01", "02", "xx", "xx", "xx", "xx"]
    );
    let d = r.out.diags();
    assert_eq!(d.len(), 1);
    assert_eq!((d[0].code, d[0].severity), (codes::RT0103, Severity::Error));
    assert_eq!(r.result.exit_code, 0);
    // タスクにアドレスが無ければ従来どおり (範囲外は警告して無視)。
    let r = readmem(SysTaskId::ReadMemH, &f, &[]);
    assert_eq!(
        elems(&r),
        vec!["xx", "xx", "01", "04", "xx", "xx", "03", "xx"]
    );
    assert!(r.out.diags().is_empty());
}

// ---------------------------------------------------------------------------------------------
// no-op・未対応
// ---------------------------------------------------------------------------------------------

/// VCS/Verdi 固有のタスクは no-op で、タスクごとに初回だけ注記を出す (PLAN §10.4)。
/// VCD のタスク (`$dumpvars`/`$dumpfile`) は書き出し先 (`VcdOpener`) が無ければ何も書かず、診断も出さない
/// (中身と出力のテストは `tests/vcd_output.rs`。M1-T17)。
#[test]
fn vendor_tasks_are_noops() {
    let (d, _) = Tb::default().build();
    let r = run(
        d,
        vec![
            step_task(SysTaskId::FsdbDumpvars, None, vec![i32v(0)]),
            step_task(SysTaskId::FsdbDumpvars, None, vec![]),
            step_task(SysTaskId::VcdPlusOn, None, vec![]),
            step_task(SysTaskId::DumpVars, None, vec![]),
            step_task(SysTaskId::DumpFile, None, vec![V::S("a.vcd")]),
        ],
        vec![],
        &[],
    );
    assert_eq!(r.result.exit_code, 0);
    let d = r.out.diags();
    assert_eq!(d.len(), 2);
    assert!(
        d.iter()
            .all(|x| x.code == codes::RT0105 && x.severity == Severity::Note)
    );
    assert!(d[0].message.contains("$fsdbDumpvars"));
    assert!(d[1].message.contains("$vcdpluson"));
    assert_eq!(r.stdout(), "");
}

/// M1 で未対応のタスク (`$fdisplay` 等。sema が先に `UN` にする) は実行時エラー UN5001。
#[test]
fn unsupported_task_is_error() {
    let (d, _) = Tb::default().build();
    let r = run(
        d,
        vec![step_task(SysTaskId::FClose, None, vec![i32v(1)])],
        vec![],
        &[],
    );
    assert_eq!(r.result.exit_code, 3);
    assert!(matches!(r.result.reason, ExitReason::Error(ref e) if e.code().0 == "UN5001"));
}
