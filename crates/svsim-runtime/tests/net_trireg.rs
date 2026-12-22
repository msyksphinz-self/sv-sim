//! trireg の保持・減衰・曖昧な駆動 (IEEE 1800-2023 §6.6.4、§28.15.2、§28.16.2 (記憶)。plan M2 §4.7、m-3。
//! test-plan M2-TC26。[要VCS確認 V-84])。

mod net_common;

use net_common::*;
use svsim_logic::strength::Strength::{self, *};
use svsim_mir::*;

/// 1 ドライバの trireg の単位 (trireg は常に `Strength`。マネージャ決定 M2-T10)。
fn mk(w: u32, charge: Strength, drv: DriveStrength) -> Nets {
    let ty = VType::int(w, false, true);
    let mut n = Nets::new(
        Spec::default()
            .sig(SignalKind::Net, ty)
            .initial()
            .initial()
            .sens(&[(0, EdgeFilter::Any)]),
    );
    let k = n.slot(0, drv);
    n.units
        .push(Unit::new(ResKind::Trireg { charge }, ResMode::Strength, w, 0, 0).taps(&[(k, 0)]));
    n
}

/// TC26-1/2/6: 駆動 → 保持。保持の強度は電荷強度。
#[test]
fn hold_charge() {
    for (c, name) in [(Small, "Sm"), (Medium, "Me"), (Large, "La")] {
        let n = mk(1, c, ST);
        let d = n.slot_sig(0);
        let t = trace();
        let prog = vec![
            st1(d, '1'),
            show(&t, 0),
            st1(d, 'z'),
            show(&t, 0),
            st1(d, '0'),
            st1(d, 'z'),
            show(&t, 0),
            st1(d, 'x'),
            show(&t, 0),
            st1(d, 'z'),
            show(&t, 0),
        ];
        run_ok(&mut sim(&n, vec![prog, vec![]]));
        assert_eq!(
            *t.borrow(),
            [
                "0 1/St1".to_string(),
                format!("0 1/{name}1"),
                format!("0 0/{name}0"),
                "0 x/StX".to_string(),
                format!("0 x/{name}X"),
            ]
        );
    }
}

/// TC26-4: 曖昧な駆動 (StL)。電荷 1 → [St0, Me1] = `62X`、4 値 x。次に HiZ にすると MeX。
#[test]
fn ambiguous_drive() {
    // (strong0, highz1) の x は StL (bufif の制御 x と同じ形)。
    let mut n = mk(1, Medium, ds(Strong, HighZ));
    let k = n.slot(0, ST);
    n.units[0].taps.push((k, 0));
    let (l, d) = (n.slot_sig(0), n.slot_sig(1));
    let t = trace();
    let prog = vec![
        st1(l, 'z'),
        st1(d, '1'),
        st1(d, 'z'),
        show(&t, 0),
        st1(l, 'x'),
        show(&t, 0),
        st1(l, 'z'),
        show(&t, 0),
        // 電荷 0 を StL で駆動 → 0 のまま (電荷より弱い点は電荷に負ける)。
        st1(d, '0'),
        st1(d, 'z'),
        st1(l, 'x'),
        show(&t, 0),
    ];
    run_ok(&mut sim(&n, vec![prog, vec![]]));
    assert_eq!(*t.borrow(), ["0 1/Me1", "0 x/62X", "0 x/MeX", "0 0/620"]);
}

/// TC26-3/5: 減衰。
#[test]
fn decay() {
    let mut n = mk(1, Medium, ST);
    n.units[0].decay = Some(50);
    let d = n.slot_sig(0);
    let t = trace();
    let prog = vec![
        st1(d, '1'),
        delay(100),
        st1(d, 'z'), // 150 に減衰
        delay(20),
        st1(d, '0'), // 取り消し
        delay(80),   // 200
        st1(d, 'z'), // 250 に減衰
        delay(49),
        show(&t, 0),
        delay(2),
        show(&t, 0),
        delay(100),
        st1(d, 'x'),
        st1(d, 'z'), // x の保持: 減衰しても x
        delay(60),
        show(&t, 0),
    ];
    run_ok(&mut sim(&n, vec![prog, watcher(&t, "t", 0, 0, 9)]));
    assert_eq!(
        *t.borrow(),
        ["120 t=0", "249 0/Me0", "250 t=x", "251 x/MeX", "411 x/MeX"]
    );
}

/// 減衰の期限はビットごと。
#[test]
fn decay_per_bit() {
    let mut n = mk(4, Medium, ST);
    n.units[0].decay = Some(10);
    let d = n.slot_sig(0);
    let t = trace();
    let prog = vec![
        st(d, 0, 4, 0b0110, 0),
        delay(1),
        st(d, 0, 1, 0, 1), // ビット 0: 11
        delay(3),
        st(d, 2, 2, 0, 3), // ビット 2, 3: 14
        delay(1),
        st(d, 3, 1, 1, 0), // ビット 3 は駆動し直す (5)
    ];
    run_ok(&mut sim(&n, vec![prog, watcher(&t, "t", 0, 0, 9)]));
    assert_eq!(*t.borrow(), ["5 t=1110", "11 t=111x", "14 t=1x1x"]);
}

/// 減衰 0 は保持に入ると同時に x。ネットの遅延と減衰の組み合わせ (`trireg #(2, 3, 20)`)。
#[test]
fn decay_zero_and_net_delay() {
    let mut n = mk(1, Medium, ST);
    n.units[0].decay = Some(0);
    let d = n.slot_sig(0);
    let t = trace();
    let prog = vec![st1(d, '1'), st1(d, 'z'), show(&t, 0)];
    run_ok(&mut sim(&n, vec![prog, vec![]]));
    assert_eq!(*t.borrow(), ["0 x/MeX"]);

    let mut n = mk(1, Medium, ST);
    n.units[0].decay = Some(20);
    n.units[0].delay = Some(DelaySpec {
        rise: 2,
        fall: 3,
        turnoff: None,
    });
    let t = trace();
    let prog = vec![
        st1(d, '1'),
        delay(10),
        st1(d, 'z'),
        delay(1),
        show(&t, 0),
        delay(5),
        show(&t, 0),
    ];
    run_ok(&mut sim(&n, vec![prog, watcher(&t, "t", 0, 0, 9)]));
    assert_eq!(*t.borrow(), ["2 t=1", "11 1/St1", "16 1/Me1", "30 t=x"]);
}
