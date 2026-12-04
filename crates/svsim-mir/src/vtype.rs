//! 値の型 [`VType`] (plan.md §4.3、§5.1。Q-3 で svsim-mir に置く。M1-T1)。
//!
//! sema の型検査 (`TExpr`) が全ノードに付け、MIR・インタプリタ・JIT はこれに従うだけで幅や符号を決めない。

/// 式・信号・一時値の型。幅・符号・2/4 値・実数を明示する。
///
/// - 整数型 (IEEE 1800-2023 §6.11): `logic`/`reg`/`integer` などは `four_state: true`、
///   `bit`/`int` などは `four_state: false` (§6.11.2)。packed 型は全体を 1 つの整数として扱う (§6.11.1)。
/// - 実数 (§6.12): `real`/`realtime` は [`VType::Real`] (IEEE 754 倍精度)。
/// - 名前付きイベント (§6.17) は [`VType::Event`]。
/// - 値の無いもの (`void` 関数の戻り値、§13.4.1) は [`VType::Void`]。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum VType {
    /// 整数 (packed のビットベクタ)。
    Int {
        /// ビット幅 (1 以上を想定。0 幅の扱いは型検査が決める)。
        width: u32,
        /// 符号付きか (§11.8.1)。
        signed: bool,
        /// 4 値か (`false` なら 2 値。§6.11.2)。
        four_state: bool,
    },
    /// 倍精度の実数 (§6.12)。
    Real,
    /// 名前付きイベント (§6.17)。
    Event,
    /// 値なし。
    Void,
}

impl VType {
    /// 整数型を作る。
    pub const fn int(width: u32, signed: bool, four_state: bool) -> Self {
        VType::Int {
            width,
            signed,
            four_state,
        }
    }

    /// 1 ビットの 4 値の符号なし (`logic`/`reg`、§6.11)。
    pub const LOGIC1: VType = VType::int(1, false, true);
    /// `integer` (32 ビット、4 値、符号付き。§6.11 表 6-8)。
    pub const INTEGER: VType = VType::int(32, true, true);
    /// `int` (32 ビット、2 値、符号付き。§6.11 表 6-8)。
    pub const INT: VType = VType::int(32, true, false);
    /// `time` (64 ビット、4 値、符号なし。§6.11 表 6-8)。
    pub const TIME: VType = VType::int(64, false, true);

    /// 整数型か。
    pub const fn is_int(self) -> bool {
        matches!(self, VType::Int { .. })
    }

    /// 整数型ならビット幅。それ以外は `None`。
    pub const fn width(self) -> Option<u32> {
        match self {
            VType::Int { width, .. } => Some(width),
            _ => None,
        }
    }

    /// 符号付きの整数型か (実数は `false`)。
    pub const fn is_signed(self) -> bool {
        matches!(self, VType::Int { signed: true, .. })
    }

    /// 4 値の整数型か (実数・イベント・値なしは `false`)。
    pub const fn is_four_state(self) -> bool {
        matches!(
            self,
            VType::Int {
                four_state: true,
                ..
            }
        )
    }
}

impl VType {
    /// この型の値 1 個が占めるワード (`u64`) 数 (plan.md §5.3。M1-T14a で追加)。
    ///
    /// - 整数: M0 の配置の契約どおり、4 値は `2·nw`、2 値は `nw` (`nw = ceil(width / 64)`)。
    /// - 実数: 1 ワード (`f64` のビット列)。
    /// - イベント: 1 ワード (起動の世代カウンタ。plan.md §5.2 の名前付きイベント)。
    /// - 値なし: 0。
    pub const fn storage_words(self) -> u32 {
        match self {
            VType::Int {
                width, four_state, ..
            } => {
                let nw = width.div_ceil(64);
                if four_state { 2 * nw } else { nw }
            }
            VType::Real | VType::Event => 1,
            VType::Void => 0,
        }
    }

    /// 符号を無視して同じ形か (幅・2/4 値・実数/イベント/値なしの別が同じ)。
    ///
    /// ポートコラプスでは両側の符号が違ってよい (plan.md §5.6、R-22)。命令の符号は演算の側が持つので、
    /// 検証器は型をこの関係で比べる。
    pub const fn same_shape(self, other: VType) -> bool {
        match (self, other) {
            (
                VType::Int {
                    width: w1,
                    four_state: f1,
                    ..
                },
                VType::Int {
                    width: w2,
                    four_state: f2,
                    ..
                },
            ) => w1 == w2 && f1 == f2,
            (VType::Real, VType::Real)
            | (VType::Event, VType::Event)
            | (VType::Void, VType::Void) => true,
            _ => false,
        }
    }
}

/// テキスト表示 (MIR の表示に使う。決定的)。`logic[8]`、`logic signed[32]`、`bit[1]`、`real`、`event`、`void`。
impl std::fmt::Display for VType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            VType::Int {
                width,
                signed,
                four_state,
            } => {
                let base = if four_state { "logic" } else { "bit" };
                let s = if signed { " signed" } else { "" };
                write!(f, "{base}{s}[{width}]")
            }
            VType::Real => f.write_str("real"),
            VType::Event => f.write_str("event"),
            VType::Void => f.write_str("void"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 配置の契約 (M0 plan §3.2) のワード数。
    #[test]
    fn storage_words_follow_layout_contract() {
        assert_eq!(VType::int(1, false, true).storage_words(), 2);
        assert_eq!(VType::int(64, false, true).storage_words(), 2);
        assert_eq!(VType::int(65, false, true).storage_words(), 4);
        assert_eq!(VType::int(65, false, false).storage_words(), 2);
        assert_eq!(VType::int(0, false, false).storage_words(), 0);
        assert_eq!(VType::Real.storage_words(), 1);
        assert_eq!(VType::Event.storage_words(), 1);
        assert_eq!(VType::Void.storage_words(), 0);
    }

    #[test]
    fn same_shape_ignores_sign_only() {
        assert!(VType::int(8, true, true).same_shape(VType::int(8, false, true)));
        assert!(!VType::int(8, true, true).same_shape(VType::int(8, true, false)));
        assert!(!VType::int(8, true, true).same_shape(VType::int(9, true, true)));
        assert!(VType::Real.same_shape(VType::Real));
        assert!(!VType::Real.same_shape(VType::INT));
    }

    #[test]
    fn display_is_stable() {
        assert_eq!(VType::int(8, false, true).to_string(), "logic[8]");
        assert_eq!(VType::INT.to_string(), "bit signed[32]");
        assert_eq!(VType::Real.to_string(), "real");
    }

    /// §6.11 表 6-8 の整数型の幅・符号・2/4 値。
    #[test]
    fn predefined_integer_types_6_11() {
        assert_eq!(VType::INTEGER.width(), Some(32));
        assert!(VType::INTEGER.is_signed() && VType::INTEGER.is_four_state());
        assert_eq!(VType::INT.width(), Some(32));
        assert!(VType::INT.is_signed() && !VType::INT.is_four_state());
        assert_eq!(VType::TIME.width(), Some(64));
        assert!(!VType::TIME.is_signed() && VType::TIME.is_four_state());
        assert_eq!(VType::LOGIC1, VType::int(1, false, true));
    }

    /// 実数 (§6.12)・イベント (§6.17)・値なしは整数ではなく、幅を持たない。
    #[test]
    fn non_integer_types() {
        for t in [VType::Real, VType::Event, VType::Void] {
            assert!(!t.is_int());
            assert_eq!(t.width(), None);
            assert!(!t.is_signed());
            assert!(!t.is_four_state());
        }
    }

    #[test]
    fn equality_and_hash_distinguish_fields() {
        use std::collections::HashSet;
        let s: HashSet<VType> = [
            VType::int(8, false, true),
            VType::int(8, true, true),
            VType::int(8, false, false),
            VType::int(9, false, true),
            VType::Real,
        ]
        .into_iter()
        .collect();
        assert_eq!(s.len(), 5);
    }
}
