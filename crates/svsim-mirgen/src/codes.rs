//! svsim-mirgen の診断コードの表 (plan.md §2.7。接頭辞 EL、UN)。
//!
//! EL の番号はこの crate では `EL04xx`、UN の番号は `UN04xx` を使う (crate ごとに範囲を分ける。
//! elab は `EL00xx`/`UN03xx`)。

use svsim_common::diag::DiagCode;

/// 信号 (unpacked 配列を含む) の配置がアリーナのアドレス空間 (`u32` ワード) に収まらない
/// (plan.md §5.3、R-24。panic せずに診断する)。
pub const EL0401: DiagCode = DiagCode("EL0401");
/// 設計全体の信号の配置、またはインスタンスごとの信号表 (`inst_slots`/`inst_refs`) が `u32` の範囲を
/// 溢れる (plan.md §5.1、R-24)。
pub const EL0402: DiagCode = DiagCode("EL0402");

/// この crate の全診断コード。一意性は svsim-driver の単体テストで全 crate の表を集めて検査する (plan.md §2.7)。
///
/// コードを足したら `pub const XX0000: DiagCode = DiagCode("XX0000");` を定義し、ここにも並べる。
pub const ALL: &[DiagCode] = &[EL0401, EL0402];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_unique_and_well_formed() {
        let mut v: Vec<&str> = ALL.iter().map(|c| c.0).collect();
        for c in &v {
            assert!(c.starts_with("EL04") || c.starts_with("UN04"), "{c}");
            assert_eq!(c.len(), 6);
        }
        let n = v.len();
        v.sort_unstable();
        v.dedup();
        assert_eq!(v.len(), n);
    }
}
