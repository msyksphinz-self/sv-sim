//! 実行順を変えた実行どうしの比較 (plan.md §6.5 規則 7、§9.3、Q-11)。
//!
//! 競合 (race) の無い設計なら、`--sched-order=fifo`・`reverse`・`shuffle:<seed>` のどれで実行しても
//! 正規化した出力 (と VCD) は同じになる。違えば「競合の疑い」として報告する。

use std::fmt;

use crate::normalize::{LineDiff, NormalizedOutput, compare_lines};
use crate::vcd::{VcdDiff, VcdTrace, compare_vcd};

/// sv-sim の `--sched-order` の値。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SchedOrder {
    /// 通常順 (既定)。
    Fifo,
    /// Active からの取り出しを末尾から (§6.5 規則 7)。
    Reverse,
    /// 同じ領域の中を seed で決まる乱数で並べ替える (Q-11)。
    Shuffle(u64),
}

/// 差分テストで使う shuffle の seed (TC56: 1, 2, 3, 0xdeadbeef。固定)。
pub const SHUFFLE_SEEDS: &[u64] = &[1, 2, 3, 0xdead_beef];

impl SchedOrder {
    /// 差分テストで全設計を実行する順序の一覧 (fifo、reverse、[`SHUFFLE_SEEDS`] の shuffle)。
    /// 先頭の fifo が比較の基準。
    pub fn difftest_orders() -> Vec<SchedOrder> {
        let mut v = vec![SchedOrder::Fifo, SchedOrder::Reverse];
        v.extend(SHUFFLE_SEEDS.iter().map(|&s| SchedOrder::Shuffle(s)));
        v
    }

    /// `--sched-order=` に渡す値 (`fifo`、`reverse`、`shuffle:<seed>`)。
    pub fn cli_value(&self) -> String {
        match self {
            SchedOrder::Fifo => "fifo".into(),
            SchedOrder::Reverse => "reverse".into(),
            SchedOrder::Shuffle(s) => format!("shuffle:{s}"),
        }
    }

    /// [`SchedOrder::cli_value`] の逆。seed は 10 進か `0x` で始まる 16 進。
    pub fn parse(s: &str) -> Option<SchedOrder> {
        match s {
            "fifo" => Some(SchedOrder::Fifo),
            "reverse" => Some(SchedOrder::Reverse),
            _ => {
                let seed = s.strip_prefix("shuffle:")?;
                let n = match seed.strip_prefix("0x") {
                    Some(h) => u64::from_str_radix(h, 16).ok()?,
                    None => seed.parse().ok()?,
                };
                Some(SchedOrder::Shuffle(n))
            }
        }
    }
}

impl fmt::Display for SchedOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.cli_value())
    }
}

/// 1 つの実行順での結果。
#[derive(Debug, Clone)]
pub struct OrderRun {
    /// 実行順。
    pub order: SchedOrder,
    /// 正規化した標準出力。
    pub output: NormalizedOutput,
    /// VCD を比べる設計なら、その VCD。
    pub vcd: Option<VcdTrace>,
}

/// 競合の疑い (実行順で結果が変わった)。
#[derive(Debug, Clone, PartialEq)]
pub struct RaceSuspect {
    /// 基準の実行順 (先頭の実行)。
    pub base: SchedOrder,
    /// 違った実行順。
    pub other: SchedOrder,
    /// 違いの中身。
    pub diff: OrderDiff,
}

/// 実行順の間の違い。
#[derive(Debug, Clone, PartialEq)]
pub enum OrderDiff {
    /// 標準出力が違う。
    Output(LineDiff),
    /// VCD が違う。
    Vcd(VcdDiff),
    /// 片方にだけ VCD がある。
    VcdPresence,
}

impl fmt::Display for RaceSuspect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "race suspected: output differs between --sched-order={} and --sched-order={}: ",
            self.base, self.other
        )?;
        match &self.diff {
            OrderDiff::Output(d) => write!(f, "{d}"),
            OrderDiff::Vcd(d) => write!(f, "{d}"),
            OrderDiff::VcdPresence => write!(f, "VCD produced by only one of them"),
        }
    }
}

/// 実行順を変えた結果を先頭の実行と比べ、違うものを全部返す (空なら全部同じ)。
pub fn compare_orders(runs: &[OrderRun]) -> Vec<RaceSuspect> {
    let Some((base, rest)) = runs.split_first() else {
        return Vec::new();
    };
    rest.iter()
        .filter_map(|r| {
            let diff = if let Some(d) = compare_lines(&base.output, &r.output) {
                OrderDiff::Output(d)
            } else {
                match (&base.vcd, &r.vcd) {
                    (None, None) => return None,
                    (Some(a), Some(b)) => OrderDiff::Vcd(compare_vcd(a, b)?),
                    _ => OrderDiff::VcdPresence,
                }
            };
            Some(RaceSuspect {
                base: base.order,
                other: r.order,
                diff,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalize::normalize_output;
    use crate::vcd::parse_vcd;

    fn run(order: SchedOrder, out: &str) -> OrderRun {
        OrderRun {
            order,
            output: normalize_output(out),
            vcd: None,
        }
    }

    #[test]
    fn orders_and_cli_values() {
        let v: Vec<String> = SchedOrder::difftest_orders()
            .iter()
            .map(SchedOrder::cli_value)
            .collect();
        assert_eq!(
            v,
            [
                "fifo",
                "reverse",
                "shuffle:1",
                "shuffle:2",
                "shuffle:3",
                "shuffle:3735928559"
            ]
        );
        for o in SchedOrder::difftest_orders() {
            assert_eq!(SchedOrder::parse(&o.cli_value()), Some(o));
        }
        assert_eq!(
            SchedOrder::parse("shuffle:0xdeadbeef"),
            Some(SchedOrder::Shuffle(0xdead_beef))
        );
        assert_eq!(SchedOrder::parse("shuffle:"), None);
        assert_eq!(SchedOrder::parse("lifo"), None);
    }

    /// TC39 fifo/reverse の比較: 2 つの出力が違えば「競合の疑い」として報告する (§6.5 規則 7)。
    /// TC57 の競合のある設計の期待値 (fifo `11/00/11`、reverse `11/01/11`) を入力にする。
    #[test]
    fn race_is_reported() {
        let runs = [
            run(SchedOrder::Fifo, "11\n00\n11\n"),
            run(SchedOrder::Reverse, "11\n01\n11\n"),
            run(SchedOrder::Shuffle(1), "11\n00\n11\n"),
        ];
        let r = compare_orders(&runs);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].base, SchedOrder::Fifo);
        assert_eq!(r[0].other, SchedOrder::Reverse);
        let OrderDiff::Output(d) = &r[0].diff else {
            panic!("{:?}", r[0].diff)
        };
        assert_eq!(d.line, 2);
        let s = r[0].to_string();
        assert!(
            s.contains("race suspected") && s.contains("--sched-order=reverse"),
            "{s}"
        );
    }

    #[test]
    fn no_race() {
        let runs: Vec<_> = SchedOrder::difftest_orders()
            .into_iter()
            .map(|o| run(o, "10\n01\n10\n"))
            .collect();
        assert!(compare_orders(&runs).is_empty());
        assert!(compare_orders(&[]).is_empty());
    }

    #[test]
    fn vcd_differences() {
        let v = |b: &str| {
            Some(
                parse_vcd(&format!(
                    "$scope module t $end $var reg 1 ! a $end $upscope $end $enddefinitions $end {b}"
                ))
                .unwrap(),
            )
        };
        let mut a = run(SchedOrder::Fifo, "x\n");
        a.vcd = v("#0 0! #5 1!");
        let mut b = run(SchedOrder::Shuffle(2), "x\n");
        b.vcd = v("#0 0! #5 1! 0! 1!");
        let mut c = run(SchedOrder::Shuffle(3), "x\n");
        c.vcd = v("#0 0! #6 1!");
        let d = run(SchedOrder::Reverse, "x\n");
        let r = compare_orders(&[a, b, c, d]);
        assert_eq!(r.len(), 2);
        assert!(matches!(r[0].diff, OrderDiff::Vcd(_)));
        assert_eq!(r[0].other, SchedOrder::Shuffle(3));
        assert_eq!(r[1].diff, OrderDiff::VcdPresence);
    }
}
