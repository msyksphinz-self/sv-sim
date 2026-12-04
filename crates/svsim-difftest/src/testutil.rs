//! 単体テスト用の一時ディレクトリ (tempfile を依存に足さないため。Cargo.lock を変えない)。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// drop で消える一時ディレクトリ。
pub struct TempDir(PathBuf);

impl TempDir {
    /// `<temp>/svsim-difftest-<pid>-<n>-<tag>` を作る。
    pub fn new(tag: &str) -> TempDir {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let p =
            std::env::temp_dir().join(format!("svsim-difftest-{}-{n}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }

    /// パス。
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
