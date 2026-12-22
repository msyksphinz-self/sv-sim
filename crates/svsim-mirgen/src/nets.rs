//! 解決単位の判定と、ドライバの枠・ネットの表の構築 (M2 plan.md §4.1〜§4.8、§4.12、M2-T14a)。
//!
//! 1. [`judge`]: ドライバ表 v2 の組 ([`NetClass`]) ごとに §4.2 の条件を調べ、単位で管理する組と、枠に書く
//!    ドライバを決める。ポートコラプスをしない仮定 (変数を含むコラプスの接続も 1 つのドライバ) で判定する
//!    (§4.5 の判定の順序、R-4)。
//! 2. [`build`]: 単位・メンバ・タップ・枠・`sig_segs` を作り、枠の信号と強度の面をアリーナに置く。
//! 3. [`net_init`]: ネットの既定の初期値 (ドライバの無いビットは Z。§4.12 の 1)。
//!
//! 節点は [`InstId`] だけで引くので、generate の節点 (M2-T17) が増えても同じ関数を使える (R-9)。
//!
//! # 単位にする範囲 (R-7 (c))
//! 条件を満たす組と、そこに書くドライバが触る組の全部。条件を満たさない組のドライバは高々 1 つなので、
//! 広げるのは 1 回で足りる (広げた組から別のドライバに伝わることは無い)。
//!
//! # ネットの遅延のある単位
//! 組は寄与するドライバの集合ごとに分かれているが、遅延の選択 (§10.3.3 のベクタの規則) はネットの値の
//! 全体で決まるので、遅延があれば、メンバが隣り合う組を 1 つの単位にまとめる (タップは枠の駆動するビットだけに
//! 掛かるので、解決の結果は変わらない)。静的な別名で分かれたビットはまとまらない [要VCS確認 V-99]。
//!
//! # 双方向のスイッチの端子 (M2-T14b)
//! `tran` 系の端子 ([`DriverKind::Switch`]) の付くビットも単位にする (§4.2 の 5)。値は網 (`switches.rs`) を通って
//! 来るので、枠もタップも持たず ([`Judged::slotted`] は偽)、解き方だけを `ResMode::Strength` にする。
//!
//! # 枠の幅 (M2-T14a-slot)
//! 枠は、そのドライバが駆動するビットの範囲だけを持つ (ネットの全幅にすると、1 本のバスを N 個のドライバが分けて
//! 駆動する設計のメモリが O(N²) になる)。ドライバは左辺値の葉 (かゲートの端子) ごとに 1 個で、葉の選択は定数の
//! 連続した範囲 1 つ (§11.5.1) なので、範囲が飛び飛びになることは無い。**枠の全ビットが駆動するビット**で、
//! 初期値 (§4.12 の 1) は全部 X なので定数は要らない。`pullup` 等の定数の枠の値は (幅, 値) ごとに共有する。

use std::collections::{BTreeSet, HashMap, HashSet};

use svsim_common::diag::DiagSink;
use svsim_common::{ArenaLayoutBuilder, Idx, IndexVec, Interner, WordOffset};
use svsim_elab::{
    Driver, DriverKind, DriverTable, ElabDesign, NetBits, NetClass, NetDecl, PortLink,
    PortLinkKind, SpecId,
};
use svsim_logic::strength::{DriveStrength, Strength};
use svsim_logic::{Logic, LogicVec};
use svsim_mir::{
    ConstPool, ConstRef, DelaySpec, DriverId, DriverSlot, DrvSlotId, GateKind, InitAction,
    InitFill, InstId, NetSigInfo, NetTable, NetUnit, ResKind, ResMode, SigSeg, SignalId,
    SignalInfo, SignalKind, SlotFormat, Storage, StoreKind, TimeExp, Timescale, UnitId, UnitMember,
    UnitTap, VType,
};
use svsim_sema::consteval::ConstValue;
use svsim_sema::hir::{ChargeStrength, DeclId, DeclKind, NetKind, ProcContKind};

use crate::codes;
use crate::design::err;
use crate::gates::gate_kind;

/// 1 つの設計の解決単位の上限 (配列のネットは要素ごとに単位を持つので、大きな `tri1` の配列などで表が
/// 際限なく大きくなるのを防ぐ)。
pub const MAX_UNITS: u64 = 1 << 22;

/// 駆動する構文 (局所番号の規則 (5) の駆動の位置の、葉を除いた部分。M2 plan.md §4.3)。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum DriveSrc {
    /// 連続代入 (`ModuleDef::cont_assigns` の添字)。
    Cont(u32),
    /// ネット宣言の代入。
    NetDecl(DeclId),
    /// コラプスしないポート接続 (子の定義の番号、子のポートの番号)。
    Port(u32, u32),
}

/// 駆動の位置 (書く側のインスタンス、構文、葉) → ドライバの表。
#[derive(Debug)]
pub struct DriveIndex(Vec<(InstId, DriveSrc, u32, u32)>);

impl DriveIndex {
    /// 設計の全ドライバから作る。
    pub fn new(elab: &ElabDesign) -> Self {
        let mut v: Vec<_> = elab
            .drivers
            .drivers
            .iter()
            .enumerate()
            .filter_map(|(k, d)| {
                let src = match d.kind {
                    DriverKind::ContAssign(i) => DriveSrc::Cont(i),
                    DriverKind::NetDeclAssign => DriveSrc::NetDecl(d.decl),
                    DriverKind::PortIn { child, port } | DriverKind::PortOut { child, port } => {
                        DriveSrc::Port(elab.insts[child].def?, port)
                    }
                    _ => return None,
                };
                Some((d.writer, src, d.leaf, k as u32))
            })
            .collect();
        v.sort_unstable();
        DriveIndex(v)
    }

    /// ドライバの番号 (`DriverTable::drivers` の添字)。
    pub fn get(&self, writer: InstId, src: DriveSrc, leaf: u32) -> Option<u32> {
        let k = self
            .0
            .binary_search_by_key(&(writer, src, leaf), |x| (x.0, x.1, x.2))
            .ok()?;
        Some(self.0[k].3)
    }
}

/// 親 `parent` と子 `child` の間の接続 (子のポートの順)。`DriverTable::links` は (親, 子, ポート) の順。
pub fn links_between(tab: &DriverTable, parent: InstId, child: InstId) -> &[PortLink] {
    let key = |l: &PortLink| (l.parent, l.child);
    let lo = tab.links.partition_point(|l| key(l) < (parent, child));
    let hi = tab.links.partition_point(|l| key(l) <= (parent, child));
    &tab.links[lo..hi]
}

/// 単位の判定の結果。
#[derive(Debug)]
pub struct Judged {
    /// 組 (`DriverTable::classes` の添字) を単位で管理するか。
    pub units: Vec<bool>,
    /// ドライバ (`DriverTable::drivers` の添字) が枠に書くか。
    pub slotted: Vec<bool>,
    /// 変数を含むコラプスの候補のうち、単位の条件を満たすので連続代入にするもの: (親の特殊化, 子の定義,
    /// ポート)。どれかのインスタンスで満たせば、本体を共有する全インスタンスで連続代入にする (R-4)。
    pub var_conns: HashSet<(SpecId, u32, u32)>,
    /// `force`/`release` の対象の宣言 (ネットはコラプスの代表) と、それと組を共有するネット。
    forced: BTreeSet<NetDecl>,
    /// `force`/`release` の対象の変数のうち、連続のドライバを持つもの (4 値のビットだけ) と、そのドライバ。ドライバ
    /// ごとに単位を作る (m-21)。
    var_units: Vec<(NetDecl, Vec<u32>)>,
}

impl Judged {
    /// 変数 `d` の連続のドライバを単位で管理するか。
    pub fn is_var_unit(&self, d: NetDecl) -> bool {
        self.var_units.binary_search_by_key(&d, |x| x.0).is_ok()
    }

    /// メンバ `ms` の組に `force`/`release` の対象があるか。
    pub fn is_forced(&self, ms: &[NetBits]) -> bool {
        ms.iter().any(|m| self.forced.contains(&(m.inst, m.decl)))
    }

    /// 組か変数のどれかを単位で管理するか。
    fn any(&self) -> bool {
        self.units.contains(&true) || !self.var_units.is_empty()
    }
}

/// 連続のドライバか (手続きの書き込みでない)。
pub fn continuous(d: &Driver) -> bool {
    !matches!(d.kind, DriverKind::Proc(_) | DriverKind::Subr(_))
}

/// 双方向のスイッチの端子か (駆動する値を自分では持たない)。
pub fn is_switch(d: &Driver) -> bool {
    matches!(d.kind, DriverKind::Switch { .. })
}

/// 組ごとに §4.2 の条件を調べる。
pub fn judge(elab: &ElabDesign) -> Judged {
    let t = &elab.drivers;
    let mut units = vec![false; t.classes.len()];
    let mut slotted = vec![false; t.drivers.len()];
    let forced: BTreeSet<NetDecl> = t
        .overrides
        .iter()
        .filter(|o| o.kind == ProcContKind::Force)
        .map(|o| t.net_rep(o.inst, o.decl))
        .collect();
    let mut closed = forced.clone();
    for (k, c) in t.classes.iter().enumerate() {
        let ds = t.drivers_of_class(c);
        let ms = t.members(c);
        units[k] = ds.len() >= 2 // 条件 1
            || !plain_kind(c.kind) // 2
            || ds.iter().any(|d| !plain_driver(elab, &t.drivers[d.driver as usize])) // 3
            || class_delay(elab, c).0.is_some() // 4
            || ms.len() >= 2 // 5 (静的な別名)
            || ds.iter().any(|d| is_switch(&t.drivers[d.driver as usize])) // 5 (スイッチの端子)
            || ms.iter().any(|m| forced.contains(&(m.inst, m.decl))); // 6
        if ms.iter().any(|m| forced.contains(&(m.inst, m.decl))) {
            closed.extend(ms.iter().map(|m| (m.inst, m.decl)));
        }
        if units[k] {
            for d in ds {
                slotted[d.driver as usize] = !is_switch(&t.drivers[d.driver as usize]);
            }
        }
    }
    // 枠に書くドライバが触る範囲 (モジュールの doc)。
    for (k, c) in t.classes.iter().enumerate() {
        units[k] = units[k]
            || t.drivers_of_class(c)
                .iter()
                .any(|d| slotted[d.driver as usize]);
    }
    let var_units = forced_vars(elab, &forced);
    for (_, ds) in &var_units {
        ds.iter().for_each(|d| slotted[*d as usize] = true);
    }
    let mut var_conns = HashSet::new();
    // `force` の対象とつながる変数・ネットは、まとめずに別の信号にする (上書きが相手の側に及ばないように。変数の側の
    // 普通の書き込みと、ネットの側の単位を分ける)。
    for l in &t.links {
        if let PortLinkKind::Collapse {
            parent_decl,
            child_decl,
            with_var: true,
        } = l.kind
            && (forced.contains(&t.net_rep(l.parent, parent_decl))
                || forced.contains(&t.net_rep(l.child, child_decl)))
            && let Some(def) = elab.insts[l.child].def
        {
            var_conns.insert((elab.insts[l.parent].spec, def, l.port));
        }
    }
    for (d, _) in t.drivers.iter().zip(&slotted).filter(|(_, s)| **s) {
        if let Some(l) = d.link.map(|l| &t.links[l as usize])
            && matches!(l.kind, PortLinkKind::Collapse { with_var: true, .. })
            && let Some(def) = elab.insts[l.child].def
        {
            var_conns.insert((elab.insts[l.parent].spec, def, l.port));
        }
    }
    Judged {
        units,
        slotted,
        var_conns,
        forced: closed,
        var_units,
    }
}

/// `force`/`release` の対象の変数のうち、連続のドライバを持つ 4 値の整数。
fn forced_vars(elab: &ElabDesign, forced: &BTreeSet<NetDecl>) -> Vec<(NetDecl, Vec<u32>)> {
    let t = &elab.drivers;
    let mut out = Vec::new();
    for &(i, d) in forced {
        let sp = elab.spec_of(i);
        let ty = sp.typed.decl_type(d);
        if elab.hir.modules[sp.module].decls[d].kind != DeclKind::Var
            || ty.is_array()
            || !matches!(
                ty.vtype,
                VType::Int {
                    four_state: true,
                    ..
                }
            )
        {
            continue;
        }
        let first = t.drivers.partition_point(|x| (x.inst, x.decl) < (i, d)) as u32;
        let ds: Vec<u32> = (first..)
            .zip(t.of(i, d))
            .filter(|(_, x)| continuous(x) && x.bits.is_none_or(|b| b.1 > 0))
            .map(|(k, _)| k)
            .collect();
        if !ds.is_empty() {
            out.push(((i, d), ds));
        }
    }
    out
}

/// ドライバの駆動するビット (先頭, 幅) が、対象 (配列なら要素) の一部だけなら、その範囲。
pub fn part_bits(elab: &ElabDesign, d: &Driver) -> Option<(u32, u32)> {
    let w = elab.spec_of(d.inst).typed.decl_type(d.decl).vtype.width();
    d.bits.filter(|b| Some(b.1) != w)
}

/// 種別だけでは単位が要らないネットか (§4.2 の 2)。
fn plain_kind(k: NetKind) -> bool {
    use NetKind as K;
    matches!(
        k,
        K::Wire | K::Tri | K::Wand | K::Wor | K::Triand | K::Trior | K::Uwire
    )
}

/// 既定の強度の 4 値のドライバか (§4.2 の 3)。
fn plain_driver(elab: &ElabDesign, d: &Driver) -> bool {
    d.strength == DriveStrength::STRONG && !strength_format(elab, d)
}

/// 枠が強度付きの値を持つドライバか ([`SlotFormat::Strength`]): 定数と、z/L/H を出しうるゲート (§28.6、§28.7、
/// §28.9)。
fn strength_format(elab: &ElabDesign, d: &Driver) -> bool {
    constant_of(d).is_some()
        || matches!(d.kind, DriverKind::Gate { gate, .. } if {
            let m = &elab.hir.modules[elab.spec_of(d.writer).module];
            gate_kind(m.gates[gate as usize].kind).is_some_and(GateKind::ambiguous_output)
        })
}

/// 定数のドライバ (`pullup`/`pulldown`、`` `unconnected_drive``。§4.6) の値。
fn constant_of(d: &Driver) -> Option<bool> {
    match d.kind {
        DriverKind::Pull { value, .. } | DriverKind::Unconnected { value, .. } => Some(value),
        _ => None,
    }
}

/// 遅延の値 → 全体の精度の刻み。interp の `delay_ticks` (§9.4.1、§3.14、§20.4 の換算) と同じ規則
/// (X は 0、負の値は 64 ビットの 2 の補数、溢れは `u64::MAX`、実数はモジュールの精度に四捨五入)。
pub fn static_ticks(v: &ConstValue, ts: Timescale, global: TimeExp) -> u64 {
    let scale = |n: u64, e: i32| -> u64 {
        if n == 0 || e == 0 {
            return n;
        }
        let m = 10u64.checked_pow(e.unsigned_abs());
        match (e > 0, m) {
            (true, m) => m.and_then(|m| n.checked_mul(m)).unwrap_or(u64::MAX),
            (false, Some(m)) => n / m + u64::from(n % m >= m.div_ceil(2)),
            (false, None) => 0,
        }
    };
    let [g, unit, prec] = [global, ts.unit, ts.precision].map(|t| i32::from(t.0));
    match v {
        ConstValue::Real(r) => {
            let x = (r * 10f64.powi(unit - prec)).round();
            let n = if x.is_nan() {
                return 0;
            } else if x < i64::MIN as f64 {
                u64::MAX
            } else if x < 0.0 {
                (x as i64) as u64
            } else {
                x as u64 // 溢れは `u64::MAX` に飽和する
            };
            scale(n, prec - g)
        }
        v => {
            let Some((x, signed)) = v.as_logic() else {
                return 0;
            };
            if x.has_unknown() {
                return 0;
            }
            let n = match x.to_i64(signed) {
                Some(i) if signed => i as u64,
                _ => x.to_u64().unwrap_or(u64::MAX),
            };
            scale(n, unit - g)
        }
    }
}

/// 組のネットの遅延と減衰時間 (§4.11、§4.7)。宣言と同時の代入の遅延は含まない ([`svsim_elab::net_delay`])。全部 0 の遅延は「遅延なし」と同じ (m-9)。
fn class_delay(elab: &ElabDesign, c: &NetClass) -> (Option<DelaySpec>, Option<u64>) {
    let (inst, decl) = c.kind_from;
    let sid = elab.insts[inst].spec;
    let nets = &elab.drivers.delays[sid].nets;
    let Some((_, d)) = nets
        .binary_search_by_key(&decl, |x| x.0)
        .ok()
        .map(|k| &nets[k])
    else {
        return (None, None);
    };
    let tick = |v| static_ticks(v, elab.specs[sid].timescale, elab.time_precision);
    let v: Vec<u64> = d.values.iter().map(tick).collect();
    let rise = v.first().copied().unwrap_or(0);
    let third = v.get(2).copied();
    let trireg = c.kind == NetKind::Trireg;
    let d = DelaySpec {
        rise,
        fall: v.get(1).copied().unwrap_or(rise),
        // `trireg` の 3 番目は減衰時間 (§28.16.2)。
        turnoff: third.filter(|_| !trireg),
    };
    (Some(d).filter(|d| !d.is_zero()), third.filter(|_| trireg))
}

/// 組の解決の種別 (§3.3)。
fn res_kind(elab: &ElabDesign, c: &NetClass) -> ResKind {
    match c.kind {
        NetKind::Wire | NetKind::Tri | NetKind::Uwire => ResKind::Wire,
        NetKind::Wand | NetKind::Triand => ResKind::Wand,
        NetKind::Wor | NetKind::Trior => ResKind::Wor,
        NetKind::Tri0 => ResKind::Tri0,
        NetKind::Tri1 => ResKind::Tri1,
        NetKind::Supply0 => ResKind::Supply0,
        NetKind::Supply1 => ResKind::Supply1,
        NetKind::Trireg => {
            let (inst, decl) = c.kind_from;
            let m = &elab.hir.modules[elab.spec_of(inst).module];
            let charge = match m.net_attrs(decl).and_then(|a| a.charge) {
                Some(ChargeStrength::Small) => Strength::Small,
                None | Some(ChargeStrength::Medium) => Strength::Medium,
                Some(ChargeStrength::Large) => Strength::Large,
            };
            ResKind::Trireg { charge }
        }
    }
}

fn mir_net_kind(k: NetKind) -> svsim_mir::NetKind {
    use svsim_mir::NetKind as M;
    match k {
        NetKind::Wire => M::Wire,
        NetKind::Tri => M::Tri,
        NetKind::Wand => M::Wand,
        NetKind::Wor => M::Wor,
        NetKind::Triand => M::Triand,
        NetKind::Trior => M::Trior,
        NetKind::Tri0 => M::Tri0,
        NetKind::Tri1 => M::Tri1,
        NetKind::Trireg => M::Trireg,
        NetKind::Supply0 => M::Supply0,
        NetKind::Supply1 => M::Supply1,
        NetKind::Uwire => M::Uwire,
    }
}

/// 作りかけの単位。
struct Proto {
    /// もとの (最初の) 組。変数の単位 ([`Judged::var_units`]) なら `None`。
    class: Option<u32>,
    members: Vec<NetBits>,
    width: u32,
    /// 寄与するドライバと、そのビットの範囲。
    taps: Vec<ProtoTap>,
    delay: Option<DelaySpec>,
    decay: Option<u64>,
    /// 双方向のスイッチの端子になっているビットがある。
    switched: bool,
}

/// 作りかけのタップ: 対象のビット `[net_lo, net_lo + width)` を駆動するドライバの、単位のビット
/// `[unit_lo, unit_lo + width)` への寄与。
#[derive(Clone, Copy)]
struct ProtoTap {
    driver: u32,
    net_lo: u32,
    unit_lo: u32,
    width: u32,
}

/// まとめた組のタップのうち、同じドライバのつながる範囲を 1 つにし、枠の順に並べる。
fn join_taps(taps: &mut Vec<ProtoTap>) {
    // 単位と対象のビットのずれが同じものどうしを、ビットの順に並べる。
    taps.sort_unstable_by_key(|t| {
        let shift = i64::from(t.net_lo) - i64::from(t.unit_lo);
        (t.driver, shift, t.unit_lo)
    });
    taps.dedup_by(|b, a| {
        let next = a.driver == b.driver
            && a.unit_lo + a.width == b.unit_lo
            && a.net_lo + a.width == b.net_lo;
        if next {
            a.width += b.width;
        }
        next
    });
    taps.sort_unstable_by_key(|t| (t.driver, t.net_lo, t.unit_lo));
}

/// 表を作るときに書き足す先。
pub struct Sink<'a> {
    /// 信号の表 (枠の信号を末尾に足し、メンバの信号に範囲を付ける)。
    pub signals: &'a mut IndexVec<SignalId, SignalInfo>,
    /// アリーナの配置。
    pub layout: &'a mut ArenaLayoutBuilder,
    /// 定数。
    pub consts: &'a mut ConstPool,
    /// 名前 (枠の信号の名前)。
    pub interner: &'a mut Interner,
    /// 診断。
    pub diags: &'a mut DiagSink,
}

/// [`build`] の結果。
#[derive(Debug, Default)]
pub struct Built {
    /// ネットの表。[`build`] は単位・メンバ・枠・タップまでを作り、ゲート (`gates::build`) とスイッチの網
    /// (`switches.rs`) は後の段階が同じ表に書き足す。
    pub table: NetTable,
    /// ドライバ (`DriverTable::drivers` の添字) → 枠。
    pub slot_of: HashMap<u32, DrvSlotId>,
    /// 枠の初期値 (§4.12 の 1。全部 X)。定数の枠は runtime が作る。
    pub init: Vec<InitAction>,
}

/// ネットの表を作る (§4.1)。`sig_of` は宣言の実体の信号。診断を出したら `None`。
pub fn build(
    elab: &ElabDesign,
    j: &Judged,
    sig_of: impl Fn(NetDecl) -> SignalId,
    out: &mut Sink<'_>,
) -> Option<Built> {
    if !j.any() {
        return Some(Built::default());
    }
    let tab = &elab.drivers;
    let protos = protos(elab, j, out)?;
    let overflow = |diags: &mut DiagSink, d: NetDecl| {
        let decl = &elab.hir.modules[elab.spec_of(d.0).module].decls[d.1];
        let msg = "the drivers and strengths of the nets do not fit in the 2^32-word arena \
                   (plan §5.3)";
        err(diags, codes::EL0402, decl.span, msg);
    };

    // ---- 枠 (ドライバの表の順) ----
    let mut b = Built::default();
    // 定数の枠の値: (幅, 符号, 値) → 定数。
    let mut pulls: HashMap<(u32, bool, bool), ConstRef> = HashMap::new();
    for (k, d) in tab.drivers.iter().enumerate() {
        if !j.slotted[k] {
            continue;
        }
        let target = sig_of((d.inst, d.decl));
        let t = &out.signals[target];
        let (scope, tname) = (t.scope, t.name);
        // 駆動するビットの範囲だけの枠 (モジュールの doc)。
        let (bit_lo, ty) = match part_bits(elab, d) {
            Some((lo, n)) => (lo, VType::int(n, false, t.ty.is_four_state())),
            None => (0, t.ty),
        };
        let id = DrvSlotId::new(b.table.slots.len());
        let name = format!("{}$drv{}", out.interner.resolve(tname), id.as_u32());
        let Ok(off) = out.layout.alloc(ty.storage_words(), 1) else {
            overflow(out.diags, (d.inst, d.decl));
            return None;
        };
        let sig = out.signals.push(SignalInfo {
            name: out.interner.intern(&name),
            inst: out.signals[target].inst,
            scope,
            kind: SignalKind::DriverSlot,
            ty,
            storage: Storage { off, array: None },
            span: d.span,
            aliases: Vec::new(),
            drivers: Vec::new(),
            decl: None,
            store: StoreKind::DriverSlot(id),
            net: None,
        });
        let w = ty.width().unwrap_or(1);
        let constant = constant_of(d);
        let value = constant.map(|v| {
            *pulls.entry((w, ty.is_signed(), v)).or_insert_with(|| {
                let x = LogicVec::filled(w, if v { Logic::L1 } else { Logic::L0 });
                out.consts.push_logic(ty.is_signed(), x.as_ref())
            })
        });
        if constant.is_none() {
            b.init.push(InitAction::Fill {
                sig,
                value: InitFill::X,
            });
        }
        let (format, strength_off) = match strength_format(elab, d) {
            false => (SlotFormat::Value4, None),
            true => match plane(out.layout, w) {
                Some(o) => (SlotFormat::Strength, Some(o)),
                None => {
                    overflow(out.diags, (d.inst, d.decl));
                    return None;
                }
            },
        };
        b.table.slots.push(DriverSlot {
            sig,
            target,
            elem: d.elem,
            bit_lo,
            format,
            strength: d.strength,
            strength_off,
            driver: None, // [`set_origins`]
            constant: value,
        });
        b.slot_of.insert(k as u32, id);
    }

    // ---- 単位 ----
    let mut segs: Vec<(SignalId, SigSeg)> = Vec::new();
    let mut kinds: HashMap<SignalId, NetKind> = HashMap::new();
    for p in protos {
        let unit = UnitId::new(b.table.units.len());
        let m0 = b.table.members.len() as u32;
        for m in &p.members {
            let sig = sig_of((m.inst, m.decl));
            if let DeclKind::Net(k) =
                elab.hir.modules[elab.spec_of(m.inst).module].decls[m.decl].kind
            {
                kinds.insert(sig, k);
            }
            b.table.members.push(UnitMember {
                sig,
                elem: m.elem,
                bit_lo: m.bit_lo,
            });
            segs.push((
                sig,
                SigSeg {
                    unit,
                    elem: m.elem,
                    sig_bit_lo: m.bit_lo,
                    unit_bit_lo: 0,
                    width: p.width,
                },
            ));
        }
        let t0 = b.table.taps.len() as u32;
        // 枠の番号はドライバの表の順なので、(枠, ビット) の昇順になる。
        b.table.taps.extend(p.taps.iter().map(|t| {
            let slot = b.slot_of[&t.driver];
            UnitTap {
                slot,
                slot_bit_lo: t.net_lo - b.table.slots[slot].bit_lo,
                unit_bit_lo: t.unit_lo,
                width: t.width,
            }
        }));
        let kind = p
            .class
            .map_or(ResKind::Wire, |c| res_kind(elab, &tab.classes[c as usize]));
        let mode = res_mode(elab, j, kind, &p);
        let first = (p.members[0].inst, p.members[0].decl);
        let strength_off = match mode {
            ResMode::Res4 { .. } => None,
            ResMode::Strength => match plane(out.layout, p.width) {
                Some(o) => Some(o),
                None => {
                    overflow(out.diags, first);
                    return None;
                }
            },
        };
        b.table.units.push(NetUnit {
            kind,
            mode,
            width: p.width,
            members: m0..b.table.members.len() as u32,
            taps: t0..b.table.taps.len() as u32,
            strength_off,
            delay: p.delay,
            decay: p.decay,
            comp: None,
            span: elab.hir.modules[elab.spec_of(first.0).module].decls[first.1].span,
        });
    }

    // ---- 信号 → 単位 ----
    segs.sort_unstable_by_key(|(s, g)| (*s, g.elem, g.sig_bit_lo));
    for v in segs.chunk_by(|a, b| a.0 == b.0) {
        let s0 = b.table.sig_segs.len() as u32;
        b.table.sig_segs.extend(v.iter().map(|x| x.1));
        let sig = v[0].0;
        let s = &mut out.signals[sig];
        s.store = StoreKind::Unit;
        s.net = Some(NetSigInfo {
            // 変数の単位は `wire` と同じ。
            kind: mir_net_kind(kinds.get(&sig).copied().unwrap_or(NetKind::Wire)),
            segs: s0..b.table.sig_segs.len() as u32,
        });
    }
    Some(b)
}

/// 強度の面 (1 ビット 1 バイト) の領域を取る。
fn plane(layout: &mut ArenaLayoutBuilder, width: u32) -> Option<WordOffset> {
    layout.alloc(width.div_ceil(8), 1).ok()
}

/// 単位で管理する組を、配列の要素ごとに分け、遅延のあるものは隣とまとめる。
fn protos(elab: &ElabDesign, j: &Judged, out: &mut Sink<'_>) -> Option<Vec<Proto>> {
    let tab = &elab.drivers;
    // 組に個別に出てくる配列の要素。
    let mut listed: HashSet<(NetDecl, u64)> = HashSet::new();
    let units = || tab.classes.iter().enumerate().filter(|(k, _)| j.units[*k]);
    for m in &tab.class_members {
        listed.extend(m.elem.map(|e| ((m.inst, m.decl), e)));
    }
    let mut v: Vec<Proto> = Vec::new();
    for (k, c) in units() {
        let ms = tab.members(c);
        let (delay, decay) = class_delay(elab, c);
        let tap = |d: &svsim_elab::ClassDriver| ProtoTap {
            driver: d.driver,
            net_lo: d.bit_lo,
            unit_lo: 0,
            width: c.width,
        };
        let is_sw = |d: &&svsim_elab::ClassDriver| is_switch(&tab.drivers[d.driver as usize]);
        let ds = tab.drivers_of_class(c);
        let taps: Vec<ProtoTap> = ds.iter().filter(|d| !is_sw(d)).map(tap).collect();
        let switched = ds.iter().any(|d| is_sw(&d));
        let first = ms[0];
        let ty = elab.spec_of(first.inst).typed.decl_type(first.decl);
        if first.elem.is_none() && !ty.unpacked.is_empty() {
            // 配列の残りの全要素。要素を決められないドライバは design.rs が診断済み。
            debug_assert!(ms.len() == 1 && taps.is_empty());
            let n = ty
                .unpacked
                .iter()
                .fold(1u64, |n, b| n.saturating_mul(b.len()));
            if n > MAX_UNITS {
                too_many(elab, out, first);
                return None;
            }
            for e in (0..n).filter(|e| !listed.contains(&((first.inst, first.decl), *e))) {
                v.push(Proto {
                    class: Some(k as u32),
                    members: vec![NetBits {
                        elem: Some(e),
                        ..first
                    }],
                    width: c.width,
                    taps: Vec::new(),
                    delay,
                    decay,
                    switched,
                });
            }
        } else if let Some(p) = v.last_mut()
            && delay.is_some()
            && p.class.is_some_and(|q| {
                let q = &tab.classes[q as usize];
                (q.kind, q.kind_from) == (c.kind, c.kind_from)
            })
            && p.members.len() == ms.len()
            && p.members.iter().zip(ms).all(|(a, b)| {
                let next = NetBits {
                    bit_lo: a.bit_lo + p.width,
                    ..*a
                };
                next == *b
            })
        {
            // 隣の組とまとめる。
            let unit_lo = p.width;
            p.taps
                .extend(taps.into_iter().map(|t| ProtoTap { unit_lo, ..t }));
            p.width += c.width;
            p.switched |= switched;
        } else {
            v.push(Proto {
                class: Some(k as u32),
                members: ms.to_vec(),
                width: c.width,
                taps,
                delay,
                decay,
                switched,
            });
        }
        if v.len() as u64 > MAX_UNITS {
            too_many(elab, out, first);
            return None;
        }
    }
    // 変数はドライバごとに 1 つ (1 つのビットのドライバは高々 1 つ。§6.5)。
    for ((inst, decl), ds) in &j.var_units {
        let w = elab.spec_of(*inst).typed.decl_type(*decl).vtype.width();
        for &driver in ds {
            let (bit_lo, width) = tab.drivers[driver as usize]
                .bits
                .unwrap_or((0, w.unwrap_or(1)));
            v.push(Proto {
                class: None,
                members: vec![NetBits {
                    inst: *inst,
                    decl: *decl,
                    elem: None,
                    bit_lo,
                }],
                width,
                taps: vec![ProtoTap {
                    driver,
                    net_lo: bit_lo,
                    unit_lo: 0,
                    width,
                }],
                delay: None,
                decay: None,
                switched: false,
            });
        }
    }
    v.iter_mut().for_each(|p| join_taps(&mut p.taps));
    Some(v)
}

fn too_many(elab: &ElabDesign, out: &mut Sink<'_>, m: NetBits) {
    let d = &elab.hir.modules[elab.spec_of(m.inst).module].decls[m.decl];
    let msg = format!(
        "`{}` needs too many net resolution units (more than {MAX_UNITS} in the design)",
        out.interner.resolve(d.name)
    );
    err(out.diags, codes::EL0406, d.span, msg);
}

/// 解き方を決める (§3.4、§4.2)。
fn res_mode(elab: &ElabDesign, j: &Judged, kind: ResKind, p: &Proto) -> ResMode {
    let drivers = &elab.drivers.drivers;
    let pulled = matches!(kind, ResKind::Tri0 | ResKind::Tri1);
    let always = matches!(
        kind,
        ResKind::Trireg { .. } | ResKind::Supply0 | ResKind::Supply1
    );
    let forced = || j.is_forced(&p.members);
    let mut ds = p.taps.iter().map(|t| &drivers[t.driver as usize]);
    let s = ds
        .clone()
        .next()
        .map_or(Strength::Strong, |d| d.strength.s0);
    let same = ds.all(|d| !strength_format(elab, d) && d.strength == DriveStrength::uniform(s));
    if always
        || p.switched // 網の単位は強度の面を持つ (§4.9)
        || !same
        || (pulled && s < Strength::Strong)
        // 予約中の値と今の値の強度を 4 値から求められない (M2-T10 のレビューの決定 (2))。
        || (p.delay.is_some() && (pulled || forced()))
    {
        ResMode::Strength
    } else {
        ResMode::Res4 { s }
    }
}

/// 枠に由来のドライバを付ける。`driver_ids` は `DriverTable::drivers` の添字ごとの番号。
pub fn set_origins(b: &mut Built, driver_ids: &[Option<DriverId>]) {
    for (&k, &s) in &b.slot_of {
        b.table.slots[s].driver = driver_ids[k as usize];
    }
}

/// ネットの既定の初期値 (§4.12 の 1): 直接書くドライバのあるビットは X、ほかは Z (§6.6)。単位のビットは
/// runtime が解いて書く。戻り値は信号ごとの初期値で、ネットの組に出てこない信号は載らない。
pub fn net_init(
    elab: &ElabDesign,
    j: &Judged,
    signals: &IndexVec<SignalId, SignalInfo>,
    consts: &mut ConstPool,
    sig_of: impl Fn(NetDecl) -> SignalId,
) -> HashMap<SignalId, Vec<InitAction>> {
    let tab = &elab.drivers;
    // (信号, 要素, 先頭のビット, 幅, X か)。要素の `None` (配列の残り) が先頭に来る。
    let mut v: Vec<(SignalId, Option<u64>, u32, u32, bool)> = Vec::new();
    for (k, c) in tab.classes.iter().enumerate() {
        let x = !j.units[k] && !c.drivers.is_empty();
        for m in tab.members(c) {
            v.push((sig_of((m.inst, m.decl)), m.elem, m.bit_lo, c.width, x));
        }
    }
    v.sort_unstable();
    let mut out = HashMap::new();
    for sv in v.chunk_by(|a, b| a.0 == b.0) {
        let sig = sv[0].0;
        let ty = signals[sig].ty;
        let is_array = signals[sig].storage.array.is_some();
        let fill = |x: bool| if x { InitFill::X } else { InitFill::Z };
        // 多くは全体が同じ値。
        if sv.iter().all(|a| a.4 == sv[0].4) {
            out.insert(
                sig,
                vec![InitAction::Fill {
                    sig,
                    value: fill(sv[0].4),
                }],
            );
            continue;
        }
        let mut acts = Vec::new();
        if is_array {
            // 残りの全要素 (組は 1 つだけ。無ければ全要素が下に出てくる)。
            let rest = sv[0].1.is_none() && sv[0].4;
            acts.push(InitAction::Fill {
                sig,
                value: fill(rest),
            });
        }
        for ev in sv.chunk_by(|a, b| a.1 == b.1) {
            if is_array && ev[0].1.is_none() {
                continue;
            }
            let mut bits = LogicVec::filled(ty.width().unwrap_or(1), Logic::Z);
            for a in ev.iter().filter(|a| a.4) {
                (a.2..a.2 + a.3).for_each(|i| bits.set_bit(i, Logic::X));
            }
            acts.push(InitAction::Const {
                sig,
                elem: ev[0].1,
                value: consts.push_logic(ty.is_signed(), bits.as_ref()),
            });
        }
        out.insert(sig, acts);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// §9.4.1、§3.14、§28.16: 刻みへの換算 (interp の `delay_ticks` と同じ規則)。
    #[test]
    fn static_ticks_like_delay_ticks() {
        let ts = |u: i8, p: i8| Timescale {
            unit: TimeExp(u),
            precision: TimeExp(p),
        };
        let int = |w, v, s| ConstValue::int(LogicVec::from_u64(w, v), s);
        let g = TimeExp(-12);
        assert_eq!(static_ticks(&int(32, 5, true), ts(-9, -12), g), 5000);
        assert_eq!(static_ticks(&int(32, 5, true), ts(-12, -12), g), 5);
        assert_eq!(
            static_ticks(&ConstValue::Real(1.2345), ts(-9, -11), g),
            1230
        );
        assert_eq!(static_ticks(&ConstValue::Real(f64::NAN), ts(-9, -9), g), 0);
        let x = ConstValue::int(LogicVec::filled(8, Logic::X), false);
        assert_eq!(static_ticks(&x, ts(-9, -9), g), 0);
        // 負の値は符号拡張した 64 ビット。符号なしなら幅のまま。
        assert_eq!(static_ticks(&int(8, 0xff, true), ts(-12, -12), g), u64::MAX);
        assert_eq!(static_ticks(&int(8, 0xff, false), ts(-12, -12), g), 255);
        // 溢れ。
        assert_eq!(
            static_ticks(&int(64, u64::MAX / 2, false), ts(-9, -9), g),
            u64::MAX
        );
    }
}
