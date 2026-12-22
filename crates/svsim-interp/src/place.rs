//! `SigPlace`/`AutoPlace` の評価と `ResolvedPlace` (plan.md §6.6、M1-T15a)。
//!
//! # 置き場所の評価
//! - 信号 ([`SigPlace`]): 局所番号をインスタンスの信号表 (`inst_slots`) で実体に変え (§5.1)、
//!   unpacked 配列なら要素の添字を [`ArrayLayout::elem_offset`](svsim_mir::ArrayLayout::elem_offset) で要素のワードオフセットにする
//!   (添字の計算は `ArrayLayout` のメソッドだけで行う。U-5 の条件)。
//! - automatic 変数 ([`AutoPlace`]): `up` 段だけ env をたどったフレームの、その段の本体の
//!   `Body.autos` の置き場所 (fork の子は親のフレームを参照する。§9.3.2、Q-2)。
//! - 一時値: 自分のフレームの `Body.temps` の置き場所。
//!
//! # 選択 (§11.5.1、§7.4.6)
//! - ビット位置は宣言の範囲を正規化したもの (LSB = 0) で、mirgen が計算済み (M1-T14a の規約)。
//! - 範囲外・X/Z の添字の**読み**は X (2 値は 0、実数は 0.0)。範囲の一部だけが外なら、外の部分だけが X。
//! - 範囲外・X/Z の添字への**書き**は無視する。範囲の一部だけが外なら、中の部分だけを書く。
//!
//! # 借用 (svsim-runtime ctx.rs の「借用の規則」)
//! 値はいったん interp の作業領域 (`buf`) にコピーしてから [`RtCtx::store`] 等に渡す。

use svsim_common::WordOffset;
use svsim_logic::ops::select::{self, Index};
use svsim_logic::{BitMut, BitRef, L64, LogicMut, LogicRef, words_for};
use svsim_mir::{
    AutoPlace, BitSel, Body, CodeRef, DrivePosId, LocalSigId, MirDesign, Operand, Place, ProcKind,
    Sel, SigPlace, SignalId, TempId, VType,
};
use svsim_runtime::{FrameRef, ResolvedPlace, RtCtx, RuntimeError, ValueRef};

use crate::ops::Val;

/// 実行中の活性化 (コード、インスタンス、フレーム)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Act {
    /// 本体。
    pub code: CodeRef,
    /// インスタンス。
    pub inst: svsim_mir::InstId,
    /// フレーム。
    pub frame: FrameRef,
}

/// 値の置き場所の空間。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Space {
    /// 信号のアリーナ (`WordArena`)。
    Arena,
    /// フレーム (`FrameArena`)。
    Frame(FrameRef),
}

/// 評価した置き場所。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Loc {
    /// 空間。
    pub space: Space,
    /// 値 (配列なら要素) の先頭のワードオフセット (空間の中。フレームならヘッダを含めた先頭から)。
    pub off: u32,
    /// 値 (配列なら要素) の型。
    pub ty: VType,
    /// 信号なら実体。
    pub sig: Option<SignalId>,
    /// 要素の添字が範囲内で既知か (偽なら読みは X、書きは無視。§11.5.1、§7.4.6)。
    pub valid: bool,
    /// packed のビット範囲 (`None` は全体)。`Index` は LSB = 0 の位置か、X/Z の添字。
    pub bits: Option<(Index, u32)>,
}

impl Loc {
    /// 読み出した値の型 (選択があれば符号なしの選択幅。§11.5.1、§11.8.1)。
    pub fn read_ty(&self) -> VType {
        match self.bits {
            None => self.ty,
            Some((_, w)) => VType::int(w, false, self.ty.is_four_state()),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 本体の補助
// ---------------------------------------------------------------------------------------------

/// `code` から env を `up` 段たどった本体 (fork の子 → 親、§9.3.2)。
///
/// `up` が親の鎖より深い (検証器を通った MIR では起きない) なら `None`。
pub fn body_up(design: &MirDesign, code: CodeRef, up: u8) -> Option<&Body> {
    let mut c = code;
    for _ in 0..up {
        c = match c {
            CodeRef::Proc(p) => match design.procs[p].kind {
                ProcKind::ForkChild { parent } => parent,
                _ => return None,
            },
            CodeRef::Func(_) => return None,
        };
    }
    Some(design.body(c))
}

/// 整数の値 (ワード列) を添字として読む (§11.5.1)。X/Z があれば `Unknown`。
fn index_from_words(ty: VType, words: &[u64]) -> Index {
    match ty {
        VType::Int {
            width,
            signed,
            four_state,
        } => {
            if width == 0 {
                return Index::Value(0);
            }
            if width <= 64 {
                let v = L64 {
                    a: words[0],
                    b: if four_state { words[1] } else { 0 },
                };
                select::index_value_l64(v, width, signed)
            } else if four_state {
                select::index_value(LogicRef::from_planar(width, words), signed)
            } else {
                select::index_value2(BitRef::new(width, words), signed)
            }
        }
        // 整数でない添字は検証器が拒否する。
        _ => Index::Unknown,
    }
}

/// 一時値を添字として読む。
fn temp_index(cx: &RtCtx<'_>, frame: FrameRef, body: &Body, t: TempId) -> Index {
    let ti = &body.temps[t];
    let words = cx.frames().words(frame, ti.off, ti.ty.storage_words());
    index_from_words(ti.ty, words)
}

/// 添字のオペランド (`Sel.elem` の要素。整数の定数か一時値) を読む。
fn operand_index(cx: &RtCtx<'_>, act: &Act, body: &Body, op: &Operand) -> Index {
    match *op {
        Operand::Const(c) => {
            let d = cx.design();
            index_from_words(d.consts.ty(c), d.consts.words(c))
        }
        Operand::Temp(t) => temp_index(cx, act.frame, body, t),
        // 検証器は定数か一時値だけを許す。
        _ => Index::Unknown,
    }
}

/// 要素の添字の列を評価して要素のオフセットにする。範囲外・X/Z なら `None`。
fn elem_offset(
    cx: &RtCtx<'_>,
    act: &Act,
    body: &Body,
    arr: &svsim_mir::ArrayLayout,
    base: u32,
    range: svsim_mir::ArgRange,
) -> Option<u32> {
    let ops = range.get(&body.args)?;
    // 添字の列は小さい配列に置く (実行時に確保しない)。9 次元以上の配列だけは Vec を確保する。
    const N: usize = 8;
    let mut small = [0i64; N];
    let mut big;
    let idx: &mut [i64] = if ops.len() <= N {
        &mut small[..ops.len()]
    } else {
        big = vec![0i64; ops.len()];
        &mut big[..]
    };
    for (slot, op) in idx.iter_mut().zip(ops) {
        match operand_index(cx, act, body, op) {
            Index::Value(v) => *slot = v,
            Index::Unknown => return None,
        }
    }
    arr.elem_offset(WordOffset(base), idx).map(|o| o.0)
}

/// ビット範囲を評価する。
fn eval_bits(cx: &RtCtx<'_>, act: &Act, body: &Body, sel: &Sel) -> Option<(Index, u32)> {
    match sel.bits {
        BitSel::All => None,
        BitSel::Const { lo, width } => Some((Index::Value(lo), width)),
        BitSel::Dyn { lo, width } => Some((temp_index(cx, act.frame, body, lo), width)),
    }
}

// ---------------------------------------------------------------------------------------------
// 置き場所の評価
// ---------------------------------------------------------------------------------------------

/// 信号の場所を評価する (§5.1 の信号表、§11.5.1 の選択、§7.4 の配列)。
pub fn resolve_sig(cx: &RtCtx<'_>, act: &Act, sp: &SigPlace) -> Loc {
    let d = cx.design();
    let body = d.body(act.code);
    let slot = d.slot(act.inst, sp.slot);
    let info = &d.signals[slot.sig];
    let (off, valid) = match (sp.sel.elem, &info.storage.array) {
        (Some(r), Some(arr)) => match elem_offset(cx, act, body, arr, slot.off.0, r) {
            Some(o) => (o, true),
            None => (slot.off.0, false),
        },
        // 配列全体 (システムタスクの引数) またはスカラ。
        _ => (slot.off.0, true),
    };
    Loc {
        space: Space::Arena,
        off,
        ty: info.ty,
        sig: Some(slot.sig),
        valid,
        bits: eval_bits(cx, act, body, &sp.sel),
    }
}

/// automatic 変数の場所を評価する (§6.21、§9.3.2: fork の子は `up` 段上の親のフレーム)。
///
/// `up` が env の鎖より深い (検証器を通った MIR では起きない) なら `None`。
pub fn resolve_auto(cx: &RtCtx<'_>, act: &Act, ap: &AutoPlace) -> Option<Loc> {
    let d = cx.design();
    let body = d.body(act.code);
    let owner = body_up(d, act.code, ap.up)?;
    let frame = cx.frames().env(act.frame, ap.up);
    if frame.is_none() {
        return None;
    }
    let ai = &owner.autos[ap.id];
    let (off, valid) = match (ap.sel.elem, &ai.array) {
        (Some(r), Some(arr)) => match elem_offset(cx, act, body, arr, ai.off, r) {
            Some(o) => (o, true),
            None => (ai.off, false),
        },
        _ => (ai.off, true),
    };
    Some(Loc {
        space: Space::Frame(frame),
        off,
        ty: ai.ty,
        sig: None,
        valid,
        bits: eval_bits(cx, act, body, &ap.sel),
    })
}

/// 一時値の場所。
pub fn temp_loc(cx: &RtCtx<'_>, act: &Act, t: TempId) -> Loc {
    let ti = &cx.design().body(act.code).temps[t];
    Loc {
        space: Space::Frame(act.frame),
        off: ti.off,
        ty: ti.ty,
        sig: None,
        valid: true,
        bits: None,
    }
}

// ---------------------------------------------------------------------------------------------
// 読み出し
// ---------------------------------------------------------------------------------------------

/// 型 `ty` の「無効な読み」の値 (4 値は全 X、2 値は 0、実数は 0.0。§7.4.6 表 7-1、§11.5.1)。
fn fill_invalid(ty: VType, out: &mut [u64]) {
    match ty {
        VType::Int {
            width,
            four_state: true,
            ..
        } => {
            let nw = words_for(width);
            let m = svsim_logic::top_mask(width);
            out.fill(u64::MAX);
            if nw > 0 {
                out[nw - 1] = m;
                out[2 * nw - 1] = m;
            }
        }
        _ => out.fill(0),
    }
}

/// 空間の中のワード列。
fn space_words<'c>(cx: &'c RtCtx<'_>, space: Space, off: u32, n: u32) -> &'c [u64] {
    match space {
        Space::Arena => cx.arena().slice(WordOffset(off), n),
        Space::Frame(f) => cx.frames().words(f, off, n),
    }
}

/// 場所の値を作業領域の末尾に読み込む。
pub fn read_loc(cx: &RtCtx<'_>, loc: &Loc, buf: &mut Vec<u64>) -> Val {
    let rty = loc.read_ty();
    let at = buf.len();
    let n = rty.storage_words() as usize;
    buf.resize(at + n, 0);
    if !loc.valid {
        fill_invalid(rty, &mut buf[at..]);
        return Val { ty: rty, at };
    }
    let src = space_words(cx, loc.space, loc.off, loc.ty.storage_words());
    match loc.bits {
        None => buf[at..].copy_from_slice(src),
        Some((idx, sw)) => {
            let w = loc.ty.width().unwrap_or(0);
            let four = loc.ty.is_four_state();
            if (1..=64).contains(&w) && (1..=64).contains(&sw) {
                // 層 1。
                if four {
                    let v = select::get_slice_l64(L64::new(src[0], src[1]), w, sw, idx);
                    buf[at] = v.a;
                    buf[at + 1] = v.b;
                } else {
                    buf[at] = select::get_slice2_l64(src[0], w, sw, idx);
                }
            } else if four {
                select::get_slice(
                    LogicMut::from_planar(sw, &mut buf[at..]),
                    LogicRef::from_planar(w, src),
                    idx,
                );
            } else {
                select::get_slice2(BitMut::new(sw, &mut buf[at..]), BitRef::new(w, src), idx);
            }
        }
    }
    Val { ty: rty, at }
}

/// オペランドを作業領域の末尾に読み込む。
pub fn load_operand(cx: &RtCtx<'_>, act: &Act, op: &Operand, buf: &mut Vec<u64>) -> Val {
    match op {
        Operand::Const(c) => {
            let d = cx.design();
            let ty = d.consts.ty(*c);
            let at = buf.len();
            buf.extend_from_slice(d.consts.words(*c));
            Val { ty, at }
        }
        Operand::Temp(t) => read_loc(cx, &temp_loc(cx, act, *t), buf),
        Operand::Sig(sp) => read_loc(cx, &resolve_sig(cx, act, sp), buf),
        Operand::Auto(ap) => match resolve_auto(cx, act, ap) {
            Some(loc) => read_loc(cx, &loc, buf),
            None => {
                // 検証器を通った MIR では起きない。無効な読みとして扱う。
                let ty = VType::Void;
                Val { ty, at: buf.len() }
            }
        },
    }
}

/// オペランドの型 (読み込まずに求める。選択があれば選択の型)。
pub fn operand_ty(cx: &RtCtx<'_>, act: &Act, op: &Operand) -> VType {
    let d = cx.design();
    match op {
        Operand::Const(c) => d.consts.ty(*c),
        Operand::Temp(t) => d.body(act.code).temps[*t].ty,
        Operand::Sig(sp) => {
            let slot = d.slot(act.inst, sp.slot);
            sel_ty(d.signals[slot.sig].ty, &sp.sel)
        }
        Operand::Auto(ap) => match body_up(d, act.code, ap.up) {
            Some(b) => sel_ty(b.autos[ap.id].ty, &ap.sel),
            None => VType::Void,
        },
    }
}

fn sel_ty(base: VType, sel: &Sel) -> VType {
    match sel.bits {
        BitSel::All => base,
        BitSel::Const { width, .. } | BitSel::Dyn { width, .. } => {
            VType::int(width, false, base.is_four_state())
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 書き込み
// ---------------------------------------------------------------------------------------------

/// 信号の書き込み先を [`ResolvedPlace`] にする。書かないなら `None` (添字が範囲外・X/Z、
/// 選択が全部範囲外。§11.5.1、§7.4.6)。
///
/// 2 つめの値は、値のワード列の先頭から捨てるビット数 (選択の先頭が負の位置のとき、`-lo`)。
pub fn resolved_place(loc: &Loc) -> Option<(ResolvedPlace, u32)> {
    let sig = loc.sig?;
    if !loc.valid {
        return None;
    }
    let off = WordOffset(loc.off);
    match loc.bits {
        None => Some((
            ResolvedPlace {
                sig,
                off,
                bit_lo: 0,
                // 実数・イベントは width が 0 以外なら全体を書く (ResolvedPlace の doc)。
                width: loc.ty.width().unwrap_or(1),
            },
            0,
        )),
        Some((Index::Unknown, _)) => None,
        Some((Index::Value(lo), sw)) => {
            let fw = i128::from(loc.ty.width().unwrap_or(0));
            let lo = i128::from(lo);
            let hi = lo + i128::from(sw);
            if hi <= 0 || lo >= fw {
                return None;
            }
            let skip = if lo < 0 { (-lo) as u32 } else { 0 };
            let bit_lo = lo.max(0) as u32;
            Some((
                ResolvedPlace {
                    sig,
                    off,
                    bit_lo,
                    width: sw - skip,
                },
                skip,
            ))
        }
    }
}

/// 値 `v` (作業領域の中) の下位 `skip` ビットを捨てた値を作業領域の末尾に作る。
fn drop_low_bits(buf: &mut Vec<u64>, v: Val, skip: u32) -> Val {
    let w = v.width();
    let nw_new = w - skip;
    let ty = VType::int(nw_new, false, v.four());
    let at = buf.len();
    buf.resize(at + ty.storage_words() as usize, 0);
    let (src, dst) = buf.split_at_mut(at);
    let idx = Index::Value(i64::from(skip));
    if v.four() {
        select::get_slice(
            LogicMut::from_planar(nw_new, dst),
            LogicRef::from_planar(w, &src[v.at..v.at + v.words()]),
            idx,
        );
    } else {
        select::get_slice2(
            BitMut::new(nw_new, dst),
            BitRef::new(w, &src[v.at..v.at + v.words()]),
            idx,
        );
    }
    Val { ty, at }
}

/// ブロッキングの書き込み・NBA の予約の区別。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SigWrite {
    /// ブロッキング (`RtCtx::store`。§10.4.1)。
    Store,
    /// ノンブロッキング (`RtCtx::schedule_nba`。§10.4.2)。値は刻みの遅延。
    Nba(u64),
}

/// 信号に書く (§10.4.1/§10.4.2)。添字・選択の評価はこの時点で行う (NBA でも予約の時点。R-27)。
pub fn write_sig(
    cx: &mut RtCtx<'_>,
    act: &Act,
    sp: &SigPlace,
    v: Val,
    buf: &mut Vec<u64>,
    how: SigWrite,
) -> Result<(), RuntimeError> {
    let loc = resolve_sig(cx, act, sp);
    let Some((rp, skip)) = resolved_place(&loc) else {
        return Ok(());
    };
    let v = if skip > 0 {
        drop_low_bits(buf, v, skip)
    } else {
        v
    };
    let src = ValueRef {
        ty: v.ty,
        words: &buf[v.at..v.at + v.words()],
    };
    match how {
        SigWrite::Store => cx.store(rp, src),
        SigWrite::Nba(d) => cx.schedule_nba(rp, src, d),
    }
}

/// 遅延付きで信号を駆動する (`Inst::DriveDelayed`。§10.3.3、M2 plan §5.4)。書き込み先の評価は [`write_sig`] と
/// 同じ。`delays` は刻みに換算済みの `[d]`、`[rise, fall]`、`[rise, fall, turnoff]`。
pub fn drive_sig(
    cx: &mut RtCtx<'_>,
    act: &Act,
    sp: &SigPlace,
    v: Val,
    buf: &mut Vec<u64>,
    delays: &[u64],
) -> Result<(), RuntimeError> {
    let loc = resolve_sig(cx, act, sp);
    let Some((rp, skip)) = resolved_place(&loc) else {
        return Ok(());
    };
    let v = if skip > 0 {
        drop_low_bits(buf, v, skip)
    } else {
        v
    };
    let src = ValueRef {
        ty: v.ty,
        words: &buf[v.at..v.at + v.words()],
    };
    cx.drive_delayed(rp, src, delays)
}

/// 部分選択の駆動の位置 (`Inst::DrivePart`) の書き込み先。ビットの位置はインスタンスごとの表から引く (範囲は検証器が
/// 確かめてある。M2 plan §4.3、M2-T14a-slot)。
pub fn drive_part_place(
    cx: &RtCtx<'_>,
    act: &Act,
    slot: LocalSigId,
    pos: DrivePosId,
    width: u32,
) -> ResolvedPlace {
    let e = cx.design().slot(act.inst, slot);
    ResolvedPlace {
        sig: e.sig,
        off: e.off,
        bit_lo: cx.design().nets.drives.get(act.inst, pos),
        width,
    }
}

/// フレームの上の場所 (automatic 変数・一時値) に書く (変化事象を起こさない。plan.md §6.2)。
pub fn write_frame(cx: &mut RtCtx<'_>, loc: &Loc, v: Val, buf: &[u64]) {
    let Space::Frame(f) = loc.space else {
        return;
    };
    if !loc.valid {
        return;
    }
    let n = loc.ty.storage_words();
    let dst = cx.frames_mut().words_mut(f, loc.off, n);
    let src = &buf[v.at..v.at + v.words()];
    match loc.bits {
        None => write_whole(dst, loc.ty, src, v.ty),
        Some((idx, sw)) => {
            let w = loc.ty.width().unwrap_or(0);
            let four = loc.ty.is_four_state();
            if (1..=64).contains(&w) && (1..=64).contains(&sw) {
                let s = L64 {
                    a: src.first().copied().unwrap_or(0),
                    b: if v.four() { src[1] } else { 0 },
                };
                if four {
                    let r = select::set_slice_l64(L64::new(dst[0], dst[1]), w, idx, s, sw);
                    dst[0] = r.a;
                    dst[1] = r.b;
                } else {
                    dst[0] = select::set_slice2_l64(dst[0], w, idx, s.to_two_state(), sw);
                }
            } else if four && v.four() {
                select::set_slice(
                    LogicMut::from_planar(w, dst),
                    idx,
                    LogicRef::from_planar(sw, src),
                );
            } else if !four && !v.four() {
                select::set_slice2(BitMut::new(w, dst), idx, BitRef::new(sw, src));
            } else {
                // 2/4 値の違う値 (検証器を通った MIR では来ない): 1 ビットずつ書く。
                for i in 0..sw {
                    let b = if v.four() {
                        LogicRef::from_planar(sw, src).bit(i)
                    } else if BitRef::new(sw, src).bit(i) {
                        svsim_logic::Logic::L1
                    } else {
                        svsim_logic::Logic::L0
                    };
                    let pos = match idx {
                        Index::Unknown => return,
                        Index::Value(lo) => i128::from(lo) + i128::from(i),
                    };
                    if pos < 0 || pos >= i128::from(w) {
                        continue;
                    }
                    if four {
                        LogicMut::from_planar(w, dst).set_bit(pos as u32, b);
                    } else {
                        BitMut::new(w, dst).set_bit(pos as u32, b.to_two_state());
                    }
                }
            }
        }
    }
}

/// 値全体を写す (2/4 値が違えば変換する。§6.11.2: 4 値 → 2 値は X/Z → 0)。
fn write_whole(dst: &mut [u64], dty: VType, src: &[u64], sty: VType) {
    match (dty, sty) {
        (
            VType::Int {
                width,
                four_state: d4,
                ..
            },
            VType::Int { four_state: s4, .. },
        ) if d4 != s4 => {
            let nw = words_for(width);
            if d4 {
                dst[..nw].copy_from_slice(&src[..nw]);
                dst[nw..2 * nw].fill(0);
            } else {
                crate::ops::to_two_state_words(&mut dst[..nw], &src[..2 * nw]);
            }
        }
        _ => {
            let k = dst.len().min(src.len());
            dst[..k].copy_from_slice(&src[..k]);
        }
    }
}

/// 書き込み先 ([`Place`]) に値を書く。信号への書き込みは [`Inst::Store`](svsim_mir::Inst::Store) と
/// 同じ意味 (変化の検出と待ち合わせの起動を伴う。ir.rs のモジュールの doc)。
pub fn write_place(
    cx: &mut RtCtx<'_>,
    act: &Act,
    place: &Place,
    v: Val,
    buf: &mut Vec<u64>,
) -> Result<(), RuntimeError> {
    match place {
        Place::Sig(sp) => write_sig(cx, act, sp, v, buf, SigWrite::Store),
        Place::Temp(t) => {
            let loc = temp_loc(cx, act, *t);
            write_frame(cx, &loc, v, buf);
            Ok(())
        }
        Place::Auto(ap) => {
            if let Some(loc) = resolve_auto(cx, act, ap) {
                write_frame(cx, &loc, v, buf);
            }
            Ok(())
        }
    }
}

/// 型 `ty` の値を書き込むための領域を作業領域の末尾に確保する (0 で埋める)。
pub fn alloc_val(buf: &mut Vec<u64>, ty: VType) -> Val {
    let at = buf.len();
    buf.resize(at + ty.storage_words() as usize, 0);
    Val { ty, at }
}
