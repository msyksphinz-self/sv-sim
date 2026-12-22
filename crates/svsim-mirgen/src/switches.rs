//! 双方向のスイッチ (`tran`/`rtran`/`tranif0/1`/`rtranif0/1`。IEEE 1800-2023 §28.8、M2 plan.md §4.9)。
//!
//! **まだ配線していない** (M2-T14b の残り。MIR のスイッチの表の作り直し (T11b) の後)。使っている設計は [`guard`] が
//! `UN0499` で止める。配線するときに変える所:
//! 1. 単位の判定 (`nets::judge`): elab の `DriverKind::Switch { gate, term }` の付くビットを単位にし、解き方は
//!    `ResMode::Strength`。スイッチは枠を持たない (`Judged::slotted` を立てず、`nets::build` のタップにも入れない)。
//!    遅延のまとめ (`nets::protos`) と合わせて、網の節点になる単位の全ビットが節点に載ること。
//! 2. 網 (`NetTable::comps`/`comp_nodes`/`switches`/`comp_sens`) と `NetUnit::comp`: `gates::build` の後に
//!    [`build`] で作る。制御の端子は `gates::pin_src` と同じ規則 (`gates::pin_table` に載せる)。
//! 3. [`guard`] を外す。

use svsim_elab::ElabDesign;
use svsim_sema::hir::{GateClass, ModuleDef};

use crate::nets::Built;

/// まだ実行できないスイッチの位置。
pub fn guard(m: &ModuleDef) -> impl Iterator<Item = svsim_common::source::Span> + '_ {
    m.gates
        .iter()
        .filter(|g| matches!(g.kind.class(), GateClass::Pass | GateClass::PassEnable))
        .map(|g| g.span)
}

/// スイッチ網の表を作る入口。今は [`guard`] を通った設計だけが来るので、作るものは無い。
pub fn build(elab: &ElabDesign, _b: &mut Built) {
    debug_assert!(
        elab.drivers
            .drivers
            .iter()
            .all(|d| !matches!(d.kind, svsim_elab::DriverKind::Switch { .. }))
    );
}
