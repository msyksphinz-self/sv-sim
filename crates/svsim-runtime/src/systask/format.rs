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
//!
//! 暫定の扱い:
//! - 実数を `%d` で表示: 最も近い整数 (0.5 は 0 から遠い方) にして 10 進。自動幅 (幅の指定なし) は
//!   最小の表示 (`%0d` と同じ) にする。`%b %o %h` も 64 ビットの整数にして表示する [要VCS確認 V-26]。
//! - 書式の無い実数の引数は `%g` [要VCS確認 V-26]。書式の無い整数の引数は既定の基数の自動幅 [V-23]。
//! - 整数を `%e %f %g` で表示: 実数に変換する (§6.12.1。X/Z は 0)。
//! - 空の引数は空白 1 文字 (T14a の決定)。変換指定に空の引数を充てた場合も空白 1 文字。
//! - `%s %c %m` の幅: 指定があれば右寄せ (旗 `-` なら左寄せ) で空白を足す。

use svsim_common::{Interner, Symbol};
use svsim_logic::fmt::{FieldWidth, FmtRadix};
use svsim_mir::fmt::{ConvSpec, FmtConv, FmtItem, FormatSpec};
use svsim_mir::{InstId, MirDesign, MirScopeId, TimeExp, VType};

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
    /// 名前の表 (`%m`)。`None` なら名前を `sym#<番号>` で出す (runtime はまだ名前の表を持たない。
    /// M1-T16 の未解決事項)。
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

/// 実数を整数の変換 (`%b %o %d %h`) で表示する: 最も近い整数 (64 ビット符号付き) にする [V-26]。
fn push_real_as_int(out: &mut Vec<u8>, v: f64, radix: FmtRadix, spec: &ConvSpec) {
    let i = if v.is_finite() { v.round() as i64 } else { 0 };
    let words = [i as u64];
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

/// 変換指定 1 個を引数 `arg` で表示する。
fn push_conv(
    env: &FmtEnv<'_>,
    out: &mut Vec<u8>,
    spec: &ConvSpec,
    arg: Option<&SysArgValue<'_>>,
) -> Result<(), RuntimeError> {
    if spec.conv == FmtConv::Module {
        let p = scope_path(env.design, env.inst, env.scope, env.names);
        pad(out, p.as_bytes(), spec.width, spec.left);
        return Ok(());
    }
    if !spec.conv.m1_supported() {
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
        SysArgValue::Scope(s) => {
            let p = scope_path(env.design, env.inst, *s, env.names);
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
        // Module は上で処理した。M1 で実行しないものは m1_supported で弾いた。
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
        SysArgValue::Scope(s) => {
            out.extend_from_slice(scope_path(env.design, env.inst, *s, env.names).as_bytes())
        }
        SysArgValue::Empty => out.push(b' '),
    }
}

/// 解析済みの書式 `spec` を引数 `args` (書式の対象の引数だけ。`$swrite` なら出力先の後から) で埋めて、
/// `out` に足す (§21.2.1)。
pub fn format_spec(
    env: &FmtEnv<'_>,
    spec: &FormatSpec,
    args: &[SysArgValue<'_>],
    out: &mut Vec<u8>,
) -> Result<(), RuntimeError> {
    for item in &spec.items {
        match *item {
            FmtItem::Text { start, len } => out.extend_from_slice(spec.text_of(start, len)),
            FmtItem::Conv { spec: c, arg } => {
                let a = arg.and_then(|i| args.get(i as usize));
                push_conv(env, out, &c, a)?;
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

/// 書式 ([`FormatSpec`]) の無い呼び出しの簡易表示: 引数を空白 1 個で区切り、整数は既定の基数の最小の表示
/// (`%0d` 等)、実数は `%g`、文字列はそのまま、空の引数は何も出さない。
///
/// mirgen は表示系のタスクに必ず [`FormatSpec`] を付ける (検証器が `Inst::SysTask` で検査する) ので、
/// これは手で組んだ MIR (runtime の単体テスト) 用。
pub fn format_plain(
    env: &FmtEnv<'_>,
    radix: FmtRadix,
    args: &[SysArgValue<'_>],
    out: &mut Vec<u8>,
) {
    let min0 = ConvSpec {
        conv: FmtConv::Dec,
        width: Some(0),
        ..default_g()
    };
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            out.push(b' ');
        }
        match a {
            SysArgValue::Value(v) if v.ty.is_int() => {
                with_int(a, |x| push_int(out, &x, radix, Some(&min0)));
            }
            SysArgValue::Value(v) if v.ty == VType::Real => {
                format_real(out, v.real().unwrap_or(0.0), &default_g());
            }
            SysArgValue::Value(_) | SysArgValue::Empty => {}
            _ => push_default(env, out, radix, a),
        }
    }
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
