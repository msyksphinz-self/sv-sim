//! `$random` (IEEE 1800-2023 §20.15.1、Annex N)。
//!
//! Annex N の C のコードの `uniform` と `rtl_dist_uniform` を、規格の記述から自前で書いたもの
//! (Icarus・Verilator のソースは見ていない。plan.md §6.4)。`$random` は全範囲の一様分布
//! (`rtl_dist_uniform(seed, LONG_MIN, LONG_MAX)`) で、Annex N のコードの `long` は 32 ビットとして
//! 解釈する (定数 2147483648.0、4294967295.0 がその前提)。C の符号付きの溢れは 2 の補数で折り返す。
//!
//! - seed は呼ぶたびに更新される (§20.15.1: seed は inout)。seed が 0 なら 259341593 から始める (Annex N)。
//! - seed 引数の無い `$random` は処理系の内部の seed を使う (初期値は規格で決まらない。sv-sim は 0。
//!   [要VCS確認 V-21])。

/// Annex N の `uniform(seed, start, end)`: seed を 1 段進め、`[start, end)` の実数を返す。
fn uniform(seed: &mut i32, start: i32, end: i32) -> f64 {
    // 2^-23 (単精度の仮数の最下位)。
    const D: f64 = 0.000_000_119_209_289_550_781_25;
    if *seed == 0 {
        *seed = 259_341_593;
    }
    let (a, b) = if start >= end {
        (0.0, 2_147_483_647.0)
    } else {
        (f64::from(start), f64::from(end))
    };
    *seed = seed.wrapping_mul(69069).wrapping_add(1);
    // seed の上位 23 ビットを仮数にした [1, 2) の単精度の値。
    let bits = ((*seed as u32) >> 9) | 0x3f80_0000;
    let mut c = f64::from(f32::from_bits(bits));
    c += c * D;
    (b - a) * (c - 1.0) + a
}

/// C の `(long) r` (0 方向への切り捨て) を、`r >= 0` でなければ `r - 1` に対して行う (Annex N の形)。
fn floor_like(r: f64) -> i64 {
    if r >= 0.0 { r as i64 } else { (r - 1.0) as i64 }
}

/// `$random(seed)` の 1 回分 (§20.15.1)。`seed` を更新し、32 ビット符号付きの乱数を返す。
///
/// Annex N の `rtl_dist_uniform(seed, LONG_MIN, LONG_MAX)` (start と end が両端の場合の枝)。
pub fn random(seed: &mut i32) -> i32 {
    let mut r = (uniform(seed, i32::MIN, i32::MAX) + 2_147_483_648.0) / 4_294_967_295.0;
    r = r * 4_294_967_296.0 - 2_147_483_648.0;
    floor_like(r) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 期待値は設計集 `tests/designs/random_seed` の Icarus の期待出力 (test-plan TC71 の指定)。
    /// [要VCS確認 V-21]
    #[test]
    fn annex_n_sequences() {
        let mut s = 0;
        let got: Vec<(i32, i32)> = (0..5).map(|_| (random(&mut s), s)).collect();
        assert_eq!(
            got,
            vec![
                (303379748, -1844104698),
                (-1064739199, 1082744015),
                (-2071669239, 75814084),
                (-1309649309, 837833973),
                (112818957, -2034665166),
            ]
        );
        let mut s = 1;
        let got: Vec<i32> = (0..5).map(|_| random(&mut s)).collect();
        assert_eq!(
            got,
            vec![
                -2147414528,
                -1671855048,
                1129920902,
                -1374483364,
                1730349006
            ]
        );
        let mut s = -1;
        let got: Vec<u32> = (0..3).map(|_| random(&mut s) as u32).collect();
        assert_eq!(got, vec![0x7ffef5ff, 0x63a899c7, 0xf559d2ea]);
        let mut s = 123;
        random(&mut s);
        random(&mut s);
        assert_eq!(s, -1635658879);
        let mut s = 123;
        assert_eq!((random(&mut s), s), (-2138988031, 8495488));
    }

    /// `$random(seed) % 100` を 8 ビットに入れた値 (設計集 random_seed の seed42) と、
    /// `{$random(seed)} % 10` (seed7)。
    #[test]
    fn annex_n_derived() {
        let mut s = 42;
        let got: Vec<u8> = (0..5).map(|_| (random(&mut s) % 100) as u8).collect();
        assert_eq!(got, vec![200, 77, 0, 195, 17]);
        let mut s = 7;
        let got: Vec<u32> = (0..5).map(|_| random(&mut s) as u32 % 10).collect();
        assert_eq!(got, vec![8, 8, 0, 8, 1]);
    }
}
