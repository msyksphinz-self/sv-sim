//! sv-sim の字句解析・キーワード表・ロスレス CST・パーサ (M1a)。
//!
//! 設計は `docs/milestones/M1/plan.md` §3.1, §3.4, §3.5 を参照。
//! プリプロセッサには依存しない (パーサは [`token`] の `TokenStream` を受け取るだけ。plan.md §2.1)。

#![forbid(unsafe_code)]

pub mod ast;
pub mod codes;
pub mod cst;
pub mod keywords;
pub mod lexer;
pub mod parser;
pub mod syntax_kind;
pub mod token;
pub mod trivia;
