//! `$test$plusargs` / `$value$plusargs` (IEEE 1800-2023 §21.6)。
//!
//! plusargs はコマンド行の `+` で始まる引数から `+` を除いた文字列 (`SimOptions::plusargs`、コマンド行の順)。
//!
//! - `$test$plusargs(s)`: `s` で始まる plusarg があれば真 (§21.6: plusarg の先頭が `s` と一致すればよい。
//!   `+HELLOWORLD` は `"HELLO"` に一致する)。
//! - `$value$plusargs(fmt, v)`: `fmt` の最初の `%` より前の部分で始まる最初の plusarg を探し、残りの文字列を
//!   変換指定 (`%d %o %h %x %b %e %f %g %s`) で変換して `v` に書く。見つからなければ 0 を返し `v` は変えない。
//!   変換できない文字で止まる (C の `sscanf` に近い)。数字が 1 つも無ければ 0 (暫定)。
//! - `%h`/`%x` は `0x` の前置を受け付けない (`+v=0xff` は `0` で止まり 0 になる)。\[要VCS確認\]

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
    /// `%d` (符号付きの 10 進)。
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

/// 基数 `radix` の数字列 `s` を `dst` (整数) に書く (dst の幅で 2 の補数に折り返す)。`neg` なら符号を反転。
fn write_radix(dst: &mut ValueMut<'_>, s: &[u8], radix: u32, neg: bool) {
    let VType::Int {
        width, four_state, ..
    } = dst.ty
    else {
        // 実数の変数: 値を実数で計算する。
        let mut v = 0f64;
        for &c in s {
            match (c as char).to_digit(radix) {
                Some(d) => v = v * f64::from(radix) + f64::from(d),
                None if c == b'_' => {}
                None => break,
            }
        }
        write_f64(dst, if neg { -v } else { v });
        return;
    };
    let nw = words_for(width);
    let mut a = vec![0u64; nw];
    for &c in s {
        let d = match (c as char).to_digit(radix) {
            Some(d) => d,
            None if c == b'_' => continue,
            None => break,
        };
        // a = a * radix + d (幅で折り返す)。
        let mut carry = u128::from(d);
        for w in a.iter_mut() {
            let x = u128::from(*w) * u128::from(radix) + carry;
            *w = x as u64;
            carry = x >> 64;
        }
    }
    if neg {
        // 2 の補数の反転。
        let mut carry = 1u128;
        for w in a.iter_mut() {
            let x = u128::from(!*w) + carry;
            *w = x as u64;
            carry = x >> 64;
        }
    }
    if let Some(l) = a.last_mut() {
        *l &= top_mask(width);
    }
    dst.words[..nw].copy_from_slice(&a);
    if four_state {
        dst.words[nw..2 * nw].fill(0);
    }
}

/// `$value$plusargs` の変換: plusarg の残りの文字列 `rest` を `conv` で変換して `dst` に書く (§21.6)。
pub fn convert_plus_value(dst: &mut ValueMut<'_>, rest: &[u8], conv: PlusConv) {
    match conv {
        PlusConv::Dec => {
            let (neg, digits) = match rest.first() {
                Some(b'-') => (true, &rest[1..]),
                Some(b'+') => (false, &rest[1..]),
                _ => (false, rest),
            };
            write_radix(dst, digits, 10, neg);
        }
        PlusConv::Oct => write_radix(dst, rest, 8, false),
        PlusConv::Hex => write_radix(dst, rest, 16, false),
        PlusConv::Bin => write_radix(dst, rest, 2, false),
        PlusConv::Real => {
            // 最長の実数として読める前置部。
            let s = std::str::from_utf8(rest).unwrap_or("");
            let mut v = 0.0;
            for end in (1..=s.len()).rev() {
                if let Some(t) = s.get(..end)
                    && let Ok(x) = t.parse::<f64>()
                {
                    v = x;
                    break;
                }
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
        assert_eq!(conv("bar=12ab", "bar=%d", i), Some(vec![12, 0]));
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
}
