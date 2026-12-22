//! 連続の書き込み先の添字の定数評価 (IEEE 1800-2023 §10.3.2 の表 10-1、§11.2.1、§13.4.3、M2-T14a-fix)。
//!
//! 連続代入の左辺・ポートの接続・ゲートの出力端子の選択は定数の選択だけだが、型検査は利用者の関数の呼び出しを
//! 含む添字 (`v[clog2(W)]`) を畳み込まない (手続きの式の評価を消さないため)。ここで定数関数込みで評価し、型付きの
//! 木の添字を定数に置き換える。ドライバ表 (`drivers.rs`) と mirgen は同じ木を見るので、必ず同じビットを指す。
//!
//! 評価できない添字 (信号を読む、階層名の関数など) は木に残る。mirgen が `EL0407` にする。

use svsim_sema::consteval::{ConstValue, eval_const};
use svsim_sema::hir::{ExprId, PortDir, TerminalRole};
use svsim_sema::typeck::{SelectKind, TExprId, TExprKind, TyCx};

use crate::ChildSpec;

/// モジュールの連続の書き込み先 (と、別名になりうる入力ポートの接続) の添字を畳み込む。型検査の後に呼ぶ。
pub(crate) fn fold_lvalue_selects(cx: &mut TyCx<'_>, children: &[Option<ChildSpec>]) {
    let m = cx.module;
    // (式, 書き込み先か)。
    let mut roots: Vec<(ExprId, bool)> = m.cont_assigns.iter().map(|c| (c.lhs, true)).collect();
    // 子の側のポートの式: 入力は書き込み先、出力は読むだけ。
    roots.extend(
        m.ports
            .iter()
            .filter_map(|p| Some((p.expr?, p.dir != PortDir::Output))),
    );
    let conns = children.iter().flatten().flat_map(|c| &c.port_conns);
    roots.extend(conns.filter_map(|c| Some((c.expr?, c.dir != PortDir::Input))));
    for g in &m.gates {
        for (i, &t) in g.terminals.iter().enumerate() {
            let role = g.terminal_role(i);
            if matches!(role, TerminalRole::Output | TerminalRole::Inout) {
                roots.push((t, true));
            }
        }
    }
    for (e, write) in roots {
        if let Some(r) = cx.root(e) {
            fold_root(cx, r, write);
        }
    }
}

/// 左辺値の形の木 `root` の選択を畳み込む。根の変換 (入力ポートの接続) の下も見る。左辺値でない部分には触れない。
fn fold_root(cx: &mut TyCx<'_>, root: TExprId, write: bool) {
    let mut work = vec![root];
    while let Some(id) = work.pop() {
        match &cx.texprs[id].kind {
            TExprKind::Conv { arg, .. } => work.push(*arg),
            TExprKind::Concat(v) => work.extend(v.iter().copied()),
            TExprKind::Select { .. } => fold_chain(cx, id, write),
            _ => {}
        }
    }
}

/// 選択の鎖 1 本。X/Z の添字は、書き込み先なら何も書かない (§7.4.6、§11.5.1) ので範囲外の位置にし、読むだけなら
/// 残す (読めば X)。
fn fold_chain(cx: &mut TyCx<'_>, leaf: TExprId, write: bool) {
    let mut chain = Vec::new();
    let mut cur = leaf;
    while let TExprKind::Select { base, sel } = cx.texprs[cur].kind {
        chain.push((cur, sel));
        cur = base;
    }
    if !matches!(
        cx.texprs[cur].kind,
        TExprKind::Signal(_) | TExprKind::Hier(_)
    ) {
        return;
    }
    let mut all = true;
    for (id, sel) in chain {
        let new = match sel {
            SelectKind::BitsConst { .. } => continue,
            SelectKind::Elem { index } => {
                if matches!(cx.texprs[index].kind, TExprKind::Const(_)) {
                    continue;
                }
                match eval_const(cx, index) {
                    Ok(v) if write || !has_unknown(&v) => {
                        let mut x = cx.texprs[index].clone();
                        x.kind = TExprKind::Const(cx.consts.push(v.convert(x.ty)));
                        x.effects = false;
                        Some(SelectKind::Elem {
                            index: cx.texprs.push(x),
                        })
                    }
                    _ => None,
                }
            }
            SelectKind::BitsDyn { lo, width } => match eval_const(cx, lo) {
                Ok(v) => match known_pos(&v) {
                    Some(lo) => Some(SelectKind::BitsConst { lo, width }),
                    None if write => Some(SelectKind::BitsConst {
                        lo: -i64::from(width),
                        width,
                    }),
                    None => None,
                },
                Err(_) => None,
            },
        };
        match new {
            Some(new) => {
                let TExprKind::Select { sel, .. } = &mut cx.texprs[id].kind else {
                    unreachable!("collected above")
                };
                *sel = new;
            }
            None => all = false,
        }
    }
    if all {
        cx.texprs[leaf].effects = false;
    }
}

fn has_unknown(v: &ConstValue) -> bool {
    v.as_logic().is_none_or(|(x, _)| x.has_unknown())
}

/// ビットの位置の値。X/Z を含むか整数でなければ `None`。64 ビットに収まらない値は範囲外なので端に寄せる。
fn known_pos(v: &ConstValue) -> Option<i64> {
    let (x, signed) = v.as_logic()?;
    if x.has_unknown() {
        return None;
    }
    Some(x.to_i64(signed).unwrap_or_else(|| {
        if signed && x.bit(x.width() - 1) == svsim_logic::Logic::L1 {
            i64::MIN
        } else {
            i64::MAX
        }
    }))
}
