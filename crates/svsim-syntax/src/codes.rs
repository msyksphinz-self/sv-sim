//! svsim-syntax の診断コードの表 (plan.md §2.7。接頭辞 LX (字句解析)、SY (構文解析)、UN)。

use svsim_common::diag::DiagCode;

/// この crate の全診断コード。一意性は svsim-driver の単体テストで全 crate の表を集めて検査する (plan.md §2.7)。
///
/// コードを足したら `pub const XX0000: DiagCode = DiagCode("XX0000");` を定義し、ここにも並べる。
pub const ALL: &[DiagCode] = &[];
