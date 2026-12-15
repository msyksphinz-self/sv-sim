//! テスト用: 手で組んだ小さな MIR (検証器を通る基準の設計)。`verify.rs` と `print.rs` が `#[path]` で読み込む。
//!
//! ```text
//! module top;  (spec0 / inst0)
//!   s0: logic[8] a      s1: logic[8] b     s2: event ev     s3: logic[8] f_x (func0 の引数, SubrStatic)
//!   s4: logic[8] m[0:3] s5: logic clk      s6: logic[8] f (func0 の戻り値, SubrStatic)
//!   proc0 initial: b = a + 5; #10; @(posedge clk); fork proc2 join; t1 = f(t0); $display(a); $strobe(a); halt
//!         (args = [t0, s0]、sys_args = [s0])
//!   proc1 assign b = a
//!   proc2 fork child of proc0: a = a0^1 (親の automatic)
//!   func0 static function f(input x)
//!   func1 automatic task t(input a0, output a1): #10
//!   func2 SysArgs $strobe(a)
//! ```

#![allow(dead_code, missing_docs)]

use svsim_common::source::{FileOrigin, SourceMap, Span};
use svsim_common::{ArenaLayoutBuilder, Idx, IndexVec, Interner, WordOffset};
use svsim_logic::fmt::FmtRadix;
use svsim_mir::*;

pub struct Fx {
    pub d: MirDesign,
    pub names: Interner,
}

pub const L8: VType = VType::int(8, false, true);
pub const L1: VType = VType::LOGIC1;

pub fn s(i: u32) -> LocalSigId {
    LocalSigId::from_u32(i)
}
pub fn t(i: u32) -> TempId {
    TempId::from_u32(i)
}
pub fn bb(i: u32) -> BlockId {
    BlockId::from_u32(i)
}
pub fn sig(i: u32) -> Operand {
    Operand::Sig(SigPlace::whole(s(i)))
}
pub fn c(i: u32) -> Operand {
    Operand::Const(ConstRef::from_u32(i))
}
pub fn tmp(i: u32) -> Operand {
    Operand::Temp(t(i))
}
pub fn auto(up: u8, id: u32) -> Operand {
    Operand::Auto(AutoPlace {
        up,
        id: AutoId::from_u32(id),
        sel: Sel::WHOLE,
    })
}

/// 一時値と automatic 変数からフレームを組んだ本体。
pub fn body(blocks: Vec<Block>, temps: &[VType], autos: &[VType], args: Vec<Operand>) -> Body {
    let mut fb = FrameBuilder::new();
    let mut classes = FrameClasses::new();
    let autos: IndexVec<AutoId, AutoInfo> = autos
        .iter()
        .map(|&ty| AutoInfo {
            name: None,
            ty,
            off: fb.alloc(ty.storage_words()).unwrap(),
            array: None,
        })
        .collect();
    let temps: IndexVec<TempId, TempInfo> = temps
        .iter()
        .map(|&ty| TempInfo {
            ty,
            off: fb.alloc(ty.storage_words()).unwrap(),
        })
        .collect();
    Body {
        blocks: IndexVec::from_raw(blocks),
        entry: bb(0),
        temps,
        autos,
        frame: fb.finish(&mut classes),
        args,
        sys_args: vec![],
        strs: vec![],
    }
}

pub fn blk(insts: Vec<Inst>, term: Terminator) -> Block {
    Block { insts, term }
}

pub fn store(dst: u32, src: Operand) -> Inst {
    Inst::Store {
        dst: SigPlace::whole(s(dst)),
        src,
        driver: None,
    }
}

pub fn base() -> Fx {
    let mut names = Interner::new();
    let mut sm = SourceMap::new();
    let file = sm.add_file(
        FileOrigin::Virtual { name: "t.v".into() },
        b"module top; endmodule\n".to_vec(),
    );
    let span = Span::new(file, 0, 6);
    let n = |names: &mut Interner, x: &str| names.intern(x);

    // ---- 信号と配置 ----
    type Decl = (&'static str, SignalKind, VType, Option<Vec<(i64, i64)>>);
    let decls: Vec<Decl> = vec![
        ("a", SignalKind::Var, L8, None),
        ("b", SignalKind::Var, L8, None),
        ("ev", SignalKind::Event, VType::Event, None),
        ("f_x", SignalKind::SubrStatic, L8, None),
        ("m", SignalKind::Var, L8, Some(vec![(0, 3)])),
        ("clk", SignalKind::Var, L1, None),
        ("f", SignalKind::SubrStatic, L8, None),
    ];
    let mut lb = ArenaLayoutBuilder::new();
    let mut signals = IndexVec::new();
    for (name, kind, ty, dims) in decls {
        let array = dims.map(|d| ArrayLayout::new(d, ty.storage_words()).unwrap());
        let words = match &array {
            Some(a) => a.total_words().unwrap(),
            None => ty.storage_words(),
        };
        let off = lb.alloc(words, 1).unwrap();
        signals.push(SignalInfo {
            name: n(&mut names, name),
            inst: InstId::new(0),
            scope: MirScopeId::new(0),
            kind,
            ty,
            storage: Storage { off, array },
            span,
            aliases: vec![],
            drivers: vec![],
            decl: None,
            store: StoreKind::Plain,
            net: None,
        });
    }
    let inst_slots: Vec<SlotEntry> = signals
        .iter_enumerated()
        .map(|(sid, si): (SignalId, &SignalInfo)| SlotEntry {
            sig: sid,
            off: si.storage.off,
        })
        .collect();
    let n_slots = inst_slots.len() as u32;

    // ---- 定数・書式・感度 ----
    let mut consts = ConstPool::new();
    consts.push_u64(L8, 5); // c0
    consts.push_u64(L1, 1); // c1
    consts.push_u64(VType::INTEGER, 10); // c2
    let mut formats = IndexVec::new();
    formats.push(FormatSpec::from_args(&[FmtArg::Value], FmtRadix::Dec).unwrap()); // fmt0
    formats.push(FormatSpec::from_args(&[FmtArg::Value], FmtRadix::Dec).unwrap()); // fmt1
    let mut sens = IndexVec::new();
    sens.push(SensList {
        items: vec![SensItem {
            slot: s(5),
            edge: EdgeFilter::Pos,
        }],
    }); // sens0
    sens.push(SensList {
        items: vec![SensItem {
            slot: s(0),
            edge: EdgeFilter::Any,
        }],
    }); // sens1

    // ---- プロセス ----
    let p0 = body(
        vec![
            blk(
                vec![
                    Inst::Op {
                        dst: Place::Temp(t(0)),
                        op: MirOp::Add,
                        args: SmallArgs::Two([sig(0), c(0)]),
                        ty: L8,
                    },
                    store(1, tmp(0)),
                ],
                Terminator::Delay {
                    amount: c(2),
                    resume: bb(1),
                },
            ),
            blk(
                vec![],
                Terminator::WaitEvent {
                    sens: SensId::new(0),
                    resume: bb(2),
                },
            ),
            blk(
                vec![],
                Terminator::Fork {
                    children: vec![ProcId::new(2)],
                    join: bb(3),
                },
            ),
            blk(
                vec![],
                Terminator::Call {
                    func: FuncId::new(0),
                    target: CallTarget::Same,
                    args: ArgRange::new(0, 1),
                    ret: Some(Place::Temp(t(1))),
                    outs: vec![],
                    next: bb(4),
                },
            ),
            blk(
                vec![
                    Inst::SysTask {
                        id: SysTaskId::Display,
                        fmt: Some(FmtId::new(0)),
                        args: SysArgRange::new(0, 1),
                    },
                    Inst::Strobe {
                        func: FuncId::new(2),
                    },
                ],
                Terminator::Halt,
            ),
        ],
        &[L8, L8],
        &[L8],
        vec![tmp(0), sig(0)],
    );
    let mut p0 = p0;
    p0.sys_args = vec![SysArg::Val(sig(0))];
    let p1 = body(
        vec![blk(vec![store(1, sig(0))], Terminator::WaitStatic)],
        &[],
        &[],
        vec![],
    );
    let p2 = body(
        vec![blk(
            vec![
                Inst::Op {
                    dst: Place::Temp(t(0)),
                    op: MirOp::Copy,
                    args: SmallArgs::One([auto(1, 0)]),
                    ty: L8,
                },
                store(0, tmp(0)),
            ],
            Terminator::Halt,
        )],
        &[L8],
        &[],
        vec![],
    );
    let mk_proc = |kind, body| Proc {
        kind,
        spec: MirSpecId::new(0),
        scope: MirScopeId::new(0),
        body,
        span,
    };
    let mut procs = IndexVec::new();
    procs.push(mk_proc(ProcKind::Initial, p0));
    procs.push(mk_proc(
        ProcKind::ContAssign {
            sens: SensId::new(1),
        },
        p1,
    ));
    procs.push(mk_proc(
        ProcKind::ForkChild {
            parent: CodeRef::Proc(ProcId::new(0)),
        },
        p2,
    ));

    // ---- 関数 ----
    let f0 = body(
        vec![blk(
            vec![Inst::Op {
                dst: Place::Sig(SigPlace::whole(s(6))),
                op: MirOp::Copy,
                args: SmallArgs::One([sig(3)]),
                ty: L8,
            }],
            Terminator::Return,
        )],
        &[],
        &[],
        vec![],
    );
    let f1 = body(
        vec![
            blk(
                vec![],
                Terminator::Delay {
                    amount: c(2),
                    resume: bb(1),
                },
            ),
            blk(vec![], Terminator::Return),
        ],
        &[],
        &[L8, L8],
        vec![],
    );
    let f2 = body(
        vec![blk(
            vec![Inst::Op {
                dst: Place::Temp(t(0)),
                op: MirOp::Copy,
                args: SmallArgs::One([sig(0)]),
                ty: L8,
            }],
            Terminator::Return,
        )],
        &[L8],
        &[],
        vec![],
    );
    let x = n(&mut names, "x");
    let y = n(&mut names, "y");
    let mut funcs = IndexVec::new();
    funcs.push(Func {
        kind: FuncKind::Function,
        spec: MirSpecId::new(0),
        scope: MirScopeId::new(1),
        body: f0,
        lifetime: Lifetime::Static,
        params: vec![ParamInfo {
            name: x,
            dir: ParamDir::Input,
            ty: L8,
            place: ParamPlace::Static(s(3)),
        }],
        ret: Some((L8, ParamPlace::Static(s(6)))),
        span,
    });
    funcs.push(Func {
        kind: FuncKind::Task,
        spec: MirSpecId::new(0),
        scope: MirScopeId::new(0),
        body: f1,
        lifetime: Lifetime::Automatic,
        params: vec![
            ParamInfo {
                name: x,
                dir: ParamDir::Input,
                ty: L8,
                place: ParamPlace::Auto(AutoId::new(0)),
            },
            ParamInfo {
                name: y,
                dir: ParamDir::Output,
                ty: L8,
                place: ParamPlace::Auto(AutoId::new(1)),
            },
        ],
        ret: None,
        span,
    });
    funcs.push(Func {
        kind: FuncKind::SysArgs {
            sys: SysTaskId::Strobe,
            fmt: Some(FmtId::new(1)),
            args: vec![SysArgSlot::Val {
                temp: t(0),
                ty: L8,
                compare: true,
            }],
        },
        spec: MirSpecId::new(0),
        scope: MirScopeId::new(0),
        body: f2,
        lifetime: Lifetime::Automatic,
        params: vec![],
        ret: None,
        span,
    });

    // ---- 表 ----
    let mut specs = IndexVec::new();
    specs.push(SpecInfo {
        name: n(&mut names, "top"),
        n_slots,
        n_refs: 0,
        procs: vec![ProcId::new(0), ProcId::new(1), ProcId::new(2)],
        funcs: vec![FuncId::new(0), FuncId::new(1), FuncId::new(2)],
        timescale: Timescale {
            unit: TimeExp::NS,
            precision: TimeExp::PS,
        },
        root_scope: MirScopeId::new(0),
        overrides: IndexVec::new(),
    });
    let mut scopes = IndexVec::new();
    scopes.push(ScopeInfo {
        spec: MirSpecId::new(0),
        parent: None,
        name: None,
        kind: ScopeKind::Module,
    });
    scopes.push(ScopeInfo {
        spec: MirSpecId::new(0),
        parent: Some(MirScopeId::new(0)),
        name: Some(n(&mut names, "f")),
        kind: ScopeKind::Function,
    });
    let mut insts = IndexVec::new();
    insts.push(InstInfo {
        spec: MirSpecId::new(0),
        parent: None,
        hier_name: n(&mut names, "top"),
        slots: 0..n_slots,
        refs: 0..0,
    });
    let mut proc_insts = IndexVec::new();
    proc_insts.push(ProcInst {
        proc: ProcId::new(1),
        inst: InstId::new(0),
    });
    proc_insts.push(ProcInst {
        proc: ProcId::new(0),
        inst: InstId::new(0),
    });
    let mut lists: IndexVec<SignalId, Vec<ProcInstId>> = signals.iter().map(|_| vec![]).collect();
    lists[SignalId::new(0)].push(ProcInstId::new(0));
    let init = signals
        .indices()
        .map(|sg| InitAction::Fill {
            sig: sg,
            value: InitFill::X,
        })
        .collect();

    let d = MirDesign {
        layout: lb.finish(),
        static_sens: StaticSensTable::from_lists(&lists),
        signals,
        specs,
        insts,
        inst_slots,
        inst_refs: vec![],
        procs,
        proc_insts,
        funcs,
        sens,
        consts,
        formats,
        scopes,
        drivers: IndexVec::new(),
        init,
        time_precision: TimeExp::PS,
        debug: DebugInfo::default(),
        nets: NetTable::default(),
    };
    let _ = WordOffset(0);
    Fx { d, names }
}

/// `insts` の `i` 番目の命令 (proc の本体)。
pub fn proc_block(d: &mut MirDesign, p: u32, b: u32) -> &mut Block {
    &mut d.procs[ProcId::new(p as usize)].body.blocks[bb(b)]
}

pub fn func_block(d: &mut MirDesign, f: u32, b: u32) -> &mut Block {
    &mut d.funcs[FuncId::new(f as usize)].body.blocks[bb(b)]
}
