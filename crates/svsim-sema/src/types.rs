//! 宣言の型から `VType` を求める補助 (IEEE 1800-2023 §6.8、§6.11、§7.4、plan.md §4.3、M1-T11)。
//!
//! 範囲の式の値 (定数評価の結果) を受け取って、宣言の型 [`DeclType`] を作る純粋な関数を置く。
//! 範囲の式の型検査と評価は `typeck.rs` が行う。

use svsim_logic::MAX_WIDTH;
use svsim_mir::VType;

use crate::hir::BaseType;

/// 評価済みの範囲 `[left : right]` (§7.4)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Bounds {
    /// 左 (packed では MSB の添字)。
    pub left: i64,
    /// 右 (packed では LSB の添字)。
    pub right: i64,
}

impl Bounds {
    /// 範囲を作る。
    pub const fn new(left: i64, right: i64) -> Self {
        Bounds { left, right }
    }

    /// 要素数 (ビット数) `|left - right| + 1`。
    /// `[i64::MIN : i64::MAX]` のように `u64` に収まらなければ `u64::MAX` (呼び出し側が幅の上限で弾く)。
    pub fn len(self) -> u64 {
        self.left.abs_diff(self.right).saturating_add(1)
    }

    /// 要素数は常に 1 以上 (`is_empty` は常に偽。clippy の約束のため)。
    pub fn is_empty(self) -> bool {
        false
    }

    /// 降順 (`[7:0]` のように左が大きいか等しい)。
    pub fn descending(self) -> bool {
        self.left >= self.right
    }

    /// 添字 `i` の、LSB (右端) を 0 とするビット位置 (§11.5.1)。範囲外でもそのまま計算する
    /// (呼び出し側が範囲外の読みを X にする)。
    pub fn offset_of(self, i: i64) -> i128 {
        if self.descending() {
            i128::from(i) - i128::from(self.right)
        } else {
            i128::from(self.right) - i128::from(i)
        }
    }

    /// 添字 `i` が範囲の中にあるか。
    pub fn contains(self, i: i64) -> bool {
        let (lo, hi) = if self.descending() {
            (self.right, self.left)
        } else {
            (self.left, self.right)
        };
        lo <= i && i <= hi
    }
}

/// 宣言の型 (パラメータ値を確定させた後のもの)。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct DeclType {
    /// 値 (配列なら要素) の型。
    pub vtype: VType,
    /// packed の範囲。スカラ (`reg r;`、暗黙の 1 ビットのネット) と実数・イベントは `None`。
    /// `integer` は `[31:0]`、`time` は `[63:0]` (§6.8)。
    pub packed: Option<Bounds>,
    /// unpacked の次元 (§7.4。宣言の順)。
    pub unpacked: Vec<Bounds>,
}

impl DeclType {
    /// 配列でない型。
    pub fn scalar(vtype: VType) -> Self {
        let packed = match vtype {
            VType::Int { width, .. } if width > 1 => Some(Bounds::new(i64::from(width) - 1, 0)),
            _ => None,
        };
        DeclType {
            vtype,
            packed,
            unpacked: Vec::new(),
        }
    }

    /// 誤りのときに使う型 (1 ビットの 4 値の符号なし)。範囲 `[0:0]` を付けて、選択してもスカラの選択の誤り
    /// (§11.5.1) を重ねて報告しないようにする。
    pub fn error() -> Self {
        DeclType {
            packed: Some(Bounds::new(0, 0)),
            ..DeclType::scalar(VType::LOGIC1)
        }
    }

    /// 範囲の無い 1 ビットの宣言 (`reg r;`、`wire w;`) か。ビット選択・部分選択はできない (§11.5.1)。
    pub fn is_scalar_bit(&self) -> bool {
        self.packed.is_none() && self.vtype.width() == Some(1)
    }

    /// unpacked 配列か。
    pub fn is_array(&self) -> bool {
        !self.unpacked.is_empty()
    }

    /// 選択に使う packed の範囲 (スカラは `[0:0]`)。整数でなければ `None`。
    pub fn select_bounds(&self) -> Option<Bounds> {
        match self.vtype {
            VType::Int { width, .. } => Some(
                self.packed
                    .unwrap_or_else(|| Bounds::new(i64::from(width) - 1, 0)),
            ),
            _ => None,
        }
    }
}

/// 型の作成の誤り。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TypeError {
    /// 幅が [`MAX_WIDTH`] を超える。
    TooWide(u64),
    /// 実数・イベントに packed の範囲を付けた (§6.12、1364-2005 A.2.2.1)。
    RangeOnNonInteger,
}

/// 基本の型・符号・packed の範囲から値の型を作る (§6.8、§6.11 表 6-8、§7.4)。
///
/// - `reg`、キーワードなし (ネット・型の無いポート): 範囲の幅 (無ければ 1)、既定は符号なし。
/// - `integer`: 32 ビット符号付き (範囲は書けない。`[31:0]` として扱う)、`time`: 64 ビット符号なし。
/// - `real`/`realtime`: [`VType::Real`]。
/// - `signing` が `Some` なら符号をそれにする。
/// - Verilog の型はすべて 4 値 (2 値の型は M3)。
pub fn value_type(
    base: BaseType,
    signing: Option<bool>,
    packed: Option<Bounds>,
) -> Result<(VType, Option<Bounds>), TypeError> {
    let fixed = |w: u32, signed: bool| -> Result<(VType, Option<Bounds>), TypeError> {
        if packed.is_some() {
            return Err(TypeError::RangeOnNonInteger);
        }
        Ok((
            VType::int(w, signing.unwrap_or(signed), true),
            Some(Bounds::new(i64::from(w) - 1, 0)),
        ))
    };
    match base {
        BaseType::Integer => fixed(32, true),
        BaseType::Time => fixed(64, false),
        BaseType::Real | BaseType::Realtime => {
            if packed.is_some() {
                Err(TypeError::RangeOnNonInteger)
            } else {
                Ok((VType::Real, None))
            }
        }
        BaseType::Implicit | BaseType::Reg => {
            let w = packed.map_or(1, Bounds::len);
            if w > u64::from(MAX_WIDTH) {
                return Err(TypeError::TooWide(w));
            }
            Ok((VType::int(w as u32, signing.unwrap_or(false), true), packed))
        }
    }
}

/// 値 1 個分の型から、同じ幅・2/4 値で符号だけを変えた型。整数でなければそのまま。
pub fn with_sign(t: VType, signed: bool) -> VType {
    match t {
        VType::Int {
            width, four_state, ..
        } => VType::int(width, signed, four_state),
        other => other,
    }
}

/// 整数型の幅 (整数でなければ 0)。
pub fn width_of(t: VType) -> u32 {
    t.width().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// §6.11 表 6-8 と §6.8 の既定の型。
    #[test]
    fn default_types_6_8() {
        let (t, p) = value_type(BaseType::Reg, None, None).unwrap();
        assert_eq!(t, VType::int(1, false, true));
        assert_eq!(p, None);
        let (t, p) = value_type(BaseType::Integer, None, None).unwrap();
        assert_eq!(t, VType::INTEGER);
        assert_eq!(p, Some(Bounds::new(31, 0)));
        let (t, _) = value_type(BaseType::Time, None, None).unwrap();
        assert_eq!(t, VType::TIME);
        let (t, _) = value_type(BaseType::Realtime, None, None).unwrap();
        assert_eq!(t, VType::Real);
        let (t, _) = value_type(BaseType::Reg, Some(true), Some(Bounds::new(0, 7))).unwrap();
        assert_eq!(t, VType::int(8, true, true));
        assert_eq!(
            value_type(BaseType::Real, None, Some(Bounds::new(1, 0))),
            Err(TypeError::RangeOnNonInteger)
        );
        assert_eq!(
            value_type(
                BaseType::Reg,
                None,
                Some(Bounds::new(i64::from(MAX_WIDTH), 0))
            ),
            Err(TypeError::TooWide(u64::from(MAX_WIDTH) + 1))
        );
    }

    /// §11.5.1: 添字から LSB 基準のビット位置へ。
    #[test]
    fn offsets_11_5_1() {
        let d = Bounds::new(7, 0);
        assert_eq!(d.offset_of(7), 7);
        assert_eq!(d.offset_of(0), 0);
        let a = Bounds::new(0, 7);
        assert_eq!(a.offset_of(0), 7);
        assert_eq!(a.offset_of(7), 0);
        let o = Bounds::new(10, 3);
        assert_eq!(o.offset_of(3), 0);
        assert_eq!(o.len(), 8);
        assert!(o.contains(10) && !o.contains(2));
        // 桁あふれしない。
        assert_eq!(Bounds::new(i64::MIN, i64::MAX).len(), u64::MAX);
    }
}
