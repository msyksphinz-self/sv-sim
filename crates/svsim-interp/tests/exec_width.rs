//! インタプリタの幅の経路 (test-plan M1-TC74、plan.md §6.6、§13.3 T15a)。
//!
//! 同じ演算を幅 1, 8, 32, 63, 64, 65, 127, 128, 129, 1000 の信号で行う手で組んだ MIR を `Interp` で
//! 実行し、結果を svsim-logic 層 3 (`LogicVec`/`BitVec`) で同じ演算をした値と比べる。
//! 幅が 64 以下なら層 1、65 以上なら層 2 を通る。さらに、幅だけ変えた同じ演算 (上位を 0 拡張した入力) の
//! 下位ビットが一致することで、層 1 と層 2 が同じ結果になることを確かめる。値は X/Z を含むものと
//! 含まないもの、0 除算、X のシフト量、幅以上のシフト量を含む。

mod exec_common;

use exec_common::*;
use svsim_common::Idx;
use svsim_logic::{BitVec, Logic, LogicVec};
use svsim_mir::*;

const WIDTHS: [u32; 10] = [1, 8, 32, 63, 64, 65, 127, 128, 129, 1000];

/// 2 項演算 1 件: `r = a op b`。`via_temp` なら結果を一時値 (フレーム) に置いてから信号に写す。
struct Case {
    r: LocalSigId,
    want: String,
    what: String,
}

/// 2 項演算を 1 つの initial にまとめて実行し、全件を照合する。
fn check_cases(d: DesignB, b: BodyB, cases: Vec<Case>) {
    let mut d = d;
    d.initial(b);
    let r = run(d.build());
    assert_eq!(r.result.exit_code, 0, "{:?}", r.result);
    let mut bad = Vec::new();
    for c in &cases {
        let got = r.bstr(c.r);
        if got != c.want {
            bad.push(format!("{}: got {got}, want {}", c.what, c.want));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} cases differ:\n{}",
        bad.len(),
        cases.len(),
        bad[..bad.len().min(20)].join("\n")
    );
}

/// 4 値の 2 項演算子 (§11.4.3 算術、§11.4.8 ビット演算) と層 3 の同じ演算。
fn bin4(op: MirOp, a: &LogicVec, b: &LogicVec) -> LogicVec {
    match op {
        MirOp::Add => a.add(b),
        MirOp::Sub => a.sub(b),
        MirOp::Mul => a.mul(b),
        MirOp::Div { signed } => a.div(b, signed),
        MirOp::Rem { signed } => a.rem(b, signed),
        MirOp::And => a.and(b),
        MirOp::Or => a.or(b),
        MirOp::Xor => a.xor(b),
        MirOp::Xnor => a.xnor(b),
        _ => unreachable!(),
    }
}

fn bin2(op: MirOp, a: &BitVec, b: &BitVec) -> BitVec {
    match op {
        MirOp::Add => a.add(b),
        MirOp::Sub => a.sub(b),
        MirOp::Mul => a.mul(b),
        MirOp::Div { signed } => a.div(b, signed),
        MirOp::Rem { signed } => a.rem(b, signed),
        MirOp::And => a.and(b),
        MirOp::Or => a.or(b),
        MirOp::Xor => a.xor(b),
        MirOp::Xnor => a.xnor(b),
        _ => unreachable!(),
    }
}

const BIN_OPS: [MirOp; 13] = [
    MirOp::Add,
    MirOp::Sub,
    MirOp::Mul,
    MirOp::Div { signed: false },
    MirOp::Div { signed: true },
    MirOp::Rem { signed: false },
    MirOp::Rem { signed: true },
    MirOp::And,
    MirOp::Or,
    MirOp::Xor,
    MirOp::Xnor,
    MirOp::Div { signed: true },
    MirOp::Rem { signed: true },
];

/// `r = a op b` を足す (`a`、`b` は信号に Store してから読む。偶数番目は結果を一時値経由で書く)。
#[allow(clippy::too_many_arguments)]
fn add_bin(
    d: &mut DesignB,
    b: &mut BodyB,
    ty: VType,
    op: MirOp,
    av: Operand,
    bv: Operand,
    k: usize,
) -> LocalSigId {
    let e = BlockId::new(0);
    let (sa, sb, sr) = (d.sig(ty), d.sig(ty), d.sig(ty));
    b.store(e, SigPlace::whole(sa), av);
    b.store(e, SigPlace::whole(sb), bv);
    let args = [
        Operand::Sig(SigPlace::whole(sa)),
        Operand::Sig(SigPlace::whole(sb)),
    ];
    if k.is_multiple_of(2) {
        let t = b.temp(ty);
        b.op(e, Place::Temp(t), op, &args, ty);
        b.store(e, SigPlace::whole(sr), Operand::Temp(t));
    } else {
        b.op(e, Place::Sig(SigPlace::whole(sr)), op, &args, ty);
    }
    sr
}

/// §11.4.3、§11.4.8: 全 2 項演算子 × 全幅 × (4 値・2 値) で、層 3 と一致する。0 除算を含む。
#[test]
fn binary_ops_match_layer3_all_widths() {
    let mut rng = Rng(0x1234_5678_9abc_def1);
    for &w in &WIDTHS {
        let mut d = DesignB::new();
        let mut b = BodyB::new();
        let mut cases = Vec::new();
        let mut k = 0usize;
        for &op in &BIN_OPS {
            // 4 値: X/Z なし、X/Z あり、0 除算 (除数 0)、負の値 (符号付きの割り算)。
            let mut pairs: Vec<(LogicVec, LogicVec)> = vec![
                (rng.logic(w, 0), rng.logic(w, 0)),
                (rng.logic(w, 0), rng.logic(w, 10)),
                (rng.logic(w, 0), LogicVec::zero(w)),
                (LogicVec::filled(w, Logic::L1), rng.logic(w, 0)),
            ];
            if w >= 2 {
                // 小さい除数 (商が 0 にならない)。
                pairs.push((rng.logic(w, 0), LogicVec::from_u64(w, 3)));
            }
            for (x, y) in &pairs {
                let ty = VType::int(w, false, true);
                let (ox, oy) = (d.cl(x, false), d.cl(y, false));
                let r = add_bin(&mut d, &mut b, ty, op, ox, oy, k);
                k += 1;
                cases.push(Case {
                    r,
                    want: bin4(op, x, y).to_bits_string(),
                    what: format!("w{w} 4-state {op:?} {} , {}", short(x), short(y)),
                });
            }
            // 2 値。
            let pairs2: Vec<(BitVec, BitVec)> = vec![
                (rng.bits(w), rng.bits(w)),
                (rng.bits(w), BitVec::zero(w)),
                (BitVec::filled(w, true), rng.bits(w)),
            ];
            for (x, y) in &pairs2 {
                let ty = VType::int(w, false, false);
                let (ox, oy) = (d.cb(x, false), d.cb(y, false));
                let r = add_bin(&mut d, &mut b, ty, op, ox, oy, k);
                k += 1;
                cases.push(Case {
                    r,
                    want: bin2(op, x, y).to_bits_string(),
                    what: format!("w{w} 2-state {op:?}"),
                });
            }
        }
        check_cases(d, b, cases);
    }
}

fn short(v: &LogicVec) -> String {
    let s = v.to_bits_string();
    if s.len() > 20 {
        format!("{}..({}b)", &s[..20], s.len())
    } else {
        s
    }
}

/// §11.4.10: シフト。シフト量に X があれば全 X、幅以上なら 0 (算術右シフトは符号で埋める)。
/// シフト量は自己決定で、データと別の幅 (8 ビットと 70 ビット) を使う。2 値のデータ × 4 値の
/// シフト量 (結果は 4 値) も含む。
#[test]
fn shifts_match_layer3_all_widths() {
    let mut rng = Rng(0xfeed_beef_0bad_cafe);
    for &w in &WIDTHS {
        let mut d = DesignB::new();
        let mut b = BodyB::new();
        let e = BlockId::new(0);
        let mut cases = Vec::new();
        let ops = [
            MirOp::Shl,
            MirOp::Shr,
            MirOp::Ashr { signed: false },
            MirOp::Ashr { signed: true },
        ];
        let amts: Vec<LogicVec> = vec![
            LogicVec::from_u64(8, 0),
            LogicVec::from_u64(8, 1),
            LogicVec::from_u64(8, u64::from(w.min(255) / 2)),
            LogicVec::from_u64(8, u64::from((w - 1).min(255))),
            LogicVec::from_u64(8, 255),
            lv("0000x001"),
            // 70 ビットのシフト量 (上位にだけ 1 = 幅以上)。
            {
                let mut v = LogicVec::zero(70);
                v.set_bit(69, Logic::L1);
                v
            },
            LogicVec::from_u64(70, 3),
        ];
        for &op in &ops {
            for amt in &amts {
                let x = rng.logic(w, 5);
                // 4 値のデータ × 4 値のシフト量。
                let ty = VType::int(w, false, true);
                let at = VType::int(amt.width(), false, true);
                let (sx, sa, sr) = (d.sig(ty), d.sig(at), d.sig(ty));
                let (cx_, ca) = (d.cl(&x, false), d.cl(amt, false));
                b.store(e, SigPlace::whole(sx), cx_);
                b.store(e, SigPlace::whole(sa), ca);
                b.op(
                    e,
                    Place::Sig(SigPlace::whole(sr)),
                    op,
                    &[
                        Operand::Sig(SigPlace::whole(sx)),
                        Operand::Sig(SigPlace::whole(sa)),
                    ],
                    ty,
                );
                let want = match op {
                    MirOp::Shl => x.shl(amt),
                    MirOp::Shr => x.shr(amt),
                    MirOp::Ashr { signed } => x.ashr(amt, signed),
                    _ => unreachable!(),
                };
                cases.push(Case {
                    r: sr,
                    want: want.to_bits_string(),
                    what: format!("w{w} {op:?} by {}", amt.to_bits_string()),
                });

                // 2 値のデータ。シフト量が既知なら 2 値のシフト量・2 値の結果、X なら 4 値の結果 (混在)。
                let xb = rng.bits(w);
                let ty2 = VType::int(w, false, false);
                let cxb = d.cb(&xb, false);
                if amt.has_unknown() {
                    let ca = d.cl(amt, false);
                    let sr = d.sig(ty);
                    b.op(e, Place::Sig(SigPlace::whole(sr)), op, &[cxb, ca], ty);
                    let want = match op {
                        MirOp::Shl => xb.shl_logic(amt),
                        MirOp::Shr => xb.shr_logic(amt),
                        MirOp::Ashr { signed } => xb.ashr_logic(amt, signed),
                        _ => unreachable!(),
                    };
                    cases.push(Case {
                        r: sr,
                        want: want.to_bits_string(),
                        what: format!("w{w} 2-state {op:?} by {}", amt.to_bits_string()),
                    });
                } else {
                    let amt2 = amt.to_bit_vec();
                    let ca = d.cb(&amt2, false);
                    let sr = d.sig(ty2);
                    b.op(e, Place::Sig(SigPlace::whole(sr)), op, &[cxb, ca], ty2);
                    let want = match op {
                        MirOp::Shl => xb.shl(&amt2),
                        MirOp::Shr => xb.shr(&amt2),
                        MirOp::Ashr { signed } => xb.ashr(&amt2, signed),
                        _ => unreachable!(),
                    };
                    cases.push(Case {
                        r: sr,
                        want: want.to_bits_string(),
                        what: format!("w{w} 2-state {op:?} by {}", amt.to_bits_string()),
                    });
                }
            }
        }
        check_cases(d, b, cases);
    }
}

/// §11.4.4、§11.4.5: 比較 (符号付き・符号なし、X/Z あり)、§11.4.9 縮約、§11.4.7 論理演算。
/// 結果は 1 ビット。
#[test]
fn compare_reduce_logical_match_layer3() {
    let mut rng = Rng(0x0dd0_f00d_1234_9876);
    let b1 = VType::LOGIC1;
    for &w in &WIDTHS {
        let mut d = DesignB::new();
        let mut b = BodyB::new();
        let e = BlockId::new(0);
        let mut cases = Vec::new();
        let ty = VType::int(w, false, true);
        let x0 = rng.logic(w, 0);
        let pairs = vec![
            (x0.clone(), x0.clone()),
            (rng.logic(w, 0), rng.logic(w, 0)),
            (rng.logic(w, 0), rng.logic(w, 8)),
            (LogicVec::filled(w, Logic::L1), LogicVec::zero(w)),
            (LogicVec::filled(w, Logic::Z), LogicVec::filled(w, Logic::Z)),
        ];
        for (x, y) in &pairs {
            let (ox, oy) = (d.cl(x, false), d.cl(y, false));
            let (sx, sy) = (d.sig(ty), d.sig(ty));
            b.store(e, SigPlace::whole(sx), ox);
            b.store(e, SigPlace::whole(sy), oy);
            let args = [
                Operand::Sig(SigPlace::whole(sx)),
                Operand::Sig(SigPlace::whole(sy)),
            ];
            let cmp: Vec<(MirOp, Logic)> = vec![
                (MirOp::Eq, x.logic_eq(y)),
                (MirOp::Ne, x.logic_ne(y)),
                (MirOp::Lt { signed: false }, x.lt(y, false)),
                (MirOp::Lt { signed: true }, x.lt(y, true)),
                (MirOp::Le { signed: true }, x.le(y, true)),
                (MirOp::Gt { signed: false }, x.gt(y, false)),
                (MirOp::Ge { signed: true }, x.ge(y, true)),
                (MirOp::CaseEq, bool_logic(x.case_eq(y))),
                (MirOp::CaseNe, bool_logic(x.case_ne(y))),
                (MirOp::LogAnd, x.truth().and(y.truth())),
                (MirOp::LogOr, x.truth().or(y.truth())),
            ];
            for (op, want) in cmp {
                let sr = d.sig(b1);
                b.op(e, Place::Sig(SigPlace::whole(sr)), op, &args, b1);
                cases.push(Case {
                    r: sr,
                    want: want.to_char().to_string(),
                    what: format!("w{w} {op:?} {} {}", short(x), short(y)),
                });
            }
            let un: Vec<(MirOp, Logic)> = vec![
                (MirOp::Reduce(ReduceOp::And), x.reduce_and()),
                (MirOp::Reduce(ReduceOp::Nand), x.reduce_nand()),
                (MirOp::Reduce(ReduceOp::Or), x.reduce_or()),
                (MirOp::Reduce(ReduceOp::Nor), x.reduce_nor()),
                (MirOp::Reduce(ReduceOp::Xor), x.reduce_xor()),
                (MirOp::Reduce(ReduceOp::Xnor), x.reduce_xnor()),
                (MirOp::Truth, x.truth()),
                (MirOp::LogNot, x.logical_not()),
            ];
            for (op, want) in un {
                let sr = d.sig(b1);
                b.op(e, Place::Sig(SigPlace::whole(sr)), op, &args[..1], b1);
                cases.push(Case {
                    r: sr,
                    want: want.to_char().to_string(),
                    what: format!("w{w} {op:?} {}", short(x)),
                });
            }
            // 単項のビット演算と符号反転 (§11.4.8、§11.4.3)。
            for (op, want) in [(MirOp::Not, !x), (MirOp::Neg, x.neg())] {
                let sr = d.sig(ty);
                b.op(e, Place::Sig(SigPlace::whole(sr)), op, &args[..1], ty);
                cases.push(Case {
                    r: sr,
                    want: want.to_bits_string(),
                    what: format!("w{w} {op:?}"),
                });
            }
        }
        // 2 値の比較 (結果も 2 値)。
        let ty2 = VType::int(w, false, false);
        let bb1 = VType::int(1, false, false);
        for _ in 0..3 {
            let (x, y) = (rng.bits(w), rng.bits(w));
            let (ox, oy) = (d.cb(&x, false), d.cb(&y, false));
            for (op, want) in [
                (MirOp::Eq, x.bit_eq(&y)),
                (MirOp::Lt { signed: true }, x.lt(&y, true)),
                (MirOp::Ge { signed: false }, x.ge(&y, false)),
                (MirOp::CaseNe, x.case_ne(&y)),
            ] {
                let sr = d.sig(bb1);
                b.op(e, Place::Sig(SigPlace::whole(sr)), op, &[ox, oy], bb1);
                cases.push(Case {
                    r: sr,
                    want: if want { "1".into() } else { "0".into() },
                    what: format!("w{w} 2-state {op:?}"),
                });
            }
            let _ = ty2;
        }
        check_cases(d, b, cases);
    }
}

fn bool_logic(b: bool) -> Logic {
    if b { Logic::L1 } else { Logic::L0 }
}

/// §11.4.3 表 11-4: べき乗。指数は自己決定 (別の幅)。X があれば全 X。
#[test]
fn pow_matches_layer3() {
    let mut rng = Rng(0x5eed_0000_0000_0042);
    for &w in &WIDTHS {
        let mut d = DesignB::new();
        let mut b = BodyB::new();
        let e = BlockId::new(0);
        let mut cases = Vec::new();
        let ty = VType::int(w, false, true);
        let exps = [
            LogicVec::from_u64(8, 0),
            LogicVec::from_u64(8, 3),
            LogicVec::from_u64(8, 255),
            lv("1x"),
            LogicVec::from_u64(100, 2),
        ];
        for ex in &exps {
            for (bs, es) in [(false, false), (true, true)] {
                let x = rng.logic(w, 0);
                let (ox, oe) = (d.cl(&x, bs), d.cl(ex, es));
                let sr = d.sig(ty);
                b.op(
                    e,
                    Place::Sig(SigPlace::whole(sr)),
                    MirOp::Pow {
                        base_signed: bs,
                        exp_signed: es,
                    },
                    &[ox, oe],
                    ty,
                );
                cases.push(Case {
                    r: sr,
                    want: x.pow(bs, ex, es).to_bits_string(),
                    what: format!("w{w} pow exp {}", ex.to_bits_string()),
                });
            }
        }
        check_cases(d, b, cases);
    }
}

/// 層 1 と層 2 が同じ結果になる (plan.md §13.3 T15a)。同じ値を幅 64 (層 1) と幅 65・128 (層 2) に
/// 0 拡張して同じ演算をし、結果の下位 64 ビット (比較は結果そのもの) が一致する。
#[test]
fn layer1_and_layer2_agree_on_zero_extended_inputs() {
    let mut rng = Rng(0xabcd_ef01_2345_6789);
    let mut d = DesignB::new();
    let mut b = BodyB::new();
    let e = BlockId::new(0);
    // (演算, 下位ビットの比較か結果全体の比較か)
    let ops = [
        MirOp::Add,
        MirOp::Sub,
        MirOp::Mul,
        MirOp::And,
        MirOp::Or,
        MirOp::Xor,
        MirOp::Div { signed: false },
        MirOp::Rem { signed: false },
        MirOp::Shl,
        MirOp::Shr,
    ];
    let mut groups: Vec<(String, Vec<LocalSigId>)> = Vec::new();
    for &op in &ops {
        for unk in [0u64, 10] {
            let x = rng.logic(64, unk);
            let y = if matches!(op, MirOp::Shl | MirOp::Shr) {
                LogicVec::from_u64(64, rng.below(70))
            } else {
                rng.logic(64, unk)
            };
            let mut sigs = Vec::new();
            for w in [64u32, 65, 128] {
                let ty = VType::int(w, false, true);
                let (xw, yw) = (x.resize(w, false), y.resize(w, false));
                let (ox, oy) = (d.cl(&xw, false), d.cl(&yw, false));
                let sr = d.sig(ty);
                b.op(e, Place::Sig(SigPlace::whole(sr)), op, &[ox, oy], ty);
                sigs.push(sr);
            }
            groups.push((format!("{op:?} x/z {unk}"), sigs));
        }
    }
    // 比較は結果 (1 ビット) が全部同じ。
    let b1 = VType::LOGIC1;
    for op in [
        MirOp::Eq,
        MirOp::Lt { signed: false },
        MirOp::Ge { signed: false },
    ] {
        let x = rng.logic(64, 0);
        let y = rng.logic(64, 0);
        let mut sigs = Vec::new();
        for w in [64u32, 65, 1000] {
            let (ox, oy) = (
                d.cl(&x.resize(w, false), false),
                d.cl(&y.resize(w, false), false),
            );
            let sr = d.sig(b1);
            b.op(e, Place::Sig(SigPlace::whole(sr)), op, &[ox, oy], b1);
            sigs.push(sr);
        }
        groups.push((format!("{op:?}"), sigs));
    }
    d.initial(b);
    let r = run(d.build());
    assert_eq!(r.result.exit_code, 0);
    for (what, sigs) in &groups {
        let low: Vec<String> = sigs
            .iter()
            .map(|&s| {
                let v = r.logic(s);
                let w = v.width().min(64);
                v.resize(w, false).to_bits_string()
            })
            .collect();
        assert!(
            low.iter().all(|s| s == &low[0]),
            "{what}: layer 1 / layer 2 differ: {low:?}"
        );
    }
}

/// 連結 (§11.4.12)・複製 (§11.4.12.1)・拡張 (§11.8.2)・切り詰め・2/4 値の変換 (§6.11.2) を
/// 幅 ≤ 64 と > 64 で。
#[test]
fn concat_repl_resize_match_layer3() {
    let mut rng = Rng(0x7777_1111_3333_5555);
    let mut d = DesignB::new();
    let mut b = BodyB::new();
    let e = BlockId::new(0);
    let mut cases = Vec::new();
    // 連結: 部分の幅の組 (結果 ≤ 64、> 64、2 値の部分を含む 4 値の結果)。
    for parts_w in [
        vec![3u32, 5, 1],
        vec![32, 32],
        vec![1, 64, 7],
        vec![100, 28],
        vec![999, 1],
    ] {
        let parts: Vec<LogicVec> = parts_w.iter().map(|&w| rng.logic(w, 10)).collect();
        let ops: Vec<Operand> = parts.iter().map(|p| d.cl(p, false)).collect();
        let total: u32 = parts_w.iter().sum();
        let ty = VType::int(total, false, true);
        let sr = d.sig(ty);
        b.op(e, Place::Sig(SigPlace::whole(sr)), MirOp::Concat, &ops, ty);
        let refs: Vec<&LogicVec> = parts.iter().collect();
        cases.push(Case {
            r: sr,
            want: LogicVec::concat(&refs).to_bits_string(),
            what: format!("concat {parts_w:?}"),
        });
        // 1 つめの部分を 2 値にした連結 (結果は 4 値)。
        let p0 = parts[0].to_bit_vec();
        let mut ops2 = ops.clone();
        ops2[0] = d.cb(&p0, false);
        let sr2 = d.sig(ty);
        b.op(
            e,
            Place::Sig(SigPlace::whole(sr2)),
            MirOp::Concat,
            &ops2,
            ty,
        );
        let p0l = LogicVec::from_two_state(&p0);
        let mut refs2 = refs.clone();
        refs2[0] = &p0l;
        cases.push(Case {
            r: sr2,
            want: LogicVec::concat(&refs2).to_bits_string(),
            what: format!("concat mixed {parts_w:?}"),
        });
    }
    // 複製。
    for (w, n) in [(3u32, 5u32), (1, 64), (7, 10), (64, 2), (100, 3)] {
        let x = rng.logic(w, 10);
        let ox = d.cl(&x, false);
        let ty = VType::int(w * n, false, true);
        let sr = d.sig(ty);
        b.op(
            e,
            Place::Sig(SigPlace::whole(sr)),
            MirOp::Repl { count: n },
            &[ox],
            ty,
        );
        cases.push(Case {
            r: sr,
            want: x.replicate(n).to_bits_string(),
            what: format!("repl {w}x{n}"),
        });
    }
    // 拡張・切り詰め。
    for (from, to) in [(8u32, 64u32), (8, 65), (63, 200), (100, 128), (1, 1000)] {
        for signed in [false, true] {
            let x = rng.logic(from, 5);
            let ox = d.cl(&x, signed);
            let ty = VType::int(to, false, true);
            let sr = d.sig(ty);
            b.op(
                e,
                Place::Sig(SigPlace::whole(sr)),
                MirOp::Extend { signed },
                &[ox],
                ty,
            );
            cases.push(Case {
                r: sr,
                want: x.resize(to, signed).to_bits_string(),
                what: format!("extend {from}->{to} signed {signed}"),
            });
            // 切り詰め (逆向き)。
            let y = rng.logic(to, 5);
            let oy = d.cl(&y, false);
            let tyf = VType::int(from, false, true);
            let st = d.sig(tyf);
            b.op(
                e,
                Place::Sig(SigPlace::whole(st)),
                MirOp::Truncate,
                &[oy],
                tyf,
            );
            cases.push(Case {
                r: st,
                want: y.resize(from, false).to_bits_string(),
                what: format!("truncate {to}->{from}"),
            });
        }
    }
    // 2 値の拡張 (2 値 → 4 値の結果)、4 値 → 2 値 (§6.11.2)。
    for w in [8u32, 64, 65, 300] {
        let xb = rng.bits(w);
        let oxb = d.cb(&xb, true);
        let ty4 = VType::int(w + 10, false, true);
        let sr = d.sig(ty4);
        b.op(
            e,
            Place::Sig(SigPlace::whole(sr)),
            MirOp::Extend { signed: true },
            &[oxb],
            ty4,
        );
        cases.push(Case {
            r: sr,
            want: xb.resize(w + 10, true).to_bits_string(),
            what: format!("extend 2-state {w}"),
        });
        let x = rng.logic(w, 30);
        let ox = d.cl(&x, false);
        let ty2 = VType::int(w, false, false);
        let s2 = d.sig(ty2);
        b.op(
            e,
            Place::Sig(SigPlace::whole(s2)),
            MirOp::ToTwoState,
            &[ox],
            ty2,
        );
        cases.push(Case {
            r: s2,
            want: x.to_two_state().to_bits_string(),
            what: format!("to_two_state {w}"),
        });
        let s4 = d.sig(VType::int(w, false, true));
        b.op(
            e,
            Place::Sig(SigPlace::whole(s4)),
            MirOp::ToFourState,
            &[Operand::Sig(SigPlace::whole(s2))],
            VType::int(w, false, true),
        );
        cases.push(Case {
            r: s4,
            want: LogicVec::from_two_state(&x.to_two_state()).to_bits_string(),
            what: format!("to_four_state {w}"),
        });
    }
    check_cases(d, b, cases);
}

/// 書き込み先と読み出し元が同じ信号 (`a = a + a`、`a = {a[63:0], a[127:64]}`) でも正しい
/// (オペランドは作業領域にコピーしてから計算する)。幅 128 と 60 の両方。
#[test]
fn dst_aliases_src() {
    let mut rng = Rng(0x1357_9bdf_2468_ace0);
    let mut d = DesignB::new();
    let mut b = BodyB::new();
    let e = BlockId::new(0);
    let mut cases = Vec::new();
    for w in [60u32, 128] {
        let ty = VType::int(w, false, true);
        let x = rng.logic(w, 0);
        let s = d.sig(ty);
        let ox = d.cl(&x, false);
        b.store(e, SigPlace::whole(s), ox);
        let a = Operand::Sig(SigPlace::whole(s));
        b.op(e, Place::Sig(SigPlace::whole(s)), MirOp::Add, &[a, a], ty);
        cases.push(Case {
            r: s,
            want: x.add(&x).to_bits_string(),
            what: format!("a = a + a (w{w})"),
        });
        // 半分ずつ入れ替える。
        let h = w / 2;
        let s2 = d.sig(ty);
        let ox = d.cl(&x, false);
        b.store(e, SigPlace::whole(s2), ox);
        let lo = Operand::Sig(SigPlace {
            slot: s2,
            sel: Sel {
                elem: None,
                bits: BitSel::Const { lo: 0, width: h },
            },
        });
        let hi = Operand::Sig(SigPlace {
            slot: s2,
            sel: Sel {
                elem: None,
                bits: BitSel::Const {
                    lo: i64::from(h),
                    width: w - h,
                },
            },
        });
        b.op(
            e,
            Place::Sig(SigPlace::whole(s2)),
            MirOp::Concat,
            &[lo, hi],
            ty,
        );
        let xl = x.resize(h, false);
        let xh = x
            .shr(&LogicVec::from_u64(32, u64::from(h)))
            .resize(w - h, false);
        cases.push(Case {
            r: s2,
            want: LogicVec::concat(&[&xl, &xh]).to_bits_string(),
            what: format!("swap halves (w{w})"),
        });
    }
    check_cases(d, b, cases);
}

/// 性質テスト (test-plan M1-TC74 の 1 万件): 幅ごとに 1000 件、ランダムな演算 (算術・ビット演算・
/// シフト・比較) とランダムな値 (X/Z の割合 0〜10%、4 値と 2 値) で、層 3 と一致する。
#[test]
fn random_ops_10k_match_layer3() {
    let mut rng = Rng(0x0123_4567_89ab_cdef);
    let mut total = 0usize;
    for &w in &WIDTHS {
        let mut d = DesignB::new();
        let mut b = BodyB::new();
        let e = BlockId::new(0);
        let mut cases = Vec::new();
        for k in 0..1000usize {
            let four = rng.below(4) != 0;
            let unk = if four { rng.below(11) } else { 0 };
            let kind = rng.below(4);
            if kind <= 1 {
                // 文脈決定の 2 項演算。
                let op = BIN_OPS[rng.below(BIN_OPS.len() as u64) as usize];
                if four {
                    let (x, y) = (rng.logic(w, unk), rng.logic(w, unk));
                    let ty = VType::int(w, false, true);
                    let (ox, oy) = (d.cl(&x, false), d.cl(&y, false));
                    let r = add_bin(&mut d, &mut b, ty, op, ox, oy, k);
                    cases.push(Case {
                        r,
                        want: bin4(op, &x, &y).to_bits_string(),
                        what: format!("w{w} #{k} {op:?}"),
                    });
                } else {
                    let (x, y) = (rng.bits(w), rng.bits(w));
                    let ty = VType::int(w, false, false);
                    let (ox, oy) = (d.cb(&x, false), d.cb(&y, false));
                    let r = add_bin(&mut d, &mut b, ty, op, ox, oy, k);
                    cases.push(Case {
                        r,
                        want: bin2(op, &x, &y).to_bits_string(),
                        what: format!("w{w} #{k} 2-state {op:?}"),
                    });
                }
            } else if kind == 2 {
                // シフト (4 値。シフト量は 8 ビット、X を含みうる)。
                let x = rng.logic(w, unk);
                let amt = rng.logic(8, unk);
                let ops = [
                    MirOp::Shl,
                    MirOp::Shr,
                    MirOp::Ashr { signed: true },
                    MirOp::Ashr { signed: false },
                ];
                let op = ops[rng.below(4) as usize];
                let ty = VType::int(w, false, true);
                let (ox, oa) = (d.cl(&x, false), d.cl(&amt, false));
                let sr = d.sig(ty);
                b.op(e, Place::Sig(SigPlace::whole(sr)), op, &[ox, oa], ty);
                let want = match op {
                    MirOp::Shl => x.shl(&amt),
                    MirOp::Shr => x.shr(&amt),
                    MirOp::Ashr { signed } => x.ashr(&amt, signed),
                    _ => unreachable!(),
                };
                cases.push(Case {
                    r: sr,
                    want: want.to_bits_string(),
                    what: format!("w{w} #{k} {op:?}"),
                });
            } else {
                // 比較 (結果は 1 ビット 4 値)。
                let (x, y) = (rng.logic(w, unk), rng.logic(w, unk));
                let signed = rng.next() & 1 == 1;
                let (op, want) = match rng.below(5) {
                    0 => (MirOp::Eq, x.logic_eq(&y)),
                    1 => (MirOp::Ne, x.logic_ne(&y)),
                    2 => (MirOp::Lt { signed }, x.lt(&y, signed)),
                    3 => (MirOp::Ge { signed }, x.ge(&y, signed)),
                    _ => (MirOp::CaseEq, bool_logic(x.case_eq(&y))),
                };
                let (ox, oy) = (d.cl(&x, false), d.cl(&y, false));
                let sr = d.sig(VType::LOGIC1);
                b.op(
                    e,
                    Place::Sig(SigPlace::whole(sr)),
                    op,
                    &[ox, oy],
                    VType::LOGIC1,
                );
                cases.push(Case {
                    r: sr,
                    want: want.to_char().to_string(),
                    what: format!("w{w} #{k} {op:?}"),
                });
            }
        }
        total += cases.len();
        check_cases(d, b, cases);
    }
    assert!(total >= 10_000);
}
