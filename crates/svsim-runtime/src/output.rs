//! `OutputSink` (plan.md §6.2, §6.4、M1-T13)。
//!
//! シミュレーションの出力 (`$display` 等の標準出力と、実行時の診断) はすべてこのトレイトを通す
//! (M6 でパーティション別のバッファに替えられるように)。`-l` のログファイルへの複製は driver が
//! 自分の実装で行う。

use std::io::Write;
use std::sync::{Arc, Mutex};

use svsim_common::diag::{DiagCode, Severity};

use crate::sched::SimTime;

/// 実行時の診断 1 件 (エラーと警告。plan.md §2.7 の `RT`/`UN`)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RtDiag {
    /// 診断コード。
    pub code: DiagCode,
    /// 重さ。
    pub severity: Severity,
    /// 発生した時刻 (全体の精度の刻み)。
    pub time: SimTime,
    /// 文言。
    pub message: String,
}

impl std::fmt::Display for RtDiag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let sev = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Note => "note",
            Severity::Help => "help",
        };
        write!(
            f,
            "{sev}[{}]: {} (at time {})",
            self.code.0, self.message, self.time
        )
    }
}

/// シミュレーションの出力先。
pub trait OutputSink {
    /// 標準出力に書く (`$display`、`$write`、`$strobe`、`$monitor`、`$finish` の表示等)。
    fn write_stdout(&mut self, bytes: &[u8]);
    /// 実行時の診断を出す。
    fn diag(&mut self, d: &RtDiag);
    /// 溜めた出力を書き出す (`$fflush`、終了時)。
    fn flush(&mut self) {}
}

/// プロセスの標準出力と標準エラーに書く出力先。
#[derive(Debug, Default)]
pub struct StdSink;

impl OutputSink for StdSink {
    fn write_stdout(&mut self, bytes: &[u8]) {
        // 標準出力が閉じていても止まらない (出力の失敗はシミュレーションの結果に影響させない)。
        let _ = std::io::stdout().lock().write_all(bytes);
    }

    fn diag(&mut self, d: &RtDiag) {
        eprintln!("{d}");
    }

    fn flush(&mut self) {
        let _ = std::io::stdout().lock().flush();
    }
}

/// メモリに溜める出力先 (テスト・差分テスト用)。`Clone` した値は同じバッファを共有する。
#[derive(Clone, Debug, Default)]
pub struct MemorySink {
    inner: Arc<Mutex<MemoryBuf>>,
}

#[derive(Debug, Default)]
struct MemoryBuf {
    stdout: Vec<u8>,
    diags: Vec<RtDiag>,
}

impl MemorySink {
    /// 空のバッファ。
    pub fn new() -> Self {
        Self::default()
    }

    /// ここまでの標準出力。
    pub fn stdout(&self) -> Vec<u8> {
        self.lock().stdout.clone()
    }

    /// ここまでの標準出力 (UTF-8 として不正なバイトは置き換える)。
    pub fn stdout_string(&self) -> String {
        String::from_utf8_lossy(&self.lock().stdout).into_owned()
    }

    /// ここまでの診断。
    pub fn diags(&self) -> Vec<RtDiag> {
        self.lock().diags.clone()
    }

    /// バッファを空にする。
    pub fn clear(&self) {
        let mut b = self.lock();
        b.stdout.clear();
        b.diags.clear();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, MemoryBuf> {
        // 他のスレッドが panic してもバッファの内容は使える。
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl OutputSink for MemorySink {
    fn write_stdout(&mut self, bytes: &[u8]) {
        self.lock().stdout.extend_from_slice(bytes);
    }

    fn diag(&mut self, d: &RtDiag) {
        self.lock().diags.push(d.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_sink_shares_buffer() {
        let s = MemorySink::new();
        let mut w: Box<dyn OutputSink> = Box::new(s.clone());
        w.write_stdout(b"hello\n");
        w.diag(&RtDiag {
            code: crate::codes::RT0008,
            severity: Severity::Warning,
            time: 3,
            message: "m".into(),
        });
        assert_eq!(s.stdout_string(), "hello\n");
        assert_eq!(s.diags().len(), 1);
        assert_eq!(s.diags()[0].to_string(), "warning[RT0008]: m (at time 3)");
    }
}
