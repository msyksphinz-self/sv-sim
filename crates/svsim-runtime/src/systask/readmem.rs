//! `$readmemh` / `$readmemb` (IEEE 1800-2023 §21.4)。
//!
//! ファイルの中身: 空白 (空白・タブ・改行・改ページ)、注釈 (`//` と `/* */`)、アドレス `@hhh` (常に 16 進)、
//! データの語 (`$readmemh` は 16 進、`$readmemb` は 2 進。`x`/`X`/`z`/`Z` と `_` を含んでよい)。
//!
//! 暫定の扱い ([要VCS確認 V-35]):
//! - 語の桁が要素の幅より多ければ上位を捨てる。少なければ拡張する: 最上位の桁の最上位ビットが x/z なら
//!   x/z で、そうでなければ 0 で (§5.7.1 のリテラルの拡張と同じ。`x` → `xx`)。
//! - 開始アドレスの既定は配列の小さい方の添字 (§21.4)。開始 > 終了なら添字を減らしながら読む。
//! - 範囲外のアドレス・範囲を超えたデータは警告を 1 回出して無視する。開始・終了の値は `i128` で扱い、
//!   配列と重ならない範囲は警告して何も読まない。
//! - タスクに開始アドレスがあり、ファイルの `@addr` がタスクの範囲 (`[開始:終了]`) の外なら、エラーを出して
//!   ロードを打ち切る (それまでに書いた要素は残す)。§21.4 の規定どおりにした (VCS での確認は V-35)。
//! - 開始・終了の両方を指定し、`@` を使わずにデータが範囲より少なければ警告する (要素は変えない)。
//! - ファイルが無い (開けない) 場合は警告し、メモリを変えない (STATUS Q-8 決定)。
//! - ファイルの書式の誤り (不正な文字) は警告し、メモリを変えない (全体を解析してから書く)。

use svsim_common::diag::{DiagCode, Severity};
use svsim_logic::{top_mask, words_for};
use svsim_mir::{SysTaskId, VType};

use crate::ctx::{ResolvedPlace, RtCtx, RuntimeError, SysArgValue, SysOutcome, ValueRef};
use crate::output::RtDiag;
use crate::systask::codes;
use crate::systask::value::{arg_i128, arg_string};

/// ファイルの中の項目。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum MemItem {
    /// `@アドレス`。
    Addr(u64),
    /// データの語 (桁の文字列。`_` は除いてある)。
    Data(Vec<u8>),
}

/// 解析の誤り。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ReadmemError {
    /// 行番号 (1 始まり)。
    pub line: u32,
    /// 文言。
    pub message: String,
}

/// `$readmemh` (`hex = true`) / `$readmemb` のファイルの中身を項目の列にする (§21.4)。
pub fn parse_readmem(text: &[u8], hex: bool) -> Result<Vec<MemItem>, ReadmemError> {
    let mut items = Vec::new();
    let mut i = 0;
    let mut line = 1u32;
    let err = |line: u32, message: String| ReadmemError { line, message };
    while i < text.len() {
        let c = text[i];
        match c {
            b'\n' => {
                line += 1;
                i += 1;
            }
            b' ' | b'\t' | b'\r' | 0x0c | 0x0b => i += 1,
            b'/' if text.get(i + 1) == Some(&b'/') => {
                while i < text.len() && text[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if text.get(i + 1) == Some(&b'*') => {
                let start = line;
                i += 2;
                loop {
                    if i + 1 >= text.len() {
                        return Err(err(start, "unterminated /* comment".into()));
                    }
                    if text[i] == b'*' && text[i + 1] == b'/' {
                        i += 2;
                        break;
                    }
                    if text[i] == b'\n' {
                        line += 1;
                    }
                    i += 1;
                }
            }
            b'@' => {
                i += 1;
                let s = i;
                while i < text.len() && (text[i].is_ascii_hexdigit() || text[i] == b'_') {
                    i += 1;
                }
                let digits: Vec<u8> = text[s..i].iter().copied().filter(|&c| c != b'_').collect();
                if digits.is_empty() {
                    return Err(err(line, "address after '@' has no hex digits".into()));
                }
                let mut a: u64 = 0;
                for d in digits {
                    let v = u64::from((d as char).to_digit(16).unwrap_or(0));
                    a = a
                        .checked_mul(16)
                        .and_then(|x| x.checked_add(v))
                        .ok_or_else(|| err(line, "address is too large".into()))?;
                }
                items.push(MemItem::Addr(a));
            }
            _ => {
                let s = i;
                while i < text.len() && !text[i].is_ascii_whitespace() && text[i] != b'/' {
                    i += 1;
                }
                let word = &text[s..i];
                let mut digits = Vec::with_capacity(word.len());
                for &d in word {
                    let ok = match d {
                        b'_' => continue,
                        b'x' | b'X' | b'z' | b'Z' | b'?' => true,
                        _ if hex => d.is_ascii_hexdigit(),
                        _ => d == b'0' || d == b'1',
                    };
                    if !ok {
                        return Err(err(
                            line,
                            format!("invalid character '{}' in data", d.escape_ascii()),
                        ));
                    }
                    digits.push(d);
                }
                if digits.is_empty() {
                    return Err(err(line, "data word has no digits".into()));
                }
                items.push(MemItem::Data(digits));
            }
        }
    }
    Ok(items)
}

/// データの語を幅 `width` の 4 値のワード列 (aval, bval の 2 プレーン) にする。
pub fn word_value(digits: &[u8], hex: bool, width: u32) -> Vec<u64> {
    let bpd = if hex { 4 } else { 1 };
    let nw = words_for(width);
    let mut w = vec![0u64; 2 * nw];
    let (a, b) = w.split_at_mut(nw);
    let set = |plane: &mut [u64], bit: u32| {
        if bit < width {
            plane[(bit / 64) as usize] |= 1u64 << (bit % 64);
        }
    };
    let mut bit = 0u32;
    let mut top_unknown: Option<bool> = None; // Some(true) = z, Some(false) = x
    for &d in digits.iter().rev() {
        let (va, vb): (u32, u32) = match d {
            b'x' | b'X' => ((1 << bpd) - 1, (1 << bpd) - 1),
            b'z' | b'Z' | b'?' => (0, (1 << bpd) - 1),
            _ => ((d as char).to_digit(16).unwrap_or(0), 0),
        };
        for k in 0..bpd {
            if (va >> k) & 1 == 1 {
                set(a, bit + k);
            }
            if (vb >> k) & 1 == 1 {
                set(b, bit + k);
            }
        }
        top_unknown = match d {
            b'x' | b'X' => Some(false),
            b'z' | b'Z' | b'?' => Some(true),
            _ => None,
        };
        bit = bit.saturating_add(bpd);
    }
    // 最上位の桁が x/z なら残りの上位を x/z で埋める (§5.7.1)。
    if let Some(z) = top_unknown {
        for k in bit..width {
            if !z {
                set(a, k);
            }
            set(b, k);
        }
    }
    if let Some(l) = a.last_mut() {
        *l &= top_mask(width);
    }
    if let Some(l) = b.last_mut() {
        *l &= top_mask(width);
    }
    w
}

fn diag(cx: &mut RtCtx<'_>, code: DiagCode, severity: Severity, message: String) {
    let time = cx.now();
    cx.out().diag(&RtDiag {
        code,
        severity,
        time,
        message,
    });
}

fn warn(cx: &mut RtCtx<'_>, code: DiagCode, message: String) {
    diag(cx, code, Severity::Warning, message);
}

/// `$readmemh`/`$readmemb` を実行する (§21.4)。`args` はタスクの引数の順で、`args[1]` はメモリ
/// ([`SysArgValue::Mem`]。M1-T23)。メモリの要素は [`RtCtx::store`] で書く (変化事象を起こす)。
pub fn readmem(cx: &mut RtCtx<'_>, id: SysTaskId, args: &[SysArgValue<'_>]) -> SysOutcome {
    let hex = id == SysTaskId::ReadMemH;
    let name = id.name();
    let design = cx.design();
    let Some(SysArgValue::Mem(mem)) = args.get(1).copied() else {
        return SysOutcome::Error(RuntimeError::Other {
            code: crate::codes::RT0009,
            message: format!("{name}: argument 2 must be a memory"),
        });
    };
    let info = &design.signals[mem];
    let Some(file) = args.first().and_then(arg_string) else {
        warn(
            cx,
            codes::RT0102,
            format!("{name}: file name is not a string"),
        );
        return SysOutcome::Continue;
    };
    let fname = String::from_utf8_lossy(&file).into_owned();
    let Some(arr) = info.storage.array.as_ref() else {
        warn(cx, codes::RT0102, format!("{name}: target is not a memory"));
        return SysOutcome::Continue;
    };
    if arr.dims.len() != 1 {
        warn(
            cx,
            codes::RT0102,
            format!("{name}: multi-dimensional memories are not supported yet"),
        );
        return SysOutcome::Continue;
    }
    let VType::Int { width, .. } = info.ty else {
        warn(
            cx,
            codes::RT0102,
            format!("{name}: memory elements are not integers"),
        );
        return SysOutcome::Continue;
    };
    let (l, r) = arr.dims[0];
    let (lo, hi) = (i128::from(l.min(r)), i128::from(l.max(r)));
    // 開始・終了 (§21.4)。X/Z は指定なしとみなす。アドレスは i128 で計算する (溢れない)。
    let start = args.get(2).and_then(arg_i128);
    let finish = args.get(3).and_then(arg_i128);
    let first = start.unwrap_or(lo);
    let last = finish.unwrap_or(if start.is_some_and(|s| s > hi) {
        lo
    } else {
        hi
    });
    let step: i128 = if finish.is_some_and(|f| f < first) {
        -1
    } else {
        1
    };
    let (rlo, rhi) = (first.min(last), first.max(last));
    if first < lo || first > hi || last < lo || last > hi {
        warn(
            cx,
            codes::RT0103,
            format!("{name}: address range [{first}:{last}] is outside the memory [{l}:{r}]"),
        );
        // 範囲が配列と重ならなければ何も読まない。
        if rhi < lo || rlo > hi {
            return SysOutcome::Continue;
        }
    }
    let text = match std::fs::read(&fname) {
        Ok(t) => t,
        Err(e) => {
            warn(
                cx,
                codes::RT0101,
                format!("{name}: cannot open file \"{fname}\": {e}; memory is not changed"),
            );
            return SysOutcome::Continue;
        }
    };
    let items = match parse_readmem(&text, hex) {
        Ok(v) => v,
        Err(e) => {
            warn(
                cx,
                codes::RT0102,
                format!(
                    "{name}: \"{fname}\" line {}: {}; memory is not changed",
                    e.line, e.message
                ),
            );
            return SysOutcome::Continue;
        }
    };
    let elem_ty = VType::int(width, false, true);
    let mut cur = first;
    let mut loaded: u64 = 0;
    let mut used_addr = false;
    let mut warned_range = false;
    for it in &items {
        match it {
            MemItem::Addr(a) => {
                used_addr = true;
                cur = i128::from(*a);
                // §21.4: タスクとファイルの両方にアドレスがあるなら、ファイルのアドレスはタスクの範囲の中で
                // なければならない。外ならエラーを出してロードを打ち切る (それまでに書いた分は残す)。
                if start.is_some() && (cur < rlo || cur > rhi) {
                    diag(
                        cx,
                        codes::RT0103,
                        Severity::Error,
                        format!(
                            "{name}: \"{fname}\": address @{a:x} is outside the range \
                             [{first}:{last}] given to the task; load terminated"
                        ),
                    );
                    return SysOutcome::Continue;
                }
            }
            MemItem::Data(d) => {
                let in_range = cur >= rlo && cur <= rhi && cur >= lo && cur <= hi;
                let off = if in_range {
                    i64::try_from(cur)
                        .ok()
                        .and_then(|c| arr.elem_offset(info.storage.off, &[c]))
                } else {
                    None
                };
                if let Some(off) = off {
                    let words = word_value(d, hex, width);
                    let place = ResolvedPlace {
                        sig: mem,
                        off,
                        bit_lo: 0,
                        width,
                    };
                    if let Err(e) = cx.store(place, ValueRef::new(elem_ty, &words)) {
                        return SysOutcome::Error(e);
                    }
                    loaded += 1;
                } else if !warned_range {
                    warned_range = true;
                    warn(
                        cx,
                        codes::RT0103,
                        format!(
                            "{name}: \"{fname}\": address {cur} is outside the range [{first}:{last}]; \
                             data ignored"
                        ),
                    );
                }
                cur += step;
            }
        }
    }
    if start.is_some() && finish.is_some() && !used_addr {
        let want = rhi - rlo + 1;
        if i128::from(loaded) < want {
            warn(
                cx,
                codes::RT0104,
                format!(
                    "{name}: \"{fname}\" has {loaded} words for the range [{first}:{last}] ({want} words)"
                ),
            );
        }
    }
    SysOutcome::Continue
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_comments_addresses_underscores() {
        // test-plan TC72 の 1 行目のファイル。
        let t = b"// c\n0a 0B\n/* c */ @4 ff\n1_0\n";
        let items = parse_readmem(t, true).unwrap();
        assert_eq!(
            items,
            vec![
                MemItem::Data(b"0a".to_vec()),
                MemItem::Data(b"0B".to_vec()),
                MemItem::Addr(4),
                MemItem::Data(b"ff".to_vec()),
                MemItem::Data(b"10".to_vec()),
            ]
        );
    }

    #[test]
    fn parse_errors_have_lines() {
        let e = parse_readmem(b"01\n0g\n", true).unwrap_err();
        assert_eq!(e.line, 2);
        let e = parse_readmem(b"1 2\n", false).unwrap_err();
        assert_eq!(e.line, 1);
        let e = parse_readmem(b"/* open\n\n", true).unwrap_err();
        assert_eq!(e.line, 1);
        assert!(parse_readmem(b"@\n", true).is_err());
    }

    #[test]
    fn word_values_with_xz() {
        // 8 ビットの要素に `x`、`z`、`1x` → xx、zz、1x (§5.7.1 の拡張。[V-35])。
        assert_eq!(word_value(b"x", true, 8), vec![0xff, 0xff]);
        assert_eq!(word_value(b"z", true, 8), vec![0x00, 0xff]);
        assert_eq!(word_value(b"1x", true, 8), vec![0x1f, 0x0f]);
        assert_eq!(word_value(b"0a", true, 8), vec![0x0a, 0]);
        // $readmemb の 1010_0101 → a5 (`_` は解析で除く)。
        let items = parse_readmem(b"1010_0101", false).unwrap();
        let MemItem::Data(d) = &items[0] else {
            panic!()
        };
        assert_eq!(word_value(d, false, 8), vec![0xa5, 0]);
        // 桁が多ければ上位を捨てる、少なければ 0 拡張。
        assert_eq!(word_value(b"1ff", true, 8), vec![0xff, 0]);
        assert_eq!(word_value(b"1", false, 8), vec![1, 0]);
        // 幅 70。
        let w = word_value(b"x0", true, 70);
        assert_eq!(w, vec![!0xf, (1 << 6) - 1, !0xf, (1 << 6) - 1]);
    }
}
