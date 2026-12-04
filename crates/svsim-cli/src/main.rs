//! `svsim` コマンド (plan.md §7)。svsim-driver の薄い包み。中身は M1-T7 と M1-T18 が書く。

#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    // M1-T1 のスタブ。終了コード 2 = 使い方の誤り (plan.md §7.2)。
    eprintln!("svsim: not implemented yet");
    ExitCode::from(2)
}
