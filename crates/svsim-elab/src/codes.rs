//! svsim-elab の診断コードの表 (plan.md §2.7。接頭辞 EL、UN)。
//!
//! UN の番号はこの crate では `UN03xx` を使う (crate ごとに範囲を分ける。sema は UN02xx)。
//!
//! エラボは、sema と同じ規則の検査を階層名の解決先が分かってから行うことがある (関数の中からの階層名の
//! タスク呼び出し、階層名の代入の左辺の種類など。STATUS「T12 への申し送り」)。その診断には sema の
//! コード (`svsim_sema::codes::SM0017` 等) をそのまま使い、ここには並べない (定義した crate の表にだけ載せる)。

use svsim_common::diag::DiagCode;

/// インスタンス化したモジュールが定義されていない (`-y`/`-v` でも見つからない。IEEE 1800-2023 §23.3)。
pub const EL0001: DiagCode = DiagCode("EL0001");
/// 再帰的なインスタンス化 (モジュールが自分の祖先のモジュールをインスタンス化する。generate の無い
/// M1 では必ず無限になる。§23.3、plan.md §4.5)。
pub const EL0002: DiagCode = DiagCode("EL0002");
/// インスタンスの数が上限 (`ElabOptions::fuel`) を超えた (plan.md §4.5 の燃料)。
pub const EL0003: DiagCode = DiagCode("EL0003");
/// `--top` で指定したモジュールが無い (§23.3.1)。
pub const EL0004: DiagCode = DiagCode("EL0004");
/// トップのモジュールが 1 つも無い (設計が空、またはすべてのモジュールがインスタンス化されている。§23.3.1)。
pub const EL0005: DiagCode = DiagCode("EL0005");
/// パラメータの上書きの誤り (無い名前、`localparam` の上書き、位置指定の数が多すぎる、値が定数でない。
/// §23.10.2、§6.20.1、§11.2.1)。
pub const EL0006: DiagCode = DiagCode("EL0006");
/// ポートの接続の誤り (無い名前のポート、位置指定の数が多すぎる。§23.3.2)。
pub const EL0007: DiagCode = DiagCode("EL0007");
/// 階層名の解決先が無い (§23.6)。
pub const EL0008: DiagCode = DiagCode("EL0008");
/// 階層名の解決先の種類が使う場所に合わない (値の位置でインスタンス・スコープ・関数を指す、呼び出しで
/// 信号を指す、`$printtimescale` の引数が信号を指す等。§23.6、§20.4.1)。
pub const EL0009: DiagCode = DiagCode("EL0009");
/// 出力ポートの接続の階層名が変数・ネットを指さない (イベント等。§23.3.3)。左辺値の形の誤りは
/// 型検査の `SM0018` (M1-T11-fix の `typeck_port_conn`)。
pub const EL0010: DiagCode = DiagCode("EL0010");
/// 警告: `` `timescale`` のあるモジュールと無いモジュールが混ざっている (§3.14.2.3、§22.7。無いモジュールは
/// 既定 1s/1s を使う。暫定 [要VCS確認 V-19]: VCS はエラーにするかもしれない)。
pub const EL0011: DiagCode = DiagCode("EL0011");
/// 警告: 空のポート (`module m(a, , b)` の 2 番目) に式をつないだ (式は使わない。§23.2.2.1)。
pub const EL0012: DiagCode = DiagCode("EL0012");
/// 警告: ポートでつないだネットの型が違い、支配する型が無い (外側のネットの型を使う。§23.3.3.7 推定、
/// M2 plan.md §4.5 の D-3。[要VCS確認 V-88])。
pub const EL0013: DiagCode = DiagCode("EL0013");
/// `uwire` の同じビットに 2 つ以上のドライバがある、または `uwire` を双方向スイッチの端子につないだ
/// (§6.6.2 推定。[要VCS確認 V-112])。ポートでつないだネットをまとめた後で数える。
pub const EL0014: DiagCode = DiagCode("EL0014");
/// 変数の同じビットに連続のドライバ (連続代入、出力ポートの接続) が 2 つ以上ある (§6.5)。
pub const EL0015: DiagCode = DiagCode("EL0015");
/// 変数の同じビットに連続のドライバと手続きの書き込みの両方がある (§6.5)。
pub const EL0016: DiagCode = DiagCode("EL0016");
/// 上向きの階層参照、または別のトップから始まる階層参照 (§23.8。M2)。1 つ目の名前が自分・祖先の
/// インスタンスのモジュール名か、トップのモジュール名のときだけ (それ以外は `EL0008`)。
pub const UN0301: DiagCode = DiagCode("UN0301");
/// 欠番 (M1: ネットの多重ドライバ)。M2-T8 から出さない: ネットは解決し (§28.12)、`uwire` は `EL0014`、
/// 変数は `EL0015`/`EL0016`。定義は番号の再利用を防ぐために残す。
pub const UN0302: DiagCode = DiagCode("UN0302");
/// パラメータを階層名で参照した (§23.6。M2)。
pub const UN0303: DiagCode = DiagCode("UN0303");

/// この crate の全診断コード。一意性は svsim-driver の単体テストで全 crate の表を集めて検査する (plan.md §2.7)。
///
/// コードを足したら `pub const XX0000: DiagCode = DiagCode("XX0000");` を定義し、ここにも並べる。
pub const ALL: &[DiagCode] = &[
    EL0001, EL0002, EL0003, EL0004, EL0005, EL0006, EL0007, EL0008, EL0009, EL0010, EL0011, EL0012,
    EL0013, EL0014, EL0015, EL0016, UN0301, UN0302, UN0303,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_unique_and_well_formed() {
        let mut v: Vec<&str> = ALL.iter().map(|c| c.0).collect();
        for c in &v {
            assert!(c.starts_with("EL0") || c.starts_with("UN03"), "{c}");
            assert_eq!(c.len(), 6);
        }
        let n = v.len();
        v.sort_unstable();
        v.dedup();
        assert_eq!(v.len(), n);
    }
}
