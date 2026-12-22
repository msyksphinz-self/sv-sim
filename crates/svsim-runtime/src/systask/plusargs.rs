//! `$test$plusargs` / `$value$plusargs` (IEEE 1800-2023 §21.6)。
//!
//! plusargs はコマンド行の `+` で始まる引数から `+` を除いた文字列 (`SimOptions::plusargs`、コマンド行の順)。
//!
//! - `$test$plusargs(s)`: `s` で始まる plusarg があれば真 (§21.6: plusarg の先頭が `s` と一致すればよい。
//!   `+HELLOWORLD` は `"HELLO"` に一致する)。
//! - `$value$plusargs(fmt, v)`: `fmt` の最初の `%` より前の部分で始まる最初の plusarg を探し、残りの文字列を
//!   変換指定 (`%d %o %h %x %b %e %f %g %s`) で変換して `v` に書く。見つからなければ 0 を返し `v` は変えない。
//!
//! # 変換の規則 (§21.6 (記憶)。マネージャ決定 2026-12-22、M2-T11e)
//! 前置部が一致したら、変換の結果によらず 0 以外を返す。
//!
//! | 残りの文字列 | 結果 |
//! |---|---|
//! | 空 | 0 (`%s` は空の文字列) |
//! | その変換で使えない文字がある、数字が 1 つも無い (`-`、`_`) | 全ビット x (`'bx`) |
//! | `%b`/`%o`/`%h`/`%x`: 数字、`x`・`z` (大文字も)、`_` | 整数リテラルの桁と同じ (`x`・`z` は 1 桁分のビット) |
//! | `%d`: 数字と `_` | 10 進の値 |
//! | `%d`: `x` か `z` が 1 つだけ (と `_`) | 全ビット x か z (`'dx`、`'dz` と同じ) |
//! | `%e`/`%f`/`%g`: 実数 | 整数の変数には丸めて書く (§6.12.1) |
//!
//! - 整数の変換は、先頭に符号を 1 つ書ける。`-` は 2 の補数にする (x・z の桁を含めば全ビット x)。
//! - 変数が広ければ 0 で埋め (x・z の桁でも)、狭ければ上位を捨てる。負の値も同じで、変数の幅の 2 の補数になる。
//! - 2 値の変数では x・z のビットは 0 (§6.11.2)。実数の変数は x を表せないので、整数の変換では x・z のビットを 0 と
//!   みなし、使えない文字があれば 0.0。実数の変換では、実数として読める所まで (`9.825units` は 9.825)。
//! - `0x` の前置は特別扱いしない。`%h` の `x` は桁なので、`+v=0xff` は `'h0xff` (桁の 1 つが x)。\[要VCS確認 V-74\]

use svsim_logic::{top_mask, words_for};
use svsim_mir::VType;

use crate::ctx::ValueMut;
use crate::systask::value::{write_f64, write_string};

/// `$test$plusargs(name)` (§21.6)。
pub fn test_plusargs(plusargs: &[String], name: &[u8]) -> bool {
    plusargs.iter().any(|p| p.as_bytes().starts_with(name))
}

/// `$value$plusargs` の変換の種類。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PlusConv {
    /// `%d`。
    Dec,
    /// `%o`。
    Oct,
    /// `%h`、`%x`。
    Hex,
    /// `%b`。
    Bin,
    /// `%e %f %g`。
    Real,
    /// `%s`。
    Str,
}

/// `$value$plusargs` の書式を (前置部, 変換) に分ける。変換指定が無い・未知なら `None`。
///
/// 幅 (`%0d`、`%5d`) は読み飛ばす。
pub fn parse_plus_format(fmt: &[u8]) -> Option<(&[u8], PlusConv)> {
    let pct = fmt.iter().position(|&c| c == b'%')?;
    let mut i = pct + 1;
    while fmt.get(i).is_some_and(|c| c.is_ascii_digit()) {
        i += 1;
    }
    let conv = match fmt.get(i)?.to_ascii_lowercase() {
        b'd' => PlusConv::Dec,
        b'o' => PlusConv::Oct,
        b'h' | b'x' => PlusConv::Hex,
        b'b' => PlusConv::Bin,
        b'e' | b'f' | b'g' => PlusConv::Real,
        b's' => PlusConv::Str,
        _ => return None,
    };
    Some((&fmt[..pct], conv))
}

/// `fmt` の前置部で始まる最初の plusarg の残りの部分。
pub fn find_plusarg<'p>(plusargs: &'p [String], prefix: &[u8]) -> Option<&'p [u8]> {
    plusargs
        .iter()
        .map(|p| p.as_bytes())
        .find(|p| p.starts_with(prefix))
        .map(|p| &p[prefix.len()..])
}

/// 整数の変換の結果。幅は変数の幅 (実数の変数なら桁が全部入る幅) で、値はプレーン分離。
struct Digits {
    a: Vec<u64>,
    b: Vec<u64>,
}

/// 整数の変換 (モジュールの doc)。使えない文字があるか、数字が無ければ `None`。
fn parse_int(s: &[u8], radix: u32, width: u32) -> Option<Digits> {
    let nw = words_for(width);
    let zero = || Digits {
        a: vec![0; nw],
        b: vec![0; nw],
    };
    if s.is_empty() {
        return Some(zero());
    }
    let (neg, digits) = match s[0] {
        b'-' => (true, &s[1..]),
        b'+' => (false, &s[1..]),
        _ => (false, s),
    };
    let mut digits = digits.iter().filter(|&&c| c != b'_').peekable();
    digits.peek()?;
    let mut v = zero();
    if radix == 10 {
        for (i, &c) in digits.clone().enumerate() {
            let only = i == 0 && digits.clone().count() == 1;
            match c.to_ascii_lowercase() {
                b'0'..=b'9' => mul_add(&mut v.a, 10, u64::from(c - b'0')),
                b'x' if only => {
                    v.a.fill(u64::MAX);
                    v.b.fill(u64::MAX);
                }
                b'z' if only => v.b.fill(u64::MAX),
                _ => return None,
            }
        }
    } else {
        let ones = u64::from(radix) - 1;
        for &c in digits {
            let (a, b) = match c.to_ascii_lowercase() {
                b'x' => (ones, ones),
                b'z' => (0, ones),
                c => (u64::from((c as char).to_digit(radix)?), 0),
            };
            mul_add(&mut v.a, radix, a);
            mul_add(&mut v.b, radix, b);
        }
    }
    if neg {
        if v.b.iter().any(|&w| w != 0) {
            return None; // 不定の桁を含む値の符号の反転は全ビット x (§11.4.3)
        }
        let mut carry = true;
        for w in &mut v.a {
            (*w, carry) = (!*w).overflowing_add(u64::from(carry));
        }
    }
    Some(v)
}

/// `a = a * radix + d` (ワード列の幅で折り返す)。
fn mul_add(a: &mut [u64], radix: u32, d: u64) {
    let mut carry = u128::from(d);
    for w in a {
        let x = u128::from(*w) * u128::from(radix) + carry;
        *w = x as u64;
        carry = x >> 64;
    }
}

/// 整数の変換をして `dst` に書く。
fn write_int(dst: &mut ValueMut<'_>, s: &[u8], radix: u32) {
    let VType::Int {
        width, four_state, ..
    } = dst.ty
    else {
        return write_f64(dst, int_as_real(s, radix));
    };
    let nw = words_for(width);
    let (mut a, mut b) = match parse_int(s, radix, width) {
        Some(d) => (d.a, d.b),
        None => (vec![u64::MAX; nw], vec![u64::MAX; nw]),
    };
    if !four_state {
        for (a, b) in a.iter_mut().zip(&b) {
            *a &= !*b;
        }
    }
    for p in [&mut a, &mut b] {
        if let Some(l) = p.last_mut() {
            *l &= top_mask(width);
        }
    }
    dst.words[..nw].copy_from_slice(&a);
    if four_state {
        dst.words[nw..2 * nw].copy_from_slice(&b);
    }
}

/// 整数の変換の結果を、実数の変数に書く値にする。
fn int_as_real(s: &[u8], radix: u32) -> f64 {
    if parse_int(s, radix, 1).is_none() {
        return 0.0;
    }
    let v = s
        .iter()
        .filter(|c| !matches!(c, b'_' | b'-' | b'+'))
        .fold(0.0, |v, &c| {
            // x・z の桁は 0 とみなす。
            let d = (c as char).to_digit(radix).unwrap_or(0);
            v * f64::from(radix) + f64::from(d)
        });
    if s.first() == Some(&b'-') { -v } else { v }
}

/// 実数として読める最長の前置部の値と長さ。
fn parse_real(s: &[u8]) -> (f64, usize) {
    let text = std::str::from_utf8(s).unwrap_or("");
    (1..=text.len())
        .rev()
        .find_map(|n| Some((text.get(..n)?.parse().ok()?, n)))
        .unwrap_or((0.0, 0))
}

/// `$value$plusargs` の変換: plusarg の残りの文字列 `rest` を `conv` で変換して `dst` に書く (§21.6。規則はモジュールの
/// doc)。
pub fn convert_plus_value(dst: &mut ValueMut<'_>, rest: &[u8], conv: PlusConv) {
    match conv {
        PlusConv::Dec => write_int(dst, rest, 10),
        PlusConv::Oct => write_int(dst, rest, 8),
        PlusConv::Hex => write_int(dst, rest, 16),
        PlusConv::Bin => write_int(dst, rest, 2),
        PlusConv::Real => {
            let (v, n) = parse_real(rest);
            if n < rest.len() && dst.ty.is_int() {
                // 使えない文字がある。
                return write_int(dst, b"x", 10);
            }
            write_f64(dst, v);
        }
        PlusConv::Str => write_string(dst, rest),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn test_plusargs_prefix() {
        let p = args(&["foo", "bar=5", "HELLOWORLD"]);
        assert!(test_plusargs(&p, b"foo"));
        assert!(!test_plusargs(&p, b"baz"));
        assert!(test_plusargs(&p, b"HELLO"));
        assert!(test_plusargs(&p, b"bar"));
    }

    fn conv(v: &str, f: &str, ty: VType) -> Option<Vec<u64>> {
        let p = args(&["foo", v]);
        let (pre, c) = parse_plus_format(f.as_bytes()).unwrap();
        let rest = find_plusarg(&p, pre)?;
        let mut w = vec![0u64; ty.storage_words() as usize];
        convert_plus_value(&mut ValueMut::new(ty, &mut w), rest, c);
        Some(w)
    }

    #[test]
    fn value_plusargs_conversions() {
        let i = VType::INTEGER;
        assert_eq!(conv("bar=5", "bar=%d", i), Some(vec![5, 0]));
        assert_eq!(conv("bar=-3", "bar=%d", i), Some(vec![0xffff_fffd, 0]));
        assert_eq!(conv("bar=ff", "bar=%h", i), Some(vec![0xff, 0]));
        assert_eq!(conv("bar=FF", "bar=%x", i), Some(vec![0xff, 0]));
        assert_eq!(conv("bar=17", "bar=%o", i), Some(vec![0o17, 0]));
        assert_eq!(conv("bar=1010", "bar=%b", i), Some(vec![0b1010, 0]));
        assert_eq!(conv("bar=5", "baz=%d", i), None);
        assert_eq!(
            conv("bar=2.5", "bar=%f", VType::Real),
            Some(vec![2.5f64.to_bits()])
        );
        assert_eq!(
            conv("bar=7", "bar=%d", VType::Real),
            Some(vec![7.0f64.to_bits()])
        );
        assert_eq!(
            conv("name=ab", "name=%s", VType::int(32, false, true)),
            Some(vec![0x6162, 0])
        );
        // 2 値・64 ビット超。
        assert_eq!(
            conv(
                "w=123456789012345678901234567890",
                "w=%d",
                VType::int(128, false, false)
            ),
            Some(vec![
                (123456789012345678901234567890u128 & u128::from(u64::MAX)) as u64,
                (123456789012345678901234567890u128 >> 64) as u64
            ])
        );
        assert_eq!(
            parse_plus_format(b"x=%0d"),
            Some((&b"x="[..], PlusConv::Dec))
        );
        assert_eq!(parse_plus_format(b"nofmt"), None);
    }

    /// 結果を `%h` の桁 (x・z は 1 桁全部が不定のときだけ) で書く。
    fn hex(v: &str, f: &str, width: u32) -> String {
        let w = conv(v, f, VType::int(width, false, true)).unwrap();
        let (a, b) = w.split_at(words_for(width));
        let digit = |i: u32| {
            let n = (width - i).min(4);
            let get = |p: &[u64]| crate::ctx::get_bits(p, i, n);
            let ones = (1 << n) - 1;
            match (get(a), get(b)) {
                (a, 0) => char::from_digit(a as u32, 16).unwrap(),
                (a, b) if (a, b) == (ones, ones) => 'x',
                (0, b) if b == ones => 'z',
                _ => '?',
            }
        };
        (0..width).step_by(4).rev().map(digit).collect()
    }

    /// §21.6: x・z の桁、`_`、符号、幅の過不足 (ivtest の pr2202706・pr2202706c と同じ値)。
    #[test]
    fn value_plusargs_digits() {
        assert_eq!(hex("h=0123456789abcdef", "h=%h", 64), "0123456789abcdef");
        assert_eq!(hex("h=0123456789abcdef", "h=%h", 32), "89abcdef");
        let h = "h=123456789abcdef_x_z";
        assert_eq!(hex(h, "h=%h", 72), "0123456789abcdefxz");
        assert_eq!(hex(h, "h=%x", 72), "0123456789abcdefxz");
        assert_eq!(hex("o=1_X", "o=%o", 6), "0?"); // 001_xxx
        assert_eq!(
            conv("b=101_x_z", "b=%b", VType::int(8, false, true)),
            Some(vec![0b10110, 0b11])
        );
        // 0 で埋める (x・z の桁でも)。
        assert_eq!(hex("h=x", "h=%h", 16), "000x");
        assert_eq!(hex("h=z0", "h=%h", 16), "00z0");
        // 符号: 変数の幅の 2 の補数。
        let n = "n=-1_00";
        assert_eq!(hex(n, "n=%b", 72), "fffffffffffffffffc");
        assert_eq!(hex(n, "n=%o", 72), "ffffffffffffffffc0");
        assert_eq!(hex(n, "n=%h", 8), "00");
        assert_eq!(hex(n, "n=%d", 72), "ffffffffffffffff9c");
        assert_eq!(hex("n=+12", "n=%d", 8), "0c");
        assert_eq!(hex("n=-0", "n=%d", 72), "000000000000000000");
        // 0x の前置 (V-74)。
        assert_eq!(hex("v=0xff", "v=%h", 32), "00000xff");
    }

    /// §21.6: `%d` の x・z は 1 つだけで、全ビットになる。
    #[test]
    fn value_plusargs_decimal_unknown() {
        assert_eq!(hex("d=x", "d=%d", 68), "xxxxxxxxxxxxxxxxx");
        assert_eq!(hex("d=z_", "d=%d", 68), "zzzzzzzzzzzzzzzzz");
        assert_eq!(hex("d=Z", "d=%d", 8), "zz");
        for bad in ["d=1x", "d=zz", "d=z1", "d=-z"] {
            assert_eq!(hex(bad, "d=%d", 8), "xx", "{bad}");
        }
    }

    /// §21.6: 使えない文字があれば `'bx`。空なら 0。
    #[test]
    fn value_plusargs_illegal_characters() {
        for f in ["v=%b", "v=%o", "v=%h", "v=%d", "v=%f"] {
            for bad in ["not_a_num", "12gh", "-", "_", "1 ", "--1", "1-", "é"] {
                assert_eq!(hex(&format!("v={bad}"), f, 68), "x".repeat(17), "{f} {bad}");
                // 2 値の変数では 0。
                let int = conv(&format!("v={bad}"), f, VType::int(32, true, false));
                assert_eq!(int, Some(vec![0]), "{f} {bad}");
            }
            assert_eq!(hex("v=", f, 12), "000", "{f}");
        }
        assert_eq!(hex("v=12", "v=%b", 8), "xx");
        assert_eq!(hex("v=18", "v=%o", 8), "xx");
        assert_eq!(hex("v=1f", "v=%d", 8), "xx");
        // `%s` に使えない文字は無い。
        assert_eq!(hex("v=", "v=%s", 16), "0000");
        assert_eq!(hex("v=abc", "v=%s", 16), "6263");
    }

    /// §21.6、§6.12.1: 実数の変換と実数の変数。
    #[test]
    fn value_plusargs_real() {
        let real = |v: &str, f: &str| f64::from_bits(conv(v, f, VType::Real).unwrap()[0]);
        assert_eq!(real("r=12.3456789", "r=%f"), 12.3456789);
        assert_eq!(real("r=-23.456e+3", "r=%e"), -23456.0);
        assert_eq!(real("r=Inf", "r=%g"), f64::INFINITY);
        assert_eq!(real("r=9.825units", "r=%f"), 9.825);
        assert_eq!(real("r=not_a_num", "r=%f"), 0.0);
        assert_eq!(real("r=", "r=%f"), 0.0);
        assert_eq!(real("r=123456789_", "r=%d"), 123456789.0);
        assert_eq!(real("r=-1_00", "r=%d"), -100.0);
        assert_eq!(real("r=1x", "r=%h"), 16.0);
        assert_eq!(real("r=1g", "r=%h"), 0.0);
        assert_eq!(hex("r=12.3456789", "r=%f", 72), "00000000000000000c");
        assert_eq!(hex("r=9.825units", "r=%f", 8), "xx");
    }
}
