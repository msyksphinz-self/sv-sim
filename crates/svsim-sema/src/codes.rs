//! svsim-sema の診断コードの表 (plan.md §2.7。接頭辞 SM、UN)。
//!
//! UN の番号はこの crate では `UN02xx` を使う (マネージャ決定: crate ごとに範囲を分ける。sema は UN2xx)。
//! `SM00xx` は名前解決と HIR への変換 (M1-T10)。型検査・定数評価 (M1-T11) は `SM01xx` 以降を使う想定。

use svsim_common::diag::DiagCode;

/// 宣言されていない名前 (IEEE 1800-2023 §23.9、§6.10 の暗黙のネットの文脈以外)。
pub const SM0001: DiagCode = DiagCode("SM0001");
/// 変数・ネット・パラメータを宣言より前で参照した (plan.md §4.1 R-5。Verilog の宣言前の使用の禁止)。
pub const SM0002: DiagCode = DiagCode("SM0002");
/// 同じスコープでの再宣言 (§3.13 の名前空間、§23.2.2.1/§23.2.2.2 のポートの再宣言を含む)。
pub const SM0003: DiagCode = DiagCode("SM0003");
/// 暗黙に宣言したネットを、後で明示的に宣言した (§6.10。plan.md §4.1)。
pub const SM0004: DiagCode = DiagCode("SM0004");
/// `` `default_nettype none`` の下で暗黙のネットが要る (§6.10、§22.8)。
pub const SM0005: DiagCode = DiagCode("SM0005");
/// 同じ名前のモジュールの定義が 2 つある (§3.13 の定義の名前空間)。2 つ目は無視する。
pub const SM0006: DiagCode = DiagCode("SM0006");
/// 値として使えない名前 (タスク・関数・ブロック・インスタンスの名前を式で使った)。
pub const SM0007: DiagCode = DiagCode("SM0007");
/// 定義されていない関数・タスクの呼び出し (§13)。
pub const SM0008: DiagCode = DiagCode("SM0008");
/// 関数とタスクの取り違え (タスクを式で呼んだ、システムタスクを式で使った。§13.3, §13.4, §20)。
pub const SM0009: DiagCode = DiagCode("SM0009");
/// ポートの宣言の誤り (§23.2.2: 非 ANSI のポートに方向の宣言が無い、並びに無い名前の方向の宣言、
/// ANSI と本体のポート宣言の混在、`` `default_nettype none`` で型の無いポート)。
pub const SM0010: DiagCode = DiagCode("SM0010");
/// モジュールのインスタンスに名前が無い、または遅延・駆動強度がある (§23.3、A.4.1.1。UDP の形)。
pub const SM0011: DiagCode = DiagCode("SM0011");
/// 接続の並びの誤り (位置指定と名前付きの混在、同じ名前の 2 回の接続。§23.3.2、§23.10.2)。
pub const SM0012: DiagCode = DiagCode("SM0012");
/// `case` に `default` が 2 つ以上ある (§12.5)。
pub const SM0013: DiagCode = DiagCode("SM0013");
/// 手続きの遅延に値が 2 つ以上ある (`#(1, 2)`。§9.4.1 の delay_value は 1 つ)。
pub const SM0014: DiagCode = DiagCode("SM0014");
/// automatic 変数を、ノンブロッキング代入の左辺、`$strobe`/`$monitor` の引数で参照した
/// (§6.21、plan.md §4.4 R-17。条番号は記憶)。
pub const SM0015: DiagCode = DiagCode("SM0015");
/// 関数の中のタイミング制御 (`#`、`@`、`wait`、`fork`) (§13.4.4)。
pub const SM0016: DiagCode = DiagCode("SM0016");
/// 関数の中からタスクを呼んだ (§13.4.4)。
pub const SM0017: DiagCode = DiagCode("SM0017");
/// 代入の左辺の種類の誤り (手続きの代入でネット・パラメータ・イベント、連続代入で変数・パラメータ。
/// §10.3.1, §10.4)。
pub const SM0018: DiagCode = DiagCode("SM0018");
/// システムタスク・関数の引数の個数の誤り (§20, §21。表は svsim-mir の `systask`)。
pub const SM0019: DiagCode = DiagCode("SM0019");
/// 利用者の関数・タスクの呼び出しの空の引数 (`f(a, , b)`。1364-2005 は式が必須)。
pub const SM0020: DiagCode = DiagCode("SM0020");
/// 警告: システム関数を文として呼んだ (値は捨てる)。
pub const SM0021: DiagCode = DiagCode("SM0021");
/// automatic の関数・タスク (とその中のブロック) の項目を階層名で参照した (§13.3.1、§13.4.2:
/// automatic の項目は階層名で参照できない)。自分自身の中からの階層名の参照も禁止する
/// (単純名での参照は良い)。
pub const SM0022: DiagCode = DiagCode("SM0022");
/// ネットの宣言に変数の型 (`real`、`integer`、`time`、`reg` 等) を書いた (§6.7、1364-2005 A.2.1.3)。
pub const SM0023: DiagCode = DiagCode("SM0023");
/// パラメータの宣言 (値・範囲) で `specparam` を参照した (§6.20.5 の表: パラメータには specparam を
/// 代入できない)。`specparam` 自体は読み飛ばすので、名前だけで判定する (M1-T30 M-d)。
pub const SM0024: DiagCode = DiagCode("SM0024");

// ---- 型検査・定数評価 (M1-T11、plan.md §4.2〜§4.4) ----

/// 実数のオペランドに使えない演算子 (`%`、ビット演算、縮約、シフト、`===`/`!==`、連結・複製の要素、
/// 整数を要するシステム関数の引数。IEEE 1800-2023 §11.4 表 11-1、§6.12)。
pub const SM0101: DiagCode = DiagCode("SM0101");
/// 値として使えない名前・型 (名前付きイベントを値に使った、unpacked 配列を添字なしで使った。§6.17、§7.4)。
pub const SM0102: DiagCode = DiagCode("SM0102");
/// 利用者の関数・タスクの呼び出しの引数の個数が宣言と違う (§13.5)。
pub const SM0103: DiagCode = DiagCode("SM0103");
/// 選択の誤り (実数の選択、変数・ネット・パラメータ以外の選択、選択の数が多すぎる、定数でない部分選択の
/// 範囲、範囲の向きの逆転、幅が正でない `+:`/`-:`。§11.5.1、§6.12)。
pub const SM0104: DiagCode = DiagCode("SM0104");
/// 複製の回数の誤り (負、X/Z、実数、回数 0 を他の要素の無い場所で使った。§11.4.12.1、R-32)。
pub const SM0105: DiagCode = DiagCode("SM0105");
/// 幅が `MAX_WIDTH` (2^24) を超える、またはリテラルのサイズが 0 (§5.7.1、§6.9.1。M0 U-6、持ち越し作業)。
pub const SM0106: DiagCode = DiagCode("SM0106");
/// 定数式でなければならない位置に定数でない式 (パラメータの値、範囲、複製の回数、部分選択の範囲。§11.2.1)。
pub const SM0107: DiagCode = DiagCode("SM0107");
/// 定数評価の誤り (範囲・回数の X/Z、範囲が整数でない、定数関数の中で使えない文。§11.2.1、§13.4.3)。
pub const SM0108: DiagCode = DiagCode("SM0108");
/// 定数関数の呼び出しの深さが上限を超えた (plan.md §4.2、R-7。既定 256)。
pub const SM0109: DiagCode = DiagCode("SM0109");
/// 定数関数の評価で燃料が尽きた (無限ループの疑い。plan.md §4.2)。
pub const SM0110: DiagCode = DiagCode("SM0110");
/// 非 ANSI のポート宣言とネット・変数の宣言で範囲が違う (§23.2.2.1。関数・タスクの旧形式の引数と
/// 変数の宣言も同じ)。
pub const SM0111: DiagCode = DiagCode("SM0111");
/// イベント式・イベントの起動の誤り (実数・名前付きイベントの `posedge`/`negedge`、`->` の対象が
/// 名前付きイベントでない。§9.4.2、§15.5.1)。
pub const SM0112: DiagCode = DiagCode("SM0112");
/// 警告: 表示系のシステムタスクの書式の誤り (変換指定の誤り、引数の不足。§21.2.1。[要VCS確認 V-53])。
pub const SM0113: DiagCode = DiagCode("SM0113");
/// 階層名の型が分からない (エラボが解決できなかった。§23.6)。
pub const SM0114: DiagCode = DiagCode("SM0114");
/// 型の誤り (実数・イベントに packed の範囲、イベントへの代入など。§6.12、§6.17)。
pub const SM0115: DiagCode = DiagCode("SM0115");
/// パラメータの値が自分自身に依存する (定数関数を経由するものを含む。§6.20.2、§11.2.1)。
pub const SM0116: DiagCode = DiagCode("SM0116");
/// 連結・複製の要素にサイズなしの定数 (`{1, a}`。§11.4.12。[要VCS確認 V-54])。
pub const SM0117: DiagCode = DiagCode("SM0117");
/// 警告: サイズ付きリテラルの値がサイズに収まらず切り詰めた (§5.7.1。暫定 [V-18])。
pub const SM0120: DiagCode = DiagCode("SM0120");
/// 警告: サイズなしリテラルが 32 ビットを超えた (§5.7.1。暫定 [V-11])。
pub const SM0121: DiagCode = DiagCode("SM0121");
/// 警告: 代入で右辺が左辺の幅に切り詰められる (§11.6.1、§10.7。右辺が演算を含まない形のときだけ。暫定)。
/// lint 相当なので `TyOptions::lint` が真のときだけ出す (VCS は既定で出さない)。
pub const SM0122: DiagCode = DiagCode("SM0122");
/// 警告: ポートの接続の幅が違う (§23.3.3)。
pub const SM0123: DiagCode = DiagCode("SM0123");
/// 警告: 定数式 (パラメータの値、範囲、複製の回数) の評価で `$clog2` の引数が X/Z を含んだ
/// (§20.8.1 は結果を決めていない。値は X。暫定 [V-10]。X の値を範囲・回数に使えば別に `SM0108`/`SM0105`)。
pub const SM0124: DiagCode = DiagCode("SM0124");

/// M2 のネットの型 (`wand`、`wor`、`tri0`、`tri1`、`trireg`、`supply0`、`supply1`、`triand`、
/// `trior`、`uwire`。§6.7)。
pub const UN0201: DiagCode = DiagCode("UN0201");
/// 強度 (ネットの宣言・連続代入の駆動強度、電荷強度。§28.11。M2)。
pub const UN0202: DiagCode = DiagCode("UN0202");
/// ネットの遅延、遅延付きの連続代入 (§6.7, §10.3.3。M2)。
pub const UN0203: DiagCode = DiagCode("UN0203");
/// インスタンスの配列 (§23.3.3.5。M2)。
pub const UN0204: DiagCode = DiagCode("UN0204");
/// `defparam` (§23.10.1。M2)。
pub const UN0205: DiagCode = DiagCode("UN0205");
/// generate・`genvar` (§27。M2)。
pub const UN0206: DiagCode = DiagCode("UN0206");
/// ゲートのインスタンス (§28。M2)。
pub const UN0207: DiagCode = DiagCode("UN0207");
/// 手続き的連続代入 `assign`/`deassign`/`force`/`release` (§10.6。M2)。
pub const UN0208: DiagCode = DiagCode("UN0208");
/// `disable` (§9.6.2。M2)。
pub const UN0209: DiagCode = DiagCode("UN0209");
/// ノンブロッキング代入の代入内イベント制御、代入内の `repeat (n) @(...)` (§9.4.5。M2、N-11)。
pub const UN0210: DiagCode = DiagCode("UN0210");
/// モジュールの `inout` ポート (§23.2.2。双方向は M2)。
pub const UN0211: DiagCode = DiagCode("UN0211");
/// automatic 変数の変化待ち (イベント式、`wait` の条件、`@*` の対象。plan.md §4.4 N-2、Q2-1。M3/M7)。
pub const UN0212: DiagCode = DiagCode("UN0212");
/// 未対応のシステムタスク・関数 (表で未対応のもの、表に無いもの。plan.md §1.3)。
pub const UN0213: DiagCode = DiagCode("UN0213");
/// SystemVerilog の関数・タスクの形 (入力の無い関数、本体が `;` だけの関数、関数の
/// `output`/`inout` 引数。1364-2005 A.2.6、§10.4.1。M3)。
pub const UN0214: DiagCode = DiagCode("UN0214");
/// SystemVerilog の式・名前・型の形 (未知の演算子、packed の 2 次元以上、`unsigned`、時間リテラル 等は M3。
/// 階層名の途中の選択 `u[1].x` はインスタンスの配列・generate と一緒に M2)。メッセージに回す先を書く。
pub const UN0215: DiagCode = DiagCode("UN0215");
/// 変数の入力・双方向ポート (`input reg a`、`input a; reg a;`。1364-2005 では不可、SystemVerilog の
/// 変数ポート。§23.2.2.3。M3)。
pub const UN0216: DiagCode = DiagCode("UN0216");
/// 関数の中のノンブロッキング代入と名前付きイベントの起動 `->` (1364-2005 §10.4.4 は禁止。1800 は
/// 要確認。M1 では `$strobe`/`$monitor` から呼んだ関数が Postponed で書き込みを起こす経路 (N-7) を
/// 作らないため未対応とする。マネージャ決定 2026-12-07。M3)。
pub const UN0217: DiagCode = DiagCode("UN0217");

/// M1 で実行しない書式の変換指定 (`%v %u %z %l %p` 等。§21.2.1。M3)。
pub const UN0218: DiagCode = DiagCode("UN0218");

/// 定数関数の局所の unpacked 配列 (§13.4.3。M3)。
pub const UN0219: DiagCode = DiagCode("UN0219");

/// `specparam` の名前の参照 (§6.20.5、§30)。`specify` と `specparam` は読み飛ばして無視する
/// (PLAN §0 の非目標、plan.md §1.3) ので値を持たない。未宣言 (`SM0001`) ではなく未対応とする (M1-T30 M-d)。
pub const UN0220: DiagCode = DiagCode("UN0220");

/// この crate の全診断コード。一意性は svsim-driver の単体テストで全 crate の表を集めて検査する (plan.md §2.7)。
///
/// コードを足したら `pub const XX0000: DiagCode = DiagCode("XX0000");` を定義し、ここにも並べる。
pub const ALL: &[DiagCode] = &[
    SM0001, SM0002, SM0003, SM0004, SM0005, SM0006, SM0007, SM0008, SM0009, SM0010, SM0011, SM0012,
    SM0013, SM0014, SM0015, SM0016, SM0017, SM0018, SM0019, SM0020, SM0021, SM0022, SM0023, SM0024,
    UN0201, UN0202, UN0203, UN0204, UN0205, UN0206, UN0207, UN0208, UN0209, UN0210, UN0211, UN0212,
    UN0213, UN0214, UN0215, UN0216, UN0217, UN0218, SM0101, SM0102, SM0103, SM0104, SM0105, SM0106,
    SM0107, SM0108, SM0109, SM0110, SM0111, SM0112, SM0113, SM0114, SM0115, SM0120, SM0121, SM0122,
    SM0123, SM0116, SM0117, UN0219, SM0124, UN0220,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_unique_and_well_formed() {
        let mut v: Vec<&str> = ALL.iter().map(|c| c.0).collect();
        for c in &v {
            assert!(c.starts_with("SM0") || c.starts_with("UN02"), "{c}");
            assert_eq!(c.len(), 6);
        }
        let n = v.len();
        v.sort_unstable();
        v.dedup();
        assert_eq!(v.len(), n);
    }
}
