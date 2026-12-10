//! sv-sim のパイプライン: 入力 (filelist/オプション) からプリプロセス・パース・エラボ・実行まで (M1a/M1b)。
//!
//! 設計は `docs/milestones/M1/plan.md` §2.2, §3.6, §7 を参照。cli とコーパスの runner の両方から呼ぶ。
//! M1-T7 は M1a の部分 (オプション、filelist、ファイルの読み込み、プリプロセス、並列パース、診断の出力)、
//! M1-T18 がエラボ〜実行 (sema、エラボ、MIR 生成、実行、`elab`/`mir`/`run`) を足した。
//!
//! - [`options`] — コマンドラインのオプションと filelist の解釈 (§7.1、R-18)
//! - [`filelist`] — filelist の字句 (注釈、環境変数)
//! - [`frontend`] — 読み込み (R-24)、プリプロセス、並列パース、`--max-errors` (R-31)、大きなスタック (N-5)
//! - [`output`] — 診断の出力
//! - [`mod@compile`] — sema の lowering、エラボ (`-v`/`-y`/`+libext+`)、MIR 生成 (M1-T18)
//! - [`simulate`] — 実行 (Simulation + インタプリタ、VCD、出力先。M1-T18)
//! - [`commands`] — サブコマンド `preprocess`/`parse`/`elab`/`mir`/`run` の本体
//! - [`codes`] — DR の診断コードと、全 crate の診断コードの表 (§2.7)

#![forbid(unsafe_code)]

pub mod codes;
pub mod commands;
pub mod compile;
pub mod filelist;
pub mod frontend;
pub mod options;
pub mod output;
pub mod simulate;

pub use commands::{
    CommandOutput, compile_for_run, elab_command, mir_command, parse_command, preprocess_command,
    run_command, run_exit_code,
};
pub use compile::{CompileConfig, CompileOutput, CompileStage, build_bodies, compile};
pub use frontend::{
    DEFAULT_STACK_SIZE, FrontStage, FrontendConfig, FrontendOutput, ReadHook, run_frontend,
};
pub use options::{DiagFormat, Options, ParsedArgs, UsageError, parse_args};
