//! システムタスクの引数の読み出しと、結果の書き込みの補助 (M1-T16)。
//!
//! 引数は [`SysArgValue`] (値・文字列リテラル・スコープ・空)。整数として扱うときは [`IntRef`]
//! (幅・符号・aval/bval のビュー) にする。文字列リテラルを整数として扱うときは §5.9 / §11.10 の規則
//! (1 文字 8 ビット、最後の文字が LSB) でワード列にする。

use svsim_logic::fmt::{FieldWidth, FmtRadix, format_int, format_int2};
use svsim_logic::real::{from_f64_round, from_f64_round2, to_f64, to_f64_2};
use svsim_logic::{BitMut, BitRef, LogicMut, LogicRef, Scratch, top_mask, words_for};
use svsim_mir::VType;

use crate::ctx::{SysArgValue, ValueMut, ValueRef};

/// 整数の値のビュー (4 値なら `b` が `Some`)。
#[derive(Clone, Copy, Debug)]
pub(crate) struct IntRef<'a> {
    /// 幅。
    pub width: u32,
    /// 符号付きか (§11.8.1)。
    pub signed: bool,
    /// aval (長さ `words_for(width)`)。
    pub a: &'a [u64],
    /// bval (4 値のときだけ)。
    pub b: Option<&'a [u64]>,
}

impl<'a> IntRef<'a> {
    /// 整数型の値のビュー。整数でなければ `None`。
    pub fn from_value(v: &ValueRef<'a>) -> Option<Self> {
        match v.ty {
            VType::Int {
                width,
                signed,
                four_state,
            } => {
                let nw = words_for(width);
                let a = &v.words[..nw.min(v.words.len())];
                let b = if four_state {
                    Some(&v.words[nw.min(v.words.len())..(2 * nw).min(v.words.len())])
                } else {
                    None
                };
                Some(IntRef {
                    width,
                    signed,
                    a,
                    b,
                })
            }
            _ => None,
        }
    }

    /// X/Z のビットを含むか。
    pub fn has_unknown(&self) -> bool {
        self.b.is_some_and(|b| b.iter().any(|&w| w != 0))
    }

    /// X/Z を含まず、`i128` に収まる値 (符号付きなら符号拡張)。
    pub fn to_i128(self) -> Option<i128> {
        if self.has_unknown() || self.width == 0 {
            return if self.width == 0 { Some(0) } else { None };
        }
        let nw = self.a.len();
        // 上位のワードが符号拡張 (または 0) で、下位 2 ワードに収まること。
        let neg = self.signed && self.bit(self.width - 1);
        let fill = if neg { u64::MAX } else { 0 };
        let mut lo: u128 = 0;
        for i in 0..nw {
            let mut w = self.a[i];
            if i == nw - 1 && !self.width.is_multiple_of(64) && neg {
                w |= !top_mask(self.width);
            }
            if i < 2 {
                lo |= u128::from(w) << (64 * i);
            } else if w != fill {
                return None;
            }
        }
        if nw < 2 {
            for i in nw..2 {
                lo |= u128::from(fill) << (64 * i);
            }
        }
        let v = lo as i128;
        // 符号なしで最上位ビットが立つ 128 ビット以上の値は i128 に収まらない。
        if !neg && v < 0 {
            return None;
        }
        Some(v)
    }

    /// ビット `i` (X/Z は aval の値)。
    fn bit(&self, i: u32) -> bool {
        let w = (i / 64) as usize;
        self.a.get(w).is_some_and(|x| (x >> (i % 64)) & 1 == 1)
    }

    /// 実数に変換する (§6.12.1。X/Z は 0)。
    pub fn to_f64(self) -> f64 {
        match self.b {
            Some(b) => to_f64(LogicRef::new(self.width, self.a, b), self.signed),
            None => to_f64_2(BitRef::new(self.width, self.a), self.signed),
        }
    }

    /// 2/8/10/16 進で書式化して `out` に足す (M0 §3.9 の規則。`svsim_logic::fmt`)。
    pub fn format(&self, out: &mut String, radix: FmtRadix, width: FieldWidth) {
        let mut s = Scratch::new();
        match self.b {
            Some(b) => format_int(
                out,
                LogicRef::new(self.width, self.a, b),
                radix,
                self.signed,
                width,
                &mut s,
            ),
            None => format_int2(
                out,
                BitRef::new(self.width, self.a),
                radix,
                self.signed,
                width,
                &mut s,
            ),
        }
    }

    /// 下位 8 ビット (X/Z のビットは 0。[要VCS確認 V-34])。
    pub fn low_byte(&self) -> u8 {
        let mut v = self.a.first().copied().unwrap_or(0);
        if let Some(b) = self.b {
            v &= !b.first().copied().unwrap_or(0);
        }
        if self.width < 8 {
            v &= (1u64 << self.width) - 1;
        }
        v as u8
    }

    /// MSB 側から 8 ビットずつのバイト列 (幅が 8 の倍数でなければ左を 0 で埋める。X/Z のビットは 0)。
    /// 0 のバイトも含める (`%s` の先頭の 0 のバイトの扱いは呼び出し側。§21.2.1.7、V-34)。
    pub fn bytes(&self) -> Vec<u8> {
        let nbytes = (self.width as usize).div_ceil(8);
        let mut out = Vec::with_capacity(nbytes);
        for i in (0..nbytes).rev() {
            let w = i / 8;
            let s = (i % 8) * 8;
            let mut v = self.a.get(w).copied().unwrap_or(0);
            if let Some(b) = self.b {
                v &= !b.get(w).copied().unwrap_or(0);
            }
            out.push((v >> s) as u8);
        }
        out
    }
}

/// 文字列のバイト列 → 整数のワード列 (2 値、幅 `8 * len`。空の文字列は 8 ビットの 0。§11.10.3)。
pub(crate) fn str_to_words(bytes: &[u8]) -> (u32, Vec<u64>) {
    let width = (bytes.len().max(1) * 8) as u32;
    let mut words = vec![0u64; words_for(width)];
    let n = bytes.len();
    for (k, &c) in bytes.iter().rev().enumerate() {
        words[k / 8] |= u64::from(c) << (8 * (k % 8));
    }
    debug_assert!(n == 0 || words_for(width) * 8 >= n);
    (width, words)
}

/// 引数を整数として扱って `f` を呼ぶ (文字列リテラルは §5.9 の整数)。実数・スコープ・空は `None`。
pub(crate) fn with_int<R>(arg: &SysArgValue<'_>, f: impl FnOnce(IntRef<'_>) -> R) -> Option<R> {
    match arg {
        SysArgValue::Value(v) => IntRef::from_value(v).map(f),
        SysArgValue::Str(s) => {
            let (width, words) = str_to_words(s);
            Some(f(IntRef {
                width,
                signed: false,
                a: &words,
                b: None,
            }))
        }
        _ => None,
    }
}

/// 引数の値を `i128` で (X/Z を含む・収まらない・整数でも実数でもなければ `None`)。
/// 実数は最も近い整数に丸める (§6.12.1)。
pub(crate) fn arg_i128(arg: &SysArgValue<'_>) -> Option<i128> {
    if let SysArgValue::Value(v) = arg
        && let Some(r) = v.real()
    {
        return if r.is_finite() {
            Some(r.round() as i128)
        } else {
            None
        };
    }
    with_int(arg, |x| x.to_i128()).flatten()
}

/// 引数の値を実数で (整数は §6.12.1 の変換。X/Z は 0)。
pub(crate) fn arg_f64(arg: &SysArgValue<'_>) -> Option<f64> {
    if let SysArgValue::Value(v) = arg
        && let Some(r) = v.real()
    {
        return Some(r);
    }
    with_int(arg, |x| x.to_f64())
}

/// 引数を文字列として (文字列リテラルはそのまま、整数は §6.16 の変換: 0 のバイトを捨てる)。
pub(crate) fn arg_string(arg: &SysArgValue<'_>) -> Option<Vec<u8>> {
    match arg {
        SysArgValue::Str(s) => Some(s.to_vec()),
        SysArgValue::Value(v) => IntRef::from_value(v).map(|x| {
            let mut b = x.bytes();
            b.retain(|&c| c != 0);
            b
        }),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// 書き込み
// ---------------------------------------------------------------------------------------------

/// `dst` (整数) のプレーンに分ける。4 値なら (aval, Some(bval))。
/// (幅, aval, 4 値なら bval)。
type Planes<'b> = (u32, &'b mut [u64], Option<&'b mut [u64]>);

fn int_planes<'b>(dst: &'b mut ValueMut<'_>) -> Option<Planes<'b>> {
    match dst.ty {
        VType::Int {
            width, four_state, ..
        } => {
            let nw = words_for(width);
            if four_state {
                let (a, b) = dst.words.split_at_mut(nw);
                Some((width, a, Some(&mut b[..nw])))
            } else {
                Some((width, &mut dst.words[..nw], None))
            }
        }
        _ => None,
    }
}

/// 整数 `v` を `dst` に書く (2 の補数で `dst` の幅に切り詰める。bval は 0)。実数の `dst` には実数で書く。
pub(crate) fn write_i128(dst: &mut ValueMut<'_>, v: i128) {
    if dst.ty == VType::Real {
        dst.words[0] = (v as f64).to_bits();
        return;
    }
    let Some((width, a, b)) = int_planes(dst) else {
        return;
    };
    let fill = if v < 0 { u64::MAX } else { 0 };
    let u = v as u128;
    for (i, w) in a.iter_mut().enumerate() {
        *w = match i {
            0 => u as u64,
            1 => (u >> 64) as u64,
            _ => fill,
        };
    }
    if let Some(last) = a.last_mut() {
        *last &= top_mask(width);
    }
    if let Some(b) = b {
        b.fill(0);
    }
}

/// 実数 `v` を `dst` に書く (整数の `dst` には §6.12.1 の丸めで)。
pub(crate) fn write_f64(dst: &mut ValueMut<'_>, v: f64) {
    match dst.ty {
        VType::Real => dst.words[0] = v.to_bits(),
        VType::Int {
            width, four_state, ..
        } => {
            if four_state {
                let _ = from_f64_round(LogicMut::from_planar(width, dst.words), v);
            } else {
                let _ = from_f64_round2(BitMut::new(width, dst.words), v);
            }
        }
        _ => {}
    }
}

/// `dst` を全部 X にする (2 値なら 0)。
pub(crate) fn write_x(dst: &mut ValueMut<'_>) {
    if let Some((width, a, b)) = int_planes(dst) {
        match b {
            Some(b) => {
                a.fill(u64::MAX);
                b.fill(u64::MAX);
                if let Some(l) = a.last_mut() {
                    *l &= top_mask(width);
                }
                if let Some(l) = b.last_mut() {
                    *l &= top_mask(width);
                }
            }
            None => a.fill(0),
        }
    }
}

/// 整数 `src` を `dst` (整数) に写す (幅が違えば 0 拡張・切り詰め。4 値 → 2 値は X/Z を 0)。
pub(crate) fn copy_int(dst: &mut ValueMut<'_>, src: &IntRef<'_>) {
    let Some((width, a, b)) = int_planes(dst) else {
        return;
    };
    for (i, w) in a.iter_mut().enumerate() {
        *w = src.a.get(i).copied().unwrap_or(0);
    }
    match b {
        Some(b) => {
            for (i, w) in b.iter_mut().enumerate() {
                *w = src.b.and_then(|sb| sb.get(i).copied()).unwrap_or(0);
            }
            if let Some(l) = b.last_mut() {
                *l &= top_mask(width);
            }
        }
        None => {
            if let Some(sb) = src.b {
                for (i, w) in a.iter_mut().enumerate() {
                    *w &= !sb.get(i).copied().unwrap_or(0);
                }
            }
        }
    }
    if let Some(l) = a.last_mut() {
        *l &= top_mask(width);
    }
}

/// 文字列を `dst` (整数) に書く (§21.3.3 / §11.10.1: 最後の文字を LSB にして右詰め、広ければ左を 0、
/// 狭ければ先頭の文字を切り詰める)。
pub(crate) fn write_string(dst: &mut ValueMut<'_>, bytes: &[u8]) {
    let Some((width, a, b)) = int_planes(dst) else {
        return;
    };
    a.fill(0);
    for (k, &c) in bytes.iter().rev().enumerate() {
        let w = k / 8;
        if w >= a.len() {
            break;
        }
        a[w] |= u64::from(c) << (8 * (k % 8));
    }
    if let Some(l) = a.last_mut() {
        *l &= top_mask(width);
    }
    if let Some(b) = b {
        b.fill(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v4(width: u32, a: u64, b: u64) -> Vec<u64> {
        vec![a, b].into_iter().take(2 * words_for(width)).collect()
    }

    #[test]
    fn to_i128_sign_and_unknown() {
        let w = v4(8, 0xfb, 0);
        let r = IntRef::from_value(&ValueRef::new(VType::int(8, true, true), &w)).unwrap();
        assert_eq!(r.to_i128(), Some(-5));
        let r = IntRef::from_value(&ValueRef::new(VType::int(8, false, true), &w)).unwrap();
        assert_eq!(r.to_i128(), Some(251));
        let w = v4(8, 0, 1);
        let r = IntRef::from_value(&ValueRef::new(VType::int(8, false, true), &w)).unwrap();
        assert_eq!(r.to_i128(), None);
    }

    #[test]
    fn wide_to_i128() {
        // 192 ビット符号付きの -1。
        let w = vec![u64::MAX; 3];
        let r = IntRef::from_value(&ValueRef::new(VType::int(192, true, false), &w)).unwrap();
        assert_eq!(r.to_i128(), Some(-1));
        // 符号なしの 2^128 は収まらない。
        let w = vec![0, 0, 1];
        let r = IntRef::from_value(&ValueRef::new(VType::int(192, false, false), &w)).unwrap();
        assert_eq!(r.to_i128(), None);
    }

    #[test]
    fn string_roundtrip() {
        // §11.10.1: 文字列の代入は右詰め、左を 0 で埋める。
        let mut w = vec![0u64; 2];
        let mut d = ValueMut::new(VType::int(32, false, true), &mut w);
        write_string(&mut d, b"ab");
        assert_eq!(w, vec![0x6162, 0]);
        let r = IntRef::from_value(&ValueRef::new(VType::int(32, false, true), &w)).unwrap();
        assert_eq!(r.bytes(), b"\0\0ab");
        // 狭ければ先頭の文字を切り詰める。
        let mut w = vec![0u64; 1];
        let mut d = ValueMut::new(VType::int(16, false, false), &mut w);
        write_string(&mut d, b"xyz");
        assert_eq!(w, vec![0x797a]);
        assert_eq!(str_to_words(b"AB"), (16, vec![0x4142]));
        assert_eq!(str_to_words(b""), (8, vec![0]));
    }

    #[test]
    fn write_i128_truncates() {
        let mut w = vec![0u64; 2];
        let mut d = ValueMut::new(VType::int(8, true, true), &mut w);
        write_i128(&mut d, -1);
        assert_eq!(w, vec![0xff, 0]);
        let mut w = vec![0u64; 3];
        let mut d = ValueMut::new(VType::int(130, true, false), &mut w);
        write_i128(&mut d, -2);
        assert_eq!(w, vec![u64::MAX - 1, u64::MAX, 0b11]);
    }
}
