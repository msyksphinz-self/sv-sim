//! 階層名の解決 (IEEE 1800-2023 §23.6、§23.8。M1 は下向きの参照だけ。plan.md §4.5)。
//!
//! 名前の列を、参照したインスタンスから 1 段ずつたどる (再帰しない)。

use svsim_mir::InstId;
use svsim_sema::codes as sm;
use svsim_sema::hir::{DeclId, DeclKind, Lifetime, MODULE_SCOPE, ScopeId, ScopeItem, SubrId};

use crate::codes;
use crate::elab::Elab;
use crate::walk::ModInfo;
use crate::{HierSite, HierTarget, SiteKind};

/// たどっている途中の名前が指すもの。
#[derive(Clone, Copy, Debug)]
enum Item {
    /// インスタンスの中のスコープ (モジュール自身は [`MODULE_SCOPE`])。
    Scope(InstId, ScopeId),
    /// 宣言。
    Decl(InstId, DeclId),
    /// 関数・タスク。
    Subr(InstId, SubrId),
}

impl Elab<'_, '_> {
    /// インスタンス `inst` から見た、階層参照 `site` の解決先。`report` なら誤りを診断する
    /// (特殊化の最初のインスタンスだけ。同じ特殊化の他のインスタンスでも結果の種類は同じ)。
    pub(crate) fn resolve_site(
        &mut self,
        inst: InstId,
        site: &HierSite,
        report: bool,
    ) -> HierTarget {
        match self.resolve_item(inst, site, report) {
            Some(it) => self.finish(it, site, report),
            None => HierTarget::Error,
        }
    }

    fn resolve_item(&mut self, inst: InstId, site: &HierSite, report: bool) -> Option<Item> {
        let m = self.module_of(inst);
        let path = ModInfo::path(m, site.key);
        let segs = &path.segs;
        let first = segs.first()?;
        // 1 つ目の名前 (lib.rs の doc の (1)〜(4))。
        let mut item = if let Some(k) = path.first_instance {
            // 子が作れなかった (未定義のモジュール・再帰。診断済み) なら黙って失敗。
            let c = self.insts[inst]
                .children
                .get(k as usize)
                .copied()
                .flatten()?;
            Item::Scope(c, MODULE_SCOPE)
        } else {
            match m.lookup(site.scope, first.name) {
                Some(ScopeItem::Instance(k)) => {
                    let c = self.insts[inst]
                        .children
                        .get(k as usize)
                        .copied()
                        .flatten()?;
                    Item::Scope(c, MODULE_SCOPE)
                }
                Some(ScopeItem::Block(b)) => Item::Scope(inst, b),
                Some(ScopeItem::Subr(s)) => Item::Subr(inst, s),
                Some(ScopeItem::Decl(d)) => Item::Decl(inst, d),
                None if first.name == m.name => Item::Scope(inst, MODULE_SCOPE),
                None => {
                    if report {
                        let n = self.name(first.name);
                        if self.is_upward(inst, first.name) {
                            self.diags.unsupported(
                                codes::UN0301,
                                site.span,
                                &format!(
                                    "an upward or cross-top hierarchical reference starting at `{n}` (§23.8)"
                                ),
                                "M2",
                            );
                        } else {
                            self.diags.error(
                                codes::EL0008,
                                first.span,
                                format!("hierarchical name `{n}` is not found (§23.6)"),
                            );
                        }
                    }
                    return None;
                }
            }
        };
        // 残りの名前 (下向き)。
        for seg in &segs[1..] {
            let (ci, sc) = match item {
                Item::Scope(i, s) => (i, s),
                Item::Subr(i, s) => (i, self.module_of(i).subrs[s].scope),
                Item::Decl(i, d) => {
                    if report {
                        let tm = self.module_of(i);
                        let n = self.name(tm.decls[d].name);
                        self.diags.error(
                            codes::EL0008,
                            seg.span,
                            format!("`{n}` is not a scope; `.` cannot follow it (§23.6)"),
                        );
                    }
                    return None;
                }
            };
            let tm = self.module_of(ci);
            let scope = &tm.scopes[sc];
            if scope.lifetime == Lifetime::Automatic {
                if report {
                    let n = self.name(seg.name);
                    self.diags.error(
                        sm::SM0022,
                        seg.span,
                        format!(
                            "`{n}` is in an automatic task, function or block and cannot be \
                             referenced by a hierarchical name (§13.3.1, §13.4.2)"
                        ),
                    );
                }
                return None;
            }
            item = match scope.get(seg.name) {
                Some(ScopeItem::Instance(k)) => {
                    let c = self.insts[ci].children.get(k as usize).copied().flatten()?;
                    Item::Scope(c, MODULE_SCOPE)
                }
                Some(ScopeItem::Block(b)) => Item::Scope(ci, b),
                Some(ScopeItem::Subr(s)) => Item::Subr(ci, s),
                Some(ScopeItem::Decl(d)) => Item::Decl(ci, d),
                None => {
                    if report {
                        let n = self.name(seg.name);
                        let mut where_ = self.insts[ci].hier_name.clone();
                        if let Some(sn) = scope.name
                            && sc != MODULE_SCOPE
                        {
                            where_.push('.');
                            where_.push_str(self.name(sn));
                        }
                        self.diags.error(
                            codes::EL0008,
                            seg.span,
                            format!("`{n}` is not found in `{where_}` (§23.6)"),
                        );
                    }
                    return None;
                }
            };
        }
        Some(item)
    }

    /// たどり着いたものを、使われ方に合わせて解決先にする。
    fn finish(&mut self, it: Item, site: &HierSite, report: bool) -> HierTarget {
        let bad = |this: &mut Self, what: &str| {
            if report {
                this.diags.error(
                    codes::EL0009,
                    site.span,
                    format!("this hierarchical name does not refer to {what} (§23.6)"),
                );
            }
            HierTarget::Error
        };
        match (site.kind, it) {
            (SiteKind::Value | SiteKind::Memory, Item::Decl(inst, decl)) => {
                match self.module_of(inst).decls[decl].kind {
                    DeclKind::Var | DeclKind::Net(_) | DeclKind::Event => {
                        HierTarget::Signal { inst, decl }
                    }
                    DeclKind::Param { .. } => {
                        if report {
                            self.diags.unsupported(
                                codes::UN0303,
                                site.span,
                                "a hierarchical reference to a parameter",
                                "M2",
                            );
                        }
                        HierTarget::Error
                    }
                    DeclKind::Genvar => bad(self, "a variable, net or event"),
                }
            }
            (SiteKind::Value | SiteKind::Memory, Item::Scope(..)) => {
                // `$display(top.u1)` のようにスコープを値の位置に書いたもの。スコープの名前を
                // 表示するのは書式の `%m` だけ (§21.2.1.1)。
                if report {
                    self.diags.error(
                        codes::EL0009,
                        site.span,
                        "this hierarchical name refers to a scope (a module instance or a named \
                         block), which cannot be used as a value; use `%m` in a format to print \
                         the name of the current scope (§23.6, §21.2.1.1)",
                    );
                }
                HierTarget::Error
            }
            (SiteKind::Value | SiteKind::Memory, Item::Subr(..)) => bad(
                self,
                "a variable, net or event (a function must be called with an argument list)",
            ),
            (SiteKind::Call | SiteKind::TaskCall, Item::Subr(inst, subr)) => {
                HierTarget::Subr { inst, subr }
            }
            (SiteKind::Call, _) => bad(self, "a function"),
            (SiteKind::TaskCall, _) => bad(self, "a task"),
            (SiteKind::ScopeArg { .. }, Item::Scope(inst, sc)) => HierTarget::Scope {
                inst,
                scope: (sc != MODULE_SCOPE).then_some(sc),
            },
            (SiteKind::ScopeArg { .. }, Item::Subr(inst, s)) => HierTarget::Scope {
                inst,
                scope: Some(self.module_of(inst).subrs[s].scope),
            },
            (SiteKind::ScopeArg { scope_only }, Item::Decl(inst, decl)) => {
                let k = self.module_of(inst).decls[decl].kind;
                if scope_only {
                    bad(
                        self,
                        "a scope (a module instance, a named block, a task or a function)",
                    )
                } else if matches!(k, DeclKind::Var | DeclKind::Net(_) | DeclKind::Event) {
                    HierTarget::Signal { inst, decl }
                } else {
                    bad(self, "a scope or a variable, net or event")
                }
            }
        }
    }

    /// 1 つ目の名前 `name` が、自分・祖先のインスタンスのモジュールの名前か、トップのモジュールの
    /// 名前か (上向き・別のトップからの参照。§23.8 の上向きの名前の解決は、モジュール名で祖先を探す。
    /// M2)。それ以外の名前は `EL0008` (見つからない)。自分のモジュールの名前は呼び出し側で
    /// 自分のインスタンスとして解決済み。
    fn is_upward(&self, inst: InstId, name: svsim_common::Symbol) -> bool {
        let mut cur = Some(inst);
        while let Some(a) = cur {
            if self.module_of(a).name == name {
                return true;
            }
            cur = self.insts[a].parent;
        }
        self.tops.iter().any(|t| self.module_of(*t).name == name)
    }
}
