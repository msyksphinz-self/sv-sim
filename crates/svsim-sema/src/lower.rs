//! CST → HIR の変換 (plan.md §4.1、M1-T10)。
//!
//! 入口は [`lower_design`] (と、`-y`/`-v` で後からモジュールを足すための [`lower_into`])。
//! モジュールごとに、パス 1 (宣言を集める、`resolve.rs`) の後でパス 2 (この file) がモジュール項目を
//! 出現順に HIR にする。名前の解決と前方参照の規則は `resolve.rs` の doc を参照。
//!
//! # この段階で出す診断 (codes.rs)
//! - 名前解決: 未宣言 (`SM0001`)、宣言前の参照 (`SM0002`)、再宣言 (`SM0003`)、暗黙のネットの後の
//!   明示的な宣言 (`SM0004`)、`` `default_nettype none`` (`SM0005`)、モジュールの重複 (`SM0006`) 等。
//! - 「構文のみ」(plan.md §1.3) の構文の `UN02xx` (B-7)。M2a のネット・強度・遅延・ゲート・
//!   手続き的連続代入・`inout` は M2-T5 で HIR にした (`lower_m2.rs`)。
//! - automatic 変数の参照の制限 (R-17: `SM0015`) と、automatic 変数の変化待ち (N-2: `UN0212`)。
//! - 構造の検査 (plan.md §4.4 のうち名前が分かれば決まるもの): 関数の中のタイミング制御 (`SM0016`)・
//!   タスク呼び出し (`SM0017`)、代入の左辺の種類 (`SM0018`)。
//!
//! # 深さ
//! `if`/`else if` の連鎖は CST で非常に深い入れ子になりうる (10 万段) ので、else 側はループで
//! たどり、HIR では [`StmtKind::If`] の `arms` に平らに並べる。それ以外の文の入れ子はパーサの
//! `max_nesting`、式の木の深さは `max_expr_depth` で抑えられているので再帰でたどる
//! (driver は大きなスタックのスレッドで実行する。plan.md §7.1、N-5)。

use std::collections::HashMap;

use svsim_common::diag::{DiagCode, DiagSink, Diagnostic, Label};
use svsim_common::intern::{Interner, Symbol};
use svsim_common::source::{SourceMap, Span};
use svsim_common::{Idx, IndexVec};
use svsim_logic::literal::LiteralError;
use svsim_mir::{ArgKind, ArgRule, Support, SysFuncId, SysTaskId, TaskExec};
use svsim_syntax::ast::AstNode;
use svsim_syntax::ast::expr::{
    ArgList, BinaryExpr, CallExpr, CondExpr, DataType, Delay, Expr as AExpr, HierNameExpr,
    LiteralExpr, ParamDecl, Range, SystemCallExpr, UnaryExpr, VarDecl,
};
use svsim_syntax::ast::module::{
    Connection, Declarator, FunctionDecl, ModuleDecl, ModuleInstantiation, ModuleItem, PortDecl,
    SourceText, TaskDecl,
};
use svsim_syntax::ast::stmt::{
    EdgeKind, EventControl, RepeatEventControl, Stmt as AStmt, StmtView, VariableAssign,
};
use svsim_syntax::cst::{NodeId, NodeRef, SyntaxTree, TokenRef};
use svsim_syntax::keywords::Keyword;
use svsim_syntax::syntax_kind::SyntaxKind;
use svsim_syntax::token::{Punct, TokenKind};
use svsim_syntax::trivia::TriviaKind;

use crate::codes;
use crate::hir::*;
use crate::resolve::{NO_STMT, ansi_effective, tf_effective};

// ------------------------------------------------------------------------------------------------
// 入力と入口
// ------------------------------------------------------------------------------------------------

/// トークン位置 → 指令の状態の表 (preproc の `DirectiveStateTable` を driver が写したもの。
/// sema は preproc に依存しない、plan.md §2.1)。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectiveTable {
    entries: Vec<(u32, ModuleDirectives)>,
}

impl Default for DirectiveTable {
    fn default() -> Self {
        DirectiveTable::new(ModuleDirectives::default())
    }
}

impl DirectiveTable {
    /// ファイルの始まりの状態だけの表。
    pub fn new(initial: ModuleDirectives) -> Self {
        DirectiveTable {
            entries: vec![(0, initial)],
        }
    }

    /// トークンの添字 `token_index` から状態 `st` になったことを記録する (添字は昇順に足すこと)。
    pub fn push(&mut self, token_index: u32, st: ModuleDirectives) {
        debug_assert!(self.entries.last().is_none_or(|e| e.0 <= token_index));
        self.entries.push((token_index, st));
    }

    /// トークン `token_index` の位置で有効な状態。
    pub fn at(&self, token_index: u32) -> ModuleDirectives {
        let k = self.entries.partition_point(|&(i, _)| i <= token_index);
        self.entries[k.max(1) - 1].1
    }
}

/// 1 ファイルの入力。
#[derive(Clone, Copy, Debug)]
pub struct FileInput<'a> {
    /// パース結果。
    pub tree: &'a SyntaxTree,
    /// 指令の状態の表 (モジュールの `module` キーワードの位置で引く)。
    pub directives: &'a DirectiveTable,
}

/// 全ファイルを HIR にする (plan.md §4.1)。
///
/// 診断は `diags` に出す。誤りがあっても HIR は返す (誤りの部分は `Error`)。最後に、同じ HIR の中の
/// モジュールのインスタンスが UDP の形 (名前なし・遅延・強度) でないかを検査する (`SM0011`)。
pub fn lower_design(
    files: &[FileInput<'_>],
    sm: &SourceMap,
    interner: &mut Interner,
    diags: &mut DiagSink,
) -> Hir {
    let mut hir = Hir::default();
    lower_into(&mut hir, files, sm, interner, diags);
    check_instance_forms(&hir, interner, diags);
    hir
}

/// `hir` にファイルのモジュールを足す (エラボが `-y`/`-v` で後から読んだファイルにも使う)。
/// 同じ名前のモジュールが既にあれば `SM0006` を出して足さない。インスタンスの形の検査
/// ([`check_instance_forms`]) はしない (呼び出し側が [`InstanceDef::udp_only_form`] で行う)。
pub fn lower_into(
    hir: &mut Hir,
    files: &[FileInput<'_>],
    sm: &SourceMap,
    interner: &mut Interner,
    diags: &mut DiagSink,
) {
    for f in files {
        let Some(st) = SourceText::cast(f.tree.root()) else {
            continue;
        };
        for md in st.modules() {
            let Some(name_tok) = md.name() else { continue };
            let kw_pos = md
                .syntax()
                .child_tokens()
                .find(|t| {
                    matches!(
                        t.kind(),
                        TokenKind::Kw(Keyword::Module | Keyword::Macromodule)
                    )
                })
                .map_or(0, |t| t.id().as_u32());
            let dirs = f.directives.at(kw_pos);
            let m = lower_module(md, name_tok, dirs, f.tree, sm, interner, diags);
            if let Some(&old) = hir.by_name.get(&m.name) {
                let n = interner.resolve(m.name).to_owned();
                diags.emit(
                    Diagnostic::error(format!("module `{n}` is defined more than once"))
                        .with_code(codes::SM0006)
                        .with_label(Label::primary(m.span, "redefined here"))
                        .with_label(Label::secondary(hir.modules[old].span, "first definition")),
                );
                continue;
            }
            let id = hir.modules.push(m);
            hir.by_name.insert(hir.modules[id].name, id);
        }
    }
}

/// HIR の中のモジュールのインスタンスで、UDP にしか書けない形 (名前なし、遅延、駆動強度) のものを
/// `SM0011` にする (§23.3、A.4.1.1。STATUS 2026-12-06「T10 への申し送り」)。モジュールとして解決
/// できない名前は検査しない (未定義のモジュールの扱いはエラボ、plan.md §4.5)。
pub fn check_instance_forms(hir: &Hir, interner: &Interner, diags: &mut DiagSink) {
    for m in hir.modules.iter() {
        for inst in &m.instances {
            if hir.module_by_name(inst.module).is_none() {
                continue;
            }
            if let Some((what, span)) = inst.udp_only_form() {
                let n = interner.resolve(inst.module);
                diags.emit(
                    Diagnostic::error(format!(
                        "instance of module `{n}` has {what} (allowed only for UDP instances)"
                    ))
                    .with_code(codes::SM0011)
                    .with_label(Label::primary(span, "")),
                );
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------
// 変換の状態
// ------------------------------------------------------------------------------------------------

/// 宣言ごとの補助情報 (変換中だけ使う)。
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct DeclAux {
    /// 宣言の位置 (名前のトークンの添字)。前方参照の判定に使う。
    pub pos: u32,
    /// モジュールのポート (方向の宣言あり)。
    pub has_port: bool,
    /// ネット・変数の宣言がある (非 ANSI のポートとまとめたもの)。
    pub has_data: bool,
    /// ポートの宣言にネット・変数の型を書いた。
    pub port_typed: bool,
    /// ANSI のポート。
    pub ansi: bool,
}

/// 名前を引く文脈。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum NameCtx {
    /// 値。
    Value,
    /// 暗黙のネットを作ってよい位置 (ポートの接続、ゲートの端子、連続代入の左辺。§6.10)。連結・複製・選択の中の
    /// 識別子にも及ぶ。次には及ばない (値として扱う)。
    /// - 演算子の式と呼び出しの引数 (`.r(!r)`): 暫定で未宣言の誤りにする [要VCS確認 V-71]。
    /// - 定数でなければならない位置 (複製の回数、部分選択の範囲・幅): ネットを作っても必ず誤りになる。
    ImplicitNet,
    /// システムタスクのスコープ引数 (`$dumpvars(0, tb)`)。解決できない名前はエラボに回す。
    ScopeArg,
    /// 非 ANSI のポートの並び (前方参照の規則を見ない。§23.2.2.1)。
    PortList,
}

/// モジュール 1 個の変換の状態。
pub(crate) struct Cx<'a> {
    pub sm: &'a SourceMap,
    pub interner: &'a mut Interner,
    pub diags: &'a mut DiagSink,
    /// 作っているモジュール。
    pub m: ModuleDef,
    /// 宣言の補助情報 (`m.decls` と同じ添字)。
    pub aux: IndexVec<DeclId, DeclAux>,
    /// 宣言子などのノード → 宣言 (パス 1 で作る)。
    pub node_decl: HashMap<NodeId, DeclId>,
    /// 名前付きブロックのノード → スコープ。
    pub node_scope: HashMap<NodeId, ScopeId>,
    /// 関数・タスクのノード → ID。
    pub node_subr: HashMap<NodeId, SubrId>,
    /// インスタンスの名前の位置 (パス 1 の出現順 = `m.instances` の順)。
    pub inst_spans: Vec<Span>,
    /// 今のスコープ。
    pub scope: ScopeId,
    /// 今の関数・タスク。
    pub cur_subr: Option<SubrId>,
    /// 誤りの式・文に付ける位置 (今の構文)。
    pub here: Span,
    /// ゲートのインスタンスの名前 → 位置 (モジュールの名前空間の重複の検査。§3.13。ゲートは
    /// [`ScopeItem`] に入れない (階層名で参照できないため))。
    pub gate_names: HashMap<Symbol, Span>,
    /// 型の部分 (`DataType` のノード) → 下ろした型 (unpacked の次元を除く)。同じ型の部分を共有する
    /// 宣言子 (`wire [7:0] a, b;`、ANSI のポート・引数の型の引き継ぎ) で範囲の式を 1 回だけ下ろし、
    /// 同じ `HirRange` (同じ `ExprId`) を共有するため。
    pub dt_cache: HashMap<NodeId, HirType>,
    /// 値の文脈で解決できなかった単純名 (スコープ、名前、位置、パラメータの宣言の中か)。モジュールの終わりに、
    /// 後で暗黙のネットになったものは `SM0002`、それ以外は `SM0001` にする ([要VCS確認 V-47])。
    pub undeclared: Vec<(ScopeId, Symbol, Span, bool)>,
    /// パラメータの宣言 (`parameter`/`localparam`) を下ろしている間 `true` (§6.20.5 の specparam の検査)。
    pub in_param_decl: bool,
}

#[allow(clippy::too_many_arguments)]
fn lower_module(
    md: ModuleDecl<'_>,
    name_tok: TokenRef<'_>,
    dirs: ModuleDirectives,
    tree: &SyntaxTree,
    sm: &SourceMap,
    interner: &mut Interner,
    diags: &mut DiagSink,
) -> ModuleDef {
    let span = md.syntax().span().unwrap_or(name_tok.span());
    let name = crate::resolve::ident_sym(sm, interner, name_tok);
    let mut cx = Cx {
        sm,
        interner,
        diags,
        m: ModuleDef {
            name,
            span: name_tok.span(),
            decl_span: span,
            file: tree.file,
            is_macromodule: md.is_macromodule(),
            timescale: dirs.timescale,
            default_nettype: dirs.default_nettype,
            celldefine: dirs.celldefine,
            unconnected_drive: dirs.unconnected_drive,
            params: Vec::new(),
            has_param_port_list: false,
            port_style: PortStyle::None,
            ports: Vec::new(),
            decls: IndexVec::new(),
            scopes: IndexVec::new(),
            exprs: IndexVec::new(),
            stmts: IndexVec::new(),
            procs: Vec::new(),
            cont_assigns: Vec::new(),
            instances: Vec::new(),
            subrs: IndexVec::new(),
            gates: Vec::new(),
            net_attrs: Vec::new(),
        },
        aux: IndexVec::new(),
        node_decl: HashMap::new(),
        node_scope: HashMap::new(),
        node_subr: HashMap::new(),
        inst_spans: Vec::new(),
        scope: MODULE_SCOPE,
        cur_subr: None,
        here: span,
        gate_names: HashMap::new(),
        dt_cache: HashMap::new(),
        undeclared: Vec::new(),
        in_param_decl: false,
    };
    cx.m.scopes.push(Scope::new(
        ScopeKind::Module,
        None,
        Some(name),
        span,
        Lifetime::Static,
    ));
    cx.collect_module(md);
    cx.lower_module_body(md);
    cx.m
}

// ------------------------------------------------------------------------------------------------
// パス 2: モジュール
// ------------------------------------------------------------------------------------------------

impl Cx<'_> {
    // ---- 診断の補助 ----

    pub(crate) fn error(&mut self, code: DiagCode, span: Span, msg: impl Into<String>) {
        self.diags.emit(
            Diagnostic::error(msg)
                .with_code(code)
                .with_label(Label::primary(span, "")),
        );
    }

    /// 未対応 (`UN`) の診断。メッセージに回す先のマイルストーンを書く (plan.md §2.7)。
    pub(crate) fn unsupported(&mut self, code: DiagCode, span: Span, what: &str, until: &str) {
        self.error(
            code,
            span,
            format!("{what} is not supported yet (planned for {until})"),
        );
    }

    fn name_str(&self, s: Symbol) -> String {
        self.interner.resolve(s).to_owned()
    }

    pub(crate) fn span_of(&self, n: NodeRef<'_>) -> Span {
        n.span().unwrap_or(self.here)
    }

    fn push_expr(&mut self, kind: ExprKind, span: Span) -> ExprId {
        self.m.exprs.push(Expr { kind, span })
    }

    fn push_stmt(&mut self, kind: StmtKind, span: Span) -> StmtId {
        self.m.stmts.push(Stmt { kind, span })
    }

    fn error_expr(&mut self) -> ExprId {
        let h = self.here;
        self.push_expr(ExprKind::Error, h)
    }

    // ---- モジュールの本体 ----

    fn lower_module_body(&mut self, md: ModuleDecl<'_>) {
        // ヘッダのパラメータ
        if let Some(pp) = md.param_ports() {
            for pd in pp.decls() {
                self.lower_param_decl(pd);
            }
        }
        // ANSI のポート
        if let Some(pl) = md.ports()
            && pl.is_ansi()
        {
            for e in ansi_effective(pl) {
                let n = e.port.syntax();
                self.here = self.span_of(n);
                let Some(&d) = self.node_decl.get(&n.id()) else {
                    continue;
                };
                self.check_net_data_type(e.port.net_type(), e.port.data_type());
                let ty = self.data_type(e.dt, e.port.dims());
                self.m.decls[d].ty = ty;
                if let Some(init) = e.port.init() {
                    if e.dir == PortDir::Inout {
                        let n = self.name_str(self.m.decls[d].name);
                        self.error(
                            codes::SM0035,
                            self.span_of(init.syntax()),
                            format!("the inout port `{n}` cannot have a default value (§23.2.2.4)"),
                        );
                    }
                    let i = self.expr(Some(init), NameCtx::Value);
                    self.m.decls[d].init = Some(i);
                }
                let span = self.m.decls[d].span;
                let r = self.push_expr(ExprKind::Name(d), span);
                self.m.ports.push(PortDef {
                    name: Some(self.m.decls[d].name),
                    dir: e.dir,
                    expr: Some(r),
                    decl: Some(d),
                    span: self.here,
                });
            }
        }
        // 本体の項目
        for item in md.items() {
            self.here = self.span_of(item.syntax());
            self.scope = MODULE_SCOPE;
            self.cur_subr = None;
            self.lower_item(item);
        }
        // 非 ANSI のポートの並び
        self.scope = MODULE_SCOPE;
        self.lower_nonansi_ports(md);
        self.check_attributes(md);
        let specparams = self.specparam_names(md);
        self.report_undeclared(&specparams);
        // ModuleDef::net_attrs は宣言の昇順 (非 ANSI のポートとまとめた宣言は出現順と違いうる)。
        self.m.net_attrs.sort_by_key(|a| a.decl);
    }

    /// モジュールの `specparam` (モジュール項目のものと `specify` の中のもの) の名前 (§6.20.5、§30)。
    /// `specparam` は読み飛ばして無視する (plan.md §1.3) ので宣言はしないが、参照されたときに
    /// 「未宣言」ではなく「未対応」と言うために名前だけ集める (M1-T30 M-d)。読み飛ばしたトークンを
    /// `specparam` から `;` まで見て、`=` の直前の識別子を名前とする。
    fn specparam_names(&mut self, md: ModuleDecl<'_>) -> Vec<Symbol> {
        let mut out = Vec::new();
        let nodes: Vec<NodeRef<'_>> = md
            .syntax()
            .descendants()
            .filter(|n| matches!(n.kind(), SyntaxKind::Specparam | SyntaxKind::SpecifyBlock))
            .collect();
        for n in nodes {
            let toks: Vec<TokenRef<'_>> = n.tokens().collect();
            let mut in_decl = false;
            for (i, t) in toks.iter().enumerate() {
                match t.kind() {
                    TokenKind::Kw(Keyword::Specparam) => in_decl = true,
                    TokenKind::Punct(Punct::Semi) => in_decl = false,
                    TokenKind::Ident | TokenKind::EscapedIdent
                        if in_decl
                            && toks
                                .get(i + 1)
                                .is_some_and(|x| x.kind() == TokenKind::Punct(Punct::Eq)) =>
                    {
                        let sym = self.tok_sym(*t);
                        out.push(sym);
                    }
                    _ => {}
                }
            }
        }
        out
    }

    /// 属性の値の検査 (§5.12、A.9.1 `attr_spec ::= attr_name [= constant_expression]`。M1-T30 M-c)。
    /// 属性の意味は無視する (plan.md §1.3) が、値の式の単純名は解決し、パラメータ (と genvar) 以外の
    /// 宣言 (変数・ネット・イベント) を参照していたら定数式でないので `SM0107`、どこにも宣言が無ければ
    /// `SM0001`。名前は属性を囲む最も内側のスコープ (位置で求める) から外側へ探す (§23.9)。
    /// 階層名と関数呼び出しの名前は検査しない (関数の引数の式は検査する)。
    fn check_attributes(&mut self, md: ModuleDecl<'_>) {
        let attrs: Vec<NodeRef<'_>> = md
            .syntax()
            .descendants()
            .filter(|n| n.kind() == SyntaxKind::AttrSpec)
            .collect();
        for spec in attrs {
            for e in spec.child_nodes() {
                let scope = self.scope_at(self.span_of(e));
                self.check_attr_expr(e, scope);
            }
        }
    }

    /// 位置 `at` を含む最も内側のスコープ。
    fn scope_at(&self, at: Span) -> ScopeId {
        let mut best = MODULE_SCOPE;
        let mut best_len = u32::MAX;
        for (id, s) in self.m.scopes.iter_enumerated() {
            if s.span.file == at.file && s.span.lo <= at.lo && at.hi <= s.span.hi {
                let len = s.span.hi - s.span.lo;
                if len < best_len {
                    best = id;
                    best_len = len;
                }
            }
        }
        best
    }

    /// 属性の値の式 `e` の単純名を検査する ([`Self::check_attributes`])。
    fn check_attr_expr(&mut self, e: NodeRef<'_>, scope: ScopeId) {
        match e.kind() {
            SyntaxKind::NameExpr => {
                let Some(t) = e.first_token() else {
                    return;
                };
                let sym = self.tok_sym(t);
                let span = t.span();
                let n = self.name_str(sym);
                match self.lookup_at(scope, sym, Self::tok_pos(t)) {
                    Some(ScopeItem::Decl(d)) => {
                        if !matches!(
                            self.m.decls[d].kind,
                            DeclKind::Param { .. } | DeclKind::Genvar
                        ) {
                            self.error(
                                codes::SM0107,
                                span,
                                format!(
                                    "an attribute value must be a constant expression, but `{n}` is not a parameter (§5.12)"
                                ),
                            );
                        }
                    }
                    Some(_) => {}
                    None => self.error(codes::SM0001, span, format!("`{n}` is not declared")),
                }
            }
            SyntaxKind::HierNameExpr | SyntaxKind::Attribute => {}
            SyntaxKind::CallExpr => {
                // 呼び出す関数の名前 (先頭の子) は飛ばし、引数を見る。
                for c in e.child_nodes().skip(1) {
                    self.check_attr_expr(c, scope);
                }
            }
            _ => {
                for c in e.child_nodes() {
                    self.check_attr_expr(c, scope);
                }
            }
        }
    }

    fn lower_item(&mut self, item: ModuleItem<'_>) {
        let h = self.here;
        match item {
            ModuleItem::ParamDecl(pd) => self.lower_param_decl(pd),
            ModuleItem::NetDecl(nd) => self.lower_net_decl(nd),
            ModuleItem::VarDecl(vd) => self.lower_var_decl(vd),
            ModuleItem::PortDecl(pd) => self.lower_module_port_decl(pd),
            ModuleItem::GenvarDecl(_) => self.unsupported(codes::UN0206, h, "`genvar`", "M2"),
            ModuleItem::Specparam(_) | ModuleItem::SpecifyBlock(_) => {}
            ModuleItem::ContinuousAssign(ca) => self.lower_cont_assign(ca),
            ModuleItem::Initial(i) => {
                let body = self.stmt(i.body());
                self.m.procs.push(ProcDef {
                    kind: ProcKind::Initial,
                    body,
                    span: h,
                });
            }
            ModuleItem::Always(a) => {
                let body = self.stmt(a.body());
                self.m.procs.push(ProcDef {
                    kind: ProcKind::Always,
                    body,
                    span: h,
                });
            }
            ModuleItem::ModuleInstantiation(mi) => self.lower_instantiation(mi),
            ModuleItem::GateInstantiation(gi) => self.lower_gate(gi),
            ModuleItem::Defparam(_) => self.unsupported(codes::UN0205, h, "`defparam`", "M2"),
            ModuleItem::GenerateRegion(_)
            | ModuleItem::LoopGenerate(_)
            | ModuleItem::IfGenerate(_)
            | ModuleItem::CaseGenerate(_)
            | ModuleItem::GenerateBlock(_) => self.unsupported(codes::UN0206, h, "generate", "M2"),
            ModuleItem::FunctionDecl(f) => self.lower_subr(f.syntax()),
            ModuleItem::TaskDecl(t) => self.lower_subr(t.syntax()),
        }
    }

    // ---- 宣言 ----

    /// 型の部分と unpacked の次元から [`HirType`] を作る。
    fn data_type<'t>(
        &mut self,
        dt: Option<DataType<'t>>,
        dims: impl Iterator<Item = Range<'t>>,
    ) -> HirType {
        let mut ty = match dt {
            Some(dt) => self.data_type_part(dt),
            None => HirType::implicit(),
        };
        for r in dims {
            let hr = self.range(r);
            ty.unpacked.push(hr);
        }
        ty
    }

    /// 型の部分 (unpacked の次元を除く)。同じノードは 1 回だけ下ろし、結果を共有する (`dt_cache`)。
    fn data_type_part(&mut self, dt: DataType<'_>) -> HirType {
        if let Some(t) = self.dt_cache.get(&dt.syntax().id()) {
            return t.clone();
        }
        let mut ty = HirType::implicit();
        {
            ty.span = dt.syntax().span();
            ty.base = match dt.keyword() {
                Some(Keyword::Reg) => BaseType::Reg,
                Some(Keyword::Integer) => BaseType::Integer,
                Some(Keyword::Time) => BaseType::Time,
                Some(Keyword::Real) => BaseType::Real,
                Some(Keyword::Realtime) => BaseType::Realtime,
                _ => BaseType::Implicit,
            };
            ty.signing = dt.signing();
            if ty.signing == Some(false) {
                let sp = self.span_of(dt.syntax());
                self.unsupported(
                    codes::UN0215,
                    sp,
                    "SystemVerilog `unsigned` in a declaration",
                    "M3",
                );
            }
            let mut rs = dt.ranges();
            if let Some(r) = rs.next() {
                ty.packed = Some(self.range(r));
            }
            if let Some(r) = rs.next() {
                let s = self.span_of(r.syntax());
                self.unsupported(
                    codes::UN0215,
                    s,
                    "SystemVerilog multiple packed dimensions",
                    "M3",
                );
            }
        }
        self.dt_cache.insert(dt.syntax().id(), ty.clone());
        ty
    }

    /// ネットの宣言・ポートに変数の型 (`real`、`integer` 等) を書いたら `SM0023` (§6.7、1364-2005 A.2.1.3)。
    pub(crate) fn check_net_data_type(&mut self, net: Option<Keyword>, dt: Option<DataType<'_>>) {
        if net.is_none() {
            return;
        }
        if let Some(dt) = dt
            && let Some(k) = dt.keyword()
        {
            let sp = self.span_of(dt.syntax());
            let n = format!("{k:?}").to_lowercase();
            self.error(
                codes::SM0023,
                sp,
                format!("a net cannot have the variable type `{n}`"),
            );
        }
    }

    fn range(&mut self, r: Range<'_>) -> HirRange {
        let span = self.span_of(r.syntax());
        let left = self.expr(r.left(), NameCtx::Value);
        let right = self.expr(r.right(), NameCtx::Value);
        HirRange { left, right, span }
    }

    /// 宣言子 1 個の型と初期値を入れる (パス 1 で宣言を作ったものだけ)。
    pub(crate) fn fill_declarator(&mut self, node: NodeRef<'_>, dt: Option<DataType<'_>>) {
        let Some(dd) = Declarator::cast(node) else {
            return;
        };
        let Some(&d) = self.node_decl.get(&node.id()) else {
            // 再宣言などで宣言を作らなかったもの。式だけ解決して診断を出す。
            if let Some(init) = dd.init() {
                self.expr(Some(init), NameCtx::Value);
            }
            return;
        };
        let ty = self.data_type(dt, dd.dims());
        self.m.decls[d].ty = ty;
        if let Some(init) = dd.init() {
            let i = self.expr(Some(init), NameCtx::Value);
            self.m.decls[d].init = Some(i);
        }
    }

    fn lower_param_decl(&mut self, pd: ParamDecl<'_>) {
        let saved = std::mem::replace(&mut self.in_param_decl, true);
        for decl in pd.declarators() {
            self.fill_declarator(decl, pd.data_type());
        }
        self.in_param_decl = saved;
    }

    fn lower_var_decl(&mut self, vd: VarDecl<'_>) {
        for decl in vd.declarators() {
            self.fill_declarator(decl, vd.data_type());
        }
    }

    fn lower_module_port_decl(&mut self, pd: PortDecl<'_>) {
        self.check_net_data_type(pd.net_type(), pd.data_type());
        for dd in pd.declarators() {
            let Some(&d) = self.node_decl.get(&dd.syntax().id()) else {
                continue;
            };
            let ty = self.data_type(pd.data_type(), dd.dims());
            if self.aux[d].has_data {
                if let DeclRole::Port { port_ty, .. } = &mut self.m.decls[d].role {
                    *port_ty = Some(ty);
                }
            } else {
                self.m.decls[d].ty = ty;
            }
            if let Some(init) = dd.init() {
                let i = self.expr(Some(init), NameCtx::Value);
                self.m.decls[d].init = Some(i);
            }
        }
    }

    /// 非 ANSI のポートの並び (§23.2.2.1)。並びの名前は本体の方向の宣言と対応付ける。
    fn lower_nonansi_ports(&mut self, md: ModuleDecl<'_>) {
        let mut used: Vec<bool> = vec![false; self.m.decls.len()];
        if self.m.port_style == PortStyle::NonAnsi
            && let Some(pl) = md.ports()
        {
            for p in pl.ports() {
                let span = self.span_of(p.syntax());
                self.here = span;
                let explicit = p.explicit_name().map(|t| self.tok_sym(t));
                let Some(e) = p.expr() else {
                    self.m.ports.push(PortDef {
                        name: explicit,
                        dir: PortDir::Input,
                        expr: None,
                        decl: None,
                        span,
                    });
                    continue;
                };
                let id = self.expr(Some(e), NameCtx::PortList);
                let mut roots = Vec::new();
                self.lvalue_roots(id, &mut roots);
                let mut dir: Option<PortDir> = None;
                for (d, sp) in &roots {
                    used[d.index()] = true;
                    let role_dir = match &self.m.decls[*d].role {
                        DeclRole::Port { dir: pd, .. } => Some(*pd),
                        _ => None,
                    };
                    match role_dir {
                        Some(pd) => {
                            if dir.is_some_and(|x| x != pd) {
                                self.error(
                                    codes::SM0010,
                                    span,
                                    "a port expression mixes declarations of different directions",
                                );
                            }
                            dir.get_or_insert(pd);
                        }
                        None => {
                            let n = self.name_str(self.m.decls[*d].name);
                            self.error(
                                codes::SM0010,
                                *sp,
                                format!(
                                    "port `{n}` has no direction declaration in the module body"
                                ),
                            );
                        }
                    }
                }
                let simple = match &self.m.exprs[id].kind {
                    ExprKind::Name(d) => Some(*d),
                    _ => None,
                };
                self.m.ports.push(PortDef {
                    name: explicit.or(simple.map(|d| self.m.decls[d].name)),
                    dir: dir.unwrap_or(PortDir::Input),
                    expr: Some(id),
                    decl: simple,
                    span,
                });
            }
        }
        // 方向を宣言したが並びに無い名前
        let ds: Vec<DeclId> = self.m.scopes[MODULE_SCOPE].decls.clone();
        for d in ds {
            if self.aux[d].has_port && !self.aux[d].ansi && !used[d.index()] {
                let n = self.name_str(self.m.decls[d].name);
                let s = self.m.decls[d].span;
                self.error(
                    codes::SM0010,
                    s,
                    format!("`{n}` is declared as a port but is not in the module's port list"),
                );
            }
        }
    }

    // ---- インスタンス ----

    fn lower_instantiation(&mut self, mi: ModuleInstantiation<'_>) {
        let Some(mt) = mi.module_name() else { return };
        let module = self.tok_sym(mt);
        let params = mi
            .param_values()
            .map(|pv| self.conns(pv.connections(), false));
        let delay = mi.delay().map(|d| self.span_of(d.syntax()));
        let strength = mi.strength().map(|s| self.span_of(s));
        for hi in mi.instances() {
            let span = self.span_of(hi.syntax());
            self.here = span;
            if let Some(a) = hi.array() {
                let sp = self.span_of(a.syntax());
                self.unsupported(codes::UN0204, sp, "an array of instances", "M2");
            }
            let name = hi.name().map(|t| self.tok_sym(t));
            let ports = self.conns(hi.connections(), true);
            self.m.instances.push(InstanceDef {
                module,
                module_span: mt.span(),
                name,
                span: hi.name().map_or(span, |t| t.span()),
                params: params.clone(),
                ports,
                delay,
                strength,
            });
        }
    }

    /// 接続の並び (§23.3.2、§23.10.2)。`ports` ならポートの接続 ([`NameCtx::ImplicitNet`]。§6.10)。
    fn conns<'t>(&mut self, it: impl Iterator<Item = Connection<'t>>, ports: bool) -> Conns {
        let mut ordered: Vec<Option<ExprId>> = Vec::new();
        let mut named: Vec<NamedConn> = Vec::new();
        // 名前 → 最初の接続の位置 (重複の検査。§23.3.2.2)。
        let mut seen: HashMap<Symbol, Span> = HashMap::new();
        let mut mixed = false;
        let ctx = if ports {
            NameCtx::ImplicitNet
        } else {
            NameCtx::Value
        };
        for c in it {
            match c {
                Connection::Ordered(o) => {
                    if !named.is_empty() {
                        mixed = true;
                    }
                    let e = o.expr();
                    let id = e.map(|x| self.expr(Some(x), ctx));
                    ordered.push(id);
                }
                Connection::Named(n) => {
                    if !ordered.is_empty() {
                        mixed = true;
                    }
                    if n.is_unsupported() {
                        continue;
                    }
                    let Some(t) = n.name() else { continue };
                    let name = self.tok_sym(t);
                    let e = n.expr();
                    let expr = e.map(|x| self.expr(Some(x), ctx));
                    if let Some(&ps) = seen.get(&name) {
                        let s = self.name_str(name);
                        self.diags.emit(
                            Diagnostic::error(format!("`{s}` is connected more than once"))
                                .with_code(codes::SM0012)
                                .with_label(Label::primary(t.span(), ""))
                                .with_label(Label::secondary(ps, "first connection")),
                        );
                    }
                    seen.entry(name).or_insert(t.span());
                    named.push(NamedConn {
                        name,
                        name_span: t.span(),
                        expr,
                        span: self.span_of(n.syntax()),
                    });
                }
            }
        }
        if mixed {
            let h = self.here;
            self.error(
                codes::SM0012,
                h,
                "ordered and named connections cannot be mixed in one list",
            );
        }
        if named.is_empty() {
            Conns::Ordered(ordered)
        } else {
            Conns::Named(named)
        }
    }

    // ---- 関数・タスク ----

    fn lower_subr(&mut self, node: NodeRef<'_>) {
        let Some(&s) = self.node_subr.get(&node.id()) else {
            return;
        };
        let sc = self.m.subrs[s].scope;
        self.scope = sc;
        self.cur_subr = Some(s);
        let kind = self.m.subrs[s].kind;
        let (ports, decls, body, ret_dt) = match kind {
            SubrKind::Function => {
                let f = FunctionDecl::cast(node).expect("FunctionDecl");
                (
                    f.ports(),
                    f.decls().collect::<Vec<_>>(),
                    f.stmts().next(),
                    f.return_type(),
                )
            }
            SubrKind::Task => {
                let t = TaskDecl::cast(node).expect("TaskDecl");
                (
                    t.ports(),
                    t.decls().collect::<Vec<_>>(),
                    t.stmts().next(),
                    None,
                )
            }
        };
        if let Some(r) = self.m.subrs[s].ret {
            let ty = self.data_type(ret_dt, std::iter::empty());
            self.m.decls[r].ty = ty;
        }
        if let Some(list) = ports {
            for (it, _, dt) in tf_effective(list) {
                let Some(&d) = self.node_decl.get(&it.syntax().id()) else {
                    continue;
                };
                self.m.decls[d].kind = Self::var_kind(dt);
                let ty = self.data_type(dt, it.dims());
                self.m.decls[d].ty = ty;
            }
        }
        for dn in decls {
            self.here = self.span_of(dn);
            match dn.kind() {
                SyntaxKind::PortDecl => {
                    let pd = PortDecl::cast(dn).expect("PortDecl");
                    if pd.net_type().is_some() {
                        let h = self.here;
                        self.error(
                            codes::SM0010,
                            h,
                            "a function or task argument cannot have a net type",
                        );
                    }
                    for dd in pd.declarators() {
                        let Some(&d) = self.node_decl.get(&dd.syntax().id()) else {
                            continue;
                        };
                        let ty = self.data_type(pd.data_type(), dd.dims());
                        if self.aux[d].has_data {
                            // `input [7:0] x; reg [7:0] x;`: 型は変数の宣言の側。方向の宣言の
                            // 型は範囲の一致の検査用に残す (§23.2.2.1 と同じ規則)。
                            if let DeclRole::SubrArg { port_ty, .. } = &mut self.m.decls[d].role {
                                *port_ty = Some(ty);
                            }
                        } else {
                            self.m.decls[d].ty = ty;
                        }
                    }
                }
                SyntaxKind::VarDecl => self.lower_var_decl(VarDecl::cast(dn).expect("VarDecl")),
                SyntaxKind::ParamDecl => {
                    self.lower_param_decl(ParamDecl::cast(dn).expect("ParamDecl"))
                }
                _ => {}
            }
        }
        self.here = self.m.subrs[s].decl_span;
        if kind == SubrKind::Function {
            self.check_function_form(s, body);
        }
        let b = self.stmt(body);
        self.m.subrs[s].body = b;
        debug_assert_ne!(self.m.subrs[s].body, NO_STMT);
        self.scope = MODULE_SCOPE;
        self.cur_subr = None;
    }

    /// Verilog-2005 の関数の形 (1364-2005 A.2.6、§10.4.1): 入力が 1 つ以上、引数は `input` だけ、
    /// 本体の文は `;` でない。外れるものは SystemVerilog の形なので `UN0214` (M3)。
    fn check_function_form(&mut self, s: SubrId, body: Option<AStmt<'_>>) {
        let span = self.m.subrs[s].span;
        let args = self.m.subrs[s].args.clone();
        let mut inputs = 0;
        for d in args {
            if let DeclRole::SubrArg { dir, .. } = self.m.decls[d].role {
                if dir == PortDir::Input {
                    inputs += 1;
                } else {
                    let sp = self.m.decls[d].span;
                    self.unsupported(
                        codes::UN0214,
                        sp,
                        "SystemVerilog `output`/`inout` function argument",
                        "M3",
                    );
                }
            }
        }
        if inputs == 0 {
            self.unsupported(
                codes::UN0214,
                span,
                "SystemVerilog function without input arguments",
                "M3",
            );
        }
        if let Some(b) = body
            && b.kind() == SyntaxKind::NullStmt
        {
            let sp = self.span_of(b.syntax());
            self.unsupported(
                codes::UN0214,
                sp,
                "SystemVerilog function whose body is a null statement",
                "M3",
            );
        }
    }

    pub(crate) fn in_function(&self) -> bool {
        self.cur_subr
            .is_some_and(|s| self.m.subrs[s].kind == SubrKind::Function)
    }

    // --------------------------------------------------------------------------------------------
    // 文
    // --------------------------------------------------------------------------------------------

    /// 文を変換する (無ければ `Error`)。
    pub(crate) fn stmt(&mut self, s: Option<AStmt<'_>>) -> StmtId {
        let Some(s) = s else {
            let h = self.here;
            return self.push_stmt(StmtKind::Error, h);
        };
        let span = self.span_of(s.syntax());
        let saved = self.here;
        self.here = span;
        let kind = self.stmt_kind(s, span);
        self.here = saved;
        self.push_stmt(kind, span)
    }

    fn stmt_kind(&mut self, s: AStmt<'_>, span: Span) -> StmtKind {
        match s.view() {
            StmtView::Null(_) => StmtKind::Null,
            StmtView::BlockingAssign(a) => {
                self.assign(a.lhs(), a.rhs(), a.intra_timing(), false, span)
            }
            StmtView::NonblockingAssign(a) => {
                self.assign(a.lhs(), a.rhs(), a.intra_timing(), true, span)
            }
            // §10.6 手続き的連続代入 (M2-T5、lower_m2.rs)
            StmtView::ProcAssign(a) => self.proc_cont(ProcContKind::Assign, a.assign()),
            StmtView::Force(f) => self.proc_cont(ProcContKind::Force, f.assign()),
            StmtView::Deassign(d) => self.proc_cont_end(ProcContKind::Assign, d.target()),
            StmtView::Release(r) => self.proc_cont_end(ProcContKind::Force, r.target()),
            StmtView::Disable(_) => {
                self.unsupported(codes::UN0209, span, "`disable`", "M2");
                StmtKind::Error
            }
            StmtView::Seq(b) => self.block(s.syntax(), b.stmts(), false),
            StmtView::Par(b) => self.stmt_par(b, span),
            StmtView::If(i) => self.stmt_if(i, span),
            StmtView::Case(c) => self.stmt_case(c),
            StmtView::For(f) => self.stmt_for(f),
            StmtView::While(w) => self.stmt_while(w),
            StmtView::Repeat(r) => self.stmt_repeat(r),
            StmtView::Forever(f) => self.stmt_forever(f),
            StmtView::TimingControl(t) => self.stmt_timing_control(t, span),
            StmtView::Wait(w) => self.stmt_wait(w, span),
            StmtView::EventTrigger(t) => {
                if self.in_function() {
                    self.unsupported(
                        codes::UN0217,
                        span,
                        "an event trigger `->` in a function",
                        "M3",
                    );
                }
                let target = self.expr(t.target(), NameCtx::Value);
                StmtKind::Trigger { target }
            }
            StmtView::Call(c) => self.call_stmt(c.call(), span),
        }
    }

    #[inline(never)]
    fn stmt_par(&mut self, b: svsim_syntax::ast::stmt::ParBlock<'_>, span: Span) -> StmtKind {
        if self.in_function() {
            self.error(
                codes::SM0016,
                span,
                "a function cannot contain `fork ... join`",
            );
        }
        self.block(b.syntax(), b.stmts(), true)
    }

    #[inline(never)]
    fn stmt_if(&mut self, i: svsim_syntax::ast::stmt::IfStmt<'_>, span: Span) -> StmtKind {
        // else-if の連鎖は再帰でたどらない (平らな arms にする)。
        let mut arms = Vec::new();
        let mut cur = i;
        let else_stmt = loop {
            let cond = self.expr(cur.cond(), NameCtx::Value);
            let body = self.stmt(cur.then_stmt());
            arms.push(IfArm { cond, body });
            match cur.else_stmt() {
                Some(e) => match e.view() {
                    StmtView::If(next) => {
                        self.here = self.span_of(e.syntax());
                        cur = next;
                    }
                    _ => break Some(self.stmt(Some(e))),
                },
                None => break None,
            }
        };
        self.here = span;
        StmtKind::If { arms, else_stmt }
    }

    #[inline(never)]
    fn stmt_case(&mut self, c: svsim_syntax::ast::stmt::CaseStmt<'_>) -> StmtKind {
        let kind = match c.case_kind() {
            Some(Keyword::Casez) => CaseKind::Casez,
            Some(Keyword::Casex) => CaseKind::Casex,
            _ => CaseKind::Case,
        };
        let sel = self.expr(c.selector(), NameCtx::Value);
        let mut items = Vec::new();
        let mut default_span: Option<Span> = None;
        for it in c.items() {
            let isp = self.span_of(it.syntax());
            let is_default = it.is_default();
            if is_default {
                if let Some(prev) = default_span {
                    self.diags.emit(
                        Diagnostic::error("a case statement has more than one `default`")
                            .with_code(codes::SM0013)
                            .with_label(Label::primary(isp, ""))
                            .with_label(Label::secondary(prev, "first `default`")),
                    );
                }
                default_span.get_or_insert(isp);
            }
            let labels: Vec<ExprId> = it
                .labels()
                .collect::<Vec<_>>()
                .into_iter()
                .map(|l| self.expr(Some(l), NameCtx::Value))
                .collect();
            let body = self.stmt(it.stmt());
            items.push(CaseItem {
                labels,
                is_default,
                body,
                span: isp,
            });
        }
        StmtKind::Case { kind, sel, items }
    }

    #[inline(never)]
    fn stmt_for(&mut self, f: svsim_syntax::ast::stmt::ForStmt<'_>) -> StmtKind {
        let init = self.var_assign(f.init());
        let cond = self.expr(f.cond(), NameCtx::Value);
        let step = self.var_assign(f.step());
        let body = self.stmt(f.body());
        StmtKind::For {
            init,
            cond,
            step,
            body,
        }
    }

    #[inline(never)]
    fn stmt_while(&mut self, w: svsim_syntax::ast::stmt::WhileStmt<'_>) -> StmtKind {
        let cond = self.expr(w.cond(), NameCtx::Value);
        let body = self.stmt(w.body());
        StmtKind::While { cond, body }
    }

    #[inline(never)]
    fn stmt_repeat(&mut self, r: svsim_syntax::ast::stmt::RepeatStmt<'_>) -> StmtKind {
        let count = self.expr(r.count(), NameCtx::Value);
        let body = self.stmt(r.body());
        StmtKind::Repeat { count, body }
    }

    #[inline(never)]
    fn stmt_forever(&mut self, f: svsim_syntax::ast::stmt::ForeverStmt<'_>) -> StmtKind {
        let body = self.stmt(f.body());
        StmtKind::Forever { body }
    }

    #[inline(never)]
    fn stmt_timing_control(
        &mut self,
        t: svsim_syntax::ast::stmt::TimingControlStmt<'_>,
        span: Span,
    ) -> StmtKind {
        if self.in_function() {
            self.error(
                codes::SM0016,
                span,
                "a function cannot contain timing controls",
            );
        }
        let Some(control) = t.control().and_then(|c| self.timing(c)) else {
            self.stmt(t.stmt());
            return StmtKind::Error;
        };
        let body = self.stmt(t.stmt());
        self.check_wait_auto(&control, Some(body));
        StmtKind::Timed { control, body }
    }

    #[inline(never)]
    fn stmt_wait(&mut self, w: svsim_syntax::ast::stmt::WaitStmt<'_>, span: Span) -> StmtKind {
        if self.in_function() {
            self.error(codes::SM0016, span, "a function cannot contain `wait`");
        }
        let cond = self.expr(w.cond(), NameCtx::Value);
        if let Some((d, sp)) = self.find_auto(cond) {
            self.auto_wait_un(d, sp);
        }
        let body = self.stmt(w.body());
        StmtKind::Wait { cond, body }
    }

    fn block<'t>(
        &mut self,
        node: NodeRef<'t>,
        stmts: impl Iterator<Item = AStmt<'t>>,
        par: bool,
    ) -> StmtKind {
        let scope = self.node_scope.get(&node.id()).copied();
        let saved = self.scope;
        if let Some(sc) = scope {
            self.scope = sc;
            // 局所の宣言の型・初期値
            for dn in node.child_nodes().filter(|n| n.kind().is_decl()) {
                match dn.kind() {
                    SyntaxKind::VarDecl => self.lower_var_decl(VarDecl::cast(dn).expect("VarDecl")),
                    SyntaxKind::ParamDecl => {
                        self.lower_param_decl(ParamDecl::cast(dn).expect("ParamDecl"))
                    }
                    _ => {}
                }
            }
        }
        let stmts: Vec<StmtId> = stmts
            .collect::<Vec<_>>()
            .into_iter()
            .map(|s| self.stmt(Some(s)))
            .collect();
        self.scope = saved;
        StmtKind::Block { scope, par, stmts }
    }

    fn var_assign(&mut self, va: Option<VariableAssign<'_>>) -> StmtId {
        let span = va.map_or(self.here, |v| self.span_of(v.syntax()));
        let kind = match va {
            Some(v) => self.assign(v.lhs(), v.rhs(), None, false, span),
            None => StmtKind::Error,
        };
        self.push_stmt(kind, span)
    }

    fn assign(
        &mut self,
        l: Option<AExpr<'_>>,
        r: Option<AExpr<'_>>,
        timing: Option<NodeRef<'_>>,
        nonblocking: bool,
        span: Span,
    ) -> StmtKind {
        let lhs = self.expr(l, NameCtx::Value);
        let timing = timing.and_then(|t| {
            if self.in_function() {
                self.error(
                    codes::SM0016,
                    span,
                    "a function cannot contain timing controls",
                );
            }
            if t.kind() == SyntaxKind::RepeatEventControl {
                let sp = self.span_of(t);
                self.unsupported(
                    codes::UN0210,
                    sp,
                    "intra-assignment `repeat` event control",
                    "M2",
                );
            } else if nonblocking && t.kind() != SyntaxKind::Delay {
                let sp = self.span_of(t);
                self.unsupported(
                    codes::UN0210,
                    sp,
                    "intra-assignment event control in a nonblocking assignment",
                    "M2",
                );
            }
            self.timing(t)
        });
        if let Some(tm) = &timing {
            self.check_wait_auto(tm, None);
        }
        let rhs = self.expr(r, NameCtx::Value);
        self.check_lvalue(lhs, true);
        if nonblocking && self.in_function() {
            self.unsupported(
                codes::UN0217,
                span,
                "a nonblocking assignment in a function",
                "M3",
            );
        }
        if nonblocking {
            let mut roots = Vec::new();
            self.lvalue_roots(lhs, &mut roots);
            for (d, sp) in roots {
                if self.m.decls[d].lifetime == Lifetime::Automatic {
                    let n = self.name_str(self.m.decls[d].name);
                    self.error(
                        codes::SM0015,
                        sp,
                        format!(
                            "automatic variable `{n}` cannot be written by a nonblocking assignment"
                        ),
                    );
                }
            }
        }
        StmtKind::Assign {
            lhs,
            rhs,
            nonblocking,
            timing,
        }
    }

    /// タイミング制御のノード (`Delay`・`EventControl`・`ImplicitEventControl`・`RepeatEventControl`)。
    fn timing(&mut self, n: NodeRef<'_>) -> Option<Timing> {
        match n.kind() {
            SyntaxKind::Delay => {
                let d = Delay::cast(n)?;
                let vals: Vec<Option<AExpr<'_>>> = d.values().collect();
                if vals.len() > 1 {
                    let sp = self.span_of(n);
                    self.error(
                        codes::SM0014,
                        sp,
                        "a procedural delay must have exactly one value",
                    );
                }
                let v = vals.into_iter().next().flatten();
                Some(Timing::Delay(self.expr(v, NameCtx::Value)))
            }
            SyntaxKind::EventControl => {
                let ec = EventControl::cast(n)?;
                Some(Timing::Event(self.event_items(ec)))
            }
            SyntaxKind::ImplicitEventControl => Some(Timing::Implicit),
            SyntaxKind::RepeatEventControl => {
                let rc = RepeatEventControl::cast(n)?;
                let count = self.expr(rc.count(), NameCtx::Value);
                let events = match rc.event().and_then(EventControl::cast) {
                    Some(ec) => self.event_items(ec),
                    None => Vec::new(),
                };
                Some(Timing::Repeat { count, events })
            }
            _ => None,
        }
    }

    fn event_items(&mut self, ec: EventControl<'_>) -> Vec<EventItem> {
        let mut out = Vec::new();
        for ev in ec.events() {
            let span = self.span_of(ev.syntax());
            let edge = match ev.edge() {
                EdgeKind::Posedge => Edge::Pos,
                EdgeKind::Negedge => Edge::Neg,
                EdgeKind::Any | EdgeKind::Edge => Edge::Any,
            };
            let expr = self.expr(ev.expr(), NameCtx::Value);
            out.push(EventItem { edge, expr, span });
        }
        if out.is_empty()
            && let Some(e) = ec.named_event()
        {
            let span = self.span_of(e.syntax());
            let expr = self.expr(Some(e), NameCtx::Value);
            out.push(EventItem {
                edge: Edge::Any,
                expr,
                span,
            });
        }
        out
    }

    // ---- 呼び出しの文 ----

    fn call_stmt(&mut self, call: Option<AExpr<'_>>, span: Span) -> StmtKind {
        match call {
            Some(AExpr::SystemCall(sc)) => self.sys_task_stmt(sc, span),
            Some(AExpr::Call(c)) => {
                let callee = match c.callee() {
                    Some(AExpr::Name(n)) => n.name().and_then(|t| self.callee_by_name(t)),
                    Some(AExpr::HierName(h)) => Some(self.callee_hier(h)),
                    _ => None,
                };
                let args = self.call_args(c.args());
                self.task_call(callee, args, span)
            }
            Some(AExpr::Name(n)) => {
                let callee = n.name().and_then(|t| self.callee_by_name(t));
                self.task_call(callee, Vec::new(), span)
            }
            Some(AExpr::HierName(h)) => {
                let callee = Some(self.callee_hier(h));
                self.task_call(callee, Vec::new(), span)
            }
            _ => StmtKind::Error,
        }
    }

    fn task_call(&mut self, callee: Option<Callee>, args: Vec<ExprId>, span: Span) -> StmtKind {
        let Some(callee) = callee else {
            return StmtKind::Error;
        };
        if let Callee::Subr(s) = callee {
            match self.m.subrs[s].kind {
                SubrKind::Function => {
                    self.unsupported(
                        codes::UN0214,
                        span,
                        "calling a function as a statement (SystemVerilog)",
                        "M3",
                    );
                    return StmtKind::Error;
                }
                SubrKind::Task => {
                    if self.in_function() {
                        self.error(codes::SM0017, span, "a function cannot enable a task");
                    }
                    // output/inout の実引数は代入の左辺と同じ規則 (§13.3: 値を書き戻す。§10.4)。
                    let formals = self.m.subrs[s].args.clone();
                    for (a, f) in args.iter().zip(formals) {
                        if let DeclRole::SubrArg { dir, .. } = self.m.decls[f].role
                            && dir != PortDir::Input
                        {
                            self.check_lvalue(*a, true);
                        }
                    }
                }
            }
        }
        // 階層名で呼ぶタスク (`Callee::Hier`) は相手が分からないので、関数の中からの呼び出し
        // (SM0017) と output/inout の実引数の検査はエラボが行う (T12 への申し送り)。
        StmtKind::TaskCall { callee, args }
    }

    fn sys_task_stmt(&mut self, sc: SystemCallExpr<'_>, span: Span) -> StmtKind {
        let name = sc
            .name()
            .map(|t| String::from_utf8_lossy(t.text(self.sm)).into_owned())
            .unwrap_or_default();
        if let Some(task) = SysTaskId::from_name(&name) {
            let info = task.info();
            if let Support::Unsupported { until } = info.support {
                self.unsupported(codes::UN0213, span, &format!("system task `{name}`"), until);
                return StmtKind::Error;
            }
            // no-op のタスク (`$fsdbDumpvars(0, tb)` 等、PLAN §10.4) の引数はスコープ・信号の名前で
            // ありうるので、解決できない名前を診断しない (スコープ引数として下ろす)。
            let all_scope = info.support == Support::NoOp;
            let args = self.sys_args(sc.args(), &info.args, &name, span, all_scope);
            if matches!(info.exec, TaskExec::Strobe | TaskExec::Monitor) {
                for a in args.iter().flatten() {
                    if let Some((d, sp)) = self.find_auto(*a) {
                        let n = self.name_str(self.m.decls[d].name);
                        self.error(
                            codes::SM0015,
                            sp,
                            format!("automatic variable `{n}` cannot be an argument of `{name}`"),
                        );
                    }
                }
            }
            return StmtKind::SysTask { task, args };
        }
        if SysFuncId::from_name(&name).is_some() {
            self.diags.emit(
                Diagnostic::warning(format!(
                    "system function `{name}` is called as a task; its value is discarded"
                ))
                .with_code(codes::SM0021)
                .with_label(Label::primary(span, "")),
            );
            let e = self.expr(Some(AExpr::SystemCall(sc)), NameCtx::Value);
            return StmtKind::ExprStmt(e);
        }
        self.unsupported(
            codes::UN0213,
            span,
            &format!("unknown system task `{name}`"),
            "a later milestone",
        );
        StmtKind::Error
    }

    /// システムタスク・関数の引数 (個数の検査と、スコープ引数の文脈)。
    fn sys_args(
        &mut self,
        list: Option<ArgList<'_>>,
        rule: &ArgRule,
        name: &str,
        span: Span,
        all_scope: bool,
    ) -> Vec<Option<ExprId>> {
        let args: Vec<Option<AExpr<'_>>> = list.map(|l| l.args().collect()).unwrap_or_default();
        if !rule.accepts_count(args.len()) {
            self.error(
                codes::SM0019,
                span,
                format!("wrong number of arguments ({}) for `{name}`", args.len()),
            );
        }
        args.into_iter()
            .enumerate()
            .map(|(i, a)| {
                let ctx = if all_scope || rule.kind_of(i) == Some(ArgKind::ScopeOrSignal) {
                    NameCtx::ScopeArg
                } else {
                    NameCtx::Value
                };
                a.map(|x| self.expr(Some(x), ctx))
            })
            .collect()
    }

    /// 利用者の関数・タスクの引数。空の引数は `SM0020`。
    fn call_args(&mut self, list: Option<ArgList<'_>>) -> Vec<ExprId> {
        let Some(list) = list else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for a in list.args().collect::<Vec<_>>() {
            match a {
                Some(e) => out.push(self.expr(Some(e), NameCtx::Value)),
                None => {
                    let sp = self.span_of(list.syntax());
                    if !list.syntax().has_error() {
                        self.error(
                            codes::SM0020,
                            sp,
                            "an argument of a function or task call cannot be empty",
                        );
                    }
                    out.push(self.error_expr());
                }
            }
        }
        out
    }

    // --------------------------------------------------------------------------------------------
    // 式
    // --------------------------------------------------------------------------------------------

    /// 式を変換する (無ければ `Error`)。
    ///
    /// 式の木の深さ (`max_expr_depth`) だけ再帰するので、再帰の経路 (`expr` → 種類ごとの関数 →
    /// `expr`) のフレームを小さく保つ: `expr` は振り分けだけを行い、種類ごとの処理は
    /// `#[inline(never)]` の関数に分ける (実測値は `tests/lower_stack.rs`)。
    pub(crate) fn expr(&mut self, e: Option<AExpr<'_>>, ctx: NameCtx) -> ExprId {
        let Some(e) = e else {
            return self.error_expr();
        };
        // 子の文脈: 非 ANSI のポートの並びの中は前方参照の規則を見ない。それ以外は値。
        let sub = if ctx == NameCtx::PortList {
            NameCtx::PortList
        } else {
            NameCtx::Value
        };
        match e {
            AExpr::Paren(p) => self.expr(p.inner(), ctx),
            AExpr::Binary(b) => self.expr_binary(b, sub),
            AExpr::Cond(c) => self.expr_cond(c, sub),
            AExpr::Unary(u) => self.expr_unary(u, sub),
            _ => self.expr_other(e, ctx, sub),
        }
    }

    #[inline(never)]
    fn expr_binary(&mut self, b: BinaryExpr<'_>, sub: NameCtx) -> ExprId {
        let span = self.span_of(b.syntax());
        let kind = match b.op_punct().and_then(binary_op) {
            Some(op) => {
                let lhs = self.expr(b.lhs(), sub);
                let rhs = self.expr(b.rhs(), sub);
                ExprKind::Binary { op, lhs, rhs }
            }
            None => self.unknown_op(b.syntax(), span),
        };
        self.push_expr(kind, span)
    }

    #[inline(never)]
    fn expr_cond(&mut self, c: CondExpr<'_>, sub: NameCtx) -> ExprId {
        let span = self.span_of(c.syntax());
        let cond = self.expr(c.cond(), sub);
        let then_e = self.expr(c.then_expr(), sub);
        let else_e = self.expr(c.else_expr(), sub);
        self.push_expr(
            ExprKind::Cond {
                cond,
                then_e,
                else_e,
            },
            span,
        )
    }

    #[inline(never)]
    fn expr_unary(&mut self, u: UnaryExpr<'_>, sub: NameCtx) -> ExprId {
        let span = self.span_of(u.syntax());
        let kind = match u.op_punct().and_then(unary_op) {
            Some(op) => {
                let arg = self.expr(u.operand(), sub);
                ExprKind::Unary { op, arg }
            }
            None => self.unknown_op(u.syntax(), span),
        };
        self.push_expr(kind, span)
    }

    #[inline(never)]
    fn expr_other(&mut self, e: AExpr<'_>, ctx: NameCtx, sub: NameCtx) -> ExprId {
        let span = self.span_of(e.syntax());
        // 連結・複製・選択の中の文脈: 暗黙のネットの位置はここにも及ぶ (§6.10)。
        let inner = if ctx == NameCtx::ImplicitNet {
            ctx
        } else {
            sub
        };
        let kind = match e {
            AExpr::Name(n) => match n.name() {
                Some(t) => self.name_value(t, ctx),
                None => ExprKind::Error,
            },
            AExpr::HierName(h) => self.hier_value(h, ctx),
            AExpr::Literal(l) => self.literal(l, span),
            AExpr::MinTypMax(m) => {
                let min = self.expr(m.min(), sub);
                let typ = self.expr(m.typ(), sub);
                let max = self.expr(m.max(), sub);
                ExprKind::MinTypMax { min, typ, max }
            }
            AExpr::Concat(c) => {
                let items: Vec<AExpr<'_>> = c.items().collect();
                ExprKind::Concat(
                    items
                        .into_iter()
                        .map(|x| self.expr(Some(x), inner))
                        .collect(),
                )
            }
            AExpr::Replicate(r) => {
                let count = self.expr(r.count(), sub);
                let items: Vec<AExpr<'_>> =
                    r.concat().map(|c| c.items().collect()).unwrap_or_default();
                ExprKind::Repl {
                    count,
                    items: items
                        .into_iter()
                        .map(|x| self.expr(Some(x), inner))
                        .collect(),
                }
            }
            AExpr::Index(i) => {
                let base = self.expr(i.base(), inner);
                let index = self.expr(i.index(), inner);
                ExprKind::Index { base, index }
            }
            AExpr::PartSelect(p) => {
                let kind = match p.op().map(|t| t.kind()) {
                    Some(TokenKind::Punct(Punct::PlusColon)) => SliceKind::PlusIdx,
                    Some(TokenKind::Punct(Punct::MinusColon)) => SliceKind::MinusIdx,
                    _ => SliceKind::Fixed,
                };
                let base = self.expr(p.base(), inner);
                let left_ctx = match kind {
                    SliceKind::Fixed => sub,
                    SliceKind::PlusIdx | SliceKind::MinusIdx => inner,
                };
                let left = self.expr(p.left(), left_ctx);
                let right = self.expr(p.right(), sub);
                ExprKind::Slice {
                    base,
                    kind,
                    left,
                    right,
                }
            }
            AExpr::Call(c) => self.call_expr(c, span),
            AExpr::SystemCall(s) => self.sys_call_expr(s, span),
            // 振り分け済み (expr)
            AExpr::Paren(_) | AExpr::Binary(_) | AExpr::Cond(_) | AExpr::Unary(_) => {
                return self.expr(Some(e), ctx);
            }
        };
        self.push_expr(kind, span)
    }

    fn call_expr(&mut self, c: CallExpr<'_>, span: Span) -> ExprKind {
        let callee = match c.callee() {
            Some(AExpr::Name(n)) => n.name().and_then(|t| self.callee_by_name(t)),
            Some(AExpr::HierName(h)) => Some(self.callee_hier(h)),
            _ => None,
        };
        let args = self.call_args(c.args());
        match callee {
            Some(Callee::Subr(s)) if self.m.subrs[s].kind == SubrKind::Task => {
                let n = self.name_str(self.m.subrs[s].name);
                self.error(
                    codes::SM0009,
                    span,
                    format!("task `{n}` cannot be called in an expression"),
                );
                ExprKind::Error
            }
            Some(callee) => ExprKind::Call { callee, args },
            None => ExprKind::Error,
        }
    }

    fn unknown_op(&mut self, n: NodeRef<'_>, span: Span) -> ExprKind {
        if !n.has_error() {
            self.unsupported(codes::UN0215, span, "this operator", "M3");
        }
        ExprKind::Error
    }

    /// リテラル (§5.7〜§5.9)。基数付きの数値のほかは 1 トークン。使わなかったトークンは誤りにする
    /// (黙って捨てると値が変わる)。
    fn literal(&mut self, l: LiteralExpr<'_>, span: Span) -> ExprKind {
        let sm = self.sm;
        let toks: Vec<TokenRef<'_>> = l.tokens().collect();
        let text = |t: &TokenRef<'_>| String::from_utf8_lossy(t.text(sm)).into_owned();
        let Some(first) = toks.first() else {
            return ExprKind::Error;
        };
        if l.is_based() {
            return self.based_literal(&toks, span);
        }
        if let Some(extra) = toks.get(1) {
            let t = text(extra);
            self.error(
                codes::SM0036,
                extra.span(),
                format!("unexpected `{t}` in a literal (§5.7.1)"),
            );
            return ExprKind::Error;
        }
        match first.kind() {
            TokenKind::UnsizedDecimal => {
                ExprKind::IntLit(Box::new(IntLit::Decimal(text(first).into())))
            }
            // 遅延 `#` の直下の `IntSize` 1 トークン (`#1 'h5` の `1`。M1-T6e)。値は 10 進の
            // 符号なし整数 (unsigned_number、A.8.7) なので、サイズなしの `'d` として読む。
            TokenKind::IntSize => ExprKind::IntLit(Box::new(IntLit::Based {
                size: None,
                base: "'d".into(),
                digits: text(first).into(),
            })),
            TokenKind::RealLit => {
                let t = text(first);
                let s: String = t.chars().filter(|c| *c != '_').collect();
                match s.parse::<f64>() {
                    Ok(value) => ExprKind::RealLit {
                        value,
                        text: t.into_boxed_str(),
                    },
                    Err(_) => ExprKind::Error,
                }
            }
            TokenKind::StringLit => {
                let raw = first.text(sm);
                if raw.starts_with(b"\"\"\"") {
                    self.unsupported(
                        codes::UN0215,
                        span,
                        "SystemVerilog triple-quoted string",
                        "M3",
                    );
                    return ExprKind::Error;
                }
                let inner = if raw.len() >= 2 {
                    &raw[1..raw.len() - 1]
                } else {
                    &[][..]
                };
                ExprKind::StrLit(inner.into())
            }
            TokenKind::TimeLit => {
                self.unsupported(codes::UN0215, span, "SystemVerilog time literal", "M3");
                ExprKind::Error
            }
            TokenKind::UnbasedUnsized => {
                self.unsupported(
                    codes::UN0215,
                    span,
                    "SystemVerilog unbased unsized literal",
                    "M3",
                );
                ExprKind::Error
            }
            _ => ExprKind::Error,
        }
    }

    /// 基数付きの数値 `[size] base digits` (§5.7.1)。
    ///
    /// 部品はマクロ展開でばらばらのトークンになることがある (`` `W'h`V``、`` 4'`B``) ので、`'` から後ろの
    /// 綴りをつないでから基数と桁に分ける。桁の並びの中に空白があるもの (`` 8'h `A `B``) は誤り。
    fn based_literal(&mut self, toks: &[TokenRef<'_>], span: Span) -> ExprKind {
        let sm = self.sm;
        let text = |t: &TokenRef<'_>| String::from_utf8_lossy(t.text(sm)).into_owned();
        let (size, rest) = match toks {
            [t, rest @ ..]
                if matches!(t.kind(), TokenKind::IntSize | TokenKind::UnsizedDecimal) =>
            {
                (Some(text(t)), rest)
            }
            _ => (None, toks),
        };
        // 空白の無いところでつないだ綴り。先頭は `'` で始まる基数。
        let mut words: Vec<String> = Vec::new();
        for (i, t) in rest.iter().enumerate() {
            let glued = t
                .leading_trivia()
                .iter()
                .all(|x| x.kind == TriviaKind::MacroUsage);
            match words.last_mut() {
                Some(w) if glued && i > 0 => w.push_str(&text(t)),
                _ => words.push(text(t)),
            }
        }
        let head = words.first().map_or("", String::as_str);
        let signed = head[1.min(head.len())..].starts_with(['s', 'S']);
        let n = if signed { 3 } else { 2 }.min(head.len());
        let (Some(base), Some(tail)) = (head.get(..n), head.get(n..)) else {
            return ExprKind::Error; // 字句解析の誤り (英数字でない)
        };
        let base_ok = base.len() == n
            && base.starts_with('\'')
            && base.ends_with(['b', 'B', 'o', 'O', 'd', 'D', 'h', 'H']);
        let digits = match (tail, &words[1.min(words.len())..]) {
            ("", [d]) => Some(d.as_str()),
            ("", _) => None,
            (d, []) => Some(d),
            _ => None,
        };
        let Some(digits) = digits.filter(|_| base_ok) else {
            // `'b` の後に桁が無いものは構文解析が診断済み。
            let diagnosed = matches!(rest, [t] if t.kind() == TokenKind::IntBase);
            if !diagnosed {
                let all = words.join(" ");
                self.error(
                    codes::SM0036,
                    span,
                    format!("`{all}` is not a base followed by one group of digits (§5.7.1)"),
                );
            }
            return ExprKind::Error;
        };
        // 1 トークンの桁は字句解析が検査済み (`LX0004`)。サイズの誤りは型検査が診断する。
        let lexed = matches!(rest, [_, d] if d.kind() == TokenKind::IntDigits);
        if !lexed
            && let Err(e) = crate::typeck::parse_lit_based(None, base, digits)
            && !matches!(e, LiteralError::TooWide { .. })
        {
            self.error(
                codes::SM0036,
                span,
                format!("invalid based number `{base}{digits}`: {e} (§5.7.1)"),
            );
            return ExprKind::Error;
        }
        ExprKind::IntLit(Box::new(IntLit::Based {
            size: size.map(String::into_boxed_str),
            base: base.into(),
            digits: digits.into(),
        }))
    }

    fn sys_call_expr(&mut self, s: SystemCallExpr<'_>, span: Span) -> ExprKind {
        let name = s
            .name()
            .map(|t| String::from_utf8_lossy(t.text(self.sm)).into_owned())
            .unwrap_or_default();
        if let Some(func) = SysFuncId::from_name(&name) {
            let info = func.info();
            if let Support::Unsupported { until } = info.support {
                self.unsupported(
                    codes::UN0213,
                    span,
                    &format!("system function `{name}`"),
                    until,
                );
                return ExprKind::Error;
            }
            let args = self.sys_args(s.args(), &info.args, &name, span, false);
            return ExprKind::SysCall { func, args };
        }
        if SysTaskId::from_name(&name).is_some() {
            self.error(
                codes::SM0009,
                span,
                format!("system task `{name}` cannot be used in an expression"),
            );
            return ExprKind::Error;
        }
        self.unsupported(
            codes::UN0213,
            span,
            &format!("unknown system function `{name}`"),
            "a later milestone",
        );
        ExprKind::Error
    }

    // ---- 名前 ----

    /// 単純な名前の値 (`resolve.rs` の前方参照の規則と暗黙のネット)。
    fn name_value(&mut self, t: TokenRef<'_>, ctx: NameCtx) -> ExprKind {
        let sym = self.tok_sym(t);
        let pos = Self::tok_pos(t);
        let span = t.span();
        let found = if ctx == NameCtx::PortList {
            self.m.lookup(self.scope, sym)
        } else {
            self.lookup_at(self.scope, sym, pos)
        };
        match found {
            Some(ScopeItem::Decl(d)) => {
                if self.aux[d].pos > pos && ctx != NameCtx::PortList {
                    let n = self.name_str(sym);
                    let dspan = self.m.decls[d].span;
                    if ctx == NameCtx::ImplicitNet {
                        // §6.10: ここで暗黙のネットになり、後の明示的な宣言は再宣言。
                        self.diags.emit(
                            Diagnostic::error(format!(
                                "`{n}` is declared after its implicit declaration as a net"
                            ))
                            .with_code(codes::SM0004)
                            .with_label(Label::primary(dspan, "explicit declaration"))
                            .with_label(Label::secondary(span, "implicitly declared here")),
                        );
                    } else {
                        // R-5: 宣言より前の参照。関数・タスクの本体からモジュールの変数を参照する
                        // 場合も同じ (文字の順で判定)。[要VCS確認 V-47]
                        self.diags.emit(
                            Diagnostic::error(format!("`{n}` is used before its declaration"))
                                .with_code(codes::SM0002)
                                .with_label(Label::primary(span, "used here"))
                                .with_label(Label::secondary(dspan, "declared here")),
                        );
                    }
                }
                ExprKind::Name(d)
            }
            Some(other) => {
                if ctx == NameCtx::ScopeArg {
                    return ExprKind::HierName(Box::new(HierPath {
                        segs: vec![HierSeg { name: sym, span }],
                        first_instance: match other {
                            ScopeItem::Instance(k) => Some(k),
                            _ => None,
                        },
                    }));
                }
                let n = self.name_str(sym);
                self.error(
                    codes::SM0007,
                    span,
                    format!("`{n}` is not a variable, net, parameter or event"),
                );
                ExprKind::Error
            }
            None => match ctx {
                NameCtx::ImplicitNet => self.implicit_net(sym, span, pos),
                NameCtx::ScopeArg => ExprKind::HierName(Box::new(HierPath {
                    segs: vec![HierSeg { name: sym, span }],
                    first_instance: None,
                })),
                NameCtx::PortList => {
                    let n = self.name_str(sym);
                    self.error(
                        codes::SM0010,
                        span,
                        format!("port `{n}` is not declared in the module body"),
                    );
                    ExprKind::Error
                }
                NameCtx::Value => {
                    // 診断はモジュールの終わり (`report_undeclared`) で出す: 後で暗黙のネットになる
                    // 名前なら「宣言前の使用」にする。
                    self.undeclared
                        .push((self.scope, sym, span, self.in_param_decl));
                    ExprKind::Error
                }
            },
        }
    }

    /// 位置 `pos` の単純名の探索 (§23.9)。内側のスコープから外側へ探し、そのスコープで `pos` より
    /// 後に宣言される変数・ネット・パラメータ・イベントは「その位置ではまだ宣言されていない」ものとして
    /// 飛ばし、外側を探し続ける (M1-T30 M-b。ivtest br961: 関数の戻り値の範囲の `w` は、後で宣言される
    /// 同名の引数ではなくモジュールの `localparam w`)。どの外側にも無ければ、最初に見つけた後の宣言を
    /// 返す (呼び出し側が R-5 の `SM0002` にする)。関数・タスク・ブロック・インスタンスの名前は位置に
    /// よらない (前方参照してよい) ので、見つけた時点で返す。
    fn lookup_at(&self, mut scope: ScopeId, sym: Symbol, pos: u32) -> Option<ScopeItem> {
        let mut later = None;
        loop {
            let s = &self.m.scopes[scope];
            match s.get(sym) {
                Some(ScopeItem::Decl(d)) if self.aux[d].pos > pos => {
                    later.get_or_insert(ScopeItem::Decl(d));
                }
                Some(it) => return Some(it),
                None => {}
            }
            match s.parent {
                Some(p) => scope = p,
                None => return later,
            }
        }
    }

    /// 値の文脈で解決できなかった単純名の診断 (モジュールの終わりに呼ぶ)。後で暗黙のネットとして
    /// 宣言された名前なら `SM0002` (暗黙の宣言より前の使用。[要VCS確認 V-47])、それ以外は `SM0001`。
    /// `specparams` の名前 ([`Self::specparam_names`]) は `SM0001` ではなく、パラメータの宣言の中なら
    /// `SM0024` (§6.20.5: パラメータに specparam を代入してはならない)、それ以外は `UN0220`。
    fn report_undeclared(&mut self, specparams: &[Symbol]) {
        for (scope, sym, span, in_param) in std::mem::take(&mut self.undeclared) {
            let n = self.name_str(sym);
            match self.m.lookup(scope, sym) {
                None if in_param && specparams.contains(&sym) => self.error(
                    codes::SM0024,
                    span,
                    format!("the specparam `{n}` cannot be used in a parameter declaration (§6.20.5)"),
                ),
                None if specparams.contains(&sym) => self.error(
                    codes::UN0220,
                    span,
                    format!(
                        "a reference to the specparam `{n}` is not supported: `specify` blocks and \
                         `specparam` declarations are read and ignored (§6.20.5, §30; PLAN §0 non-goal)"
                    ),
                ),
                Some(ScopeItem::Decl(d)) if self.m.decls[d].implicit => {
                    let dspan = self.m.decls[d].span;
                    self.diags.emit(
                        Diagnostic::error(format!(
                            "`{n}` is used before its implicit declaration as a net"
                        ))
                        .with_code(codes::SM0002)
                        .with_label(Label::primary(span, "used here"))
                        .with_label(Label::secondary(dspan, "implicitly declared here")),
                    );
                }
                _ => self.error(codes::SM0001, span, format!("`{n}` is not declared")),
            }
        }
    }

    /// 暗黙のネットを宣言する (§6.10)。
    fn implicit_net(&mut self, sym: Symbol, span: Span, pos: u32) -> ExprKind {
        match self.m.default_nettype {
            NetTypeOrNone::None => {
                let n = self.name_str(sym);
                self.error(
                    codes::SM0005,
                    span,
                    format!("`{n}` is not declared (`default_nettype is none)"),
                );
                ExprKind::Error
            }
            NetTypeOrNone::Net(k) => {
                if let Some(&gs) = self.gate_names.get(&sym) {
                    // ゲートのインスタンスの名前をネットとして使った (§3.13)。
                    self.redeclared_at(sym, span, gs);
                    return ExprKind::Error;
                }
                let d = self.new_decl(
                    MODULE_SCOPE,
                    sym,
                    span,
                    DeclKind::Net(k),
                    DeclRole::Plain,
                    pos,
                    true,
                );
                let _ = self.m.scopes[MODULE_SCOPE].insert(sym, ScopeItem::Decl(d));
                self.m.scopes[MODULE_SCOPE].decls.push(d);
                ExprKind::Name(d)
            }
        }
    }

    fn hier_path(&mut self, h: HierNameExpr<'_>) -> Vec<HierSeg> {
        h.segments()
            .collect::<Vec<_>>()
            .into_iter()
            .map(|t| HierSeg {
                name: self.tok_sym(t),
                span: t.span(),
            })
            .collect()
    }

    /// 階層名の値。先頭がこのモジュールの名前付きブロック・関数・タスクなら中をたどって宣言に
    /// 解決し、インスタンスや未知の名前ならエラボに回す (§23.6)。
    ///
    /// たどる途中のスコープ (先頭を含む) が automatic (automatic の関数・タスクとその中のブロック) なら
    /// `SM0022` (§13.3.1、§13.4.2: automatic の項目は階層名で参照できない)。その関数・タスク自身の
    /// 中からの階層名の参照も禁止する (単純名なら良い)。
    ///
    /// `ctx` が [`NameCtx::ScopeArg`] (システムタスクのスコープ引数、no-op のタスクの引数) なら、
    /// 解決できない・宣言でないものは診断せずに [`ExprKind::HierName`] にしてエラボに回す。
    fn hier_value(&mut self, h: HierNameExpr<'_>, ctx: NameCtx) -> ExprKind {
        let span = self.span_of(h.syntax());
        if h.syntax().child_nodes().next().is_some() {
            self.unsupported(
                codes::UN0215,
                span,
                "a select inside a hierarchical name",
                "M2",
            );
            return ExprKind::Error;
        }
        let segs = self.hier_path(h);
        let Some(first) = segs.first().copied() else {
            return ExprKind::Error;
        };
        let start = match self.m.lookup(self.scope, first.name) {
            Some(ScopeItem::Block(b)) => Some(b),
            Some(ScopeItem::Subr(s)) => Some(self.m.subrs[s].scope),
            Some(ScopeItem::Instance(k)) => {
                return ExprKind::HierName(Box::new(HierPath {
                    segs,
                    first_instance: Some(k),
                }));
            }
            Some(ScopeItem::Decl(_)) if ctx == NameCtx::ScopeArg => {
                return ExprKind::HierName(Box::new(HierPath {
                    segs,
                    first_instance: None,
                }));
            }
            Some(ScopeItem::Decl(_)) => {
                self.unsupported(
                    codes::UN0215,
                    span,
                    "a member select on a variable (SystemVerilog)",
                    "M3",
                );
                return ExprKind::Error;
            }
            None => None,
        };
        let Some(mut cur) = start else {
            return ExprKind::HierName(Box::new(HierPath {
                segs,
                first_instance: None,
            }));
        };
        for (i, seg) in segs.iter().enumerate().skip(1) {
            let last = i + 1 == segs.len();
            if self.m.scopes[cur].lifetime == Lifetime::Automatic {
                let n = self.name_str(seg.name);
                self.error(
                    codes::SM0022,
                    span,
                    format!(
                        "`{n}` is in an automatic task, function or block and cannot be referenced by a hierarchical name"
                    ),
                );
                return ExprKind::Error;
            }
            match self.m.scopes[cur].get(seg.name) {
                Some(ScopeItem::Block(b)) if !last => cur = b,
                Some(ScopeItem::Decl(d)) if last => return ExprKind::Name(d),
                _ if ctx == NameCtx::ScopeArg => {
                    return ExprKind::HierName(Box::new(HierPath {
                        segs,
                        first_instance: None,
                    }));
                }
                _ => {
                    let n = self.name_str(seg.name);
                    self.error(
                        codes::SM0001,
                        seg.span,
                        format!("`{n}` is not declared in this scope"),
                    );
                    return ExprKind::Error;
                }
            }
        }
        ExprKind::Error
    }

    /// 呼び出しの名前 (関数・タスク)。内側の同名の変数は飛ばす (`resolve.rs` の doc)。
    fn callee_by_name(&mut self, t: TokenRef<'_>) -> Option<Callee> {
        let sym = self.tok_sym(t);
        let mut sc = Some(self.scope);
        while let Some(s) = sc {
            match self.m.scopes[s].get(sym) {
                Some(ScopeItem::Subr(x)) => return Some(Callee::Subr(x)),
                Some(ScopeItem::Decl(d)) => {
                    if let DeclRole::SubrReturn(x) = self.m.decls[d].role {
                        return Some(Callee::Subr(x));
                    }
                }
                _ => {}
            }
            sc = self.m.scopes[s].parent;
        }
        let n = self.name_str(sym);
        self.error(
            codes::SM0008,
            t.span(),
            format!("function or task `{n}` is not declared"),
        );
        None
    }

    fn callee_hier(&mut self, h: HierNameExpr<'_>) -> Callee {
        let segs = self.hier_path(h);
        let first_instance = segs
            .first()
            .and_then(|f| match self.m.lookup(self.scope, f.name) {
                Some(ScopeItem::Instance(k)) => Some(k),
                _ => None,
            });
        Callee::Hier(Box::new(HierPath {
            segs,
            first_instance,
        }))
    }

    // --------------------------------------------------------------------------------------------
    // 検査の補助
    // --------------------------------------------------------------------------------------------

    /// 代入の左辺の、書き込まれる宣言 (選択・連結をたどる。階層名・誤りは含めない)。
    pub(crate) fn lvalue_roots(&self, e: ExprId, out: &mut Vec<(DeclId, Span)>) {
        let x = &self.m.exprs[e];
        match &x.kind {
            ExprKind::Name(d) => out.push((*d, x.span)),
            ExprKind::Index { base, .. } | ExprKind::Slice { base, .. } => {
                self.lvalue_roots(*base, out)
            }
            ExprKind::Concat(items) => {
                for i in items {
                    self.lvalue_roots(*i, out);
                }
            }
            _ => {}
        }
    }

    /// 代入の左辺の種類 (§10.3.1、§10.4): 手続きなら変数、連続代入ならネット。
    pub(crate) fn check_lvalue(&mut self, e: ExprId, procedural: bool) {
        if !self.is_lvalue_shape(e) {
            let sp = self.m.exprs[e].span;
            self.error(codes::SM0018, sp, "invalid assignment target");
            return;
        }
        let mut roots = Vec::new();
        self.lvalue_roots(e, &mut roots);
        for (d, sp) in roots {
            let decl = &self.m.decls[d];
            let ok = match decl.kind {
                DeclKind::Var => procedural,
                DeclKind::Net(_) => !procedural,
                _ => false,
            };
            if !ok {
                let n = self.name_str(decl.name);
                let msg = match (decl.kind, procedural) {
                    (DeclKind::Net(_), true) => {
                        format!("net `{n}` cannot be assigned in a procedural statement")
                    }
                    (DeclKind::Var, false) => {
                        format!("variable `{n}` cannot be assigned by a continuous assignment")
                    }
                    _ => format!("`{n}` cannot be assigned"),
                };
                self.error(codes::SM0018, sp, msg);
            }
        }
    }

    fn is_lvalue_shape(&self, e: ExprId) -> bool {
        match &self.m.exprs[e].kind {
            ExprKind::Name(_) | ExprKind::HierName(_) | ExprKind::Error => true,
            ExprKind::Index { base, .. } | ExprKind::Slice { base, .. } => {
                self.is_lvalue_shape(*base)
            }
            ExprKind::Concat(items) => items.iter().all(|i| self.is_lvalue_shape(*i)),
            _ => false,
        }
    }

    /// 式の中の automatic 変数の参照 (前順で最初の 1 つ)。式の木の深さに依らずスタックを使わない
    /// よう、作業用の列でたどる。
    pub(crate) fn find_auto(&self, e: ExprId) -> Option<(DeclId, Span)> {
        let mut work: Vec<ExprId> = vec![e];
        while let Some(e) = work.pop() {
            let x = &self.m.exprs[e];
            // 子は逆順に積む (前順で左から見る)。
            match &x.kind {
                ExprKind::Name(d) => {
                    if self.m.decls[*d].lifetime == Lifetime::Automatic {
                        return Some((*d, x.span));
                    }
                }
                ExprKind::Unary { arg, .. } => work.push(*arg),
                ExprKind::Binary { lhs, rhs, .. } => work.extend([*rhs, *lhs]),
                ExprKind::Cond {
                    cond,
                    then_e,
                    else_e,
                } => work.extend([*else_e, *then_e, *cond]),
                ExprKind::Concat(v) => work.extend(v.iter().rev().copied()),
                ExprKind::Repl { count, items } => {
                    work.extend(items.iter().rev().copied());
                    work.push(*count);
                }
                ExprKind::Index { base, index } => work.extend([*index, *base]),
                ExprKind::Slice {
                    base, left, right, ..
                } => work.extend([*right, *left, *base]),
                ExprKind::MinTypMax { min, typ, max } => work.extend([*max, *typ, *min]),
                ExprKind::Call { args, .. } => work.extend(args.iter().rev().copied()),
                ExprKind::SysCall { args, .. } => work.extend(args.iter().rev().flatten().copied()),
                ExprKind::IntLit(_)
                | ExprKind::RealLit { .. }
                | ExprKind::StrLit(_)
                | ExprKind::HierName(_)
                | ExprKind::Error => {}
            }
        }
        None
    }

    /// 文の中で読まれる automatic 変数 (`@*` の対象。§9.4.2.2)。左辺は選択の添字だけを数える。
    fn stmt_reads_auto(&self, s: StmtId) -> Option<(DeclId, Span)> {
        let mut exprs: Vec<ExprId> = Vec::new();
        let mut stmts: Vec<StmtId> = Vec::new();
        match &self.m.stmts[s].kind {
            StmtKind::Assign {
                lhs, rhs, timing, ..
            } => {
                self.lhs_index_exprs(*lhs, &mut exprs);
                exprs.push(*rhs);
                if let Some(t) = timing {
                    timing_exprs(t, &mut exprs);
                }
            }
            StmtKind::Block { stmts: v, .. } => stmts.extend(v.iter().copied()),
            StmtKind::If { arms, else_stmt } => {
                for a in arms {
                    exprs.push(a.cond);
                    stmts.push(a.body);
                }
                stmts.extend(else_stmt.iter().copied());
            }
            StmtKind::Case { sel, items, .. } => {
                exprs.push(*sel);
                for it in items {
                    exprs.extend(it.labels.iter().copied());
                    stmts.push(it.body);
                }
            }
            StmtKind::For {
                init,
                cond,
                step,
                body,
            } => {
                exprs.push(*cond);
                stmts.extend([*init, *step, *body]);
            }
            StmtKind::While { cond, body } | StmtKind::Wait { cond, body } => {
                exprs.push(*cond);
                stmts.push(*body);
            }
            StmtKind::Repeat { count, body } => {
                exprs.push(*count);
                stmts.push(*body);
            }
            StmtKind::Forever { body } => stmts.push(*body),
            StmtKind::Timed { control, body } => {
                timing_exprs(control, &mut exprs);
                stmts.push(*body);
            }
            StmtKind::Trigger { target } => exprs.push(*target),
            StmtKind::TaskCall { args, .. } => exprs.extend(args.iter().copied()),
            StmtKind::SysTask { args, .. } => exprs.extend(args.iter().flatten().copied()),
            StmtKind::ExprStmt(e) => exprs.push(*e),
            StmtKind::ProcCont { lhs, rhs, .. } => {
                self.lhs_index_exprs(*lhs, &mut exprs);
                exprs.push(*rhs);
            }
            StmtKind::ProcContEnd { target, .. } => self.lhs_index_exprs(*target, &mut exprs),
            StmtKind::Null | StmtKind::Error => {}
        }
        exprs
            .into_iter()
            .find_map(|e| self.find_auto(e))
            .or_else(|| stmts.into_iter().find_map(|s| self.stmt_reads_auto(s)))
    }

    fn lhs_index_exprs(&self, e: ExprId, out: &mut Vec<ExprId>) {
        match &self.m.exprs[e].kind {
            ExprKind::Index { base, index } => {
                out.push(*index);
                self.lhs_index_exprs(*base, out);
            }
            ExprKind::Slice {
                base, left, right, ..
            } => {
                out.extend([*left, *right]);
                self.lhs_index_exprs(*base, out);
            }
            ExprKind::Concat(items) => {
                for i in items {
                    self.lhs_index_exprs(*i, out);
                }
            }
            _ => {}
        }
    }

    /// automatic 変数の変化待ち (N-2、Q2-1) を `UN0212` にする。`body` は `@*` の対象を探す文。
    fn check_wait_auto(&mut self, t: &Timing, body: Option<StmtId>) {
        let found = match t {
            Timing::Event(items) | Timing::Repeat { events: items, .. } => {
                items.iter().find_map(|i| self.find_auto(i.expr))
            }
            Timing::Implicit => body.and_then(|b| self.stmt_reads_auto(b)),
            Timing::Delay(_) => None,
        };
        if let Some((d, sp)) = found {
            self.auto_wait_un(d, sp);
        }
    }

    fn auto_wait_un(&mut self, d: DeclId, sp: Span) {
        let n = self.name_str(self.m.decls[d].name);
        self.unsupported(
            codes::UN0212,
            sp,
            &format!("waiting for a change of automatic variable `{n}`"),
            "M3/M7",
        );
    }
}

/// タイミング制御の中の式。
fn timing_exprs(t: &Timing, out: &mut Vec<ExprId>) {
    match t {
        Timing::Delay(e) => out.push(*e),
        Timing::Event(items) => out.extend(items.iter().map(|i| i.expr)),
        Timing::Repeat { count, events } => {
            out.push(*count);
            out.extend(events.iter().map(|i| i.expr));
        }
        Timing::Implicit => {}
    }
}

fn unary_op(p: Punct) -> Option<UnaryOp> {
    Some(match p {
        Punct::Plus => UnaryOp::Plus,
        Punct::Minus => UnaryOp::Minus,
        Punct::Bang => UnaryOp::LogNot,
        Punct::Tilde => UnaryOp::BitNot,
        Punct::Amp => UnaryOp::RedAnd,
        Punct::TildeAmp => UnaryOp::RedNand,
        Punct::Pipe => UnaryOp::RedOr,
        Punct::TildePipe => UnaryOp::RedNor,
        Punct::Caret => UnaryOp::RedXor,
        Punct::TildeCaret | Punct::CaretTilde => UnaryOp::RedXnor,
        _ => return None,
    })
}

fn binary_op(p: Punct) -> Option<BinaryOp> {
    Some(match p {
        Punct::Plus => BinaryOp::Add,
        Punct::Minus => BinaryOp::Sub,
        Punct::Star => BinaryOp::Mul,
        Punct::Slash => BinaryOp::Div,
        Punct::Percent => BinaryOp::Mod,
        Punct::StarStar => BinaryOp::Pow,
        Punct::EqEq => BinaryOp::Eq,
        Punct::BangEq => BinaryOp::Ne,
        Punct::EqEqEq => BinaryOp::CaseEq,
        Punct::BangEqEq => BinaryOp::CaseNe,
        Punct::Lt => BinaryOp::Lt,
        Punct::LtEq => BinaryOp::Le,
        Punct::Gt => BinaryOp::Gt,
        Punct::GtEq => BinaryOp::Ge,
        Punct::AmpAmp => BinaryOp::LogAnd,
        Punct::PipePipe => BinaryOp::LogOr,
        Punct::Amp => BinaryOp::BitAnd,
        Punct::Pipe => BinaryOp::BitOr,
        Punct::Caret => BinaryOp::BitXor,
        Punct::TildeCaret | Punct::CaretTilde => BinaryOp::BitXnor,
        Punct::Shl => BinaryOp::Shl,
        Punct::Shr => BinaryOp::Shr,
        Punct::AShl => BinaryOp::AShl,
        Punct::AShr => BinaryOp::AShr,
        _ => return None,
    })
}
