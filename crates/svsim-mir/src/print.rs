//! MIR のテキスト表示 (M1-T14a)。
//!
//! 出力は**決定的**: 表の番号順にだけ並べ、`HashMap` の反復や `Symbol` の番号順を使わない。
//! 名前は `Interner` を渡せば文字列で、渡さなければ `sym#N` で出す (テストのゴールドには Interner を渡す)。
//!
//! ```text
//! proc0 initial spec0 scope0
//!   frame words=3 class=0
//!   t0: logic[8] @2
//!   bb0:
//!     t0 = add logic[8] s0, c0
//!     store s1 <- t0
//!     halt
//! ```

use std::fmt::Write;

use svsim_common::{Idx, Interner, Symbol};

use crate::fmt::{FmtItem, FormatSpec};
use crate::ir::{
    AutoPlace, BitSel, Body, CallTarget, Func, FuncKind, InitAction, Inst, InstTarget, MirDesign,
    Operand, OverrideSite, Place, Proc, ProcKind, ScopeRef, Sel, SigPlace, SmallArgs, StrRange,
    SysArg, SysArgRange, SysArgSlot, Terminator,
};
use crate::net::{
    BitSensTable, DelaySpec, GateOut, NetTable, ResMode, SlotFormat, StoreKind, SwitchTerm,
};
use svsim_logic::strength::DriveStrength;

/// 表示の文脈。
struct P<'a> {
    names: Option<&'a Interner>,
    out: String,
}

impl P<'_> {
    fn sym(&self, s: Symbol) -> String {
        match self.names {
            Some(i) => i.resolve(s).to_string(),
            None => format!("sym#{}", s.as_u32()),
        }
    }
}

/// 設計全体を表示する。
pub fn print_design(d: &MirDesign, names: Option<&Interner>) -> String {
    let mut p = P {
        names,
        out: String::new(),
    };
    let o = &mut p.out;
    let _ = writeln!(o, "design precision={}", d.time_precision.to_unit_string());
    for (i, s) in d.specs.iter_enumerated() {
        let name = p.sym(s.name);
        let o = &mut p.out;
        let _ = writeln!(
            o,
            "spec{} {name} slots={} refs={} timescale={}/{} root=scope{}",
            i.as_u32(),
            s.n_slots,
            s.n_refs,
            s.timescale.unit.to_unit_string(),
            s.timescale.precision.to_unit_string(),
            s.root_scope.as_u32()
        );
        // 上書きの位置 (M2-T3a。あるときだけ)。
        for (k, site) in s.overrides.iter_enumerated() {
            let _ = writeln!(o, "  override{} {}", k.as_u32(), override_text(site));
        }
    }
    for (i, s) in d.scopes.iter_enumerated() {
        let name = s.name.map(|n| p.sym(n)).unwrap_or_else(|| "-".into());
        let parent = s
            .parent
            .map(|x| format!("scope{}", x.as_u32()))
            .unwrap_or_else(|| "-".into());
        let _ = writeln!(
            p.out,
            "scope{} spec{} {:?} {name} parent={parent}",
            i.as_u32(),
            s.spec.as_u32(),
            s.kind
        );
    }
    for (i, inst) in d.insts.iter_enumerated() {
        let name = p.sym(inst.hier_name);
        let parent = inst
            .parent
            .map(|x| format!("inst{}", x.as_u32()))
            .unwrap_or_else(|| "-".into());
        let slots: Vec<String> = d.inst_slots[inst.slots.start as usize..inst.slots.end as usize]
            .iter()
            .map(|e| format!("sig{}", e.sig.as_u32()))
            .collect();
        let refs: Vec<String> = d.inst_refs[inst.refs.start as usize..inst.refs.end as usize]
            .iter()
            .map(|r| format!("inst{}", r.as_u32()))
            .collect();
        // 部分選択の駆動の位置のビット (あるときだけ。M2-T14a-slot)。
        let drives = match d.nets.drives.of(i) {
            [] => String::new(),
            v => format!(" drives={v:?}"),
        };
        let _ = writeln!(
            p.out,
            "inst{} {name} spec{} parent={parent} slots=[{}] refs=[{}]{drives}",
            i.as_u32(),
            inst.spec.as_u32(),
            slots.join(", "),
            refs.join(", ")
        );
    }
    for (i, s) in d.signals.iter_enumerated() {
        let name = p.sym(s.name);
        let arr = match &s.storage.array {
            Some(a) => {
                let dims: Vec<String> = a.dims.iter().map(|(l, r)| format!("[{l}:{r}]")).collect();
                format!(" array{}", dims.join(""))
            }
            None => String::new(),
        };
        // 宣言の情報と別名は、あるときだけ (M1-T24)。
        let mut extra = String::new();
        if let Some(dc) = &s.decl {
            extra.push_str(&format!(" decl={}", decl_text(dc)));
        }
        for a in &s.aliases {
            extra.push_str(&format!(" alias=inst{}.{}", a.inst.as_u32(), p.sym(a.name)));
            if let Some(dc) = &a.decl {
                extra.push_str(&format!(":{}", decl_text(dc)));
            }
        }
        // 書き込みの扱いとネットの情報 (M2-T3a。既定でないときだけ。M1 の表示を変えない)。
        match s.store {
            StoreKind::Plain => {}
            StoreKind::DriverSlot(k) => extra.push_str(&format!(" store=slot{}", k.as_u32())),
            StoreKind::Unit => extra.push_str(" store=unit"),
            StoreKind::Overridable => extra.push_str(" store=overridable"),
        }
        if let Some(n) = &s.net {
            extra.push_str(&format!(" net={}", n.kind.keyword()));
            if n.segs.start != n.segs.end {
                extra.push_str(&format!(" segs={}..{}", n.segs.start, n.segs.end));
            }
        }
        let _ = writeln!(
            p.out,
            "sig{} {name} {:?} {}{arr} @{} inst{}{extra}",
            i.as_u32(),
            s.kind,
            s.ty,
            s.storage.off.0,
            s.inst.as_u32()
        );
    }
    for (c, e) in d.consts.iter() {
        let _ = writeln!(p.out, "c{} {} = {}", c.as_u32(), e.ty, const_text(d, c));
    }
    for (i, f) in d.formats.iter_enumerated() {
        let _ = writeln!(p.out, "fmt{} {}", i.as_u32(), format_text(f));
    }
    for (i, s) in d.sens.iter_enumerated() {
        let items: Vec<String> = s
            .items
            .iter()
            .map(|it| format!("{:?} s{}", it.edge, it.slot.as_u32()))
            .collect();
        let _ = writeln!(p.out, "sens{} [{}]", i.as_u32(), items.join(", "));
    }
    for a in &d.init {
        let _ = match a {
            InitAction::Fill { sig, value } => {
                writeln!(p.out, "init fill sig{} {value:?}", sig.as_u32())
            }
            InitAction::Const { sig, elem, value } => writeln!(
                p.out,
                "init const sig{}{} = c{}",
                sig.as_u32(),
                elem.map(|e| format!("[#{e}]")).unwrap_or_default(),
                value.as_u32()
            ),
            InitAction::Run { func, inst } => {
                writeln!(
                    p.out,
                    "init run func{} inst{}",
                    func.as_u32(),
                    inst.as_u32()
                )
            }
        };
    }
    if !d.nets.is_empty() {
        print_nets(&mut p.out, d);
    }
    for (i, pi) in d.proc_insts.iter_enumerated() {
        let _ = writeln!(
            p.out,
            "procinst{} = proc{} inst{}",
            i.as_u32(),
            pi.proc.as_u32(),
            pi.inst.as_u32()
        );
    }
    // 静的な感度のうち、ビットの範囲だけを読むもの (全体を読むものは感度リストから分かる)。
    for (sig, info) in d.signals.iter_enumerated() {
        for (r, pi) in d.static_sens.parts(sig).iter() {
            let elem = info.storage.array.as_ref().map(|_| r.start >> 32);
            let lo = r.start as u32;
            let _ = writeln!(
                p.out,
                "static_sens sig{}{}[{lo} +: {}] procinst{}",
                sig.as_u32(),
                elem_text(elem),
                r.end - r.start,
                pi.as_u32()
            );
        }
    }
    for (i, proc_) in d.procs.iter_enumerated() {
        print_proc(&mut p, i.as_u32(), proc_);
    }
    for (i, f) in d.funcs.iter_enumerated() {
        print_func(&mut p, i.as_u32(), f);
    }
    p.out
}

fn const_text(d: &MirDesign, c: crate::ids::ConstRef) -> String {
    if let Some(v) = d.consts.real(c) {
        return format!("{v:?}");
    }
    if let Some(l) = d.consts.logic(c) {
        return format!("'b{}", l.to_bits_string());
    }
    if let Some(b) = d.consts.bits(c) {
        return format!("'b{}", b.to_bits_string());
    }
    "-".into()
}

/// 書式を表示する (`"a=" %d(arg0) arg1` の形)。
pub fn format_text(f: &FormatSpec) -> String {
    let mut parts = Vec::new();
    for it in &f.items {
        parts.push(match it {
            FmtItem::Text { start, len } => {
                format!("\"{}\"", f.text_of(*start, *len).escape_ascii())
            }
            FmtItem::Conv { spec, arg } => {
                let mut s = String::from("%");
                if spec.left {
                    s.push('-');
                }
                if spec.zero_pad {
                    s.push('0');
                }
                if let Some(w) = spec.width {
                    let _ = write!(s, "{w}");
                }
                if let Some(pr) = spec.precision {
                    let _ = write!(s, ".{pr}");
                }
                s.push(spec.conv.letter());
                if let Some(a) = arg {
                    let _ = write!(s, "(arg{a})");
                }
                s
            }
            FmtItem::Arg { arg } => format!("arg{arg}"),
            FmtItem::Empty { arg } => format!("empty{arg}"),
        });
    }
    format!("radix={:?} [{}]", f.default_radix, parts.join(" "))
}

fn print_proc(p: &mut P<'_>, i: u32, proc_: &Proc) {
    let kind = match proc_.kind {
        ProcKind::Initial => "initial".to_string(),
        ProcKind::Always => "always".to_string(),
        ProcKind::ContAssign { sens } => format!("assign sens{}", sens.as_u32()),
        ProcKind::PortConn { sens } => format!("portconn sens{}", sens.as_u32()),
        ProcKind::ForkChild { parent } => format!("forkchild parent={}", code_text(parent)),
        ProcKind::Override { site } => format!("override site{}", site.as_u32()),
    };
    let _ = writeln!(
        p.out,
        "proc{i} {kind} spec{} scope{}",
        proc_.spec.as_u32(),
        proc_.scope.as_u32()
    );
    print_body(p, &proc_.body);
}

fn print_func(p: &mut P<'_>, i: u32, f: &Func) {
    let kind = match &f.kind {
        FuncKind::Function => "function".to_string(),
        FuncKind::Task => "task".to_string(),
        FuncKind::SysArgs { sys, fmt, args } => {
            let a: Vec<String> = args
                .iter()
                .map(|s| match *s {
                    SysArgSlot::Val { temp, compare, .. } => {
                        format!("t{}{}", temp.as_u32(), if compare { "" } else { " nocmp" })
                    }
                    SysArgSlot::Str(r) => str_text(&f.body, r),
                    SysArgSlot::Scope(sc) => scope_ref_text(sc),
                    SysArgSlot::Empty => "<empty>".into(),
                    SysArgSlot::StrengthOf { place } => {
                        format!("strength {}", sig_text(&f.body, &place))
                    }
                })
                .collect();
            format!(
                "sysargs {} fmt={} [{}]",
                sys.name(),
                fmt.map(|x| format!("fmt{}", x.as_u32()))
                    .unwrap_or_else(|| "-".into()),
                a.join(", ")
            )
        }
    };
    let _ = writeln!(
        p.out,
        "func{i} {kind} {:?} spec{} scope{}",
        f.lifetime,
        f.spec.as_u32(),
        f.scope.as_u32()
    );
    for (k, prm) in f.params.iter().enumerate() {
        let name = p.sym(prm.name);
        let _ = writeln!(
            p.out,
            "  param{k} {:?} {name}: {} {:?}",
            prm.dir, prm.ty, prm.place
        );
    }
    if let Some((t, place)) = f.ret {
        let _ = writeln!(p.out, "  ret: {t} {place:?}");
    }
    print_body(p, &f.body);
}

fn code_text(c: crate::ir::CodeRef) -> String {
    match c {
        crate::ir::CodeRef::Proc(x) => format!("proc{}", x.as_u32()),
        crate::ir::CodeRef::Func(x) => format!("func{}", x.as_u32()),
    }
}

/// 本体を表示する (字下げ 2)。
fn print_body(p: &mut P<'_>, b: &Body) {
    let _ = writeln!(
        p.out,
        "  frame words={} class={} entry=bb{}",
        b.frame.words,
        b.frame.class,
        b.entry.as_u32()
    );
    for (t, ti) in b.temps.iter_enumerated() {
        let _ = writeln!(p.out, "  t{}: {} @{}", t.as_u32(), ti.ty, ti.off);
    }
    for (a, ai) in b.autos.iter_enumerated() {
        let name = ai.name.map(|n| p.sym(n)).unwrap_or_else(|| "-".into());
        let _ = writeln!(p.out, "  a{} {name}: {} @{}", a.as_u32(), ai.ty, ai.off);
    }
    for (bid, blk) in b.blocks.iter_enumerated() {
        let _ = writeln!(p.out, "  bb{}:", bid.as_u32());
        for inst in &blk.insts {
            let _ = writeln!(p.out, "    {}", inst_text(b, inst));
        }
        let _ = writeln!(p.out, "    {}", term_text(b, &blk.term));
    }
}

fn sel_text(b: &Body, s: &Sel) -> String {
    let mut out = String::new();
    if let Some(r) = s.elem {
        let idx: Vec<String> = match r.get(&b.args) {
            Some(ops) => ops.iter().map(|o| operand_text(b, o)).collect(),
            None => vec!["<bad range>".into()],
        };
        let _ = write!(out, "[{}]", idx.join("]["));
    }
    match s.bits {
        BitSel::All => {}
        BitSel::Const { lo, width } => {
            let _ = write!(out, "[{lo} +: {width}]");
        }
        BitSel::Dyn { lo, width } => {
            let _ = write!(out, "[t{} +: {width}]", lo.as_u32());
        }
    }
    out
}

fn sig_text(b: &Body, s: &SigPlace) -> String {
    format!("s{}{}", s.slot.as_u32(), sel_text(b, &s.sel))
}

fn auto_text(b: &Body, a: &AutoPlace) -> String {
    if a.up == 0 {
        format!("a{}{}", a.id.as_u32(), sel_text(b, &a.sel))
    } else {
        format!("a{}^{}{}", a.id.as_u32(), a.up, sel_text(b, &a.sel))
    }
}

fn operand_text(b: &Body, o: &Operand) -> String {
    match o {
        Operand::Const(c) => format!("c{}", c.as_u32()),
        Operand::Sig(s) => sig_text(b, s),
        Operand::Temp(t) => format!("t{}", t.as_u32()),
        Operand::Auto(a) => auto_text(b, a),
    }
}

fn place_text(b: &Body, p: &Place) -> String {
    match p {
        Place::Sig(s) => sig_text(b, s),
        Place::Temp(t) => format!("t{}", t.as_u32()),
        Place::Auto(a) => auto_text(b, a),
    }
}

fn ops_text(b: &Body, ops: &[Operand]) -> String {
    ops.iter()
        .map(|o| operand_text(b, o))
        .collect::<Vec<_>>()
        .join(", ")
}

fn range_text(b: &Body, r: crate::ir::ArgRange) -> String {
    match r.get(&b.args) {
        Some(ops) => ops_text(b, ops),
        None => "<bad range>".into(),
    }
}

/// 宣言の情報 (`reg[7:0]`、範囲が無ければ `reg`)。
fn decl_text(dc: &crate::ir::VarDecl) -> String {
    match dc.range {
        Some((m, l)) => format!("{}[{m}:{l}]", dc.var_type.name()),
        None => dc.var_type.name().to_string(),
    }
}

/// 文字列リテラル (`"..."`。表示できない文字は `\xhh`)。
fn str_text(b: &Body, r: StrRange) -> String {
    match r.get(&b.strs) {
        Some(bytes) => format!("\"{}\"", bytes.escape_ascii()),
        None => "<bad string>".into(),
    }
}

/// インスタンスの参照の前置き (`Same` は空、`Hier(r)` は `r<番号>.`)。
fn target_prefix(t: InstTarget) -> String {
    match t {
        InstTarget::Same => String::new(),
        InstTarget::Hier(r) => format!("r{}.", r.as_u32()),
    }
}

/// スコープの引数 (`scope<番号>`、他のインスタンスなら `r<番号>.scope<番号>`)。
fn scope_ref_text(r: ScopeRef) -> String {
    format!("{}scope{}", target_prefix(r.inst), r.scope.as_u32())
}

fn sys_arg_text(b: &Body, a: &SysArg) -> String {
    match a {
        SysArg::Val(o) => operand_text(b, o),
        SysArg::Str(r) => str_text(b, *r),
        SysArg::Scope(sc) => scope_ref_text(*sc),
        SysArg::Sig(r) => format!("sig {}s{}", target_prefix(r.inst), r.slot.as_u32()),
        SysArg::Empty => "<empty>".into(),
        SysArg::Out(p) => format!("out {}", place_text(b, p)),
        SysArg::Mem(s) => format!("mem s{}", s.as_u32()),
        SysArg::StrengthOf { place } => format!("strength {}", sig_text(b, place)),
    }
}

fn sys_range_text(b: &Body, r: SysArgRange) -> String {
    match r.get(&b.sys_args) {
        Some(args) => args
            .iter()
            .map(|a| sys_arg_text(b, a))
            .collect::<Vec<_>>()
            .join(", "),
        None => "<bad range>".into(),
    }
}

fn small_text(b: &Body, a: &SmallArgs) -> String {
    match a.get(&b.args) {
        Some(ops) => ops_text(b, ops),
        None => "<bad range>".into(),
    }
}

/// 命令 1 個のテキスト。
pub fn inst_text(b: &Body, inst: &Inst) -> String {
    match inst {
        Inst::Op { dst, op, args, ty } => format!(
            "{} = {} {ty} {}",
            place_text(b, dst),
            op_name(op),
            small_text(b, args)
        ),
        Inst::Store { dst, src, driver } => format!(
            "store {} <- {}{}",
            sig_text(b, dst),
            operand_text(b, src),
            driver
                .map(|x| format!(" driver{}", x.as_u32()))
                .unwrap_or_default()
        ),
        Inst::ScheduleNba { dst, src, delay } => format!(
            "nba {} <- {}{}",
            sig_text(b, dst),
            operand_text(b, src),
            delay
                .map(|d| format!(" #{}", operand_text(b, &d)))
                .unwrap_or_default()
        ),
        Inst::Trigger { ev } => format!("trigger s{}", ev.as_u32()),
        Inst::SysTask { id, fmt, args } => format!(
            "systask {}{} ({})",
            id.name(),
            fmt.map(|f| format!(" fmt{}", f.as_u32()))
                .unwrap_or_default(),
            sys_range_text(b, *args)
        ),
        Inst::SysFunc { id, dst, args } => format!(
            "{} = sysfunc {} ({})",
            place_text(b, dst),
            id.name(),
            sys_range_text(b, *args)
        ),
        Inst::Strobe { func } => format!("strobe func{}", func.as_u32()),
        Inst::Monitor { func } => format!("monitor func{}", func.as_u32()),
        Inst::DriveDelayed { dst, src, delay } => format!(
            "drive {} <- {} #({})",
            sig_text(b, dst),
            operand_text(b, src),
            delay_ops_text(b, delay)
        ),
        Inst::DrivePart {
            slot,
            pos,
            width,
            src,
            delay,
        } => format!(
            "drivepart s{}[p{} +: {width}] <- {}{}",
            slot.as_u32(),
            pos.as_u32(),
            operand_text(b, src),
            delay
                .as_ref()
                .map(|d| format!(" #({})", delay_ops_text(b, d)))
                .unwrap_or_default()
        ),
        Inst::Force { site, src } => {
            format!("force site{} <- {}", site.as_u32(), operand_text(b, src))
        }
        Inst::Release { site } => format!("release site{}", site.as_u32()),
        Inst::ProcAssign { site, src } => {
            format!("passign site{} <- {}", site.as_u32(), operand_text(b, src))
        }
        Inst::Deassign { site } => format!("deassign site{}", site.as_u32()),
        Inst::OverrideWrite { site, src } => format!(
            "overridewrite site{} <- {}",
            site.as_u32(),
            operand_text(b, src)
        ),
    }
}

fn op_name(op: &crate::ir::MirOp) -> String {
    // Debug 表示を小文字にしたもの (`Div { signed: true }` → `div{signed:true}`)。決定的。
    let s = format!("{op:?}");
    s.replace(' ', "").to_ascii_lowercase()
}

/// 終端命令のテキスト。
pub fn term_text(b: &Body, t: &Terminator) -> String {
    match t {
        Terminator::Jump(x) => format!("jump bb{}", x.as_u32()),
        Terminator::Branch {
            cond,
            then_,
            else_,
            unknown,
        } => format!(
            "br {} ? bb{} : bb{}{}",
            operand_text(b, cond),
            then_.as_u32(),
            else_.as_u32(),
            unknown
                .map(|u| format!(" x:bb{}", u.as_u32()))
                .unwrap_or_default()
        ),
        Terminator::Switch {
            kind,
            sel,
            arms,
            default,
        } => {
            let arms: Vec<String> = arms
                .iter()
                .map(|(items, bb)| format!("{} => bb{}", ops_text(b, items), bb.as_u32()))
                .collect();
            format!(
                "switch {kind:?} {} [{}] default bb{}",
                operand_text(b, sel),
                arms.join("; "),
                default.as_u32()
            )
        }
        Terminator::Call {
            func,
            target,
            args,
            ret,
            outs,
            next,
        } => {
            let tgt = match target {
                CallTarget::Same => String::new(),
                CallTarget::Hier(r) => format!(" @r{}", r.as_u32()),
            };
            let ret = ret
                .map(|p| format!("{} = ", place_text(b, &p)))
                .unwrap_or_default();
            let outs: Vec<String> = outs
                .iter()
                .map(|(k, p)| format!("{k}->{}", place_text(b, p)))
                .collect();
            format!(
                "{ret}call func{}{tgt} ({}) outs [{}] next bb{}",
                func.as_u32(),
                range_text(b, *args),
                outs.join(", "),
                next.as_u32()
            )
        }
        Terminator::Return => "return".into(),
        Terminator::Delay { amount, resume } => {
            format!(
                "delay {} resume bb{}",
                operand_text(b, amount),
                resume.as_u32()
            )
        }
        Terminator::WaitEvent { sens, resume } => {
            format!("wait sens{} resume bb{}", sens.as_u32(), resume.as_u32())
        }
        Terminator::WaitStatic => "waitstatic".into(),
        Terminator::Fork { children, join } => {
            let c: Vec<String> = children
                .iter()
                .map(|x| format!("proc{}", x.as_u32()))
                .collect();
            format!("fork [{}] join bb{}", c.join(", "), join.as_u32())
        }
        Terminator::Halt => "halt".into(),
    }
}

/// `DriveDelayed` の遅延 (`[rise, fall, turnoff]`。`None` は `-`、末尾の `-` は省く)。
fn delay_ops_text(b: &Body, d: &[Option<Operand>; 3]) -> String {
    let mut v: Vec<String> = d
        .iter()
        .map(|o| o.map(|o| operand_text(b, &o)).unwrap_or_else(|| "-".into()))
        .collect();
    while v.len() > 1 && v.last().is_some_and(|x| x == "-") {
        v.pop();
    }
    v.join(", ")
}

/// 遅延の定数 (`#(rise, fall[, turnoff])`)。
fn delay_text(d: &DelaySpec) -> String {
    match d.turnoff {
        Some(t) => format!("#({}, {}, {t})", d.rise, d.fall),
        None => format!("#({}, {})", d.rise, d.fall),
    }
}

/// 駆動強度 (`(St0,Pu1)`)。
fn strength_text(s: DriveStrength) -> String {
    format!("({}0,{}1)", s.s0.abbrev(), s.s1.abbrev())
}

/// 感度の表 (読むビット 1 つにつき 1 行: `gate_sens sig12[#2][1] [gate0, gate1]`)。
fn sens<V: Copy + Ord + Idx>(
    o: &mut String,
    d: &MirDesign,
    name: &str,
    t: &BitSensTable<V>,
    item: &str,
) {
    for (sig, info) in d.signals.iter_enumerated() {
        let l = t.get(sig);
        let l: Vec<_> = l.at.iter().zip(l.items).collect();
        for g in l.chunk_by(|a, b| a.0 == b.0) {
            let pos = *g[0].0;
            let elem = info.storage.array.as_ref().map(|_| pos >> 32);
            let bit = pos as u32;
            let items: Vec<String> = g.iter().map(|x| format!("{item}{}", x.1.index())).collect();
            let _ = writeln!(
                o,
                "{name} sig{}{}[{bit}] [{}]",
                sig.as_u32(),
                elem_text(elem),
                items.join(", ")
            );
        }
    }
}

fn elem_text(e: Option<u64>) -> String {
    e.map(|e| format!("[#{e}]")).unwrap_or_default()
}

/// 上書きの位置 1 個 (`Force targets=[s0, s1[0 +: 4]] body=proc3 sens=sens2`)。
fn override_text(site: &OverrideSite) -> String {
    let targets: Vec<String> = site
        .targets
        .iter()
        .map(|t| {
            let mut out = format!("s{}", t.slot.as_u32());
            if let Some(r) = t.sel.elem {
                let idx: Vec<String> = match r.get(&site.args) {
                    Some(ops) => ops
                        .iter()
                        .map(|o| match o {
                            Operand::Const(c) => format!("c{}", c.as_u32()),
                            _ => "<non-const>".into(),
                        })
                        .collect(),
                    None => vec!["<bad range>".into()],
                };
                let _ = write!(out, "[{}]", idx.join("]["));
            }
            match t.sel.bits {
                BitSel::All => {}
                BitSel::Const { lo, width } => {
                    let _ = write!(out, "[{lo} +: {width}]");
                }
                BitSel::Dyn { lo, width } => {
                    let _ = write!(out, "[t{} +: {width}]", lo.as_u32());
                }
            }
            out
        })
        .collect();
    format!(
        "{:?} targets=[{}] body={} sens={}",
        site.kind,
        targets.join(", "),
        site.body
            .map(|p| format!("proc{}", p.as_u32()))
            .unwrap_or_else(|| "-".into()),
        site.sens
            .map(|x| format!("sens{}", x.as_u32()))
            .unwrap_or_else(|| "-".into())
    )
}

/// ネットの表 (M2-T3a)。単位・枠・信号の範囲・ゲート・網・感度の表の順。
fn print_nets(o: &mut String, d: &MirDesign) {
    let n: &NetTable = &d.nets;
    for (u, unit) in n.units.iter_enumerated() {
        let mode = match unit.mode {
            ResMode::Res4 { s } => format!("res4({})", s.abbrev()),
            ResMode::Strength => "strength".into(),
        };
        let members: Vec<String> = n
            .members
            .get(unit.members.start as usize..unit.members.end as usize)
            .map(|ms| {
                ms.iter()
                    .map(|m| format!("sig{}{}@{}", m.sig.as_u32(), elem_text(m.elem), m.bit_lo))
                    .collect()
            })
            .unwrap_or_else(|| vec!["<bad range>".into()]);
        let taps: Vec<String> = n
            .taps
            .get(unit.taps.start as usize..unit.taps.end as usize)
            .map(|ts| {
                ts.iter()
                    .map(|t| {
                        let mut s = format!("slot{}@{}", t.slot.as_u32(), t.slot_bit_lo);
                        // 単位の一部のビットだけのタップ。
                        if (t.unit_bit_lo, t.width) != (0, unit.width) {
                            let _ = write!(s, "->[{} +: {}]", t.unit_bit_lo, t.width);
                        }
                        s
                    })
                    .collect()
            })
            .unwrap_or_else(|| vec!["<bad range>".into()]);
        let mut extra = String::new();
        if let Some(off) = unit.strength_off {
            let _ = write!(extra, " splane=@{}", off.0);
        }
        if let Some(dl) = &unit.delay {
            let _ = write!(extra, " delay={}", delay_text(dl));
        }
        if let Some(dc) = unit.decay {
            let _ = write!(extra, " decay={dc}");
        }
        if let Some(c) = unit.comp {
            let _ = write!(extra, " comp{}", c.as_u32());
        }
        let _ = writeln!(
            o,
            "unit{} {} {mode} width={} members=[{}] taps=[{}]{extra}",
            u.as_u32(),
            unit.kind.name(),
            unit.width,
            members.join(", "),
            taps.join(", ")
        );
    }
    for (k, sl) in n.slots.iter_enumerated() {
        let fmt = match sl.format {
            SlotFormat::Value4 => "value4",
            SlotFormat::Strength => "strength",
        };
        // 対象の一部のビットだけの枠。
        let width = |s| d.signals.get(s).and_then(|s| s.ty.width());
        let part = match (width(sl.sig), width(sl.target)) {
            (Some(w), t) if t != Some(w) => format!("[{} +: {w}]", sl.bit_lo),
            _ => String::new(),
        };
        let mut extra = String::new();
        if let Some(off) = sl.strength_off {
            let _ = write!(extra, " splane=@{}", off.0);
        }
        if let Some(dr) = sl.driver {
            let _ = write!(extra, " driver{}", dr.as_u32());
        }
        if let Some(c) = sl.constant {
            let _ = write!(extra, " const=c{}", c.as_u32());
        }
        let _ = writeln!(
            o,
            "slot{} sig{} -> sig{}{}{part} {fmt} {}{extra}",
            k.as_u32(),
            sl.sig.as_u32(),
            sl.target.as_u32(),
            elem_text(sl.elem),
            strength_text(sl.strength)
        );
    }
    for (sid, s) in d.signals.iter_enumerated() {
        let Some(net) = &s.net else { continue };
        for g in n.segs_of(&net.segs) {
            let _ = writeln!(
                o,
                "seg sig{}{} [{} +: {}] = unit{}[{} +: {}]",
                sid.as_u32(),
                elem_text(g.elem),
                g.sig_bit_lo,
                g.width,
                g.unit.as_u32(),
                g.unit_bit_lo,
                g.width
            );
        }
    }
    for (g, gi) in n.gates.iter_enumerated() {
        let pins: Vec<String> = n
            .gate_pins
            .get(gi.pins.start as usize..gi.pins.end as usize)
            .map(|ps| {
                ps.iter()
                    .map(|pin| {
                        let mut t = format!(
                            "sig{}{}[{}]",
                            pin.sig.as_u32(),
                            elem_text(pin.elem),
                            pin.bit
                        );
                        match pin.out {
                            None => {}
                            Some(GateOut::Direct) => t.push_str(" out=direct"),
                            Some(GateOut::Slot(k)) => {
                                let _ = write!(t, " out=slot{}", k.as_u32());
                            }
                        }
                        if pin.reads_strength {
                            t.push_str(" strength");
                        }
                        t
                    })
                    .collect()
            })
            .unwrap_or_else(|| vec!["<bad range>".into()]);
        let _ = writeln!(
            o,
            "gate{} {} {}{} inst{} pins=[{}]",
            g.as_u32(),
            gi.kind.name(),
            strength_text(gi.strength),
            gi.delay
                .map(|dl| format!(" {}", delay_text(&dl)))
                .unwrap_or_default(),
            gi.inst.as_u32(),
            pins.join(", ")
        );
    }
    let term = |t: SwitchTerm| match t {
        SwitchTerm::Node(i) => format!("n{i}"),
        SwitchTerm::Rail { unit, bit } => format!("rail(unit{}.{bit})", unit.as_u32()),
    };
    for (c, comp) in n.comps.iter_enumerated() {
        let nodes: Vec<String> = n
            .comp_nodes
            .get(comp.nodes.start as usize..comp.nodes.end as usize)
            .map(|ns| {
                ns.iter()
                    .map(|x| format!("unit{}.{}", x.unit.as_u32(), x.bit))
                    .collect()
            })
            .unwrap_or_else(|| vec!["<bad range>".into()]);
        let sws: Vec<String> = n
            .switches
            .get(comp.switches.start as usize..comp.switches.end as usize)
            .map(|ss| {
                ss.iter()
                    .map(|w| {
                        let ctl = w
                            .ctl
                            .map(|c| {
                                format!(
                                    " ctl=sig{}{}[{}]",
                                    c.sig.as_u32(),
                                    elem_text(c.elem),
                                    c.bit
                                )
                            })
                            .unwrap_or_default();
                        format!(
                            "{} {} {}{ctl} inst{}",
                            w.kind.name(),
                            term(w.a),
                            term(w.b),
                            w.inst.as_u32()
                        )
                    })
                    .collect()
            })
            .unwrap_or_else(|| vec!["<bad range>".into()]);
        let _ = writeln!(
            o,
            "comp{} nodes=[{}] switches=[{}]",
            c.as_u32(),
            nodes.join(", "),
            sws.join("; ")
        );
    }
    sens(o, d, "gate_sens", &n.gate_sens, "gate");
    sens(o, d, "gate_strength_sens", &n.gate_strength_sens, "gate");
    sens(o, d, "comp_sens", &n.comp_sens, "comp");
}
