//! 表示の書式化: 値 → バイト列 (IEEE 1800-2023 §21.2.1、plan.md §6.4)。
//!
//! 書式文字列の解析は svsim-mir の [`FormatSpec`] (M1-T14a)。ここは解析済みの項目を順に値で埋める。
//!
//! | 変換 | 表示 |
//! |---|---|
//! | `%b %o %d %h` | M0 §3.9 の規則 (`svsim_logic::fmt::format_int`)。旗 `-` は左寄せ (整数にも許す。T14a の決定) |
//! | `%c` | 下位 8 ビットの文字 (X/Z のビットは 0。[要VCS確認 V-34]) |
//! | `%s` | 8 ビットずつの文字。先頭の 0 のバイトは空白、途中の 0 のバイトは出さない。`%0s` は先頭の 0 のバイトも出さない ([要VCS確認 V-34]) |
//! | `%t` | `$timeformat` (§20.4.2) |
//! | `%e %f %g` | C の `printf` と同じ ([`super::real`]) |
//! | `%m` | 階層名 (§21.2.1.6) |
//! | `%v` | 1 ビットごとの強度の 3 文字 ([`format_strength`])。ベクタは MSB から空白区切り (§21.2.1.5。[要VCS確認 V-80]) |
//!
//! 暫定の扱い:
//! - 実数を `%d` で表示: 最も近い整数 (0.5 は 0 から遠い方) にして 10 進。自動幅 (幅の指定なし) は
//!   最小の表示 (`%0d` と同じ) にする。`%b %o %h` も 64 ビットの整数にして表示する [要VCS確認 V-26]。
//! - 書式の無い実数の引数は `%g` [要VCS確認 V-26]。書式の無い整数の引数は既定の基数の自動幅 [V-23]。
//! - 整数を `%e %f %g` で表示: 実数に変換する (§6.12.1。X/Z は 0)。
//! - 空の引数は空白 1 文字 (T14a の決定)。変換指定に空の引数を充てた場合も空白 1 文字。
//! - `%v` の引数が信号とその定数の選択 ([`SysArgValue::Strength`]) でなければ「4 値 + strong」(z は `HiZ`。M2 plan §3.7)。
//! - `%s %c %m %v` の幅: 指定があれば右寄せ (旗 `-` なら左寄せ) で空白を足す。

use svsim_common::{Interner, Symbol};
use svsim_logic::Logic;
use svsim_logic::fmt::{FieldWidth, FmtRadix};
use svsim_logic::strength::{DriveStrength, SVal, format_strength};
use svsim_mir::fmt::{ConvSpec, FmtConv, FmtItem, FormatSpec};
use svsim_mir::{InstId, MirDesign, MirScopeId, SignalId, TimeExp};

use crate::codes;
use crate::ctx::{RuntimeError, SysArgValue};
use crate::systask::real::format_real;
use crate::systask::time::{TimeFormat, format_time_int, format_time_real, format_time_text};
use crate::systask::value::{IntRef, arg_f64, arg_i128, with_int};

/// 書式化に使う環境 (呼び出し箇所と `$timeformat` の設定)。
#[derive(Clone, Copy, Debug)]
pub struct FmtEnv<'a> {
    /// 設計。
    pub design: &'a MirDesign,
    /// 呼び出したインスタンス (`%t` の単位、`%m`)。
    pub inst: InstId,
    /// 呼び出し箇所のスコープ (`%m`)。
    pub scope: MirScopeId,
    /// `$timeformat` の設定 (§20.4.2)。
    pub timeformat: &'a TimeFormat,
    /// 名前の表 (`%m`)。`None` なら名前を `sym#<番号>` で出す ([`crate::RtCtx::names`]。M1-T23)。
    pub names: Option<&'a Interner>,
}

impl FmtEnv<'_> {
    /// 呼んだモジュールの時間の単位 (§20.3)。
    pub fn module_unit(&self) -> TimeExp {
        module_unit(self.design, self.inst)
    }
}

/// インスタンス `inst` のモジュールの時間の単位。範囲外なら全体の精度。
pub fn module_unit(design: &MirDesign, inst: InstId) -> TimeExp {
    design
        .insts
        .get(inst)
        .and_then(|i| design.specs.get(i.spec))
        .map_or(design.time_precision, |s| s.timescale.unit)
}

/// 名前 (表が無ければ `sym#<番号>`)。
pub fn sym_name(names: Option<&Interner>, s: Symbol) -> String {
    match names {
        Some(n) => n.resolve(s).to_string(),
        None => format!("sym#{}", s.as_u32()),
    }
}

/// `%m` の階層名 (§21.2.1.6): インスタンスの階層名 + 特殊化の中の相対スコープ (名前付きブロック・
/// サブルーチン) の名前を `.` でつなぐ (plan.md §5.1)。[要VCS確認 V-33]
pub fn scope_path(
    design: &MirDesign,
    inst: InstId,
    scope: MirScopeId,
    names: Option<&Interner>,
) -> String {
    let mut s = match design.insts.get(inst) {
        Some(i) => sym_name(names, i.hier_name),
        None => String::from("?"),
    };
    let mut chain = Vec::new();
    let mut cur = Some(scope);
    while let Some(id) = cur {
        let Some(si) = design.scopes.get(id) else {
            break;
        };
        if let Some(n) = si.name {
            chain.push(n);
        }
        cur = si.parent;
    }
    for n in chain.into_iter().rev() {
        s.push('.');
        s.push_str(&sym_name(names, n));
    }
    s
}

fn err(message: String) -> RuntimeError {
    RuntimeError::Other {
        code: codes::RT0009,
        message,
    }
}

/// 幅 `width` に空白で寄せる。
fn pad(out: &mut Vec<u8>, s: &[u8], width: Option<u32>, left: bool) {
    let n = width.unwrap_or(0) as usize;
    let p = n.saturating_sub(s.len());
    if left {
        out.extend_from_slice(s);
        out.extend(std::iter::repeat_n(b' ', p));
    } else {
        out.extend(std::iter::repeat_n(b' ', p));
        out.extend_from_slice(s);
    }
}

/// 整数を基数 `radix` で表示する (M0 §3.9 の規則 + 旗 `-`)。
fn push_int(out: &mut Vec<u8>, x: &IntRef<'_>, radix: FmtRadix, spec: Option<&ConvSpec>) {
    let mut s = String::new();
    let (width, left) = match spec {
        Some(c) => (c.width, c.left),
        None => (None, false),
    };
    if !left {
        let fw = spec.map_or(FieldWidth::Auto, ConvSpec::field_width);
        x.format(&mut s, radix, fw);
        out.extend_from_slice(s.as_bytes());
        return;
    }
    match width {
        None => {
            // 自動幅で左寄せ: 10 進の先頭の空白を後ろに回す (2/8/16 進の先頭の 0 は値の一部)。
            x.format(&mut s, radix, FieldWidth::Auto);
            let t = s.trim_start_matches(' ');
            pad(out, t.as_bytes(), Some(s.len() as u32), true);
        }
        Some(w) => {
            x.format(
                &mut s,
                radix,
                FieldWidth::Min {
                    width: 0,
                    zero_pad: false,
                },
            );
            pad(out, s.as_bytes(), Some(w), true);
        }
    }
}

/// 実数に最も近い整数 [V-26]。無限大・NaN は 0。
fn real_to_i64(v: f64) -> i64 {
    if v.is_finite() { v.round() as i64 } else { 0 }
}

/// 実数を整数の変換 (`%b %o %d %h`) で表示する: 最も近い整数 (64 ビット符号付き) にする [V-26]。
fn push_real_as_int(out: &mut Vec<u8>, v: f64, radix: FmtRadix, spec: &ConvSpec) {
    let words = [real_to_i64(v) as u64];
    let x = IntRef {
        width: 64,
        signed: true,
        a: &words,
        b: None,
    };
    let mut c = *spec;
    if c.width.is_none() {
        c.width = Some(0);
    }
    push_int(out, &x, radix, Some(&c));
}

/// `%s` (§21.2.1.7 (記憶)): 値を 8 ビットずつの文字にする [V-34]。
fn push_str_value(out: &mut Vec<u8>, x: &IntRef<'_>, spec: &ConvSpec) {
    let bytes = x.bytes();
    let lead = bytes.iter().take_while(|&&c| c == 0).count();
    let mut s = Vec::with_capacity(bytes.len());
    if spec.width.is_none() {
        s.extend(std::iter::repeat_n(b' ', lead));
    }
    s.extend(bytes[lead..].iter().copied().filter(|&c| c != 0));
    pad(out, &s, spec.width, spec.left);
}

/// 既定の `%g` の変換指定 (書式の無い実数の引数)。
fn default_g() -> ConvSpec {
    ConvSpec {
        conv: FmtConv::General,
        upper: false,
        width: None,
        zero_pad: false,
        left: false,
        plus: false,
        space: false,
        alt: false,
        precision: None,
        pos: 0,
    }
}

/// 信号 (配列なら要素の通し番号) のビットの強度付きの値を読む関数 ([`format_spec`] に渡す)。範囲外の
/// 要素・ビットは無効な読みの値を返すこと (§11.5.1)。
pub type StrengthReader<'a> = dyn Fn(SignalId, Option<u64>, i64) -> SVal + 'a;

/// `%v` (§21.2.1.5): `bits` (MSB から) を空白区切りで表示する [V-80]。
fn push_strengths(out: &mut Vec<u8>, bits: impl Iterator<Item = SVal>, spec: &ConvSpec) {
    let mut s = String::new();
    for (i, v) in bits.enumerate() {
        if i > 0 {
            s.push(' ');
        }
        format_strength(v, &mut s);
    }
    pad(out, s.as_bytes(), spec.width, spec.left);
}

/// `%v` の引数 `arg` を表示する。強度付きの場所でない値は「4 値 + strong」。実数は `%b` と同じく整数にする。
fn push_strength_arg(
    out: &mut Vec<u8>,
    spec: &ConvSpec,
    arg: &SysArgValue<'_>,
    strength: &StrengthReader<'_>,
) {
    let ints = |out: &mut Vec<u8>, x: &IntRef<'_>| {
        let bit = |p: &[u64], i: u32| p[(i / 64) as usize] >> (i % 64) & 1 == 1;
        let sval = |i: u32| {
            let v = match (x.b.is_some_and(|b| bit(b, i)), bit(x.a, i)) {
                (false, false) => Logic::L0,
                (false, true) => Logic::L1,
                (true, false) => Logic::Z,
                (true, true) => Logic::X,
            };
            SVal::from_logic(v, DriveStrength::STRONG)
        };
        push_strengths(out, (0..x.width).rev().map(sval), spec);
    };
    match *arg {
        SysArgValue::Strength {
            sig,
            elem,
            bit_lo,
            width,
        } => {
            let bits = (0..width).rev();
            let read = |i: u32| strength(sig, elem, bit_lo.saturating_add(i64::from(i)));
            push_strengths(out, bits.map(read), spec);
        }
        SysArgValue::Value(v) if v.real().is_some() => {
            let words = [real_to_i64(v.real().unwrap_or(0.0)) as u64];
            ints(
                out,
                &IntRef {
                    width: 64,
                    signed: true,
                    a: &words,
                    b: None,
                },
            );
        }
        _ => {
            with_int(arg, |x| ints(out, &x));
        }
    }
}

/// 変換指定 1 個を引数 `arg` で表示する。
fn push_conv(
    env: &FmtEnv<'_>,
    strength: &StrengthReader<'_>,
    out: &mut Vec<u8>,
    spec: &ConvSpec,
    arg: Option<&SysArgValue<'_>>,
) -> Result<(), RuntimeError> {
    if spec.conv == FmtConv::Module {
        let p = scope_path(env.design, env.inst, env.scope, env.names);
        pad(out, p.as_bytes(), spec.width, spec.left);
        return Ok(());
    }
    if !spec.conv.m1_supported() && spec.conv != FmtConv::Strength {
        return Err(RuntimeError::Other {
            code: codes::UN5001,
            message: format!(
                "format specification '%{}' is not supported yet",
                spec.conv.letter()
            ),
        });
    }
    let Some(arg) = arg else {
        return Err(err(format!(
            "missing argument for format specification '%{}'",
            spec.conv.letter()
        )));
    };
    match arg {
        SysArgValue::Empty => {
            out.push(b' ');
            return Ok(());
        }
        SysArgValue::Scope { inst, scope } => {
            let p = scope_path(env.design, *inst, *scope, env.names);
            pad(out, p.as_bytes(), spec.width, spec.left);
            return Ok(());
        }
        _ => {}
    }
    let real = match arg {
        SysArgValue::Value(v) => v.real(),
        _ => None,
    };
    match spec.conv {
        FmtConv::Bin | FmtConv::Oct | FmtConv::Dec | FmtConv::Hex => {
            let radix = spec.conv.radix().unwrap_or(FmtRadix::Dec);
            if let Some(r) = real {
                push_real_as_int(out, r, radix, spec);
            } else {
                with_int(arg, |x| push_int(out, &x, radix, Some(spec)));
            }
        }
        FmtConv::Char => {
            let c = match real {
                Some(r) => (if r.is_finite() { r.round() as i64 } else { 0 }) as u8,
                None => with_int(arg, |x| x.low_byte()).unwrap_or(0),
            };
            pad(out, &[c], spec.width, spec.left);
        }
        FmtConv::Str => match (arg, real) {
            (SysArgValue::Str(s), _) => pad(out, s, spec.width, spec.left),
            (_, Some(r)) => format_real(out, r, &default_g()),
            _ => {
                with_int(arg, |x| push_str_value(out, &x, spec));
            }
        },
        FmtConv::Time => {
            let tf = env.timeformat;
            let unit = env.module_unit();
            if let Some(r) = real {
                format_time_real(out, r, unit, tf, spec.width, spec.left);
            } else if let Some(v) = arg_i128(arg) {
                format_time_int(out, v, unit, tf, spec.width, spec.left);
            } else if with_int(arg, |x| x.has_unknown()).unwrap_or(false) {
                // X/Z を含む値: 10 進の最小の表示 (`x`、`X` 等) に接尾辞を付ける。
                let mut s = String::new();
                with_int(arg, |x| {
                    x.format(
                        &mut s,
                        FmtRadix::Dec,
                        FieldWidth::Min {
                            width: 0,
                            zero_pad: false,
                        },
                    )
                });
                format_time_text(out, s.as_bytes(), tf, spec.width, spec.left);
            } else {
                // 128 ビットに収まらない値: 実数で表示する。
                let f = with_int(arg, |x| x.to_f64()).unwrap_or(0.0);
                format_time_real(out, f, unit, tf, spec.width, spec.left);
            }
        }
        FmtConv::Exp | FmtConv::Float | FmtConv::General => {
            let v = arg_f64(arg).unwrap_or(0.0);
            format_real(out, v, spec);
        }
        FmtConv::Strength => push_strength_arg(out, spec, arg, strength),
        // Module は上で処理した。まだ実行しないものは上で弾いた。
        _ => {}
    }
    Ok(())
}

/// 書式の無い引数を既定の基数で表示する (§21.2.1。自動幅 [V-23]、実数は `%g` [V-26])。
fn push_default(env: &FmtEnv<'_>, out: &mut Vec<u8>, radix: FmtRadix, arg: &SysArgValue<'_>) {
    match arg {
        SysArgValue::Value(v) => {
            if let Some(r) = v.real() {
                format_real(out, r, &default_g());
            } else {
                with_int(arg, |x| push_int(out, &x, radix, None));
            }
        }
        SysArgValue::Str(s) => out.extend_from_slice(s),
        SysArgValue::Scope { inst, scope } => {
            out.extend_from_slice(scope_path(env.design, *inst, *scope, env.names).as_bytes())
        }
        SysArgValue::Empty => out.push(b' '),
        // 書き戻し・メモリ・信号の参照・`%v` 以外の位置の強度の引数は書式の対象にならない (検証器の規則)。
        SysArgValue::Out(_)
        | SysArgValue::Mem(_)
        | SysArgValue::Sig { .. }
        | SysArgValue::Strength { .. } => {}
    }
}

/// 解析済みの書式 `spec` を引数 `args` (書式の対象の引数だけ。`$swrite` なら出力先の後から) で埋めて、
/// `out` に足す (§21.2.1)。`strength` は `%v` の強度付きの場所を読む。
pub fn format_spec(
    env: &FmtEnv<'_>,
    strength: &StrengthReader<'_>,
    spec: &FormatSpec,
    args: &[SysArgValue<'_>],
    out: &mut Vec<u8>,
) -> Result<(), RuntimeError> {
    for item in &spec.items {
        match *item {
            FmtItem::Text { start, len } => out.extend_from_slice(spec.text_of(start, len)),
            FmtItem::Conv { spec: c, arg } => {
                let a = arg.and_then(|i| args.get(i as usize));
                push_conv(env, strength, out, &c, a)?;
            }
            FmtItem::Arg { arg } => {
                let Some(a) = args.get(arg as usize) else {
                    return Err(err(format!("format argument #{arg} is missing")));
                };
                push_default(env, out, spec.default_radix, a);
            }
            FmtItem::Empty { .. } => out.push(b' '),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_justified_int() {
        let w = [5u64, 0];
        let x = IntRef {
            width: 8,
            signed: false,
            a: &w[..1],
            b: Some(&w[1..]),
        };
        let mut c = default_g();
        c.conv = FmtConv::Dec;
        c.left = true;
        let mut o = Vec::new();
        push_int(&mut o, &x, FmtRadix::Dec, Some(&c));
        assert_eq!(o, b"5  ");
        c.width = Some(4);
        let mut o = Vec::new();
        push_int(&mut o, &x, FmtRadix::Dec, Some(&c));
        assert_eq!(o, b"5   ");
        let mut o = Vec::new();
        push_int(&mut o, &x, FmtRadix::Hex, Some(&c));
        assert_eq!(o, b"5   ");
    }

    #[test]
    fn str_value_leading_zero_bytes() {
        // reg [8*4:1] s = "ab" → "  ab" (先頭の 0 のバイトは空白 [V-34])、%0s → "ab"。
        let w = [0x6162u64, 0];
        let x = IntRef {
            width: 32,
            signed: false,
            a: &w[..1],
            b: Some(&w[1..]),
        };
        let mut c = default_g();
        c.conv = FmtConv::Str;
        let mut o = Vec::new();
        push_str_value(&mut o, &x, &c);
        assert_eq!(o, b"  ab");
        c.width = Some(0);
        let mut o = Vec::new();
        push_str_value(&mut o, &x, &c);
        assert_eq!(o, b"ab");
        c.width = Some(5);
        let mut o = Vec::new();
        push_str_value(&mut o, &x, &c);
        assert_eq!(o, b"   ab");
    }
}
