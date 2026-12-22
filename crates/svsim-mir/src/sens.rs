//! 連続代入・ポート接続の静的な感度の表 (IEEE 1800-2023 §10.3.2、M1 plan §6.5 規則 2、M2-T11d)。
//!
//! 本体が信号の定数の選択 (`v[3]`、`v[7:4]`、`mem[2]`) だけを読むなら、そのビットの変化だけで起こす。信号単位で
//! 起こすと、`assign y[i] = ~v[i];` が N 個ある設計で、`v` の 1 ビットの変化に N に比例する費用が掛かる。
//!
//! # 範囲の決め方
//! 起こす信号は、ソースから決めた感度リスト ([`SensList`](crate::ir::SensList)) のもの。その中で本体が読む範囲を、
//! 下ろした本体から集める ([`StaticSensTable::build`])。mirgen が表を作るのにも検証器が確かめるのにも同じ関数を使う。
//! 次のときは信号全体とみなす:
//! - 動的な選択、信号全体の読み、信号の全ビットを覆う範囲、整数でない信号。
//! - 本体に関数の呼び出しか、値が引数だけで決まらないシステム関数 (`$random`、`$time` 等) がある。関数が中で読む信号や
//!   static 変数は感度に入らないので、起きる回数を減らすと結果が変わりうる。
//! - 感度リストにあるのに本体が読んでいない信号 (下ろすときに消えた読み、枠だけの本体)。
//!
//! 読む範囲が信号の外 (常に X。§11.5.1) なら、その読みは起こさない。
//!
//! # 局所番号と実体
//! 本体は特殊化で共有し、局所番号で書いてある。読む側の局所番号は信号全体を指す (規則 (1)。部分選択でつないだポートも、
//! 子の信号が自分の格納を持ち、親と同じビットはネットの単位が両方に書く) ので、選択のビットの位置はそのまま実体の位置に
//! なる。配列の要素の番号は、実体の信号の配置で決める。

use std::ops::Range;

use svsim_common::{Idx, IndexVec};
use svsim_logic::ops::select::Index;

use crate::ids::{LocalSigId, ProcId, ProcInstId, SignalId};
use crate::ir::{
    BitSel, Body, Inst, MirDesign, Operand, Place, ProcKind, Sel, SignalInfo, SlotEntry, SysArg,
    Terminator,
};
use crate::net::sens_pos;

// ---------------------------------------------------------------------------------------------
// 本体の読み
// ---------------------------------------------------------------------------------------------

/// 連続代入・ポート接続の本体が読む信号。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct BodyReads {
    /// 読む場所 (局所番号の順)。
    pub(crate) places: Vec<(LocalSigId, Sel)>,
    /// 値が、読む場所の値だけで決まるか。偽なら (モジュールの doc の関数の呼び出し等)、感度の信号は全体とみなす。
    pub(crate) pure: bool,
    /// 遅延の式を持つか。遅延の式の読みは感度に入らない (§10.3.3)。
    pub(crate) delayed: bool,
}

impl BodyReads {
    /// `body` の読みを集める。命令の種類を全部書き出してあるので、種類が増えるとコンパイルが通らなくなる。
    pub(crate) fn of(body: &Body) -> Self {
        let mut r = BodyReads {
            pure: true,
            ..Default::default()
        };
        for b in &body.blocks {
            for i in &b.insts {
                r.inst(body, i);
            }
            r.term(body, &b.term);
        }
        r.places
            .sort_unstable_by_key(|(s, sel)| (*s, sel.elem.map(|e| (e.start, e.len))));
        r.places.dedup();
        r
    }

    /// 局所番号 `s` の読み。
    pub(crate) fn of_slot(&self, s: LocalSigId) -> &[(LocalSigId, Sel)] {
        let a = self.places.partition_point(|p| p.0 < s);
        let n = self.places[a..].partition_point(|p| p.0 == s);
        &self.places[a..a + n]
    }

    fn operand(&mut self, o: &Operand) {
        match o {
            Operand::Sig(p) => self.places.push((p.slot, p.sel)),
            Operand::Const(_) | Operand::Temp(_) | Operand::Auto(_) => {}
        }
    }

    fn operands<'a>(&mut self, v: impl IntoIterator<Item = &'a Operand>) {
        v.into_iter().for_each(|o| self.operand(o));
    }

    fn sys_args(&mut self, args: &[SysArg]) {
        for a in args {
            match a {
                SysArg::Val(o) => self.operand(o),
                // 今の値も読む。
                SysArg::Out(Place::Sig(p)) | SysArg::StrengthOf { place: p } => {
                    self.places.push((p.slot, p.sel));
                }
                SysArg::Mem(s) => self.places.push((*s, Sel::WHOLE)),
                SysArg::Out(Place::Temp(_) | Place::Auto(_))
                | SysArg::Str(_)
                | SysArg::Scope(_)
                | SysArg::Sig(_)
                | SysArg::Empty => {}
            }
        }
    }

    fn inst(&mut self, body: &Body, i: &Inst) {
        match i {
            Inst::Op { args, .. } => self.operands(args.get(&body.args).unwrap_or(&[])),
            Inst::Store { src, .. } => self.operand(src),
            Inst::DriveDelayed { src, delay, .. } => {
                self.operand(src);
                self.operands(delay.iter().flatten());
                self.delayed = true;
            }
            Inst::DrivePart { src, delay, .. } => {
                self.operand(src);
                self.operands(delay.iter().flatten().flatten());
                self.delayed |= delay.is_some();
            }
            Inst::SysFunc { id, args, .. } => {
                self.sys_args(args.get(&body.sys_args).unwrap_or(&[]));
                self.pure &= id.info().constant;
            }
            // 以下は連続代入の本体には無い。あれば全体とみなす。
            Inst::SysTask { args, .. } => {
                self.sys_args(args.get(&body.sys_args).unwrap_or(&[]));
                self.pure = false;
            }
            Inst::ScheduleNba { src, delay, .. } => {
                self.operand(src);
                self.operands(delay);
                self.pure = false;
            }
            Inst::Force { src, .. }
            | Inst::ProcAssign { src, .. }
            | Inst::OverrideWrite { src, .. } => {
                self.operand(src);
                self.pure = false;
            }
            Inst::Trigger { .. }
            | Inst::Strobe { .. }
            | Inst::Monitor { .. }
            | Inst::Release { .. }
            | Inst::Deassign { .. } => self.pure = false,
        }
    }

    fn term(&mut self, body: &Body, t: &Terminator) {
        match t {
            Terminator::Branch { cond, .. } => self.operand(cond),
            Terminator::Switch { sel, arms, .. } => {
                self.operand(sel);
                self.operands(arms.iter().flat_map(|a| &a.0));
            }
            Terminator::Call { args, .. } => {
                self.operands(args.get(&body.args).unwrap_or(&[]));
                self.pure = false;
            }
            Terminator::Jump(_)
            | Terminator::Return
            | Terminator::WaitStatic
            | Terminator::Halt => {}
            // 連続代入の本体には無い。
            Terminator::Delay { amount, .. } => {
                self.operand(amount);
                self.pure = false;
            }
            Terminator::WaitEvent { .. } | Terminator::Fork { .. } => self.pure = false,
        }
    }
}

/// 読む範囲。
#[derive(Clone, PartialEq, Eq, Debug)]
enum ReadRange {
    /// 信号全体。
    Whole,
    /// 位置 ([`sens_pos`]) の範囲 (1 つの要素の中)。
    Part(Range<u64>),
    /// 何も読まない (添字が範囲外か X。§11.5.1)。
    Nothing,
}

/// 実体 `e` (信号 `s`) に選択 `sel` を当てはめた範囲。
fn read_range(d: &MirDesign, s: &SignalInfo, e: SlotEntry, sel: &Sel, body: &Body) -> ReadRange {
    let Some(w) = s.ty.width() else {
        return ReadRange::Whole;
    };
    // 要素の先頭を指す局所番号 (規則 (5)) は読まないが、来ても範囲を誤らないようにする。
    if e.off != s.storage.off {
        return ReadRange::Whole;
    }
    let elem = match (&s.storage.array, sel.elem) {
        (None, None) => None,
        (Some(a), Some(r)) => {
            let mut idx = Vec::with_capacity(r.len as usize);
            for o in r.get(&body.args).unwrap_or(&[]) {
                match o {
                    Operand::Const(c) => match d.consts.index(*c) {
                        Index::Value(v) => idx.push(v),
                        Index::Unknown => return ReadRange::Nothing,
                    },
                    _ => return ReadRange::Whole,
                }
            }
            match a.linear_index(&idx) {
                Some(l) => Some(l),
                None => return ReadRange::Nothing,
            }
        }
        _ => return ReadRange::Whole,
    };
    let (lo, hi) = match sel.bits {
        BitSel::All => (0, w),
        BitSel::Dyn { .. } if elem.is_none() => return ReadRange::Whole,
        BitSel::Dyn { .. } => (0, w),
        BitSel::Const { lo, width } => {
            let clip = |x: i64| x.clamp(0, i64::from(w)) as u32;
            (clip(lo), clip(lo.saturating_add(i64::from(width))))
        }
    };
    if lo >= hi {
        ReadRange::Nothing
    } else if elem.is_none() && (lo, hi) == (0, w) {
        ReadRange::Whole
    } else {
        let at = sens_pos(elem, lo);
        ReadRange::Part(at..at + u64::from(hi - lo))
    }
}

// ---------------------------------------------------------------------------------------------
// 表
// ---------------------------------------------------------------------------------------------

/// 静的な感度の表: [`SignalId`] → [`ProcInstId`] の列 (CSR 形式)。
///
/// 信号の変化で起こす実体は 2 つに分けて持つ:
/// - 信号全体を読むもの ([`get`](Self::get))。`ProcInstId` 順。
/// - ビットの範囲だけを読むもの ([`parts`](Self::parts))。`(範囲の先頭, 終わり, ProcInstId)` 順。同じ実体が離れた範囲を
///   読むなら範囲ごとに 1 件。同じ信号の全体を読む実体はここに入れない。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct StaticSensTable {
    /// `starts[s]..starts[s+1]` が、信号 `s` の全体を読む実体の範囲 (長さ = 信号の数 + 1。空の表は長さ 0 でもよい)。
    pub starts: Vec<u32>,
    /// 信号の全体を読むプロセスの実体。
    pub procs: Vec<ProcInstId>,
    /// `part_starts[s]..part_starts[s+1]` が、信号 `s` の一部を読む件の範囲 (`starts` と同じ形)。
    pub part_starts: Vec<u32>,
    /// 読む範囲 `[lo, hi)` の先頭の位置 ([`sens_pos`])。
    pub part_lo: Vec<u64>,
    /// 読む範囲の終わりの位置。
    pub part_hi: Vec<u64>,
    /// 区間の木: 信号ごとの列を二分探索の木と見たときの、部分木の `part_hi` の最大値 ([`PartReaders::overlapping`])。
    pub part_max: Vec<u64>,
    /// 範囲を読むプロセスの実体。
    pub part_procs: Vec<ProcInstId>,
}

/// CSR の範囲。表に無ければ空。
fn csr(starts: &[u32], s: SignalId) -> Range<usize> {
    let i = s.index();
    match (starts.get(i), starts.get(i + 1)) {
        (Some(&a), Some(&b)) => a as usize..b as usize,
        _ => 0..0,
    }
}

/// 並べ替えた件の信号の列から CSR の `starts` を作る。
fn csr_starts(n_sigs: usize, sigs: impl Iterator<Item = SignalId>) -> Vec<u32> {
    let mut starts = vec![0u32; n_sigs + 1];
    for s in sigs {
        starts[s.index() + 1] += 1;
    }
    for i in 0..n_sigs {
        starts[i + 1] += starts[i];
    }
    starts
}

impl StaticSensTable {
    /// 信号ごとの、信号全体を読む実体のリストから作る (各リストは並べ替えて重複を除く)。
    pub fn from_lists(lists: &IndexVec<SignalId, Vec<ProcInstId>>) -> Self {
        let whole = lists
            .iter_enumerated()
            .flat_map(|(s, l)| l.iter().map(move |&p| (s, p)))
            .collect();
        Self::from_entries(lists.len(), whole, Vec::new())
    }

    /// 信号全体を読む `(信号, 実体)` と、範囲を読む `(信号, 実体, 範囲)` の件から作る。並べ替え、重複を除き、同じ実体の
    /// つながった範囲を 1 つにする。全体を読む実体の範囲は除く。
    ///
    /// # Panics
    /// 件の信号が `n_sigs` 以上のとき。
    pub fn from_entries(
        n_sigs: usize,
        mut whole: Vec<(SignalId, ProcInstId)>,
        parts: Vec<(SignalId, ProcInstId, Range<u64>)>,
    ) -> Self {
        whole.sort_unstable();
        whole.dedup();
        let mut v: Vec<(SignalId, ProcInstId, u64, u64)> = parts
            .into_iter()
            .filter(|(s, p, r)| !r.is_empty() && whole.binary_search(&(*s, *p)).is_err())
            .map(|(s, p, r)| (s, p, r.start, r.end))
            .collect();
        v.sort_unstable();
        v.dedup_by(|b, a| {
            let joined = (a.0, a.1) == (b.0, b.1) && b.2 <= a.3;
            if joined {
                a.3 = a.3.max(b.3);
            }
            joined
        });
        v.sort_unstable_by_key(|&(s, p, lo, hi)| (s, lo, hi, p));
        let part_hi: Vec<u64> = v.iter().map(|e| e.3).collect();
        let part_starts = csr_starts(n_sigs, v.iter().map(|e| e.0));
        let mut part_max = part_hi.clone();
        for w in part_starts.windows(2) {
            let r = w[0] as usize..w[1] as usize;
            fill_max(&part_hi[r.clone()], &mut part_max[r]);
        }
        StaticSensTable {
            starts: csr_starts(n_sigs, whole.iter().map(|e| e.0)),
            procs: whole.iter().map(|e| e.1).collect(),
            part_starts,
            part_lo: v.iter().map(|e| e.2).collect(),
            part_hi,
            part_max,
            part_procs: v.iter().map(|e| e.1).collect(),
        }
    }

    /// 設計の連続代入・ポート接続の感度リストと本体から作る (モジュールの doc の規則)。表の範囲の誤りがある件は除く
    /// (別の検査が報告する)。
    pub fn build(d: &MirDesign) -> Self {
        Self::build_with(d, &mut Vec::new())
    }

    /// [`build`](Self::build)。`unread` に、値が読みだけで決まる本体が読んでいない信号の件 (全体とみなしたもの) を足す。
    /// 起こしても起こさなくても結果は変わらない。
    pub(crate) fn build_with(d: &MirDesign, unread: &mut Vec<(SignalId, ProcInstId)>) -> Self {
        let mut reads: IndexVec<ProcId, Option<BodyReads>> = d.procs.iter().map(|_| None).collect();
        let mut whole = Vec::new();
        let mut parts = Vec::new();
        let mut mine: Vec<Range<u64>> = Vec::new();
        for (pi, x) in d.proc_insts.iter_enumerated() {
            let (Some(p), Some(inst)) = (d.procs.get(x.proc), d.insts.get(x.inst)) else {
                continue;
            };
            let (ProcKind::ContAssign { sens } | ProcKind::PortConn { sens }) = p.kind else {
                continue;
            };
            let Some(list) = d.sens.get(sens) else {
                continue;
            };
            let r = reads[x.proc].get_or_insert_with(|| BodyReads::of(&p.body));
            for it in &list.items {
                let at = inst.slots.start as usize + it.slot.index();
                let Some(&e) = d.inst_slots.get(at) else {
                    continue;
                };
                let Some(s) = d.signals.get(e.sig) else {
                    continue;
                };
                let places = r.of_slot(it.slot);
                if r.pure && places.is_empty() {
                    unread.push((e.sig, pi));
                }
                mine.clear();
                let mut all = !r.pure || places.is_empty();
                for (_, sel) in places {
                    if all {
                        break;
                    }
                    match read_range(d, s, e, sel, &p.body) {
                        ReadRange::Whole => all = true,
                        ReadRange::Part(r) => mine.push(r),
                        ReadRange::Nothing => {}
                    }
                }
                if all || covers(s, &mut mine) {
                    whole.push((e.sig, pi));
                } else {
                    parts.extend(mine.drain(..).map(|r| (e.sig, pi, r)));
                }
            }
        }
        Self::from_entries(d.signals.len(), whole, parts)
    }

    /// 信号 `s` の全体を読む (どのビットの変化でも起こす) 実体 (`ProcInstId` 順)。表に無ければ空。
    pub fn get(&self, s: SignalId) -> &[ProcInstId] {
        self.procs.get(csr(&self.starts, s)).unwrap_or(&[])
    }

    /// 信号 `s` の一部だけを読む実体。表に無ければ空。
    pub fn parts(&self, s: SignalId) -> PartReaders<'_> {
        let r = csr(&self.part_starts, s);
        PartReaders {
            lo: self.part_lo.get(r.clone()).unwrap_or(&[]),
            hi: self.part_hi.get(r.clone()).unwrap_or(&[]),
            max: self.part_max.get(r.clone()).unwrap_or(&[]),
            procs: self.part_procs.get(r).unwrap_or(&[]),
        }
    }
}

/// 範囲 `v` が (配列でない) 信号 `s` の全ビットを覆うか。`v` は並べ替える。
fn covers(s: &SignalInfo, v: &mut [Range<u64>]) -> bool {
    if s.storage.array.is_some() || v.len() < 2 {
        return false; // 1 つで覆うものは `ReadRange::Whole`
    }
    v.sort_unstable_by_key(|r| r.start);
    let end = v
        .iter()
        .try_fold(0, |at, r| (r.start <= at).then_some(at.max(r.end)));
    end.is_some_and(|e| s.ty.width().is_some_and(|w| e >= u64::from(w)))
}

/// 部分木の最大値を埋めて、全体の最大値を返す (根は中央)。
fn fill_max(hi: &[u64], max: &mut [u64]) -> u64 {
    let m = hi.len() / 2;
    let Some(&here) = hi.get(m) else {
        return 0;
    };
    let (l, r) = max.split_at_mut(m);
    let v = here
        .max(fill_max(&hi[..m], l))
        .max(fill_max(&hi[m + 1..], &mut r[1..]));
    r[0] = v;
    v
}

/// 信号 1 個の、一部だけを読む実体 ([`StaticSensTable::parts`])。列は `(lo, hi, 実体)` の昇順で、長さは同じ。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PartReaders<'a> {
    /// 範囲の先頭の位置。
    pub lo: &'a [u64],
    /// 範囲の終わりの位置。
    pub hi: &'a [u64],
    /// 部分木の `hi` の最大値。
    pub max: &'a [u64],
    /// 読む実体。
    pub procs: &'a [ProcInstId],
}

impl<'a> PartReaders<'a> {
    /// 件が無いか。
    pub fn is_empty(&self) -> bool {
        self.procs.is_empty()
    }

    /// `(範囲, 実体)` の列。
    pub fn iter(&self) -> impl Iterator<Item = (Range<u64>, ProcInstId)> + use<'a> {
        let r = self.lo.iter().zip(self.hi).map(|(&a, &b)| a..b);
        r.zip(self.procs.iter().copied())
    }

    /// 位置 `[lo, hi)` と重なる範囲の件を、列の順に `f` に渡す。費用は `(重なる件数 + 1) × log(件数)` で、広い範囲と狭い
    /// 範囲が混ざっていても、重ならない件の数には比例しない。
    pub fn overlapping(&self, lo: u64, hi: u64, f: &mut impl FnMut(Range<u64>, ProcInstId)) {
        self.visit(0, self.lo.len(), lo, hi, f);
    }

    /// 部分木 `[a, b)` をたどる (深さは件数の対数)。
    fn visit(
        &self,
        mut a: usize,
        b: usize,
        lo: u64,
        hi: u64,
        f: &mut impl FnMut(Range<u64>, ProcInstId),
    ) {
        while a < b {
            let m = a + (b - a) / 2;
            if self.max[m] <= lo {
                return;
            }
            self.visit(a, m, lo, hi, f);
            // ここより後ろは、先頭がこれ以上のものだけ。
            if self.lo[m] >= hi {
                return;
            }
            if self.hi[m] > lo {
                f(self.lo[m]..self.hi[m], self.procs[m]);
            }
            a = m + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sid(i: usize) -> SignalId {
        SignalId::new(i)
    }
    fn pi(i: usize) -> ProcInstId {
        ProcInstId::new(i)
    }

    #[test]
    fn whole_lists() {
        let mut l: IndexVec<SignalId, Vec<ProcInstId>> = IndexVec::new();
        l.push(vec![pi(3), pi(1), pi(3)]);
        l.push(vec![]);
        let t = StaticSensTable::from_lists(&l);
        assert_eq!(t.get(sid(0)), &[pi(1), pi(3)]);
        assert!(t.get(sid(1)).is_empty() && t.get(sid(7)).is_empty());
        assert!(t.parts(sid(0)).is_empty() && t.parts(sid(7)).is_empty());
        let e = StaticSensTable::default();
        assert!(e.get(sid(0)).is_empty() && e.parts(sid(0)).is_empty());
    }

    #[test]
    fn parts_are_merged_per_reader() {
        let p = |s, i, r| (sid(s), pi(i), r);
        let t = StaticSensTable::from_entries(
            3,
            vec![(sid(0), pi(5))],
            vec![
                p(2, 1, 8..12),
                p(2, 1, 0..4),
                p(2, 1, 4..6), // 隣とつながる
                p(2, 0, 3..5),
                p(2, 0, 7..7), // 空
                p(0, 5, 1..2), // 全体を読む
                p(0, 6, 1..2),
            ],
        );
        let get = |s| t.parts(sid(s)).iter().collect::<Vec<_>>();
        assert_eq!(get(0), [(1..2, pi(6))]);
        assert_eq!(get(1), []);
        assert_eq!(get(2), [(0..6, pi(1)), (3..5, pi(0)), (8..12, pi(1))]);
    }

    /// 区間の検索を愚直な検索と比べる。訪ねる件数も、重なる件数で抑えられること。
    #[test]
    fn overlapping_matches_a_linear_search() {
        let mut x = 0x9e37_79b9_7f4a_7c15_u64;
        let mut rnd = move |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) % n
        };
        for round in 0..3000 {
            let span = [4, 70, 300][round % 3];
            let v: Vec<_> = (0..rnd(60))
                .map(|i| {
                    let lo = rnd(span);
                    let w = [1, 1, 8, 200][rnd(4) as usize];
                    (sid(0), pi(i as usize), lo..lo + 1 + rnd(w))
                })
                .collect();
            let t = StaticSensTable::from_entries(1, vec![], v.clone());
            let (lo, w) = (rnd(span + 10), 1 + rnd(70));
            let mut got = Vec::new();
            t.parts(sid(0))
                .overlapping(lo, lo + w, &mut |r, p| got.push((r.start, r.end, p)));
            let mut want: Vec<_> = v
                .iter()
                .filter(|(_, _, r)| r.start < lo + w && r.end > lo)
                .map(|(_, p, r)| (r.start, r.end, *p))
                .collect();
            want.sort_unstable();
            assert_eq!(got, want);
        }
    }
}
