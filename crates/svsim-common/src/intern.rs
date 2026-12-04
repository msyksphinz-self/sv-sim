//! 文字列インターン (単一スレッド版、plan.md §4.3、タスク M0-T11)。
//!
//! 識別子などの文字列を [`Symbol`] (32 ビットの番号) に置き換え、比較とハッシュを安くする。
//!
//! # 規則: `Symbol` の番号順を出力の順序に使わない
//! [`Symbol`] の番号は「登録した順」に振られる。単一スレッドで同じ順に登録すれば同じ番号になるが、
//! 将来パースを並列化すると、登録の順序 (= 番号) が実行ごとに変わりうる。
//! 決定性 (PLAN §1 原則 2) を保つため、**診断・ダンプ・ファイル出力などの順序を `Symbol` の番号で
//! 決めてはならない**。順序が必要なら、文字列そのもの ([`Interner::resolve`]) やソース位置で並べる。
//! この理由で `Symbol` は `Ord` / `PartialOrd` を実装しない。
//!
//! # スレッド安全性
//! M0 の API は `&mut self` を取る単一スレッド版。並列パース用の版は M1 以降で決める
//! (plan.md §4.3)。
//!
//! # 記憶の持ち方 (M1-T22)
//! 文字列は 1 本のバッファ (`buf`) に 1 回だけ置く。ハッシュ表は「文字列のハッシュ値 → 最後に登録した
//! `Symbol`」だけを持ち、同じハッシュ値の `Symbol` は `next` の連鎖でたどる (比較はバッファの
//! 文字列で行う)。M0 版は表のキーと番号順の表の両方に文字列を持っていた (二重保持)。
//! `unsafe` を使わずに一重にするための形である。
//!
//! # 番号の予約
//! `u32::MAX` は予約 ([`crate::index::RESERVED_INDEX`]、ID 型と同じ方針)。`intern` が作る番号は
//! `0..u32::MAX`。

use crate::index::RESERVED_INDEX;
use rustc_hash::{FxBuildHasher, FxHashMap};
use std::hash::BuildHasher;

/// インターンした文字列の番号。
///
/// 同じ [`Interner`] から得た `Symbol` どうしは、等しい ⇔ 文字列が等しい。
/// 別の `Interner` の `Symbol` と比べても意味は無い。
///
/// 番号の順序を出力の順序に使ってはならない (モジュールの doc を参照)。
/// 番号 `u32::MAX` は予約で、[`Interner::intern`] は作らない。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Symbol(u32);

impl Symbol {
    /// 内部の番号 (0 始まり、登録順)。
    ///
    /// 表のキーなどに使ってよいが、出力の順序には使わないこと。
    #[inline]
    pub fn as_u32(self) -> u32 {
        self.0
    }
}

/// 連鎖の終わり (`next` の値)。予約した番号を使う。
const END: u32 = RESERVED_INDEX;

/// 文字列のハッシュ関数 (FxHash、シード無しで決定的)。
fn fx_hash(s: &str) -> u64 {
    FxBuildHasher.hash_one(s)
}

/// 文字列インターン表 (単一スレッド版)。
///
/// 同じ文字列の列を同じ順に [`intern`](Self::intern) すれば、同じ `Symbol` の列が得られる
/// (ハッシュ関数は FxHash でシード無し。結果はハッシュに依存しない)。
/// 各文字列は内部のバッファに 1 回だけ保持する。
#[derive(Clone, Debug)]
pub struct Interner {
    /// 全文字列を登録順に連結したもの。
    buf: String,
    /// `Symbol` `k` の文字列の終わり (`buf` のバイト位置)。始まりは `ends[k - 1]` (k = 0 なら 0)。
    ends: Vec<usize>,
    /// ハッシュ値 → そのハッシュ値を持つ最後に登録した `Symbol` の番号。
    heads: FxHashMap<u64, u32>,
    /// 同じハッシュ値の、1 つ前に登録した `Symbol` の番号 (無ければ [`END`])。
    next: Vec<u32>,
    /// ハッシュ関数 (テストで衝突を起こすために差し替えられる)。
    hash: fn(&str) -> u64,
}

impl Default for Interner {
    fn default() -> Self {
        Interner {
            buf: String::new(),
            ends: Vec::new(),
            heads: FxHashMap::default(),
            next: Vec::new(),
            hash: fx_hash,
        }
    }
}

impl Interner {
    /// 空の表を作る。
    pub fn new() -> Self {
        Self::default()
    }

    /// ハッシュ値が `h` の連鎖から `s` を探す。
    fn find(&self, h: u64, s: &str) -> Option<Symbol> {
        let mut cur = *self.heads.get(&h)?;
        while cur != END {
            if self.str_at(cur as usize) == s {
                return Some(Symbol(cur));
            }
            cur = self.next[cur as usize];
        }
        None
    }

    fn str_at(&self, k: usize) -> &str {
        let lo = if k == 0 { 0 } else { self.ends[k - 1] };
        &self.buf[lo..self.ends[k]]
    }

    /// `s` を登録して、その `Symbol` を返す。登録済みなら既存の `Symbol` を返す。
    ///
    /// # Panics
    /// 登録数が `u32::MAX` 個を超える場合 (`u32::MAX` は予約なので、番号は `u32::MAX - 1` まで)。
    pub fn intern(&mut self, s: &str) -> Symbol {
        let h = (self.hash)(s);
        if let Some(sym) = self.find(h, s) {
            return sym;
        }
        let n = next_symbol_number(self.ends.len());
        self.buf.push_str(s);
        self.ends.push(self.buf.len());
        let prev = self.heads.insert(h, n).unwrap_or(END);
        self.next.push(prev);
        Symbol(n)
    }

    /// `s` が登録済みならその `Symbol` を返す。登録はしない。
    pub fn get(&self, s: &str) -> Option<Symbol> {
        self.find((self.hash)(s), s)
    }

    /// `sym` の文字列。
    ///
    /// # Panics
    /// `sym` がこの表から得たものでない (番号が範囲外の) 場合。
    pub fn resolve(&self, sym: Symbol) -> &str {
        let k = sym.0 as usize;
        if k >= self.ends.len() {
            panic!(
                "Interner::resolve: symbol {} is not from this interner (len {})",
                sym.0,
                self.ends.len()
            );
        }
        self.str_at(k)
    }

    /// 登録した文字列の数。
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    /// 1 つも登録していなければ `true`。
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }
}

/// `len` 個登録済みの表に次に振る番号。`u32::MAX` (予約) 以上になるなら panic。
fn next_symbol_number(len: usize) -> u32 {
    match u32::try_from(len) {
        Ok(n) if n != RESERVED_INDEX => n,
        _ => panic!("Interner::intern: too many symbols (u32::MAX is reserved)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intern_and_resolve() {
        let mut i = Interner::new();
        assert!(i.is_empty());
        let a = i.intern("foo");
        let b = i.intern("bar");
        assert_ne!(a, b);
        assert_eq!(i.intern("foo"), a);
        assert_eq!(i.resolve(a), "foo");
        assert_eq!(i.resolve(b), "bar");
        assert_eq!(i.len(), 2);
        assert_eq!(i.get("foo"), Some(a));
        assert_eq!(i.get("baz"), None);
        // get は登録しない
        assert_eq!(i.len(), 2);
    }

    #[test]
    fn numbering_is_registration_order() {
        let mut i = Interner::new();
        assert_eq!(i.intern("x").as_u32(), 0);
        assert_eq!(i.intern("y").as_u32(), 1);
        assert_eq!(i.intern("x").as_u32(), 0);
        assert_eq!(i.intern("z").as_u32(), 2);
    }

    #[test]
    #[should_panic(expected = "not from this interner")]
    fn resolve_foreign_symbol_panics() {
        let mut big = Interner::new();
        big.intern("a");
        let s = big.intern("b");
        let mut small = Interner::new();
        small.intern("a");
        let _ = small.resolve(s);
    }

    /// ハッシュがすべて衝突しても、連鎖をたどって正しく引ける (M1-T22 の一重保持の形)。
    #[test]
    fn all_hashes_collide() {
        let mut i = Interner {
            hash: |_| 7,
            ..Interner::new()
        };
        let words = ["", "a", "ab", "b", "あ", "a\0"];
        let syms: Vec<_> = words.iter().map(|w| i.intern(w)).collect();
        for (k, w) in words.iter().enumerate() {
            assert_eq!(syms[k].as_u32(), k as u32);
            assert_eq!(i.intern(w), syms[k]);
            assert_eq!(i.get(w), Some(syms[k]));
            assert_eq!(i.resolve(syms[k]), *w);
        }
        assert_eq!(i.get("c"), None);
        assert_eq!(i.len(), words.len());
    }

    /// 文字列はバッファに 1 回だけ置く (二重保持しない)。
    #[test]
    fn strings_are_stored_once() {
        let mut i = Interner::new();
        for w in ["foo", "bar", "foo", "baz", "bar"] {
            i.intern(w);
        }
        assert_eq!(i.buf, "foobarbaz");
    }

    /// `u32::MAX` は予約 (index と同じ方針)。最後の有効な番号は `u32::MAX - 1`。
    #[test]
    fn reserved_max_number() {
        assert_eq!(next_symbol_number(0), 0);
        assert_eq!(next_symbol_number(u32::MAX as usize - 1), u32::MAX - 1);
    }

    #[test]
    #[should_panic(expected = "u32::MAX is reserved")]
    fn reserved_max_number_panics() {
        let _ = next_symbol_number(u32::MAX as usize);
    }
}
