//! sv-sim のプリプロセッサ: コンパイラ指令、マクロ、include、条件 (IEEE 1800-2023 §22、M1a)。
//!
//! 設計は `docs/milestones/M1/plan.md` §3.2 を参照。svsim-syntax の字句解析器を駆動してトークン列を出す。
//! 中身は M1-T3 が書く。

#![forbid(unsafe_code)]

pub mod codes;
