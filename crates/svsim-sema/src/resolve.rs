//! 2 パスの名前解決と前方参照の規則 (IEEE 1800-2023 §23.9、§3.13、§6.10、plan.md §4.1 R-5、M1-T10)。
//!
//! # 2 パス
//! 1. **宣言を集める** (`Cx::collect_module`): モジュール・関数・タスク・名前付きブロックのスコープを
//!    作り、宣言 (パラメータ、ポート、ネット、変数、イベント)、関数・タスク、名前付きブロック、
//!    インスタンスの名前を登録する。宣言の型と初期値はまだ作らない (パス 2 で宣言の位置で作る)。
//! 2. **参照を解決する** (`lower.rs`): モジュール項目を出現順に HIR に変換しながら名前を引く。
//!
//! # 前方参照の規則 (R-5)
//! - **変数・ネット・パラメータ・イベント**は、宣言 (の名前のトークン) より前で参照したら `SM0002`。
//!   位置はトークン列の添字 (`TokenId`、include を含めてファイルの中で全順序) で比べる。
//! - 単純名は内側のスコープから外側へ探す (§23.9)。参照の位置でまだ宣言されていない内側の名前
//!   (同じスコープの後の宣言) は無いものとして外側を探し、外側にも参照より前の宣言が無いときだけ
//!   `SM0002` にする (M1-T30 M-b。`localparam w` のあるモジュールで `function [w-1:0] f; input [w-1:0] w;`
//!   の戻り値の範囲の `w` はモジュールの `w`)。
//! - **関数・タスクの名前**、**階層名**、**インスタンスのモジュール名**は前方参照してよい
//!   (パス 1 で登録済み、または エラボが解決する)。
//! - 非 ANSI のポートの並び `module m(a, b);` の名前は、本体の `input a;` より前にあってよい
//!   (並びは参照ではなく、ポートの宣言との対応付け。§23.2.2.1)。
//!
//! # 暗黙のネット (§6.10)
//! ポートの接続・ゲートの端子・連続代入の左辺に (連結・複製・選択の中でも)、まだ宣言されていない単純な識別子が
//! 現れたら、パス 2 のその位置で
//! `` `default_nettype`` の型の 1 ビットのネットを宣言する (`none` なら `SM0005`)。後で同じ名前を
//! 明示的に宣言していたら `SM0004` (暗黙の宣言の後の再宣言)。
//!
//! # 規格で決まらない点 (暫定。報告事項)
//! - 演算子の式と呼び出しの引数の中の未宣言の名前 (`.r(!r)`) は、暗黙のネットにせず `SM0001`
//!   [要VCS確認 V-71]。定数でなければならない位置 (複製の回数、部分選択の範囲・幅) も `SM0001`。
//! - 非 ANSI のポート宣言とネット・変数の宣言 (`output q; reg q;`) は、どちらの順でも 1 つの宣言に
//!   まとめる。両方にネット・変数の型を書いたら `SM0003`。関数・タスクの旧形式の引数と変数の宣言
//!   (`input n; reg [7:0] n;`、`input v; integer v;`) も同じ規則でまとめる (M1-T27)。範囲は片方にだけ
//!   あればその範囲 (両方にあれば一致を型検査が見る)。
//! - モジュール項目の `specparam` (specify の外のものも) は読み飛ばして無視する (plan.md §1.3) ので、
//!   その名前は宣言しない。式で参照すると `UN0220` (未対応。M1-T30 M-d)、パラメータの宣言の中で参照すると
//!   `SM0024` (§6.20.5: パラメータに specparam を代入できない) になる。
//! - automatic の関数・タスクの項目は、その関数・タスク自身の中からでも階層名では参照できない
//!   (`SM0022`。単純名なら良い)。
//! - 呼び出しの名前は、内側のスコープの同名の変数を飛ばして外側の関数・タスクを探す
//!   (関数の中の自分の名前は戻り値の変数だが、`f(...)` は再帰呼び出し。§13.4.1)。

use svsim_common::diag::{Diagnostic, Label};
use svsim_common::intern::Symbol;
use svsim_common::source::Span;
use svsim_syntax::ast::AstNode;
use svsim_syntax::ast::expr::{DataType, VarDecl};
use svsim_syntax::ast::module::{
    AnsiPort, Declarator, Direction, FunctionDecl, ModuleDecl, ModuleItem, PortDecl, PortList,
    TaskDecl, TfPortItem, TfPortList,
};
use svsim_syntax::ast::stmt::{Stmt, StmtView};
use svsim_syntax::cst::{NodeRef, TokenRef};
use svsim_syntax::keywords::Keyword;
use svsim_syntax::syntax_kind::SyntaxKind;

use crate::codes;
use crate::hir::{
    DeclId, DeclKind, DeclRole, HirType, Lifetime, MODULE_SCOPE, NetKind, NetTypeOrNone, PortDir,
    PortStyle, Scope, ScopeId, ScopeItem, ScopeKind, StmtId, SubrDef, SubrKind,
};
use crate::lower::{Cx, DeclAux};

/// 本体が未設定の関数・タスクの印 (パス 2 で必ず上書きする)。
pub(crate) const NO_STMT: StmtId = StmtId::from_u32(u32::MAX - 1);

/// ネット型のキーワード → [`NetKind`]。
pub(crate) fn net_kind(k: Keyword) -> Option<NetKind> {
    Some(match k {
        Keyword::Wire => NetKind::Wire,
        Keyword::Tri => NetKind::Tri,
        Keyword::Wand => NetKind::Wand,
        Keyword::Wor => NetKind::Wor,
        Keyword::Tri0 => NetKind::Tri0,
        Keyword::Tri1 => NetKind::Tri1,
        Keyword::Trireg => NetKind::Trireg,
        Keyword::Supply0 => NetKind::Supply0,
        Keyword::Supply1 => NetKind::Supply1,
        Keyword::Triand => NetKind::Triand,
        Keyword::Trior => NetKind::Trior,
        Keyword::Uwire => NetKind::Uwire,
        _ => return None,
    })
}

/// 方向 → [`PortDir`]。
pub(crate) fn port_dir(d: Direction) -> PortDir {
    match d {
        Direction::Input => PortDir::Input,
        Direction::Output => PortDir::Output,
        Direction::Inout => PortDir::Inout,
    }
}

/// ANSI のポート 1 個の、引き継ぎ (§23.2.2.3) を済ませた方向と型。
#[derive(Clone, Copy)]
pub(crate) struct AnsiEff<'t> {
    pub port: AnsiPort<'t>,
    pub dir: PortDir,
    pub net: Option<Keyword>,
    pub dt: Option<DataType<'t>>,
}

/// ANSI のポートの並びの方向と型の引き継ぎ (§23.2.2.3): 方向も型も書いていないポートは直前の
/// ポートの方向と型を引き継ぐ。方向だけ省いたものは方向だけ引き継ぐ。先頭で方向が無ければ `inout`
/// (§23.2.2.3 の既定)。
pub(crate) fn ansi_effective(list: PortList<'_>) -> Vec<AnsiEff<'_>> {
    let mut out: Vec<AnsiEff<'_>> = Vec::new();
    for p in list.ansi_ports() {
        let prev = out.last().copied();
        let has_type = p.net_type().is_some() || p.data_type().is_some();
        let e = match (p.direction(), has_type, prev) {
            (None, false, Some(pr)) => AnsiEff { port: p, ..pr },
            (d, _, pr) => AnsiEff {
                port: p,
                dir: d
                    .map(port_dir)
                    .or(pr.map(|x| x.dir))
                    .unwrap_or(PortDir::Inout),
                net: p.net_type(),
                dt: p.data_type(),
            },
        };
        out.push(e);
    }
    out
}

/// 関数・タスクの ANSI の引数の引き継ぎ (§13.3: 方向を省いたら直前の引数の方向、先頭なら `input`。
/// 方向も型も無ければ型も引き継ぐ)。
pub(crate) fn tf_effective(
    list: TfPortList<'_>,
) -> Vec<(TfPortItem<'_>, PortDir, Option<DataType<'_>>)> {
    let mut out: Vec<(TfPortItem<'_>, PortDir, Option<DataType<'_>>)> = Vec::new();
    for it in list.items() {
        let prev = out.last().map(|x| (x.1, x.2));
        let e = match (it.direction(), it.data_type(), prev) {
            (None, None, Some((d, t))) => (it, d, t),
            (d, t, pr) => (
                it,
                d.map(port_dir)
                    .or(pr.map(|x| x.0))
                    .unwrap_or(PortDir::Input),
                t,
            ),
        };
        out.push(e);
    }
    out
}

/// 識別子のトークンの名前 (エスケープ識別子は先頭の `\` を除く。§5.6.1)。
pub(crate) fn ident_sym(
    sm: &svsim_common::source::SourceMap,
    interner: &mut svsim_common::intern::Interner,
    t: TokenRef<'_>,
) -> Symbol {
    let text = t.text(sm);
    let s = if t.kind() == svsim_syntax::token::TokenKind::EscapedIdent && !text.is_empty() {
        &text[1..]
    } else {
        text
    };
    interner.intern(&String::from_utf8_lossy(s))
}

impl Cx<'_> {
    // --------------------------------------------------------------------------------------------
    // 補助
    // --------------------------------------------------------------------------------------------

    /// 識別子のトークンの名前 (エスケープ識別子は先頭の `\` を除く。§5.6.1)。
    pub(crate) fn tok_sym(&mut self, t: TokenRef<'_>) -> Symbol {
        ident_sym(self.sm, self.interner, t)
    }

    /// トークンの添字 (前方参照の判定に使う位置)。
    pub(crate) fn tok_pos(t: TokenRef<'_>) -> u32 {
        t.id().as_u32()
    }

    /// 名前の表の項目の位置 (再宣言の診断の副ラベル用)。
    pub(crate) fn item_span(&self, it: ScopeItem) -> Span {
        match it {
            ScopeItem::Decl(d) => self.m.decls[d].span,
            ScopeItem::Subr(s) => self.m.subrs[s].span,
            ScopeItem::Block(b) => self.m.scopes[b].span,
            ScopeItem::Instance(k) => self.inst_spans[k as usize],
        }
    }

    /// 再宣言の診断 (`SM0003`)。
    pub(crate) fn redeclared(&mut self, name: Symbol, span: Span, old: ScopeItem) {
        let old_span = self.item_span(old);
        let n = self.interner.resolve(name).to_owned();
        self.diags.emit(
            Diagnostic::error(format!("`{n}` is already declared in this scope"))
                .with_code(codes::SM0003)
                .with_label(Label::primary(span, "redeclared here"))
                .with_label(Label::secondary(old_span, "previous declaration")),
        );
    }

    /// 再宣言の診断 (`SM0003`)。前の宣言の位置を直接与える版 (ゲートのインスタンスの名前)。
    pub(crate) fn redeclared_at(&mut self, name: Symbol, span: Span, old_span: Span) {
        let n = self.interner.resolve(name).to_owned();
        self.diags.emit(
            Diagnostic::error(format!("`{n}` is already declared in this scope"))
                .with_code(codes::SM0003)
                .with_label(Label::primary(span, "redeclared here"))
                .with_label(Label::secondary(old_span, "previous declaration")),
        );
    }

    /// 宣言を作ってスコープに登録する。名前が既にあれば `SM0003` を出して `None`。
    pub(crate) fn declare(
        &mut self,
        scope: ScopeId,
        tok: TokenRef<'_>,
        kind: DeclKind,
        role: DeclRole,
        node: NodeRef<'_>,
    ) -> Option<DeclId> {
        let name = self.tok_sym(tok);
        let span = tok.span();
        if let Some(old) = self.m.scopes[scope].get(name) {
            self.redeclared(name, span, old);
            return None;
        }
        if scope == MODULE_SCOPE
            && let Some(&gs) = self.gate_names.get(&name)
        {
            self.redeclared_at(name, span, gs);
            return None;
        }
        let d = self.new_decl(scope, name, span, kind, role, Self::tok_pos(tok), false);
        let _ = self.m.scopes[scope].insert(name, ScopeItem::Decl(d));
        self.m.scopes[scope].decls.push(d);
        self.node_decl.insert(node.id(), d);
        Some(d)
    }

    /// 宣言の表に足す (スコープへの登録はしない)。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new_decl(
        &mut self,
        scope: ScopeId,
        name: Symbol,
        span: Span,
        kind: DeclKind,
        role: DeclRole,
        pos: u32,
        implicit: bool,
    ) -> DeclId {
        let lifetime = self.m.scopes[scope].lifetime;
        let d = self.m.decls.push(crate::hir::Decl {
            name,
            span,
            scope,
            kind,
            ty: HirType::implicit(),
            init: None,
            lifetime,
            role,
            implicit,
        });
        self.aux.push(DeclAux {
            pos,
            ..DeclAux::default()
        });
        d
    }

    /// 型の部分のキーワードから宣言の種類 (変数・イベント)。
    pub(crate) fn var_kind(dt: Option<DataType<'_>>) -> DeclKind {
        match dt.and_then(|t| t.keyword()) {
            Some(Keyword::Event) => DeclKind::Event,
            _ => DeclKind::Var,
        }
    }

    // --------------------------------------------------------------------------------------------
    // パス 1: モジュール
    // --------------------------------------------------------------------------------------------

    /// パス 1: モジュールの宣言を集める。
    pub(crate) fn collect_module(&mut self, md: ModuleDecl<'_>) {
        // ヘッダのパラメータ (§6.20.1)
        if let Some(pp) = md.param_ports() {
            // §6.20.1: 本体の `parameter` が localparam になるのは、ヘッダの並びに宣言が 1 つ以上
            // あるときだけ (空の `#()` は並びが無いのと同じに扱う)。
            self.m.has_param_port_list = pp.decls().next().is_some();
            for pd in pp.decls() {
                let local = pd.is_local();
                for decl in pd.declarators() {
                    let Some(dd) = Declarator::cast(decl) else {
                        continue;
                    };
                    if let Some(t) = dd.name()
                        && let Some(d) = self.declare(
                            MODULE_SCOPE,
                            t,
                            DeclKind::Param { local },
                            DeclRole::Plain,
                            decl,
                        )
                    {
                        self.m.params.push(d);
                    }
                }
            }
        }
        // ポートの並び
        if let Some(pl) = md.ports() {
            if pl.is_ansi() {
                self.m.port_style = PortStyle::Ansi;
                for e in ansi_effective(pl) {
                    let Some(t) = e.port.name() else { continue };
                    let kind = self.port_kind(e.net, e.dt);
                    let role = DeclRole::Port {
                        dir: e.dir,
                        port_ty: None,
                        port_span: t.span(),
                    };
                    if let Some(d) = self.declare(MODULE_SCOPE, t, kind, role, e.port.syntax()) {
                        let a = &mut self.aux[d];
                        a.has_port = true;
                        a.ansi = true;
                        a.port_typed = e.net.is_some() || e.dt.and_then(|x| x.keyword()).is_some();
                    }
                }
            } else if pl.ports().next().is_some() {
                self.m.port_style = PortStyle::NonAnsi;
            }
        }
        // 本体
        let has_header = self.m.has_param_port_list;
        for item in md.items() {
            match item {
                ModuleItem::ParamDecl(pd) => {
                    // §6.20.1: ヘッダにパラメータの並びがあれば、本体の `parameter` は `localparam`。
                    let local = pd.is_local() || has_header;
                    for decl in pd.declarators() {
                        let Some(t) = Declarator::cast(decl).and_then(|x| x.name()) else {
                            continue;
                        };
                        if let Some(d) = self.declare(
                            MODULE_SCOPE,
                            t,
                            DeclKind::Param { local },
                            DeclRole::Plain,
                            decl,
                        ) {
                            self.m.params.push(d);
                        }
                    }
                }
                ModuleItem::NetDecl(nd) => {
                    let kind =
                        DeclKind::Net(nd.net_type().and_then(net_kind).unwrap_or(NetKind::Wire));
                    for decl in nd.declarators() {
                        if let Some(t) = Declarator::cast(decl).and_then(|x| x.name()) {
                            self.declare_module_data(t, kind, decl);
                        }
                    }
                }
                ModuleItem::VarDecl(vd) => self.collect_module_var(vd),
                ModuleItem::PortDecl(pd) => self.collect_module_port_decl(pd),
                ModuleItem::GenvarDecl(g) => {
                    for t in g.names() {
                        let n = g.syntax();
                        self.declare(MODULE_SCOPE, t, DeclKind::Genvar, DeclRole::Plain, n);
                    }
                }
                ModuleItem::FunctionDecl(f) => self.collect_subr(f.syntax(), SubrKind::Function),
                ModuleItem::TaskDecl(t) => self.collect_subr(t.syntax(), SubrKind::Task),
                ModuleItem::Initial(i) => {
                    if let Some(b) = i.body() {
                        self.collect_stmt(b, MODULE_SCOPE);
                    }
                }
                ModuleItem::Always(a) => {
                    if let Some(b) = a.body() {
                        self.collect_stmt(b, MODULE_SCOPE);
                    }
                }
                // パス 2 (`lower_instantiation`) と同じ条件で数える (添字を揃える)。
                ModuleItem::ModuleInstantiation(mi) if mi.module_name().is_some() => {
                    for hi in mi.instances() {
                        let k = self.inst_spans.len() as u32;
                        let span = hi.syntax().span().unwrap_or(self.m.span);
                        self.inst_spans.push(hi.name().map_or(span, |t| t.span()));
                        if let Some(t) = hi.name() {
                            let name = self.tok_sym(t);
                            if let Some(&gs) = self.gate_names.get(&name) {
                                self.redeclared_at(name, t.span(), gs);
                            } else if let Err(old) =
                                self.m.scopes[MODULE_SCOPE].insert(name, ScopeItem::Instance(k))
                            {
                                self.redeclared(name, t.span(), old);
                            }
                        }
                    }
                }
                // ゲートのインスタンスの名前 (§3.13 のモジュールの名前空間。M2-T5)。階層名では
                // 参照できないので ScopeItem には入れず、重複だけを検査する。
                ModuleItem::GateInstantiation(gi) => {
                    for inst in gi.instances() {
                        let Some(t) = inst.name() else { continue };
                        let name = self.tok_sym(t);
                        if let Some(old) = self.m.scopes[MODULE_SCOPE].get(name) {
                            self.redeclared(name, t.span(), old);
                        } else if let Some(&gs) = self.gate_names.get(&name) {
                            self.redeclared_at(name, t.span(), gs);
                        } else {
                            self.gate_names.insert(name, t.span());
                        }
                    }
                }
                _ => {}
            }
        }
        self.check_module_ports();
    }

    /// パス 1 の後のポートの検査。
    /// - `` `default_nettype none`` で型の無いポート (§6.10、§22.8): `SM0010`。
    /// - 変数の入力・双方向ポート (`input reg a`、`input a; reg a;`): 1364-2005 では不可、SystemVerilog の
    ///   変数ポートなので `UN0216` (M3)。
    fn check_module_ports(&mut self) {
        let ds: Vec<DeclId> = self.m.scopes[MODULE_SCOPE].decls.clone();
        for d in ds {
            let a = self.aux[d];
            if !a.has_port {
                continue;
            }
            let span = self.m.decls[d].span;
            if let DeclRole::Port { dir, .. } = self.m.decls[d].role
                && dir != PortDir::Output
                && matches!(self.m.decls[d].kind, DeclKind::Var | DeclKind::Event)
            {
                self.unsupported(
                    codes::UN0216,
                    span,
                    "SystemVerilog variable input or inout port",
                    "M3",
                );
            }
            if a.has_data || a.port_typed {
                continue;
            }
            match self.m.default_nettype {
                NetTypeOrNone::Net(_) => {}
                NetTypeOrNone::None => {
                    let n = self.interner.resolve(self.m.decls[d].name).to_owned();
                    self.diags.emit(
                        Diagnostic::error(format!(
                            "port `{n}` has no net type and `default_nettype is none"
                        ))
                        .with_code(codes::SM0010)
                        .with_label(Label::primary(span, "")),
                    );
                }
            }
        }
    }

    /// ポートの種類 (ネット型があればネット、変数の型のキーワードがあれば変数、どちらも無ければ
    /// `default_nettype` のネット。§23.2.2.3)。
    fn port_kind(&self, net: Option<Keyword>, dt: Option<DataType<'_>>) -> DeclKind {
        if let Some(k) = net.and_then(net_kind) {
            return DeclKind::Net(k);
        }
        if dt.and_then(|t| t.keyword()).is_some() {
            return Self::var_kind(dt);
        }
        match self.m.default_nettype {
            NetTypeOrNone::Net(k) => DeclKind::Net(k),
            NetTypeOrNone::None => DeclKind::Net(NetKind::Wire),
        }
    }

    fn collect_module_var(&mut self, vd: VarDecl<'_>) {
        let kind = Self::var_kind(vd.data_type());
        for decl in vd.declarators() {
            if let Some(t) = Declarator::cast(decl).and_then(|x| x.name()) {
                self.declare_module_data(t, kind, decl);
            }
        }
    }

    /// モジュールのネット・変数の宣言。非 ANSI のポート宣言 (型なし) と同じ名前ならまとめる
    /// (§23.2.2.1)。
    fn declare_module_data(&mut self, t: TokenRef<'_>, kind: DeclKind, node: NodeRef<'_>) {
        let name = self.tok_sym(t);
        if let Some(ScopeItem::Decl(d)) = self.m.scopes[MODULE_SCOPE].get(name) {
            let a = self.aux[d];
            let mergeable = matches!(kind, DeclKind::Var | DeclKind::Net(_));
            if a.has_port && !a.has_data && !a.port_typed && !a.ansi && mergeable {
                self.aux[d].has_data = true;
                self.m.decls[d].kind = kind;
                self.node_decl.insert(node.id(), d);
                return;
            }
        }
        if let Some(d) = self.declare(MODULE_SCOPE, t, kind, DeclRole::Plain, node) {
            self.aux[d].has_data = true;
        }
    }

    /// 本体のポート宣言 `input [7:0] a;` (§23.2.2.1)。
    fn collect_module_port_decl(&mut self, pd: PortDecl<'_>) {
        let dir = pd.direction().map(port_dir).unwrap_or(PortDir::Input);
        let typed = pd.net_type().is_some() || pd.data_type().and_then(|x| x.keyword()).is_some();
        let kind = self.port_kind(pd.net_type(), pd.data_type());
        for dd in pd.declarators() {
            let Some(t) = dd.name() else { continue };
            if self.m.port_style == PortStyle::Ansi {
                self.diags.emit(
                    Diagnostic::error(
                        "a module with ANSI-style ports cannot have port declarations in its body",
                    )
                    .with_code(codes::SM0010)
                    .with_label(Label::primary(t.span(), "")),
                );
                continue;
            }
            let name = self.tok_sym(t);
            let role = DeclRole::Port {
                dir,
                port_ty: None,
                port_span: t.span(),
            };
            if let Some(ScopeItem::Decl(d)) = self.m.scopes[MODULE_SCOPE].get(name) {
                let a = self.aux[d];
                let data_kind = matches!(self.m.decls[d].kind, DeclKind::Var | DeclKind::Net(_));
                if !a.has_port && a.has_data && !typed && data_kind {
                    // `reg q; output q;` (宣言の後のポート宣言)。
                    self.aux[d].has_port = true;
                    self.m.decls[d].role = role;
                    self.node_decl.insert(dd.syntax().id(), d);
                    continue;
                }
            }
            if let Some(d) = self.declare(MODULE_SCOPE, t, kind, role, dd.syntax()) {
                let a = &mut self.aux[d];
                a.has_port = true;
                a.port_typed = typed;
            }
        }
    }

    // --------------------------------------------------------------------------------------------
    // パス 1: 関数・タスク
    // --------------------------------------------------------------------------------------------

    /// 関数・タスクのスコープと宣言を作る (§13)。
    fn collect_subr(&mut self, node: NodeRef<'_>, kind: SubrKind) {
        let (name_tok, automatic, ports, decls, body) = match kind {
            SubrKind::Function => {
                let f = FunctionDecl::cast(node).expect("FunctionDecl");
                (
                    f.name(),
                    f.is_automatic(),
                    f.ports(),
                    f.decls().collect::<Vec<_>>(),
                    f.stmts().next(),
                )
            }
            SubrKind::Task => {
                let t = TaskDecl::cast(node).expect("TaskDecl");
                (
                    t.name(),
                    t.is_automatic(),
                    t.ports(),
                    t.decls().collect::<Vec<_>>(),
                    t.stmts().next(),
                )
            }
        };
        let Some(name_tok) = name_tok else { return };
        let name = self.tok_sym(name_tok);
        let lifetime = if automatic {
            Lifetime::Automatic
        } else {
            Lifetime::Static
        };
        let span = node.span().unwrap_or(name_tok.span());
        let s = self.m.subrs.push(SubrDef {
            name,
            span: name_tok.span(),
            decl_span: span,
            kind,
            lifetime,
            scope: MODULE_SCOPE,
            args: Vec::new(),
            ret: None,
            body: NO_STMT,
        });
        let sc = self.m.scopes.push(Scope::new(
            ScopeKind::Subr(s),
            Some(MODULE_SCOPE),
            Some(name),
            span,
            lifetime,
        ));
        self.m.subrs[s].scope = sc;
        self.node_subr.insert(node.id(), s);
        if let Err(old) = self.m.scopes[MODULE_SCOPE].insert(name, ScopeItem::Subr(s)) {
            self.redeclared(name, name_tok.span(), old);
        }
        // 戻り値の変数 (§13.4.1)。宣言のノードは関数のノード自身。
        if kind == SubrKind::Function {
            let d = self.declare(sc, name_tok, DeclKind::Var, DeclRole::SubrReturn(s), node);
            self.m.subrs[s].ret = d;
        }
        // ANSI の引数
        if let Some(list) = ports {
            for (it, dir, _) in tf_effective(list) {
                let Some(t) = it.name() else { continue };
                let role = DeclRole::SubrArg {
                    subr: s,
                    dir,
                    port_ty: None,
                };
                if let Some(d) = self.declare(sc, t, DeclKind::Var, role, it.syntax()) {
                    self.m.subrs[s].args.push(d);
                    let a = &mut self.aux[d];
                    a.has_port = true;
                    a.ansi = true;
                    a.port_typed = true;
                }
            }
        }
        // 本体の宣言 (旧形式の引数を含む)
        for dn in decls {
            match dn.kind() {
                SyntaxKind::PortDecl => {
                    let pd = PortDecl::cast(dn).expect("PortDecl");
                    self.collect_subr_port_decl(pd, s, sc);
                }
                SyntaxKind::VarDecl => {
                    let vd = VarDecl::cast(dn).expect("VarDecl");
                    let kind = Self::var_kind(vd.data_type());
                    for decl in vd.declarators() {
                        if let Some(t) = Declarator::cast(decl).and_then(|x| x.name()) {
                            self.declare_subr_data(sc, t, kind, decl);
                        }
                    }
                }
                _ => self.collect_local_decl(dn, sc),
            }
        }
        if let Some(b) = body {
            self.collect_stmt(b, sc);
        }
    }

    /// 旧形式の引数の方向の宣言 `input [7:0] a;` (1364-2005 §10.2.1/§10.4.1、1800-2023 §13.3/§13.4)。
    ///
    /// 方向の宣言に変数の型 (`reg`/`integer`/`time`/`real`/`realtime`) が無ければ、同じスコープの
    /// 変数の宣言 (`reg [7:0] a;`、`integer a;`) と、どちらの順でも 1 つの引数にまとめる。
    /// 規格はタスク・関数についてこの形を明文では書いていないので、モジュールの非 ANSI のポート
    /// (§23.2.2.1、1364-2005 §12.3.3) と同じ規則にする: 型を書いた側どうしの重複、方向の宣言の
    /// 重複、変数の宣言の重複は `SM0003`。範囲の一致は型検査 (`SM0111`/`SM0115`)。
    fn collect_subr_port_decl(&mut self, pd: PortDecl<'_>, s: crate::hir::SubrId, sc: ScopeId) {
        let dir = pd.direction().map(port_dir).unwrap_or(PortDir::Input);
        let typed = pd.data_type().and_then(|x| x.keyword()).is_some();
        let kind = Self::var_kind(pd.data_type());
        for dd in pd.declarators() {
            let Some(t) = dd.name() else { continue };
            let name = self.tok_sym(t);
            let role = DeclRole::SubrArg {
                subr: s,
                dir,
                port_ty: None,
            };
            if let Some(ScopeItem::Decl(d)) = self.m.scopes[sc].get(name) {
                let a = self.aux[d];
                if !a.has_port
                    && a.has_data
                    && !typed
                    && self.m.decls[d].kind == DeclKind::Var
                    && self.m.decls[d].role == DeclRole::Plain
                {
                    // `reg [7:0] a; input [7:0] a;` (変数の宣言の後の方向の宣言)。
                    self.aux[d].has_port = true;
                    self.m.decls[d].role = role;
                    self.node_decl.insert(dd.syntax().id(), d);
                    self.m.subrs[s].args.push(d);
                    continue;
                }
            }
            if let Some(d) = self.declare(sc, t, kind, role, dd.syntax()) {
                self.m.subrs[s].args.push(d);
                let a = &mut self.aux[d];
                a.has_port = true;
                a.port_typed = typed;
            }
        }
    }

    /// 関数・タスクの直下の変数の宣言。型の無い旧形式の引数と同じ名前ならまとめる
    /// ([`Self::collect_subr_port_decl`])。
    fn declare_subr_data(
        &mut self,
        sc: ScopeId,
        t: TokenRef<'_>,
        kind: DeclKind,
        node: NodeRef<'_>,
    ) {
        let name = self.tok_sym(t);
        if let Some(ScopeItem::Decl(d)) = self.m.scopes[sc].get(name) {
            let a = self.aux[d];
            if a.has_port && !a.has_data && !a.port_typed && !a.ansi && kind == DeclKind::Var {
                self.aux[d].has_data = true;
                self.node_decl.insert(node.id(), d);
                return;
            }
        }
        if let Some(d) = self.declare(sc, t, kind, DeclRole::Plain, node) {
            self.aux[d].has_data = true;
        }
    }

    /// ブロック・関数・タスクの局所の宣言 (`reg`、`integer`、`event`、`parameter`、`localparam`)。
    fn collect_local_decl(&mut self, dn: NodeRef<'_>, sc: ScopeId) {
        match dn.kind() {
            SyntaxKind::VarDecl => {
                let vd = VarDecl::cast(dn).expect("VarDecl");
                let kind = Self::var_kind(vd.data_type());
                for decl in vd.declarators() {
                    if let Some(t) = Declarator::cast(decl).and_then(|x| x.name()) {
                        self.declare(sc, t, kind, DeclRole::Plain, decl);
                    }
                }
            }
            SyntaxKind::ParamDecl => {
                let pd = svsim_syntax::ast::expr::ParamDecl::cast(dn).expect("ParamDecl");
                let local = pd.is_local();
                for decl in pd.declarators() {
                    if let Some(t) = Declarator::cast(decl).and_then(|x| x.name()) {
                        self.declare(sc, t, DeclKind::Param { local }, DeclRole::Plain, decl);
                    }
                }
            }
            _ => {}
        }
    }

    // --------------------------------------------------------------------------------------------
    // パス 1: 文の中の名前付きブロック
    // --------------------------------------------------------------------------------------------

    /// 文の中の名前付きブロック (§9.3.4) のスコープと宣言を作る。`else if` の連鎖はループでたどる。
    pub(crate) fn collect_stmt(&mut self, s: Stmt<'_>, scope: ScopeId) {
        let mut cur = Some(s);
        while let Some(s) = cur.take() {
            match s.view() {
                StmtView::Seq(b) => {
                    let decls: Vec<NodeRef<'_>> = b.decls().collect();
                    self.collect_block(s.syntax(), b.name(), false, &decls, scope);
                    let inner = self
                        .node_scope
                        .get(&s.syntax().id())
                        .copied()
                        .unwrap_or(scope);
                    for st in b.stmts() {
                        self.collect_stmt(st, inner);
                    }
                }
                StmtView::Par(b) => {
                    let decls: Vec<NodeRef<'_>> = b.decls().collect();
                    self.collect_block(s.syntax(), b.name(), true, &decls, scope);
                    let inner = self
                        .node_scope
                        .get(&s.syntax().id())
                        .copied()
                        .unwrap_or(scope);
                    for st in b.stmts() {
                        self.collect_stmt(st, inner);
                    }
                }
                StmtView::If(i) => {
                    if let Some(t) = i.then_stmt() {
                        self.collect_stmt(t, scope);
                    }
                    cur = i.else_stmt();
                }
                StmtView::Case(c) => {
                    for it in c.items() {
                        if let Some(b) = it.stmt() {
                            self.collect_stmt(b, scope);
                        }
                    }
                }
                StmtView::For(f) => cur = f.body(),
                StmtView::While(w) => cur = w.body(),
                StmtView::Repeat(r) => cur = r.body(),
                StmtView::Forever(f) => cur = f.body(),
                StmtView::TimingControl(t) => cur = t.stmt(),
                StmtView::Wait(w) => cur = w.body(),
                _ => {}
            }
        }
    }

    /// 名前付きブロックのスコープを作り、宣言を登録する。名前が無ければ何もしない。
    fn collect_block(
        &mut self,
        node: NodeRef<'_>,
        name: Option<TokenRef<'_>>,
        fork: bool,
        decls: &[NodeRef<'_>],
        scope: ScopeId,
    ) {
        let Some(t) = name else { return };
        let sym = self.tok_sym(t);
        let lifetime = self.m.scopes[scope].lifetime;
        let span = node.span().unwrap_or(t.span());
        let sc = self.m.scopes.push(Scope::new(
            ScopeKind::Block { fork },
            Some(scope),
            Some(sym),
            span,
            lifetime,
        ));
        if let Err(old) = self.m.scopes[scope].insert(sym, ScopeItem::Block(sc)) {
            self.redeclared(sym, t.span(), old);
        }
        self.node_scope.insert(node.id(), sc);
        for &dn in decls {
            self.collect_local_decl(dn, sc);
        }
    }
}
