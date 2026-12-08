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

use svsim_common::{Interner, Symbol};

use crate::fmt::{FmtItem, FormatSpec};
use crate::ir::{
    AutoPlace, BitSel, Body, CallTarget, Func, FuncKind, InitAction, Inst, InstTarget, MirDesign,
    Operand, Place, Proc, ProcKind, ScopeRef, Sel, SigPlace, SmallArgs, StrRange, SysArg,
    SysArgRange, SysArgSlot, Terminator,
};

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
        let _ = writeln!(
            p.out,
            "inst{} {name} spec{} parent={parent} slots=[{}] refs=[{}]",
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
    for (i, pi) in d.proc_insts.iter_enumerated() {
        let _ = writeln!(
            p.out,
            "procinst{} = proc{} inst{}",
            i.as_u32(),
            pi.proc.as_u32(),
            pi.inst.as_u32()
        );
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
