//! 時間のシステム関数と `%t` (IEEE 1800-2023 §20.3、§20.4、§21.2.1.2、plan.md §6.4)。
//!
//! - シミュレーションの時刻 (`SimTime`) は全体の精度 (`MirDesign.time_precision`) の刻み。
//! - `$time`/`$stime`/`$realtime` は呼んだモジュールの時間の単位で返す (§20.3)。`$time`/`$stime` は
//!   整数に丸める (四捨五入。[要VCS確認 V-32])。
//! - `%t` は `$timeformat` (§20.4.2) の単位・小数の桁・接尾辞・最小の幅で表示する。引数の値は呼んだ
//!   モジュールの単位で解釈する。既定は単位 = 全体の精度、小数 0 桁、接尾辞なし、最小の幅 20
//!   (§20.4.2 表 20-3。[要VCS確認 V-20])。

use svsim_mir::TimeExp;

/// `$timeformat` の設定 (§20.4.2)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TimeFormat {
    /// 単位 (10 のべき。`-9` は ns)。
    pub units: i8,
    /// 小数点以下の桁数。
    pub precision: u32,
    /// 接尾辞。
    pub suffix: Vec<u8>,
    /// 最小の幅 (接尾辞を含む)。
    pub min_width: u32,
}

impl TimeFormat {
    /// `$timeformat` を呼ぶ前の既定 (§20.4.2 表 20-3): 単位 = 全体の精度 (全 `` `timescale`` の精度の最小)、
    /// 小数 0 桁、接尾辞なし、最小の幅 20。[要VCS確認 V-20]
    pub fn default_for(time_precision: TimeExp) -> Self {
        TimeFormat {
            units: time_precision.0,
            precision: 0,
            suffix: Vec::new(),
            min_width: 20,
        }
    }
}

/// 10^k (`u128`)。溢れたら `None`。
fn pow10(k: u32) -> Option<u128> {
    10u128.checked_pow(k)
}

/// 全体の精度の刻み `now` を、単位 `unit` の整数に丸める (`$time`、§20.3.1。四捨五入 [V-32])。
pub fn time_in_unit(now: u64, precision: TimeExp, unit: TimeExp) -> u64 {
    let k = i32::from(unit.0) - i32::from(precision.0);
    if k <= 0 {
        // 単位が精度以下 (起きないはずだが、精度の側に合わせる)。
        return pow10((-k) as u32)
            .and_then(|m| u128::from(now).checked_mul(m))
            .map_or(u64::MAX, |v| v.min(u128::from(u64::MAX)) as u64);
    }
    let Some(d) = pow10(k as u32) else {
        return 0;
    };
    ((u128::from(now) + d / 2) / d) as u64
}

/// 全体の精度の刻み `now` を、単位 `unit` の実数にする (`$realtime`、§20.3.3)。
pub fn realtime_in_unit(now: u64, precision: TimeExp, unit: TimeExp) -> f64 {
    let k = i32::from(unit.0) - i32::from(precision.0);
    scale_f64(now as f64, -k)
}

/// `v · 10^e` (10^e が正確に表せる範囲では割り算・掛け算を 1 回にする)。
fn scale_f64(v: f64, e: i32) -> f64 {
    if e >= 0 {
        v * 10f64.powi(e)
    } else {
        v / 10f64.powi(-e)
    }
}

/// 最小の幅 `width` に右寄せ (`left` なら左寄せ) して `out` に足す。
fn pad_into(out: &mut Vec<u8>, s: &[u8], width: usize, left: bool) {
    let pad = width.saturating_sub(s.len());
    if left {
        out.extend_from_slice(s);
        out.extend(std::iter::repeat_n(b' ', pad));
    } else {
        out.extend(std::iter::repeat_n(b' ', pad));
        out.extend_from_slice(s);
    }
}

/// `%t` の幅: 変換指定に幅があればそれ (`%0t` は最小)、無ければ `$timeformat` の最小の幅。
/// [要VCS確認 V-20]
fn t_width(tf: &TimeFormat, spec_width: Option<u32>) -> usize {
    spec_width.unwrap_or(tf.min_width) as usize
}

/// 整数の時刻 `v` (単位 `from_unit`) を `%t` で表示する (§21.2.1.2、§20.4.2)。
///
/// `$timeformat` の単位より細かい部分は小数の桁で四捨五入する (0 から遠い方へ)。
pub fn format_time_int(
    out: &mut Vec<u8>,
    v: i128,
    from_unit: TimeExp,
    tf: &TimeFormat,
    spec_width: Option<u32>,
    left: bool,
) {
    let prec = tf.precision;
    // v · 10^e を整数で計算する (e = from_unit - units + prec)。
    let e = i32::from(from_unit.0) - i32::from(tf.units) + prec as i32;
    let mag = v.unsigned_abs();
    let scaled = if e >= 0 {
        pow10(e as u32).and_then(|m| mag.checked_mul(m))
    } else {
        pow10((-e) as u32).map(|d| (mag + d / 2) / d).or(Some(0))
    };
    let (Some(scaled), Some(unit)) = (scaled, pow10(prec)) else {
        // 整数で表せないほど大きい: 実数で表示する。
        format_time_real(out, v as f64, from_unit, tf, spec_width, left);
        return;
    };
    let mut b = fixed_string(v < 0, scaled, prec, unit).into_bytes();
    b.extend_from_slice(&tf.suffix);
    pad_into(out, &b, t_width(tf, spec_width), left);
}

/// 小数 `prec` 桁の固定小数点の表示 (`scaled` は 10^prec 倍した絶対値、`unit` = 10^prec)。
/// 値が 0 なら符号を付けない。
fn fixed_string(neg: bool, scaled: u128, prec: u32, unit: u128) -> String {
    let mut s = String::new();
    if neg && scaled != 0 {
        s.push('-');
    }
    s.push_str(&(scaled / unit).to_string());
    if prec > 0 {
        let frac = (scaled % unit).to_string();
        s.push('.');
        s.extend(std::iter::repeat_n('0', prec as usize - frac.len()));
        s.push_str(&frac);
    }
    s
}

/// 実数の時刻 `v` (単位 `from_unit`) を `%t` で表示する (`$realtime` 等。§21.2.1.2、§20.4.2)。
///
/// 小数の桁への丸めは整数の時刻 ([`format_time_int`]) と同じく 0 から遠い方への四捨五入
/// (Rust の `{:.p$}` の最近接偶数には頼らない)。2^60 以上の値だけは `{:.p$}` で表示する。
/// 丸めの向きは [要VCS確認 V-20]。
pub fn format_time_real(
    out: &mut Vec<u8>,
    v: f64,
    from_unit: TimeExp,
    tf: &TimeFormat,
    spec_width: Option<u32>,
    left: bool,
) {
    let x = scale_f64(v, i32::from(from_unit.0) - i32::from(tf.units));
    let p = (tf.precision as usize).min(1100);
    let rounded = pow10(tf.precision).and_then(|unit| {
        let y = (x * unit as f64).round(); // f64::round は 0 から遠い方へ丸める。
        (y.is_finite() && y.abs() < (1u64 << 60) as f64)
            .then(|| fixed_string(y < 0.0, y.abs() as u128, tf.precision, unit))
    });
    let mut b = match rounded {
        Some(s) => s.into_bytes(),
        None if x.is_finite() => format!("{x:.p$}").into_bytes(),
        None => format!("{x}").into_bytes(),
    };
    b.extend_from_slice(&tf.suffix);
    pad_into(out, &b, t_width(tf, spec_width), left);
}

/// X/Z を含む時刻の `%t` の表示 (`x` 等の文字列 `s` に接尾辞を付けて幅をそろえる)。
pub fn format_time_text(
    out: &mut Vec<u8>,
    s: &[u8],
    tf: &TimeFormat,
    spec_width: Option<u32>,
    left: bool,
) {
    let mut b = s.to_vec();
    b.extend_from_slice(&tf.suffix);
    pad_into(out, &b, t_width(tf, spec_width), left);
}

/// `$printtimescale` の 1 行 (§20.4.1): `Time scale of (<名前>) is <単位> / <精度>`。
/// 書式は規格の例に合わせた暫定 (TC70 で記録する)。
pub fn printtimescale_line(name: &str, unit: TimeExp, precision: TimeExp) -> String {
    format!(
        "Time scale of ({name}) is {} / {}\n",
        unit.to_unit_string(),
        precision.to_unit_string()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// m-3: `%t` の丸めは整数・実数とも 0 から遠い方への四捨五入 (V-20)。
    #[test]
    fn t_rounding_half_away_from_zero() {
        let tf = TimeFormat {
            units: -9,
            precision: 0,
            suffix: Vec::new(),
            min_width: 0,
        };
        let show_r = |v: f64| {
            let mut o = Vec::new();
            format_time_real(&mut o, v, TimeExp::NS, &tf, None, false);
            String::from_utf8(o).unwrap()
        };
        // 最近接偶数なら 2 / 0 / -2 になるもの。
        assert_eq!(show_r(2.5), "3");
        assert_eq!(show_r(0.5), "1");
        assert_eq!(show_r(-2.5), "-3");
        assert_eq!(show_r(-0.4), "0");
        let show_i = |v: i128| {
            let mut o = Vec::new();
            format_time_int(&mut o, v, TimeExp(-10), &tf, None, false);
            String::from_utf8(o).unwrap()
        };
        // 25 (100ps 単位) = 2.5ns → 3、-25 → -3。
        assert_eq!(show_i(25), "3");
        assert_eq!(show_i(-25), "-3");
        let tf2 = TimeFormat {
            precision: 1,
            ..tf.clone()
        };
        let mut o = Vec::new();
        format_time_real(&mut o, 0.25, TimeExp::NS, &tf2, None, false);
        assert_eq!(o, b"0.3");
    }

    fn tf(units: i8, precision: u32, suffix: &str, min_width: u32) -> TimeFormat {
        TimeFormat {
            units,
            precision,
            suffix: suffix.as_bytes().to_vec(),
            min_width,
        }
    }

    fn t_int(v: i128, from: i8, f: &TimeFormat, w: Option<u32>) -> String {
        let mut o = Vec::new();
        format_time_int(&mut o, v, TimeExp(from), f, w, false);
        String::from_utf8(o).unwrap()
    }

    fn t_real(v: f64, from: i8, f: &TimeFormat, w: Option<u32>) -> String {
        let mut o = Vec::new();
        format_time_real(&mut o, v, TimeExp(from), f, w, false);
        String::from_utf8(o).unwrap()
    }

    /// §20.3: `$time` はモジュールの単位に丸める (1ns/100ps で 1.6ns → 2、[V-32])、`$realtime` は 1.6。
    #[test]
    fn time_units() {
        assert_eq!(time_in_unit(16, TimeExp(-10), TimeExp::NS), 2);
        assert_eq!(time_in_unit(15, TimeExp(-10), TimeExp::NS), 2);
        assert_eq!(time_in_unit(14, TimeExp(-10), TimeExp::NS), 1);
        assert_eq!(time_in_unit(7, TimeExp::NS, TimeExp::NS), 7);
        assert_eq!(realtime_in_unit(16, TimeExp(-10), TimeExp::NS), 1.6);
        assert_eq!(realtime_in_unit(2300, TimeExp::PS, TimeExp::NS), 2.3);
    }

    /// §20.4.2 表 20-3 の既定 (精度 1ps の設計で 10ns → `               10000`)。[V-20]
    #[test]
    fn default_timeformat() {
        let d = TimeFormat::default_for(TimeExp::PS);
        assert_eq!(t_int(10, -9, &d, None), "               10000");
        assert_eq!(t_int(10, -9, &d, Some(0)), "10000");
    }

    /// `$timeformat(-9, 2, " ns", 10)` の後の 10ns → `  10.00 ns` (test-plan TC69)。
    #[test]
    fn explicit_timeformat() {
        let f = tf(-9, 2, " ns", 10);
        assert_eq!(t_int(10, -9, &f, None), "  10.00 ns");
        // 設計集 display_formats (Icarus の期待出力と同じ値)。
        let f = tf(-9, 3, " ns", 12);
        assert_eq!(t_int(2, -9, &f, None), "    2.000 ns");
        assert_eq!(t_real(2.3, -9, &f, None), "    2.300 ns");
        let f = tf(-12, 0, " ps", 0);
        assert_eq!(t_int(2, -9, &f, None), "2000 ps");
        assert_eq!(t_real(2.3, -9, &f, None), "2300 ps");
        let f = tf(-9, 1, "", 8);
        assert_eq!(t_int(2, -9, &f, None), "     2.0");
        assert_eq!(t_real(2.3, -9, &f, None), "     2.3");
        // 単位 10ns のモジュールの 3.3 → 33.000 ns (設計集 timescale_mix)。
        let f = tf(-9, 3, " ns", 14);
        assert_eq!(t_real(3.3, -8, &f, None), "     33.000 ns");
        assert_eq!(t_int(100, -9, &f, None), "    100.000 ns");
    }

    /// 表示の単位が値の単位より粗い場合は小数の桁で四捨五入する。
    #[test]
    fn coarser_units_round() {
        let f = tf(-9, 0, "", 0);
        assert_eq!(t_int(1499, -12, &f, None), "1");
        assert_eq!(t_int(1500, -12, &f, None), "2");
        assert_eq!(t_int(-1500, -12, &f, None), "-2");
        let f = tf(-9, 1, "", 0);
        assert_eq!(t_int(1250, -12, &f, None), "1.3");
        assert_eq!(t_int(5, -12, &f, None), "0.0");
    }

    #[test]
    fn printtimescale_text() {
        assert_eq!(
            printtimescale_line("top", TimeExp::NS, TimeExp::PS),
            "Time scale of (top) is 1ns / 1ps\n"
        );
        assert_eq!(
            printtimescale_line("m", TimeExp(-8), TimeExp(-10)),
            "Time scale of (m) is 10ns / 100ps\n"
        );
    }
}
