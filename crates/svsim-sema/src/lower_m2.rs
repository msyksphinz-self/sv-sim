//! CST → HIR の M2a の部分 (M2-T5、plan.md §13.1 T5): ネットの宣言の強度・電荷強度・遅延・
//! `vectored`/`scalared` (§6.7)、連続代入の強度・遅延 (§10.3.3、§10.3.4)、ゲート・スイッチ・
//! `pullup`/`pulldown` のインスタンス (§28)、手続き的連続代入 (§10.6)。
//!
//! # この段階で出す診断
//! - 強度の形 (`SM0025`)・可否 (`SM0026`)、遅延の可否と個数 (`SM0027`)、`tranif` の遅延 (`UN0221`)。
//! - ゲートの端子の個数 (`SM0028`)・出力と双方向の端子の形 (`SM0029`)。
//! - 手続き的連続代入の対象の形 (`SM0030`)・automatic 変数 (`SM0031`)・関数の中 (`SM0034`)。
//! - 警告: 代入の無いネットの宣言の駆動強度 (`SM0032`)、範囲の無い `vectored`/`scalared` (`SM0033`)。
//!
//! # 規格で確かめられず記憶・推測で決めた細部 (報告事項)
//! - Table 28-2 (強度を書けるゲート): n 入力・n 出力・`bufif`/`notif`・`pullup`/`pulldown` は可、
//!   MOS・`cmos`・`tran` 系は不可 (A.3.1 の文法と一致)。
//! - `pullup`/`pulldown` の強度に `highz` は書けない (A.3.1 pullup_strength は strength0/strength1)。
//!   1 個の形は `pullup` が `strength1`、`pulldown` が `strength0` だけ。
//! - `(highz0, highz1)`・`(highz1, highz0)` はネット・連続代入・ゲートのどれでも誤り (§28.3.2 推定)。
//! - 電荷強度は `trireg` だけ (§6.7)。代入のある `trireg` に電荷強度を書いても誤りにしない。
//! - 代入の無いネットの宣言の駆動強度は警告 (`SM0032`) で無視する (1364-2005 の文法では誤り、
//!   1800 の文法では書ける)。
//! - `vectored`/`scalared` は範囲が無ければ警告 (`SM0033`)。意味は持たない。
//! - ゲートの出力・双方向の端子は、ネットとその選択・連結 (階層名を含む) だけ。変数は誤り
//!   (Verilog-2005 の net_lvalue。SystemVerilog の変数をゲートで駆動する形は扱わない。
//!   [要VCS確認 V-119])。
//! - 関数の中の手続き的連続代入は誤り (`SM0034`。1364-2005 §10.4.4 の関数の制限、記憶。
//!   [要VCS確認 V-121])。
//! - 手続き的連続代入: `assign`/`deassign` は変数の名前とその連結だけ (選択・配列の要素は不可、
//!   §10.6.1)。`force`/`release` は変数の名前・ネットの名前・ネットの選択とその連結 (変数の選択は不可、
//!   §10.6.2)。ネットの配列の要素 (定数の添字) は可とする (記憶)。階層名の対象の種類はエラボの後でしか
//!   分からないので、ここでは検査しない。
//! - 左辺・右辺の automatic 変数は誤り (§6.21 記憶、m-18)。

use svsim_common::diag::{Diagnostic, Label};
use svsim_common::source::Span;
use svsim_syntax::ast::AstNode;
use svsim_syntax::ast::expr::{Delay, Expr as AExpr, NetDecl};
use svsim_syntax::ast::module::{ContinuousAssign, GateInstantiation};
use svsim_syntax::ast::stmt::VariableAssign;
use svsim_syntax::cst::NodeRef;
use svsim_syntax::keywords::Keyword;
use svsim_syntax::syntax_kind::SyntaxKind;
use svsim_syntax::token::TokenKind;

use crate::codes;
use crate::hir::*;
use crate::lower::{Cx, NameCtx};
use crate::resolve::net_kind;

/// 強度のキーワード → (1 の側か, 段階) (§28.11、A.2.2.2 strength0 / strength1)。
fn strength_kw(k: Keyword) -> Option<(bool, StrengthLevel)> {
    use StrengthLevel as L;
    Some(match k {
        Keyword::Supply0 => (false, L::Supply),
        Keyword::Strong0 => (false, L::Strong),
        Keyword::Pull0 => (false, L::Pull),
        Keyword::Weak0 => (false, L::Weak),
        Keyword::Highz0 => (false, L::Highz),
        Keyword::Supply1 => (true, L::Supply),
        Keyword::Strong1 => (true, L::Strong),
        Keyword::Pull1 => (true, L::Pull),
        Keyword::Weak1 => (true, L::Weak),
        Keyword::Highz1 => (true, L::Highz),
        _ => return None,
    })
}

/// 電荷強度のキーワード (§28.11 charge_strength)。
fn charge_kw(k: Keyword) -> Option<ChargeStrength> {
    Some(match k {
        Keyword::Small => ChargeStrength::Small,
        Keyword::Medium => ChargeStrength::Medium,
        Keyword::Large => ChargeStrength::Large,
        _ => return None,
    })
}

/// ノードの子のキーワードのトークン。
fn child_keywords(n: NodeRef<'_>) -> Vec<Keyword> {
    n.child_tokens()
        .filter_map(|t| match t.kind() {
            TokenKind::Kw(k) => Some(k),
            _ => None,
        })
        .collect()
}

impl Cx<'_> {
    fn warning(&mut self, code: svsim_common::diag::DiagCode, span: Span, msg: impl Into<String>) {
        self.diags.emit(
            Diagnostic::warning(msg)
                .with_code(code)
                .with_label(Label::primary(span, "")),
        );
    }

    // --------------------------------------------------------------------------------------------
    // 強度・遅延
    // --------------------------------------------------------------------------------------------

    /// 駆動強度のノード (`DriveStrength`) を読む (§28.11、A.2.2.2、A.3.1)。`gate` はゲートの強度なら
    /// その種類 (`pullup`/`pulldown` の 1 個の形と highz の禁止に使う)。形の誤りは `SM0025` で `None`。
    pub(crate) fn drive_strength(
        &mut self,
        n: NodeRef<'_>,
        gate: Option<GateType>,
    ) -> Option<DriveStrengthSpec> {
        let span = self.span_of(n);
        let kws: Vec<(bool, StrengthLevel)> = child_keywords(n)
            .into_iter()
            .filter_map(strength_kw)
            .collect();
        if kws.is_empty() {
            return None; // パーサが診断済み
        }
        let pull = gate.filter(|g| g.class() == GateClass::Pull);
        let bad = |cx: &mut Self, msg: &str| {
            cx.error(
                codes::SM0025,
                span,
                format!("invalid drive strength: {msg} (§28.3.2, A.2.2.2)"),
            );
            None
        };
        if pull.is_some() && kws.iter().any(|&(_, l)| l == StrengthLevel::Highz) {
            return bad(self, "`pullup`/`pulldown` cannot have `highz0`/`highz1`");
        }
        match kws.as_slice() {
            [(one, l)] => match pull {
                Some(GateType::Pullup) if *one => Some(DriveStrengthSpec {
                    zero: None,
                    one: Some(*l),
                    span,
                }),
                Some(GateType::Pulldown) if !*one => Some(DriveStrengthSpec {
                    zero: Some(*l),
                    one: None,
                    span,
                }),
                Some(GateType::Pullup) => {
                    bad(self, "a single strength of `pullup` must be a 1 strength")
                }
                Some(_) => bad(self, "a single strength of `pulldown` must be a 0 strength"),
                None => bad(self, "a 0 strength and a 1 strength are required"),
            },
            [(o1, l1), (o2, l2)] => {
                if o1 == o2 {
                    return bad(
                        self,
                        "the two strengths must be one 0 strength and one 1 strength",
                    );
                }
                if *l1 == StrengthLevel::Highz && *l2 == StrengthLevel::Highz {
                    return bad(
                        self,
                        "`(highz0, highz1)` and `(highz1, highz0)` are not allowed",
                    );
                }
                let (z, o) = if *o1 { (*l2, *l1) } else { (*l1, *l2) };
                Some(DriveStrengthSpec {
                    zero: Some(z),
                    one: Some(o),
                    span,
                })
            }
            _ => bad(self, "too many strengths"),
        }
    }

    /// 遅延を読む (§6.7、§10.3.3、§28.16)。値が `max` 個を超えたら `SM0027` (超えた分は捨てる)。
    /// `max == 0` なら遅延を書けない位置 (`SM0027` で `None`)。
    pub(crate) fn hir_delay(&mut self, d: Delay<'_>, max: usize, what: &str) -> Option<HirDelay> {
        let span = self.span_of(d.syntax());
        if max == 0 {
            self.error(
                codes::SM0027,
                span,
                format!("{what} cannot have a delay (A.3.1)"),
            );
            return None;
        }
        let vals: Vec<Option<AExpr<'_>>> = d.values().collect();
        if vals.len() > max {
            self.error(
                codes::SM0027,
                span,
                format!(
                    "{what} can have at most {max} delay value{} (A.2.2.3, A.3.1)",
                    if max == 1 { "" } else { "s" }
                ),
            );
        }
        let mut ids = vals
            .into_iter()
            .take(max.min(3))
            .map(|v| self.expr(v, NameCtx::Value));
        let rise = ids.next()?;
        let fall = ids.next();
        let turnoff = ids.next();
        Some(HirDelay {
            rise,
            fall,
            turnoff,
            span,
        })
    }

    // --------------------------------------------------------------------------------------------
    // ネットの宣言 (§6.7)
    // --------------------------------------------------------------------------------------------

    /// ネットの宣言 (§6.7): 型・初期値 (宣言の代入) と、強度・電荷強度・遅延・`vectored`/`scalared`。
    pub(crate) fn lower_net_decl(&mut self, nd: NetDecl<'_>) {
        let kind = nd.net_type().and_then(net_kind);
        let mut strength = None;
        let mut charge = None;
        if let Some(sn) = nd.strength() {
            let sp = self.span_of(sn);
            if sn.kind() == SyntaxKind::ChargeStrength {
                if kind == Some(NetKind::Trireg) {
                    charge = child_keywords(sn).into_iter().find_map(charge_kw);
                } else {
                    let k = kind.map_or("this", NetKind::keyword);
                    self.error(
                        codes::SM0026,
                        sp,
                        format!(
                            "a charge strength is allowed only on a `trireg` net, not on a `{k}` net \
                             (§6.7, §28.11)"
                        ),
                    );
                }
            } else {
                strength = self.drive_strength(sn, None);
            }
        }
        let delay = nd
            .delay()
            .and_then(|d| self.hir_delay(d, 3, "a net declaration"));
        let vectoring = nd.vectored_or_scalared().map(|k| {
            if k == Keyword::Vectored {
                Vectoring::Vectored
            } else {
                Vectoring::Scalared
            }
        });
        if vectoring.is_some() && nd.data_type().is_none_or(|dt| dt.ranges().next().is_none()) {
            let h = self.here;
            self.warning(
                codes::SM0033,
                h,
                "`vectored`/`scalared` without a packed range has no effect (§6.9.2)",
            );
        }
        self.check_net_data_type(nd.net_type(), nd.data_type());
        let attrs =
            strength.is_some() || charge.is_some() || delay.is_some() || vectoring.is_some();
        for decl in nd.declarators() {
            self.fill_declarator(decl, nd.data_type());
            let Some(&d) = self.node_decl.get(&decl.id()) else {
                continue;
            };
            if let Some(s) = strength
                && self.m.decls[d].init.is_none()
            {
                self.warning(
                    codes::SM0032,
                    s.span,
                    "a drive strength on a net declaration without an assignment has no effect \
                     (§6.7)",
                );
            }
            if attrs {
                self.m.net_attrs.push(NetDeclAttrs {
                    decl: d,
                    strength,
                    charge,
                    delay,
                    vectoring,
                });
            }
        }
    }

    // --------------------------------------------------------------------------------------------
    // 連続代入 (§10.3)
    // --------------------------------------------------------------------------------------------

    /// 連続代入 (§10.3): 強度 (§10.3.4 推定) と遅延 (§10.3.3) は各代入に同じものを付ける。
    pub(crate) fn lower_cont_assign(&mut self, ca: ContinuousAssign<'_>) {
        let h = self.here;
        let strength = ca.strength().and_then(|s| self.drive_strength(s, None));
        let delay = ca
            .delay()
            .and_then(|d| self.hir_delay(d, 3, "a continuous assignment"));
        for na in ca.assigns() {
            let span = na.syntax().span().unwrap_or(h);
            self.here = span;
            let l = na.lhs();
            let ctx = if matches!(l, Some(AExpr::Name(_))) {
                NameCtx::ImplicitNet
            } else {
                NameCtx::Value
            };
            let lhs = self.expr(l, ctx);
            let rhs = self.expr(na.rhs(), NameCtx::Value);
            self.check_lvalue(lhs, false);
            self.m.cont_assigns.push(ContAssign {
                lhs,
                rhs,
                span,
                strength,
                delay,
            });
        }
    }

    // --------------------------------------------------------------------------------------------
    // ゲート (§28)
    // --------------------------------------------------------------------------------------------

    /// ゲート・スイッチ・`pullup`/`pulldown` のインスタンス化 (§28.3)。
    pub(crate) fn lower_gate(&mut self, gi: GateInstantiation<'_>) {
        // パーサは A.3.1 のゲートのキーワード (`GateType` の 26 種類と同じ集合) でだけ
        // `GateInstantiation` を作るので、ここで外れることは無い。
        let Some(gt) = gi.gate().and_then(GateType::from_keyword) else {
            debug_assert!(
                false,
                "GateInstantiation without a gate keyword: {:?}",
                gi.gate()
            );
            return;
        };
        let class = gt.class();
        let kw = gt.keyword();
        let strength = match gi.strength() {
            Some(s) if !class.allows_strength() => {
                let sp = self.span_of(s);
                self.error(
                    codes::SM0026,
                    sp,
                    format!("`{kw}` cannot have a drive strength (Table 28-2, A.3.1)"),
                );
                None
            }
            Some(s) => self.drive_strength(s, Some(gt)),
            None => None,
        };
        let delay = match gi.delay() {
            Some(d) if class == GateClass::PassEnable => {
                let sp = self.span_of(d.syntax());
                self.unsupported(
                    codes::UN0221,
                    sp,
                    &format!("a delay of `{kw}` (§28.16)"),
                    "a later milestone",
                );
                None
            }
            Some(d) => self.hir_delay(d, class.max_delays(), &format!("`{kw}`")),
            None => None,
        };
        let (min, max) = class.terminal_count();
        for inst in gi.instances() {
            let span = self.span_of(inst.syntax());
            self.here = span;
            if let Some(a) = inst.array() {
                let sp = self.span_of(a.syntax());
                self.unsupported(codes::UN0204, sp, "an array of gate instances", "M2");
                continue;
            }
            let name = inst.name().map(|t| self.tok_sym(t));
            let terms: Vec<Option<AExpr<'_>>> = inst.terminals().collect();
            let terminals: Vec<ExprId> = terms
                .into_iter()
                .map(|t| {
                    // §6.10: 端子の未宣言の単純な識別子は暗黙のネット (m-8)。
                    let ctx = if matches!(t, Some(AExpr::Name(_))) {
                        NameCtx::ImplicitNet
                    } else {
                        NameCtx::Value
                    };
                    self.expr(t, ctx)
                })
                .collect();
            let n = terminals.len();
            if n < min || max.is_some_and(|x| n > x) {
                let want = match max {
                    Some(x) if x == min => format!("{min}"),
                    Some(x) => format!("{min} to {x}"),
                    None => format!("at least {min}"),
                };
                self.error(
                    codes::SM0028,
                    span,
                    format!("`{kw}` takes {want} terminals, found {n} (§28.3, A.3.1)"),
                );
                continue;
            }
            for (i, &t) in terminals.iter().enumerate() {
                let role = class.terminal_role(i, n);
                if matches!(role, TerminalRole::Output | TerminalRole::Inout) {
                    self.check_net_lvalue_terminal(t, kw, role);
                }
            }
            self.m.gates.push(GateDef {
                kind: gt,
                name,
                span: inst.name().map_or(span, |t| t.span()),
                strength,
                delay,
                terminals,
            });
        }
    }

    /// ゲートの出力・双方向の端子がネットの左辺値 (ネット、その選択・連結、階層名) か (A.3.3)。
    fn check_net_lvalue_terminal(&mut self, e: ExprId, kw: &str, role: TerminalRole) {
        let what = if role == TerminalRole::Output {
            "an output"
        } else {
            "an inout"
        };
        let mut work = vec![e];
        while let Some(x) = work.pop() {
            let ex = &self.m.exprs[x];
            let sp = ex.span;
            match &ex.kind {
                ExprKind::Name(d) => {
                    if !matches!(self.m.decls[*d].kind, DeclKind::Net(_)) {
                        let n = self.interner.resolve(self.m.decls[*d].name).to_owned();
                        self.error(
                            codes::SM0029,
                            sp,
                            format!(
                                "{what} terminal of `{kw}` must be a net, but `{n}` is not a net \
                                 (A.3.3)"
                            ),
                        );
                    }
                }
                ExprKind::HierName(_) | ExprKind::Error => {}
                ExprKind::Index { base, .. } | ExprKind::Slice { base, .. } => work.push(*base),
                ExprKind::Concat(items) => work.extend(items.iter().copied()),
                _ => {
                    self.error(
                        codes::SM0029,
                        sp,
                        format!(
                            "{what} terminal of `{kw}` must be a net, a select of a net or a \
                             concatenation of them (A.3.3)"
                        ),
                    );
                }
            }
        }
    }

    // --------------------------------------------------------------------------------------------
    // 手続き的連続代入 (§10.6)
    // --------------------------------------------------------------------------------------------

    /// `assign v = e;` / `force x = e;` (§10.6.1、§10.6.2)。
    pub(crate) fn proc_cont(
        &mut self,
        kind: ProcContKind,
        va: Option<VariableAssign<'_>>,
    ) -> StmtKind {
        let Some(v) = va else {
            return StmtKind::Error;
        };
        let lhs = self.expr(v.lhs(), NameCtx::Value);
        let rhs = self.expr(v.rhs(), NameCtx::Value);
        self.check_in_function(kind, false);
        self.check_proc_cont_target(kind, lhs);
        if let Some((d, sp)) = self.find_auto(rhs) {
            let n = self.interner.resolve(self.m.decls[d].name).to_owned();
            let what = proc_cont_word(kind, false);
            self.error(
                codes::SM0031,
                sp,
                format!("automatic variable `{n}` cannot be used in the right-hand side of {what} (§6.21)"),
            );
        }
        StmtKind::ProcCont { kind, lhs, rhs }
    }

    /// `deassign v;` / `release x;` (§10.6.1、§10.6.2)。
    pub(crate) fn proc_cont_end(
        &mut self,
        kind: ProcContKind,
        target: Option<AExpr<'_>>,
    ) -> StmtKind {
        let target = self.expr(target, NameCtx::Value);
        self.check_in_function(kind, true);
        self.check_proc_cont_target(kind, target);
        StmtKind::ProcContEnd { kind, target }
    }

    /// 関数の中の手続き的連続代入は誤り (`SM0034`。1364-2005 §10.4.4 の関数の制限、記憶。
    /// [要VCS確認 V-121])。
    fn check_in_function(&mut self, kind: ProcContKind, end: bool) {
        if !self.in_function() {
            return;
        }
        let what = match (kind, end) {
            (ProcContKind::Assign, false) => "a procedural `assign`",
            (ProcContKind::Assign, true) => "`deassign`",
            (ProcContKind::Force, false) => "`force`",
            (ProcContKind::Force, true) => "`release`",
        };
        let h = self.here;
        self.error(
            codes::SM0034,
            h,
            format!("a function cannot contain {what} (§10.4.4 of IEEE 1364-2005, §13.4.4)"),
        );
    }

    /// 手続き的連続代入の対象の形 (§10.6.1、§10.6.2)。
    fn check_proc_cont_target(&mut self, kind: ProcContKind, e: ExprId) {
        let what = proc_cont_word(kind, true);
        let mut work = vec![e];
        while let Some(x) = work.pop() {
            let ex = &self.m.exprs[x];
            let sp = ex.span;
            match &ex.kind {
                ExprKind::Name(d) => self.check_proc_cont_decl(kind, *d, sp, false),
                ExprKind::HierName(_) | ExprKind::Error => {}
                ExprKind::Concat(items) => work.extend(items.iter().copied()),
                ExprKind::Index { .. } | ExprKind::Slice { .. } => {
                    if kind == ProcContKind::Assign {
                        self.error(
                            codes::SM0030,
                            sp,
                            format!(
                                "the target of {what} cannot be a bit-select, a part-select or an \
                                 array element (§10.6.1)"
                            ),
                        );
                        continue;
                    }
                    // 選択の根
                    let mut r = x;
                    while let ExprKind::Index { base, .. } | ExprKind::Slice { base, .. } =
                        &self.m.exprs[r].kind
                    {
                        r = *base;
                    }
                    if let ExprKind::Name(d) = self.m.exprs[r].kind {
                        self.check_proc_cont_decl(kind, d, sp, true);
                    }
                }
                _ => self.error(
                    codes::SM0030,
                    sp,
                    format!(
                        "invalid target of {what}: it must be a variable{} or a concatenation of \
                         them (§10.6)",
                        if kind == ProcContKind::Force {
                            ", a net, a constant select of a net"
                        } else {
                            ""
                        }
                    ),
                ),
            }
        }
    }

    /// 対象の宣言 `d` の種類 (`selected` は選択の根)。
    fn check_proc_cont_decl(&mut self, kind: ProcContKind, d: DeclId, sp: Span, selected: bool) {
        let what = proc_cont_word(kind, true);
        let decl = &self.m.decls[d];
        let n = self.interner.resolve(decl.name).to_owned();
        let auto = decl.lifetime == Lifetime::Automatic;
        let msg = match (decl.kind, kind) {
            (DeclKind::Var, ProcContKind::Force) if selected => Some(format!(
                "the target of {what} cannot be a bit-select, a part-select or an array element of \
                 variable `{n}` (§10.6.2)"
            )),
            (DeclKind::Var, _) => None,
            (DeclKind::Net(_), ProcContKind::Force) => None,
            (DeclKind::Net(_), ProcContKind::Assign) => Some(format!(
                "the target of {what} must be a variable, but `{n}` is a net (§10.6.1)"
            )),
            _ => Some(format!("`{n}` cannot be the target of {what} (§10.6)")),
        };
        if let Some(m) = msg {
            self.error(codes::SM0030, sp, m);
        } else if auto {
            self.error(
                codes::SM0031,
                sp,
                format!("automatic variable `{n}` cannot be the target of {what} (§6.21)"),
            );
        }
    }
}

/// 診断の文の中の語 (`target` なら対象の文の名前)。
fn proc_cont_word(kind: ProcContKind, target: bool) -> &'static str {
    match (kind, target) {
        (ProcContKind::Assign, true) => "`assign`/`deassign`",
        (ProcContKind::Force, true) => "`force`/`release`",
        (ProcContKind::Assign, false) => "a procedural `assign`",
        (ProcContKind::Force, false) => "`force`",
    }
}
