//! sv-sim の ELAB → MIR の変換 (配置、`inst_slots`、CFG、感度、ポートコラプス、初期化。M1b)。
//!
//! 設計は `docs/milestones/M1/plan.md` §5 を参照。MIR の定義は svsim-mir にある (Q-3)。

#![forbid(unsafe_code)]

pub mod body;
pub mod codes;
pub mod design;
pub mod event;
pub mod expr;
pub mod gates;
pub mod init;
pub mod layout;
pub mod nets;
pub mod overrides;
pub mod ports;
pub mod sens;
pub mod slots;
pub mod stmt;
pub mod subr;
pub mod switches;
