//! VCD の出力 (IEEE 1800-2023 §21.7、plan.md §6.7、M1-T17)。
//!
//! このファイルの現在の中身は M1-T13 が置いたフック (N-10) だけ:
//! - [`ChangeLog`]: `RtCtx::store`・NBA の反映・`RtCtx::trigger` で変化した信号の記録 (dirty リスト)。
//!   VCD が有効なときだけ記録し、無効なら費用は bool の検査 1 回。
//! - [`VcdState::end_of_slot`]: 各時刻スロットの Postponed の最後に runtime が呼ぶ。
//! - [`VcdState::on_finish`]: シミュレーションが終わるとき (`$finish`、事象が無くなった等) に呼ぶ。
//!
//! VCD の書き出し状態はスナップショットに入れない (R-25)。中身 (ヘッダ、値の書き出し、`$dumpvars` 等の
//! 状態) は M1-T17 が書く。`$dumpvars` 等のシステムタスク (T16) はこのモジュールの関数を呼ぶ。

use svsim_common::WordArena;
use svsim_mir::{MirDesign, SignalId};

use crate::sched::SimTime;

/// このスロットで変化した信号の記録 (N-10)。記録の順は最初に変化した順 (決定的)。
#[derive(Clone, Debug, Default)]
pub struct ChangeLog {
    enabled: bool,
    mark: Vec<bool>,
    list: Vec<SignalId>,
}

impl ChangeLog {
    /// 信号 `n_signals` 個分の、無効な記録。
    pub fn new(n_signals: usize) -> Self {
        ChangeLog {
            enabled: false,
            mark: vec![false; n_signals],
            list: Vec::new(),
        }
    }

    /// 記録を有効・無効にする (無効にしたら記録を捨てる)。
    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
        if !on {
            self.clear();
        }
    }

    /// 記録が有効か。
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// 信号 `sig` が変化した。
    #[inline]
    pub fn record(&mut self, sig: SignalId) {
        if !self.enabled {
            return;
        }
        let i = sig.as_u32() as usize;
        if i >= self.mark.len() {
            self.mark.resize(i + 1, false);
        }
        if !self.mark[i] {
            self.mark[i] = true;
            self.list.push(sig);
        }
    }

    /// このスロットで変化した信号 (最初に変化した順、重複なし)。
    pub fn changed(&self) -> &[SignalId] {
        &self.list
    }

    /// 記録を空にする (容量は使い回す)。
    pub fn clear(&mut self) {
        for s in self.list.drain(..) {
            self.mark[s.as_u32() as usize] = false;
        }
    }
}

/// VCD の状態。中身は M1-T17。
#[derive(Clone, Debug, Default)]
pub struct VcdState {
    /// 変化した信号の記録 (N-10)。
    pub changes: ChangeLog,
}

impl VcdState {
    /// 設計に合わせた、無効な状態。
    pub fn new(design: &MirDesign) -> Self {
        VcdState {
            changes: ChangeLog::new(design.signals.len()),
        }
    }

    /// 時刻 `now` のスロットの Postponed の最後 (`$strobe`・`$monitor` の後) に呼ばれる (§21.7、N-10)。
    /// そのスロットで変化した信号の最終値を書き出し、記録を空にする (書き出しは M1-T17)。
    pub fn end_of_slot(&mut self, design: &MirDesign, arena: &WordArena, now: SimTime) {
        let _ = (design, arena, now);
        self.changes.clear();
    }

    /// シミュレーションが終わるときに呼ばれる (`$finish` ではそのスロットの Postponed を実行しない。
    /// その時点までの変化を書き出すかは M1-T17 が決める)。
    pub fn on_finish(&mut self, design: &MirDesign, arena: &WordArena, now: SimTime) {
        let _ = (design, arena, now);
        self.changes.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svsim_common::Idx;

    #[test]
    fn change_log_dedups_and_is_free_when_disabled() {
        let mut c = ChangeLog::new(4);
        c.record(SignalId::new(1));
        assert!(c.changed().is_empty());
        c.set_enabled(true);
        c.record(SignalId::new(2));
        c.record(SignalId::new(1));
        c.record(SignalId::new(2));
        assert_eq!(c.changed(), &[SignalId::new(2), SignalId::new(1)]);
        c.clear();
        assert!(c.changed().is_empty());
        c.record(SignalId::new(2));
        assert_eq!(c.changed(), &[SignalId::new(2)]);
    }
}
