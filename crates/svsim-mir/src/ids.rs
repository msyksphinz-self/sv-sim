//! MIR の ID 型 (plan.md §5.1。M1-T1)。
//!
//! すべて [`svsim_common::define_index!`] で定義した `u32` の newtype で、
//! [`svsim_common::IndexVec`] の添字に使う。番号の振り方は各表を作る側 (elab、mirgen) が決め、決定的にする。

use svsim_common::define_index;

define_index! {
    /// 実体の信号 (設計全体で一意。ポートコラプスの後)。`MirDesign.signals` の添字。
    pub struct SignalId;
}
define_index! {
    /// 特殊化の中の信号の番号。実行時にインスタンスごとの `inst_slots` で [`SignalId`] に変える
    /// (番号付けの規則は plan.md §5.1)。
    pub struct LocalSigId;
}
define_index! {
    /// インスタンス。ELAB の前順 (DFS) の番号と同じで、svsim-elab もこの型を使う (plan.md §4.5)。
    pub struct InstId;
}
define_index! {
    /// MIR の特殊化 (モジュール × パラメータ値)。
    pub struct MirSpecId;
}
define_index! {
    /// プロセスの本体 (特殊化ごとに 1 つ)。
    pub struct ProcId;
}
define_index! {
    /// プロセスの実体 = ([`ProcId`], [`InstId`])。時刻 0 に起動する単位 (plan.md §6.5 規則 1 の順)。
    pub struct ProcInstId;
}
define_index! {
    /// 関数・タスク・合成関数の本体 (特殊化ごとに 1 つ)。
    pub struct FuncId;
}
define_index! {
    /// 特殊化の中の「別のインスタンスへの参照」(下向き階層のサブルーチン呼び出し)。`inst_refs` で [`InstId`] に変える。
    pub struct InstRefId;
}
define_index! {
    /// 本体 (`Body`) の中の基本ブロック。
    pub struct BlockId;
}
define_index! {
    /// 本体の中の一時値 (フレーム上に置く。plan.md §5.4)。
    pub struct TempId;
}
define_index! {
    /// automatic 変数 (フレーム上に置く。plan.md §5.4)。
    pub struct AutoId;
}
define_index! {
    /// 感度リスト (`MirDesign.sens` の添字。[`LocalSigId`] で書く)。
    pub struct SensId;
}
define_index! {
    /// ドライバ (連続代入、ポート接続、手続きの書き込み元のプロセス。plan.md §5.6)。
    pub struct DriverId;
}
define_index! {
    /// 特殊化の中の相対スコープ (名前付きブロック、サブルーチン)。`%m` の表示に使う (plan.md §5.1)。
    pub struct MirScopeId;
}
define_index! {
    /// 事前に解析した書式 (`MirDesign.formats` の添字。`FormatSpec`)。
    pub struct FmtId;
}
define_index! {
    /// 定数プール (`MirDesign.consts`、[`crate::layout::ConstPool`]) の中の定数 (M1-T14a で追加)。
    pub struct ConstRef;
}

define_index! {
    /// 解決単位 (`NetTable.units` の添字。インスタンスごとの実体。plan M2 §4.1、M2-T3a)。
    pub struct UnitId;
}
define_index! {
    /// ドライバの枠 (`NetTable.slots` の添字。インスタンスごとの実体。plan M2 §4.1、M2-T3a)。
    pub struct DrvSlotId;
}
define_index! {
    /// ゲートの実体 (`NetTable.gates` の添字。plan M2 §4.10、M2-T3a)。
    pub struct GateId;
}
define_index! {
    /// スイッチ網 (`NetTable.comps` の添字。plan M2 §4.9、M2-T3a)。
    pub struct CompId;
}
define_index! {
    /// 上書き (`force`/`assign`) の位置。**特殊化ごと**の表 `SpecInfo.overrides` の添字
    /// (plan M2 §5.1、R-8、M2-T3a)。runtime の状態の鍵は `(InstId, OverrideSiteId)`。
    pub struct OverrideSiteId;
}

define_index! {
    /// インスタンスごとにビットの位置が違う駆動の位置 ([`crate::ir::Inst::DrivePart`])。**特殊化ごと**の番号で、
    /// 位置は `NetTable.drives` を (インスタンス, この番号) で引く (M2-T14a-slot)。
    pub struct DrivePosId;
}

#[cfg(test)]
mod tests {
    use super::*;
    use svsim_common::{Idx, IndexVec};

    #[test]
    fn ids_roundtrip_and_index_tables() {
        assert_eq!(SignalId::new(5).index(), 5);
        assert_eq!(LocalSigId::from_u32(7).as_u32(), 7);
        assert_eq!(InstId::new(0), InstId::from_u32(0));
        assert!(ProcInstId::new(1) < ProcInstId::new(2));

        let mut t: IndexVec<FuncId, &str> = IndexVec::new();
        let f0 = t.push("f0");
        let f1 = t.push("f1");
        assert_eq!((f0.index(), f1.index()), (0, 1));
        assert_eq!(t[f1], "f1");
    }

    #[test]
    fn all_ids_are_u32_sized() {
        use std::mem::size_of;
        assert_eq!(size_of::<SignalId>(), 4);
        assert_eq!(size_of::<LocalSigId>(), 4);
        assert_eq!(size_of::<InstId>(), 4);
        assert_eq!(size_of::<MirSpecId>(), 4);
        assert_eq!(size_of::<ProcId>(), 4);
        assert_eq!(size_of::<ProcInstId>(), 4);
        assert_eq!(size_of::<FuncId>(), 4);
        assert_eq!(size_of::<InstRefId>(), 4);
        assert_eq!(size_of::<BlockId>(), 4);
        assert_eq!(size_of::<TempId>(), 4);
        assert_eq!(size_of::<AutoId>(), 4);
        assert_eq!(size_of::<SensId>(), 4);
        assert_eq!(size_of::<DriverId>(), 4);
        assert_eq!(size_of::<MirScopeId>(), 4);
        assert_eq!(size_of::<FmtId>(), 4);
        assert_eq!(size_of::<ConstRef>(), 4);
        assert_eq!(size_of::<UnitId>(), 4);
        assert_eq!(size_of::<DrvSlotId>(), 4);
        assert_eq!(size_of::<GateId>(), 4);
        assert_eq!(size_of::<CompId>(), 4);
        assert_eq!(size_of::<OverrideSiteId>(), 4);
        assert_eq!(size_of::<DrivePosId>(), 4);
    }
}
