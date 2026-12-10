//! ポートコラプスと `PortConn` の判定 (IEEE 1800-2023 §23.3.3、plan.md §5.6、R-22、M1-T14b)。
//!
//! # コラプスの条件 (plan.md §5.6)
//! 親の側の式が**単純な名前** (選択・連結・階層名でない、親のモジュールの変数・ネット)、子のポートが
//! **単純なポート** (宣言そのもの) で、次の全部を満たすとき、子のポートの局所番号が親の信号の実体を指す
//! (`inst_slots` を共有し、別の信号を作らない)。子の名前は `SignalInfo.aliases` に残す。
//! - 入力ポート: 子のポートの宣言がネット (親の側はネットでも変数でもよい)。
//! - 出力ポート: 親の側がネット (子のポートはネットでも `output reg` の変数でもよい)。
//! - 幅、2/4 値、実数の別、unpacked 配列の形 (宣言の範囲) が同じ。**符号は違ってよい** (各側の本体は
//!   自分の宣言の型で読む。R-22)。
//! - 同じ子のインスタンスで、同じ子の宣言を 2 つのポートでコラプスしない (2 つ目以降は接続にする)。
//!
//! `inout` は M1 では扱わない (sema が `UN0211` 済み。接続を作らない)。
//!
//! # コラプスしない接続 (plan.md §5.6)
//! `ProcKind::PortConn` の連続代入 (親の特殊化のプロセス) にする。入力ポートは親 → 子、出力ポートは
//! 子 → 親。幅の違いは §23.3.3 に従って拡張・切り詰め (代入と同じ。警告は型検査の `SM0123`)。
//! - 入力ポートの親の側の式は、型検査がポートの型へ変換済み (`typeck_port_conn`)。
//! - 出力ポートの親の側の式は左辺値 (変換なし) なので、**ポートの型 → 接続先の型**の変換を mirgen が
//!   入れる ([`out_conversions`]。STATUS「T11 の申し送り」)。

use std::collections::HashSet;

use svsim_elab::{PortConn, PortInfo, Specialization, TypedModule};
use svsim_mir::{LocalSigId, VType};
use svsim_sema::hir::{DeclId, DeclKind, ExprId, ExprKind, ModuleDef, PortDir};
use svsim_sema::typeck::ConvKind;

/// ポート 1 個の接続の扱い。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PortAction {
    /// 接続が無い (`.a()`、位置指定の空)。何も作らない (入力のネットはドライバが無いので Z)。
    Unconnected,
    /// コラプスする: 子のポートの宣言 `child_decl` が親の宣言 `parent_decl` の実体を指す。
    Collapse {
        /// 親の宣言。
        parent_decl: DeclId,
        /// 子の宣言。
        child_decl: DeclId,
    },
    /// `ProcKind::PortConn` の連続代入にする。
    Conn,
    /// `inout` (M2)。何も作らない。
    Skip,
}

/// 2 つの宣言の型がコラプスできる形か (幅、2/4 値、実数の別、unpacked 配列の形が同じ。符号は無視。R-22)。
pub fn same_storage_shape(
    a: &svsim_sema::types::DeclType,
    b: &svsim_sema::types::DeclType,
) -> bool {
    a.vtype.same_shape(b.vtype) && a.unpacked == b.unpacked
}

/// ポート接続 1 個の扱いを決める (§23.3.3、plan.md §5.6)。
///
/// `parent`/`parent_typed` は親のモジュールと特殊化の型、`child`/`child_spec` は子の側、`port` は子の
/// ポート、`taken` は同じ子のインスタンスで既にコラプスした子の宣言。
pub fn decide(
    parent: &ModuleDef,
    parent_typed: &TypedModule,
    conn: &PortConn,
    child: &ModuleDef,
    child_spec: &Specialization,
    port: &PortInfo,
    taken: &HashSet<DeclId>,
) -> PortAction {
    if conn.dir == PortDir::Inout || port.dir == PortDir::Inout {
        return PortAction::Skip;
    }
    let Some(e) = conn.expr else {
        return PortAction::Unconnected;
    };
    let ExprKind::Name(pd) = parent.exprs[e].kind else {
        return PortAction::Conn;
    };
    let Some(cd) = port.decl else {
        return PortAction::Conn;
    };
    if taken.contains(&cd) {
        return PortAction::Conn;
    }
    let pk = parent.decls[pd].kind;
    let ck = child.decls[cd].kind;
    let kinds_ok = match conn.dir {
        PortDir::Input => {
            matches!(pk, DeclKind::Var | DeclKind::Net(_)) && matches!(ck, DeclKind::Net(_))
        }
        PortDir::Output => {
            matches!(pk, DeclKind::Net(_)) && matches!(ck, DeclKind::Var | DeclKind::Net(_))
        }
        PortDir::Inout => false,
    };
    if !kinds_ok {
        return PortAction::Conn;
    }
    if !same_storage_shape(parent_typed.decl_type(pd), child_spec.typed.decl_type(cd)) {
        return PortAction::Conn;
    }
    PortAction::Collapse {
        parent_decl: pd,
        child_decl: cd,
    }
}

/// 子のポートの式に現れる子の宣言 (出現順、重複なし)。単純なポートはその宣言だけ。
/// 式の無いポート (空のポート) は空。作業用の列でたどる。
pub fn port_child_decls(child: &ModuleDef, port: &PortInfo) -> Vec<DeclId> {
    let mut out = Vec::new();
    let mut seen: HashSet<DeclId> = HashSet::new();
    let Some(root) = port.expr else {
        out.extend(port.decl);
        return out;
    };
    let mut work: Vec<ExprId> = vec![root];
    while let Some(e) = work.pop() {
        match &child.exprs[e].kind {
            ExprKind::Name(d) => {
                if matches!(
                    child.decls[*d].kind,
                    DeclKind::Var | DeclKind::Net(_) | DeclKind::Event
                ) && seen.insert(*d)
                {
                    out.push(*d);
                }
            }
            ExprKind::Index { base, .. } | ExprKind::Slice { base, .. } => {
                // 添字の式は定数 (ポートの式の選択は定数。§23.2.2.1)。
                work.push(*base);
            }
            ExprKind::Concat(items) => work.extend(items.iter().rev().copied()),
            _ => {}
        }
    }
    out
}

/// コラプスしないポート接続 1 個 (`ProcKind::PortConn` の本体の元。T14c が本体を作る)。
///
/// 本体は**親の特殊化**のコード。親の信号は親の局所番号で、子のポートの信号は規則 (4) の局所番号
/// (`child_slots`) で指す (plan.md §5.1 の番号付けの補足。`slots.rs`)。
#[derive(Clone, Debug, PartialEq)]
pub struct PortConnSource {
    /// 子のインスタンスの定義の番号 (親のモジュールの `instances` の添字)。
    pub def: u32,
    /// 子のポートの番号。
    pub port: u32,
    /// 方向 (`Input` か `Output`)。
    pub dir: PortDir,
    /// 親の側の式 (親のモジュールの式。型付きの木は親の特殊化の `TypedModule::root`)。入力ポートなら
    /// ポートの型へ変換済みの値、出力ポートなら左辺値 (書き込み先)。
    pub parent_expr: ExprId,
    /// 子の特殊化。
    pub child_spec: svsim_elab::SpecId,
    /// 子のポートの式 (子のモジュールの式。型付きの木は子の特殊化の `TypedModule::root` の左辺値)。
    /// 式の無い単純なポートなら `None` (そのときは `child_slots[0]` の信号全体)。
    pub child_expr: Option<ExprId>,
    /// 子のポートの式に現れる子の宣言 → 親の特殊化の局所番号 (規則 (4))。
    pub child_slots: Vec<(DeclId, LocalSigId)>,
    /// ポートの型 (子の側。入力ポートなら書き込む値の型、出力ポートなら読む値の型)。
    pub port_ty: VType,
    /// 出力ポートの変換 (ポートの型 → 親の側の左辺値の型。各段の結果の型付き)。入力ポートは空
    /// (型検査が変換済み)。
    pub out_conv: Vec<(ConvKind, VType)>,
}

/// 代入と同じ変換の列 (`from` の値を `to` の書き込み先へ。§23.3.3、§10.7、§6.12.1)。
///
/// 型検査 (plan.md §4.3) と同じ順: 幅の変換 (拡張は `from` の符号、§11.8.2) → 2/4 値の変換。
/// 整数 → 実数は `ToReal` (元の符号)、実数 → 整数は `RealToInt`。各段の結果の型を付けて返す
/// (中間の型の符号は `to` の符号)。同じ形なら空。
pub fn out_conversions(from: VType, to: VType) -> Vec<(ConvKind, VType)> {
    let mut v = Vec::new();
    match (from, to) {
        (
            VType::Int {
                width: wf,
                signed: sf,
                four_state: ff,
            },
            VType::Int {
                width: wt,
                signed: st,
                four_state: ft,
            },
        ) => {
            if wf < wt {
                v.push((ConvKind::Extend { signed: sf }, VType::int(wt, st, ff)));
            } else if wf > wt {
                v.push((ConvKind::Truncate, VType::int(wt, st, ff)));
            }
            if ff && !ft {
                v.push((ConvKind::ToTwoState, to));
            } else if !ff && ft {
                v.push((ConvKind::ToFourState, to));
            }
        }
        (VType::Int { signed, .. }, VType::Real) => v.push((ConvKind::ToReal { signed }, to)),
        (VType::Real, VType::Int { .. }) => v.push((ConvKind::RealToInt, to)),
        _ => {}
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// §23.3.3 (代入と同じ規則): 狭い出力を広い線へは出力の符号で拡張、広い出力は切り詰め。
    #[test]
    fn out_conversions_23_3_3() {
        let u4 = VType::int(4, false, true);
        let s4 = VType::int(4, true, true);
        let u8 = VType::int(8, false, true);
        assert!(out_conversions(u8, u8).is_empty());
        // 符号だけの違いは変換しない (R-22)。
        assert!(out_conversions(s4, u4).is_empty());
        assert_eq!(
            out_conversions(u4, u8),
            vec![(ConvKind::Extend { signed: false }, u8)]
        );
        assert_eq!(
            out_conversions(s4, u8),
            vec![(ConvKind::Extend { signed: true }, u8)]
        );
        assert_eq!(out_conversions(u8, u4), vec![(ConvKind::Truncate, u4)]);
        let b8 = VType::int(8, false, false);
        assert_eq!(
            out_conversions(u4, b8),
            vec![
                (
                    ConvKind::Extend { signed: false },
                    VType::int(8, false, true)
                ),
                (ConvKind::ToTwoState, b8)
            ]
        );
        assert_eq!(
            out_conversions(s4, VType::Real),
            vec![(ConvKind::ToReal { signed: true }, VType::Real)]
        );
        assert_eq!(
            out_conversions(VType::Real, u8),
            vec![(ConvKind::RealToInt, u8)]
        );
    }
}
