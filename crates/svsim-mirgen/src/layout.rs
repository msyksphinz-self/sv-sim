//! 信号の配置 (`ArrayLayout`、溢れの診断) と、VCD の宣言の情報 (`VarDecl`) の写し方
//! (plan.md §5.3、§6.7、M1-T14b)。
//!
//! - packed の値 1 個は M0 の配置の契約どおり ([`VType::storage_words`])。unpacked 配列は
//!   [`ArrayLayout`] (要素ごとに packed の配置を並べる。U-5)。添字の計算は `ArrayLayout` のメソッドだけで
//!   行い、ここでも `elem_words * idx` を書かない (U-5 の承認の条件)。
//! - 配置がアリーナのアドレス空間 (`u32` ワード) を溢れたら [`LayoutFail`] を返し、呼び出し側が `EL0401`
//!   にする (R-24。panic しない)。
//! - VCD の `$var` の種類と範囲は plan.md §6.7 の表どおり ([`var_decl_of`])。

use svsim_common::{ArenaLayoutBuilder, WordOffset};
use svsim_mir::{ArrayLayout, LayoutError, SignalKind, Storage, VType, VarDecl, VcdVarType};
use svsim_sema::hir::{BaseType, Decl, DeclKind, NetKind};
use svsim_sema::types::DeclType;

/// 配置の失敗 (呼び出し側が診断にする)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayoutFail {
    /// 信号 1 個の配置 (unpacked 配列全体) が `u32` ワードに収まらない (`EL0401`)。
    Signal(LayoutError),
    /// アリーナ全体が `u32` ワードを溢れる (`EL0402`)。
    Arena,
}

/// 宣言の型から信号の要素の型と unpacked 配列の配置を作る (§7.4、plan.md §5.3)。
/// 配列でなければ `array` は `None`。
pub fn array_layout_of(dt: &DeclType) -> Result<Option<ArrayLayout>, LayoutError> {
    if dt.unpacked.is_empty() {
        return Ok(None);
    }
    let dims = dt.unpacked.iter().map(|b| (b.left, b.right)).collect();
    ArrayLayout::new(dims, dt.vtype.storage_words()).map(Some)
}

/// 信号 1 個の置き場所をアリーナに割り当てる (plan.md §5.3)。配置の誤りは [`LayoutFail`]。
pub fn alloc_storage(
    builder: &mut ArenaLayoutBuilder,
    dt: &DeclType,
) -> Result<Storage, LayoutFail> {
    let array = array_layout_of(dt).map_err(LayoutFail::Signal)?;
    let words = match &array {
        Some(a) => a.total_words().map_err(LayoutFail::Signal)?,
        None => dt.vtype.storage_words(),
    };
    let off: WordOffset = builder.alloc(words, 1).map_err(|_| LayoutFail::Arena)?;
    Ok(Storage { off, array })
}

/// 宣言の種類から信号の種類を決める。`in_subr` は static なサブルーチンの中の変数 (引数・戻り値・
/// 局所変数。plan.md §5.3 の `SubrStatic`)。パラメータと genvar は信号にしない (`None`)。
pub fn signal_kind_of(decl: &Decl, in_subr: bool) -> Option<SignalKind> {
    match decl.kind {
        DeclKind::Var if in_subr => Some(SignalKind::SubrStatic),
        DeclKind::Var => Some(SignalKind::Var),
        DeclKind::Net(_) => Some(SignalKind::Net),
        DeclKind::Event => Some(SignalKind::Event),
        DeclKind::Param { .. } | DeclKind::Genvar => None,
    }
}

/// ネットの型 → VCD の種類 (plan.md §6.7 の表。`uwire` は暫定で `wire`)。
pub fn net_var_type(k: NetKind) -> VcdVarType {
    match k {
        NetKind::Wire | NetKind::Uwire => VcdVarType::Wire,
        NetKind::Tri => VcdVarType::Tri,
        NetKind::Wand => VcdVarType::Wand,
        NetKind::Wor => VcdVarType::Wor,
        NetKind::Tri0 => VcdVarType::Tri0,
        NetKind::Tri1 => VcdVarType::Tri1,
        NetKind::Trireg => VcdVarType::Trireg,
        NetKind::Supply0 => VcdVarType::Supply0,
        NetKind::Supply1 => VcdVarType::Supply1,
        NetKind::Triand => VcdVarType::Triand,
        NetKind::Trior => VcdVarType::Trior,
    }
}

/// 宣言 → VCD の `$var` の種類と範囲 (IEEE 1800-2023 §21.7.2.1、plan.md §6.7 の表、M1-T24 申し送り 3)。
///
/// | 宣言 | `var_type` | `range` |
/// |---|---|---|
/// | `reg [m:l]` / `reg` (型の無い変数: 関数の引数 `input [7:0] a` 等を含む) | `Reg` | `Some((m, l))` / `None` |
/// | ネット (`wire` 等。ネット宣言の代入、暗黙のネット、ポートの暗黙のネットを含む) | 同名の種類 | 同上 |
/// | `integer` | `Integer` | `Some((31, 0))` |
/// | `time` | `Time` | `Some((63, 0))` |
/// | `real` / `realtime` | `Real` / `Realtime` | `None` |
/// | `event` | `Event` | `None` |
///
/// 範囲は宣言の packed の範囲そのまま (非 ANSI のポートで片方だけに範囲があれば、型検査が選んだ方)。
/// 型の幅と範囲の幅が合わない (型検査の誤りの代わりの型) なら範囲を出さない。
/// 信号にしない宣言 (パラメータ、genvar) は `None`。
pub fn var_decl_of(decl: &Decl, dt: &DeclType) -> Option<VarDecl> {
    let range = || -> Option<(i64, i64)> {
        let b = dt.packed?;
        let w = dt.vtype.width()?;
        (b.len() == u64::from(w)).then_some((b.left, b.right))
    };
    let (var_type, range) = match decl.kind {
        DeclKind::Event => (VcdVarType::Event, None),
        DeclKind::Net(k) => (net_var_type(k), range()),
        DeclKind::Var => match decl.ty.base {
            BaseType::Implicit | BaseType::Reg => (VcdVarType::Reg, range()),
            BaseType::Integer => (VcdVarType::Integer, range()),
            BaseType::Time => (VcdVarType::Time, range()),
            BaseType::Real => (VcdVarType::Real, None),
            BaseType::Realtime => (VcdVarType::Realtime, None),
        },
        DeclKind::Param { .. } | DeclKind::Genvar => return None,
    };
    // 型と種類が合わないもの (誤りの代わりの型) は推測に任せる (検証器の decl の検査に掛からないように)。
    let ok = match var_type {
        VcdVarType::Event => dt.vtype == VType::Event,
        VcdVarType::Real | VcdVarType::Realtime => dt.vtype == VType::Real,
        _ => dt.vtype.is_int(),
    };
    ok.then_some(VarDecl { var_type, range })
}

#[cfg(test)]
mod tests {
    use super::*;
    use svsim_common::Interner;
    use svsim_common::source::{FileOrigin, SourceMap, Span};
    use svsim_sema::hir::{DeclRole, HirType, Lifetime, MODULE_SCOPE};
    use svsim_sema::types::Bounds;

    fn decl(kind: DeclKind, base: BaseType) -> Decl {
        let mut ty = HirType::implicit();
        ty.base = base;
        let mut sm = SourceMap::new();
        let f = sm.add_file(
            FileOrigin::Virtual {
                name: "t.v".to_owned(),
            },
            Vec::new(),
        );
        Decl {
            name: Interner::new().intern("x"),
            span: Span::new(f, 0, 0),
            scope: MODULE_SCOPE,
            kind,
            ty,
            init: None,
            lifetime: Lifetime::Static,
            role: DeclRole::Plain,
            implicit: false,
        }
    }

    fn dt(vtype: VType, packed: Option<(i64, i64)>, unpacked: &[(i64, i64)]) -> DeclType {
        DeclType {
            vtype,
            packed: packed.map(|(l, r)| Bounds::new(l, r)),
            unpacked: unpacked.iter().map(|&(l, r)| Bounds::new(l, r)).collect(),
        }
    }

    /// plan.md §6.7 の表 (§21.7.2.1)。
    #[test]
    fn var_decl_table_21_7_2_1() {
        let reg8 = var_decl_of(
            &decl(DeclKind::Var, BaseType::Reg),
            &dt(VType::int(8, false, true), Some((7, 0)), &[]),
        );
        assert_eq!(
            reg8,
            Some(VarDecl {
                var_type: VcdVarType::Reg,
                range: Some((7, 0))
            })
        );
        // 範囲は宣言どおり (`reg [0:7]`、`reg [1:1]`)。
        let rev = var_decl_of(
            &decl(DeclKind::Var, BaseType::Reg),
            &dt(VType::int(8, false, true), Some((0, 7)), &[]),
        );
        assert_eq!(rev.unwrap().range, Some((0, 7)));
        let one = var_decl_of(
            &decl(DeclKind::Var, BaseType::Reg),
            &dt(VType::LOGIC1, Some((1, 1)), &[]),
        );
        assert_eq!(one.unwrap().range, Some((1, 1)));
        // スカラは範囲なし。
        let s = var_decl_of(
            &decl(DeclKind::Var, BaseType::Reg),
            &dt(VType::LOGIC1, None, &[]),
        );
        assert_eq!(s.unwrap().range, None);
        // integer、time。
        let i = var_decl_of(
            &decl(DeclKind::Var, BaseType::Integer),
            &dt(VType::INTEGER, Some((31, 0)), &[]),
        )
        .unwrap();
        assert_eq!((i.var_type, i.range), (VcdVarType::Integer, Some((31, 0))));
        let t = var_decl_of(
            &decl(DeclKind::Var, BaseType::Time),
            &dt(VType::TIME, Some((63, 0)), &[]),
        )
        .unwrap();
        assert_eq!((t.var_type, t.range), (VcdVarType::Time, Some((63, 0))));
        // real、realtime、event。
        let r = var_decl_of(
            &decl(DeclKind::Var, BaseType::Realtime),
            &dt(VType::Real, None, &[]),
        )
        .unwrap();
        assert_eq!((r.var_type, r.range), (VcdVarType::Realtime, None));
        let e = var_decl_of(
            &decl(DeclKind::Event, BaseType::Implicit),
            &dt(VType::Event, None, &[]),
        )
        .unwrap();
        assert_eq!((e.var_type, e.range), (VcdVarType::Event, None));
        // ネットの種類 (uwire は暫定 wire)。
        let w = var_decl_of(
            &decl(DeclKind::Net(NetKind::Tri), BaseType::Implicit),
            &dt(VType::int(4, false, true), Some((3, 0)), &[]),
        )
        .unwrap();
        assert_eq!((w.var_type, w.range), (VcdVarType::Tri, Some((3, 0))));
        assert_eq!(net_var_type(NetKind::Uwire), VcdVarType::Wire);
        // パラメータは信号にしない。
        assert_eq!(
            var_decl_of(
                &decl(DeclKind::Param { local: true }, BaseType::Implicit),
                &dt(VType::INTEGER, None, &[])
            ),
            None
        );
        // 範囲の幅が型と合わない (誤りの代わりの型) なら範囲を出さない。
        let bad = var_decl_of(
            &decl(DeclKind::Var, BaseType::Reg),
            &dt(VType::LOGIC1, Some((7, 0)), &[]),
        )
        .unwrap();
        assert_eq!(bad.range, None);
    }

    /// §7.4、plan.md §5.3: 配列の配置と溢れ (R-24)。
    #[test]
    fn storage_and_overflow_r24() {
        let mut b = ArenaLayoutBuilder::new();
        let s = alloc_storage(&mut b, &dt(VType::int(8, false, true), Some((7, 0)), &[])).unwrap();
        assert_eq!(s.off, WordOffset(0));
        assert!(s.array.is_none());
        let m = alloc_storage(
            &mut b,
            &dt(VType::int(8, false, true), Some((7, 0)), &[(0, 3)]),
        )
        .unwrap();
        assert_eq!(m.off, WordOffset(2));
        let a = m.array.unwrap();
        assert_eq!(a.dims, vec![(0, 3)]);
        assert_eq!(a.total_words().unwrap(), 8);
        assert_eq!(b.len_words(), 10);
        // 1 個で u32 ワードを溢れる配列。
        let big = alloc_storage(
            &mut b,
            &dt(
                VType::int(8, false, true),
                None,
                &[(0, i64::from(u32::MAX))],
            ),
        );
        assert!(matches!(
            big,
            Err(LayoutFail::Signal(LayoutError::TooLarge { .. }))
        ));
        // 1 個は収まるが合計で溢れる。
        let third = dt(VType::LOGIC1, None, &[(0, i64::from(u32::MAX / 6))]);
        assert!(alloc_storage(&mut b, &third).is_ok());
        assert!(alloc_storage(&mut b, &third).is_ok());
        assert_eq!(alloc_storage(&mut b, &third), Err(LayoutFail::Arena));
    }
}
