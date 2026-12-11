//! 実行: MIR → [`Simulation`] + インタプリタ ([`Interp`]) (plan.md §6、§7.1。M1-T18)。
//!
//! - オプションの写し方 ([`sim_options`]): `--sched-order`、`--fuel` (命令数)、`--max-delta`、
//!   `--max-call-depth`、`--max-frame-words` (ちょうどまで許す、STATUS M1-TP Q-7。数え方は runtime)、
//!   plusargs (先頭の `+` を 1 つ除いて `$test$plusargs`/`$value$plusargs` に渡す。§21.6)。
//! - 名前とソースの表 (`%m`、`$finish` の位置の表示) は [`Simulation::set_interner`]・
//!   [`Simulation::set_source_map`] で与える。
//! - VCD (plan.md §6.7、STATUS「T18 への申し送り」): 書き出し先 ([`VcdOpener`]) は必ず設定する
//!   (しないと `$dumpvars` があっても何も書かない)。CLI は [`FileVcdOpener`] (相対パスは作業ディレクトリ
//!   から)。`--vcd <file>` は [`VcdState::dump_all`](svsim_runtime::vcd::VcdState::dump_all) (設計に
//!   `$dumpvars` が無くても全信号。このとき設計の `$dumpfile` のファイルは書かない)、`--vcd-date` は
//!   `set_date` に現在時刻 ([`vcd_date_now`])。
//!   入出力の誤りは runtime が `RT0107` の警告で出し、実行の後で [`SimRun::vcd_error`] にも返す。
//! - 実行は呼び出したスレッドで行う (インタプリタは Rust の再帰を使わない。plan.md §6.6、R-7)。

use std::io::Write;
use std::sync::{Arc, Mutex};

use svsim_common::diag::{Diagnostic, render_json};
use svsim_common::intern::Interner;
use svsim_common::source::SourceMap;
use svsim_interp::exec::Interp;
use svsim_mir::MirDesign;
use svsim_runtime::vcd::{FileVcdOpener, VcdOpener};
use svsim_runtime::{OutputSink, RtDiag, SimOptions, SimResult, Simulation};

use crate::compile::CompileOutput;
use crate::options::{DiagFormat, Options};

/// コマンドラインのオプションから実行の設定を作る (モジュールの doc)。
pub fn sim_options(o: &Options) -> SimOptions {
    let mut s = SimOptions {
        sched_order: o.sched_order,
        max_call_depth: o.max_call_depth,
        max_frame_words: o.max_frame_words,
        plusargs: o
            .plusargs
            .iter()
            .map(|p| p.strip_prefix('+').unwrap_or(p).to_string())
            .collect(),
        ..SimOptions::default()
    };
    if let Some(f) = o.fuel {
        s.fuel = f;
    }
    if let Some(d) = o.max_delta {
        s.max_delta = d;
    }
    s
}

/// VCD の設定 (モジュールの doc)。
#[derive(Default)]
pub struct VcdSettings {
    /// 書き出し先。`None` なら VCD を書かない (コーパスの runner)。
    pub opener: Option<Box<dyn VcdOpener>>,
    /// `--vcd <file>`: このファイルに全信号を出す。
    pub dump_all: Option<String>,
    /// `$date` の中身 (`None` は固定の文字列)。
    pub date: Option<String>,
}

impl std::fmt::Debug for VcdSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VcdSettings")
            .field("opener", &self.opener.is_some())
            .field("dump_all", &self.dump_all)
            .field("date", &self.date)
            .finish()
    }
}

impl VcdSettings {
    /// CLI の設定: ファイルシステムに書く ([`FileVcdOpener`]、相対パスは作業ディレクトリから)。
    /// `--vcd`、`--vcd-date` を反映する。
    pub fn from_options(o: &Options) -> VcdSettings {
        VcdSettings {
            opener: Some(Box::new(FileVcdOpener::new(None))),
            dump_all: o.vcd.as_ref().map(|p| p.to_string_lossy().into_owned()),
            date: o.vcd_date.then(vcd_date_now),
        }
    }
}

/// 実行の結果。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SimRun {
    /// 終了理由・時刻・終了コード (plan.md §7.2: 0 か 3)。
    pub result: SimResult,
    /// VCD の入出力の誤り (開けない・書けない)。runtime が `RT0107` の警告でも出している。
    pub vcd_error: Option<String>,
}

/// コンパイルの結果の MIR を実行する。MIR が無ければ (コンパイルエラー) `None`。
///
/// MIR の設計を複製する (`c` を後で使う場合のため)。複製しない版は [`simulate_owned`]。
pub fn simulate(
    c: &CompileOutput,
    opts: SimOptions,
    vcd: VcdSettings,
    sink: Box<dyn OutputSink>,
) -> Option<SimRun> {
    let g = c.mir.as_ref()?;
    Some(simulate_design(
        Arc::new(g.design.clone()),
        Arc::clone(&c.interner),
        Arc::clone(&c.sm),
        opts,
        vcd,
        sink,
    ))
}

/// [`simulate`] の、コンパイルの結果を受け取って MIR の設計を複製しない版 (CLI・コーパスの runner。m-6)。
pub fn simulate_owned(
    c: CompileOutput,
    opts: SimOptions,
    vcd: VcdSettings,
    sink: Box<dyn OutputSink>,
) -> Option<SimRun> {
    let g = c.mir?;
    Some(simulate_design(
        Arc::new(g.design),
        c.interner,
        c.sm,
        opts,
        vcd,
        sink,
    ))
}

/// MIR の設計を実行する (名前とソースの表付き)。
///
/// `vcd.dump_all` (`--vcd <file>`) があれば、設計の `$dumpfile` は無視して (そのファイルは書かない)
/// `--vcd` のファイルに全信号を出す (plan.md §6.7。`$dumpvars` も何も足さない)。
pub fn simulate_design(
    design: Arc<MirDesign>,
    names: Arc<Interner>,
    sources: Arc<SourceMap>,
    opts: SimOptions,
    vcd: VcdSettings,
    sink: Box<dyn OutputSink>,
) -> SimRun {
    let mut sim = Simulation::new(Arc::clone(&design), Interp::new(), opts, sink);
    sim.set_interner(Arc::clone(&names));
    sim.set_source_map(sources);
    if let Some(op) = vcd.opener {
        sim.vcd_mut().set_opener(op);
    }
    sim.vcd_mut().set_date(vcd.date);
    if let Some(f) = &vcd.dump_all {
        sim.vcd_mut().dump_all(&design, Some(&names), f);
    }
    let result = sim.run();
    let vcd_error = sim.vcd_mut().io_error().map(str::to_string);
    SimRun { result, vcd_error }
}

/// `--vcd-date` の `$date` の中身: 現在時刻 (UTC、`YYYY-MM-DD HH:MM:SS UTC`)。
pub fn vcd_date_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format_utc(secs)
}

/// UNIX 時刻 (秒) を `YYYY-MM-DD HH:MM:SS UTC` にする (グレゴリオ暦。依存 crate を足さないための自前の実装)。
pub fn format_utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

/// 1970-01-01 からの日数を (年, 月, 日) にする (H. Hinnant の civil_from_days のアルゴリズム)。
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 実行時の診断を出力用の 1 行 (改行付き) にする。`--diag-format` に従う (M1-T18-fix m-2):
/// `human` は `error[RT0001]: … (at time t)`、`json` は [`svsim_common::diag::render_json`] の形
/// (位置は無く、時刻は注記 `at time t`)。
pub fn render_rt_diag(d: &RtDiag, format: DiagFormat) -> String {
    match format {
        DiagFormat::Human => format!("{d}\n"),
        DiagFormat::Json => {
            let diag = Diagnostic::new(d.severity, d.message.clone())
                .with_code(d.code)
                .with_note(format!("at time {}", d.time));
            format!("{}\n", render_json(&SourceMap::new(), &diag))
        }
    }
}

/// ログファイルの書き込みの誤り (最初の 1 件) を共有する入れ物 ([`ConsoleSink::log_error`])。
pub type LogError = Arc<Mutex<Option<String>>>;

/// CLI の出力先: シミュレーションの標準出力をプロセスの標準出力に、実行時の診断を標準エラー出力に書き、
/// `-l` のログファイルがあればどちらもそこにも書く (VCS の `-l` と同じ用途)。
///
/// 標準出力とログはバッファしてまとめて書く (m-6)。標準出力と標準エラー出力の内容の前後が端末で崩れない
/// よう、診断を書く前と [`OutputSink::flush`] (runtime が終了時・`$fflush` で呼ぶ) と、落とすときに
/// 書き出す。ログの書き込みの誤りは最初の 1 件を [`ConsoleSink::log_error`] に残し、以後ログには書かない。
pub struct ConsoleSink {
    out: std::io::BufWriter<std::io::Stdout>,
    log: Option<std::io::BufWriter<std::fs::File>>,
    log_error: LogError,
    format: DiagFormat,
}

impl std::fmt::Debug for ConsoleSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConsoleSink")
            .field("log", &self.log.is_some())
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}

impl ConsoleSink {
    /// 作る (`log` は開いたログファイル、`format` は実行時の診断の形式)。
    pub fn new(log: Option<std::fs::File>, format: DiagFormat) -> Self {
        ConsoleSink {
            out: std::io::BufWriter::with_capacity(1 << 16, std::io::stdout()),
            log: log.map(|f| std::io::BufWriter::with_capacity(1 << 16, f)),
            log_error: Arc::new(Mutex::new(None)),
            format,
        }
    }

    /// ログファイルの書き込みの誤りの入れ物 (シンクを `Simulation` に渡す前に複製を取っておく)。
    pub fn log_error(&self) -> LogError {
        Arc::clone(&self.log_error)
    }

    fn write_log(&mut self, bytes: &[u8]) {
        if let Some(f) = &mut self.log
            && let Err(e) = f.write_all(bytes)
        {
            self.fail_log(e);
        }
    }

    fn fail_log(&mut self, e: std::io::Error) {
        let mut g = self.log_error.lock().unwrap_or_else(|p| p.into_inner());
        g.get_or_insert_with(|| e.to_string());
        self.log = None;
    }

    fn flush_all(&mut self) {
        let _ = self.out.flush();
        if let Some(f) = &mut self.log
            && let Err(e) = f.flush()
        {
            self.fail_log(e);
        }
    }
}

impl OutputSink for ConsoleSink {
    fn write_stdout(&mut self, bytes: &[u8]) {
        // 標準出力が閉じていても止まらない (出力の失敗はシミュレーションの結果に影響させない)
        let _ = self.out.write_all(bytes);
        self.write_log(bytes);
    }

    fn diag(&mut self, d: &RtDiag) {
        let line = render_rt_diag(d, self.format);
        let _ = self.out.flush();
        let _ = std::io::stderr().lock().write_all(line.as_bytes());
        self.write_log(line.as_bytes());
    }

    fn flush(&mut self) {
        self.flush_all();
    }
}

impl Drop for ConsoleSink {
    fn drop(&mut self) {
        self.flush_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svsim_runtime::SchedOrder;

    #[test]
    fn utc_dates() {
        assert_eq!(format_utc(0), "1970-01-01 00:00:00 UTC");
        // 2000-02-29 (閏日) 12:34:56
        assert_eq!(format_utc(951_827_696), "2000-02-29 12:34:56 UTC");
        // 2026-12-11 00:00:00
        assert_eq!(format_utc(1_796_947_200), "2026-12-11 00:00:00 UTC");
        assert!(vcd_date_now().ends_with(" UTC"));
    }

    // plan.md §7.1: オプション → SimOptions。plusargs は先頭の + を 1 つ除く
    #[test]
    fn options_to_sim_options() {
        let o = Options {
            sched_order: SchedOrder::Reverse,
            fuel: Some(123),
            max_delta: Some(7),
            max_call_depth: 50,
            max_frame_words: 999,
            plusargs: vec!["+foo".into(), "+bar=5".into(), "++x".into()],
            ..Options::default()
        };
        let s = sim_options(&o);
        assert_eq!(s.sched_order, SchedOrder::Reverse);
        assert_eq!(s.fuel, 123);
        assert_eq!(s.max_delta, 7);
        assert_eq!(s.max_call_depth, 50);
        assert_eq!(s.max_frame_words, 999);
        assert_eq!(s.plusargs, ["foo", "bar=5", "+x"]);
        // 無指定なら runtime の既定
        let d = sim_options(&Options::default());
        assert_eq!(d.fuel, SimOptions::default().fuel);
        assert_eq!(d.max_delta, SimOptions::default().max_delta);
        assert_eq!(d.max_call_depth, 10_000);
    }
}
