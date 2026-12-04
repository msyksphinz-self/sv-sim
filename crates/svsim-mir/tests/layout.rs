//! 配置の補助 (plan.md §5.3、§5.4。U-5、R-24、N-12)。

use svsim_common::WordOffset;
use svsim_logic::LogicVec;
use svsim_mir::*;

/// 多次元配列は行優先、各次元は宣言の左から (§7.4.2、§7.4.5)。
#[test]
fn multi_dim_row_major() {
    // reg [7:0] m [1:0][0:2] (要素 2 ワード)
    let a = ArrayLayout::new(vec![(1, 0), (0, 2)], 2).unwrap();
    assert_eq!(a.elem_count(), Some(6));
    assert_eq!(a.total_words(), Ok(12));
    assert_eq!(a.linear_index(&[1, 0]), Some(0));
    assert_eq!(a.linear_index(&[1, 2]), Some(2));
    assert_eq!(a.linear_index(&[0, 0]), Some(3));
    assert_eq!(
        a.elem_offset(WordOffset(100), &[0, 2]),
        Some(WordOffset(110))
    );
    // 範囲外・次元の数の違い (§11.5.1, §7.4.6)。
    assert_eq!(a.elem_offset(WordOffset(0), &[2, 0]), None);
    assert_eq!(a.elem_offset(WordOffset(0), &[0, 3]), None);
    assert_eq!(a.elem_offset(WordOffset(0), &[0]), None);
    // 通し番号 → 添字 (往復)。
    let mut idx = [0i64; 2];
    for lin in 0..6 {
        assert!(a.index_of_linear(lin, &mut idx));
        assert_eq!(a.linear_index(&idx), Some(lin));
    }
    assert!(!a.index_of_linear(6, &mut idx));
}

#[test]
fn negative_and_extreme_bounds() {
    let a = ArrayLayout::new(vec![(-2, 2)], 1).unwrap();
    assert_eq!(a.elem_offset(WordOffset(0), &[-2]), Some(WordOffset(0)));
    assert_eq!(a.elem_offset(WordOffset(0), &[2]), Some(WordOffset(4)));
    assert_eq!(a.elem_offset(WordOffset(0), &[i64::MIN]), None);
    let b = ArrayLayout {
        dims: vec![(i64::MIN, i64::MAX)],
        elem_words: 1,
        packing: ElemPacking::Words,
    };
    assert_eq!(b.elem_count(), None);
    assert!(matches!(b.total_words(), Err(LayoutError::TooLarge { .. })));
}

/// 配置が u32 ワードを溢れたら Err (R-24。panic しない)。
#[test]
fn overflow_is_an_error() {
    // reg [7:0] m [0:2**31] (要素 2 ワード)
    let e = ArrayLayout::new(vec![(0, 1 << 31)], 2).unwrap_err();
    assert_eq!(
        e,
        LayoutError::TooLarge {
            words: ((1u128 << 31) + 1) * 2
        }
    );
    assert!(!e.to_string().is_empty());
    assert_eq!(
        ArrayLayout::new(vec![], 2).unwrap_err(),
        LayoutError::NoDims
    );
    // ぎりぎり収まる: 2^32 - 1 ワード。
    let ok = ArrayLayout::new(vec![(0, (1 << 32) - 2)], 1).unwrap();
    assert_eq!(ok.total_words(), Ok(u32::MAX));
    // base を足して溢れる要素は None。
    assert_eq!(ok.elem_offset(WordOffset(1), &[(1 << 32) - 2]), None);
}

#[test]
fn frame_builder_and_classes() {
    let mut classes = FrameClasses::new();
    let mut fb = FrameBuilder::new();
    assert_eq!(fb.alloc(2).unwrap(), FRAME_HEADER_WORDS);
    assert_eq!(fb.alloc(1).unwrap(), FRAME_HEADER_WORDS + 2);
    let l1 = fb.finish(&mut classes);
    assert_eq!(l1.words, FRAME_HEADER_WORDS + 3);
    let mut fb2 = FrameBuilder::new();
    fb2.alloc(3).unwrap();
    let l2 = fb2.finish(&mut classes);
    assert_eq!(l1.class, l2.class, "same size, same class (N-12)");
    let l3 = FrameBuilder::new().finish(&mut classes);
    assert_ne!(l3.class, l1.class);
    assert_eq!(l3, FrameLayout::header_only(l3.class));
    let mut big = FrameBuilder::new();
    big.alloc(u32::MAX - FRAME_HEADER_WORDS).unwrap();
    assert!(big.alloc(1).is_err());
}

#[test]
fn const_pool_values() {
    let mut p = ConstPool::new();
    let x = LogicVec::from_bits_str("1x0z").unwrap();
    let c = p.push_logic(false, x.as_ref());
    assert_eq!(p.ty(c), VType::int(4, false, true));
    assert_eq!(p.logic(c).unwrap().to_bits_string(), "1x0z");
    assert!(p.bits(c).is_none());
    let r = p.push_real(1.5);
    assert_eq!(p.real(r), Some(1.5));
    let nz = p.push_real(-0.0);
    assert_ne!(r, nz);
    assert_ne!(p.push_real(0.0), nz);
    let b = p.push_u64(VType::int(4, false, false), 0xff);
    assert_eq!(p.words(b), &[0xf]);
    assert_eq!(p.bits(b).unwrap().to_bits_string(), "1111");
    // 重複はまとめる (番号は最初の順)。
    let c2 = p.push_logic(false, x.as_ref());
    assert_eq!(c, c2);
    let all: Vec<_> = p.iter().map(|(k, _)| k).collect();
    assert_eq!(all.len(), p.len());
    assert!(p.contains(c) && !p.contains(ConstRef::from_u32(99)));
}

#[test]
#[should_panic(expected = "not normalized")]
fn const_pool_rejects_unnormalized() {
    let mut p = ConstPool::new();
    p.push_words(VType::int(4, false, false), &[0x10]);
}
