//! 配置の補助: [`ArrayLayout`]、[`FrameLayout`]、[`ConstPool`] (plan.md §5.3、§5.4、M1-T14a)。
//!
//! - **unpacked 配列の添字の計算はこのモジュールのメソッドだけで行う** (U-5 の承認の条件)。
//!   interp・mirgen・runtime に `elem_words * idx` を直書きしない (M5 で [`ElemPacking`] に密な配置を足すため)。
//! - 配置が [`WordOffset`] (`u32` ワード) を溢れたら [`LayoutError`] を返す (panic しない。R-24。
//!   mirgen が `EL` 診断にする)。

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use svsim_common::{Idx, IndexVec, WordOffset};
use svsim_logic::ops::select::{Index, index_value, index_value2};
use svsim_logic::{BitRef, LogicRef, top_mask, words_for};

use crate::ids::ConstRef;
use crate::vtype::VType;

// ---------------------------------------------------------------------------------------------
// 配置の誤り
// ---------------------------------------------------------------------------------------------

/// 配置の誤り (mirgen が `EL` 診断にする。R-24)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum LayoutError {
    /// 配置のワード数が `u32` (= [`WordOffset`] で表せる範囲) を溢れる。`words` は必要なワード数 (飽和)。
    TooLarge {
        /// 必要なワード数 (`u128` で計算し、溢れたら `u128::MAX`)。
        words: u128,
    },
    /// 次元が 1 つも無い配列。
    NoDims,
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LayoutError::TooLarge { words } => write!(
                f,
                "storage of {words} words does not fit in the 2^32-word arena address space"
            ),
            LayoutError::NoDims => f.write_str("unpacked array has no dimensions"),
        }
    }
}

impl std::error::Error for LayoutError {}

// ---------------------------------------------------------------------------------------------
// unpacked 配列
// ---------------------------------------------------------------------------------------------

/// unpacked 配列の要素の詰め方 (U-5)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ElemPacking {
    /// 要素ごとに packed の配置 (M0 の契約) をそのまま並べる。要素の間隔 = 要素のワード数 (M1)。
    /// M5 の候補: `Dense8`、`Dense16`、`Dense32`。
    Words,
}

/// unpacked 配列の配置 (plan.md §5.3、IEEE 1800-2023 §7.4)。
///
/// 要素は **行優先** (最初の次元が最上位) で、各次元の中は**宣言の左の範囲から右へ**並べる
/// (`reg [7:0] m [0:3]` は `m[0]` が先頭、`reg [7:0] m [3:0]` は `m[3]` が先頭)。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ArrayLayout {
    /// 宣言の範囲 `(左, 右)` (§7.4.2)。`[N]` (C 形式、§7.4.2) は `(0, N-1)`。
    pub dims: Vec<(i64, i64)>,
    /// 要素 1 個のワード数 ([`VType::storage_words`])。
    pub elem_words: u32,
    /// 要素の詰め方。
    pub packing: ElemPacking,
}

impl ArrayLayout {
    /// 配置を作り、全体のワード数が `u32` に収まることを確かめる。
    pub fn new(dims: Vec<(i64, i64)>, elem_words: u32) -> Result<Self, LayoutError> {
        let a = ArrayLayout {
            dims,
            elem_words,
            packing: ElemPacking::Words,
        };
        a.total_words()?;
        Ok(a)
    }

    /// 次元 `k` の要素数 (`|左 - 右| + 1`)。`u64` を溢れたら `None` (`[i64::MIN:i64::MAX]`)。
    ///
    /// # Panics
    /// `k` が次元の数以上のとき。
    pub fn dim_len(&self, k: usize) -> Option<u64> {
        u64::try_from(self.dim_len_wide(k)).ok()
    }

    fn dim_len_wide(&self, k: usize) -> u128 {
        let (l, r) = self.dims[k];
        (i128::from(l) - i128::from(r)).unsigned_abs() + 1
    }

    /// 要素の総数。溢れたら `None`。
    pub fn elem_count(&self) -> Option<u64> {
        let mut n: u64 = 1;
        for k in 0..self.dims.len() {
            n = n.checked_mul(self.dim_len(k)?)?;
        }
        Some(n)
    }

    /// 配列全体のワード数 (plan.md §5.3)。`u32` を溢れたら `Err(TooLarge)` (R-24)。
    pub fn total_words(&self) -> Result<u32, LayoutError> {
        if self.dims.is_empty() {
            return Err(LayoutError::NoDims);
        }
        let mut n: u128 = u128::from(self.elem_words);
        for k in 0..self.dims.len() {
            n = n.saturating_mul(self.dim_len_wide(k));
        }
        u32::try_from(n).map_err(|_| LayoutError::TooLarge { words: n })
    }

    /// 次元 `k` の添字 (宣言の範囲の値) を、その次元の中の位置 (左端 = 0) にする。範囲外なら `None`。
    fn dim_pos(&self, k: usize, i: i64) -> Option<u64> {
        let (l, r) = self.dims[k];
        let (lo, hi) = if l <= r { (l, r) } else { (r, l) };
        if i < lo || i > hi {
            return None;
        }
        let d = if l <= r {
            i128::from(i) - i128::from(l)
        } else {
            i128::from(l) - i128::from(i)
        };
        Some(d as u64)
    }

    /// 添字 (宣言の範囲の値、次元の順) → 行優先の通し番号。
    /// 添字の数が次元の数と違う、または範囲外なら `None` (§11.5.1、§7.4.6)。
    pub fn linear_index(&self, idx: &[i64]) -> Option<u64> {
        if idx.len() != self.dims.len() {
            return None;
        }
        let mut lin: u64 = 0;
        for (k, &i) in idx.iter().enumerate() {
            let p = self.dim_pos(k, i)?;
            lin = lin.checked_mul(self.dim_len(k)?)?.checked_add(p)?;
        }
        Some(lin)
    }

    /// 通し番号 → 添字 (宣言の範囲の値)。`out` の長さは次元の数であること。範囲外なら `false`。
    ///
    /// `$readmem` (§21.4) や VCD で全要素を順にたどるときに使う。
    pub fn index_of_linear(&self, mut lin: u64, out: &mut [i64]) -> bool {
        if out.len() != self.dims.len() || self.elem_count().is_none_or(|n| lin >= n) {
            return false;
        }
        for k in (0..self.dims.len()).rev() {
            // elem_count が Some なので各次元の長さも u64 に収まる。
            let n = self.dim_len(k).unwrap_or(u64::MAX);
            let p = i128::from(lin % n);
            lin /= n;
            let (l, r) = self.dims[k];
            // 結果は宣言の範囲の中なので i64 に収まる。
            out[k] = if l <= r {
                i128::from(l) + p
            } else {
                i128::from(l) - p
            } as i64;
        }
        true
    }

    /// 通し番号の要素のワードオフセット。範囲外、または要素の終わりが `u32::MAX` ワードを超えるなら `None`。
    pub fn elem_offset_linear(&self, base: WordOffset, lin: u64) -> Option<WordOffset> {
        if lin >= self.elem_count()? {
            return None;
        }
        match self.packing {
            ElemPacking::Words => {
                let off =
                    u64::from(base.0).checked_add(lin.checked_mul(u64::from(self.elem_words))?)?;
                // 要素の終わりもアリーナのアドレス (u32 ワード) の範囲に収まること。
                if off + u64::from(self.elem_words) > u64::from(u32::MAX) {
                    return None;
                }
                u32::try_from(off).ok().map(WordOffset)
            }
        }
    }

    /// 添字 (宣言の範囲の値) → 要素のワードオフセット。範囲外なら `None` (§11.5.1, §7.4.6)。
    ///
    /// X/Z の添字は呼び出し側が `None` として扱う (この関数には既知の値だけを渡す)。
    pub fn elem_offset(&self, base: WordOffset, idx: &[i64]) -> Option<WordOffset> {
        self.elem_offset_linear(base, self.linear_index(idx)?)
    }
}

// ---------------------------------------------------------------------------------------------
// フレーム
// ---------------------------------------------------------------------------------------------

/// フレームのヘッダのワード数 (`env: FrameRef`、`refs: u32`、`size: u32`。plan.md §5.4)。
pub const FRAME_HEADER_WORDS: u32 = 2;

/// 本体 (`Body`) 1 つ分のフレームの大きさと空きリストの区分 (plan.md §5.4、N-12)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FrameLayout {
    /// ワード数 (ヘッダ [`FRAME_HEADER_WORDS`] を含む)。
    pub words: u32,
    /// 空きリストの区分。mirgen が本体ごとに振る番号で、同じワード数の本体は同じ区分 ([`FrameClasses`])。
    pub class: u32,
}

impl FrameLayout {
    /// ヘッダだけのフレーム (区分 `class`)。
    pub const fn header_only(class: u32) -> Self {
        FrameLayout {
            words: FRAME_HEADER_WORDS,
            class,
        }
    }
}

/// フレームの中の置き場所を順に割り当てる補助 (mirgen 用)。ヘッダの直後から詰める。
#[derive(Clone, Debug)]
pub struct FrameBuilder {
    next: u32,
}

impl Default for FrameBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameBuilder {
    /// ヘッダの直後から始める。
    pub const fn new() -> Self {
        FrameBuilder {
            next: FRAME_HEADER_WORDS,
        }
    }

    /// `words` ワードを割り当て、フレームの中のワードオフセットを返す。`u32` を溢れたら `Err`。
    pub fn alloc(&mut self, words: u32) -> Result<u32, LayoutError> {
        let off = self.next;
        self.next = off.checked_add(words).ok_or(LayoutError::TooLarge {
            words: u128::from(off) + u128::from(words),
        })?;
        Ok(off)
    }

    /// ここまでのワード数 (ヘッダを含む)。
    pub fn words(&self) -> u32 {
        self.next
    }

    /// 区分表から区分を引いて [`FrameLayout`] にする。
    pub fn finish(self, classes: &mut FrameClasses) -> FrameLayout {
        FrameLayout {
            words: self.next,
            class: classes.class_for(self.next),
        }
    }
}

/// ワード数 → 空きリストの区分の表 (N-12)。区分は初めて見たワード数の順に 0, 1, 2, … (決定的)。
#[derive(Clone, Debug, Default)]
pub struct FrameClasses {
    map: BTreeMap<u32, u32>,
}

impl FrameClasses {
    /// 空の表。
    pub fn new() -> Self {
        Self::default()
    }

    /// `words` ワードのフレームの区分。
    pub fn class_for(&mut self, words: u32) -> u32 {
        let n = self.map.len() as u32;
        *self.map.entry(words).or_insert(n)
    }

    /// 区分の数。
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// 区分が無いか。
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

// ---------------------------------------------------------------------------------------------
// 定数プール
// ---------------------------------------------------------------------------------------------

/// 定数 1 個の記述。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ConstEntry {
    /// 型。
    pub ty: VType,
    /// `ConstPool` のワード列の中の開始位置。
    pub off: u32,
}

/// MIR の定数の表 (plan.md §5.1 `MirDesign.consts`)。
///
/// 値は M0 の配置の契約 (4 値は aval/bval のプレーン分離、2 値は aval だけ、実数は `f64` のビット列) の
/// ワード列で持つ。同じ型・同じワード列の定数は同じ [`ConstRef`] にまとめる (番号は最初に入れた順。決定的)。
#[derive(Clone, Default)]
pub struct ConstPool {
    entries: IndexVec<ConstRef, ConstEntry>,
    words: Vec<u64>,
    dedup: HashMap<(VType, Box<[u64]>), ConstRef>,
}

impl fmt::Debug for ConstPool {
    // dedup (HashMap) は反復順が決まらないので表示しない。
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConstPool")
            .field("entries", &self.entries)
            .field("words", &self.words)
            .finish()
    }
}

impl PartialEq for ConstPool {
    fn eq(&self, other: &Self) -> bool {
        self.entries == other.entries && self.words == other.words
    }
}

impl ConstPool {
    /// 空の表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 型 `ty` の値をワード列で入れる。
    ///
    /// # Panics
    /// `words.len() != ty.storage_words()`、`ty` が [`VType::Void`]、または整数で最上位ワードの
    /// 幅より上のビットが 0 でない (M0 の正規化不変条件) とき。
    pub fn push_words(&mut self, ty: VType, words: &[u64]) -> ConstRef {
        assert!(
            !matches!(ty, VType::Void),
            "ConstPool::push_words: void constant"
        );
        assert_eq!(
            words.len(),
            ty.storage_words() as usize,
            "ConstPool::push_words: word count does not match {ty}"
        );
        if let VType::Int {
            width, four_state, ..
        } = ty
        {
            let nw = words_for(width);
            if nw > 0 {
                let m = top_mask(width);
                let ok =
                    (words[nw - 1] & !m) == 0 && (!four_state || (words[2 * nw - 1] & !m) == 0);
                assert!(ok, "ConstPool::push_words: value is not normalized");
            }
        }
        if let Some(&c) = self.dedup.get(&(ty, words.into())) {
            return c;
        }
        let off = u32::try_from(self.words.len()).expect("ConstPool: too many words");
        self.words.extend_from_slice(words);
        let c = self.entries.push(ConstEntry { ty, off });
        self.dedup.insert((ty, words.into()), c);
        c
    }

    /// 4 値の整数の定数を入れる (型は `x` の幅、符号は `signed`)。
    pub fn push_logic(&mut self, signed: bool, x: LogicRef<'_>) -> ConstRef {
        let mut w = Vec::with_capacity(2 * x.num_words());
        w.extend_from_slice(x.aval());
        w.extend_from_slice(x.bval());
        self.push_words(VType::int(x.width(), signed, true), &w)
    }

    /// 2 値の整数の定数を入れる。
    pub fn push_bits(&mut self, signed: bool, x: BitRef<'_>) -> ConstRef {
        self.push_words(VType::int(x.width(), signed, false), x.words())
    }

    /// 幅 ≤ 64 の整数の定数を入れる (`v` は幅で切り詰める。4 値なら X/Z なし)。
    pub fn push_u64(&mut self, ty: VType, v: u64) -> ConstRef {
        let VType::Int {
            width, four_state, ..
        } = ty
        else {
            panic!("ConstPool::push_u64: not an integer type: {ty}");
        };
        assert!(width <= 64, "ConstPool::push_u64: width {width} > 64");
        let v = if width == 0 { 0 } else { v & top_mask(width) };
        if width == 0 {
            self.push_words(ty, &[])
        } else if four_state {
            self.push_words(ty, &[v, 0])
        } else {
            self.push_words(ty, &[v])
        }
    }

    /// 実数の定数を入れる (`f64` のビット列で比べるので `0.0` と `-0.0` は別)。
    pub fn push_real(&mut self, v: f64) -> ConstRef {
        self.push_words(VType::Real, &[v.to_bits()])
    }

    /// 定数の数。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 定数が無いか。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 定数 `c` があるか (検証器用)。
    pub fn contains(&self, c: ConstRef) -> bool {
        c.index() < self.entries.len()
    }

    /// 定数の型。
    pub fn ty(&self, c: ConstRef) -> VType {
        self.entries[c].ty
    }

    /// 定数のワード列 (M0 の配置)。
    pub fn words(&self, c: ConstRef) -> &[u64] {
        let e = self.entries[c];
        let n = e.ty.storage_words() as usize;
        &self.words[e.off as usize..e.off as usize + n]
    }

    /// 4 値の整数ならビュー。
    pub fn logic(&self, c: ConstRef) -> Option<LogicRef<'_>> {
        match self.entries[c].ty {
            VType::Int {
                width,
                four_state: true,
                ..
            } => Some(LogicRef::from_planar(width, self.words(c))),
            _ => None,
        }
    }

    /// 2 値の整数ならビュー。
    pub fn bits(&self, c: ConstRef) -> Option<BitRef<'_>> {
        match self.entries[c].ty {
            VType::Int {
                width,
                four_state: false,
                ..
            } => Some(BitRef::new(width, self.words(c))),
            _ => None,
        }
    }

    /// 実数なら値。
    pub fn real(&self, c: ConstRef) -> Option<f64> {
        match self.entries[c].ty {
            VType::Real => Some(f64::from_bits(self.words(c)[0])),
            _ => None,
        }
    }

    /// 添字としての値 (interp と同じ読み方。§11.5.1)。X/Z、整数でない定数、表に無い番号なら `Unknown`。
    pub fn index(&self, c: ConstRef) -> Index {
        if !self.contains(c) {
            return Index::Unknown;
        }
        let signed = matches!(self.ty(c), VType::Int { signed: true, .. });
        match (self.logic(c), self.bits(c)) {
            (Some(v), _) => index_value(v, signed),
            (_, Some(v)) => index_value2(v, signed),
            _ => Index::Unknown,
        }
    }

    /// すべての定数 (番号順)。
    pub fn iter(&self) -> impl Iterator<Item = (ConstRef, ConstEntry)> + '_ {
        self.entries.iter_enumerated().map(|(c, e)| (c, *e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// §7.4.2: `[0:3]` と `[3:0]` は左の範囲が先頭。
    #[test]
    fn elem_offset_follows_left_bound() {
        let up = ArrayLayout::new(vec![(0, 3)], 2).unwrap();
        assert_eq!(up.elem_offset(WordOffset(10), &[0]), Some(WordOffset(10)));
        assert_eq!(up.elem_offset(WordOffset(10), &[3]), Some(WordOffset(16)));
        assert_eq!(up.elem_offset(WordOffset(10), &[4]), None);
        assert_eq!(up.elem_offset(WordOffset(10), &[-1]), None);
        let down = ArrayLayout::new(vec![(3, 0)], 2).unwrap();
        assert_eq!(down.elem_offset(WordOffset(0), &[3]), Some(WordOffset(0)));
        assert_eq!(down.elem_offset(WordOffset(0), &[0]), Some(WordOffset(6)));
        assert_eq!(down.total_words(), Ok(8));
    }

    #[test]
    fn frame_classes_are_first_seen_order() {
        let mut c = FrameClasses::new();
        assert_eq!(c.class_for(10), 0);
        assert_eq!(c.class_for(4), 1);
        assert_eq!(c.class_for(10), 0);
        assert_eq!(c.len(), 2);
    }

    #[test]
    fn const_pool_dedups() {
        let mut p = ConstPool::new();
        let a = p.push_u64(VType::INTEGER, 5);
        let b = p.push_u64(VType::INTEGER, 5);
        let c = p.push_u64(VType::INT, 5);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(p.words(a), &[5, 0]);
        assert_eq!(p.words(c), &[5]);
    }
}
