//! 選択と配列 (§11.5.1、§7.4、§7.4.6): `SigPlace`/`AutoPlace` の評価と書き込み (plan.md §6.6、M1-T15a)。
//!
//! ビット位置は宣言の範囲を正規化したもの (LSB = 0、M1-T14a の規約)、配列の添字は宣言の範囲の値で
//! `ArrayLayout` が正規化する。範囲外・X/Z の添字の読みは X (2 値は 0)、書きは無視する。

mod exec_common;

use exec_common::*;
use svsim_common::Idx;
use svsim_logic::{BitRef, LogicRef, LogicVec};
use svsim_mir::*;

const L8: VType = VType::int(8, false, true);
const B8: VType = VType::int(8, false, false);

fn e0() -> BlockId {
    BlockId::new(0)
}

fn bits(lo: i64, width: u32) -> Sel {
    Sel {
        elem: None,
        bits: BitSel::Const { lo, width },
    }
}

/// 部分選択の読み (§11.5.1): 範囲外の部分は X、X/Z の位置なら全体が X。2 値は 0。
#[test]
fn part_select_read_out_of_range_and_unknown() {
    let mut d = DesignB::new();
    let a = d.sig(L8);
    let a2 = d.sig(B8);
    let va = d.cl(&lv("10110011"), false);
    let va2 = d.cb(&bv("10110011"), false);
    let l4 = VType::int(4, false, true);
    let b4 = VType::int(4, false, false);
    let outs: Vec<(LocalSigId, &str)> = vec![
        (d.sig(l4), "0011"), // a[3:0]
        (d.sig(l4), "11xx"), // a[1:-2]
        (d.sig(l4), "xx10"), // a[9:6]
        (d.sig(l4), "xxxx"), // a[20:17]
        (d.sig(l4), "xxxx"), // 位置が X
        (d.sig(b4), "1100"), // 2 値 a2[1:-2] は範囲外が 0
        (d.sig(b4), "0000"), // 2 値で位置が X は 0 (§11.5.1)
        (d.sig(l4), "1011"), // 動的な位置 = 4
    ];
    let mut b = BodyB::new();
    let e = e0();
    b.store(e, SigPlace::whole(a), va);
    b.store(e, SigPlace::whole(a2), va2);
    let tx = b.temp(VType::INTEGER);
    let t4 = b.temp(VType::INTEGER);
    let x = d.cl(&LogicVec::filled(32, svsim_logic::Logic::X), true);
    let four = d.c(VType::INTEGER, 4);
    b.op(e, Place::Temp(tx), MirOp::Copy, &[x], VType::INTEGER);
    b.op(e, Place::Temp(t4), MirOp::Copy, &[four], VType::INTEGER);
    let dyn_x = Sel {
        elem: None,
        bits: BitSel::Dyn { lo: tx, width: 4 },
    };
    let dyn_4 = Sel {
        elem: None,
        bits: BitSel::Dyn { lo: t4, width: 4 },
    };
    let srcs = [
        SigPlace {
            slot: a,
            sel: bits(0, 4),
        },
        SigPlace {
            slot: a,
            sel: bits(-2, 4),
        },
        SigPlace {
            slot: a,
            sel: bits(6, 4),
        },
        SigPlace {
            slot: a,
            sel: bits(17, 4),
        },
        SigPlace {
            slot: a,
            sel: dyn_x,
        },
        SigPlace {
            slot: a2,
            sel: bits(-2, 4),
        },
        SigPlace {
            slot: a2,
            sel: dyn_x,
        },
        SigPlace {
            slot: a,
            sel: dyn_4,
        },
    ];
    for ((dst, _), src) in outs.iter().zip(srcs) {
        b.store(e, SigPlace::whole(*dst), Operand::Sig(src));
    }
    d.initial(b);
    let run = run(d.build());
    assert_eq!(run.result.exit_code, 0);
    for (i, (s, want)) in outs.iter().enumerate() {
        assert_eq!(run.bstr(*s), *want, "case {i}");
    }
}

/// 部分選択への書き込み (§11.5.1): 範囲内のビットだけを書く。X の位置なら何も書かない。
/// 信号 (アリーナ) と automatic 変数 (フレーム) の両方。
#[test]
fn part_select_write_partial_and_unknown() {
    let mut d = DesignB::new();
    let s = d.sig(L8);
    let r_auto = d.sig(L8);
    let init = d.cl(&lv("00000000"), false);
    let v = d.cl(&lv("1001"), false);
    let x = d.cl(&LogicVec::filled(32, svsim_logic::Logic::X), true);
    let mut b = BodyB::new();
    let e = e0();
    let au = b.auto(L8);
    let tx = b.temp(VType::INTEGER);
    b.op(e, Place::Temp(tx), MirOp::Copy, &[x], VType::INTEGER);
    b.store(e, SigPlace::whole(s), init);
    b.op(
        e,
        Place::Auto(AutoPlace {
            up: 0,
            id: au,
            sel: Sel::WHOLE,
        }),
        MirOp::Copy,
        &[init],
        L8,
    );
    // s[7:6] だけ書かれる (s[9:6] = 4'b1001 の下位 2 ビット)。
    b.store(
        e,
        SigPlace {
            slot: s,
            sel: bits(6, 4),
        },
        v,
    );
    // s[1:-2] = 4'b1001: s[1:0] = 2'b10 (上位 2 ビット)。
    b.store(
        e,
        SigPlace {
            slot: s,
            sel: bits(-2, 4),
        },
        v,
    );
    // 位置が X: 何も書かない。
    let dyn_x = Sel {
        elem: None,
        bits: BitSel::Dyn { lo: tx, width: 4 },
    };
    b.store(
        e,
        SigPlace {
            slot: s,
            sel: dyn_x,
        },
        v,
    );
    // automatic 変数にも同じ書き込み。
    for sel in [bits(6, 4), bits(-2, 4), dyn_x] {
        b.op(
            e,
            Place::Auto(AutoPlace { up: 0, id: au, sel }),
            MirOp::Copy,
            &[v],
            VType::int(4, false, true),
        );
    }
    b.store(
        e,
        SigPlace::whole(r_auto),
        Operand::Auto(AutoPlace {
            up: 0,
            id: au,
            sel: Sel::WHOLE,
        }),
    );
    d.initial(b);
    let run = run(d.build());
    assert_eq!(run.bstr(s), "01000010");
    assert_eq!(run.bstr(r_auto), "01000010");
}

/// 幅 > 64 の信号の部分選択 (ワードの境目をまたぐ) の読み書き。
#[test]
fn wide_part_select_across_word_boundary() {
    let mut rng = Rng(42);
    for w in [65u32, 128, 1000] {
        let mut d = DesignB::new();
        let ty = VType::int(w, false, true);
        let s = d.sig(ty);
        let r = d.sig(VType::int(10, false, true));
        let full = rng.logic(w, 5);
        let piece = rng.logic(10, 5);
        let (of, op_) = (d.cl(&full, false), d.cl(&piece, false));
        let mut b = BodyB::new();
        let e = e0();
        b.store(e, SigPlace::whole(s), of);
        b.store(
            e,
            SigPlace {
                slot: s,
                sel: bits(60, 10),
            },
            op_,
        );
        b.store(
            e,
            SigPlace::whole(r),
            Operand::Sig(SigPlace {
                slot: s,
                sel: bits(60, 10),
            }),
        );
        d.initial(b);
        let run = run(d.build());
        let mut want = full.clone();
        want.set_slice(svsim_logic::ops::select::Index::Value(60), &piece);
        assert_eq!(run.logic(s).to_bits_string(), want.to_bits_string(), "w{w}");
        // 幅 65 では [69:65] が範囲外なので X として読む。
        let back = want.get_slice(10, svsim_logic::ops::select::Index::Value(60));
        assert_eq!(run.bstr(r), back.to_bits_string(), "w{w}");
    }
}

/// unpacked 配列 (§7.4): 添字は宣言の範囲の値 (`[3:0]` は降順)。範囲外・X の読みは X、書きは無視
/// (§7.4.6)。2 値の配列の範囲外の読みは 0。多次元配列。
#[test]
fn array_elements() {
    let mut d = DesignB::new();
    let mem = d.array(L8, vec![(3, 0)]);
    let mem2 = d.array(B8, vec![(0, 1)]);
    let m2d = d.array(L8, vec![(0, 1), (5, 3)]);
    let r_ok = d.sig(L8);
    let r_oob = d.sig(L8);
    let r_x = d.sig(L8);
    let r_2oob = d.sig(B8);
    let r_2d = d.sig(L8);
    let r_bit = d.sig(VType::int(4, false, true));
    let (i2, i5) = (d.c(VType::INTEGER, 2), d.c(VType::INTEGER, 5));
    let i1 = d.c(VType::INTEGER, 1);
    let i4 = d.c(VType::INTEGER, 4);
    let neg = d.c(VType::INTEGER, 0xffff_ffff); // -1 (符号付き)
    let v12 = d.c(L8, 0x12);
    let v34 = d.c(L8, 0x34);
    let vb = d.c(B8, 0x77);
    let mut b = BodyB::new();
    let e = e0();
    let tx = b.temp(VType::INTEGER);
    let x = d.cl(&LogicVec::filled(32, svsim_logic::Logic::X), true);
    b.op(e, Place::Temp(tx), MirOp::Copy, &[x], VType::INTEGER);
    // mem[2] = 8'h12; mem[5] (範囲外) と mem[-1] と mem[x] への書きは無視。
    let s = b.elem_sel(&[i2], BitSel::All);
    b.store(e, SigPlace { slot: mem, sel: s }, v12);
    for idx in [i5, neg, Operand::Temp(tx)] {
        let s = b.elem_sel(&[idx], BitSel::All);
        b.store(e, SigPlace { slot: mem, sel: s }, v34);
    }
    let s = b.elem_sel(&[i2], BitSel::All);
    b.store(
        e,
        SigPlace::whole(r_ok),
        Operand::Sig(SigPlace { slot: mem, sel: s }),
    );
    let s = b.elem_sel(&[i5], BitSel::All);
    b.store(
        e,
        SigPlace::whole(r_oob),
        Operand::Sig(SigPlace { slot: mem, sel: s }),
    );
    let s = b.elem_sel(&[Operand::Temp(tx)], BitSel::All);
    b.store(
        e,
        SigPlace::whole(r_x),
        Operand::Sig(SigPlace { slot: mem, sel: s }),
    );
    // 2 値の配列。
    let s = b.elem_sel(&[i1], BitSel::All);
    b.store(e, SigPlace { slot: mem2, sel: s }, vb);
    let s = b.elem_sel(&[Operand::Temp(tx)], BitSel::All);
    b.store(
        e,
        SigPlace::whole(r_2oob),
        Operand::Sig(SigPlace { slot: mem2, sel: s }),
    );
    // 2 次元: m2d[1][4] = 8'h34、読み戻し。要素のビット選択 m2d[1][4][5:2]。
    let s = b.elem_sel(&[i1, i4], BitSel::All);
    b.store(e, SigPlace { slot: m2d, sel: s }, v34);
    let s = b.elem_sel(&[i1, i4], BitSel::All);
    b.store(
        e,
        SigPlace::whole(r_2d),
        Operand::Sig(SigPlace { slot: m2d, sel: s }),
    );
    let s = b.elem_sel(&[i1, i4], BitSel::Const { lo: 2, width: 4 });
    b.store(
        e,
        SigPlace::whole(r_bit),
        Operand::Sig(SigPlace { slot: m2d, sel: s }),
    );
    d.initial(b);
    let run = run(d.build());
    assert_eq!(run.result.exit_code, 0);
    assert_eq!(run.logic(r_ok).to_u64(), Some(0x12));
    assert_eq!(run.bstr(r_oob), "xxxxxxxx");
    assert_eq!(run.bstr(r_x), "xxxxxxxx");
    assert_eq!(run.bstr(r_2oob), "00000000");
    assert_eq!(run.logic(r_2d).to_u64(), Some(0x34));
    assert_eq!(run.bstr(r_bit), "1101");
    // 書きを無視した要素は初期値 (X) のまま。mem[2] 以外は X。
    for i in [3i64, 1, 0] {
        let w = run.elem_words(mem, &[i]);
        assert!(LogicRef::from_planar(8, &w).has_unknown(), "mem[{i}]");
    }
    let w = run.elem_words(mem2, &[1]);
    assert_eq!(BitRef::new(8, &w).words()[0], 0x77);
    // 配列の配置は ArrayLayout が決める: [3:0] の先頭は mem[3]。
    let dsn = run.sim.design();
    let si = &dsn.signals[SignalId::new(mem.index())];
    let arr = si.storage.array.as_ref().unwrap();
    assert_eq!(arr.elem_offset(si.storage.off, &[3]), Some(si.storage.off));
}

/// automatic 変数の配列 (フレームの上。§6.21、§7.4): 要素の書きと読み、範囲外は X。
#[test]
fn auto_array_elements() {
    let mut d = DesignB::new();
    let r1 = d.sig(L8);
    let r2 = d.sig(L8);
    let (i1, i9) = (d.c(VType::INTEGER, 1), d.c(VType::INTEGER, 9));
    let v = d.c(L8, 0x5a);
    let mut b = BodyB::new();
    let e = e0();
    let am = b.auto_array(L8, vec![(0, 3)]);
    let s = b.elem_sel(&[i1], BitSel::All);
    b.op(
        e,
        Place::Auto(AutoPlace {
            up: 0,
            id: am,
            sel: s,
        }),
        MirOp::Copy,
        &[v],
        L8,
    );
    let s = b.elem_sel(&[i1], BitSel::All);
    b.store(
        e,
        SigPlace::whole(r1),
        Operand::Auto(AutoPlace {
            up: 0,
            id: am,
            sel: s,
        }),
    );
    let s = b.elem_sel(&[i9], BitSel::All);
    b.store(
        e,
        SigPlace::whole(r2),
        Operand::Auto(AutoPlace {
            up: 0,
            id: am,
            sel: s,
        }),
    );
    d.initial(b);
    let run = run(d.build());
    assert_eq!(run.logic(r1).to_u64(), Some(0x5a));
    assert_eq!(run.bstr(r2), "xxxxxxxx");
}

/// 4 値の automatic 変数の初期値は X (§6.21、ランタイムの `init_autos`)、一時値は 0。
#[test]
fn auto_initial_value_is_x() {
    let mut d = DesignB::new();
    let r = d.sig(L8);
    let mut b = BodyB::new();
    let au = b.auto(L8);
    b.store(
        e0(),
        SigPlace::whole(r),
        Operand::Auto(AutoPlace {
            up: 0,
            id: au,
            sel: Sel::WHOLE,
        }),
    );
    d.initial(b);
    let run = run(d.build());
    assert_eq!(run.bstr(r), "xxxxxxxx");
}
