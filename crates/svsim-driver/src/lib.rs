//! sv-sim のパイプライン: 入力 (filelist/オプション) からプリプロセス・パース・エラボ・実行まで (M1a/M1b)。
//!
//! 設計は `docs/milestones/M1/plan.md` §2.2, §3.6, §7 を参照。cli とコーパスの runner の両方から呼ぶ。
//! M1-T7 は M1a の部分 (オプション、filelist、ファイルの読み込み、プリプロセス、並列パース、診断の出力)、
//! M1-T18 がエラボ〜実行を足す。
//!
//! - [`options`] — コマンドラインのオプションと filelist の解釈 (§7.1、R-18)
//! - [`filelist`] — filelist の字句 (注釈、環境変数)
//! - [`frontend`] — 読み込み (R-24)、プリプロセス、並列パース、`--max-errors` (R-31)、大きなスタック (N-5)
//! - [`output`] — 診断の出力
//! - [`commands`] — サブコマンド `preprocess`/`parse` の本体
//! - [`codes`] — DR の診断コードと、全 crate の診断コードの表 (§2.7)

#![forbid(unsafe_code)]

pub mod codes;
pub mod commands;
pub mod filelist;
pub mod frontend;
pub mod options;
pub mod output;

pub use commands::{CommandOutput, parse_command, preprocess_command};
pub use frontend::{
    DEFAULT_STACK_SIZE, FrontStage, FrontendConfig, FrontendOutput, ReadHook, run_frontend,
};
pub use options::{DiagFormat, Options, ParsedArgs, UsageError, parse_args};
