//! 外部ツールの実行 (制限時間付き)。
//!
//! 標準出力と標準エラーはファイルに書かせる (パイプの詰まりを避けるため)。標準入力は空
//! (`/dev/null` 相当) にするので、対話の入力待ち (`$stop` など) で止まらない。

use std::fmt;
use std::fs::File;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// 外部ツールの終わり方。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunStatus {
    /// 終了コード付きで終わった。
    Exited(i32),
    /// シグナルなどで終わった (終了コードが無い)。
    Killed,
    /// 制限時間を超えたので止めた。
    TimedOut,
    /// 起動できなかった (コマンドが無いなど)。
    SpawnFailed(String),
}

impl RunStatus {
    /// 終了コード 0 で終わったか。
    pub fn success(&self) -> bool {
        *self == RunStatus::Exited(0)
    }

    /// プロセスが自分で終わったか (終了コードの値は問わない)。
    pub fn finished(&self) -> bool {
        matches!(self, RunStatus::Exited(_))
    }
}

impl fmt::Display for RunStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunStatus::Exited(c) => write!(f, "exit={c}"),
            RunStatus::Killed => write!(f, "killed"),
            RunStatus::TimedOut => write!(f, "timeout"),
            RunStatus::SpawnFailed(m) => write!(f, "spawn-failed ({m})"),
        }
    }
}

/// `program args...` を `cwd` で実行し、標準出力を `stdout_path`、標準エラーを `stderr_path` に書く。
pub fn run_tool(
    program: &str,
    args: &[String],
    cwd: &Path,
    timeout: Duration,
    stdout_path: &Path,
    stderr_path: &Path,
) -> RunStatus {
    let open = |p: &Path| File::create(p).map_err(|e| format!("{}: {e}", p.display()));
    let (out, err) = match (open(stdout_path), open(stderr_path)) {
        (Ok(o), Ok(e)) => (o, e),
        (Err(m), _) | (_, Err(m)) => return RunStatus::SpawnFailed(m),
    };
    let mut child = match Command::new(program)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return RunStatus::SpawnFailed(format!("{program}: {e}")),
    };
    let start = Instant::now();
    let mut sleep = Duration::from_millis(2);
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                return st.code().map_or(RunStatus::Killed, RunStatus::Exited);
            }
            Ok(None) => {}
            Err(e) => return RunStatus::SpawnFailed(format!("{program}: wait: {e}")),
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return RunStatus::TimedOut;
        }
        std::thread::sleep(sleep);
        sleep = (sleep * 2).min(Duration::from_millis(50));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    fn sh(script: &str, dir: &Path, timeout_ms: u64) -> (RunStatus, String, String) {
        let st = run_tool(
            "sh",
            &["-c".into(), script.into()],
            dir,
            Duration::from_millis(timeout_ms),
            &dir.join("o"),
            &dir.join("e"),
        );
        let o = std::fs::read_to_string(dir.join("o")).unwrap();
        let e = std::fs::read_to_string(dir.join("e")).unwrap();
        (st, o, e)
    }

    #[test]
    fn captures_output_and_code() {
        let t = TempDir::new("tool");
        let (st, o, e) = sh(
            "echo out; echo err >&2; pwd >/dev/null; exit 3",
            t.path(),
            10_000,
        );
        assert_eq!(st, RunStatus::Exited(3));
        assert!(!st.success() && st.finished());
        assert_eq!(o, "out\n");
        assert_eq!(e, "err\n");
    }

    #[test]
    fn stdin_is_empty() {
        let t = TempDir::new("stdin");
        let (st, o, _) = sh("cat; echo end", t.path(), 10_000);
        assert!(st.success());
        assert_eq!(o, "end\n");
    }

    #[test]
    fn timeout_and_spawn_failure() {
        let t = TempDir::new("timeout");
        let (st, _, _) = sh("sleep 5", t.path(), 100);
        assert_eq!(st, RunStatus::TimedOut);
        let st = run_tool(
            "svsim-difftest-no-such-command",
            &[],
            t.path(),
            Duration::from_secs(1),
            &t.path().join("o"),
            &t.path().join("e"),
        );
        assert!(matches!(st, RunStatus::SpawnFailed(_)), "{st:?}");
    }
}
