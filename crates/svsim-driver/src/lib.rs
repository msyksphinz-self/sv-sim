//! sv-sim のパイプライン: 入力 (filelist/オプション) からプリプロセス・パース・エラボ・実行まで (M1a/M1b)。
//!
//! 設計は `docs/milestones/M1/plan.md` §2.2, §7 を参照。cli とコーパスの runner の両方から呼ぶ。
//! 中身は M1-T7 (M1a 部分) と M1-T18 (完成) が書く。

#![forbid(unsafe_code)]

pub mod codes;
