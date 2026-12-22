//! `svsim-logic` の参照モデル (差分テストのオラクル、テスト専用)。
//!
//! 規格 (IEEE 1800-2023) の真理値表を 1 ビットずつそのまま書いた素朴な実装。
//! `svsim-logic` には依存しない。値の受け渡しは bits 文字列で行う (plan.md §5.1)。
//! 速度は考えず、規格との対応 (条番号コメント) と読みやすさを優先する。
//!
//! # 関数の形の規則
//! - 全演算は自由関数で、オペランドは `&RefVec`。2 値版は無い (2 値の挙動は、X/Z を含まない入力の
//!   結果に [`to_two_state`] を適用して確かめる)。
//! - 本体のカーネルが `dst` を取る位置には、結果を新しく作るものは**結果の幅** (`usize`) を取り、
//!   結果を返す (例: `resize(width, x, signed)`, `get_slice(width, src, idx)`,
//!   `from_string_bytes(width, bytes)`, `from_f64_round(width, v)`)。
//!   `dst` を読み書きするもの (`set_slice`) は `&RefVec` を受けて新しい値を返す。
//! - `signed` やインデックスなどの引数は、本体の関数 (plan.md §3.5) と同じ順に取る。
//! - オペランドの幅の規則 (§11.6.1、plan.md §3.6) は呼び出し側の責務。文脈決定のオペランドの幅が
//!   揃っていなければ panic する。
//!
//! # 演算の方針 (plan.md §5.1)
//! - ビット演算、リダクション、等価、ワイルドカード、casez/casex、`?:` のマージ、エッジ:
//!   規格の真理値表を 4×4 の表として書き、ビットごとに適用する。
//! - シフト、連結、選択、拡張: `Vec` の要素の並べ替え。
//! - 算術、比較、べき乗、`$clog2`: X/Z があれば全 X (`$clog2` は `None`)。無ければ `BigInt` で計算し、
//!   `2^w` の剰余を取る。
//!
//! # 強度とスイッチ網 (M2-T2、plan (M2) §3.8)
//! - [`strength`]: 強度付きの値 (§28.11〜§28.15)。値は「取りうる曖昧でない値の集合」(区間) で、
//!   組み合わせは全点の組の総当たり (表を使わない)。
//! - [`switch_net`]: スイッチ網 (§28.8) の参照モデル (M2-T11b-ref)。性質の総当たり、世界の列挙
//!   ([`settle_network`])、答えの検査器 ([`verify_solution`])、縮めたネット ([`solve_by_merging`])。
//! - [`switch`]: 古い定義の参照モデル。T11b で消す。

#![forbid(unsafe_code)]

pub mod arith;
pub mod bitwise;
pub mod compare;
pub mod edge;
pub mod fmt;
pub mod literal;
pub mod real;
pub mod strength;
pub mod string;
pub mod structural;
pub mod switch;
pub mod switch_net;
pub mod value;

pub use arith::{add, div, mul, neg, pow, rem, sub};
pub use bitwise::{
    and, count_bits, is_unknown, logical_and, logical_equiv, logical_implies, logical_not,
    logical_or, not, onehot, onehot0, or, reduce_and, reduce_nand, reduce_nor, reduce_or,
    reduce_xnor, reduce_xor, truth, xnor, xor,
};
pub use compare::{
    case_eq, case_ne, casex_match, casez_match, cond_merge, eq, ge, gt, le, lt, ne, wildcard_eq,
    wildcard_ne,
};
pub use edge::{RefEdge, edge, edge_lsb};
pub use fmt::{RefFieldWidth, RefFmtRadix, format_int, itoa};
pub use literal::{RefLiteral, RefRadix, parse_based, parse_unsized_decimal};
pub use real::{RefRealToIntStatus, from_f64_round, from_f64_trunc, to_f32, to_f64};
pub use strength::{
    RefGateFn, RefSVal, RefSValue, RefStrength, RefWired, comb, comb_point, format_strength,
    from_logic, gate_buf, gate_bufif, gate_cmos, gate_mos, gate_nary, parse_strength,
    reduce_nonresistive, reduce_resistive, resolve, resolve_bits, resolve_logic,
    resolve_logic_pull,
};
pub use string::{atoi, from_string_bytes, to_string_bytes};
pub use structural::{
    RefIndex, ashr, clog2, concat, get_slice, index_value, replicate, resize, set_slice, shl, shr,
    to_two_state,
};
pub use switch::{RefNode, solve_network_bruteforce};
pub use switch_net::{
    RefNetNode, RefNetSolution, RefSwitch, RefSwitchKind, check_all_solutions, explain_solution,
    list_path_solutions, settle_network, settle_network_detail, solve_by_merging,
    solve_network_properties, solve_network_worlds, verify_solution,
};
pub use value::{RefLogic, RefVec};
