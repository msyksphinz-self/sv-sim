//! 待ち合わせのリスト (plan.md §6.3、R-2、N-1、M1-T13)。
//!
//! 信号ごとに [`WaitList`] を持ち、`Suspend::Wait` を受けたスレッドを登録順に並べる。
//! 起こすときは世代 (`gens[th]`、[`ThreadId`] の枠ごとの単調増加の `u64`) が一致する登録だけが有効で、
//! 起きたスレッドの他の登録は世代の不一致で無効になる (取り除かずに `dead` を数える)。
//!
//! **詰め直し** (R-2): 登録を足すとき、または走査した後に `dead * 2 > len` かつ `len >= 8` なら、
//! 無効な登録を順序を保って取り除く (`retain`。`swap_remove` は使わない)。これで各リストの長さは
//! 「有効な登録の 2 倍 + 8」以下に保たれる。決定的。

use svsim_common::IndexVec;
use svsim_mir::EdgeFilter;

use crate::thread::ThreadId;

/// 待ち合わせの登録 1 件。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct WaitEntry {
    /// 待っているスレッド。
    pub th: ThreadId,
    /// 登録したときの世代 (`gens[th]`)。今の世代と違えば無効。
    pub generation: u64,
    /// エッジの条件。
    pub edge: EdgeFilter,
}

/// 信号 1 つの待ち合わせのリスト (登録順)。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct WaitList {
    entries: Vec<WaitEntry>,
    /// 無効な登録の数 (世代の不一致)。
    dead: u32,
}

/// 詰め直しを考える最小の長さ。
const COMPACT_MIN_LEN: usize = 8;

impl WaitList {
    /// 空のリスト。
    pub fn new() -> Self {
        Self::default()
    }

    /// 登録の数 (無効なものを含む)。R-2 の検査用。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 登録が無いか。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 無効な登録の数。
    pub fn dead(&self) -> u32 {
        self.dead
    }

    /// 有効な登録の数 (`len - dead`)。0 なら書き込みで旧値と比べる必要が無い (plan.md §2.6)。
    pub fn live(&self) -> usize {
        self.entries.len() - self.dead as usize
    }

    /// 登録 (無効なものを含む、登録順)。
    pub fn entries(&self) -> &[WaitEntry] {
        &self.entries
    }

    /// 登録を末尾に足し、必要なら詰め直す。
    pub(crate) fn push(&mut self, e: WaitEntry, gens: &IndexVec<ThreadId, u64>) {
        self.entries.push(e);
        self.maybe_compact(gens);
    }

    /// 無効な登録が 1 件増えた (スレッドが起きた・終わった)。
    pub(crate) fn mark_dead(&mut self) {
        self.dead += 1;
        debug_assert!(self.dead as usize <= self.entries.len());
    }

    /// 条件を満たせば無効な登録を順序を保って取り除く (R-2)。
    pub(crate) fn maybe_compact(&mut self, gens: &IndexVec<ThreadId, u64>) {
        let len = self.entries.len();
        if len >= COMPACT_MIN_LEN && (self.dead as usize) * 2 > len {
            self.entries.retain(|e| gens[e.th] == e.generation);
            self.dead = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svsim_common::Idx;

    /// R-2: 無効な登録が半分を超えたら詰め直す。順序は保つ。
    #[test]
    fn compaction_keeps_order() {
        let mut gens: IndexVec<ThreadId, u64> = IndexVec::new();
        for _ in 0..10 {
            gens.push(0);
        }
        let mut wl = WaitList::new();
        for i in 0..8 {
            wl.push(
                WaitEntry {
                    th: ThreadId::new(i),
                    generation: 0,
                    edge: EdgeFilter::Any,
                },
                &gens,
            );
        }
        // 0,2,4,6,1 を無効に (5 件 > 8/2)。
        for i in [0, 2, 4, 6, 1] {
            gens[ThreadId::new(i)] += 1;
            wl.mark_dead();
        }
        wl.maybe_compact(&gens);
        let ths: Vec<usize> = wl.entries().iter().map(|e| e.th.index()).collect();
        assert_eq!(ths, vec![3, 5, 7]);
        assert_eq!(wl.dead(), 0);
        assert_eq!(wl.live(), 3);
    }
}
