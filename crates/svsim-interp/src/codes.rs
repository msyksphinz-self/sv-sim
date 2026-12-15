//! svsim-interp の診断コードの表 (plan.md §2.7。接頭辞 RT、UN)。
//!
//! RT の番号は `RT1xxx` (runtime の `RT0xxx` と範囲を分ける。M1-T13 の決定)。UN の番号は `UN6xxx`
//! (マネージャ決定: interp は UN6xxx)。実行時のエラーはすべて終了コード 3 (plan.md §7.2)。

use svsim_common::diag::DiagCode;

/// MIR の不整合を実行時に見つけた (検証器を通った MIR では起きない。`AutoPlace.up` が env の鎖より
/// 深い等)。
pub const RT1001: DiagCode = DiagCode("RT1001");

/// インタプリタがまだ実行できない終端命令・機能。M1-T15b で `Call`/`Return`/`Fork`/`run_func` を
/// 実装した。M2-T3a から、M2 の MIR の命令 (`DriveDelayed`、`Force`/`Release`/`ProcAssign`/`Deassign`/
/// `OverrideWrite`。M2-T12 で実装) と `%v` の強度付きの引数 (`SysArg::StrengthOf`。M2-T16a で実装) に使う
/// (mirgen はまだ作らない)。
pub const UN6001: DiagCode = DiagCode("UN6001");

/// この crate の全診断コード。一意性は svsim-driver の単体テストで全 crate の表を集めて検査する (plan.md §2.7)。
///
/// コードを足したら `pub const XX0000: DiagCode = DiagCode("XX0000");` を定義し、ここにも並べる。
pub const ALL: &[DiagCode] = &[RT1001, UN6001];
