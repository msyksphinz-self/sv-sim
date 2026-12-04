//! `FrameArena` (plan.md §5.4、M1-T13)。
//!
//! フレームは活性化 (プロセス本体、fork の子、サブルーチンの呼び出し 1 回) ごとのワード列で、
//! [`svsim_common::WordArena`] とは別の伸びるワード列に置く。
//!
//! # フレームの形
//! ```text
//! word 0: env (下位 32 ビット、FrameRef) | refs (上位 32 ビット)
//! word 1: size (下位 32 ビット、ヘッダを含むワード数) | class (上位 32 ビット、空きリストの区分)
//! word 2..size: automatic 変数と一時値 (FrameLayout の配置。svsim-mir の Body.autos/temps の off)
//! ```
//!
//! # 決定性 (N-12)
//! - 空きリストは区分 ([`FrameLayout::class`]) ごとの `Vec` で、LIFO で再利用する (O(1))。
//!   空きが無ければ末尾に伸ばす。実行順が決定的なので [`FrameRef`] の値も決定的。
//! - 確保したフレームはヘッダの後を 0 で埋める (一時値は 0)。automatic 変数の初期値 (4 値は X) は
//!   [`FrameArena::init_autos`] で書く (N-6。`FrameLayout` は automatic 変数の型を持たないため)。
//! - 解放したフレームもヘッダの後を 0 で埋める。これで [`FrameArena::content_hash`] は生きている
//!   フレームの内容と、確保の履歴 (ヘッダ) だけで決まる。

use std::fmt;

use svsim_common::{IndexVec, WordOffset};
use svsim_logic::top_mask;
use svsim_mir::{AutoId, AutoInfo, FRAME_HEADER_WORDS, FrameLayout, VType};

/// `FrameArena` の中のフレームの先頭 (ワードオフセット)。[`FrameRef::NONE`] は「無し」。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct FrameRef(u32);

impl FrameRef {
    /// 無し (env の終わり、フレームを持たない)。
    pub const NONE: FrameRef = FrameRef(u32::MAX);

    /// 生の値から作る (スナップショットの復元・テスト用)。
    pub const fn from_u32(raw: u32) -> Self {
        FrameRef(raw)
    }

    /// 生の値 (`FrameArena` のワードオフセット)。
    pub const fn as_u32(self) -> u32 {
        self.0
    }

    /// [`FrameRef::NONE`] か。
    pub const fn is_none(self) -> bool {
        self.0 == u32::MAX
    }
}

/// フレームの確保の失敗。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FrameError {
    /// 生きているフレームの合計が上限 (`--max-frame-words`) を超える、
    /// またはワード列が `u32` のオフセットで表せる大きさを超える (R-7)。
    Limit {
        /// 上限 (ワード数)。
        limit_words: u64,
        /// 確保しようとしたフレームのワード数。
        requested: u32,
    },
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FrameError::Limit {
                limit_words,
                requested,
            } => write!(
                f,
                "frame storage limit exceeded: allocating {requested} words would exceed \
                 --max-frame-words {limit_words}"
            ),
        }
    }
}

impl std::error::Error for FrameError {}

/// 活性化のフレームを置くワード列 (plan.md §5.4)。添字とワード列だけで `Clone` できる (M4 のスナップショット)。
#[derive(Clone, PartialEq, Eq)]
pub struct FrameArena {
    words: Vec<u64>,
    /// 区分ごとの空きリスト (LIFO)。
    free: Vec<Vec<FrameRef>>,
    live_words: u64,
    limit_words: u64,
}

impl fmt::Debug for FrameArena {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FrameArena")
            .field("len_words", &self.words.len())
            .field("live_words", &self.live_words)
            .field("limit_words", &self.limit_words)
            .field(
                "content_hash",
                &format_args!("{:#018x}", self.content_hash()),
            )
            .finish()
    }
}

impl FrameArena {
    /// 空のフレームの列を作る。`limit_words` は生きているフレームの合計の上限 (`--max-frame-words`)。
    pub fn new(limit_words: u64) -> Self {
        FrameArena {
            words: Vec::new(),
            free: Vec::new(),
            live_words: 0,
            limit_words,
        }
    }

    /// 上限 (ワード数)。
    pub fn limit_words(&self) -> u64 {
        self.limit_words
    }

    /// 生きているフレームの合計のワード数。
    pub fn live_words(&self) -> u64 {
        self.live_words
    }

    /// ワード列の長さ (解放済みのフレームを含む)。
    pub fn len_words(&self) -> usize {
        self.words.len()
    }

    /// フレームを確保する (plan.md §5.4)。
    ///
    /// ヘッダ (env、refs = 1、size、class) を書き、ヘッダの後を 0 で埋める (一時値は 0。N-6)。
    /// automatic 変数の初期値は [`init_autos`](Self::init_autos) で書くこと。
    /// `env` が [`FrameRef::NONE`] でなければ `env` を [`retain`](Self::retain) する
    /// (解放のときに [`release`](Self::release) が env の参照を 1 つ返すのと対になる)。
    ///
    /// 同じ区分の空きがあれば最後に解放したものを使う (LIFO、N-12)。無ければ末尾に伸ばす。
    /// 生きているフレームの合計が上限を超えるなら `Err` (何も変えない)。
    pub fn alloc(&mut self, layout: &FrameLayout, env: FrameRef) -> Result<FrameRef, FrameError> {
        let size = layout.words.max(FRAME_HEADER_WORDS);
        let err = FrameError::Limit {
            limit_words: self.limit_words,
            requested: size,
        };
        let new_live = self.live_words.checked_add(u64::from(size)).ok_or(err)?;
        if new_live > self.limit_words {
            return Err(err);
        }
        let class = layout.class as usize;
        let reused = self.free.get_mut(class).and_then(|v| v.pop());
        let f = match reused {
            Some(f) => {
                debug_assert_eq!(self.size_of(f), size, "FrameArena: class/size mismatch");
                f
            }
            None => {
                let off = self.words.len();
                let end = off.checked_add(size as usize).ok_or(err)?;
                // FrameRef は u32 で、u32::MAX は NONE なので、末尾がそれを超えないこと。
                if end > u32::MAX as usize {
                    return Err(err);
                }
                self.words.resize(end, 0);
                FrameRef(off as u32)
            }
        };
        let base = f.0 as usize;
        self.words[base] = u64::from(env.0) | (1u64 << 32);
        self.words[base + 1] = u64::from(size) | (u64::from(layout.class) << 32);
        self.words[base + FRAME_HEADER_WORDS as usize..base + size as usize].fill(0);
        self.live_words = new_live;
        if !env.is_none() {
            self.retain(env);
        }
        Ok(f)
    }

    /// automatic 変数を初期値にする (4 値の整数は X、2 値と実数は 0。§6.21、§13.4.2、plan.md §5.4)。
    ///
    /// `autos` は `f` を確保した本体の `Body.autos`。unpacked 配列は全要素を初期値にする。
    pub fn init_autos(&mut self, f: FrameRef, autos: &IndexVec<AutoId, AutoInfo>) {
        for a in autos.iter() {
            let VType::Int {
                width,
                four_state: true,
                ..
            } = a.ty
            else {
                continue; // 2 値・実数・イベントは 0 (alloc で埋めてある)
            };
            let ew = a.ty.storage_words();
            let n_elems = match &a.array {
                Some(arr) => arr.elem_count().unwrap_or(0),
                None => 1,
            };
            for lin in 0..n_elems {
                let off = match &a.array {
                    Some(arr) => match arr.elem_offset_linear(WordOffset(a.off), lin) {
                        Some(o) => o.0,
                        None => continue,
                    },
                    None => a.off,
                };
                fill_x(self.words_mut(f, off, ew), width);
            }
        }
    }

    /// 参照数を 1 増やす (fork の子が親のフレームを env として参照するとき)。
    pub fn retain(&mut self, f: FrameRef) {
        let w = &mut self.words[f.0 as usize];
        let refs = (*w >> 32) + 1;
        *w = (*w & 0xffff_ffff) | (refs << 32);
    }

    /// 参照数を 1 減らす。0 になったら空きリストに返し、env の参照も 1 つ返す (env をたどって繰り返す)。
    ///
    /// # Panics
    /// 参照数が既に 0 のとき (二重解放。呼び出し側の誤り)。
    pub fn release(&mut self, f: FrameRef) {
        let mut cur = f;
        while !cur.is_none() {
            let base = cur.0 as usize;
            let w = self.words[base];
            let refs = w >> 32;
            assert!(refs > 0, "FrameArena::release: double release of {cur:?}");
            let refs = refs - 1;
            self.words[base] = (w & 0xffff_ffff) | (refs << 32);
            if refs > 0 {
                return;
            }
            let env = FrameRef((w & 0xffff_ffff) as u32);
            let hdr1 = self.words[base + 1];
            let size = (hdr1 & 0xffff_ffff) as u32;
            let class = (hdr1 >> 32) as usize;
            self.words[base + FRAME_HEADER_WORDS as usize..base + size as usize].fill(0);
            self.live_words -= u64::from(size);
            if self.free.len() <= class {
                self.free.resize_with(class + 1, Vec::new);
            }
            self.free[class].push(cur);
            cur = env;
        }
    }

    /// env を `up` 段たどる (`up = 0` は `f` 自身)。途中で [`FrameRef::NONE`] になったら NONE。
    pub fn env(&self, f: FrameRef, up: u8) -> FrameRef {
        let mut cur = f;
        for _ in 0..up {
            if cur.is_none() {
                return FrameRef::NONE;
            }
            cur = FrameRef((self.words[cur.0 as usize] & 0xffff_ffff) as u32);
        }
        cur
    }

    /// 参照数 (テスト・検査用)。
    pub fn refs(&self, f: FrameRef) -> u32 {
        (self.words[f.0 as usize] >> 32) as u32
    }

    /// フレームのワード数 (ヘッダを含む)。
    pub fn size_of(&self, f: FrameRef) -> u32 {
        (self.words[f.0 as usize + 1] & 0xffff_ffff) as u32
    }

    /// フレームの区分。
    pub fn class_of(&self, f: FrameRef) -> u32 {
        (self.words[f.0 as usize + 1] >> 32) as u32
    }

    /// フレーム `f` の中の `[off, off + len)` (off はヘッダを含めた先頭から)。
    ///
    /// # Panics
    /// 範囲がフレームの外のとき (debug ビルドで検査)、またはワード列の外のとき。
    #[inline]
    pub fn words(&self, f: FrameRef, off: u32, len: u32) -> &[u64] {
        debug_assert!(
            off + len <= self.size_of(f),
            "FrameArena::words: out of frame"
        );
        let s = f.0 as usize + off as usize;
        &self.words[s..s + len as usize]
    }

    /// フレーム `f` の中の `[off, off + len)` (可変)。
    ///
    /// # Panics
    /// [`words`](Self::words) と同じ。
    #[inline]
    pub fn words_mut(&mut self, f: FrameRef, off: u32, len: u32) -> &mut [u64] {
        debug_assert!(
            off + len <= self.size_of(f),
            "FrameArena::words_mut: out of frame"
        );
        let s = f.0 as usize + off as usize;
        &mut self.words[s..s + len as usize]
    }

    /// 互いに重ならない複数の可変スライスを同時に取る (`(フレーム, off, len)` の組。interp が dst と
    /// src を同時に取るため。plan.md §6.6)。戻り値の `k` 番目は `ranges[k]` に対応する。
    ///
    /// 長さ 0 でない区間どうしが重なるなら `None`。
    ///
    /// # Panics
    /// 区間がワード列の外のとき。
    pub fn disjoint_mut<const N: usize>(
        &mut self,
        ranges: [(FrameRef, u32, u32); N],
    ) -> Option<[&mut [u64]; N]> {
        let mut spans = [(0usize, 0usize); N];
        for (span, &(f, off, len)) in spans.iter_mut().zip(ranges.iter()) {
            let lo = f.0 as usize + off as usize;
            let hi = lo + len as usize;
            assert!(
                hi <= self.words.len(),
                "FrameArena::disjoint_mut: out of range"
            );
            *span = (lo, hi);
        }
        for i in 0..N {
            let (lo_i, hi_i) = spans[i];
            if lo_i == hi_i {
                continue;
            }
            for &(lo_j, hi_j) in &spans[i + 1..] {
                if lo_j != hi_j && lo_i < hi_j && lo_j < hi_i {
                    return None;
                }
            }
        }
        let mut order = [0usize; N];
        for (k, o) in order.iter_mut().enumerate() {
            *o = k;
        }
        order.sort_unstable_by_key(|&k| spans[k].0);
        let mut out: [Option<&mut [u64]>; N] = [const { None }; N];
        let mut rest: &mut [u64] = &mut self.words;
        let mut cursor = 0usize;
        for &k in &order {
            let (lo, hi) = spans[k];
            if lo == hi {
                out[k] = Some(&mut []);
                continue;
            }
            let (_, tail) = std::mem::take(&mut rest).split_at_mut(lo - cursor);
            let (piece, tail) = tail.split_at_mut(hi - lo);
            out[k] = Some(piece);
            rest = tail;
            cursor = hi;
        }
        Some(out.map(|s| s.expect("disjoint_mut: every range is assigned")))
    }

    /// 決定性テスト用の内容ハッシュ (ワード列全体の FNV-1a 64。[`svsim_common::WordArena::content_hash`]
    /// と同じ定義)。空きリストと上限は含めない (ワード列が同じなら空きリストも同じになる)。
    pub fn content_hash(&self) -> u64 {
        fnv1a_words(&self.words)
    }
}

/// 4 値の値 (`2·nw` ワード、プレーン分離) を全ビット X (aval = 1, bval = 1) にする。
pub(crate) fn fill_x(w: &mut [u64], width: u32) {
    fill_planes(w, width, true, true);
}

/// 4 値の値を全ビット Z (aval = 0, bval = 1) にする。
pub(crate) fn fill_z(w: &mut [u64], width: u32) {
    fill_planes(w, width, false, true);
}

fn fill_planes(w: &mut [u64], width: u32, a: bool, b: bool) {
    let nw = w.len() / 2;
    if nw == 0 {
        return;
    }
    let m = top_mask(width);
    for (plane, on) in [(0usize, a), (1usize, b)] {
        let p = &mut w[plane * nw..(plane + 1) * nw];
        if on {
            p.fill(u64::MAX);
            p[nw - 1] = m;
        } else {
            p.fill(0);
        }
    }
}

/// FNV-1a 64 をワード列 (リトルエンディアンの 8 バイトずつ) にかける。
pub(crate) fn fnv1a_words(words: &[u64]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for w in words {
        for b in w.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use svsim_common::Idx;

    fn layout(words: u32, class: u32) -> FrameLayout {
        FrameLayout { words, class }
    }

    /// plan.md §5.4 / N-12: 同じ区分は LIFO で再利用、別の区分は再利用しない。
    #[test]
    fn lifo_reuse_per_class() {
        let mut fa = FrameArena::new(1 << 20);
        let a = fa.alloc(&layout(4, 0), FrameRef::NONE).unwrap();
        let b = fa.alloc(&layout(4, 0), FrameRef::NONE).unwrap();
        fa.release(a);
        fa.release(b);
        let c = fa.alloc(&layout(6, 1), FrameRef::NONE).unwrap();
        assert_ne!(c, a);
        assert_ne!(c, b);
        assert_eq!(fa.alloc(&layout(4, 0), FrameRef::NONE).unwrap(), b);
        assert_eq!(fa.alloc(&layout(4, 0), FrameRef::NONE).unwrap(), a);
    }

    /// N-6: 再利用したフレームの一時値は 0、automatic 変数 (4 値) は X。
    #[test]
    fn reused_frame_is_reinitialized() {
        let mut fa = FrameArena::new(1 << 20);
        let f = fa.alloc(&layout(6, 0), FrameRef::NONE).unwrap();
        fa.words_mut(f, 2, 4).fill(0x1234);
        fa.release(f);
        let g = fa.alloc(&layout(6, 0), FrameRef::NONE).unwrap();
        assert_eq!(f, g);
        assert_eq!(fa.words(g, 2, 4), &[0, 0, 0, 0]);
        let mut autos = IndexVec::new();
        autos.push(AutoInfo {
            name: None,
            ty: VType::int(8, false, true),
            off: 2,
            array: None,
        });
        autos.push(AutoInfo {
            name: None,
            ty: VType::INT,
            off: 4,
            array: None,
        });
        fa.init_autos(g, &autos);
        assert_eq!(fa.words(g, 2, 2), &[0xff, 0xff]);
        assert_eq!(fa.words(g, 4, 1), &[0]);
        let _ = AutoId::new(0);
    }

    /// env と参照数 (fork の子が親のフレームを参照する。plan.md §5.4、Q-2)。
    #[test]
    fn env_and_refcount() {
        let mut fa = FrameArena::new(1 << 20);
        let outer = fa.alloc(&layout(3, 0), FrameRef::NONE).unwrap();
        let parent = fa.alloc(&layout(3, 0), outer).unwrap();
        assert_eq!(fa.refs(outer), 2);
        let child = fa.alloc(&layout(4, 1), parent).unwrap();
        assert_eq!(fa.refs(parent), 2);
        assert_eq!(fa.env(child, 0), child);
        assert_eq!(fa.env(child, 1), parent);
        assert_eq!(fa.env(child, 2), outer);
        assert_eq!(fa.env(child, 3), FrameRef::NONE);
        fa.release(child);
        assert_eq!(fa.refs(parent), 1);
        fa.release(parent);
        assert_eq!(fa.refs(outer), 1);
        fa.release(outer);
        assert_eq!(fa.live_words(), 0);
    }

    /// R-7: 上限を超える確保は Err。上限ちょうどは OK。
    #[test]
    fn limit() {
        let mut fa = FrameArena::new(10);
        let a = fa.alloc(&layout(6, 0), FrameRef::NONE).unwrap();
        assert!(fa.alloc(&layout(5, 1), FrameRef::NONE).is_err());
        assert!(fa.alloc(&layout(4, 2), FrameRef::NONE).is_ok());
        fa.release(a);
        assert!(fa.alloc(&layout(6, 0), FrameRef::NONE).is_ok());
    }

    #[test]
    fn disjoint() {
        let mut fa = FrameArena::new(1 << 20);
        let a = fa.alloc(&layout(4, 0), FrameRef::NONE).unwrap();
        let b = fa.alloc(&layout(4, 0), FrameRef::NONE).unwrap();
        let [x, y] = fa.disjoint_mut([(b, 2, 2), (a, 2, 2)]).unwrap();
        x[0] = 7;
        y[1] = 9;
        assert_eq!(fa.words(b, 2, 1), &[7]);
        assert_eq!(fa.words(a, 3, 1), &[9]);
        assert!(fa.disjoint_mut([(a, 2, 2), (a, 3, 1)]).is_none());
    }
}
