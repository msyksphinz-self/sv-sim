//! 上書き (`force`/`release`、手続きの `assign`/`deassign`) と遅延付きの駆動を、検証器を通る MIR から実行する
//! (IEEE 1800-2023 §10.6、§10.3.3。plan M2 §5.1、§5.4、M2-T12。test-plan M2-TC32〜TC35、TC52 の 2)。
//!
//! TC32・TC33 は test-plan の Verilog をそのまま手で MIR にしたもの (階層は 1 つに平らにした)。

mod exec_common;

use std::collections::BTreeMap;
use std::sync::Arc;

use exec_common::*;
use svsim_common::Idx;
use svsim_common::source::{FileOrigin, SourceMap, Span};
use svsim_interp::exec::Interp;
use svsim_logic::fmt::FmtRadix;
use svsim_logic::strength::{DriveStrength, Strength};
use svsim_mir::*;
use svsim_runtime::*;

const L1: VType = VType::LOGIC1;
const L4: VType = VType::int(4, false, true);
const L5: VType = VType::int(5, false, true);
const I32: VType = VType::int(32, false, true);

fn sid(s: LocalSigId) -> SignalId {
    SignalId::new(s.index())
}
fn whole(s: LocalSigId) -> SigPlace {
    SigPlace::whole(s)
}
fn part(s: LocalSigId, lo: i64, width: u32) -> SigPlace {
    SigPlace {
        slot: s,
        sel: Sel {
            elem: None,
            bits: BitSel::Const { lo, width },
        },
    }
}
fn op(s: LocalSigId) -> Operand {
    Operand::Sig(whole(s))
}

/// 位置 (中身は使わない)。
fn span() -> Span {
    let file = SourceMap::new().add_file(FileOrigin::Virtual { name: "t.v".into() }, vec![]);
    Span::new(file, 0, 0)
}

/// `$display(fmt, args…)` を足す。
fn display(d: &mut DesignB, b: &mut BodyB, blk: BlockId, fmt: &str, vals: &[LocalSigId]) {
    let mut fa = vec![FmtArg::Literal(fmt.as_bytes())];
    fa.extend(vals.iter().map(|_| FmtArg::Value));
    let f = d.format(&fa, FmtRadix::Dec);
    let mut a = vec![b.str_arg(fmt.as_bytes())];
    a.extend(vals.iter().map(|&v| SysArg::Val(op(v))));
    b.sys_task(blk, SysTaskId::Display, Some(f), &a);
}

/// 単位で管理するネット (か変数) `net` の、1 つの枠 `slot` (`Res4` の `wire`、全幅)。
struct Driven {
    net: LocalSigId,
    slot: LocalSigId,
}

/// 特殊化 `spec` の上書きの位置と `Overridable` の信号、`NetTable` を設計に入れる。
fn install(
    m: &mut MirDesign,
    spec: usize,
    sites: Vec<OverrideSite>,
    overridable: &[SignalId],
    nets: &[Driven],
) {
    m.specs[MirSpecId::new(spec)].overrides = sites.into_iter().collect();
    let span = m.signals[SignalId::new(0)].span;
    let mut t = NetTable::default();
    for (i, n) in nets.iter().enumerate() {
        let i = i as u32;
        let (sig, slot) = (sid(n.net), sid(n.slot));
        let width = m.signals[sig].ty.width().unwrap();
        t.slots.push(DriverSlot {
            sig: slot,
            target: sig,
            elem: None,
            bit_lo: 0,
            format: SlotFormat::Value4,
            strength: DriveStrength::STRONG,
            strength_off: None,
            driver: None,
            constant: None,
        });
        m.signals[slot].store = StoreKind::DriverSlot(DrvSlotId::new(i as usize));
        t.members.push(UnitMember {
            sig,
            elem: None,
            bit_lo: 0,
        });
        t.taps.push(UnitTap {
            slot: DrvSlotId::new(i as usize),
            slot_bit_lo: 0,
            unit_bit_lo: 0,
            width,
        });
        t.sig_segs.push(SigSeg {
            unit: UnitId::new(i as usize),
            elem: None,
            sig_bit_lo: 0,
            unit_bit_lo: 0,
            width,
        });
        t.units.push(NetUnit {
            kind: ResKind::Wire,
            mode: ResMode::Res4 {
                s: Strength::Strong,
            },
            width,
            members: i..i + 1,
            taps: i..i + 1,
            strength_off: None,
            delay: None,
            decay: None,
            comp: None,
            span,
        });
        m.signals[sig].store = StoreKind::Unit;
        m.signals[sig].net = Some(NetSigInfo {
            kind: NetKind::Wire,
            segs: i..i + 1,
        });
    }
    m.nets = t;
    for &s in overridable {
        m.signals[s].store = StoreKind::Overridable;
    }
}

/// `initial` 1 本 (直線) と上書きの位置の組み立て。文の順に呼ぶ。
struct Kit {
    d: DesignB,
    b: BodyB,
    cur: BlockId,
    sites: Vec<OverrideSite>,
    overridable: BTreeMap<u32, ()>,
    nets: Vec<Driven>,
    n_cont: u32,
}

impl Kit {
    fn new() -> Self {
        Kit {
            d: DesignB::new(),
            b: BodyB::new(),
            cur: BlockId::new(0),
            sites: vec![],
            overridable: BTreeMap::new(),
            nets: vec![],
            n_cont: 0,
        }
    }
    fn var(&mut self, ty: VType) -> LocalSigId {
        self.d.sig(ty)
    }
    fn net(&mut self, ty: VType) -> LocalSigId {
        self.d.sig_kind(SignalKind::Net, ty)
    }
    /// `assign dst = src;` (静的な感度の連続代入)。全部の信号を宣言した後で呼ぶ。
    fn cont(&mut self, dst: LocalSigId, src: LocalSigId) {
        let sens = self.d.sens(&[(src.as_u32(), EdgeFilter::Any)]);
        let mut b = BodyB::new();
        b.store(BlockId::new(0), whole(dst), op(src));
        b.term(BlockId::new(0), Terminator::WaitStatic);
        self.d.proc(ProcKind::ContAssign { sens }, b);
        self.d.static_sens(src, self.n_cont);
        self.n_cont += 1;
    }
    /// `net` を枠 1 つの単位にして `src` で駆動する (`slot` は `net` と同じ型の枠の信号)。
    fn drive(&mut self, net: LocalSigId, slot: LocalSigId, src: LocalSigId) {
        self.nets.push(Driven { net, slot });
        self.cont(slot, src);
    }

    fn set(&mut self, s: LocalSigId, ty: VType, v: u64) {
        let c = self.d.c(ty, v);
        self.b.store(self.cur, whole(s), c);
    }
    fn nba(&mut self, s: LocalSigId, ty: VType, v: u64) {
        let src = self.d.c(ty, v);
        self.b.push(
            self.cur,
            Inst::ScheduleNba {
                dst: whole(s),
                src,
                delay: None,
            },
        );
    }
    fn delay(&mut self) {
        let amount = self.d.c(I32, 1);
        let resume = self.b.block();
        self.b.term(self.cur, Terminator::Delay { amount, resume });
        self.cur = resume;
    }
    fn show(&mut self, fmt: &str, vals: &[LocalSigId]) {
        display(&mut self.d, &mut self.b, self.cur, fmt, vals);
    }

    /// 上書きの位置を足す。`rhs` が `Some` なら追従の本体も作る。
    fn site(
        &mut self,
        kind: OverrideKind,
        targets: &[SigPlace],
        rhs: Option<LocalSigId>,
    ) -> OverrideSiteId {
        let site = OverrideSiteId::new(self.sites.len());
        let mut follow = None;
        if let Some(r) = rhs {
            let sens = self.d.sens(&[(r.as_u32(), EdgeFilter::Any)]);
            follow = Some((
                self.d
                    .proc(ProcKind::Override { site }, follower(site, sens, op(r))),
                sens,
            ));
        }
        for t in targets {
            self.overridable.insert(t.slot.as_u32(), ());
        }
        self.sites.push(OverrideSite {
            kind,
            targets: targets.to_vec(),
            args: vec![],
            body: follow.map(|f| f.0),
            sens: follow.map(|f| f.1),
            span: span(),
        });
        site
    }
    fn force_c(&mut self, targets: &[SigPlace], ty: VType, v: u64) {
        let src = self.d.c(ty, v);
        let site = self.site(OverrideKind::Force, targets, None);
        self.b.push(self.cur, Inst::Force { site, src });
    }
    fn force(&mut self, targets: &[SigPlace], rhs: LocalSigId) {
        let site = self.site(OverrideKind::Force, targets, Some(rhs));
        self.b.push(self.cur, Inst::Force { site, src: op(rhs) });
    }
    fn release(&mut self, targets: &[SigPlace]) {
        let site = self.site(OverrideKind::Force, targets, None);
        self.b.push(self.cur, Inst::Release { site });
    }
    fn assign_c(&mut self, targets: &[SigPlace], ty: VType, v: u64) {
        let src = self.d.c(ty, v);
        let site = self.site(OverrideKind::Assign, targets, None);
        self.b.push(self.cur, Inst::ProcAssign { site, src });
    }
    fn assign(&mut self, targets: &[SigPlace], rhs: LocalSigId) {
        let site = self.site(OverrideKind::Assign, targets, Some(rhs));
        self.b
            .push(self.cur, Inst::ProcAssign { site, src: op(rhs) });
    }
    fn deassign(&mut self, targets: &[SigPlace]) {
        let site = self.site(OverrideKind::Assign, targets, None);
        self.b.push(self.cur, Inst::Deassign { site });
    }

    fn build(self) -> MirDesign {
        let Kit {
            mut d,
            b,
            sites,
            overridable,
            nets,
            ..
        } = self;
        d.initial(b);
        let ov: Vec<SignalId> = overridable
            .keys()
            .map(|&s| SignalId::new(s as usize))
            .collect();
        d.post = Some(Box::new(move |m| install(m, 0, sites, &ov, &nets)));
        d.build()
    }
}

/// 追従の本体: entry は `WaitEvent`、次のブロックで `src` を書いて entry に戻る。
fn follower(site: OverrideSiteId, sens: SensId, src: Operand) -> BodyB {
    let mut b = BodyB::new();
    let run = b.block();
    b.term(BlockId::new(0), Terminator::WaitEvent { sens, resume: run });
    b.push(run, Inst::OverrideWrite { site, src });
    b.term(run, Terminator::Jump(BlockId::new(0)));
    b
}

const ORDERS: [SchedOrder; 4] = [
    SchedOrder::Fifo,
    SchedOrder::Reverse,
    SchedOrder::Shuffle { seed: 1 },
    SchedOrder::Shuffle { seed: 2 },
];

fn sim(d: &Arc<MirDesign>, order: SchedOrder) -> (Simulation<Interp>, MemorySink) {
    let out = MemorySink::new();
    let opts = SimOptions {
        sched_order: order,
        ..SimOptions::default()
    };
    let s = Simulation::new(d.clone(), Interp::new(), opts, Box::new(out.clone()));
    (s, out)
}

/// 全部の実行順で最後まで実行し、出力の行を比べる。
#[track_caller]
fn check(d: MirDesign, want: &[&str]) {
    let d = Arc::new(d);
    for order in ORDERS {
        let (mut s, out) = sim(&d, order);
        assert_eq!(s.run().reason, ExitReason::NoEvents, "{order}");
        let text = out.stdout_string();
        assert_eq!(text.lines().collect::<Vec<_>>(), want, "{order}");
    }
}

/// TC32 の設計 (`child` は平らにした: `ci` = `a`、`n` は単位、`co` は直接の連続代入)。
fn tc32() -> MirDesign {
    let mut k = Kit::new();
    let (a, b) = (k.var(L1), k.var(L1));
    let (r4, s4) = (k.var(L4), k.var(L4));
    let (w, w4, n, co) = (k.net(L1), k.net(L4), k.net(L1), k.net(L1));
    let slot = SignalKind::DriverSlot;
    let (dw, dw4, dn) = (
        k.d.sig_kind(slot, L1),
        k.d.sig_kind(slot, L4),
        k.d.sig_kind(slot, L1),
    );
    k.drive(w, dw, a);
    k.drive(w4, dw4, s4);
    k.drive(n, dn, a);
    k.cont(co, n);

    k.set(a, L1, 0);
    k.set(b, L1, 0);
    k.set(r4, L4, 5);
    k.set(s4, L4, 0);
    k.delay();
    k.force_c(&[whole(w)], L1, 1);
    k.show("A %b", &[w]);
    k.set(a, L1, 1);
    k.set(a, L1, 0);
    k.delay();
    k.show("B %b", &[w]);
    k.release(&[whole(w)]);
    k.show("C %b", &[w]);
    k.force_c(&[whole(r4)], L4, 3);
    k.set(r4, L4, 7);
    k.show("D %h", &[r4]);
    k.release(&[whole(r4)]);
    k.show("E %h", &[r4]);
    k.set(r4, L4, 9);
    k.show("F %h", &[r4]);
    k.force_c(&[part(w4, 0, 2)], VType::int(2, false, true), 3);
    k.show("G %b", &[w4]);
    k.set(s4, L4, 0xc);
    k.delay();
    k.show("H %b", &[w4]);
    k.release(&[part(w4, 0, 2)]);
    k.show("I %b", &[w4]);
    k.force(&[whole(w)], b);
    k.show("J %b", &[w]);
    k.set(b, L1, 1);
    k.delay();
    k.show("K %b", &[w]);
    k.release(&[whole(w)]);
    k.force_c(&[whole(n)], L1, 1);
    k.delay();
    k.show("L %b %b", &[co, n]);
    k.release(&[whole(n)]);
    k.delay();
    k.show("M %b", &[co]);
    k.force_c(&[whole(w), whole(w4)], L5, 0b1_0101);
    k.delay();
    k.show("N %b %b", &[w, w4]);
    k.release(&[whole(w), whole(w4)]);
    k.delay();
    k.show("O %b %b", &[w, w4]);
    k.build()
}

const TC32: [&str; 15] = [
    "A 1", "B 1", "C 0", "D 3", "E 3", "F 9", "G 0011", "H 1111", "I 1100", "J 0", "K 1", "L 1 1",
    "M 0", "N 1 0101", "O 0 1100",
];

/// M2-TC32 (§10.6.2、[要VCS確認 V-90〜V-93])。`force w = b; … b = 1;` は同じプロセスが中断せずに続ける
/// ので、追従が Active を待たずに登録されることも見ている (行 K)。
#[test]
fn tc32_force_release() {
    check(tc32(), &TC32);
}

/// M2-TC52 の 2 (DET-2): 有効な `force` と追従のスレッドを含むスナップショット → 復元 → 再実行。
#[test]
fn tc52_snapshot_with_active_force() {
    let d = Arc::new(tc32());
    for order in ORDERS {
        let (mut s, out) = sim(&d, order);
        // 時刻 3 の文 (行 H〜J) の後: `force w = b` が有効。
        assert!(s.run_until(3).is_paused());
        assert!(!s.sched().overrides().is_empty());
        let detached = |s: &Simulation<Interp>| {
            (0..s.sched().thread_slots())
                .filter(|&i| {
                    s.sched()
                        .thread(ThreadId::new(i))
                        .is_some_and(|t| t.detached)
                })
                .count()
        };
        assert_eq!(detached(&s), 1, "{order}");
        let snap = s.snapshot();
        let cut = out.stdout_string().len();
        s.run();
        assert_eq!(detached(&s), 0, "{order}");
        assert!(s.sched().overrides().is_empty());
        let full = out.stdout_string();

        let (mut s2, out2) = sim(&d, order);
        s2.restore(&snap);
        assert_eq!(s2.sched(), snap.sched());
        assert_eq!(s2.content_hashes(), snap.content_hashes());
        s2.run();
        assert_eq!(out2.stdout_string(), full[cut..], "{order}");
        assert_eq!(s2.content_hashes(), s.content_hashes());
    }
}

/// M2-TC33 (§10.6.1、[要VCS確認 V-91]): `force` > `assign` > 手続きの代入。NBA の反映も手続きの代入と同じ。
#[test]
fn tc33_assign_deassign_priority() {
    let mut k = Kit::new();
    let (r4, s4) = (k.var(L4), k.var(L4));
    let r = [whole(r4)];
    k.set(s4, L4, 2);
    k.assign(&r, s4);
    k.show("%h", &[r4]); // 2
    k.set(r4, L4, 7);
    k.nba(r4, L4, 7);
    k.show("%h", &[r4]); // 2
    k.set(s4, L4, 5);
    k.delay();
    k.show("%h", &[r4]); // 5
    k.force_c(&r, L4, 0xf);
    k.show("%h", &[r4]); // f
    k.release(&r);
    k.show("%h", &[r4]); // 5
    k.deassign(&r);
    k.set(s4, L4, 6);
    k.delay();
    k.show("%h", &[r4]); // 5
    k.set(r4, L4, 1);
    k.show("%h", &[r4]); // 1
    k.assign_c(&r, L4, 0xa);
    k.assign_c(&r, L4, 0xb);
    k.show("%h", &[r4]); // b
    k.deassign(&r);
    k.deassign(&r);
    k.show("%h", &[r4]); // b
    check(k.build(), &["2", "2", "5", "f", "5", "5", "1", "b", "b"]);
}

/// §10.6: `force` の間に `assign` の値が追従で変わる・`assign` が始まる・終わる。
#[test]
fn assign_changes_while_forced() {
    let mut k = Kit::new();
    let (r4, s4) = (k.var(L4), k.var(L4));
    let r = [whole(r4)];
    k.set(s4, L4, 1);
    k.assign(&r, s4);
    k.force_c(&r, L4, 0xf);
    k.set(s4, L4, 2);
    k.delay();
    k.show("%h", &[r4]); // f
    k.release(&r);
    k.show("%h", &[r4]); // 2
    k.force_c(&r, L4, 0xe);
    k.assign_c(&r, L4, 3); // 別の assign が置き換える (s4 にはもう追従しない)
    k.set(s4, L4, 9);
    k.delay();
    k.show("%h", &[r4]); // e
    k.release(&r);
    k.show("%h", &[r4]); // 3
    k.force_c(&r, L4, 0xd);
    k.deassign(&r);
    k.release(&r);
    k.show("%h", &[r4]); // d (値を保つ)
    check(k.build(), &["f", "2", "e", "3", "d"]);
}

/// M2-TC34 (m-21、[要VCS確認 V-91]): 連続のドライバを持つ変数の `release` はドライバの値に戻る。
#[test]
fn tc34_driven_variable() {
    let mut k = Kit::new();
    let (q, v) = (k.var(L1), k.var(L1));
    let slot = k.d.sig_kind(SignalKind::DriverSlot, L1);
    k.drive(v, slot, q);
    k.set(q, L1, 1);
    k.delay();
    k.force_c(&[whole(v)], L1, 0);
    k.show("%b", &[v]); // 0
    k.delay();
    k.show("%b", &[v]); // 0
    k.release(&[whole(v)]);
    k.show("%b", &[v]); // 1
    k.set(q, L1, 0);
    k.delay();
    k.show("%b", &[v]); // 0
    check(k.build(), &["0", "0", "1", "0"]);
}

/// M2-TC35 の 2 (R-8): 同じ特殊化の 2 インスタンスが同じ `force` 文を実行し、片方だけが `release` する。
#[test]
fn tc35_two_instances() {
    let mut d = DesignB::new();
    let _top = d.sig(L1);
    let mut locals = vec![];
    for spec in [1, 2] {
        assert_eq!(d.new_spec(), spec);
        // id (`release` するか)、b (右辺)、v (対象)
        locals = vec![d.sig(L1), d.sig(L4), d.sig(L4)];
    }
    d.shared_specs = vec![(2, 1)];
    d.in_spec(1);
    let (id, b, v) = (locals[0], locals[1], locals[2]);
    let force = OverrideSiteId::new(0);
    let release = OverrideSiteId::new(1);
    let sens = d.sens(&[(b.as_u32(), EdgeFilter::Any)]);
    let fol = d.proc(
        ProcKind::Override { site: force },
        follower(force, sens, op(b)),
    );
    let (one, three, five) = (d.c(I32, 1), d.c(L4, 3), d.c(L4, 5));
    let mut p = BodyB::new();
    let blk: Vec<BlockId> = (0..4).map(|_| p.block()).collect();
    let b0 = BlockId::new(0);
    p.store(b0, whole(b), three);
    p.push(
        b0,
        Inst::Force {
            site: force,
            src: op(b),
        },
    );
    let wait = |resume| Terminator::Delay {
        amount: one,
        resume,
    };
    p.term(b0, wait(blk[0]));
    p.term(
        blk[0],
        Terminator::Branch {
            cond: op(id),
            then_: blk[1],
            else_: blk[2],
            unknown: None,
        },
    );
    p.push(blk[1], Inst::Release { site: release });
    p.term(blk[1], Terminator::Jump(blk[2]));
    p.store(blk[2], whole(b), five);
    p.term(blk[2], wait(blk[3]));
    d.initial(p);
    let ids = [d.global_sig(1, id), d.global_sig(2, id)];
    let vs = [d.global_sig(1, v), d.global_sig(2, v)];
    for (k, sig) in ids.into_iter().enumerate() {
        let value = d.consts.push_u64(L1, k as u64);
        d.extra_init.push(InitAction::Const {
            sig,
            elem: None,
            value,
        });
    }
    d.post = Some(Box::new(move |m| {
        let span = m.signals[ids[0]].span;
        let site = |body: Option<ProcId>| OverrideSite {
            kind: OverrideKind::Force,
            targets: vec![whole(v)],
            args: vec![],
            body,
            sens: body.map(|_| sens),
            span,
        };
        install(m, 1, vec![site(Some(fol)), site(None)], &vs, &[]);
    }));
    let m = Arc::new(d.build());
    for order in ORDERS {
        let (mut s, _) = sim(&m, order);
        s.run_until(0);
        // 位置ごと・インスタンスごとに別の追従のスレッド。
        let table = s.sched().overrides();
        let f = [1, 2].map(|i| table.follower((InstId::new(i), force)));
        assert!(f[0].is_some() && f[1].is_some() && f[0] != f[1]);
        assert_eq!(s.run().reason, ExitReason::NoEvents);
        let val = |sig: SignalId| {
            s.arena()
                .slice(s.design().signals[sig].storage.off, 2)
                .to_vec()
        };
        assert_eq!(val(vs[0]), [5, 0], "{order}"); // force のまま b に追従
        assert_eq!(val(vs[1]), [3, 0], "{order}"); // release して値を保つ
        assert!(s.sched().overrides().get(vs[0]).is_some());
        assert!(s.sched().overrides().get(vs[1]).is_none());
    }
}

/// 追従のスレッドが、右辺の関数の中で自分の上書きを外す: そのスレッドは使用中のフレームを返さずに
/// 印だけが付き、`Suspend::Done` で終わる (`RtCtx::current_killed`)。
#[test]
fn follower_kills_itself() {
    let mut k = Kit::new();
    let (r4, s4) = (k.var(L4), k.var(L4));
    let r = [whole(r4)];
    // function f(); release r4; f = s4;
    let rel = k.site(OverrideKind::Force, &r, None);
    let mut fb = BodyB::new();
    let ret = fb.auto(L4);
    fb.push(BlockId::new(0), Inst::Release { site: rel });
    fb.push(
        BlockId::new(0),
        Inst::Op {
            dst: Place::Auto(AutoPlace {
                up: 0,
                id: ret,
                sel: Sel::WHOLE,
            }),
            op: MirOp::Copy,
            args: SmallArgs::One([op(s4)]),
            ty: L4,
        },
    );
    fb.term(BlockId::new(0), Terminator::Return);
    let f = k.d.subr(
        FuncKind::Function,
        Lifetime::Automatic,
        vec![],
        Some((L4, ParamPlace::Auto(ret))),
        fb,
    );
    // force r4 = f(); の追従 (最初の値は 1 を直接書く)。
    let site = OverrideSiteId::new(k.sites.len());
    let sens = k.d.sens(&[(s4.as_u32(), EdgeFilter::Any)]);
    let mut b = BodyB::new();
    let t = b.temp(L4);
    let (run, wr) = (b.block(), b.block());
    b.term(BlockId::new(0), Terminator::WaitEvent { sens, resume: run });
    b.term(
        run,
        Terminator::Call {
            target: InstTarget::Same,
            func: f,
            args: ArgRange::new(0, 0),
            ret: Some(Place::Temp(t)),
            outs: vec![],
            next: wr,
        },
    );
    b.push(
        wr,
        Inst::OverrideWrite {
            site,
            src: Operand::Temp(t),
        },
    );
    b.term(wr, Terminator::Jump(BlockId::new(0)));
    let p = k.d.proc(ProcKind::Override { site }, b);
    k.site(OverrideKind::Force, &r, None);
    k.sites[site.index()].body = Some(p);
    k.sites[site.index()].sens = Some(sens);
    k.set(s4, L4, 0);
    let one = k.d.c(L4, 1);
    k.b.push(k.cur, Inst::Force { site, src: one });
    k.delay();
    k.set(s4, L4, 6);
    k.delay();
    k.show("%h", &[r4]); // 1 (release は値を保ち、OverrideWrite には進まない)
    k.set(r4, L4, 8);
    k.set(s4, L4, 7);
    k.delay();
    k.show("%h", &[r4]); // 8
    let d = Arc::new(k.build());
    for order in ORDERS {
        let (mut s, out) = sim(&d, order);
        assert_eq!(s.run().reason, ExitReason::NoEvents);
        assert_eq!(out.stdout_string(), "1\n8\n", "{order}");
        assert_eq!(s.sched().live_threads(), 0);
        assert_eq!(s.frames().live_words(), 0);
    }
}

/// §10.3.3、plan §5.4 (m-9): `DriveDelayed` の遅延は `#` と同じ換算 (時間の単位 → 全体の精度、X は 0)。
/// `[d]`、`[r, f]`、`[r, f, t]` の形、非定数の遅延。
#[test]
fn drive_delayed_ticks() {
    // (遅延の式, 書く値, 変わる時刻)。単位 10ns、精度 1ns、全体の精度 100ps → 1 単位 = 100 刻み。
    // 1.26 単位 = 12.6ns → 13ns = 130 刻み。
    type Delays = fn(&mut DesignB, LocalSigId) -> [Option<Operand>; 3];
    let cases: [(Delays, &str, u64); 8] = [
        (|d, _| [Some(d.c(I32, 2)), None, None], "1", 200),
        (|d, _| [Some(d.cr(1.26)), None, None], "1", 130),
        (
            |d, _| [Some(d.c(I32, 2)), Some(d.c(I32, 3)), None],
            "1",
            200,
        ),
        (
            |d, _| [Some(d.c(I32, 2)), Some(d.c(I32, 3)), None],
            "0",
            300,
        ),
        // turnoff が無ければ min(rise, fall)、あればその値 (Table 28-9)。
        (
            |d, _| [Some(d.c(I32, 3)), Some(d.c(I32, 2)), None],
            "z",
            200,
        ),
        (
            |d, _| [Some(d.c(I32, 2)), Some(d.c(I32, 3)), Some(d.c(I32, 4))],
            "z",
            400,
        ),
        // 非定数 (値 5) と、X (0 = 遅延なし)。
        (|_, v| [Some(op(v)), None, None], "1", 500),
        (|d, _| [Some(d.cl(&lv("xxxx"), false)), None, None], "1", 0),
    ];
    for (i, (delays, value, at)) in cases.into_iter().enumerate() {
        let mut d = DesignB::new();
        d.unit = TimeExp(-8);
        d.precision = TimeExp(-9);
        d.global = TimeExp(-10);
        let n = d.sig_kind(SignalKind::Net, L1);
        let v = d.sig(I32);
        let five = d.consts.push_u64(I32, 5);
        d.extra_init.push(InitAction::Const {
            sig: sid(v),
            elem: None,
            value: five,
        });
        let sens = d.sens(&[]);
        let delay = delays(&mut d, v);
        let src = d.cl(&lv(value), false);
        let mut b = BodyB::new();
        b.push(
            BlockId::new(0),
            Inst::DriveDelayed {
                dst: whole(n),
                src,
                delay,
            },
        );
        b.term(BlockId::new(0), Terminator::WaitStatic);
        d.proc(ProcKind::ContAssign { sens }, b);
        let m = Arc::new(d.build());
        let (mut s, _) = sim(&m, SchedOrder::Fifo);
        let get = |s: &Simulation<Interp>| {
            let w = s.arena().slice(m.signals[sid(n)].storage.off, 2);
            ["0", "1", "z", "x"][(w[0] | w[1] << 1) as usize]
        };
        if at > 0 {
            s.run_until(at - 1);
            assert_eq!(get(&s), "x", "case {i}");
        }
        s.run_until(at);
        assert_eq!(get(&s), value, "case {i}");
    }
}

/// 初期化 (`InitAction::Run`、変化事象なし。R-26) の中の `force`: 追従は時刻 0 に右辺を評価し直し、その後の
/// 変化にも従う。
#[test]
fn force_during_initialization() {
    let mut k = Kit::new();
    let (r4, s4) = (k.var(L4), k.var(L4));
    let site = k.site(OverrideKind::Force, &[whole(r4)], Some(s4));
    let mut fb = BodyB::new();
    fb.push(BlockId::new(0), Inst::Force { site, src: op(s4) });
    fb.term(BlockId::new(0), Terminator::Return);
    let func = k.d.func(FuncKind::Function, fb);
    let value = k.d.consts.push_u64(L4, 7);
    k.d.extra_init = vec![
        InitAction::Run {
            func,
            inst: InstId::new(0),
        },
        // `force` の後で右辺の初期化子が動く。
        InitAction::Const {
            sig: sid(s4),
            elem: None,
            value,
        },
    ];
    k.delay();
    k.show("%h", &[r4]); // 7
    k.set(r4, L4, 1);
    k.set(s4, L4, 9);
    k.delay();
    k.show("%h", &[r4]); // 9
    check(k.build(), &["7", "9"]);
}
