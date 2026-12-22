//! 強度付きの値の参照モデル (IEEE 1800-2023 §28.11〜§28.15、§6.6。plan (M2) §3.1〜§3.6、§3.8)。タスク M2-T2。
//!
//! plan の文章の定義だけから書いた (本体 `svsim-logic::strength` の実装は読んでいない)。
//! 値の表現も本体と変えてある:
//!
//! - 尺度の位置は **符号付き** の `i8` (`-7..=7`)。負 = 0 側、正 = 1 側、`0` = HiZ、絶対値 = 強度の番号
//!   (§28.11: supply 7、strong 6、pull 5、large 4、weak 3、medium 2、small 1、highz 0)。
//!   例: `St0` = -6、`Pu1` = 5、HiZ = 0。plan §3.1 の 15 位置 (`Su0` = 0 … `Su1` = 14) とは
//!   `plan の位置 = 本モデルの位置 + 7` で対応する。
//! - 1 ビットの値 [`RefSVal`] は位置の閉区間 `[lo, hi]` で、**「取りうる曖昧でない値 (点) の集合」**
//!   を表す (plan §3.2、D-4)。
//! - 組み合わせ [`comb`] は「全点の組の `comb_point` の hull」を総当たりで計算する (表を使わない、plan §3.8)。
//! - 減衰・ゲート・`from_logic` も、可能なものは「集合の各要素に適用して hull」で書く。

use crate::value::RefLogic;

/// 強度の段階 (§28.11)。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum RefStrength {
    /// highz (0)。
    HighZ,
    /// small (1、電荷強度)。
    Small,
    /// medium (2、電荷強度)。
    Medium,
    /// weak (3)。
    Weak,
    /// large (4、電荷強度)。
    Large,
    /// pull (5)。
    Pull,
    /// strong (6)。
    Strong,
    /// supply (7)。
    Supply,
}

impl RefStrength {
    /// 8 段階すべて (弱い順)。
    pub const ALL: [RefStrength; 8] = [
        RefStrength::HighZ,
        RefStrength::Small,
        RefStrength::Medium,
        RefStrength::Weak,
        RefStrength::Large,
        RefStrength::Pull,
        RefStrength::Strong,
        RefStrength::Supply,
    ];

    /// 駆動強度として書ける 5 段階 (§28.3.2 推定: supply、strong、pull、weak、highz)。
    pub const DRIVE: [RefStrength; 5] = [
        RefStrength::HighZ,
        RefStrength::Weak,
        RefStrength::Pull,
        RefStrength::Strong,
        RefStrength::Supply,
    ];

    /// 強度の番号 (0..=7、§28.11)。
    pub fn level(self) -> i8 {
        match self {
            RefStrength::HighZ => 0,
            RefStrength::Small => 1,
            RefStrength::Medium => 2,
            RefStrength::Weak => 3,
            RefStrength::Large => 4,
            RefStrength::Pull => 5,
            RefStrength::Strong => 6,
            RefStrength::Supply => 7,
        }
    }

    /// 番号から作る。範囲外なら panic。
    pub fn from_level(l: i8) -> RefStrength {
        RefStrength::ALL[usize::try_from(l).expect("strength level must be 0..=7")]
    }
}

/// 値の成分 (Table 21-4 推定): 0、1、x、z、L (0 か z)、H (1 か z)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum RefSValue {
    /// 0 だけ。
    Zero,
    /// 1 だけ。
    One,
    /// 0 と 1 の両方を含む。
    X,
    /// HiZ だけ。
    Z,
    /// 0 側と HiZ (1 側を含まない)。
    L,
    /// 1 側と HiZ (0 側を含まない)。
    H,
}

/// 配線の種類 (plan §3.2、§3.3)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum RefWired {
    /// `wire`/`tri`/`tri0`/`tri1`/`trireg`/`supply*`/`uwire`: 同じ強さで逆の値は X。
    Wire,
    /// `wand`/`triand`: 同じ強さで逆の値は 0 (§28.12.4 推定)。
    Wand,
    /// `wor`/`trior`: 同じ強さで逆の値は 1 (§28.12.4 推定)。
    Wor,
}

impl RefWired {
    /// 3 種類すべて。
    pub const ALL: [RefWired; 3] = [RefWired::Wire, RefWired::Wand, RefWired::Wor];
}

/// 1 ビットの強度付きの値 = 符号付きの位置の閉区間 `[lo, hi]` (`-7 <= lo <= hi <= 7`)。
///
/// 「区間の各位置 (点) のどれか」という曖昧な値を表す (plan §3.1、§3.2)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RefSVal {
    lo: i8,
    hi: i8,
}

impl RefSVal {
    /// HiZ。
    pub const HIZ: RefSVal = RefSVal { lo: 0, hi: 0 };

    /// 区間から作る。`-7 <= lo <= hi <= 7` でなければ panic。
    pub fn new(lo: i8, hi: i8) -> RefSVal {
        assert!(
            -7 <= lo && lo <= hi && hi <= 7,
            "invalid strength range [{lo}, {hi}]"
        );
        RefSVal { lo, hi }
    }

    /// 曖昧でない点 1 つ (`pos` は符号付きの位置)。
    pub fn at(pos: i8) -> RefSVal {
        RefSVal::new(pos, pos)
    }

    /// 値 `v` (true = 1) を強度 `s` で駆動する点。`s` が HighZ なら HiZ。
    pub fn point(v: bool, s: RefStrength) -> RefSVal {
        let l = s.level();
        RefSVal::at(if v { l } else { -l })
    }

    /// 全 120 通り (`lo` の昇順、同じ `lo` の中で `hi` の昇順)。
    pub fn all() -> Vec<RefSVal> {
        let mut v = Vec::with_capacity(120);
        for lo in -7..=7 {
            for hi in lo..=7 {
                v.push(RefSVal::new(lo, hi));
            }
        }
        v
    }

    /// 区間の下端 (符号付きの位置)。
    pub fn lo(self) -> i8 {
        self.lo
    }

    /// 区間の上端 (符号付きの位置)。
    pub fn hi(self) -> i8 {
        self.hi
    }

    /// plan §3.1 の 15 位置 (0..=14) での下端。
    pub fn plan_lo(self) -> u8 {
        u8::try_from(self.lo + 7).expect("position in range")
    }

    /// plan §3.1 の 15 位置 (0..=14) での上端。
    pub fn plan_hi(self) -> u8 {
        u8::try_from(self.hi + 7).expect("position in range")
    }

    /// plan §3.1 の 15 位置 (0..=14) の区間から作る。
    pub fn from_plan(lo: u8, hi: u8) -> RefSVal {
        let lo = i8::try_from(lo).expect("plan position must be 0..=14") - 7;
        let hi = i8::try_from(hi).expect("plan position must be 0..=14") - 7;
        RefSVal::new(lo, hi)
    }

    /// 区間に含まれる全点 (符号付きの位置、昇順)。
    pub fn points(self) -> impl Iterator<Item = i8> {
        self.lo..=self.hi
    }

    /// 2 つの値の hull (両方を含む最小の区間)。
    pub fn hull(self, other: RefSVal) -> RefSVal {
        RefSVal::new(self.lo.min(other.lo), self.hi.max(other.hi))
    }

    /// 点の集まりの hull。空なら `None`。
    pub fn hull_of(points: impl IntoIterator<Item = RefSVal>) -> Option<RefSVal> {
        points.into_iter().reduce(RefSVal::hull)
    }

    /// 曖昧でない (点 1 つ) なら真。
    pub fn is_point(self) -> bool {
        self.lo == self.hi
    }

    /// 値の成分 (Table 21-4 推定): 集合に 0 側・HiZ・1 側のどれが含まれるかで決まる。
    pub fn value_kind(self) -> RefSValue {
        let has0 = self.points().any(|p| p < 0);
        let has1 = self.points().any(|p| p > 0);
        let hasz = self.points().any(|p| p == 0);
        match (has0, hasz, has1) {
            (true, _, true) => RefSValue::X,
            (true, false, false) => RefSValue::Zero,
            (false, false, true) => RefSValue::One,
            (false, true, false) => RefSValue::Z,
            (true, true, false) => RefSValue::L,
            (false, true, true) => RefSValue::H,
            (false, false, false) => unreachable!("empty range"),
        }
    }

    /// 式で読むときの 4 値 (plan §3.1)。L と H は x として読む (暫定 [要VCS確認 V-79])。
    pub fn to_logic(self) -> RefLogic {
        match self.value_kind() {
            RefSValue::Zero => RefLogic::Zero,
            RefSValue::One => RefLogic::One,
            RefSValue::Z => RefLogic::Z,
            RefSValue::X | RefSValue::L | RefSValue::H => RefLogic::X,
        }
    }
}

/// 4 値 + 駆動強度 → 強度付きの値 (§28.11、plan §3.1)。
///
/// 0 → `s0` の 0 の点、1 → `s1` の 1 の点、z → HiZ、x = {0, 1} → 両者の hull。
/// 強度が HighZ の側の値は HiZ になる (例: `(strong0, highz1)` の 1 は HiZ、x は `[St0, HiZ]`)。
pub fn from_logic(v: RefLogic, s0: RefStrength, s1: RefStrength) -> RefSVal {
    let zero = RefSVal::point(false, s0);
    let one = RefSVal::point(true, s1);
    match v {
        RefLogic::Zero => zero,
        RefLogic::One => one,
        RefLogic::Z => RefSVal::HIZ,
        RefLogic::X => zero.hull(one),
    }
}

/// 曖昧でない点どうしの組み合わせ (plan §3.2 の 1、§28.12.1、§28.12.4 推定)。
///
/// - どちらかが HiZ なら他方。
/// - 強度が違えば強い方 (Figure 28-3)。
/// - 強度が同じで値も同じならそれ。
/// - 強度が同じで値が逆: `Wire` は `[s の 0, s の 1]` (Figure 28-4)、`Wand` は 0 側、`Wor` は 1 側。
pub fn comb_point(k: RefWired, a: i8, b: i8) -> RefSVal {
    if a == 0 {
        return RefSVal::at(b);
    }
    if b == 0 {
        return RefSVal::at(a);
    }
    let (sa, sb) = (a.abs(), b.abs());
    if sa > sb {
        return RefSVal::at(a);
    }
    if sb > sa {
        return RefSVal::at(b);
    }
    if a == b {
        return RefSVal::at(a);
    }
    match k {
        RefWired::Wire => RefSVal::new(-sa, sa),
        RefWired::Wand => RefSVal::at(-sa),
        RefWired::Wor => RefSVal::at(sa),
    }
}

/// 組み合わせ (plan §3.2 の 2、D-4): `hull { comb_point(x, y) | x ∈ A, y ∈ B }` を総当たりで計算する。
pub fn comb(k: RefWired, a: RefSVal, b: RefSVal) -> RefSVal {
    RefSVal::hull_of(
        a.points()
            .flat_map(|x| b.points().map(move |y| comb_point(k, x, y))),
    )
    .expect("ranges are non-empty")
}

/// N 個のドライバの解決 (plan §3.2 の 3): ドライバの順の左畳み込み。ドライバが無ければ HiZ。
pub fn resolve(k: RefWired, drivers: &[RefSVal]) -> RefSVal {
    drivers.iter().fold(RefSVal::HIZ, |acc, &d| comb(k, acc, d))
}

/// ビット列の解決 (層 2 の参照): `drivers[j][i]` が j 番目のドライバのビット i。結果の幅は `width`。
///
/// # Panics
/// ドライバの長さが `width` と違う場合。
pub fn resolve_bits(k: RefWired, drivers: &[Vec<RefSVal>], width: usize) -> Vec<RefSVal> {
    for d in drivers {
        assert_eq!(d.len(), width, "driver width mismatch");
    }
    (0..width)
        .map(|i| {
            let bits: Vec<RefSVal> = drivers.iter().map(|d| d[i]).collect();
            resolve(k, &bits)
        })
        .collect()
}

/// 4 値のドライバの解決の参照 (§6.6 Table 6-2〜6-4、plan §3.4)。
///
/// plan §3.4 の等価性の定義どおり、全ドライバを `(strong0, strong1)` で強度付きにし、
/// [`resolve`] で解いてから [`RefSVal::to_logic`] で 4 値に戻す。ドライバが無ければ z。
pub fn resolve_logic(k: RefWired, drivers: &[RefLogic]) -> RefLogic {
    let s: Vec<RefSVal> = drivers
        .iter()
        .map(|&v| from_logic(v, RefStrength::Strong, RefStrength::Strong))
        .collect();
    resolve(k, &s).to_logic()
}

/// `tri0` (`to = false`) / `tri1` (`to = true`) の 4 値の参照 (Table 6-5/6-6、plan §3.3)。
///
/// 強度の規則どおり、暗黙のドライバ `Pu0`/`Pu1` を足して `Wire` で解く (ドライバは strong とする)。
pub fn resolve_logic_pull(drivers: &[RefLogic], to: bool) -> RefLogic {
    let mut s: Vec<RefSVal> = drivers
        .iter()
        .map(|&v| from_logic(v, RefStrength::Strong, RefStrength::Strong))
        .collect();
    s.push(RefSVal::point(to, RefStrength::Pull));
    resolve(RefWired::Wire, &s).to_logic()
}

/// 点ごとの強度の写像を集合の全点に適用して hull を取る。
fn map_strength(v: RefSVal, f: impl Fn(i8) -> i8) -> RefSVal {
    RefSVal::hull_of(v.points().map(|p| RefSVal::at(p.signum() * f(p.abs()))))
        .expect("range is non-empty")
}

/// 抵抗の無い素子 (`tran`、`tranif`、`nmos` など) を通したときの強度 (§28.13 推定): supply → strong、他はそのまま。
pub fn reduce_nonresistive_level(s: i8) -> i8 {
    if s == 7 { 6 } else { s }
}

/// 抵抗のある素子 (`rtran`、`rnmos` など) を通したときの強度 (§28.14 Table 28-8 推定)。
///
/// supply → pull、strong → pull、pull → weak、large → medium、weak → medium、medium → small、
/// small → small、highz → highz。
pub fn reduce_resistive_level(s: i8) -> i8 {
    match s {
        7 | 6 => 5,
        5 => 3,
        4 | 3 => 2,
        2 | 1 => 1,
        0 => 0,
        _ => panic!("invalid strength level {s}"),
    }
}

/// [`reduce_nonresistive_level`] を値の全点に適用する (§28.13)。
pub fn reduce_nonresistive(v: RefSVal) -> RefSVal {
    map_strength(v, reduce_nonresistive_level)
}

/// [`reduce_resistive_level`] を値の全点に適用する (§28.14)。
pub fn reduce_resistive(v: RefSVal) -> RefSVal {
    map_strength(v, reduce_resistive_level)
}

/// n 入力ゲートの種類 (§28.4 Table 28-3)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum RefGateFn {
    /// and。
    And,
    /// nand。
    Nand,
    /// or。
    Or,
    /// nor。
    Nor,
    /// xor。
    Xor,
    /// xnor。
    Xnor,
}

impl RefGateFn {
    /// 6 種類すべて。
    pub const ALL: [RefGateFn; 6] = [
        RefGateFn::And,
        RefGateFn::Nand,
        RefGateFn::Or,
        RefGateFn::Nor,
        RefGateFn::Xor,
        RefGateFn::Xnor,
    ];

    /// 2 値の入力に対する出力。
    fn eval_bool(self, inputs: &[bool]) -> bool {
        match self {
            RefGateFn::And => inputs.iter().all(|&b| b),
            RefGateFn::Nand => !inputs.iter().all(|&b| b),
            RefGateFn::Or => inputs.iter().any(|&b| b),
            RefGateFn::Nor => !inputs.iter().any(|&b| b),
            RefGateFn::Xor => inputs.iter().filter(|&&b| b).count() % 2 == 1,
            RefGateFn::Xnor => inputs.iter().filter(|&&b| b).count() % 2 == 0,
        }
    }
}

/// 4 値の入力が取りうる 2 値の集合 (z と x は {0, 1}。§28.4 で z の入力は x とみなす)。
fn bool_choices(v: RefLogic) -> &'static [bool] {
    match v {
        RefLogic::Zero => &[false],
        RefLogic::One => &[true],
        RefLogic::X | RefLogic::Z => &[false, true],
    }
}

/// n 入力ゲートの出力 (§28.4 Table 28-3)。出力は 0/1/x。
///
/// x/z の入力を「0 と 1 のどちらか」とみなし、全組み合わせの出力が一致すればその値、違えば x
/// (Table 28-3 の and/or/xor 系の表は、この集合の定義と一致する)。
///
/// # Panics
/// `inputs` が空の場合。
pub fn gate_nary(f: RefGateFn, inputs: &[RefLogic]) -> RefLogic {
    assert!(!inputs.is_empty(), "gate needs at least one input");
    let mut outs = [false; 2];
    let mut cur = vec![false; inputs.len()];
    fn rec(f: RefGateFn, inputs: &[RefLogic], i: usize, cur: &mut Vec<bool>, outs: &mut [bool; 2]) {
        if i == inputs.len() {
            outs[usize::from(f.eval_bool(cur))] = true;
            return;
        }
        for &b in bool_choices(inputs[i]) {
            cur[i] = b;
            rec(f, inputs, i + 1, cur, outs);
        }
    }
    rec(f, inputs, 0, &mut cur, &mut outs);
    match outs {
        [true, false] => RefLogic::Zero,
        [false, true] => RefLogic::One,
        _ => RefLogic::X,
    }
}

/// `buf` (`inv = false`) / `not` (`inv = true`) (§28.5 Table 28-4)。z の入力は x とみなす。
pub fn gate_buf(inv: bool, a: RefLogic) -> RefLogic {
    match a {
        RefLogic::Zero => RefLogic::from_bool(inv),
        RefLogic::One => RefLogic::from_bool(!inv),
        RefLogic::X | RefLogic::Z => RefLogic::X,
    }
}

/// 制御入力が「通す」「通さない」のどちらを取りうるか (`ctl_high` = 1 で通す)。
/// 戻り値は (通しうる, 遮断しうる)。x/z は両方。
fn ctl_choices(ctl_high: bool, ctl: RefLogic) -> (bool, bool) {
    match ctl {
        RefLogic::Zero => (!ctl_high, ctl_high),
        RefLogic::One => (ctl_high, !ctl_high),
        RefLogic::X | RefLogic::Z => (true, true),
    }
}

/// `bufif0/1`、`notif0/1` (§28.6 Table 28-5)。`inv` = notif、`ctl_high` = …if1。
///
/// 通すとき = `from_logic(buf/not(data), (s0, s1))` (data の z は x)、遮断 = HiZ、
/// 制御 x/z = 両方の hull。
pub fn gate_bufif(
    inv: bool,
    ctl_high: bool,
    data: RefLogic,
    ctl: RefLogic,
    s0: RefStrength,
    s1: RefStrength,
) -> RefSVal {
    let on = from_logic(gate_buf(inv, data), s0, s1);
    let (can_on, can_off) = ctl_choices(ctl_high, ctl);
    let mut parts = Vec::new();
    if can_on {
        parts.push(on);
    }
    if can_off {
        parts.push(RefSVal::HIZ);
    }
    RefSVal::hull_of(parts).expect("one of on/off")
}

/// `nmos` (`ctl_high = true`) / `pmos`、`r` 付きは `resistive` (§28.7 Table 28-6、§28.13、§28.14)。
///
/// 通すとき = data を減衰した値、遮断 = HiZ、制御 x/z = 両方の hull。
pub fn gate_mos(ctl_high: bool, resistive: bool, data: RefSVal, ctl: RefLogic) -> RefSVal {
    let on = if resistive {
        reduce_resistive(data)
    } else {
        reduce_nonresistive(data)
    };
    let (can_on, can_off) = ctl_choices(ctl_high, ctl);
    let mut parts = Vec::new();
    if can_on {
        parts.push(on);
    }
    if can_off {
        parts.push(RefSVal::HIZ);
    }
    RefSVal::hull_of(parts).expect("one of on/off")
}

/// `cmos` / `rcmos` (§28.9): `comb(Wire, nmos(data, nctl), pmos(data, pctl))`。
pub fn gate_cmos(resistive: bool, data: RefSVal, nctl: RefLogic, pctl: RefLogic) -> RefSVal {
    comb(
        RefWired::Wire,
        gate_mos(true, resistive, data, nctl),
        gate_mos(false, resistive, data, pctl),
    )
}

/// 強度の略記 (Table 21-5 推定)。
fn abbrev(level: i8) -> &'static str {
    ["Hi", "Sm", "Me", "We", "La", "Pu", "St", "Su"][usize::try_from(level).expect("0..=7")]
}

/// 1 ビットの `%v` の 3 文字 (§21.2.1.5 推定、Table 21-4〜21-6 推定、test-plan §6.4。暫定 [要VCS確認 V-80])。
///
/// - HiZ → `HiZ`。点 → 略記 + `0`/`1`。
/// - 両端が同じ強さで 0 側と 1 側 → 略記 + `X`。
/// - HiZ と片側 (L/H) → HiZ でない端の略記 + `L`/`H`。
/// - それ以外 → 数字 2 桁 + `0`/`1`/`X`。`0`/`1` は強い方が先、`X` は 0 側・1 側の順 (test-plan Q-8 の暫定)。
pub fn format_strength(v: RefSVal) -> String {
    let (lo, hi) = (v.lo(), v.hi());
    let kind = v.value_kind();
    let vch = match kind {
        RefSValue::Zero => "0",
        RefSValue::One => "1",
        _ => "X",
    };
    if v == RefSVal::HIZ {
        return "HiZ".to_string();
    }
    if v.is_point() {
        return format!("{}{}", abbrev(lo.abs()), vch);
    }
    match kind {
        RefSValue::L => return format!("{}L", abbrev(lo.abs())),
        RefSValue::H => return format!("{}H", abbrev(hi.abs())),
        RefSValue::X if lo.abs() == hi.abs() => return format!("{}X", abbrev(lo.abs())),
        _ => {}
    }
    let (first, second) = if kind == RefSValue::One {
        (hi, lo)
    } else {
        (lo, hi)
    };
    format!("{}{}{}", first.abs(), second.abs(), vch)
}

/// `%v` の書式の値 (`St1`、`HiZ`、`StL`、`65X` など) を [`RefSVal`] に戻す (テストの期待値を書くため)。
///
/// `631` のような数字 2 桁の形は、値の文字と合わせて下端・上端を決める。
///
/// # Panics
/// 書式が正しくない場合。
pub fn parse_strength(s: &str) -> RefSVal {
    let b = s.as_bytes();
    assert_eq!(b.len(), 3, "strength code must be 3 chars: {s:?}");
    if s == "HiZ" {
        return RefSVal::HIZ;
    }
    let level_of = |ab: &str| -> i8 {
        let i = ["Hi", "Sm", "Me", "We", "La", "Pu", "St", "Su"]
            .iter()
            .position(|&x| x == ab)
            .unwrap_or_else(|| panic!("unknown strength abbreviation in {s:?}"));
        i8::try_from(i).expect("small")
    };
    let last = b[2];
    if b[0].is_ascii_digit() {
        let l = i8::try_from(b[0] - b'0').expect("digit");
        let h = i8::try_from(b[1] - b'0').expect("digit");
        return match last {
            b'0' => RefSVal::new(-l, -h),
            b'1' => RefSVal::new(h, l),
            b'X' => RefSVal::new(-l, h),
            _ => panic!("bad value char in {s:?}"),
        };
    }
    let l = level_of(&s[..2]);
    match last {
        b'0' => RefSVal::at(-l),
        b'1' => RefSVal::at(l),
        b'X' => RefSVal::new(-l, l),
        b'L' => RefSVal::new(-l, 0),
        b'H' => RefSVal::new(0, l),
        _ => panic!("bad value char in {s:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RefLogic::{One as L1, X as LX, Z as LZ, Zero as L0};
    use RefStrength::*;

    fn p(s: &str) -> RefSVal {
        parse_strength(s)
    }

    #[test]
    fn all_values_and_value_kind_counts() {
        // plan §3.1: 120 通り。test-plan TC13 の 3: 0 が 28、1 が 28、Z が 1、L が 7、H が 7、X が 49。
        let all = RefSVal::all();
        assert_eq!(all.len(), 120);
        let count = |k| all.iter().filter(|v| v.value_kind() == k).count();
        assert_eq!(count(RefSValue::Zero), 28);
        assert_eq!(count(RefSValue::One), 28);
        assert_eq!(count(RefSValue::Z), 1);
        assert_eq!(count(RefSValue::L), 7);
        assert_eq!(count(RefSValue::H), 7);
        assert_eq!(count(RefSValue::X), 49);
    }

    #[test]
    fn format_roundtrip_all() {
        // %v の書式 (test-plan §6.4) は 120 通りで単射。
        for v in RefSVal::all() {
            assert_eq!(parse_strength(&format_strength(v)), v, "{v:?}");
        }
        assert_eq!(format_strength(RefSVal::new(3, 6)), "631");
        assert_eq!(format_strength(RefSVal::new(-6, -3)), "630");
        assert_eq!(format_strength(RefSVal::new(-7, 0)), "SuL");
        assert_eq!(format_strength(RefSVal::new(0, 1)), "SmH");
    }

    #[test]
    fn from_logic_examples() {
        // test-plan TC13 の 5 (§28.11)。
        assert_eq!(from_logic(L0, Strong, Strong), p("St0"));
        assert_eq!(from_logic(LX, Strong, Strong), p("StX"));
        assert_eq!(from_logic(L1, Strong, HighZ), p("HiZ"));
        assert_eq!(from_logic(LX, Strong, HighZ), p("StL"));
        assert_eq!(from_logic(L0, HighZ, Pull), p("HiZ"));
        assert_eq!(from_logic(LX, HighZ, Pull), p("PuH"));
        assert_eq!(from_logic(LX, Pull, Weak), p("53X"));
        assert_eq!(from_logic(LX, Supply, Supply), p("SuX"));
        assert_eq!(from_logic(LZ, Weak, Pull), RefSVal::HIZ);
    }

    /// plan 付録 A と test-plan §6.2 の全行 (§28.12、D-4)。
    #[test]
    fn comb_fixed_examples() {
        use RefWired::{Wand as N, Wire as W, Wor as O};
        let rows: &[(RefWired, &str, &str, &str)] = &[
            (W, "StX", "Pu1", "StX"), // A-1
            (W, "StL", "Pu1", "65X"), // A-2
            (W, "StL", "StH", "StX"), // A-3
            (W, "PuL", "WeH", "53X"), // A-4
            (N, "St0", "StX", "St0"), // A-5
            (W, "PuL", "Pu1", "PuX"), // A-6 [V-113]
            (W, "650", "WeH", "650"), // A-7 [V-114]
            (W, "St0", "St1", "StX"),
            (W, "Su0", "St1", "Su0"),
            (W, "Pu0", "We1", "Pu0"),
            (N, "St0", "St1", "St0"),
            (O, "St0", "St1", "St1"),
            (N, "We0", "St1", "St1"),
            (O, "We0", "St1", "St1"),
            (N, "Pu0", "Pu1", "Pu0"),
            (O, "Pu0", "Pu1", "Pu1"),
            (N, "HiZ", "St1", "St1"),
            (N, "StX", "St1", "StX"),
            (O, "StX", "St0", "StX"),
            (O, "StX", "St1", "St1"),
            (W, "StL", "Pu0", "650"),
            (W, "StH", "Pu0", "56X"),
            (W, "StL", "StL", "StL"),
            (W, "StH", "We0", "36X"),
            (W, "PuH", "St0", "St0"),
            (W, "StL", "Su1", "Su1"),
            (W, "520", "HiZ", "520"),
            (W, "520", "We1", "53X"),
            (W, "65X", "We0", "65X"),
            (W, "StL", "PuH", "65X"),
            (N, "StL", "St1", "StX"),
            (O, "StL", "St1", "St1"),
            (N, "StH", "St0", "St0"),
            (O, "StH", "St0", "StX"),
            (W, "PuL", "Pu0", "Pu0"),
            (W, "Sm0", "Sm1", "SmX"),
            (W, "HiZ", "HiZ", "HiZ"),
        ];
        assert_eq!(rows.len(), 37);
        for &(k, a, b, want) in rows {
            assert_eq!(comb(k, p(a), p(b)), p(want), "{k:?} {a} + {b}");
            assert_eq!(comb(k, p(b), p(a)), p(want), "{k:?} {b} + {a}");
        }
    }

    #[test]
    fn three_drivers() {
        // test-plan §6.3。
        use RefWired::*;
        assert_eq!(resolve(Wire, &[p("St0"), p("St1"), p("Pu1")]), p("StX"));
        assert_eq!(resolve(Wand, &[p("St0"), p("We1"), p("StX")]), p("St0"));
        assert_eq!(resolve(Wor, &[p("St1"), p("We0"), p("StX")]), p("St1"));
        assert_eq!(resolve(Wire, &[p("StL"), p("StH"), p("Pu1")]), p("StX"));
        assert_eq!(resolve(Wire, &[]), RefSVal::HIZ);
    }

    #[test]
    fn reduce_examples() {
        // test-plan TC16 (§28.13、§28.14 Table 28-8)。
        assert_eq!(reduce_resistive(p("StX")), p("PuX"));
        assert_eq!(reduce_resistive(p("StL")), p("PuL"));
        assert_eq!(reduce_resistive(RefSVal::new(-7, 3)), p("52X"));
        assert_eq!(reduce_nonresistive(p("SuX")), p("StX"));
        assert_eq!(reduce_nonresistive(p("Su1")), p("St1"));
        let res: Vec<i8> = (0..=7).map(reduce_resistive_level).collect();
        assert_eq!(res, [0, 1, 1, 2, 2, 3, 5, 5]);
        let non: Vec<i8> = (0..=7).map(reduce_nonresistive_level).collect();
        assert_eq!(non, [0, 1, 2, 3, 4, 5, 6, 6]);
    }

    #[test]
    fn gate_examples() {
        // test-plan TC17 (§28.4〜§28.9)。
        use RefGateFn::*;
        assert_eq!(gate_nary(And, &[L0, LZ]), L0);
        assert_eq!(gate_nary(And, &[L1, LZ]), LX);
        assert_eq!(gate_nary(Or, &[L1, LX]), L1);
        assert_eq!(gate_nary(Xor, &[L1, LZ]), LX);
        assert_eq!(gate_nary(Nand, &[L0, LX]), L1);
        assert_eq!(gate_nary(Xnor, &[LZ, LZ]), LX);
        for (inv, z) in [(false, LX), (true, LX)] {
            assert_eq!(gate_buf(inv, LZ), z);
        }
        // bufif1 (strong0, strong1)。
        let b = |inv, data, ctl| gate_bufif(inv, true, data, ctl, Strong, Strong);
        assert_eq!(b(false, L0, L0), p("HiZ"));
        assert_eq!(b(false, L0, L1), p("St0"));
        assert_eq!(b(false, L0, LX), p("StL"));
        assert_eq!(b(false, L1, LZ), p("StH"));
        assert_eq!(b(false, LZ, L1), p("StX"));
        assert_eq!(b(true, L0, LX), p("StH"));
        assert_eq!(b(true, L1, LZ), p("StL"));
        assert_eq!(gate_bufif(false, true, L1, LX, Pull, Weak), p("WeH"));
        assert_eq!(gate_bufif(false, true, L0, LX, Pull, Weak), p("PuL"));
        // bufif0 は ctl の 0 と 1 を入れ替え。
        assert_eq!(gate_bufif(false, false, L0, L0, Strong, Strong), p("St0"));
        // MOS。
        let rows: &[(bool, bool, &str, RefLogic, &str)] = &[
            (true, false, "Su1", L1, "St1"),
            (true, false, "Pu1", L1, "Pu1"),
            (true, false, "St0", L0, "HiZ"),
            (true, false, "St1", LX, "StH"),
            (true, false, "StX", LZ, "StX"),
            (true, true, "St0", L1, "Pu0"),
            (true, true, "Pu1", L1, "We1"),
            (true, true, "We0", L1, "Me0"),
            (true, true, "Pu1", LX, "WeH"),
            (false, false, "St1", L0, "St1"),
            (false, false, "St1", L1, "HiZ"),
            (false, true, "Su0", L0, "Pu0"),
            (true, false, "HiZ", L1, "HiZ"),
            (true, false, "StL", L1, "StL"),
        ];
        for &(n, r, d, c, want) in rows {
            assert_eq!(gate_mos(n, r, p(d), c), p(want), "{n} {r} {d} {c:?}");
        }
        // cmos。
        let st1 = p("St1");
        assert_eq!(gate_cmos(false, st1, L1, L0), p("St1"));
        assert_eq!(gate_cmos(false, st1, L0, L1), p("HiZ"));
        assert_eq!(gate_cmos(false, st1, L1, L1), p("St1"));
        assert_eq!(gate_cmos(false, st1, L0, L0), p("St1"));
        assert_eq!(gate_cmos(false, st1, LX, L1), p("StH"));
        assert_eq!(gate_cmos(false, st1, LX, L0), p("St1"));
        assert_eq!(gate_cmos(false, st1, LX, LX), p("StH"));
        assert_eq!(gate_cmos(true, st1, L1, L0), p("Pu1"));
    }

    #[test]
    fn resolve_logic_tables() {
        // §6.6 Table 6-2〜6-6 (test-plan TC18 の 1)。列: wire, wand, wor, tri0, tri1。
        use RefWired::*;
        let rows: &[(RefLogic, RefLogic, [RefLogic; 5])] = &[
            (L0, L0, [L0, L0, L0, L0, L0]),
            (L0, L1, [LX, L0, L1, LX, LX]),
            (L0, LX, [LX, L0, LX, LX, LX]),
            (L0, LZ, [L0, L0, L0, L0, L0]),
            (L1, L1, [L1, L1, L1, L1, L1]),
            (L1, LX, [LX, LX, L1, LX, LX]),
            (L1, LZ, [L1, L1, L1, L1, L1]),
            (LX, LX, [LX, LX, LX, LX, LX]),
            (LX, LZ, [LX, LX, LX, LX, LX]),
            (LZ, LZ, [LZ, LZ, LZ, L0, L1]),
        ];
        for &(a, b, want) in rows {
            for (x, y) in [(a, b), (b, a)] {
                assert_eq!(resolve_logic(Wire, &[x, y]), want[0]);
                assert_eq!(resolve_logic(Wand, &[x, y]), want[1]);
                assert_eq!(resolve_logic(Wor, &[x, y]), want[2]);
                assert_eq!(resolve_logic_pull(&[x, y], false), want[3]);
                assert_eq!(resolve_logic_pull(&[x, y], true), want[4]);
            }
        }
    }
}
