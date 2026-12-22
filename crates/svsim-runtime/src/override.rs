//! 上書き (`force`/`release`、手続きの `assign`/`deassign`。IEEE 1800-2023 §10.6 (記憶)、
//! `docs/milestones/M2/plan.md` §5.1)。
//!
//! **M2-T10 は入口のシグネチャだけを確定させた。中身は M2-T12 が書く** (plan M2 §13.2)。
//!
//! # 呼ばれる場所
//! | 入口 | 呼ぶ側 |
//! |---|---|
//! | `force`/`release`/`proc_assign`/`deassign`/`override_write` | `RtCtx` の同名のメソッド (interp の命令) |
//! | `store` | `StoreKind::Overridable` の信号への全部の書き込み: `RtCtx::store` (手続きの代入・NBA の反映・直接の連続代入) と、ネットの解決の結果の書き込み (`net::resolve` の commit) |
//! | `strength_at` | `RtCtx::strength_of` (`Overridable` の信号だけ) |
//!
//! # T12 への申し送り
//! - `store` は、上書き中のビットを除いて `RtCtx::write_signal` で書く (`write_signal` は `StoreKind` を
//!   見ずに書き、変化の検出・VCD の記録・読み手の起動をする)。上書きの値そのものも `write_signal` で書く。
//! - ネットの `release` は `crate::net::resolve::refresh_signal_range` で、解除したビットの単位の値を
//!   ネットの格納に書き直す (強度の面を持つ単位はその面から、`Res4` の単位はドライバの枠から)。強度の面と
//!   遅延の予約 (`PendingKey::Unit`) は上書きの間もドライバの解決の値のまま進む。
//! - 追従のスレッドは `crate::thread::spawn_detached` / `crate::thread::kill_thread` で起動・終了する。

use std::collections::BTreeMap;

use svsim_logic::strength::SVal;
use svsim_mir::{InstId, OverrideSiteId, SignalId};

use crate::ctx::{ResolvedPlace, RtCtx, RuntimeError, ValueRef};
use crate::net::not_implemented;

/// 信号 1 個の上書きの状態 (ビットごとの持ち主 `(InstId, OverrideSiteId)` と種類、追従のスレッド。R-8)。
/// 欄は M2-T12 が足す。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct OverrideState {}

/// 上書きの表 (`SchedState` の一部。plan M2 §5.1)。`BTreeMap` なので反復順は決定的。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct OverrideTable {
    states: BTreeMap<SignalId, OverrideState>,
}

impl OverrideTable {
    /// 上書き中の信号が無いか。
    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    /// 内容ハッシュ (`SchedState::content_hash`、m-17) に入れるワード列を `out` に足す。
    /// M2-T12 は `OverrideState` の欄もここで足す。
    pub(crate) fn digest(&self, out: &mut Vec<u64>) {
        for s in self.states.keys() {
            out.push(u64::from(s.as_u32()));
        }
    }
}

/// `force` (§10.6.2): `inst` の位置 `site` の対象を `src` で上書きする。
pub(crate) fn force(
    _cx: &mut RtCtx<'_>,
    _inst: InstId,
    _site: OverrideSiteId,
    _src: ValueRef<'_>,
) -> Result<(), RuntimeError> {
    Err(not_implemented("force (M2-T12)"))
}

/// `release` (§10.6.2)。
pub(crate) fn release(
    _cx: &mut RtCtx<'_>,
    _inst: InstId,
    _site: OverrideSiteId,
) -> Result<(), RuntimeError> {
    Err(not_implemented("release (M2-T12)"))
}

/// 手続きの `assign` (§10.6.1)。
pub(crate) fn proc_assign(
    _cx: &mut RtCtx<'_>,
    _inst: InstId,
    _site: OverrideSiteId,
    _src: ValueRef<'_>,
) -> Result<(), RuntimeError> {
    Err(not_implemented("procedural assign (M2-T12)"))
}

/// `deassign` (§10.6.1)。
pub(crate) fn deassign(
    _cx: &mut RtCtx<'_>,
    _inst: InstId,
    _site: OverrideSiteId,
) -> Result<(), RuntimeError> {
    Err(not_implemented("deassign (M2-T12)"))
}

/// 追従の本体 (`ProcKind::Override`) が、右辺の新しい値 `src` を位置 `site` の対象に書く。
pub(crate) fn override_write(
    _cx: &mut RtCtx<'_>,
    _inst: InstId,
    _site: OverrideSiteId,
    _src: ValueRef<'_>,
) -> Result<(), RuntimeError> {
    Err(not_implemented("override write (M2-T12)"))
}

/// `StoreKind::Overridable` の信号への書き込み: 上書き中のビットを除いて書く。
///
/// T10 の時点では上書きを作れないので、全ビットを書く (M1 と同じ)。
pub(crate) fn store(
    cx: &mut RtCtx<'_>,
    dst: ResolvedPlace,
    src: ValueRef<'_>,
) -> Result<(), RuntimeError> {
    cx.write_signal(dst, src);
    Ok(())
}

/// 上書き中のビットの強度付きの値 (上書き中でなければ `None` = ドライバの解決の値を使う)。
pub(crate) fn strength_at(
    _cx: &RtCtx<'_>,
    _sig: SignalId,
    _elem: Option<u64>,
    _bit: u32,
) -> Option<SVal> {
    None
}
