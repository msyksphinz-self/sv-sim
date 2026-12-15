//! M2-T1: 強度付きの値と `Res4` の解決がヒープ確保しないことの検査 (test-plan M2-TC18 の 5。
//! M0 の `no_alloc_*.rs` と同じ方式)。
//!
//! 対象: `strength` の層 1 (`comb` の表の初回の初期化を含む)・層 2 (`resolve_strength`)・
//! `strength_code`、`ops::resolve` の層 1・層 2 (`resolve4`、`pull_z`)。
//! 条番号: IEEE 1800-2023 §28.12、§28.13、§28.14、§28.4〜§28.9、§6.6。
//!
//! 確保の回数は、スレッドローカルなカウンタを持つ `GlobalAlloc` で数える (テストは並列の
//! スレッドで走るため。`const` 初期化の `thread_local!` は確保しない)。

#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;

use svsim_logic::ops::resolve::{pull_z, pull_z_l64, resolve4, wired_l64};
use svsim_logic::strength::{
    DriveStrength, GateFn, SVal, WiredKind, comb, gate_bufif, gate_cmos, gate_mos, gate_nary,
    reduce_nonresistive, reduce_resistive, resolve_strength, strength_code,
};
use svsim_logic::{L64, Logic, LogicRef, LogicVec};

thread_local! {
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
}

fn bump() {
    // スレッドの終了処理中 (TLS の破棄後) に呼ばれても panic しないように try_with を使う。
    let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
}

struct CountingAlloc;

// SAFETY: 確保と解放はすべて `System` にそのまま委ねる。追加の処理はスレッドローカルの `Cell` の
// 加算だけで、これはヒープ確保をせず、`GlobalAlloc` の契約 (返すポインタ、レイアウト) に影響しない。
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        bump();
        // SAFETY: 呼び出し側が `GlobalAlloc::alloc` の契約 (layout の大きさが 0 でない) を守っている。
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        bump();
        // SAFETY: 同上。
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        bump();
        // SAFETY: `ptr` はこのアロケータ (= System) が `layout` で確保したもの (呼び出し側の契約)。
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` はこのアロケータ (= System) が `layout` で確保したもの (呼び出し側の契約)。
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

/// `f` の実行中に、このスレッドで起きた確保の回数。
fn allocs_during<R>(f: impl FnOnce() -> R) -> u64 {
    let before = ALLOCS.with(Cell::get);
    let r = f();
    let after = ALLOCS.with(Cell::get);
    drop(black_box(r));
    after - before
}

/// 決まった模様の 4 値の値 (x と z を含む)。
fn sample(w: u32, seed: u32) -> LogicVec {
    let mut v = LogicVec::zero(w);
    for i in 0..w {
        let k = (i.wrapping_mul(2654435761) ^ seed) % 7;
        let val = match k {
            0..=2 => Logic::L0,
            3 | 4 => Logic::L1,
            5 => Logic::X,
            _ => Logic::Z,
        };
        v.set_bit(i, val);
    }
    v
}

/// 決まった模様の強度付きの値の列。
fn sample_s(w: usize, seed: usize) -> Vec<SVal> {
    (0..w)
        .map(|i| SVal::ALL[(i.wrapping_mul(2654435761) ^ seed) % 120])
        .collect()
}

/// 検査器の自己テスト。
#[test]
fn tc18_counter_detects_allocation() {
    let n = allocs_during(|| black_box(Vec::<u64>::with_capacity(1)));
    assert!(n >= 1, "counter must detect an allocation (got {n})");
}

/// 1 つのテスト関数の中で、表の初回の初期化 (最初の `comb`) から確かめる。
#[test]
fn tc18_strength_and_resolve_do_not_allocate() {
    // 表の初期化 (LazyLock) を含む最初の呼び出し。
    let n = allocs_during(|| black_box(comb(WiredKind::Wire, SVal::ST0, SVal::ST1)));
    assert_eq!(n, 0, "first comb (table init)");

    // 層 1 (1 ビット)。
    let n = allocs_during(|| {
        let mut acc = SVal::HIZ;
        for k in WiredKind::ALL {
            for a in SVal::ALL {
                acc = comb(k, acc, a);
                acc = acc.hull(reduce_resistive(reduce_nonresistive(a)));
                black_box(strength_code(a));
                black_box(gate_mos(true, false, a, Logic::X));
                black_box(gate_cmos(true, a, Logic::L1, Logic::Z));
            }
        }
        for l in Logic::ALL {
            black_box(SVal::from_logic(l, DriveStrength::STRONG).to_logic());
            black_box(gate_bufif(false, true, l, Logic::X, DriveStrength::STRONG));
            for f in GateFn::ALL {
                black_box(gate_nary(f, &[l, Logic::L1, Logic::Z]));
            }
            let x = L64::filled(l, 64);
            black_box(pull_z_l64(
                wired_l64(WiredKind::Wand, x, L64::all_x(64)),
                true,
            ));
        }
        acc
    });
    assert_eq!(n, 0, "layer 1");

    // 層 2。
    for w in [1usize, 7, 8, 9, 64, 65, 1024] {
        let d0 = sample_s(w, 1);
        let d1 = sample_s(w, 2);
        let d2 = sample_s(w, 3);
        let drivers: [&[SVal]; 3] = [&d0, &d1, &d2];
        let mut out = vec![SVal::HIZ; w];
        let n = allocs_during(|| {
            for k in WiredKind::ALL {
                resolve_strength(k, &drivers, &mut out);
                resolve_strength(k, &[], &mut out);
            }
        });
        assert_eq!(n, 0, "resolve_strength w={w}");

        let wl = w as u32;
        let x0 = sample(wl, 1);
        let x1 = sample(wl, 2);
        let x2 = sample(wl, 3);
        let refs: [LogicRef<'_>; 3] = [x0.as_ref(), x1.as_ref(), x2.as_ref()];
        let mut o = LogicVec::zero(wl);
        let n = allocs_during(|| {
            for k in WiredKind::ALL {
                resolve4(k, &refs, o.as_mut());
                resolve4(k, &[], o.as_mut());
            }
            pull_z(o.as_mut(), false);
        });
        assert_eq!(n, 0, "resolve4 w={w}");
    }
}
