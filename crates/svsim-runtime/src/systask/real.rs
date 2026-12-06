//! 実数の書式 `%e %f %g` (IEEE 1800-2023 §21.2.1.2 表 21-2: C の `printf` と同じ。plan.md §6.4)。
//!
//! Rust の `format!` は `%g` が無く、指数の表記 (`1e20`) も C (`1e+20`) と違うので、桁の生成だけを
//! Rust に任せ (`{:.*}` と `{:.*e}`。どちらも 2 進の値を正確に 10 進にして最近接偶数で丸める。C の
//! `printf` (glibc) と同じ)、符号・指数・`%g` の選択・旗・幅は C の規則 (ISO C 7.21.6.1) どおりに組み立てる。
//!
//! - 旗: `-` (左寄せ)、`+` (正にも符号)、空白 (正なら空白)、`#` (小数点を必ず出す。`%g` は末尾の 0 を
//!   消さない)、`0` (符号の後を 0 で埋める。左寄せと無限大・NaN では無視)。
//! - 精度: 既定 6。`%g` の精度 0 は 1。
//! - 無限大・NaN: `inf`/`nan` (大文字の変換 `%E %G %F` なら `INF`/`NAN`)。負の NaN は `-nan` (glibc と同じ)。

use svsim_mir::fmt::{ConvSpec, FmtConv};

/// Rust の書式化に渡す精度の上限。`%f` の 2 進の値の正確な 10 進表示は小数点以下 1074 桁以内、
/// `%e` の有効桁は 767 桁以内なので、それより先は 0 を足すだけでよい。
const MAX_RUST_PREC: usize = 1100;

/// `v` (有限、非負) の小数点以下 `prec` 桁の固定小数点表示。
fn fixed(v: f64, prec: usize) -> String {
    let p = prec.min(MAX_RUST_PREC);
    let mut s = format!("{v:.p$}");
    s.extend(std::iter::repeat_n('0', prec - p));
    s
}

/// `v` (有限、非負) の指数表示の仮数 (小数点以下 `prec` 桁) と指数。
fn scientific(v: f64, prec: usize) -> (String, i32) {
    let p = prec.min(MAX_RUST_PREC);
    let s = format!("{v:.p$e}");
    let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
    let mut m = m.to_string();
    m.extend(std::iter::repeat_n('0', prec - p));
    (m, e.parse().unwrap_or(0))
}

/// C の指数部 (`e+05`、`E-100`)。
fn push_exp(out: &mut String, e: i32, upper: bool) {
    out.push(if upper { 'E' } else { 'e' });
    out.push(if e < 0 { '-' } else { '+' });
    let a = e.unsigned_abs();
    if a < 10 {
        out.push('0');
    }
    out.push_str(&a.to_string());
}

/// 小数点以下の末尾の 0 と、残った小数点を消す (`%g` で `#` が無いとき)。
fn strip_zeros(m: &mut String) {
    if m.contains('.') {
        while m.ends_with('0') {
            m.pop();
        }
        if m.ends_with('.') {
            m.pop();
        }
    }
}

/// 実数 `v` を C の `printf` の `%e %f %g` (`spec.conv`) と同じ規則で書式化して `out` に足す。
///
/// `spec.conv` が実数の変換でなければ `%g` として扱う。
pub fn format_real(out: &mut Vec<u8>, v: f64, spec: &ConvSpec) {
    let upper = spec.upper;
    let neg = v.is_sign_negative();
    let sign = if neg {
        "-"
    } else if spec.plus {
        "+"
    } else if spec.space {
        " "
    } else {
        ""
    };
    let a = v.abs();
    let mut body = String::new();
    let finite = a.is_finite();
    if !finite {
        let t = if a.is_nan() { "nan" } else { "inf" };
        body.push_str(&if upper {
            t.to_ascii_uppercase()
        } else {
            t.to_string()
        });
    } else {
        let prec = spec.precision.map_or(6, |p| p as usize);
        match spec.conv {
            FmtConv::Float => {
                body = fixed(a, prec);
                if spec.alt && prec == 0 {
                    body.push('.');
                }
            }
            FmtConv::Exp => {
                let (mut m, e) = scientific(a, prec);
                if spec.alt && prec == 0 {
                    m.push('.');
                }
                body = m;
                push_exp(&mut body, e, upper);
            }
            _ => {
                // %g (ISO C 7.21.6.1): P = 精度 (0 なら 1)。%e の精度 P-1 での指数 X について、
                // P > X >= -4 なら %f の精度 P-1-X、それ以外は %e の精度 P-1。# が無ければ末尾の 0 を消す。
                let p = if prec == 0 { 1 } else { prec };
                let (m, x) = scientific(a, p - 1);
                if x < p as i32 && x >= -4 {
                    let mut f = fixed(a, (p as i32 - 1 - x) as usize);
                    if spec.alt {
                        if !f.contains('.') {
                            f.push('.');
                        }
                    } else {
                        strip_zeros(&mut f);
                    }
                    body = f;
                } else {
                    let mut m = m;
                    if spec.alt {
                        if !m.contains('.') {
                            m.push('.');
                        }
                    } else {
                        strip_zeros(&mut m);
                    }
                    body = m;
                    push_exp(&mut body, x, upper);
                }
            }
        }
    }
    let len = sign.len() + body.len();
    let width = spec.width.unwrap_or(0) as usize;
    let pad = width.saturating_sub(len);
    if spec.left {
        out.extend_from_slice(sign.as_bytes());
        out.extend_from_slice(body.as_bytes());
        out.extend(std::iter::repeat_n(b' ', pad));
    } else if spec.zero_pad && finite {
        out.extend_from_slice(sign.as_bytes());
        out.extend(std::iter::repeat_n(b'0', pad));
        out.extend_from_slice(body.as_bytes());
    } else {
        out.extend(std::iter::repeat_n(b' ', pad));
        out.extend_from_slice(sign.as_bytes());
        out.extend_from_slice(body.as_bytes());
    }
}

#[cfg(test)]
#[allow(clippy::approx_constant)] // 3.14159 は test-plan TC69 の入力値。
mod tests {
    use super::*;
    use svsim_mir::fmt::{FmtPiece, FmtSyntax, parse_format};

    /// `printf(fmt, v)` 相当 (変換指定は 1 個だけ)。
    fn pf(fmt: &str, v: f64) -> String {
        let p = parse_format(fmt.as_bytes(), FmtSyntax::Runtime).unwrap();
        let mut out = Vec::new();
        for piece in &p.pieces {
            match piece {
                FmtPiece::Conv(c) => format_real(&mut out, v, c),
                FmtPiece::Text { start, len } => {
                    out.extend_from_slice(&p.text[*start as usize..(*start + *len) as usize])
                }
            }
        }
        String::from_utf8(out).unwrap()
    }

    /// ゴールドは C (glibc) の `printf` の結果 (C は呼ばず、値を直接書く。plan.md §13.3 T16)。
    #[test]
    fn printf_golden_basic() {
        let cases: &[(&str, f64, &str)] = &[
            ("%f", 1e20, "100000000000000000000.000000"),
            ("%e", 1e20, "1.000000e+20"),
            ("%g", 1e20, "1e+20"),
            ("%f", 0.1, "0.100000"),
            ("%e", 0.1, "1.000000e-01"),
            ("%g", 0.1, "0.1"),
            ("%f", -0.0, "-0.000000"),
            ("%e", -0.0, "-0.000000e+00"),
            ("%g", -0.0, "-0"),
            ("%f", 1.0 / 3.0, "0.333333"),
            ("%e", 1.0 / 3.0, "3.333333e-01"),
            ("%g", 1.0 / 3.0, "0.333333"),
            ("%f", 1e-7, "0.000000"),
            ("%e", 1e-7, "1.000000e-07"),
            ("%g", 1e-7, "1e-07"),
            ("%f", 123456789.0, "123456789.000000"),
            ("%e", 123456789.0, "1.234568e+08"),
            ("%g", 123456789.0, "1.23457e+08"),
            ("%f", 0.0, "0.000000"),
            ("%e", 0.0, "0.000000e+00"),
            ("%g", 0.0, "0"),
            ("%f", 3.14159, "3.141590"),
            ("%e", 3.14159, "3.141590e+00"),
            ("%g", 3.14159, "3.14159"),
        ];
        for &(f, v, want) in cases {
            assert_eq!(pf(f, v), want, "{f} {v:?}");
        }
    }

    #[test]
    fn printf_golden_width_prec_flags() {
        let cases: &[(&str, f64, &str)] = &[
            ("%10.3f", 3.14159, "     3.142"),
            ("%-10.3f", 3.14159, "3.142     "),
            ("%.3e", 12345.678, "1.235e+04"),
            ("%10.2e", -1.5, " -1.50e+00"),
            ("%.2f", 3.14159, "3.14"),
            ("%010.3f", -3.14159, "-00003.142"),
            ("%+e", 1.5, "+1.500000e+00"),
            ("% f", 1.5, " 1.500000"),
            ("%+.1f", -0.04, "-0.0"),
            ("%E", 1.5, "1.500000E+00"),
            ("%G", 1e-10, "1E-10"),
            ("%.0f", 0.5, "0"),
            ("%.0f", 1.5, "2"),
            ("%.0f", 2.5, "2"),
            ("%.0e", 12345.0, "1e+04"),
            ("%#.0f", 1.0, "1."),
            ("%#.0e", 1.0, "1.e+00"),
            ("%#g", 1.0, "1.00000"),
            ("%#g", 100000.0, "100000."),
            ("%e", 1e100, "1.000000e+100"),
            ("%e", 1e-300, "1.000000e-300"),
            ("%.10g", 1.0 / 3.0, "0.3333333333"),
            ("%.3g", 0.0001234, "0.000123"),
            ("%.20f", 0.1, "0.10000000000000000555"),
            ("%.17e", 0.1, "1.00000000000000006e-01"),
            ("%8.3g", 3.14159, "    3.14"),
            ("%-8g|", 2.5, "2.5     |"),
        ];
        for &(f, v, want) in cases {
            assert_eq!(pf(f, v), want, "{f} {v:?}");
        }
    }

    #[test]
    fn printf_golden_g_switch() {
        // %g の %f/%e の切り替え (ISO C 7.21.6.1: P > X >= -4)。
        let cases: &[(&str, f64, &str)] = &[
            ("%g", 100000.0, "100000"),
            ("%g", 1000000.0, "1e+06"),
            ("%g", 1e-4, "0.0001"),
            ("%g", 1e-5, "1e-05"),
            ("%g", 100.0, "100"),
            ("%g", 1e10, "1e+10"),
            ("%g", 0.0001, "0.0001"),
            // 999999.5 はちょうど半分で、最近接偶数の丸めで 1.00000e+06 になり、X = 6 なので %e。
            ("%g", 999999.5, "1e+06"),
            ("%g", 123456.0, "123456"),
            ("%g", 1234567.0, "1.23457e+06"),
            ("%.1g", 0.05, "0.05"),
            ("%.0g", 25.0, "2e+01"),
        ];
        for &(f, v, want) in cases {
            assert_eq!(pf(f, v), want, "{f} {v:?}");
        }
    }

    #[test]
    fn printf_golden_nonfinite() {
        assert_eq!(pf("%f", f64::INFINITY), "inf");
        assert_eq!(pf("%e", f64::NEG_INFINITY), "-inf");
        assert_eq!(pf("%g", f64::NAN), "nan");
        assert_eq!(pf("%G", f64::INFINITY), "INF");
        assert_eq!(pf("%08f", f64::INFINITY), "     inf");
        assert_eq!(pf("%+f", f64::INFINITY), "+inf");
        assert_eq!(pf("%-6f|", f64::NEG_INFINITY), "-inf  |");
    }

    #[test]
    fn huge_precision_pads_zeros() {
        let s = pf("%.1200f", 0.5);
        assert_eq!(s.len(), 2 + 1200);
        assert!(s.starts_with("0.5000"));
        assert!(s.bytes().skip(3).all(|c| c == b'0'));
    }
}
