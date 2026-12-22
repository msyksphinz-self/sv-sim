//! スレッドの強制終了 (`RtCtx::kill_thread`、plan M2 §5.2、M2-T12) のランダムな照合。
//!
//! 全スレッドが同じ乱数の動作 (遅延・待ち合わせ・fork・切り離したスレッドの起動・信号の書き込み・自分を含む
//! スレッドの強制終了) をし、素朴なモデル ([`Model`]: 生きているスレッドの木と、次に動く時刻) と毎回比べる:
//! 早すぎる・遅すぎる・終わったはずのスレッドの再開が無いこと、起動が失われないこと、フレームが漏れないこと。
//! 強制終了された実行中のスレッドは、`Suspend::Done` 以外も返す (それでも終わる)。

mod net_common;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use net_common::*;
use svsim_common::Idx;
use svsim_mir::*;
use svsim_runtime::*;

const INST: InstId = InstId::from_u32(0);
/// fork の子と切り離したスレッドの本体。
const CHILD: ProcId = ProcId::from_u32(1);
/// 生きているスレッドの数の目安。
const MAX_LIVE: usize = 25;
/// この時刻を過ぎたら各スレッドは終わる。
const LAST: u64 = 60;

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    /// この時刻に動く。
    At(u64),
    /// 信号の変化を待つ。
    Wait(usize),
    /// 子を待つ。
    Join,
}

#[derive(Clone, Debug)]
struct Live {
    parent: Option<usize>,
    kids: usize,
    state: State,
    th: ThreadId,
}

/// 番号 (再利用しない) ごとの、生きているスレッド。
struct Model {
    rng: u64,
    next: usize,
    live: BTreeMap<usize, Live>,
    runs: usize,
    kills: usize,
    self_kills: usize,
}

impl Model {
    /// xorshift64*。
    fn below(&mut self, n: u64) -> u64 {
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d) % n
    }

    fn add(&mut self, parent: Option<usize>, now: u64, th: ThreadId) -> usize {
        let id = self.next;
        self.next += 1;
        let state = State::At(now);
        let l = Live {
            parent,
            kids: 0,
            state,
            th,
        };
        self.live.insert(id, l);
        id
    }

    fn set(&mut self, id: usize, state: State) {
        self.live.get_mut(&id).unwrap().state = state;
    }

    /// 親 `p` の子が 1 つ終わった。
    fn child_done(&mut self, p: Option<usize>, now: u64) {
        let Some(p) = p else { return };
        let l = self.live.get_mut(&p).unwrap();
        l.kids -= 1;
        if l.kids == 0 {
            assert_eq!(l.state, State::Join);
            l.state = State::At(now);
        }
    }

    fn finish(&mut self, id: usize, now: u64) -> Suspend {
        let l = self.live.remove(&id).unwrap();
        self.child_done(l.parent, now);
        Suspend::Done
    }

    /// `v` と fork の子孫。
    fn tree(&self, v: usize) -> Vec<usize> {
        let mut t = vec![v];
        let mut i = 0;
        while let Some(&p) = t.get(i) {
            i += 1;
            let kids = self.live.iter().filter(|(_, l)| l.parent == Some(p));
            t.extend(kids.map(|(k, _)| *k));
        }
        t
    }
}

struct Random(Rc<RefCell<Model>>);

impl Random {
    /// 乱数で選んだスレッドを終える。自分 (`me`) も終わったなら返すべき中断。
    fn kill(m: &mut Model, me: usize, th: ThreadId, cx: &mut RtCtx<'_>) -> Option<Suspend> {
        let ids: Vec<usize> = m.live.keys().copied().collect();
        let v = ids[m.below(ids.len() as u64) as usize];
        cx.kill_thread(m.live[&v].th).unwrap();
        m.kills += 1;
        let dead = m.tree(v);
        let me_dead = dead.contains(&me);
        assert_eq!(cx.current_killed(), me_dead);
        let parent = m.live[&v].parent;
        for d in dead {
            let l = m.live.remove(&d).unwrap();
            assert_eq!(cx.is_alive(l.th), d == me);
        }
        m.child_done(parent, cx.now());
        if !me_dead {
            return None;
        }
        m.self_kills += 1;
        // 何を返しても終わる。後から起動した子も一緒に終わる。
        Some(match m.below(7) {
            0 => Suspend::Delay { ticks: 0 },
            1 => Suspend::Delay { ticks: 2 },
            2 => Suspend::Wait {
                sens: SensId::new(0),
            },
            3 => Suspend::WaitStatic,
            4 => Suspend::Join,
            5 => {
                let f = cx.top(th).frame;
                cx.spawn(th, CHILD, INST, f).unwrap();
                Suspend::Join
            }
            _ => Suspend::Done,
        })
    }
}

impl Backend for Random {
    fn run_func(
        &mut self,
        _: FuncId,
        _: InstId,
        _: FrameRef,
        _: &mut RtCtx<'_>,
    ) -> Result<FuncOutcome, RuntimeError> {
        unreachable!()
    }

    fn run_proc(&mut self, th: ThreadId, cx: &mut RtCtx<'_>) -> Suspend {
        let m = &mut *self.0.borrow_mut();
        let now = cx.now();
        m.runs += 1;
        let known = m.live.iter().find(|(_, l)| l.th == th).map(|(k, _)| *k);
        // モデルに無いのは初めて動く `initial`。
        let me = known.unwrap_or_else(|| m.add(None, now, th));
        assert_eq!(m.live[&me].state, State::At(now));
        for l in m.live.values() {
            assert!(cx.is_alive(l.th));
        }
        for _ in 0..m.below(4) {
            match m.below(6) {
                0 | 1 => {
                    if let Some(s) = Self::kill(m, me, th, cx) {
                        return s;
                    }
                }
                2 => {
                    // 値を反転して、待っている全員を起こす。
                    let sig = m.below(2) as usize;
                    let off = cx.design().signals[sid(sig)].storage.off;
                    let v = cx.arena().slice(off, 1)[0] ^ 1;
                    put(cx, sig, 0, 1, v, 0);
                    for l in m.live.values_mut() {
                        if l.state == State::Wait(sig) {
                            l.state = State::At(now);
                        }
                    }
                }
                3 if m.live.len() < MAX_LIVE => {
                    let t = cx.spawn_detached(INST, CHILD, &[]).unwrap();
                    m.add(None, now, t);
                }
                _ => {}
            }
        }
        if now > LAST {
            return m.finish(me, now);
        }
        match m.below(9) {
            k @ 0..=3 => {
                let ticks = if k == 0 { 0 } else { 1 + m.below(5) };
                m.set(me, State::At(now + ticks));
                Suspend::Delay { ticks }
            }
            4 | 5 => {
                let sig = m.below(2) as usize;
                m.set(me, State::Wait(sig));
                Suspend::Wait {
                    sens: SensId::new(sig),
                }
            }
            6 | 7 if m.live.len() < MAX_LIVE => {
                let kids = 1 + m.below(3) as usize;
                let f = cx.top(th).frame;
                for _ in 0..kids {
                    let t = cx.spawn(th, CHILD, INST, f).unwrap();
                    m.add(Some(me), now, t);
                }
                m.live.get_mut(&me).unwrap().kids = kids;
                m.set(me, State::Join);
                Suspend::Join
            }
            _ => m.finish(me, now),
        }
    }
}

fn run(seeds: std::ops::RangeInclusive<u64>) {
    let child = ProcKind::ForkChild {
        parent: CodeRef::Proc(ProcId::new(0)),
    };
    let nets = Nets::new(
        Spec::default()
            .var(L1)
            .var(L1)
            .initial()
            .proc(child)
            .initial()
            .initial()
            .sens(&[(0, EdgeFilter::Any)])
            .sens(&[(1, EdgeFilter::Any)]),
    );
    let design = Arc::new(nets.build());
    let (mut runs, mut kills, mut self_kills) = (0, 0, 0);
    for seed in seeds {
        for order in [
            SchedOrder::Fifo,
            SchedOrder::Reverse,
            SchedOrder::Shuffle { seed },
        ] {
            let m = Rc::new(RefCell::new(Model {
                rng: seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1,
                next: 0,
                live: BTreeMap::new(),
                runs: 0,
                kills: 0,
                self_kills: 0,
            }));
            let mut s = Simulation::new(
                design.clone(),
                Random(m.clone()),
                SimOptions {
                    sched_order: order,
                    ..SimOptions::default()
                },
                Box::new(MemorySink::new()),
            );
            let r = s.run();
            assert_eq!(r.reason, ExitReason::NoEvents, "seed {seed} {order}");
            let m = m.borrow();
            for l in m.live.values() {
                // 残ってよいのは、来ない変化を待つスレッドとその親だけ。
                let lost = matches!(l.state, State::At(_));
                assert!(!lost, "seed {seed} {order}: lost wakeup {l:?}");
            }
            assert_eq!(
                s.sched().live_threads(),
                m.live.len(),
                "seed {seed} {order}"
            );
            if m.live.is_empty() {
                assert_eq!(s.frames().live_words(), 0, "seed {seed} {order}");
            }
            runs += m.runs;
            kills += m.kills;
            self_kills += m.self_kills;
        }
    }
    println!("runs {runs} kills {kills} self {self_kills}");
    assert!(self_kills > 0);
}

#[test]
fn random_kills() {
    run(1..=300);
}

#[test]
#[ignore = "long: 20k seeds; run with --release"]
fn random_kills_long() {
    run(1_000..=21_000);
}
