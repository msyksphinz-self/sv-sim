//! 強度付きの値 (IEEE 1800-2023 §28.11〜§28.15、§6.6、§21.2.1.5)。タスク M2-T1。
//!
//! 設計は `docs/milestones/M2/plan.md` §3.1〜§3.7。
//!
//! # 強度の尺度 (§28.11、§28.12)
//!
//! 強度は 8 段階 ([`Strength`]、番号は規格の強度の番号 (記憶)): `supply`(7) `strong`(6) `pull`(5)
//! `large`(4) `weak`(3) `medium`(2) `small`(1) `highz`(0)。`large`/`medium`/`small` は電荷強度 (trireg)。
//!
//! 尺度を 15 個の**位置**で表す (plan §3.1):
//!
//! ```text
//! 位置:   0    1    2    3    4    5    6    7    8    9    10   11   12   13   14
//!        Su0  St0  Pu0  La0  We0  Me0  Sm0  HiZ  Sm1  Me1  We1  La1  Pu1  St1  Su1
//! ```
//!
//! 1 ビットの値 [`SVal`] は、この尺度の上の連続した範囲 `[lo, hi]` (`lo ≤ hi`) で、120 通りある。
//! 規格の Figure 28-2 は `HiZ0`・`HiZ1` を分けた 16 位置 (記憶) だが、HiZ を 1 位置にしても
//! 値の分類 ([`SVal::value_kind`])・組み合わせ ([`comb`])・`%v` ([`format_strength`]) は変わらない
//! (plan §3.1 の m-1。単体テストで確かめる)。
//!
//! # 組み合わせ (§28.12、plan §3.2、D-4)
//!
//! 曖昧な値を「取りうる曖昧でない値 (点) の集合」とみなし、
//! `comb(A, B) = hull { comb_point(x, y) | x ∈ A, y ∈ B }` と定義する (D-4 のマネージャ決定で sv-sim の仕様)。
//! 点どうしの `comb_point` は:
//! - どちらかが HiZ なら他方。
//! - 強度が違えば強い方 (§28.12.1)。
//! - 強度も値も同じならそれ。
//! - 強度が同じで値が逆: [`WiredKind::Wire`] は「その強度の X」`[s の 0, s の 1]`、
//!   [`WiredKind::Wand`] は 0 側の点、[`WiredKind::Wor`] は 1 側の点 (§28.12.4、記憶)。
//!
//! 結果は配線の種類ごとの 120×120 の表 ([`comb`] が引く) を初回の使用時に作る。表は上の定義を
//! そのまま総当たりで計算したもので、他の実装の表は使っていない (plan §13.3 T1)。
//!
//! # 層
//!
//! | 層 | 関数 |
//! |---|---|
//! | 層 1 (1 ビット) | [`comb`]、[`comb_table`]、[`SVal::from_logic`]、[`SVal::to_logic`]、[`reduce_nonresistive`]、[`reduce_resistive`]、[`gate_nary`]、[`gate_buf`]、[`gate_bufif`]、[`gate_mos`]、[`gate_cmos`] |
//! | 層 2 (ビット列) | [`resolve_strength`] |
//! | 書式 | [`format_strength`]、[`strength_code`] |
//!
//! 4 値だけの高速な解決 (`Res4`、plan §3.4) は [`crate::ops::resolve`] にある。
//!
//! 層 1 と層 2 はヒープ確保をしない ([`format_strength`] は呼び出し側の `String` に追記する)。

use std::sync::LazyLock;

use crate::logic::Logic;

// ===========================================================================
// 強度 (§28.11)
// ===========================================================================

/// 強度 (§28.11)。数値は規格の強度の番号 (記憶。順序は M2-R で二次資料と一致を確認)。
///
/// `Ord` は強さの順 (`HighZ` が最も弱い)。
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Strength {
    /// `highz` (0)。
    HighZ = 0,
    /// `small` (1、電荷強度)。
    Small = 1,
    /// `medium` (2、電荷強度。trireg の既定)。
    Medium = 2,
    /// `weak` (3)。
    Weak = 3,
    /// `large` (4、電荷強度)。
    Large = 4,
    /// `pull` (5)。
    Pull = 5,
    /// `strong` (6。駆動強度の既定)。
    Strong = 6,
    /// `supply` (7)。
    Supply = 7,
}

impl Strength {
    /// 8 段階すべて (弱い順)。網羅テスト用。
    pub const ALL: [Strength; 8] = [
        Strength::HighZ,
        Strength::Small,
        Strength::Medium,
        Strength::Weak,
        Strength::Large,
        Strength::Pull,
        Strength::Strong,
        Strength::Supply,
    ];

    /// 駆動強度として書ける 5 段階 (`supply strong pull weak highz`、§28.3.2 推定)。弱い順。
    pub const DRIVE: [Strength; 5] = [
        Strength::HighZ,
        Strength::Weak,
        Strength::Pull,
        Strength::Strong,
        Strength::Supply,
    ];

    /// 強度の番号 (0..=7) から作る。範囲外なら `None`。
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Strength> {
        match v {
            0 => Some(Strength::HighZ),
            1 => Some(Strength::Small),
            2 => Some(Strength::Medium),
            3 => Some(Strength::Weak),
            4 => Some(Strength::Large),
            5 => Some(Strength::Pull),
            6 => Some(Strength::Strong),
            7 => Some(Strength::Supply),
            _ => None,
        }
    }

    /// 強度の番号 (0..=7)。
    #[inline]
    pub const fn to_u8(self) -> u8 {
        self as u8
    }

    /// `%v` の強度の略記 2 文字 (Table 21-5、記憶): `Su St Pu La We Me Sm Hi`。
    #[inline]
    pub const fn abbrev(self) -> &'static str {
        match self {
            Strength::Supply => "Su",
            Strength::Strong => "St",
            Strength::Pull => "Pu",
            Strength::Large => "La",
            Strength::Weak => "We",
            Strength::Medium => "Me",
            Strength::Small => "Sm",
            Strength::HighZ => "Hi",
        }
    }

    /// 電荷強度 (`large`/`medium`/`small`、trireg だけが使う) なら真 (§28.11)。
    #[inline]
    pub const fn is_charge(self) -> bool {
        matches!(self, Strength::Large | Strength::Medium | Strength::Small)
    }
}

/// 駆動強度の組 (0 を駆動するときの強度, 1 を駆動するときの強度)。既定は (Strong, Strong) (§28.3.2 推定)。
///
/// `(HighZ, HighZ)` は不正 (sema が SM エラーにする。§28.3.2 推定)。この組が
/// [`SVal::from_logic`] に渡った場合は、panic せず、どの値でも [`SVal::HIZ`] を返す
/// (定義の式 (§3.1) をそのまま当てはめた結果)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DriveStrength {
    /// 0 を駆動するときの強度 (`strength0`)。
    pub s0: Strength,
    /// 1 を駆動するときの強度 (`strength1`)。
    pub s1: Strength,
}

impl DriveStrength {
    /// 既定の駆動強度 `(strong0, strong1)` (§28.3.2 推定、§10.3.4 推定)。
    pub const STRONG: DriveStrength = DriveStrength::uniform(Strength::Strong);

    /// `(s0, s1)` を作る。
    #[inline]
    pub const fn new(s0: Strength, s1: Strength) -> DriveStrength {
        DriveStrength { s0, s1 }
    }

    /// 0 と 1 が同じ強度の組 `(s, s)`。
    #[inline]
    pub const fn uniform(s: Strength) -> DriveStrength {
        DriveStrength { s0: s, s1: s }
    }
}

impl Default for DriveStrength {
    /// `(strong0, strong1)`。
    fn default() -> DriveStrength {
        DriveStrength::STRONG
    }
}

// ===========================================================================
// 尺度の位置
// ===========================================================================

/// HiZ の位置。
const POS_HIZ: u8 = 7;
/// 最大の位置 (Su1)。
const POS_MAX: u8 = 14;

/// 位置の強度。
#[inline]
const fn pos_strength(p: u8) -> u8 {
    p.abs_diff(POS_HIZ)
}

/// 値 `v` (1 なら 1 側) と強度 `s` の位置。`s == 0` なら HiZ の位置。
#[inline]
const fn pos_of(v: bool, s: u8) -> u8 {
    if v { POS_HIZ + s } else { POS_HIZ - s }
}

// ===========================================================================
// SVal
// ===========================================================================

/// 値の成分 (Table 21-4、記憶): 0/1/X/Z/L/H。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SValue {
    /// 0 (範囲がすべて 0 側)。
    L0,
    /// 1 (範囲がすべて 1 側)。
    L1,
    /// X (範囲が 0 側と 1 側の両方に掛かる)。
    X,
    /// Z (HiZ だけ)。
    Z,
    /// L (0 側と HiZ。「0 か z」)。
    L,
    /// H (HiZ と 1 側。「1 か z」)。
    H,
}

/// 1 ビットの強度付きの値 (plan §3.1)。尺度の上の範囲 `[lo, hi]` (位置 0..=14、`lo <= hi`)。
///
/// 内部の 1 バイトは、下位 4 ビット = `lo`、上位 4 ビット = `hi`。値は 120 通り ([`SVal::ALL`])。
/// 不正な値 (`lo > hi`、位置 > 14) は作れない ([`SVal::new`] は panic、[`SVal::try_new`] と
/// [`SVal::from_raw`] は `None`)。
///
/// `repr(transparent)` で 1 バイト。ネットの強度の面は `SVal` を 1 ビット 1 バイトで並べる (plan §3.1)。
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SVal(u8);

impl SVal {
    /// HiZ (`[7, 7]`)。
    pub const HIZ: SVal = SVal(POS_HIZ | (POS_HIZ << 4));

    /// `strong` の 0 (`St0`)。
    pub const ST0: SVal = SVal::point(false, Strength::Strong);
    /// `strong` の 1 (`St1`)。
    pub const ST1: SVal = SVal::point(true, Strength::Strong);
    /// `strong` の X (`StX` = `[St0, St1]`)。
    pub const STX: SVal = SVal::new(1, 13);
    /// `pull` の 0 (`Pu0`。`pulldown`、`tri0` の暗黙のドライバ)。
    pub const PU0: SVal = SVal::point(false, Strength::Pull);
    /// `pull` の 1 (`Pu1`。`pullup`、`tri1` の暗黙のドライバ)。
    pub const PU1: SVal = SVal::point(true, Strength::Pull);
    /// `supply` の 0 (`Su0`。`supply0` の暗黙のドライバ)。
    pub const SU0: SVal = SVal::point(false, Strength::Supply);
    /// `supply` の 1 (`Su1`。`supply1` の暗黙のドライバ)。
    pub const SU1: SVal = SVal::point(true, Strength::Supply);

    /// 120 通りすべて (`lo` の昇順、同じ `lo` の中で `hi` の昇順)。網羅テスト用。
    pub const ALL: [SVal; 120] = {
        let mut out = [SVal::HIZ; 120];
        let mut i = 0;
        let mut lo = 0u8;
        while lo <= POS_MAX {
            let mut hi = lo;
            while hi <= POS_MAX {
                out[i] = SVal(lo | (hi << 4));
                i += 1;
                hi += 1;
            }
            lo += 1;
        }
        out
    };

    /// 範囲 `[lo, hi]` を作る。
    ///
    /// # Panics
    /// `lo > hi` または `hi > 14` の場合。
    #[inline]
    #[track_caller]
    pub const fn new(lo: u8, hi: u8) -> SVal {
        match SVal::try_new(lo, hi) {
            Some(v) => v,
            None => panic!("SVal::new: invalid range (need lo <= hi <= 14)"),
        }
    }

    /// 範囲 `[lo, hi]` を作る。`lo > hi` または `hi > 14` なら `None`。
    #[inline]
    pub const fn try_new(lo: u8, hi: u8) -> Option<SVal> {
        if lo <= hi && hi <= POS_MAX {
            Some(SVal(lo | (hi << 4)))
        } else {
            None
        }
    }

    /// 内部の 1 バイト (下位 4 ビット = lo、上位 4 ビット = hi) から作る。不正なら `None`。
    #[inline]
    pub const fn from_raw(raw: u8) -> Option<SVal> {
        SVal::try_new(raw & 0xF, raw >> 4)
    }

    /// 内部の 1 バイト (下位 4 ビット = lo、上位 4 ビット = hi)。
    #[inline]
    pub const fn to_raw(self) -> u8 {
        self.0
    }

    /// 曖昧でない値 (点)。`v` が真なら 1 側、偽なら 0 側。`s == HighZ` なら [`SVal::HIZ`]。
    #[inline]
    pub const fn point(v: bool, s: Strength) -> SVal {
        let p = pos_of(v, s as u8);
        SVal(p | (p << 4))
    }

    /// 範囲の下端の位置 (0..=14。0 = Su0)。
    #[inline]
    pub const fn lo(self) -> u8 {
        self.0 & 0xF
    }

    /// 範囲の上端の位置 (0..=14。14 = Su1)。
    #[inline]
    pub const fn hi(self) -> u8 {
        self.0 >> 4
    }

    /// 曖昧でない値 (`lo == hi`) なら真。HiZ も真。
    #[inline]
    pub const fn is_point(self) -> bool {
        self.lo() == self.hi()
    }

    /// 下端の強度。
    #[inline]
    pub const fn lo_strength(self) -> Strength {
        strength_from_level(pos_strength(self.lo()))
    }

    /// 上端の強度。
    #[inline]
    pub const fn hi_strength(self) -> Strength {
        strength_from_level(pos_strength(self.hi()))
    }

    /// 2 つの範囲を含む最小の範囲 (hull)。
    #[inline]
    pub const fn hull(self, other: SVal) -> SVal {
        let lo = if self.lo() < other.lo() {
            self.lo()
        } else {
            other.lo()
        };
        let hi = if self.hi() > other.hi() {
            self.hi()
        } else {
            other.hi()
        };
        SVal(lo | (hi << 4))
    }

    /// 4 値 + 駆動強度 → 強度付きの値 (§28.11、plan §3.1)。
    ///
    /// 0 → 点 (`s0` の 0)、1 → 点 (`s1` の 1)、Z → HiZ、X → 0 と 1 の結果の hull。
    /// `(strong0, highz1)` の 1 は HiZ、X は `[St0, HiZ]` (= StL) になる。
    /// `(highz0, highz1)` (sema のエラー) は panic せず、どの値でも HiZ を返す。
    #[inline]
    pub const fn from_logic(v: Logic, d: DriveStrength) -> SVal {
        match v {
            Logic::L0 => SVal::point(false, d.s0),
            Logic::L1 => SVal::point(true, d.s1),
            Logic::Z => SVal::HIZ,
            Logic::X => SVal::point(false, d.s0).hull(SVal::point(true, d.s1)),
        }
    }

    /// 値の成分 (Table 21-4、記憶): hi < 7 → 0、lo > 7 → 1、`[7,7]` → Z、lo < 7 = hi → L、
    /// lo = 7 < hi → H、lo < 7 < hi → X。
    #[inline]
    pub const fn value_kind(self) -> SValue {
        let (lo, hi) = (self.lo(), self.hi());
        if hi < POS_HIZ {
            SValue::L0
        } else if lo > POS_HIZ {
            SValue::L1
        } else if lo == POS_HIZ && hi == POS_HIZ {
            SValue::Z
        } else if hi == POS_HIZ {
            SValue::L
        } else if lo == POS_HIZ {
            SValue::H
        } else {
            SValue::X
        }
    }

    /// 式で読むときの 4 値。0 → 0、1 → 1、Z → z、X → x。
    ///
    /// **L と H は x として読む** (暫定 [要VCS確認 V-79]。記憶: 4 値しか持たない式の世界では
    /// 「0 か z」は x)。
    #[inline]
    pub const fn to_logic(self) -> Logic {
        match self.value_kind() {
            SValue::L0 => Logic::L0,
            SValue::L1 => Logic::L1,
            SValue::Z => Logic::Z,
            SValue::X | SValue::L | SValue::H => Logic::X,
        }
    }
}

/// 強度の番号 (0..=7) → [`Strength`] (位置から求めた値は必ず範囲内)。
#[inline]
const fn strength_from_level(s: u8) -> Strength {
    match Strength::from_u8(s) {
        Some(v) => v,
        None => Strength::Supply,
    }
}

// ===========================================================================
// 組み合わせ (§28.12、plan §3.2、D-4)
// ===========================================================================

/// 配線の種類 (組み合わせの規則の違い。plan §3.2、§3.3)。
///
/// | 種類 | ネット |
/// |---|---|
/// | `Wire` | `wire` `tri` `tri0` `tri1` `trireg` `supply0` `supply1` `uwire` (Table 6-2) |
/// | `Wand` | `wand` `triand` (Table 6-3、§28.12.4) |
/// | `Wor` | `wor` `trior` (Table 6-4、§28.12.4) |
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum WiredKind {
    /// 同じ強さの逆の値は X (§28.12.1、Figure 28-4)。
    Wire,
    /// 配線 AND: 同じ強さの逆の値は 0 (§28.12.4、記憶)。
    Wand,
    /// 配線 OR: 同じ強さの逆の値は 1 (§28.12.4、記憶)。
    Wor,
}

impl WiredKind {
    /// 3 種類すべて。網羅テスト用。
    pub const ALL: [WiredKind; 3] = [WiredKind::Wire, WiredKind::Wand, WiredKind::Wor];
}

/// 点 (位置 `a`、`b`) どうしの組み合わせ (plan §3.2 の 1)。結果は範囲 `(lo, hi)`。
const fn comb_point(k: WiredKind, a: u8, b: u8) -> (u8, u8) {
    if a == POS_HIZ {
        return (b, b);
    }
    if b == POS_HIZ {
        return (a, a);
    }
    let (sa, sb) = (pos_strength(a), pos_strength(b));
    if sa > sb {
        return (a, a);
    }
    if sb > sa {
        return (b, b);
    }
    if a == b {
        return (a, a);
    }
    // 同じ強さで逆の値。
    let p0 = POS_HIZ - sa;
    let p1 = POS_HIZ + sa;
    match k {
        WiredKind::Wire => (p0, p1),
        WiredKind::Wand => (p0, p0),
        WiredKind::Wor => (p1, p1),
    }
}

/// 範囲どうしの組み合わせを定義どおりに計算する (plan §3.2 の 2): `hull { comb_point(x, y) }`。
/// 表を作るときにだけ使う。
fn comb_by_definition(k: WiredKind, a: SVal, b: SVal) -> SVal {
    let mut lo = u8::MAX;
    let mut hi = 0u8;
    let mut x = a.lo();
    while x <= a.hi() {
        let mut y = b.lo();
        while y <= b.hi() {
            let (l, h) = comb_point(k, x, y);
            if l < lo {
                lo = l;
            }
            if h > hi {
                hi = h;
            }
            y += 1;
        }
        x += 1;
    }
    SVal(lo | (hi << 4))
}

/// 内部の 1 バイト → [`SVal::ALL`] の添字。不正なバイトは 0 (使われない)。
const INDEX: [u8; 256] = {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < 120 {
        t[SVal::ALL[i].0 as usize] = i as u8;
        i += 1;
    }
    t
};

/// 1 種類分の組み合わせの表 (120×120、要素は結果の内部の 1 バイト)。
type CombTable = [[u8; 120]; 120];

/// 3 種類の表を定義 ([`comb_by_definition`]) から作る。
fn build_tables() -> [CombTable; 3] {
    let mut t = [[[0u8; 120]; 120]; 3];
    for (tk, k) in t.iter_mut().zip(WiredKind::ALL) {
        for (row, &a) in tk.iter_mut().zip(SVal::ALL.iter()) {
            for (cell, &b) in row.iter_mut().zip(SVal::ALL.iter()) {
                *cell = comb_by_definition(k, a, b).0;
            }
        }
    }
    t
}

/// 組み合わせの表 (`Wire`、`Wand`、`Wor` の順。計 43 KB)。初回の使用時に定義から作る。
///
/// `const` の評価で作ると定義の総当たり (約 170 万回の `comb_point`) にコンパイルが 25 秒ほど
/// 掛かるため、`LazyLock` にした (plan §3.2 の 4 の「初回の `OnceLock`」)。初期化はヒープ確保をしない。
static COMB_TABLES: LazyLock<[CombTable; 3]> = LazyLock::new(build_tables);

/// 表を引く (`t` は [`COMB_TABLES`] の 1 種類分)。
#[inline(always)]
fn lookup(t: &CombTable, a: SVal, b: SVal) -> SVal {
    SVal(t[INDEX[a.0 as usize] as usize][INDEX[b.0 as usize] as usize])
}

/// 2 つの強度付きの値の組み合わせ (層 1、§28.12、plan §3.2 の定義)。
///
/// 交換則・結合則が成り立つ (120 通りの全 3 つ組で確かめた)。N 個のドライバは左畳み込みでよい。
#[inline]
pub fn comb(k: WiredKind, a: SVal, b: SVal) -> SVal {
    lookup(&COMB_TABLES[k as usize], a, b)
}

/// 1 種類の配線の組み合わせの表への参照 ([`comb_table`]。M2-T10)。
///
/// [`comb`] は呼ぶたびに `LazyLock` の初期化の確認と種類の選択をするので、同じ種類で何ビットも組み合わせる
/// 側 (runtime のネットの解決・スイッチ網) はこれを 1 回取り出してビットごとに [`CombTableRef::comb`] を引く。
#[derive(Clone, Copy)]
pub struct CombTableRef(&'static CombTable);

impl CombTableRef {
    /// [`comb`]`(k, a, b)` と同じ (`k` は [`comb_table`] に渡した種類)。
    #[inline(always)]
    pub fn comb(self, a: SVal, b: SVal) -> SVal {
        lookup(self.0, a, b)
    }
}

impl std::fmt::Debug for CombTableRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CombTableRef")
    }
}

/// 配線の種類 `k` の組み合わせの表 (初回の使用時に作る。ヒープ確保はしない)。
#[inline]
pub fn comb_table(k: WiredKind) -> CombTableRef {
    CombTableRef(&COMB_TABLES[k as usize])
}

/// 複数のドライバのビット列を解決する (層 2、§28.12、§6.6。plan §3.2 の 3)。
///
/// `out[i] = comb(comb(drivers[0][i], drivers[1][i]), …)` (ドライバの順の左畳み込み)。
/// ドライバが無ければ全ビット HiZ。幅は `out.len()`。
///
/// `tri0`/`tri1`/`supply0`/`supply1` の暗黙のドライバ (plan §3.3) は、呼び出し側が
/// 定数のドライバとして `drivers` に入れる。
///
/// # Panics
/// ドライバの長さが `out.len()` と違う場合。
pub fn resolve_strength(k: WiredKind, drivers: &[&[SVal]], out: &mut [SVal]) {
    for d in drivers {
        assert!(
            d.len() == out.len(),
            "resolve_strength: width mismatch ({} vs {})",
            d.len(),
            out.len()
        );
    }
    let t = &COMB_TABLES[k as usize];
    match drivers.split_first() {
        None => out.fill(SVal::HIZ),
        Some((first, rest)) => {
            out.copy_from_slice(first);
            for d in rest {
                for (o, &v) in out.iter_mut().zip(d.iter()) {
                    *o = lookup(t, *o, v);
                }
            }
        }
    }
}

// ===========================================================================
// 強度の減衰 (§28.13、§28.14)
// ===========================================================================

/// 範囲の両端の強度を `f` で写す。強度の写像は単調なので、範囲の順は保たれ、結果は
/// 「各点を写したものの hull」と同じ。
#[inline]
const fn map_ends(v: SVal, table: &[u8; 8]) -> SVal {
    let lo = v.lo();
    let hi = v.hi();
    let nlo = pos_of(lo > POS_HIZ, table[pos_strength(lo) as usize]);
    let nhi = pos_of(hi > POS_HIZ, table[pos_strength(hi) as usize]);
    SVal(nlo | (nhi << 4))
}

/// 非抵抗素子の減衰の表 (§28.13、記憶): supply → strong、他はそのまま。
const NONRESISTIVE: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 6];
/// 抵抗素子の減衰の表 (§28.14 Table 28-8、記憶): supply→pull、strong→pull、pull→weak、
/// large→medium、weak→medium、medium→small、small→small、highz→highz。
const RESISTIVE: [u8; 8] = [0, 1, 1, 2, 2, 3, 5, 5];

/// 抵抗の無い素子 (`nmos`/`pmos`/`cmos`/`tran`/`tranif*`) を通るときの強度の減衰 (§28.13、記憶)。
/// `supply` → `strong`、他はそのまま。範囲の両端に適用する。
#[inline]
pub const fn reduce_nonresistive(v: SVal) -> SVal {
    map_ends(v, &NONRESISTIVE)
}

/// 抵抗のある素子 (`rnmos`/`rpmos`/`rcmos`/`rtran`/`rtranif*`) を通るときの強度の減衰
/// (§28.14 Table 28-8、記憶。暫定 [要VCS確認 V-86])。範囲の両端に適用する。
///
/// | 入力 | 出力 |
/// |---|---|
/// | supply | pull |
/// | strong | pull |
/// | pull | weak |
/// | large | medium |
/// | weak | medium |
/// | medium | small |
/// | small | small |
/// | highz | highz |
#[inline]
pub const fn reduce_resistive(v: SVal) -> SVal {
    map_ends(v, &RESISTIVE)
}

// ===========================================================================
// ゲートの真理値 (§28.4〜§28.9)
// ===========================================================================

/// n 入力ゲートの種類 (§28.4、Table 28-3)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum GateFn {
    /// `and`。
    And,
    /// `nand`。
    Nand,
    /// `or`。
    Or,
    /// `nor`。
    Nor,
    /// `xor`。
    Xor,
    /// `xnor`。
    Xnor,
}

impl GateFn {
    /// 6 種類すべて。網羅テスト用。
    pub const ALL: [GateFn; 6] = [
        GateFn::And,
        GateFn::Nand,
        GateFn::Or,
        GateFn::Nor,
        GateFn::Xor,
        GateFn::Xnor,
    ];
}

/// z の入力を x として読む (§28.4〜§28.6、記憶)。
#[inline]
const fn z_as_x(v: Logic) -> Logic {
    match v {
        Logic::Z => Logic::X,
        other => other,
    }
}

/// 4 値の否定 (x → x)。
#[inline]
const fn not4(v: Logic) -> Logic {
    match v {
        Logic::L0 => Logic::L1,
        Logic::L1 => Logic::L0,
        Logic::Z | Logic::X => Logic::X,
    }
}

/// n 入力ゲートの出力 (§28.4、Table 28-3)。入力の z は x とみなす。出力は 0/1/x。
///
/// 出力の強度は呼び出し側が [`SVal::from_logic`]`(出力, 駆動強度)` で付ける (§28.3.2 推定)。
///
/// # Panics
/// `inputs` が空の場合。
pub fn gate_nary(f: GateFn, inputs: &[Logic]) -> Logic {
    assert!(!inputs.is_empty(), "gate_nary: no inputs");
    let (base, inv) = match f {
        GateFn::And => (0u8, false),
        GateFn::Nand => (0, true),
        GateFn::Or => (1, false),
        GateFn::Nor => (1, true),
        GateFn::Xor => (2, false),
        GateFn::Xnor => (2, true),
    };
    let mut acc = z_as_x(inputs[0]);
    for &v in &inputs[1..] {
        let v = z_as_x(v);
        acc = match base {
            // and: 0 が勝つ。
            0 => match (acc, v) {
                (Logic::L0, _) | (_, Logic::L0) => Logic::L0,
                (Logic::L1, Logic::L1) => Logic::L1,
                _ => Logic::X,
            },
            // or: 1 が勝つ。
            1 => match (acc, v) {
                (Logic::L1, _) | (_, Logic::L1) => Logic::L1,
                (Logic::L0, Logic::L0) => Logic::L0,
                _ => Logic::X,
            },
            // xor: x があれば x。
            _ => match (acc, v) {
                (Logic::L0, Logic::L0) | (Logic::L1, Logic::L1) => Logic::L0,
                (Logic::L0, Logic::L1) | (Logic::L1, Logic::L0) => Logic::L1,
                _ => Logic::X,
            },
        };
    }
    if inv { not4(acc) } else { acc }
}

/// `buf` (`inv = false`) / `not` (`inv = true`) の出力 (§28.5、Table 28-4)。入力の z は x とみなす。
#[inline]
pub const fn gate_buf(inv: bool, a: Logic) -> Logic {
    let a = z_as_x(a);
    if inv { not4(a) } else { a }
}

/// 制御の値が「通す」「止める」「不明 (x/z)」のどれか。
#[inline]
const fn control(ctl_high: bool, ctl: Logic) -> Option<bool> {
    match ctl {
        Logic::L0 => Some(!ctl_high),
        Logic::L1 => Some(ctl_high),
        Logic::Z | Logic::X => None,
    }
}

/// `bufif1` (`ctl_high = true`) / `bufif0`、`notif1` / `notif0` (`inv = true`) の出力 (§28.6、Table 28-5)。
///
/// 制御が有効 → `from_logic(data (z は x、notif なら否定), d)`、無効 → HiZ、
/// 制御が x/z → hull(有効の結果, HiZ) (= L/H/X)。
#[inline]
pub const fn gate_bufif(
    inv: bool,
    ctl_high: bool,
    data: Logic,
    ctl: Logic,
    d: DriveStrength,
) -> SVal {
    let on = SVal::from_logic(gate_buf(inv, data), d);
    match control(ctl_high, ctl) {
        Some(true) => on,
        Some(false) => SVal::HIZ,
        None => on.hull(SVal::HIZ),
    }
}

/// `nmos` (`ctl_high = true`) / `pmos`、`rnmos` / `rpmos` (`resistive = true`) の出力 (§28.7、Table 28-6)。
///
/// `data` は強度付きの入力。通すときは `resistive` なら [`reduce_resistive`]、そうでなければ
/// [`reduce_nonresistive`] を適用する。止めるときは HiZ。制御が x/z なら hull(通した値, HiZ)
/// (暫定。V-87 と同じ考え)。
#[inline]
pub const fn gate_mos(ctl_high: bool, resistive: bool, data: SVal, ctl: Logic) -> SVal {
    let pass = if resistive {
        reduce_resistive(data)
    } else {
        reduce_nonresistive(data)
    };
    match control(ctl_high, ctl) {
        Some(true) => pass,
        Some(false) => SVal::HIZ,
        None => pass.hull(SVal::HIZ),
    }
}

/// `cmos` / `rcmos` (`resistive = true`) の出力 (§28.9):
/// `comb(Wire, nmos(data, nctl), pmos(data, pctl))`。
#[inline]
pub fn gate_cmos(resistive: bool, data: SVal, nctl: Logic, pctl: Logic) -> SVal {
    comb(
        WiredKind::Wire,
        gate_mos(true, resistive, data, nctl),
        gate_mos(false, resistive, data, pctl),
    )
}

// ===========================================================================
// %v の書式 (§21.2.1.5、Table 21-4〜21-6)
// ===========================================================================

/// 強度の番号の数字 1 文字。
#[inline]
const fn digit(s: u8) -> u8 {
    b'0' + s
}

/// 1 ビットの `%v` の 3 文字 (ASCII) (§21.2.1.5、Table 21-4〜21-6、記憶。暫定 [要VCS確認 V-80])。
///
/// | 範囲 | 書式 | 例 |
/// |---|---|---|
/// | HiZ | `HiZ` | |
/// | 点 | 略記 + `0`/`1` | `St0` `Pu1` |
/// | 両端が同じ強さで 0 側と 1 側 | 略記 + `X` | `StX` |
/// | HiZ と片側だけ (L/H) | HiZ でない端の略記 + `L`/`H` | `StL` `PuH` |
/// | それ以外 | 数字 2 桁 (`0`/`1` は強い方が先、`X` は 0 側・1 側の順) + `0`/`1`/`X` | `65X` `520` `631` |
///
/// 1 側だけの `[We1, St1]` は `631`: 0 側の `520` と同じく強い方が先 (test-plan Q-8 の暫定。Icarus 12 の出力とも合う)。
pub const fn strength_code(v: SVal) -> [u8; 3] {
    let lo_s = pos_strength(v.lo());
    let hi_s = pos_strength(v.hi());
    match v.value_kind() {
        SValue::Z => *b"HiZ",
        SValue::L => abbrev_with(lo_s, b'L'),
        SValue::H => abbrev_with(hi_s, b'H'),
        kind => {
            let c = match kind {
                SValue::L0 => b'0',
                SValue::L1 => b'1',
                _ => b'X',
            };
            if lo_s == hi_s {
                abbrev_with(lo_s, c)
            } else if matches!(kind, SValue::L1) {
                [digit(hi_s), digit(lo_s), c]
            } else {
                [digit(lo_s), digit(hi_s), c]
            }
        }
    }
}

/// 略記 2 文字 + 値 1 文字。
#[inline]
const fn abbrev_with(s: u8, c: u8) -> [u8; 3] {
    let a = strength_from_level(s).abbrev().as_bytes();
    [a[0], a[1], c]
}

/// 1 ビットの `%v` の 3 文字を `out` に追記する (§21.2.1.5。書式は [`strength_code`])。
///
/// ベクタの `%v` (各ビットを MSB から空白区切り。記憶 [要VCS確認 V-80]) は呼び出し側が組み立てる。
pub fn format_strength(v: SVal, out: &mut String) {
    for b in strength_code(v) {
        out.push(b as char);
    }
}

// ===========================================================================
// 単体テスト (表と定義の一致、内部の不変条件)。規格の期待値のテストは tests/strength_*.rs。
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// `comb_table(k).comb` は `comb(k, ..)` と全件で同じ (§28.12)。
    #[test]
    fn comb_table_matches_comb() {
        for k in WiredKind::ALL {
            let t = comb_table(k);
            for a in SVal::ALL {
                for b in SVal::ALL {
                    assert_eq!(t.comb(a, b), comb(k, a, b));
                }
            }
        }
    }

    #[test]
    fn all_is_120_distinct_valid() {
        let mut seen = [false; 256];
        for v in SVal::ALL {
            assert!(v.lo() <= v.hi() && v.hi() <= 14);
            assert!(!seen[v.to_raw() as usize]);
            seen[v.to_raw() as usize] = true;
            assert_eq!(SVal::ALL[INDEX[v.to_raw() as usize] as usize], v);
        }
        assert_eq!(seen.iter().filter(|&&b| b).count(), 120);
    }

    #[test]
    fn raw_round_trip_and_rejects_invalid() {
        let mut ok = 0;
        for raw in 0..=255u8 {
            if let Some(v) = SVal::from_raw(raw) {
                assert_eq!(v.to_raw(), raw);
                ok += 1;
            }
        }
        assert_eq!(ok, 120);
        assert_eq!(SVal::try_new(3, 2), None);
        assert_eq!(SVal::try_new(0, 15), None);
    }

    #[test]
    #[should_panic(expected = "invalid range")]
    fn new_panics_on_invalid() {
        let _ = SVal::new(5, 4);
    }

    /// §28.12 (plan §3.2): 表は定義 (hull{comb_point}) と全件一致する。
    #[test]
    fn table_matches_definition() {
        for k in WiredKind::ALL {
            for a in SVal::ALL {
                for b in SVal::ALL {
                    assert_eq!(
                        comb(k, a, b),
                        comb_by_definition(k, a, b),
                        "{k:?} {a:?} {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn layout_is_one_byte() {
        assert_eq!(std::mem::size_of::<SVal>(), 1);
        assert_eq!(std::mem::size_of::<Strength>(), 1);
    }
}
