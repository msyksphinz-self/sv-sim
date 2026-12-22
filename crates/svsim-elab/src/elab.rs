//! エラボの本体: 段階 1 (インスタンス木とパラメータ) と段階 2 (全特殊化の型検査)。plan.md §4.5。

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use svsim_common::diag::{DiagSink, Diagnostic, Label};
use svsim_common::intern::{Interner, Symbol};
use svsim_common::source::Span;
use svsim_common::{Idx, IndexVec};
use svsim_logic::LogicVec;
use svsim_mir::{InstId, TimeExp, VType};
use svsim_sema::codes as sm;
use svsim_sema::consteval::{ConstError, ConstValue, eval_const};
use svsim_sema::hir::{
    BaseType, Conns, DeclId, DeclKind, ExprId, ExprKind, HierPath, Hir, InstanceDef, ModuleDef,
    ModuleId, PortDir, StmtKind, SubrId, SubrKind,
};
use svsim_sema::typeck::{
    Ctx, HierTypes, NoHier, SubrSig, TyCx, typeck_expr, typeck_lvalue, typeck_module,
    typeck_port_conn,
};
use svsim_sema::types::DeclType;

use crate::codes;
use crate::diags::Diags;
use crate::modres::{ModuleResolver, resolve_modules};
use crate::walk::{ModInfo, analyze};
use crate::{
    ChildSpec, DEFAULT_TIMESCALE, ElabDesign, ElabOptions, HierTarget, Instance, PortConn,
    PortInfo, SiteKey, SiteKind, SpecId, Specialization, TypedModule,
};

/// HIR をエラボする (plan.md §4.5)。`-y`/`-v` のフックは使わない ([`elaborate_with`] を参照)。
///
/// エラボの中でエラーの診断を出したら `None` (警告だけなら `Some`)。`interner` は HIR を作ったもの。
pub fn elaborate(
    hir: Arc<Hir>,
    interner: &Interner,
    opts: &ElabOptions,
    diags: &mut DiagSink,
) -> Option<ElabDesign> {
    let library = vec![false; hir.modules.len()];
    run(hir, library, interner, opts, diags, 0)
}

/// HIR に無いモジュールを `resolver` (`-y`/`-v`) で探して足してから ([`resolve_modules`]) エラボする。
/// フックで読んだファイルの診断とインスタンスの形の検査 (`SM0011`) のエラーがあっても `None`。
pub fn elaborate_with(
    mut hir: Hir,
    interner: &mut Interner,
    opts: &ElabOptions,
    resolver: &mut dyn ModuleResolver,
    diags: &mut DiagSink,
) -> Option<ElabDesign> {
    let before = diags.error_count();
    let library = resolve_modules(&mut hir, interner, &opts.tops, resolver, diags);
    let prepass_errors = diags.error_count() - before;
    run(
        Arc::new(hir),
        library,
        interner,
        opts,
        diags,
        prepass_errors,
    )
}

fn run(
    hir: Arc<Hir>,
    library: Vec<bool>,
    interner: &Interner,
    opts: &ElabOptions,
    diags: &mut DiagSink,
    prepass_errors: usize,
) -> Option<ElabDesign> {
    let mut e = Elab {
        hir: &hir,
        interner,
        opts,
        library,
        diags: Diags::new(diags),
        specs: IndexVec::new(),
        spec_keys: HashMap::new(),
        insts: IndexVec::new(),
        mods: vec![None; hir.modules.len()],
        tops: Vec::new(),
    };
    let tops = e.stage1();
    e.tops = tops.clone();
    if e.insts.is_empty() {
        return None;
    }
    e.stage2();
    let drivers = e.build_drivers();
    let time_precision = e.timescales();
    if e.diags.errors() > 0 || prepass_errors > 0 {
        return None;
    }
    let Elab {
        specs, insts, mods, ..
    } = e;
    let specs: IndexVec<SpecId, Specialization> = IndexVec::from_raw(
        specs
            .into_iter()
            .map(|s| {
                let info = mods[s.module.index()].clone().unwrap_or_default();
                Specialization {
                    module: s.module,
                    overrides: s.overrides,
                    params: s.params,
                    typed: s.typed.unwrap_or_default(),
                    ports: s.ports,
                    children: s
                        .children
                        .unwrap_or_default()
                        .into_iter()
                        .flatten()
                        .collect(),
                    hier_sites: info.sites.clone(),
                    site_index: info.site_index.clone(),
                    timescale: s.timescale,
                    has_timescale: s.has_timescale,
                    insts: s.insts,
                }
            })
            .collect(),
    );
    let insts: IndexVec<InstId, Instance> = IndexVec::from_raw(
        insts
            .into_iter()
            .map(|i| Instance {
                name: i.name,
                spec: i.spec,
                parent: i.parent,
                def: i.def,
                children: i.children.into_iter().flatten().collect(),
                hier_refs: i.hier_refs,
                hier_name: i.hier_name,
                span: i.span,
                depth: i.depth,
            })
            .collect(),
    );
    Some(ElabDesign {
        hir: hir.clone(),
        specs,
        insts,
        tops,
        time_precision,
        drivers,
    })
}

// ------------------------------------------------------------------------------------------------
// 作業中の状態
// ------------------------------------------------------------------------------------------------

/// 特殊化の作業中の状態。
pub(crate) struct SpecB {
    pub module: ModuleId,
    pub overrides: Vec<(DeclId, ConstValue)>,
    /// このモジュールの中のパラメータの上書きの式 → 型付けの文脈 (子のパラメータに型があれば
    /// その型への代入、無ければ自己決定。§6.20.2、§10.8)。段階 1 と段階 2 で同じ文脈を使う。
    pub override_ctx: HashMap<ExprId, Ctx>,
    pub params: Vec<(DeclId, ConstValue)>,
    /// 段階 1 で求めた宣言の型 (階層名の型に使う)。
    pub decl_types: IndexVec<DeclId, DeclType>,
    /// 段階 1 で求めた関数・タスクの型。
    pub subr_sigs: IndexVec<SubrId, SubrSig>,
    pub ports: Vec<PortInfo>,
    /// 子 (最初のインスタンスを訪れたときに求める)。
    pub children: Option<Vec<Option<ChildSpec>>>,
    pub insts: Vec<InstId>,
    pub typed: Option<TypedModule>,
    pub timescale: svsim_mir::Timescale,
    pub has_timescale: bool,
}

/// インスタンスの作業中の状態。
pub(crate) struct InstB {
    pub name: Symbol,
    pub spec: SpecId,
    pub parent: Option<InstId>,
    pub def: Option<u32>,
    pub children: Vec<Option<InstId>>,
    pub hier_refs: Vec<HierTarget>,
    pub hier_name: String,
    pub span: Span,
    pub depth: u32,
}

/// 特殊化の共有のキーの値 (`ConstValue` は実数を含むので `Hash` を持たない)。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum KeyVal {
    Int(LogicVec, bool),
    Real(u64),
    Str(Vec<u8>),
}

fn key_val(v: &ConstValue) -> KeyVal {
    match v {
        ConstValue::Int { v, signed } => KeyVal::Int(v.clone(), *signed),
        ConstValue::Real(f) => KeyVal::Real(f.to_bits()),
        ConstValue::Str(s) => KeyVal::Str(s.clone()),
    }
}

pub(crate) struct Elab<'h, 'd> {
    pub hir: &'h Hir,
    pub interner: &'h Interner,
    pub opts: &'h ElabOptions,
    pub library: Vec<bool>,
    pub diags: Diags<'d>,
    pub specs: IndexVec<SpecId, SpecB>,
    spec_keys: HashMap<(ModuleId, Vec<KeyVal>), SpecId>,
    pub insts: IndexVec<InstId, InstB>,
    /// モジュールごとの解析結果 (使われたモジュールだけ)。
    pub mods: Vec<Option<Rc<ModInfo>>>,
    /// トップのインスタンス (段階 1 の後)。
    pub tops: Vec<InstId>,
}

enum Frame {
    Enter {
        spec: SpecId,
        parent: Option<InstId>,
        def: Option<u32>,
        name: Symbol,
        span: Span,
    },
    Exit(ModuleId),
}

/// 段階 2 で型検査に渡す階層名の型 (特殊化の最初のインスタンスから解決したもの)。
struct SpecHier {
    signals: HashMap<Vec<Symbol>, DeclType>,
    subrs: HashMap<Vec<Symbol>, SubrSig>,
}

fn path_key(p: &HierPath) -> Vec<Symbol> {
    p.segs.iter().map(|s| s.name).collect()
}

impl HierTypes for SpecHier {
    fn signal(&self, path: &HierPath) -> Option<DeclType> {
        self.signals.get(&path_key(path)).cloned()
    }
    fn subr(&self, path: &HierPath) -> Option<SubrSig> {
        self.subrs.get(&path_key(path)).cloned()
    }
}

impl<'h> Elab<'h, '_> {
    pub(crate) fn module_of(&self, inst: InstId) -> &'h ModuleDef {
        let hir = self.hir;
        &hir.modules[self.specs[self.insts[inst].spec].module]
    }

    pub(crate) fn name(&self, s: Symbol) -> &'h str {
        self.interner.resolve(s)
    }

    pub(crate) fn mod_info(&mut self, m: ModuleId) -> Rc<ModInfo> {
        if let Some(i) = &self.mods[m.index()] {
            return i.clone();
        }
        let hir = self.hir;
        let i = Rc::new(analyze(&hir.modules[m], self.opts.ty.delays));
        self.mods[m.index()] = Some(i.clone());
        i
    }

    // --------------------------------------------------------------------------------------------
    // 段階 1: トップ、特殊化、インスタンス木
    // --------------------------------------------------------------------------------------------

    /// トップを決めてインスタンス木を作る。トップのインスタンスを返す。
    fn stage1(&mut self) -> Vec<InstId> {
        let hir = self.hir;
        let top_mods = self.find_tops();
        let mut stack: Vec<Frame> = Vec::new();
        for &m in top_mods.iter().rev() {
            let spec = self.make_spec(m, Vec::new());
            stack.push(Frame::Enter {
                spec,
                parent: None,
                def: None,
                name: hir.modules[m].name,
                span: hir.modules[m].span,
            });
        }
        let mut on_path = vec![0u32; hir.modules.len()];
        let mut tops = Vec::new();
        let mut out_of_fuel = false;
        while let Some(f) = stack.pop() {
            let (spec, parent, def, name, span) = match f {
                Frame::Exit(m) => {
                    on_path[m.index()] -= 1;
                    continue;
                }
                Frame::Enter {
                    spec,
                    parent,
                    def,
                    name,
                    span,
                } => (spec, parent, def, name, span),
            };
            if self.insts.len() as u64 >= self.opts.fuel {
                if !out_of_fuel {
                    out_of_fuel = true;
                    self.diags.error(
                        codes::EL0003,
                        span,
                        format!(
                            "the number of instances exceeds the limit ({})",
                            self.opts.fuel
                        ),
                    );
                }
                continue;
            }
            let module = self.specs[spec].module;
            let md = &hir.modules[module];
            let (depth, hier_name) = match parent {
                Some(p) => (
                    self.insts[p].depth + 1,
                    format!("{}.{}", self.insts[p].hier_name, self.name(name)),
                ),
                None => (0, self.name(name).to_owned()),
            };
            let id = self.insts.push(InstB {
                name,
                spec,
                parent,
                def,
                children: vec![None; md.instances.len()],
                hier_refs: Vec::new(),
                hier_name,
                span,
                depth,
            });
            if let (Some(p), Some(k)) = (parent, def) {
                self.insts[p].children[k as usize] = Some(id);
            } else {
                tops.push(id);
            }
            self.specs[spec].insts.push(id);
            on_path[module.index()] += 1;
            stack.push(Frame::Exit(module));
            self.ensure_children(spec);
            // 子は逆順に積む (前順で出現順になる)。表を複製せず添字で引く。
            for k in (0..md.instances.len()).rev() {
                let Some(cs) = self.specs[spec]
                    .children
                    .as_ref()
                    .and_then(|v| v[k].as_ref())
                    .map(|c| c.spec)
                else {
                    continue;
                };
                let d = &md.instances[k];
                let cm = self.specs[cs].module;
                if on_path[cm.index()] > 0 {
                    let n = self.name(d.module);
                    self.diags.error(
                        codes::EL0002,
                        d.span,
                        format!("recursive instantiation of module `{n}` (§23.3)"),
                    );
                    continue;
                }
                stack.push(Frame::Enter {
                    spec: cs,
                    parent: Some(id),
                    def: Some(k as u32),
                    name: d.name.unwrap_or(d.module),
                    span: d.span,
                });
            }
        }
        tops
    }

    /// トップのモジュール (§23.3.1)。
    fn find_tops(&mut self) -> Vec<ModuleId> {
        let hir = self.hir;
        let mut tops: Vec<ModuleId> = Vec::new();
        if !self.opts.tops.is_empty() {
            for t in &self.opts.tops {
                let m = self.interner.get(t).and_then(|s| hir.module_by_name(s));
                match m {
                    Some(m) => {
                        if !tops.contains(&m) {
                            tops.push(m);
                        }
                    }
                    None => self.diags.emit(
                        Diagnostic::error(format!("top module `{t}` is not found (§23.3.1)"))
                            .with_code(codes::EL0004),
                    ),
                }
            }
            return tops;
        }
        let n = hir.modules.len();
        // 数えるインスタンス化は、ライブラリでないモジュールと、そこから辿れるライブラリの
        // モジュールの中のものだけ (`-v` のファイルの使われないモジュールは数えない)。
        let mut used: Vec<bool> = (0..n).map(|i| !self.library[i]).collect();
        let mut work: Vec<ModuleId> = hir.modules.indices().filter(|m| used[m.index()]).collect();
        while let Some(m) = work.pop() {
            for i in &hir.modules[m].instances {
                if let Some(c) = hir.module_by_name(i.module)
                    && !used[c.index()]
                {
                    used[c.index()] = true;
                    work.push(c);
                }
            }
        }
        // 自分自身のインスタンス (`module m; m u(); endmodule`) は数えない (トップにして、再帰を
        // EL0002 で報告するため)。`by[c]` は c を最初にインスタンス化した (モジュール, 添字)。
        let mut by: Vec<Option<(ModuleId, usize)>> = vec![None; n];
        for (mid, m) in hir.modules.iter_enumerated() {
            if !used[mid.index()] {
                continue;
            }
            for (k, i) in m.instances.iter().enumerate() {
                if let Some(c) = hir.module_by_name(i.module)
                    && c != mid
                    && by[c.index()].is_none()
                {
                    by[c.index()] = Some((mid, k));
                }
            }
        }
        for (id, _) in hir.modules.iter_enumerated() {
            if by[id.index()].is_none() && !self.library[id.index()] {
                tops.push(id);
            }
        }
        tops.sort_by(|a, b| {
            self.name(hir.modules[*a].name)
                .as_bytes()
                .cmp(self.name(hir.modules[*b].name).as_bytes())
        });
        if tops.is_empty() {
            if self.report_instantiation_cycle(&by) {
                return tops;
            }
            let msg = if hir.modules.is_empty() {
                "the design has no module"
            } else {
                "no top-level module: every module is instantiated by another module (§23.3.1)"
            };
            self.diags
                .emit(Diagnostic::error(msg).with_code(codes::EL0005));
        }
        tops
    }

    /// トップが 1 つも無く、ライブラリでないモジュールがあるとき、インスタンス化の閉路
    /// (相互再帰 `a` → `b` → `a`) を探して `EL0002` にする。どのモジュールもインスタンス化されて
    /// いるので、「自分をインスタンス化したモジュール」を辿れば必ず閉路に入る。報告したら `true`。
    fn report_instantiation_cycle(&mut self, by: &[Option<(ModuleId, usize)>]) -> bool {
        let hir = self.hir;
        let Some(start) = hir.modules.indices().find(|m| !self.library[m.index()]) else {
            return false;
        };
        let mut seen = vec![false; hir.modules.len()];
        let mut cur = start;
        while !seen[cur.index()] {
            seen[cur.index()] = true;
            match by[cur.index()] {
                Some((p, _)) => cur = p,
                None => return false,
            }
        }
        // cur は閉路の上。閉路を親 → 子の向きに並べる。
        let mut cyc = vec![cur];
        let mut x = by[cur.index()].map(|b| b.0);
        while let Some(m) = x {
            if m == cur {
                break;
            }
            cyc.push(m);
            x = by[m.index()].map(|b| b.0);
        }
        cyc.reverse();
        let names: Vec<&str> = cyc
            .iter()
            .chain(std::iter::once(&cyc[0]))
            .map(|m| self.name(hir.modules[*m].name))
            .collect();
        let (pm, k) = by[cyc[0].index()].expect("on a cycle");
        let span = hir.modules[pm].instances[k].span;
        self.diags.error(
            codes::EL0002,
            span,
            format!(
                "recursive instantiation: {} (no top-level module remains, §23.3)",
                names.join(" -> ")
            ),
        );
        true
    }

    fn new_cx<'a>(
        &self,
        m: &'a ModuleDef,
        overrides: &[(DeclId, ConstValue)],
        hier: &'a dyn HierTypes,
    ) -> TyCx<'a>
    where
        'h: 'a,
    {
        let mut cx = TyCx::new(m, self.interner, hier, self.opts.ty);
        for (d, v) in overrides {
            cx.set_param_override(*d, v.clone());
        }
        cx
    }

    /// モジュール `module` をパラメータの上書き `overrides` で特殊化する (同じパラメータ値の特殊化が
    /// あればそれを返す)。段階 1 の型検査の診断は捨てる (段階 2 で同じものを出す)。
    fn make_spec(&mut self, module: ModuleId, overrides: Vec<(DeclId, ConstValue)>) -> SpecId {
        let hir = self.hir;
        let m = &hir.modules[module];
        let mut cx = self.new_cx(m, &overrides, &NoHier);
        let params: Vec<(DeclId, ConstValue)> =
            m.params.iter().map(|&p| (p, cx.param_value(p))).collect();
        let key = (module, params.iter().map(|(_, v)| key_val(v)).collect());
        if let Some(&s) = self.spec_keys.get(&key) {
            return s;
        }
        let decl_types: IndexVec<DeclId, DeclType> =
            IndexVec::from_raw(m.decls.indices().map(|d| cx.decl_type(d)).collect());
        let subr_sigs: IndexVec<SubrId, SubrSig> =
            IndexVec::from_raw(m.subrs.indices().map(|s| cx.subr_sig(s)).collect());
        let ports = m
            .ports
            .iter()
            .map(|p| {
                let ty = match (p.decl, p.expr) {
                    (Some(d), _) => decl_types[d].vtype,
                    (None, Some(e)) => {
                        let id = typeck_lvalue(&mut cx, e);
                        cx.texprs[id].ty
                    }
                    (None, None) => VType::LOGIC1,
                };
                PortInfo {
                    name: p.name,
                    dir: p.dir,
                    ty,
                    decl: p.decl,
                    expr: p.expr,
                }
            })
            .collect();
        let (timescale, has_timescale) = match m.timescale {
            Some(t) => (t, true),
            None => (
                self.opts.default_timescale.unwrap_or(DEFAULT_TIMESCALE),
                false,
            ),
        };
        let id = self.specs.push(SpecB {
            module,
            overrides,
            override_ctx: HashMap::new(),
            params,
            decl_types,
            subr_sigs,
            ports,
            children: None,
            insts: Vec::new(),
            typed: None,
            timescale,
            has_timescale,
        });
        self.spec_keys.insert(key, id);
        id
    }

    /// 特殊化 `spec` の子の特殊化とポートの接続を求める (1 回だけ)。
    fn ensure_children(&mut self, spec: SpecId) {
        if self.specs[spec].children.is_some() {
            return;
        }
        let hir = self.hir;
        let module = self.specs[spec].module;
        let m = &hir.modules[module];
        let overrides = self.specs[spec].overrides.clone();
        let mut cx = self.new_cx(m, &overrides, &NoHier);
        let mut out = Vec::with_capacity(m.instances.len());
        for def in &m.instances {
            let Some(cm) = hir.module_by_name(def.module) else {
                let n = self.name(def.module);
                self.diags.error(
                    codes::EL0001,
                    def.module_span,
                    format!("module `{n}` is not defined"),
                );
                out.push(None);
                continue;
            };
            let ov = self.bind_params(&mut cx, def, &hir.modules[cm], spec);
            let cs = self.make_spec(cm, ov);
            let conns = self.bind_ports(def, m, &hir.modules[cm], cs);
            out.push(Some(ChildSpec {
                spec: cs,
                port_conns: conns,
            }));
        }
        self.specs[spec].children = Some(out);
    }

    /// パラメータの上書き (§23.10.2)。値を求められない式 (段階 2 で診断する) は上書きしない。
    ///
    /// 上書きの式は親の文脈で型付けする。子のパラメータに型・範囲があれば、その型 (それより前の
    /// パラメータの上書きを設定した子の文脈で求めたもの) への代入として評価する (§6.20.2、§10.8:
    /// `#(.P(8'hFF + 8'h01))` で P が `[8:0]` なら 9 ビットで計算して 256。[要VCS確認 V-56])。
    /// 型の無いパラメータは自己決定 (値の型がパラメータの型になる、§6.20.2)。
    fn bind_params(
        &mut self,
        cx: &mut TyCx<'_>,
        def: &InstanceDef,
        child: &ModuleDef,
        parent_spec: SpecId,
    ) -> Vec<(DeclId, ConstValue)> {
        let cn = self.name(child.name);
        // (子のパラメータ, 親の式) を子の宣言順に。
        let mut binds: Vec<(DeclId, ExprId)> = Vec::new();
        match &def.params {
            None => {}
            Some(Conns::Ordered(list)) => {
                // §23.10.2.1: 位置指定は上書きできるパラメータの宣言順 (§6.20.1 の localparam を除く)。
                let over: Vec<DeclId> = child
                    .params
                    .iter()
                    .copied()
                    .filter(|d| child.decls[*d].kind == DeclKind::Param { local: false })
                    .collect();
                if list.len() > over.len() {
                    let sp = list[over.len()].map_or(def.span, |e| cx.module.exprs[e].span);
                    self.diags.error(
                        codes::EL0006,
                        sp,
                        format!(
                            "too many parameter overrides for module `{cn}` ({} given, {} \
                             overridable parameters) (§23.10.2.1)",
                            list.len(),
                            over.len()
                        ),
                    );
                }
                for (i, e) in list.iter().enumerate().take(over.len()) {
                    if let Some(e) = e {
                        binds.push((over[i], *e));
                    }
                }
            }
            Some(Conns::Named(list)) => {
                for nc in list {
                    let d = child
                        .params
                        .iter()
                        .copied()
                        .find(|d| child.decls[*d].name == nc.name);
                    let pn = self.name(nc.name);
                    let Some(d) = d else {
                        self.diags.error(
                            codes::EL0006,
                            nc.name_span,
                            format!("module `{cn}` has no parameter `{pn}` (§23.10.2.2)"),
                        );
                        continue;
                    };
                    if child.decls[d].kind != (DeclKind::Param { local: false }) {
                        self.diags.error(
                            codes::EL0006,
                            nc.name_span,
                            format!(
                                "`{pn}` of module `{cn}` is a local parameter and cannot be \
                                 overridden (§6.20.1, §23.10.2)"
                            ),
                        );
                        continue;
                    }
                    if let Some(e) = nc.expr {
                        binds.push((d, e));
                    }
                }
                let pos = |d: DeclId| child.params.iter().position(|p| *p == d);
                binds.sort_by_key(|(d, _)| pos(*d));
            }
        }
        let mut out: Vec<(DeclId, ConstValue)> = Vec::new();
        for (d, e) in binds {
            let ty = &child.decls[d].ty;
            let explicit = ty.base != BaseType::Implicit || ty.packed.is_some();
            let ctx = if explicit {
                let mut ccx = self.new_cx(child, &out, &NoHier);
                let t = ccx.decl_type(d).vtype;
                if t.is_int() || t == VType::Real {
                    Ctx::Assign { lhs: t }
                } else {
                    Ctx::SelfDetermined
                }
            } else {
                Ctx::SelfDetermined
            };
            self.specs[parent_spec].override_ctx.insert(e, ctx);
            let id = typeck_expr(cx, e, ctx);
            if let Ok(v) = eval_const(cx, id) {
                out.push((d, v));
            }
        }
        out
    }

    /// ポートの接続 (§23.3.2)。子のポートの順に 1 個ずつ返す。
    fn bind_ports(
        &mut self,
        def: &InstanceDef,
        parent: &ModuleDef,
        child: &ModuleDef,
        cs: SpecId,
    ) -> Vec<PortConn> {
        let ports = &self.specs[cs].ports;
        let mut conns: Vec<PortConn> = ports
            .iter()
            .enumerate()
            .map(|(i, p)| PortConn {
                port: i as u32,
                dir: p.dir,
                expr: None,
                span: def.span,
            })
            .collect();
        let cn = self.name(child.name);
        match &def.ports {
            Conns::Ordered(list) => {
                let empty_list = list.len() == 1 && list[0].is_none();
                if list.len() > ports.len() && !(ports.is_empty() && empty_list) {
                    self.diags.error(
                        codes::EL0007,
                        def.span,
                        format!(
                            "too many port connections for module `{cn}` ({} given, {} ports) \
                             (§23.3.2.1)",
                            list.len(),
                            ports.len()
                        ),
                    );
                }
                for (i, e) in list.iter().enumerate().take(conns.len()) {
                    conns[i].expr = *e;
                    if let Some(e) = e {
                        conns[i].span = parent.exprs[*e].span;
                    }
                }
            }
            Conns::Named(list) => {
                for nc in list {
                    match ports.iter().position(|p| p.name == Some(nc.name)) {
                        Some(i) => {
                            conns[i].expr = nc.expr;
                            conns[i].span = nc.span;
                        }
                        None => {
                            let pn = self.name(nc.name);
                            self.diags.error(
                                codes::EL0007,
                                nc.name_span,
                                format!("module `{cn}` has no port `{pn}` (§23.3.2.2)"),
                            );
                        }
                    }
                }
            }
        }
        conns
    }

    // --------------------------------------------------------------------------------------------
    // 段階 2: 階層名の解決と全特殊化の型検査
    // --------------------------------------------------------------------------------------------

    fn stage2(&mut self) {
        for s in self.specs.indices().collect::<Vec<_>>() {
            if self.specs[s].insts.is_empty() {
                continue; // 燃料切れで使われなかった特殊化
            }
            self.stage2_spec(s);
        }
    }

    fn stage2_spec(&mut self, s: SpecId) {
        let hir = self.hir;
        let module = self.specs[s].module;
        let m = &hir.modules[module];
        let info = self.mod_info(module);
        // 階層名をインスタンスごとに解決する (診断は最初のインスタンスの分だけ)。
        let insts = self.specs[s].insts.clone();
        for (n, &inst) in insts.iter().enumerate() {
            let refs: Vec<HierTarget> = info
                .sites
                .iter()
                .map(|site| self.resolve_site(inst, site, n == 0))
                .collect();
            self.insts[inst].hier_refs = refs;
        }
        let first = insts[0];
        // 型検査に渡す階層名の型。
        let mut hier = SpecHier {
            signals: HashMap::new(),
            subrs: HashMap::new(),
        };
        let mut failed: HashSet<Span> = HashSet::new();
        for (i, site) in info.sites.iter().enumerate() {
            let t = self.insts[first].hier_refs[i];
            let key = path_key(ModInfo::path(m, site.key));
            match site.kind {
                SiteKind::ScopeArg { .. } => {}
                SiteKind::Value | SiteKind::Memory => {
                    let dt = match t {
                        HierTarget::Signal { inst, decl } => {
                            self.specs[self.insts[inst].spec].decl_types[decl].clone()
                        }
                        _ => {
                            failed.insert(site.span);
                            DeclType::error()
                        }
                    };
                    hier.signals.insert(key, dt);
                }
                SiteKind::Call | SiteKind::TaskCall => match t {
                    HierTarget::Subr { inst, subr } if self.subr_kind_ok(inst, subr, site.kind) => {
                        let sig = self.specs[self.insts[inst].spec].subr_sigs[subr].clone();
                        hier.subrs.insert(key, sig);
                    }
                    _ => {
                        failed.insert(site.span);
                    }
                },
            }
        }
        self.check_spec(s, first, &info);

        // 型検査 (§11.6、§11.8)。
        let overrides = self.specs[s].overrides.clone();
        let mut cx = self.new_cx(m, &overrides, &hier);
        typeck_module(&mut cx);
        // 子の表は借りている間だけ取り出す (複製しない)。
        let children = self.specs[s].children.take().unwrap_or_default();
        for (k, def) in m.instances.iter().enumerate() {
            let Some(Some(cs)) = children.get(k) else {
                continue;
            };
            for c in &cs.port_conns {
                if let Some(e) = c.expr {
                    let pt = self.specs[cs.spec].ports[c.port as usize].ty;
                    let _ = typeck_port_conn(&mut cx, e, pt, c.dir);
                }
            }
            let exprs: Vec<ExprId> = match &def.params {
                None => Vec::new(),
                Some(Conns::Ordered(v)) => v.iter().flatten().copied().collect(),
                Some(Conns::Named(v)) => v.iter().filter_map(|n| n.expr).collect(),
            };
            for e in exprs {
                let ctx = self.specs[s]
                    .override_ctx
                    .get(&e)
                    .copied()
                    .unwrap_or(Ctx::SelfDetermined);
                let id = typeck_expr(&mut cx, e, ctx);
                let sp = m.exprs[e].span;
                let msg = match eval_const(&cx, id) {
                    Ok(_) | Err(ConstError::Diagnosed) => continue,
                    Err(ConstError::NotConstant(_)) => {
                        "a parameter override must be a constant expression (§23.10.2, §11.2.1)"
                            .to_owned()
                    }
                    Err(ConstError::Unsupported(_, what)) => {
                        format!("{what} is not allowed in a constant function")
                    }
                    Err(ConstError::DepthExceeded(_)) => format!(
                        "constant function call depth exceeds the limit ({})",
                        self.opts.ty.max_call_depth
                    ),
                    Err(ConstError::FuelExhausted(_)) => {
                        "constant function evaluation did not finish (fuel exhausted)".to_owned()
                    }
                };
                self.diags.error(codes::EL0006, sp, msg);
            }
        }
        crate::lvsel::fold_lvalue_selects(&mut cx, &children);
        self.specs[s].children = Some(children);
        let typed = TypedModule {
            roots: m.exprs.indices().map(|e| cx.root(e)).collect(),
            decl_types: IndexVec::from_raw(m.decls.indices().map(|d| cx.decl_type(d)).collect()),
            param_values: m
                .decls
                .iter_enumerated()
                .map(|(d, decl)| {
                    matches!(decl.kind, DeclKind::Param { .. }).then(|| cx.param_value(d))
                })
                .collect(),
            subr_sigs: IndexVec::from_raw(m.subrs.indices().map(|x| cx.subr_sig(x)).collect()),
            texprs: std::mem::take(&mut cx.texprs),
            consts: std::mem::take(&mut cx.consts),
        };
        let ds = cx.take_diags();
        drop(cx);
        for d in ds.into_sorted() {
            let skip = matches!(d.code, Some(c) if c == sm::SM0114 || c == sm::SM0102)
                && d.primary_span().is_some_and(|sp| failed.contains(&sp));
            if !skip {
                self.diags.emit(d);
            }
        }
        self.specs[s].typed = Some(typed);
    }

    fn subr_kind_ok(&self, inst: InstId, subr: SubrId, kind: SiteKind) -> bool {
        let k = self.module_of(inst).subrs[subr].kind;
        match kind {
            SiteKind::Call => k == SubrKind::Function,
            _ => k == SubrKind::Task,
        }
    }

    /// 解決先が分かってから行う検査 (sema の T10 が階層名について行えなかったもの。STATUS
    /// 「T12 への申し送り」)。診断は特殊化の最初のインスタンスの解決先で行う (下向きの参照の解決先の
    /// 種類はインスタンスによらない)。
    fn check_spec(&mut self, s: SpecId, first: InstId, info: &ModInfo) {
        let hir = self.hir;
        let m = &hir.modules[self.specs[s].module];
        let target = |this: &Self, key: SiteKey| -> Option<HierTarget> {
            let k = *info.site_index.get(&key)?;
            Some(this.insts[first].hier_refs[k as usize])
        };
        // 関数・タスクの取り違えと、関数の中からのタスク呼び出し (§13.4.4)。
        for site in &info.sites {
            let Some(HierTarget::Subr { inst, subr }) = target(self, site.key) else {
                continue;
            };
            let tm = self.module_of(inst);
            let sd = &tm.subrs[subr];
            let tn = self.name(sd.name);
            match (site.kind, sd.kind) {
                (SiteKind::Call, SubrKind::Task) => self.diags.error(
                    sm::SM0009,
                    site.span,
                    format!("task `{tn}` cannot be called in an expression (§13.3)"),
                ),
                (SiteKind::TaskCall, SubrKind::Function) => self.diags.unsupported(
                    svsim_sema::codes::UN0214,
                    site.span,
                    "calling a function as a statement (SystemVerilog)",
                    "M3",
                ),
                (SiteKind::TaskCall, SubrKind::Task) => {
                    let SiteKey::TaskCall(st) = site.key else {
                        continue;
                    };
                    if info.task_calls_in_function.contains(&st) {
                        self.diags.error(
                            sm::SM0017,
                            site.span,
                            "a function cannot enable a task (§13.4.4)",
                        );
                    }
                    // output/inout の実引数は代入の左辺と同じ規則 (§13.3、§10.4)。
                    if let StmtKind::TaskCall { args, .. } = &m.stmts[st].kind {
                        for (a, f) in args.iter().zip(&sd.args) {
                            if let svsim_sema::hir::DeclRole::SubrArg { dir, .. } =
                                tm.decls[*f].role
                                && dir != PortDir::Input
                            {
                                self.check_lvalue(first, info, *a, true, true);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for &e in &info.proc_lhs {
            self.check_lvalue(first, info, e, true, false);
        }
        for &e in &info.cont_lhs {
            self.check_lvalue(first, info, e, false, false);
        }
        // 出力ポートの接続は左辺値 (§23.3.3)。空のポートへの接続は警告。
        let children = self.specs[s].children.take().unwrap_or_default();
        for cs in children.iter().flatten() {
            for c in &cs.port_conns {
                let Some(e) = c.expr else { continue };
                if self.specs[cs.spec].ports[c.port as usize].expr.is_none() {
                    let cm = &hir.modules[self.specs[cs.spec].module];
                    self.diags.warn(
                        codes::EL0012,
                        m.exprs[e].span,
                        format!(
                            "port #{} of module `{}` is empty; the connected expression is \
                             ignored (§23.2.2.1)",
                            c.port + 1,
                            self.name(cm.name)
                        ),
                    );
                    continue;
                }
                if c.dir == PortDir::Input {
                    continue;
                }
                if !self.lvalue_ok(first, info, m, e) {
                    let cm = &hir.modules[self.specs[cs.spec].module];
                    let pn = cm.ports[c.port as usize]
                        .name
                        .map_or_else(|| format!("#{}", c.port + 1), |n| self.name(n).to_owned());
                    self.diags.error(
                        codes::EL0010,
                        m.exprs[e].span,
                        format!(
                            "output port `{pn}` of module `{}` must be connected to a net or a \
                             variable (§23.3.3)",
                            self.name(cm.name)
                        ),
                    );
                }
            }
        }
        self.specs[s].children = Some(children);
    }

    /// 出力ポートの接続の式の階層名の根が、変数・ネットを指すか (§23.3.3)。左辺値の形とこのモジュールの
    /// 名前の種類は型検査 (`typeck_port_conn`、M1-T11-fix) が `SM0018` にするので、ここでは見ない
    /// (重ねて出さない)。エラボが見るのは、解決先が分かって初めて決まる階層名の根だけ。
    fn lvalue_ok(&self, first: InstId, info: &ModInfo, m: &ModuleDef, e: ExprId) -> bool {
        let mut work = vec![e];
        while let Some(e) = work.pop() {
            match &m.exprs[e].kind {
                ExprKind::HierName(_) => {
                    if let Some(&k) = info.site_index.get(&SiteKey::Expr(e))
                        && let HierTarget::Signal { inst, decl } =
                            self.insts[first].hier_refs[k as usize]
                        && !matches!(
                            self.module_of(inst).decls[decl].kind,
                            DeclKind::Var | DeclKind::Net(_)
                        )
                    {
                        return false;
                    }
                }
                ExprKind::Index { base, .. } | ExprKind::Slice { base, .. } => work.push(*base),
                ExprKind::Concat(v) => work.extend(v.iter().copied()),
                _ => {}
            }
        }
        true
    }

    /// 代入の左辺の種類 (§10.3.1、§10.4): 手続きなら変数、連続代入ならネット (`SM0018`)。
    /// 階層名の根だけを見る。`check_names` なら、このモジュールの名前の根と形も見る
    /// (階層名のタスクの output/inout の実引数。sema が検査できなかったもの)。
    fn check_lvalue(
        &mut self,
        first: InstId,
        info: &ModInfo,
        e: ExprId,
        procedural: bool,
        check_names: bool,
    ) {
        let m = self.module_of(first);
        let mut work = vec![e];
        while let Some(x) = work.pop() {
            let ex = &m.exprs[x];
            let (kind, name) = match &ex.kind {
                ExprKind::Name(d) => {
                    if !check_names {
                        continue;
                    }
                    (m.decls[*d].kind, m.decls[*d].name)
                }
                ExprKind::HierName(_) => {
                    let Some(&k) = info.site_index.get(&SiteKey::Expr(x)) else {
                        continue;
                    };
                    let HierTarget::Signal { inst, decl } = self.insts[first].hier_refs[k as usize]
                    else {
                        continue;
                    };
                    let tm = self.module_of(inst);
                    (tm.decls[decl].kind, tm.decls[decl].name)
                }
                ExprKind::Index { base, .. } | ExprKind::Slice { base, .. } => {
                    work.push(*base);
                    continue;
                }
                ExprKind::Concat(v) => {
                    work.extend(v.iter().copied());
                    continue;
                }
                ExprKind::Error => continue,
                _ => {
                    if check_names {
                        self.diags
                            .error(sm::SM0018, ex.span, "invalid assignment target");
                    }
                    continue;
                }
            };
            let ok = match kind {
                DeclKind::Var => procedural,
                DeclKind::Net(_) => !procedural,
                DeclKind::Event => true, // 型検査が SM0115 にする
                _ => false,
            };
            if !ok {
                let n = self.name(name);
                let msg = match (kind, procedural) {
                    (DeclKind::Net(_), true) => {
                        format!("net `{n}` cannot be assigned in a procedural statement (§10.4)")
                    }
                    (DeclKind::Var, false) => format!(
                        "variable `{n}` cannot be assigned by a continuous assignment (§10.3)"
                    ),
                    _ => format!("`{n}` cannot be assigned"),
                };
                self.diags.error(sm::SM0018, ex.span, msg);
            }
        }
    }

    // --------------------------------------------------------------------------------------------
    // timescale (§3.14、§22.7)
    // --------------------------------------------------------------------------------------------

    /// 設計全体の精度 (使われた特殊化の精度の最小) を求め、`` `timescale`` の有無が混ざっていれば
    /// 警告する (V-19)。
    fn timescales(&mut self) -> TimeExp {
        let hir = self.hir;
        let mut prec: Option<TimeExp> = None;
        let mut with: Option<ModuleId> = None;
        let mut without: Option<ModuleId> = None;
        for s in self.specs.iter() {
            if s.insts.is_empty() {
                continue;
            }
            prec = Some(prec.map_or(s.timescale.precision, |p| p.min(s.timescale.precision)));
            if s.has_timescale {
                with = Some(with.map_or(s.module, |w| w.min(s.module)));
            } else {
                without = Some(without.map_or(s.module, |w| w.min(s.module)));
            }
        }
        if self.opts.default_timescale.is_none()
            && let (Some(w), Some(wo)) = (with, without)
        {
            let a = &hir.modules[wo];
            let b = &hir.modules[w];
            self.diags.emit(
                Diagnostic::warning(format!(
                    "module `{}` has no `timescale while other modules have one; it uses the \
                     default {}/{} (§3.14.2.3, §22.7)",
                    self.name(a.name),
                    DEFAULT_TIMESCALE.unit.to_unit_string(),
                    DEFAULT_TIMESCALE.precision.to_unit_string(),
                ))
                .with_code(codes::EL0011)
                .with_label(Label::primary(a.span, "no `timescale"))
                .with_label(Label::secondary(b.span, "has a `timescale")),
            );
        }
        prec.unwrap_or(TimeExp::S)
    }
}
