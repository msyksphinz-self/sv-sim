//! システムタスク・関数の引数の受け渡し (M1-T23): MIR (`SysArg`) → interp → runtime の経路。
//!
//! 書き戻しの引数 (`$swrite`/`$sformat` の出力先 §21.3.3、`$random(seed)` の seed §20.15.1、
//! `$value$plusargs` の変数 §21.6)、メモリの引数 (`$readmemh` §21.4)、文字列・空・スコープの引数、
//! `%m` の階層名 (§21.2.1.6)、`$finish` の位置 (§20.2)、システム関数の結果の部分選択・一時値への書き込み。
//! 設計はすべて検証器を通す (`DesignB::build`)。

mod exec_common;

use exec_common::*;
use svsim_common::Idx;
use svsim_logic::LogicVec;
use svsim_logic::fmt::FmtRadix;
use svsim_mir::*;
use svsim_runtime::{ExitReason, SimOptions};

const L8: VType = VType::int(8, false, true);

fn bb(i: usize) -> BlockId {
    BlockId::new(i)
}

fn sig(s: LocalSigId) -> Operand {
    Operand::Sig(SigPlace::whole(s))
}

fn out_sig(s: LocalSigId) -> SysArg {
    SysArg::Out(Place::Sig(SigPlace::whole(s)))
}

/// 文字列 (最後の文字が LSB) の定数 (幅 = 8 × 文字数、4 値)。
fn str_const(d: &mut DesignB, s: &[u8]) -> Operand {
    let w = 8 * s.len() as u32;
    let mut v = LogicVec::zero(w);
    for (k, &c) in s.iter().rev().enumerate() {
        for i in 0..8 {
            let b = if (c >> i) & 1 == 1 {
                svsim_logic::Logic::L1
            } else {
                svsim_logic::Logic::L0
            };
            v.set_bit(8 * k as u32 + i, b);
        }
    }
    d.cl(&v, false)
}

/// `$display(fmt, args…)` を足す (書式は `fmt` の文字列リテラル + 値の引数)。
fn display(d: &mut DesignB, b: &mut BodyB, blk: BlockId, fmt: &[u8], vals: &[Operand]) {
    let mut fa = vec![FmtArg::Literal(fmt)];
    fa.extend(vals.iter().map(|_| FmtArg::Value));
    let f = d.format(&fa, FmtRadix::Dec);
    let mut a = vec![b.str_arg(fmt)];
    a.extend(vals.iter().map(|&v| SysArg::Val(v)));
    b.sys_task(blk, SysTaskId::Display, Some(f), &a);
}

/// `$random(seed)` の系列 (§20.15.1、Annex N): seed は書き戻しの引数で、呼ぶたびに更新される。
/// 期待値は設計集 `tests/designs/random_seed` の Icarus の期待出力の先頭 10 行 [要VCS確認 V-21]。
#[test]
fn random_seed_sequence_matches_design_set() {
    let mut d = DesignB::new();
    let seed = d.sig(VType::INTEGER);
    let r = d.sig(VType::INTEGER);
    let mut b = BodyB::new();
    for (s0, label, show_seed) in [(0u64, "seed0", true), (1, "seed1", false)] {
        let c = d.c(VType::INTEGER, s0);
        b.store(bb(0), SigPlace::whole(seed), c);
        for k in 0..5 {
            b.sys_func(
                bb(0),
                SysFuncId::Random,
                Place::Sig(SigPlace::whole(r)),
                &[out_sig(seed)],
            );
            let kc = d.c(VType::INTEGER, k);
            if show_seed {
                let f = format!("{label} #%0d r=%0d seed=%0d");
                display(
                    &mut d,
                    &mut b,
                    bb(0),
                    f.as_bytes(),
                    &[kc, sig(r), sig(seed)],
                );
            } else {
                let f = format!("{label} #%0d r=%0d");
                display(&mut d, &mut b, bb(0), f.as_bytes(), &[kc, sig(r)]);
            }
        }
    }
    d.initial(b);
    let run = run(d.build());
    let expected = include_str!("../../../tests/designs/random_seed/expected.icarus.txt");
    let want: Vec<&str> = expected.lines().take(10).collect();
    let got = run.out.stdout_string();
    assert_eq!(got.lines().collect::<Vec<_>>(), want);
}

/// `$swrite`/`$sformat` (§21.3.3): 出力先 (書き戻しの引数) に文字列を書く。書式が変数の `$sformat` は
/// 実行時に解析する。出力先が部分選択・一時値でもよい。
#[test]
fn swrite_and_sformat_write_output() {
    let mut d = DesignB::new();
    let a = d.sig(L8);
    let out = d.sig(VType::int(96, false, true));
    let out2 = d.sig(VType::int(64, false, true));
    let fmtv = d.sig(VType::int(56, false, true));
    let out3 = d.sig(VType::int(32, false, true));
    let out4 = d.sig(VType::int(32, false, false));
    let c_a5 = d.c(L8, 0xa5);
    let c_fmt = str_const(&mut d, b"%0d-%0d");
    let three = d.c(VType::INTEGER, 3);
    let nine = d.c(VType::INTEGER, 9);
    let mut b = BodyB::new();
    let t = b.temp(VType::int(16, false, true));
    b.store(bb(0), SigPlace::whole(a), c_a5);
    b.store(bb(0), SigPlace::whole(fmtv), c_fmt);
    // $sformat(out, "v=%h, d=%04d", a, a)
    let f1 = d.format(
        &[
            FmtArg::Literal(b"v=%h, d=%04d"),
            FmtArg::Value,
            FmtArg::Value,
        ],
        FmtRadix::Dec,
    );
    let lit = b.str_arg(b"v=%h, d=%04d");
    b.sys_task(
        bb(0),
        SysTaskId::SFormat,
        Some(f1),
        &[out_sig(out), lit, SysArg::Val(sig(a)), SysArg::Val(sig(a))],
    );
    // $swriteh(out2, "x=", a)
    let f2 = d.format(&[FmtArg::Literal(b"x="), FmtArg::Value], FmtRadix::Hex);
    let lit = b.str_arg(b"x=");
    b.sys_task(
        bb(0),
        SysTaskId::SWriteH,
        Some(f2),
        &[out_sig(out2), lit, SysArg::Val(sig(a))],
    );
    // $sformat(out3, fmtv, 3, 9) — 書式が変数 (fmt: None)。
    b.sys_task(
        bb(0),
        SysTaskId::SFormat,
        None,
        &[
            out_sig(out3),
            SysArg::Val(sig(fmtv)),
            SysArg::Val(three),
            SysArg::Val(nine),
        ],
    );
    // $swrite(out4[23:8], "ab") — 出力先が部分選択。
    let f4 = d.format(&[FmtArg::Literal(b"ab")], FmtRadix::Dec);
    let lit = b.str_arg(b"ab");
    let sel = SigPlace {
        slot: out4,
        sel: Sel {
            elem: None,
            bits: BitSel::Const { lo: 8, width: 16 },
        },
    };
    b.sys_task(
        bb(0),
        SysTaskId::SWrite,
        Some(f4),
        &[SysArg::Out(Place::Sig(sel)), lit],
    );
    // $swrite(t, "cd") — 出力先が一時値 (フレーム)。
    let f5 = d.format(&[FmtArg::Literal(b"cd")], FmtRadix::Dec);
    let lit = b.str_arg(b"cd");
    b.sys_task(
        bb(0),
        SysTaskId::SWrite,
        Some(f5),
        &[SysArg::Out(Place::Temp(t)), lit],
    );
    display(
        &mut d,
        &mut b,
        bb(0),
        b"[%s][%0s][%s][%s]",
        &[sig(out), sig(out2), sig(out3), Operand::Temp(t)],
    );
    d.initial(b);
    let run = run(d.build());
    assert_eq!(run.out.stdout_string(), "[v=a5, d=0165][x=a5][ 3-9][cd]\n");
    assert_eq!(run.words(out4), vec![0x0061_6200]);
    assert_eq!(run.result.exit_code, 0);
}

/// `$value$plusargs` (§21.6): 一致すれば 1 を返して変数に書く。一致しなければ 0 で変数を変えない。
#[test]
fn value_plusargs_writes_variable() {
    let mut d = DesignB::new();
    let v = d.sig(VType::INTEGER);
    let ok = d.sig(VType::INTEGER);
    let v2 = d.sig(VType::INTEGER);
    let ok2 = d.sig(VType::INTEGER);
    let mut b = BodyB::new();
    let s1 = b.str_arg(b"bar=%d");
    b.sys_func(
        bb(0),
        SysFuncId::ValuePlusargs,
        Place::Sig(SigPlace::whole(ok)),
        &[s1, out_sig(v)],
    );
    let s2 = b.str_arg(b"nope=%d");
    b.sys_func(
        bb(0),
        SysFuncId::ValuePlusargs,
        Place::Sig(SigPlace::whole(ok2)),
        &[s2, out_sig(v2)],
    );
    d.initial(b);
    let opts = SimOptions {
        plusargs: vec!["foo".into(), "bar=5".into()],
        ..SimOptions::default()
    };
    let run = run_with(d.build(), opts);
    assert_eq!(run.logic(ok).to_u64(), Some(1));
    assert_eq!(run.logic(v).to_u64(), Some(5));
    assert_eq!(run.logic(ok2).to_u64(), Some(0));
    assert!(run.logic(v2).has_unknown(), "not found: variable unchanged");
}

/// `$readmemh`/`$readmemb` (§21.4): メモリの引数 (`SysArg::Mem`) の要素を runtime が書く。
#[test]
fn readmem_fills_memory() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("interp_readmem");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("m.hex");
    std::fs::write(&path, "// mem\n0a 0b\n@5 ff 1x\n").unwrap();
    let path_b = dir.join("m.bin");
    std::fs::write(&path_b, "1010_0101 1\n").unwrap();
    let mut d = DesignB::new();
    let m = d.array(L8, vec![(0, 7)]);
    let m2 = d.array(L8, vec![(0, 7)]);
    let two = d.c(VType::INTEGER, 2);
    let three = d.c(VType::INTEGER, 3);
    let mut b = BodyB::new();
    let f = b.str_arg(path.to_str().unwrap().as_bytes());
    b.sys_task(bb(0), SysTaskId::ReadMemH, None, &[f, SysArg::Mem(m)]);
    let f = b.str_arg(path_b.to_str().unwrap().as_bytes());
    b.sys_task(
        bb(0),
        SysTaskId::ReadMemB,
        None,
        &[f, SysArg::Mem(m2), SysArg::Val(two), SysArg::Val(three)],
    );
    d.initial(b);
    let run = run(d.build());
    let e = |s, i| run.elem_words(s, &[i]);
    assert_eq!(e(m, 0), vec![0x0a, 0]);
    assert_eq!(e(m, 1), vec![0x0b, 0]);
    assert_eq!(e(m, 2), vec![0xff, 0xff], "unwritten: x");
    assert_eq!(e(m, 5), vec![0xff, 0]);
    assert_eq!(e(m, 6), vec![0x1f, 0x0f]);
    assert_eq!(e(m2, 2), vec![0xa5, 0]);
    assert_eq!(e(m2, 3), vec![0x01, 0]);
    assert_eq!(e(m2, 0), vec![0xff, 0xff]);
    assert!(run.out.diags().is_empty(), "{:?}", run.out.diags());
}

/// `%m` (§21.2.1.6): インスタンスの階層名 + 名前付きブロック。`$printtimescale(top)` はスコープの引数。
/// 名前の表は `Simulation::set_interner` で与える。
#[test]
fn module_path_and_scope_argument_use_names() {
    let mut d = DesignB::new();
    d.inst_name = "tb.u1";
    d.scopes = vec![("blk", 0)];
    let mut b = BodyB::new();
    display(&mut d, &mut b, bb(0), b"[%m]", &[]);
    b.sys_task(
        bb(0),
        SysTaskId::PrintTimescale,
        None,
        &[SysArg::Scope(ScopeRef::same(MirScopeId::new(0)))],
    );
    d.proc_in(ProcKind::Initial, b, 1);
    let run = run_full(d, SimOptions::default());
    assert_eq!(
        run.out.stdout_string(),
        "[tb.u1.blk]\nTime scale of (tb.u1) is 1ns / 1ns\n"
    );
}

/// `$finish` の位置は `<file>:<line>` (§20.2、plan.md §6.4 の sv-sim 形式)。
#[test]
fn finish_shows_source_location() {
    let mut d = DesignB::new();
    d.source = b"module top;\ninitial begin\n  #3 $finish;\nend\nendmodule\n".to_vec();
    let mut b = BodyB::new();
    let b1 = b.block();
    let three = d.c(VType::INTEGER, 3);
    b.term(
        bb(0),
        Terminator::Delay {
            amount: three,
            resume: b1,
        },
    );
    b.sys_task(b1, SysTaskId::Finish, None, &[]);
    d.initial(b);
    d.spans.push((
        InstLoc {
            code: CodeRef::Proc(ProcId::new(0)),
            block: b1,
            index: 0,
        },
        31,
        38,
    ));
    let run = run_full(d, SimOptions::default());
    assert_eq!(run.out.stdout_string(), "$finish called at 3 (t.v:3)\n");
    assert_eq!(run.result.reason, ExitReason::Finish { verbosity: 1 });
}

/// 文字列リテラルと空の引数 (§21.2.1): `$display("a", , "b%s", "c")` → `a bc`。
/// `$write(v, , "|")` は値の後に空白 1 文字。
#[test]
fn string_and_empty_arguments() {
    let mut d = DesignB::new();
    let v = d.c(L8, 7);
    let f1 = d.format(
        &[
            FmtArg::Literal(b"a"),
            FmtArg::Empty,
            FmtArg::Literal(b"b%s"),
            FmtArg::Literal(b"c"),
        ],
        FmtRadix::Dec,
    );
    let f2 = d.format(
        &[FmtArg::Value, FmtArg::Empty, FmtArg::Literal(b"|")],
        FmtRadix::Dec,
    );
    let mut b = BodyB::new();
    let a = b.str_arg(b"a");
    let bs = b.str_arg(b"b%s");
    let c = b.str_arg(b"c");
    b.sys_task(
        bb(0),
        SysTaskId::Display,
        Some(f1),
        &[a, SysArg::Empty, bs, c],
    );
    let bar = b.str_arg(b"|");
    b.sys_task(
        bb(0),
        SysTaskId::Write,
        Some(f2),
        &[SysArg::Val(v), SysArg::Empty, bar],
    );
    d.initial(b);
    let run = run(d.build());
    assert_eq!(run.out.stdout_string(), "a bc\n  7 |");
}

/// システム関数の結果を部分選択と一時値 (フレーム) に書く (m-6): `x[35:4] = $stime;`、
/// `t = $time; y = t;` (時刻 3)。
#[test]
fn sys_func_result_to_part_select_and_temp() {
    let mut d = DesignB::new();
    let x = d.sig(VType::int(40, false, true));
    let y = d.sig(VType::TIME);
    let mut b = BodyB::new();
    let t = b.temp(VType::TIME);
    let b1 = b.block();
    let three = d.c(VType::INTEGER, 3);
    b.term(
        bb(0),
        Terminator::Delay {
            amount: three,
            resume: b1,
        },
    );
    let sel = SigPlace {
        slot: x,
        sel: Sel {
            elem: None,
            bits: BitSel::Const { lo: 4, width: 32 },
        },
    };
    b.sys_func(b1, SysFuncId::STime, Place::Sig(sel), &[]);
    b.sys_func(b1, SysFuncId::Time, Place::Temp(t), &[]);
    b.store(b1, SigPlace::whole(y), Operand::Temp(t));
    d.initial(b);
    let run = run(d.build());
    assert_eq!(
        run.bstr(x),
        format!("xxxx{:032b}xxxx", 3),
        "only bits [35:4] are written"
    );
    assert_eq!(run.logic(y).to_u64(), Some(3));
}

/// seed が部分選択の `$random(seed[31:0])` と、配列の要素の `$random(mem[i])` (動的な添字は呼び出しの
/// 時点で評価する)。
#[test]
fn random_seed_in_select_and_array_element() {
    let mut d = DesignB::new();
    let wide = d.sig(VType::int(40, true, true));
    let mem = d.array(VType::INTEGER, vec![(0, 3)]);
    let r = d.sig(VType::INTEGER);
    let r2 = d.sig(VType::INTEGER);
    let zero40 = d.c(VType::int(40, true, true), 0);
    let zero = d.c(VType::INTEGER, 0);
    let two = d.c(VType::INTEGER, 2);
    let mut b = BodyB::new();
    b.store(bb(0), SigPlace::whole(wide), zero40);
    let e = b.elem_sel(&[two], BitSel::All);
    b.store(bb(0), SigPlace { slot: mem, sel: e }, zero);
    let sel = SigPlace {
        slot: wide,
        sel: Sel {
            elem: None,
            bits: BitSel::Const { lo: 0, width: 32 },
        },
    };
    b.sys_func(
        bb(0),
        SysFuncId::Random,
        Place::Sig(SigPlace::whole(r)),
        &[SysArg::Out(Place::Sig(sel))],
    );
    let e = b.elem_sel(&[two], BitSel::All);
    b.sys_func(
        bb(0),
        SysFuncId::Random,
        Place::Sig(SigPlace::whole(r2)),
        &[SysArg::Out(Place::Sig(SigPlace { slot: mem, sel: e }))],
    );
    d.initial(b);
    let run = run(d.build());
    // seed 0 の最初の値と更新後の seed (random_seed の期待値)。
    assert_eq!(run.logic(r).to_u64(), Some(303379748));
    assert_eq!(run.logic(r2).to_u64(), Some(303379748));
    assert_eq!(
        run.words(wide),
        vec![(-1844104698i32 as u32) as u64, 0],
        "upper 8 bits stay 0"
    );
    assert_eq!(
        run.elem_words(mem, &[2]),
        vec![(-1844104698i32 as u32) as u64, 0]
    );
}
