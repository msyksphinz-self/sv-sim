//! 指令の状態 (`` `timescale`` 等) とその記録 (`DirectiveStateTable`)、`` `pragma`` と include の記録
//! (plan.md §3.2)。

use std::fmt;
use std::path::PathBuf;

use svsim_common::source::Span;

/// `` `timescale`` の単位 (IEEE 1800-2023 §22.7)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum TimeUnit {
    /// `s`
    S,
    /// `ms`
    Ms,
    /// `us`
    Us,
    /// `ns`
    Ns,
    /// `ps`
    Ps,
    /// `fs`
    Fs,
}

impl TimeUnit {
    /// 綴りから引く (§22.7: `s ms us ns ps fs`)。
    pub fn from_bytes(s: &[u8]) -> Option<TimeUnit> {
        Some(match s {
            b"s" => TimeUnit::S,
            b"ms" => TimeUnit::Ms,
            b"us" => TimeUnit::Us,
            b"ns" => TimeUnit::Ns,
            b"ps" => TimeUnit::Ps,
            b"fs" => TimeUnit::Fs,
            _ => return None,
        })
    }

    /// 綴り。
    pub fn as_str(self) -> &'static str {
        match self {
            TimeUnit::S => "s",
            TimeUnit::Ms => "ms",
            TimeUnit::Us => "us",
            TimeUnit::Ns => "ns",
            TimeUnit::Ps => "ps",
            TimeUnit::Fs => "fs",
        }
    }

    /// 秒に対する 10 の指数 (`ns` → -9)。
    pub fn exponent(self) -> i8 {
        match self {
            TimeUnit::S => 0,
            TimeUnit::Ms => -3,
            TimeUnit::Us => -6,
            TimeUnit::Ns => -9,
            TimeUnit::Ps => -12,
            TimeUnit::Fs => -15,
        }
    }
}

/// `` `timescale`` の値 1 つ (`10 ns` など。§22.7)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct TimeValue {
    /// 数 (1、10、100 のどれか)。
    pub magnitude: u8,
    /// 単位。
    pub unit: TimeUnit,
}

impl TimeValue {
    /// 秒に対する 10 の指数 (`10 ns` → -8)。
    pub fn exponent(self) -> i8 {
        let m = match self.magnitude {
            100 => 2,
            10 => 1,
            _ => 0,
        };
        self.unit.exponent() + m
    }
}

impl fmt::Display for TimeValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.magnitude, self.unit.as_str())
    }
}

/// `` `timescale unit / precision`` (§22.7)。精度は単位より粗くない (検査済み)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Timescale {
    /// 時間の単位。
    pub unit: TimeValue,
    /// 時間の精度。
    pub precision: TimeValue,
}

impl fmt::Display for Timescale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.unit, self.precision)
    }
}

/// `` `default_nettype`` の値 (§22.8)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DefaultNettype {
    /// `wire` (既定)
    Wire,
    /// `tri`
    Tri,
    /// `tri0`
    Tri0,
    /// `tri1`
    Tri1,
    /// `wand`
    Wand,
    /// `triand`
    Triand,
    /// `wor`
    Wor,
    /// `trior`
    Trior,
    /// `trireg`
    Trireg,
    /// `uwire`
    Uwire,
    /// `none` (暗黙のネットを作らない)
    None,
}

impl DefaultNettype {
    /// 綴りから引く (§22.8 の default_nettype_value)。
    pub fn from_bytes(s: &[u8]) -> Option<DefaultNettype> {
        Some(match s {
            b"wire" => DefaultNettype::Wire,
            b"tri" => DefaultNettype::Tri,
            b"tri0" => DefaultNettype::Tri0,
            b"tri1" => DefaultNettype::Tri1,
            b"wand" => DefaultNettype::Wand,
            b"triand" => DefaultNettype::Triand,
            b"wor" => DefaultNettype::Wor,
            b"trior" => DefaultNettype::Trior,
            b"trireg" => DefaultNettype::Trireg,
            b"uwire" => DefaultNettype::Uwire,
            b"none" => DefaultNettype::None,
            _ => return None,
        })
    }
}

/// `` `unconnected_drive`` の値 (§22.9)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum UnconnectedDrive {
    /// `pull0`
    Pull0,
    /// `pull1`
    Pull1,
}

/// ある位置で有効な指令の状態 (§22.3 の `` `resetall`` で既定に戻るもの)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DirectiveState {
    /// `` `timescale`` (§22.7)。指定が無ければ `None` (処理系の既定。sema が決める)。
    pub timescale: Option<Timescale>,
    /// `` `default_nettype`` (§22.8)。既定は `wire`。
    pub default_nettype: DefaultNettype,
    /// `` `celldefine`` の中なら `true` (§22.10)。
    pub celldefine: bool,
    /// `` `unconnected_drive`` (§22.9)。`` `nounconnected_drive`` で `None`。
    pub unconnected_drive: Option<UnconnectedDrive>,
}

impl Default for DirectiveState {
    fn default() -> Self {
        DirectiveState {
            timescale: None,
            default_nettype: DefaultNettype::Wire,
            celldefine: false,
            unconnected_drive: None,
        }
    }
}

/// トークン位置 → 指令の状態の表 (plan.md §3.2)。
///
/// 状態が変わった位置 (その指令の次に出力されるトークンの添字) と、そこからの状態を昇順に持つ。
/// 先頭はファイルの始まり (添字 0) の状態。sema はモジュールの `module` キーワードの添字で
/// [`DirectiveStateTable::at`] を引く。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DirectiveStateTable {
    entries: Vec<(u32, DirectiveState)>,
}

impl DirectiveStateTable {
    /// ファイルの始まりの状態 `initial` だけの表。
    pub fn new(initial: DirectiveState) -> Self {
        DirectiveStateTable {
            entries: vec![(0, initial)],
        }
    }

    /// トークン `token_index` の位置で有効な状態。
    pub fn at(&self, token_index: usize) -> &DirectiveState {
        let k = self
            .entries
            .partition_point(|&(i, _)| i as usize <= token_index);
        // entries[0] の添字は 0 なので k >= 1。
        &self.entries[k - 1].1
    }

    /// 変化点の一覧 (トークンの添字の昇順。先頭は 0)。
    pub fn entries(&self) -> &[(u32, DirectiveState)] {
        &self.entries
    }

    /// ファイルの終わりの状態。
    pub fn last(&self) -> &DirectiveState {
        &self.entries[self.entries.len() - 1].1
    }

    /// 添字 `token_index` から状態 `st` になったことを記録する。同じ添字の記録は上書きする。
    pub(crate) fn record(&mut self, token_index: u32, st: DirectiveState) {
        let last = self.entries.len() - 1;
        if self.entries[last].1 == st {
            return;
        }
        if self.entries[last].0 == token_index {
            self.entries[last].1 = st;
            // 上書きで前と同じ状態になったら、変化点を消す。
            if last > 0 && self.entries[last - 1].1 == st {
                self.entries.pop();
            }
        } else {
            self.entries.push((token_index, st));
        }
    }
}

/// `` `pragma`` 1 件の記録 (§22.11)。M1 は構文を検査して記録するだけ。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PragmaRecord {
    /// 指令の位置 (`` `pragma`` の綴り)。
    pub span: Span,
    /// pragma の名前。
    pub name: String,
    /// 指令の次に出力されるトークンの添字。
    pub token_index: u32,
}

/// `` `include`` 1 件の探索の記録 (`--trace-includes`、plan.md §3.2)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct IncludeTrace {
    /// `` `include`` 指令の位置。
    pub at: Span,
    /// 指定されたファイル名。
    pub name: String,
    /// `<file>` の形なら `true`。
    pub angle: bool,
    /// 試した候補 (探索順)。
    pub candidates: Vec<PathBuf>,
    /// 選んだファイル。見つからなければ `None`。
    pub chosen: Option<PathBuf>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_lookup_and_dedup() {
        let a = DirectiveState::default();
        let b = DirectiveState {
            celldefine: true,
            ..a
        };
        let mut t = DirectiveStateTable::new(a);
        t.record(0, a); // 変化なし
        assert_eq!(t.entries().len(), 1);
        t.record(3, b);
        t.record(5, a);
        t.record(5, b); // 同じ添字の上書きで前と同じ → 変化点を消す
        assert_eq!(t.entries().len(), 2);
        assert_eq!(t.at(0), &a);
        assert_eq!(t.at(2), &a);
        assert_eq!(t.at(3), &b);
        assert_eq!(t.at(100), &b);
        assert_eq!(t.last(), &b);
    }

    /// §22.7: 指数の計算。
    #[test]
    fn time_value_exponent_22_7() {
        let v = TimeValue {
            magnitude: 100,
            unit: TimeUnit::Ps,
        };
        assert_eq!(v.exponent(), -10);
        assert_eq!(v.to_string(), "100ps");
        assert_eq!(TimeUnit::from_bytes(b"us"), Some(TimeUnit::Us));
        assert_eq!(TimeUnit::from_bytes(b"sec"), None);
    }
}
