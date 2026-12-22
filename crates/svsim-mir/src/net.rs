//! ネットの表 (plan M2 §4.1〜§4.3、§4.6、§4.7、§4.9〜§4.11。M2-T3a)。
//!
//! 多重ドライバや特殊な種別のネット (のビット範囲・要素) は**解決単位** ([`NetUnit`]) にまとめ、
//! 各ドライバは自分専用の**ドライバの枠** ([`DriverSlot`]。駆動するビットの範囲だけを持つ隠れた信号) に書く。
//! 枠が変わったら runtime が書かれたビットの単位を解き、結果を単位のメンバ (ネットの格納) に書く。
//! 読む側は M1 と同じくネットの格納を 4 値で読む。
//!
//! # インスタンスごとの表と特殊化ごとの表 (R-8)
//! [`NetTable`] は**インスタンスごとの実体**の表だけを持つ: `units` / `members` / `taps` / `slots` /
//! `sig_segs` / `gates` / `gate_pins` / `comps` / `switches` / `comp_nodes` (と、それらから引く感度の表
//! `gate_sens` / `gate_strength_sens` / `comp_sens`)。特殊化で共有する本体の命令から指す表
//! (上書きの位置 [`crate::ir::OverrideSite`]、M2b の disable の領域) はここに置かず、
//! `SpecInfo.overrides` (と M2b の `Body.regions`) に置く。
//!
//! # 粒度 (R-7)
//! 単位はネット (ポートコラプスの後の実体) の**ビット範囲ごと**、unpacked 配列のネットは**要素ごと**
//! (要素の中はさらにビット範囲ごと)。単位で管理しない範囲は M1 と同じくドライバが直接書く。
//! 信号のどのビット範囲が単位で管理されるかは [`SigSeg`] (信号ごとに [`NetSigInfo::segs`] の範囲) で表す。
//!
//! # 単位とメンバ・タップの形 (検証器が確かめる)
//! - メンバ ([`UnitMember`]) は**それぞれが単位の全ビット** `[0, width)` を覆う: 単位のビット `i` は
//!   各メンバの信号 (の要素) のビット `bit_lo + i`。静的な別名 (§4.5 の 2) で別々の信号の一部どうしを
//!   つなぐ場合、mirgen は全メンバが単位の全幅を覆うように単位を分ける。
//! - 枠のビット `b` は対象のビット `slots[k].bit_lo + b` の駆動。タップ ([`UnitTap`]) は枠のビットの範囲を単位の
//!   ビットの範囲に対応させ、そのビットに当たる `(slots[k].target, slots[k].elem)` のメンバが必ずある。runtime は
//!   「枠 → 対象の信号の `sig_segs` → 単位」で書かれたビットの単位を引ける。タップは単位の一部のビットだけでも
//!   よく (ネットの遅延のある単位は、別々のドライバが駆動するビットをまとめる)、残りのビットへの寄与は z。
//! - スイッチ網に入った単位 (`comp: Some(c)`) は、**全ビット**が網 `c` の節点 ([`CompNode`]) になる
//!   (網は連結でなくてよい。単位の一部のビットだけが別の連結成分に属する場合、mirgen はそれらを 1 つの網に
//!   まとめる)。値が確定する電源の単位は網に入れず、スイッチの端子 [`SwitchTerm::Rail`] にする。

use std::ops::Range;

use svsim_common::source::Span;
use svsim_common::{Idx, IndexVec, WordOffset};
use svsim_logic::strength::{DriveStrength, GateFn, Strength, WiredKind};

use crate::ids::{
    CompId, ConstRef, DrivePosId, DriverId, DrvSlotId, GateId, InstId, SignalId, UnitId,
};

// ---------------------------------------------------------------------------------------------
// 信号の側の情報
// ---------------------------------------------------------------------------------------------

/// 信号の書き込みの扱い (plan M2 §4.1。信号ごと = インスタンスごと)。
///
/// M5 の JIT がインラインで書けるのは [`StoreKind::Plain`] の信号だけで、それ以外は runtime の
/// `store` を呼ぶ。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum StoreKind {
    /// 特別な扱いなし (M1 と同じ)。
    #[default]
    Plain,
    /// ドライバの枠 ([`crate::ir::SignalKind::DriverSlot`] の信号)。書いたら runtime が、書いたビットの
    /// 単位を解く (§4.4 の 1)。
    DriverSlot(DrvSlotId),
    /// 単位で管理するビット範囲 ([`NetSigInfo::segs`] が空でない) を持つ信号。単位のビットを書くのは
    /// runtime の解決だけ (本体の `Store` が書くのは、単位で管理しない直接のビットだけ)。
    Unit,
    /// `force`/`assign` の対象 (§5.1)。単位のビット範囲を持ってもよい (`force` の対象のネットは
    /// §4.2 の 6 で単位になる)。runtime は本体の `Store`・NBA の反映・解決の結果の書き込みのたびに
    /// 上書きの状態を確かめる。
    Overridable,
}

/// ネットの種別 (§6.6、§6.7、Table 6-1)。M1 の `SignalKind::Net` の信号の宣言の種別。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum NetKind {
    /// `wire`
    Wire,
    /// `tri`
    Tri,
    /// `wand`
    Wand,
    /// `wor`
    Wor,
    /// `triand`
    Triand,
    /// `trior`
    Trior,
    /// `tri0`
    Tri0,
    /// `tri1`
    Tri1,
    /// `trireg`
    Trireg,
    /// `supply0`
    Supply0,
    /// `supply1`
    Supply1,
    /// `uwire` (§6.6.2 推定)
    Uwire,
}

impl NetKind {
    /// キーワードの綴り。
    pub const fn keyword(self) -> &'static str {
        match self {
            NetKind::Wire => "wire",
            NetKind::Tri => "tri",
            NetKind::Wand => "wand",
            NetKind::Wor => "wor",
            NetKind::Triand => "triand",
            NetKind::Trior => "trior",
            NetKind::Tri0 => "tri0",
            NetKind::Tri1 => "tri1",
            NetKind::Trireg => "trireg",
            NetKind::Supply0 => "supply0",
            NetKind::Supply1 => "supply1",
            NetKind::Uwire => "uwire",
        }
    }
}

/// ネットの信号の情報 (plan M2 §4.1)。M1 の信号は `None` (= 単位で管理する範囲なし)。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct NetSigInfo {
    /// 宣言の種別 (§3.3)。単位の解決の種別は [`NetUnit::kind`] (ネット型の違う接続では構成員の種別から
    /// 決まる。§4.5 の D-3)。
    pub kind: NetKind,
    /// [`NetTable::sig_segs`] の範囲 (単位で管理するビット範囲。無ければ空)。範囲の中は
    /// `(elem, sig_bit_lo)` の昇順で重ならない。
    pub segs: Range<u32>,
}

// ---------------------------------------------------------------------------------------------
// 解決単位
// ---------------------------------------------------------------------------------------------

/// 単位の解決の種別 (§3.3)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ResKind {
    /// `wire`/`tri`/`uwire` (Table 6-2)。
    Wire,
    /// `wand`/`triand` (Table 6-3、§28.12.4)。
    Wand,
    /// `wor`/`trior` (Table 6-4)。
    Wor,
    /// `tri0`: 暗黙のドライバ `Pu0` (§28.15.1 推定、Table 6-5)。
    Tri0,
    /// `tri1`: 暗黙のドライバ `Pu1` (Table 6-6)。
    Tri1,
    /// `trireg` (§6.6.4 推定、§28.15.2 推定。plan M2 §4.7)。`charge` は電荷強度
    /// (`small`/`medium`/`large`。既定は `medium`)。
    Trireg {
        /// 電荷強度。
        charge: Strength,
    },
    /// `supply0`: 暗黙のドライバ `Su0` (§28.15.3 推定)。
    Supply0,
    /// `supply1`: 暗黙のドライバ `Su1`。
    Supply1,
}

impl ResKind {
    /// 組み合わせに使う配線の種類 (§3.2)。
    pub const fn wired(self) -> WiredKind {
        match self {
            ResKind::Wand => WiredKind::Wand,
            ResKind::Wor => WiredKind::Wor,
            _ => WiredKind::Wire,
        }
    }

    /// 表示用の名前。
    pub fn name(self) -> String {
        match self {
            ResKind::Wire => "wire".into(),
            ResKind::Wand => "wand".into(),
            ResKind::Wor => "wor".into(),
            ResKind::Tri0 => "tri0".into(),
            ResKind::Tri1 => "tri1".into(),
            ResKind::Trireg { charge } => format!("trireg({})", charge.abbrev()),
            ResKind::Supply0 => "supply0".into(),
            ResKind::Supply1 => "supply1".into(),
        }
    }
}

/// 単位の解き方 (§3.4)。決めるのは mirgen (M2-T14a)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ResMode {
    /// 4 値のワード並列の解決 (`svsim_logic::ops::resolve`)。全ドライバの駆動強度が同じ `(s, s)` で、
    /// 曖昧な出力 (bufif・MOS) のドライバ・スイッチ網・`supply*`・`trireg` を含まないとき。検証器は、全タップの
    /// 枠が [`SlotFormat::Value4`] で駆動強度が `(s, s)` であることを確かめる。
    ///
    /// 単位のビットの強度 (`strength_of`、MOS の入力、`%v`) は「4 値 + `s`」(`from_logic(v, (s, s))`)。
    /// `tri0`/`tri1` で z が 0/1 になったビットは `Pu0`/`Pu1`。`trireg` は駆動の `St1` と保持の `Me1` を
    /// 区別するため常に [`ResMode::Strength`] (plan §4.7、v1.3)。
    /// `tri0`/`tri1` は `s >= strong` のときだけ (検証器が確かめる)。
    ///
    /// 0 でないネットの遅延 ([`NetUnit::delay`]) がある単位では、`tri0`/`tri1` と、
    /// [`StoreKind::Overridable`] のメンバがあるもの (`force`/`release` の対象) には使えない (v1.6。検証器が
    /// 確かめる): 強度と `release` の後の値をドライバの枠から求め直すと、まだ反映されていない値が見えてしまう。
    Res4 {
        /// 全ドライバの共通の強度。
        s: Strength,
    },
    /// 強度付きの解決 (`svsim_logic::strength::resolve_strength`)。`supply*` と `trireg` は常にこれ。単位ごとに強度の面
    /// ([`NetUnit::strength_off`]) を持つ。
    Strength,
}

/// 解決単位 (plan M2 §4.1)。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct NetUnit {
    /// 解決の種別。
    pub kind: ResKind,
    /// 解き方。
    pub mode: ResMode,
    /// 単位のビット数 (1 以上。配列のネットなら要素の幅以下)。
    pub width: u32,
    /// [`NetTable::members`] の範囲 (1 個以上)。各メンバが単位の全ビットを覆う (モジュールの doc)。
    pub members: Range<u32>,
    /// [`NetTable::taps`] の範囲 (寄与するドライバの枠。`(slot, slot_bit_lo, unit_bit_lo)` の昇順)。空でもよい
    /// (`tri0`/`supply*` の暗黙のドライバだけ、または未駆動の `inout` の別名)。
    pub taps: Range<u32>,
    /// [`ResMode::Strength`] の強度の面 (アリーナ、1 ビット 1 バイトの `SVal` を 1 ワードに 8 個。
    /// `width.div_ceil(8)` ワード)。`Strength` なら必ず `Some`、`Res4` なら `None`。
    pub strength_off: Option<WordOffset>,
    /// ネットの遅延 (§4.11、刻み)。
    pub delay: Option<DelaySpec>,
    /// `trireg` の減衰時間 (刻み。§4.7)。`Trireg` の単位だけ。
    pub decay: Option<u64>,
    /// スイッチ網に入っていれば、その網 (§4.9)。`Strength` の単位だけ。
    pub comp: Option<CompId>,
    /// 位置 (ネットの宣言)。
    pub span: Span,
}

/// 単位のメンバ: 単位のビット `[0, width)` = 信号 `sig` (の要素 `elem`) のビット
/// `[bit_lo, bit_lo + width)`。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct UnitMember {
    /// 信号 (ネットの格納)。
    pub sig: SignalId,
    /// unpacked 配列のネットなら要素の通し番号 ([`crate::layout::ArrayLayout::elem_offset_linear`])。
    pub elem: Option<u64>,
    /// 先頭のビット。
    pub bit_lo: u32,
}

/// 単位に寄与するドライバの枠: 枠のビット `[slot_bit_lo, slot_bit_lo + width)` が単位のビット
/// `[unit_bit_lo, unit_bit_lo + width)` に寄与する。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct UnitTap {
    /// 枠。
    pub slot: DrvSlotId,
    /// 枠の中の先頭のビット。
    pub slot_bit_lo: u32,
    /// 単位の中の先頭のビット。
    pub unit_bit_lo: u32,
    /// ビット数 (1 以上)。
    pub width: u32,
}

impl UnitTap {
    /// 単位のビット `[lo, lo + n)` のうち、このタップが寄与する部分: (範囲の先頭からのずれ, 枠の先頭のビット,
    /// ビット数)。重ならなければ `None`。
    #[inline]
    pub fn overlap(&self, lo: u32, n: u32) -> Option<(u32, u32, u32)> {
        let s = lo.max(self.unit_bit_lo);
        let e = (lo + n).min(self.unit_bit_lo + self.width);
        (s < e).then(|| (s - lo, self.slot_bit_lo + (s - self.unit_bit_lo), e - s))
    }
}

/// 信号のビット範囲 → 単位 (R-7 (c))。信号のビット `[sig_bit_lo, sig_bit_lo + width)` (要素 `elem`) が
/// 単位のビット `[unit_bit_lo, unit_bit_lo + width)`。単位で管理する範囲だけを持つ。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SigSeg {
    /// 単位。
    pub unit: UnitId,
    /// unpacked 配列のネットなら要素の通し番号。
    pub elem: Option<u64>,
    /// 信号の中の先頭のビット。
    pub sig_bit_lo: u32,
    /// 単位の中の先頭のビット。
    pub unit_bit_lo: u32,
    /// 幅 (1 以上)。
    pub width: u32,
}

// ---------------------------------------------------------------------------------------------
// ドライバの枠
// ---------------------------------------------------------------------------------------------

/// ドライバの枠の値の形 (plan M2 §4.1)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SlotFormat {
    /// 4 値 + 静的な強度 ([`DriverSlot::strength`])。強度付きの値は `from_logic(v, strength)`。
    /// 連続代入・ポート接続・n 入力ゲートと buf/not の出力 (これらは `Strength` の枠に書けない。
    /// 本体の `Store` は 4 値しか書かず、解決は強度の面だけを読むため。検証器が確かめる)。
    Value4,
    /// 1 ビット 1 バイトの `SVal` ([`DriverSlot::strength_off`] の面)。曖昧な値を出すゲート
    /// (bufif/notif/MOS/cmos) と pull (§4.6)。枠の信号 ([`DriverSlot::sig`]) の 4 値の面には `to_logic` の
    /// 値を置く (表示・デバッグ用。解決は強度の面だけを読む)。
    Strength,
}

/// ドライバの枠 (plan M2 §4.1、M2-T14a-slot)。**ドライバが駆動するビットの範囲だけ**を持つ: 枠のビット
/// `[0, 枠の幅)` が、対象 (配列のネットなら要素 1 個) のビット `[bit_lo, bit_lo + 枠の幅)`。ネットの全幅にすると、
/// 1 本のバスを N 個のドライバが分けて駆動する設計のメモリが O(N²) になる。
///
/// ドライバ 1 個 = 左辺値の葉 1 個 (§10.3.2 の定数の選択) かゲートの出力の端子 1 個なので、範囲は必ず 1 つに
/// つながっている (連結の左辺は葉ごとに別のドライバ)。初期値は X (プロセス・ゲートのドライバ) か定数 (§4.12)。
///
/// 検証器が確かめること: どの枠も 1 つ以上の単位のタップになり、書かれるビットはタップで覆われる。枠の同じ
/// ビットの書き手 (駆動の位置のプロセスの実体・ゲートの出力の端子) は 1 つ以下、定数の枠では 0。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct DriverSlot {
    /// 格納 ([`crate::ir::SignalKind::DriverSlot`] の信号。駆動するビット数の幅の整数、配列でない。
    /// `store` は `StoreKind::DriverSlot(この番号)`)。
    pub sig: SignalId,
    /// 駆動するネット。
    pub target: SignalId,
    /// 配列のネットなら、駆動する要素の通し番号 (R-7)。
    pub elem: Option<u64>,
    /// 枠のビット 0 に当たる、対象 (の要素) のビット。
    pub bit_lo: u32,
    /// 値の形。
    pub format: SlotFormat,
    /// 駆動強度 (`Value4` の静的な強度。`Strength` の枠では由来の記録だが、
    /// ゲートが書く枠なら [`GateInfo::strength`] と一致すること)。`(highz0, highz1)` は不正。
    pub strength: DriveStrength,
    /// [`SlotFormat::Strength`] の強度の面 (アリーナ、1 ビット 1 バイト、枠の幅の `div_ceil(8)` ワード)。
    /// `Strength` なら必ず `Some`、`Value4` なら `None`。
    ///
    /// plan M2 §4.1 の `DriverSlot` に無い欄 (M2-T3a で追加): bufif の制御 x の出力 `StL` 等は
    /// 「4 値 + 静的な強度」で表せないため。
    pub strength_off: Option<WordOffset>,
    /// 由来 (M4 の `why` 用)。
    pub driver: Option<DriverId>,
    /// 定数のドライバ (`pullup`/`pulldown`、§4.6) の値 (枠の信号と同じ型)。強度付きの値は
    /// `from_logic(定数, strength)`。
    pub constant: Option<ConstRef>,
}

// ---------------------------------------------------------------------------------------------
// ゲート
// ---------------------------------------------------------------------------------------------

/// ゲートの種類 (§28.4〜§28.7、§28.9)。`pullup`/`pulldown` は定数のドライバ (§4.6)、`tran` 系は網の辺
/// (§4.9) なので、ここには無い。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum GateKind {
    /// n 入力ゲート (`and`/`nand`/`or`/`nor`/`xor`/`xnor`。§28.4)。出力 1 個、入力 1 個以上。
    Nary(GateFn),
    /// `buf`/`not` (`inv`。§28.5)。出力 1 個以上、入力 1 個。
    Buf {
        /// `not` なら真。
        inv: bool,
    },
    /// `bufif0/1`/`notif0/1` (§28.6)。出力 1 個、入力 2 個 (データ、制御)。
    Bufif {
        /// `notif` なら真。
        inv: bool,
        /// 制御が 1 で有効 (`bufif1`/`notif1`) なら真。
        ctl_high: bool,
    },
    /// `nmos`/`pmos`/`rnmos`/`rpmos` (§28.7)。出力 1 個、入力 2 個 (データ、制御)。データは強度付きで読む。
    Mos {
        /// `nmos`/`rnmos` なら真。
        ctl_high: bool,
        /// `r` 付きなら真 (§28.14)。
        resistive: bool,
    },
    /// `cmos`/`rcmos` (§28.9)。出力 1 個、入力 3 個 (データ、n 制御、p 制御)。データは強度付きで読む。
    Cmos {
        /// `rcmos` なら真。
        resistive: bool,
    },
}

impl GateKind {
    /// 出力が z/L/H になりうる (曖昧な値を出す) ゲートか (bufif/notif/MOS/cmos)。出力は
    /// [`SlotFormat::Strength`] の枠に書く (§4.2 の 3、§4.10)。
    pub const fn ambiguous_output(self) -> bool {
        matches!(
            self,
            GateKind::Bufif { .. } | GateKind::Mos { .. } | GateKind::Cmos { .. }
        )
    }

    /// 入力のうち強度付きで読むものの番号 (入力の中の番号。MOS/cmos のデータ = 0)。
    pub const fn strength_input(self) -> Option<usize> {
        match self {
            GateKind::Mos { .. } | GateKind::Cmos { .. } => Some(0),
            _ => None,
        }
    }

    /// 表示用の名前 (キーワード)。
    pub fn name(self) -> &'static str {
        match self {
            GateKind::Nary(f) => match f {
                GateFn::And => "and",
                GateFn::Nand => "nand",
                GateFn::Or => "or",
                GateFn::Nor => "nor",
                GateFn::Xor => "xor",
                GateFn::Xnor => "xnor",
            },
            GateKind::Buf { inv: false } => "buf",
            GateKind::Buf { inv: true } => "not",
            GateKind::Bufif {
                inv: false,
                ctl_high: true,
            } => "bufif1",
            GateKind::Bufif {
                inv: false,
                ctl_high: false,
            } => "bufif0",
            GateKind::Bufif {
                inv: true,
                ctl_high: true,
            } => "notif1",
            GateKind::Bufif {
                inv: true,
                ctl_high: false,
            } => "notif0",
            GateKind::Mos {
                ctl_high: true,
                resistive: false,
            } => "nmos",
            GateKind::Mos {
                ctl_high: false,
                resistive: false,
            } => "pmos",
            GateKind::Mos {
                ctl_high: true,
                resistive: true,
            } => "rnmos",
            GateKind::Mos {
                ctl_high: false,
                resistive: true,
            } => "rpmos",
            GateKind::Cmos { resistive: false } => "cmos",
            GateKind::Cmos { resistive: true } => "rcmos",
        }
    }
}

/// ゲートの実体 (インスタンスごと。MIR の本体を作らない。plan M2 §4.10)。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct GateInfo {
    /// 種類。
    pub kind: GateKind,
    /// [`NetTable::gate_pins`] の範囲 (出力 → 入力の順。出力は先頭に 1 個以上)。
    pub pins: Range<u32>,
    /// 駆動強度 (§28.3.2 推定。既定 `(strong0, strong1)`)。
    pub strength: DriveStrength,
    /// 遅延 (§28.16、刻み。定数だけ)。
    pub delay: Option<DelaySpec>,
    /// ゲートを宣言したインスタンス。
    pub inst: InstId,
    /// 位置。
    pub span: Span,
}

/// ゲートの端子 1 個 (スカラのネットかネットのビット 1 個)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct GatePin {
    /// 信号 (入力が式のときは mirgen が作る隠れたネット `SignalKind::Hidden`)。
    pub sig: SignalId,
    /// 配列のネットなら要素の通し番号。
    pub elem: Option<u64>,
    /// ビット。
    pub bit: u32,
    /// 出力の端子なら書き込み先 (入力は `None`)。
    pub out: Option<GateOut>,
    /// 強度付きで読む入力 (MOS/cmos のデータ入力。R-2)。強度の面だけの変化でもゲートを起こす
    /// ([`NetTable::gate_strength_sens`])。
    pub reads_strength: bool,
}

/// ゲートの出力の書き込み先。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum GateOut {
    /// ネットに直接書く (§4.2 を満たさない出力。n 入力ゲートと buf/not だけ)。
    Direct,
    /// ドライバの枠に書く。
    Slot(DrvSlotId),
}

// ---------------------------------------------------------------------------------------------
// スイッチ網
// ---------------------------------------------------------------------------------------------

/// スイッチの種類 (§28.8)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SwitchKind {
    /// `tran`/`rtran` (常にオン)。
    Tran {
        /// `rtran` なら真 (§28.14)。
        resistive: bool,
    },
    /// `tranif0/1`/`rtranif0/1`。
    Tranif {
        /// 制御が 1 でオン (`tranif1`) なら真。
        ctl_high: bool,
        /// `r` 付きなら真。
        resistive: bool,
    },
}

impl SwitchKind {
    /// 表示用の名前 (キーワード)。
    pub const fn name(self) -> &'static str {
        match self {
            SwitchKind::Tran { resistive: false } => "tran",
            SwitchKind::Tran { resistive: true } => "rtran",
            SwitchKind::Tranif {
                ctl_high: true,
                resistive: false,
            } => "tranif1",
            SwitchKind::Tranif {
                ctl_high: false,
                resistive: false,
            } => "tranif0",
            SwitchKind::Tranif {
                ctl_high: true,
                resistive: true,
            } => "rtranif1",
            SwitchKind::Tranif {
                ctl_high: false,
                resistive: true,
            } => "rtranif0",
        }
    }
}

/// スイッチ網 (辺でつながった節点の集まり。plan M2 §4.9)。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Component {
    /// [`NetTable::comp_nodes`] の範囲 (`(unit, bit)` の昇順、重複なし)。
    pub nodes: Range<u32>,
    /// [`NetTable::switches`] の範囲。
    pub switches: Range<u32>,
}

/// 網の節点 = 単位のビット。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct CompNode {
    /// 単位 (`ResMode::Strength`、`comp` がこの網)。
    pub unit: UnitId,
    /// 単位の中のビット。
    pub bit: u32,
}

/// スイッチの制御の入力 (信号のビット 1 個)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SwitchCtl {
    /// 信号。
    pub sig: SignalId,
    /// 配列のネットなら要素の通し番号。
    pub elem: Option<u64>,
    /// ビット。
    pub bit: u32,
}

/// スイッチの端子 (plan M2 §4.9.4)。
///
/// 値が `Su0`/`Su1` に**確定する**電源は節点にせず [`SwitchTerm::Rail`] にする (電源を共有するだけの回路が 1 つの
/// 網にならないように)。スイッチを通った値は強さ 6 以下 (§28.13) なので、電源の値は網の側から変わらず、
/// ふつうの節点として解いたのと同じ値になる。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SwitchTerm {
    /// 網の中の節点の番号 (`Component.nodes.start` からの相対)。
    Node(u32),
    /// 網の外の電源。値は常に、`supply0` の単位なら `Su0`、`supply1` の単位なら `Su1`。
    ///
    /// 検証器が確かめる条件: 単位の種別が `Supply0`/`Supply1`、`comp: None`、反対の側を supply の強さで駆動しうる
    /// 枠のタップが無い (あれば `SuX` になりうる)、メンバの信号が [`StoreKind::Overridable`] でない (`force` の対象で
    /// ない)。満たさない電源はふつうの節点にする。
    Rail {
        /// 電源の単位。
        unit: UnitId,
        /// **単位の**ビット (配列・別名でも信号のビットではない)。
        bit: u32,
    },
}

/// スイッチ 1 個 (網の辺。スカラの端子 2 つ)。少なくとも片方の端子は [`SwitchTerm::Node`] (両端とも電源の
/// スイッチは何も変えないので、mirgen は表に入れない)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SwitchInfo {
    /// 種類。
    pub kind: SwitchKind,
    /// 端子 a。
    pub a: SwitchTerm,
    /// 端子 b (`a == b` の自己ループも可)。
    pub b: SwitchTerm,
    /// 制御 (`Tranif` だけ `Some`)。
    pub ctl: Option<SwitchCtl>,
    /// スイッチを宣言したインスタンス。
    pub inst: InstId,
    /// 位置。
    pub span: Span,
}

// ---------------------------------------------------------------------------------------------
// 遅延
// ---------------------------------------------------------------------------------------------

/// 遅延 `#d`、`#(rise, fall)`、`#(rise, fall, turnoff)` (§28.16、§10.3.3 推定。plan M2 §4.11)。
/// 値は刻み (全体の精度) に変換済みで、min:typ:max は選択済み (§11.11)。
///
/// `#d` は `rise = fall = d`、`turnoff = None`。どの値を使うかは runtime の
/// `select_delay_scalar` (Table 28-9) / `select_delay_vector` (§10.3.3) が決める (M2-T10)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DelaySpec {
    /// 1 への遷移。
    pub rise: u64,
    /// 0 への遷移。
    pub fall: u64,
    /// z への遷移 (無ければ `min(rise, fall)`)。
    pub turnoff: Option<u64>,
}

impl DelaySpec {
    /// `#d` (全遷移で同じ遅延)。
    pub const fn uniform(d: u64) -> DelaySpec {
        DelaySpec {
            rise: d,
            fall: d,
            turnoff: None,
        }
    }

    /// 全部の値が 0 (遅延なしと同じ。m-9 (a))。
    pub const fn is_zero(&self) -> bool {
        self.rise == 0 && self.fall == 0 && matches!(self.turnoff, None | Some(0))
    }
}

// ---------------------------------------------------------------------------------------------
// 感度の表
// ---------------------------------------------------------------------------------------------

/// 信号のビット → それを読む `V` (ゲートか網) の表 (CSR 形式。M2-T11c)。
///
/// ゲートの端子とスイッチの制御はどれも 1 ビットなので、信号ごとに「読むビットの位置」と `V` の組を
/// `(位置, V)` の昇順 (重複なし) に並べて持ち、変化したビットの範囲に当たる組だけを二分探索で引く
/// (信号単位で引くと、ベクタの 1 ビットの変化が、全ビットの読み手を起こす)。
///
/// 位置は [`sens_pos`]。空の表は `starts` も空でよい (どの信号も空の列)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BitSensTable<V> {
    /// `starts[s]..starts[s+1]` が信号 `s` の範囲 (長さ = 信号の数 + 1、または空)。
    pub starts: Vec<u32>,
    /// 読むビットの位置。
    pub at: Vec<u64>,
    /// 読み手 (`at` と同じ長さ)。
    pub items: Vec<V>,
}

impl<V> Default for BitSensTable<V> {
    fn default() -> Self {
        BitSensTable {
            starts: Vec::new(),
            at: Vec::new(),
            items: Vec::new(),
        }
    }
}

impl<V: Copy + Ord> BitSensTable<V> {
    /// `(信号, 位置, 読み手)` の組から作る (並べ替えて重複を除く)。`n_sigs` は全信号の数。
    ///
    /// # Panics
    /// 組の信号が `n_sigs` 以上のとき。
    pub fn from_entries(n_sigs: usize, mut v: Vec<(SignalId, u64, V)>) -> Self {
        v.sort_unstable();
        v.dedup();
        let mut starts = vec![0u32; n_sigs + 1];
        for e in &v {
            starts[e.0.index() + 1] += 1;
        }
        for i in 0..n_sigs {
            starts[i + 1] += starts[i];
        }
        BitSensTable {
            starts,
            at: v.iter().map(|e| e.1).collect(),
            items: v.iter().map(|e| e.2).collect(),
        }
    }

    /// 信号 `s` の列。表に無ければ空。
    pub fn get(&self, s: SignalId) -> BitSens<'_, V> {
        let i = s.index();
        let r = match (self.starts.get(i), self.starts.get(i + 1)) {
            (Some(&a), Some(&b)) => a as usize..b as usize,
            _ => 0..0,
        };
        BitSens {
            at: self.at.get(r.clone()).unwrap_or(&[]),
            items: self.items.get(r).unwrap_or(&[]),
        }
    }

    /// 組が 1 つも無いか。
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// 信号の要素 `elem` (配列でなければ `None`) のビット `bit` の、[`BitSensTable`] の中の位置: `要素 << 32 | ビット`。
/// 要素の数は 2^32 未満 (アリーナのアドレスが 32 ビットのため)。同じ要素の隣のビットは隣の位置になる。
pub const fn sens_pos(elem: Option<u64>, bit: u32) -> u64 {
    match elem {
        Some(e) => e << 32 | bit as u64,
        None => bit as u64,
    }
}

/// [`BitSensTable`] の信号 1 個の列 (`(at, items)` の昇順。2 つの長さは同じ)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BitSens<'a, V> {
    /// 読むビットの位置。
    pub at: &'a [u64],
    /// 読み手。
    pub items: &'a [V],
}

impl<'a, V> BitSens<'a, V> {
    /// 組が無いか。
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// 位置 `[lo, hi)` の組 (二分探索)。1 ビットなら読み手の昇順。
    pub fn overlapping(&self, lo: u64, hi: u64) -> BitSens<'a, V> {
        let a = self.at.partition_point(|&p| p < lo);
        let n = self.at[a..].partition_point(|&p| p < hi);
        BitSens {
            at: &self.at[a..a + n],
            items: &self.items[a..a + n],
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 表
// ---------------------------------------------------------------------------------------------

/// 駆動の位置のビットの表 (局所番号の規則 (5)、[`crate::ir::Inst::DrivePart`]。M2-T14a-slot):
/// (インスタンス, [`DrivePosId`]) → 書き込み先の実体の先頭のビット。
///
/// 普通の読み書きが引く `SlotEntry` に入れず別の表にする: 要るのは部分選択の連続の駆動だけで、`SlotEntry` に
/// 足すと全部の信号の表が 1.5 倍になる。実測でも、欄を足して通常の経路で読むと `counter_1m` の命令数が
/// 0.8% 増えた (別の表では 0.06%)。どのインスタンスでも直接で同じ位置の駆動は、ここに入れずに
/// `Store` の定数の選択で書く (M1 の設計では空)。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct DriveTable {
    /// `starts[i]..starts[i + 1]` がインスタンス `i` の範囲 (長さ = インスタンスの数 + 1、または空)。
    pub starts: Vec<u32>,
    /// 先頭のビット。
    pub bit_lo: Vec<u32>,
}

impl DriveTable {
    /// インスタンス `inst` の列 ([`DrivePosId`] の順)。無ければ空。
    pub fn of(&self, inst: InstId) -> &[u32] {
        let i = inst.index();
        match (self.starts.get(i), self.starts.get(i + 1)) {
            (Some(&a), Some(&b)) => self.bit_lo.get(a as usize..b as usize).unwrap_or(&[]),
            _ => &[],
        }
    }

    /// 先頭のビット。
    ///
    /// # Panics
    /// 範囲外のとき (検証器を通った MIR では起きない)。
    #[inline]
    pub fn get(&self, inst: InstId, pos: DrivePosId) -> u32 {
        self.bit_lo[self.starts[inst.index()] as usize + pos.index()]
    }

    /// 次のインスタンスの列を足す (インスタンスの順に、全インスタンスで 1 回ずつ呼ぶ)。
    pub fn push_inst(&mut self, bits: impl IntoIterator<Item = u32>) {
        if self.starts.is_empty() {
            self.starts.push(0);
        }
        self.bit_lo.extend(bits);
        self.starts.push(self.bit_lo.len() as u32);
    }

    /// 1 つも無いか。
    pub fn is_empty(&self) -> bool {
        self.bit_lo.is_empty()
    }
}

/// ネットの表 (plan M2 §4.1)。
///
/// **インスタンスごとの実体の表は `units` / `members` / `taps` / `slots` / `sig_segs` / `gates` /
/// `gate_pins` / `comps` / `switches` / `comp_nodes` / `drives` だけ** (と、それらから引く感度の表 `gate_sens` /
/// `gate_strength_sens` / `comp_sens`) (R-8)。特殊化で共有する本体の命令から指す表 (上書きの位置
/// `SpecInfo.overrides`、M2b の disable の領域 `Body.regions`) はここに置かない。
///
/// 単位の無い設計 (M1 の設計すべて) では全部空。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct NetTable {
    /// 解決単位。
    pub units: IndexVec<UnitId, NetUnit>,
    /// メンバ ([`NetUnit::members`] が範囲を指す)。
    pub members: Vec<UnitMember>,
    /// タップ ([`NetUnit::taps`] が範囲を指す)。
    pub taps: Vec<UnitTap>,
    /// ドライバの枠。
    pub slots: IndexVec<DrvSlotId, DriverSlot>,
    /// 信号 → (単位, ビット範囲・要素) ([`NetSigInfo::segs`] が範囲を指す)。単位で管理する範囲だけ。
    pub sig_segs: Vec<SigSeg>,
    /// ゲート。
    pub gates: IndexVec<GateId, GateInfo>,
    /// ゲートの端子 ([`GateInfo::pins`] が範囲を指す)。
    pub gate_pins: Vec<GatePin>,
    /// 入力の信号のビット → ゲート。入力の端子から作る。
    pub gate_sens: BitSensTable<GateId>,
    /// 強度を読む入力 (MOS/cmos のデータ。`reads_strength`) の信号のビット → ゲート (R-2)。
    pub gate_strength_sens: BitSensTable<GateId>,
    /// スイッチ網。
    pub comps: IndexVec<CompId, Component>,
    /// スイッチ ([`Component::switches`] が範囲を指す)。
    pub switches: Vec<SwitchInfo>,
    /// 網の節点 ([`Component::nodes`] が範囲を指す)。
    pub comp_nodes: Vec<CompNode>,
    /// スイッチの制御の信号のビット → 網。
    pub comp_sens: BitSensTable<CompId>,
    /// 駆動の位置のビット (部分選択の連続の駆動)。
    pub drives: DriveTable,
}

impl NetTable {
    /// 単位もゲートも網も無いか (M1 の設計)。
    pub fn is_empty(&self) -> bool {
        self.units.is_empty()
            && self.slots.is_empty()
            && self.sig_segs.is_empty()
            && self.gates.is_empty()
            && self.comps.is_empty()
            && self.members.is_empty()
            && self.taps.is_empty()
            && self.gate_pins.is_empty()
            && self.switches.is_empty()
            && self.comp_nodes.is_empty()
            && self.gate_sens.is_empty()
            && self.gate_strength_sens.is_empty()
            && self.comp_sens.is_empty()
            && self.drives.is_empty()
    }

    /// 単位のメンバ。
    ///
    /// # Panics
    /// 範囲外のとき (検証器を通った MIR では起きない)。
    pub fn unit_members(&self, u: UnitId) -> &[UnitMember] {
        let r = &self.units[u].members;
        &self.members[r.start as usize..r.end as usize]
    }

    /// 単位のタップ。
    ///
    /// # Panics
    /// 範囲外のとき。
    pub fn unit_taps(&self, u: UnitId) -> &[UnitTap] {
        let r = &self.units[u].taps;
        &self.taps[r.start as usize..r.end as usize]
    }

    /// ゲートの端子 (出力 → 入力の順)。
    ///
    /// # Panics
    /// 範囲外のとき。
    pub fn pins(&self, g: GateId) -> &[GatePin] {
        let r = &self.gates[g].pins;
        &self.gate_pins[r.start as usize..r.end as usize]
    }

    /// 網の節点。
    ///
    /// # Panics
    /// 範囲外のとき。
    pub fn comp_nodes_of(&self, c: CompId) -> &[CompNode] {
        let r = &self.comps[c].nodes;
        &self.comp_nodes[r.start as usize..r.end as usize]
    }

    /// 網のスイッチ。
    ///
    /// # Panics
    /// 範囲外のとき。
    pub fn comp_switches(&self, c: CompId) -> &[SwitchInfo] {
        let r = &self.comps[c].switches;
        &self.switches[r.start as usize..r.end as usize]
    }

    /// 信号の単位で管理する範囲 (`net.segs`)。範囲外なら空。
    pub fn segs_of(&self, segs: &Range<u32>) -> &[SigSeg] {
        self.sig_segs
            .get(segs.start as usize..segs.end as usize)
            .unwrap_or(&[])
    }
}

/// 信号の範囲の列 `segs` (`(elem, sig_bit_lo)` の昇順で重ならない。[`NetSigInfo::segs`]) のうち、要素 `elem` の
/// ビット `[lo, hi)` と重なる部分 (二分探索)。`lo >= hi` なら空。
pub fn overlapping_segs(segs: &[SigSeg], elem: Option<u64>, lo: u32, hi: u32) -> &[SigSeg] {
    if lo >= hi {
        return &[];
    }
    // 重ならない昇順の列なので、終わりのビットも `(elem, 終わり)` の昇順。
    let end = |g: &SigSeg| u64::from(g.sig_bit_lo) + u64::from(g.width);
    let a = segs.partition_point(|g| (g.elem, end(g)) <= (elem, u64::from(lo)));
    let rest = &segs[a..];
    let n = rest.partition_point(|g| (g.elem, g.sig_bit_lo) < (elem, hi));
    &rest[..n]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_sens_table() {
        let (s, g) = (SignalId::new, GateId::new);
        let v = vec![
            (s(2), 5, g(0)),
            (s(0), 70, g(1)),
            (s(0), 3, g(2)),
            (s(0), 3, g(0)),
            (s(0), 3, g(2)),
        ];
        let t = BitSensTable::from_entries(4, v);
        assert_eq!(t.starts, [0, 3, 3, 4, 4]);
        let l = t.get(s(0));
        assert_eq!((l.at, l.items), (&[3, 3, 70][..], &[g(0), g(2), g(1)][..]));
        let f = |lo, hi| l.overlapping(lo, hi).items;
        assert_eq!(f(3, 4), &[g(0), g(2)]);
        assert_eq!(f(4, 71), &[g(1)]);
        assert_eq!((f(4, 70).len(), f(0, 3).len(), f(71, 99).len()), (0, 0, 0));
        assert_eq!(f(0, u64::MAX), l.items);
        assert!(t.get(s(1)).is_empty() && t.get(s(3)).is_empty() && t.get(s(9)).is_empty());
        let e: BitSensTable<GateId> = BitSensTable::default();
        assert!(e.is_empty() && e.get(s(0)).is_empty());
    }

    #[test]
    fn tap_overlap_and_drive_table() {
        let t = UnitTap {
            slot: DrvSlotId::new(0),
            slot_bit_lo: 2,
            unit_bit_lo: 8,
            width: 4,
        };
        assert_eq!(t.overlap(0, 64), Some((8, 2, 4)));
        assert_eq!(t.overlap(9, 2), Some((0, 3, 2)));
        assert_eq!(t.overlap(11, 9), Some((0, 5, 1)));
        assert_eq!((t.overlap(0, 8), t.overlap(12, 4)), (None, None));
        let d = DriveTable {
            starts: vec![0, 0, 2],
            bit_lo: vec![4, 0],
        };
        assert!(d.of(InstId::new(0)).is_empty() && d.of(InstId::new(7)).is_empty());
        assert_eq!(d.of(InstId::new(1)), &[4, 0]);
        assert_eq!(d.get(InstId::new(1), DrivePosId::new(0)), 4);
        assert!(DriveTable::default().is_empty());
    }

    #[test]
    fn overlapping_segs_binary_search() {
        let g = |elem, sig_bit_lo, width| SigSeg {
            unit: UnitId::new(0),
            elem,
            sig_bit_lo,
            unit_bit_lo: 0,
            width,
        };
        let v = [g(None, 2, 2), g(None, 4, 1), g(None, 8, 4)];
        let f = |lo, hi| overlapping_segs(&v, None, lo, hi).len();
        assert_eq!((f(0, 2), f(0, 3), f(3, 5), f(5, 8)), (0, 1, 2, 0));
        assert_eq!((f(0, 32), f(12, 32), f(9, 9), f(9, 10)), (3, 0, 0, 1));
        let v = [g(Some(1), 0, 4), g(Some(3), 0, 4)];
        assert_eq!(overlapping_segs(&v, Some(1), 3, 9), &v[..1]);
        assert!(overlapping_segs(&v, Some(2), 0, 4).is_empty());
        assert_eq!(overlapping_segs(&v, Some(3), 0, 1), &v[1..]);
    }

    #[test]
    fn res_kind_and_gate_kind_helpers() {
        assert_eq!(ResKind::Wand.wired(), WiredKind::Wand);
        assert_eq!(ResKind::Tri1.wired(), WiredKind::Wire);
        assert_eq!(
            ResKind::Trireg {
                charge: Strength::Medium
            }
            .name(),
            "trireg(Me)"
        );
        assert!(
            GateKind::Bufif {
                inv: false,
                ctl_high: true
            }
            .ambiguous_output()
        );
        assert!(!GateKind::Nary(GateFn::And).ambiguous_output());
        assert_eq!(GateKind::Cmos { resistive: true }.strength_input(), Some(0));
        assert_eq!(GateKind::Buf { inv: true }.name(), "not");
        assert_eq!(
            SwitchKind::Tranif {
                ctl_high: false,
                resistive: true
            }
            .name(),
            "rtranif0"
        );
        assert!(DelaySpec::uniform(0).is_zero());
        assert!(!DelaySpec::uniform(3).is_zero());
        assert!(NetTable::default().is_empty());
    }
}
