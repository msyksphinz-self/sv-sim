//! sema (M2a、M2-T5) の検査と診断と HIR の形 (M2 test-plan TC43、TC57 の sema の部分、TC58 の sema の部分、
//! plan.md §13.1 T5)。条番号は IEEE 1800-2023 (規格の本文を参照できないものは「記憶」)。

#[path = "lower_common/mod.rs"]
mod common;

use common::*;
use svsim_common::diag::Severity;
use svsim_sema::hir::*;
use svsim_sema::typeck::{
    DelaySelect, NoHier, TExprKind, TyCx, TyOptions, typeck_module, typeck_port_conn,
};

/// 全モジュールを lowering と型検査にかけ、(lowering の診断, 型検査の診断) のコードを返す。
fn diag_codes_opts(src: &str, opts: TyOptions) -> (Vec<&'static str>, Vec<&'static str>) {
    let l = lower(src);
    let lc = l.codes();
    let mut tc = Vec::new();
    // lowering でエラーがあっても型検査は流す (誤りの部分は Error)。
    for m in l.hir.modules.iter() {
        let mut cx = TyCx::new(m, &l.interner, &NoHier, opts);
        typeck_module(&mut cx);
        tc.extend(ty_codes(&cx));
    }
    (lc, tc)
}

/// lowering と型検査の診断のコードを合わせて (lowering が先)。
fn all_codes(src: &str) -> Vec<&'static str> {
    let (mut a, b) = diag_codes_opts(src, TyOptions::default());
    a.extend(b);
    a
}

/// `module m; <body> endmodule` の診断のコード。
fn body_codes(body: &str) -> Vec<&'static str> {
    all_codes(&format!("module m;\n{body}\nendmodule\n"))
}

/// エラーの診断のコードだけ (lowering と型検査)。
fn body_errors(body: &str) -> Vec<&'static str> {
    let src = format!("module m;\n{body}\nendmodule\n");
    let l = lower(&src);
    let mut v: Vec<&'static str> = l.errors();
    for m in l.hir.modules.iter() {
        let mut cx = TyCx::new(m, &l.interner, &NoHier, TyOptions::default());
        typeck_module(&mut cx);
        v.extend(
            cx.diagnostics()
                .iter()
                .filter(|d| d.severity == Severity::Error)
                .map(|d| d.code.map_or("-", |c| c.0)),
        );
    }
    v
}

fn lower_body(body: &str) -> Lowered {
    lower(&format!("module m;\n{body}\nendmodule\n"))
}

// ------------------------------------------------------------------------------------------------
// TC43: 強度 (§28.11、§28.3.2 推定、Table 28-2 記憶、A.2.2.2、A.3.1)
// ------------------------------------------------------------------------------------------------

/// TC43 #1: `(highz0, highz1)` は誤り。逆順も同じ。
#[test]
fn tc43_1_highz_pair_is_error() {
    assert_eq!(
        body_codes("wire w, a; assign (highz0, highz1) w = a;"),
        vec!["SM0025"]
    );
    assert_eq!(
        body_codes("wire w, a; assign (highz1, highz0) w = a;"),
        vec!["SM0025"]
    );
    // 同じ側の強度が 2 つ
    assert_eq!(
        body_codes("wire w, a; assign (strong0, weak0) w = a;"),
        vec!["SM0025"]
    );
    // 片側だけ highz は良い (§28.3.2: open-drain の形)
    assert!(body_codes("wire w, a; assign (strong0, highz1) w = a;").is_empty());
    assert!(body_codes("wire w, a; assign (highz1, strong0) w = a;").is_empty());
}

/// TC43 #2: n 入力ゲートの強度は書ける (Table 28-2)。
#[test]
fn tc43_2_and_gate_strength_ok() {
    assert!(body_codes("wire y, a, b; and (pull0, weak1) g(y, a, b);").is_empty());
    assert!(body_codes("wire y, a; buf (supply1, strong0) (y, a);").is_empty());
    assert!(body_codes("wire y, a, e; bufif1 (strong0, highz1) (y, a, e);").is_empty());
}

/// TC43 #3: MOS は強度を持てない (Table 28-2 記憶、A.3.1 mos_switchtype)。cmos も。
#[test]
fn tc43_3_mos_strength_is_error() {
    assert_eq!(
        body_codes("wire y, a, c; nmos (strong0, strong1) g(y, a, c);"),
        vec!["SM0026"]
    );
    assert_eq!(
        body_codes("wire y, a, n, p; cmos (strong0, strong1) (y, a, n, p);"),
        vec!["SM0026"]
    );
}

/// TC43 #4: tran 系は強度を持てない (記憶、A.3.1 pass_switchtype)。
#[test]
fn tc43_4_tran_strength_is_error() {
    assert_eq!(
        body_codes("wire a, b; tran (strong0, strong1) (a, b);"),
        vec!["SM0026"]
    );
    assert_eq!(
        body_codes("wire a, b, c; rtranif1 (strong0, strong1) (a, b, c);"),
        vec!["SM0026"]
    );
}

/// TC43 #5: `pullup (pull1)`・`pullup (strong1)` は良い。`pullup (strong0)` は誤り
/// (A.3.1 pullup_strength の 1 個の形は strength1。記憶。T5 の決定: SM0025)。
#[test]
fn tc43_5_pull_strengths() {
    assert!(body_codes("wire w; pullup (pull1) (w);").is_empty());
    assert!(body_codes("wire w; pullup (strong1) (w);").is_empty());
    assert!(body_codes("wire w; pulldown (weak0) (w);").is_empty());
    assert!(body_codes("wire w; pullup (strong0, pull1) (w);").is_empty());
    assert_eq!(body_codes("wire w; pullup (strong0) (w);"), vec!["SM0025"]);
    assert_eq!(body_codes("wire w; pulldown (pull1) (w);"), vec!["SM0025"]);
    // pull の強度に highz は書けない (pullup_strength は strength0 / strength1)
    assert_eq!(body_codes("wire w; pullup (highz1) (w);"), vec!["SM0025"]);
    // HIR: pullup の 1 個の形は one だけ
    let l = lower_body("wire w; pullup (strong1) p1 (w); pulldown (w);");
    let m = l.module("m");
    assert_eq!(m.gates.len(), 2);
    let s = m.gates[0].strength.unwrap();
    assert_eq!((s.zero, s.one), (None, Some(StrengthLevel::Strong)));
    assert_eq!(m.gates[0].kind, GateType::Pullup);
    assert_eq!(l.name(m.gates[0].name.unwrap()), "p1");
    assert_eq!(m.gates[1].strength, None);
    assert_eq!(m.gates[1].name, None);
}

/// TC43 #6: 電荷強度は trireg だけ (§6.7、§28.11)。
#[test]
fn tc43_6_charge_strength_non_trireg_is_error() {
    assert_eq!(body_codes("wire (small) w;"), vec!["SM0026"]);
    assert_eq!(body_codes("tri0 (large) w;"), vec!["SM0026"]);
}

/// TC43 #7: `trireg (large) t;` は良い。HIR に電荷強度が残る。
#[test]
fn tc43_7_trireg_charge_ok() {
    let l = lower_body("trireg (large) t; trireg u;");
    l.assert_clean();
    let m = l.module("m");
    let (t, _) = l.decl(m, "t");
    let (u, _) = l.decl(m, "u");
    assert_eq!(m.net_attrs(t).unwrap().charge, Some(ChargeStrength::Large));
    assert!(m.net_attrs(u).is_none());
    assert_eq!(m.decls[t].kind, DeclKind::Net(NetKind::Trireg));
}

/// ネットの宣言・連続代入の駆動強度は HIR に残る (§10.3.4 推定)。代入の無い宣言の強度は警告 SM0032。
#[test]
fn net_and_assign_strength_hir() {
    let l = lower_body("wire a; wire (weak0, pull1) w = a, v = a; assign (pull1, strong0) x = a;");
    l.assert_clean();
    let m = l.module("m");
    let (w, _) = l.decl(m, "w");
    let (v, _) = l.decl(m, "v");
    let ws = m.net_attrs(w).unwrap().strength.unwrap();
    assert_eq!(
        (ws.zero, ws.one),
        (Some(StrengthLevel::Weak), Some(StrengthLevel::Pull))
    );
    assert_eq!(m.net_attrs(v).unwrap().strength.unwrap(), ws);
    let cs = m.cont_assigns[0].strength.unwrap();
    assert_eq!(
        (cs.zero, cs.one),
        (Some(StrengthLevel::Strong), Some(StrengthLevel::Pull))
    );
    assert_eq!(m.cont_assigns[0].delay, None);
    // 代入の無い宣言子の駆動強度 (警告、無視)
    assert_eq!(body_codes("wire (weak0, weak1) w;"), vec!["SM0032"]);
}

// ------------------------------------------------------------------------------------------------
// TC43: 遅延 (§6.7、§10.3.3、§28.16、A.2.2.3、A.3.1、m-7)
// ------------------------------------------------------------------------------------------------

/// TC43 #8: `tran`/`rtran` は遅延を持てない (SM。m-7)。pullup も。
#[test]
fn tc43_8_tran_delay_is_error() {
    assert_eq!(body_codes("wire a, b; tran #1 (a, b);"), vec!["SM0027"]);
    assert_eq!(body_codes("wire a, b; rtran #1 (a, b);"), vec!["SM0027"]);
    assert_eq!(body_codes("wire w; pullup #1 (w);"), vec!["SM0027"]);
}

/// TC43 #9: `tranif`/`rtranif` の遅延は M2 の制限の UN (m-7。UN0221)。
#[test]
fn tc43_9_tranif_delay_is_un() {
    assert_eq!(
        body_codes("wire a, b, c; tranif1 #1 (a, b, c);"),
        vec!["UN0221"]
    );
    assert_eq!(
        body_codes("wire a, b, c; rtranif0 #(1, 2) (a, b, c);"),
        vec!["UN0221"]
    );
    // 遅延が無ければ良い
    assert!(body_codes("wire a, b, c; tranif0 (a, b, c);").is_empty());
}

/// TC43 #10: 定数でないゲートの遅延は M2 の制限の UN (UN0222)。ネットの遅延も。連続代入の遅延は良い。
#[test]
fn tc43_10_nonconst_gate_delay_is_un() {
    assert_eq!(
        body_codes("reg [3:0] d; wire y, a, b; and #(d) g(y, a, b);"),
        vec!["UN0222"]
    );
    assert_eq!(body_codes("reg [3:0] d; wire #(d) w;"), vec!["UN0222"]);
    assert!(body_codes("reg [3:0] d; wire w, a; assign #(d) w = a;").is_empty());
    // パラメータ・min:typ:max の定数は良い
    assert!(
        body_codes("parameter D = 3; wire y, a, b; and #(D, D + 1) g(y, a, b); wire #(1:2:3) w;")
            .is_empty()
    );
}

/// §13.4.3、§28.16、§6.7: 定数関数の呼び出しは定数 (値はエラボが評価する。M2-T16a)。引数が定数でない・信号を読む
/// 関数は UN0222 のまま。
#[test]
fn constant_function_in_static_delay() {
    let f = "function integer f(input integer n); f = n + 1; endfunction";
    let g = "reg [3:0] d; function integer g(input integer n); g = n + d; endfunction";
    assert!(
        body_codes(&format!(
            "{f} wire a, b; wire #(f(2)) w; and #(f(1), 2) (a, b, b);"
        ))
        .is_empty()
    );
    assert_eq!(
        body_codes(&format!("{f} reg [3:0] d; wire #(f(d)) w;")),
        vec!["UN0222"]
    );
    assert_eq!(body_codes(&format!("{g} wire #(g(1)) w;")), vec!["UN0222"]);
    // 評価の打ち切りは「定数でない」とは別の誤り: 終わらない関数は SM0110、終わらない再帰は SM0109。
    let h =
        "function integer h(input integer n); begin h = 0; while (1) h = h + 1; end endfunction";
    assert_eq!(body_codes(&format!("{h} wire #(h(1)) w;")), vec!["SM0110"]);
    assert_eq!(
        body_codes(&format!("{h} wire a, b; and #(1, h(1)) (a, b, b);")),
        vec!["SM0110"]
    );
    let k = "function automatic integer k(input integer n); k = k(n + 1); endfunction";
    assert_eq!(body_codes(&format!("{k} wire #(k(1)) w;")), vec!["SM0109"]);
}

/// 遅延の値の個数 (A.3.1: n 入力・n 出力・tranif は delay2、bufif・MOS・cmos は delay3。
/// ネット・連続代入は delay3)。
#[test]
fn delay_value_counts() {
    assert_eq!(
        body_codes("wire y, a, b; and #(1, 2, 3) g(y, a, b);"),
        vec!["SM0027"]
    );
    assert!(body_codes("wire y, a, b; and #(1, 2) g(y, a, b);").is_empty());
    assert!(body_codes("wire y, a, e; bufif0 #(1, 2, 3) g(y, a, e);").is_empty());
    assert!(body_codes("wire y, a, e; nmos #(1, 2, 3) g(y, a, e);").is_empty());
    assert_eq!(
        body_codes("wire y, a, e; notif1 #(1, 2, 3, 4) g(y, a, e);"),
        vec!["SM0027"]
    );
    assert_eq!(body_codes("wire #(1, 2, 3, 4) w;"), vec!["SM0027"]);
    assert!(body_codes("wire a; wire #(1, 2, 3) w; assign #(4, 5, 6) w = a;").is_empty());
    // HIR: 値の並び (rise, fall, turnoff)
    let l = lower_body("wire a, w; assign #(4, 5, 6) w = a; wire #7 n;");
    let m = l.module("m");
    let d = m.cont_assigns[0].delay.unwrap();
    assert_eq!(d.values().count(), 3);
    assert!(d.fall.is_some() && d.turnoff.is_some());
    let (n, _) = l.decl(m, "n");
    let nd = m.net_attrs(n).unwrap().delay.unwrap();
    assert_eq!(nd.values().count(), 1);
    assert!(nd.fall.is_none());
}

/// 連続代入の 1 文に複数の代入があるとき、強度・遅延は各代入に同じものが付く (§10.3)。
#[test]
fn shared_assign_attrs() {
    let l = lower_body("wire a, b, x, y; assign (weak0, weak1) #3 x = a, y = b;");
    l.assert_clean();
    let m = l.module("m");
    assert_eq!(m.cont_assigns.len(), 2);
    assert_eq!(m.cont_assigns[0].strength, m.cont_assigns[1].strength);
    assert_eq!(m.cont_assigns[0].delay, m.cont_assigns[1].delay);
    assert!(m.cont_assigns[0].delay.is_some());
}

/// TC43 #19 / TC57 (sema の部分): min:typ:max の選択 (§11.11、`TyOptions::delays`)。
/// 既定 typ → 2、min → 1、max → 3。手続きの遅延にも効く [V-107]。
#[test]
fn tc43_19_mintypmax_selection() {
    let src = "module m; reg r; wire a, y; and #(1:2:3) g(y, a, a);\n\
               initial #(1:2:3) r = 1;\nendmodule\n";
    let l = lower(src);
    l.assert_clean();
    let m = l.module("m");
    let pick = |sel: DelaySelect| -> Vec<String> {
        let opts = TyOptions {
            delays: sel,
            ..TyOptions::default()
        };
        let mut cx = TyCx::new(m, &l.interner, &NoHier, opts);
        typeck_module(&mut cx);
        assert!(cx.diagnostics().is_empty());
        let mut out = Vec::new();
        // ゲートの遅延
        let gd = m.gates[0].delay.unwrap().rise;
        out.push(chosen_lit(&l, &cx, gd));
        // 手続きの遅延
        for s in m.stmts.iter() {
            if let StmtKind::Timed {
                control: Timing::Delay(e),
                ..
            } = &s.kind
            {
                out.push(chosen_lit(&l, &cx, *e));
            }
        }
        out
    };
    assert_eq!(pick(DelaySelect::Typ), vec!["2", "2"]);
    assert_eq!(pick(DelaySelect::Min), vec!["1", "1"]);
    assert_eq!(pick(DelaySelect::Max), vec!["3", "3"]);
    assert_eq!(TyOptions::default().delays, DelaySelect::Typ);
}

/// min:typ:max の式 `e` の選ばれたリテラルの綴り。
fn chosen_lit(l: &Lowered, cx: &TyCx<'_>, e: ExprId) -> String {
    let id = cx.root(e).expect("typed");
    let TExprKind::MinTypMax { chosen } = cx.texpr(id).kind else {
        panic!("not a min:typ:max: {:?}", cx.texpr(id).kind)
    };
    // chosen の元の HIR の式を探す (リテラルの span の綴り)。
    let sp = cx.texpr(chosen).span;
    let text = l.sm.snippet(sp);
    String::from_utf8_lossy(text).trim().to_owned()
}

// ------------------------------------------------------------------------------------------------
// TC43: ゲートの端子 (§28.3、§6.10、m-8)
// ------------------------------------------------------------------------------------------------

/// TC43 #11: 端子の未宣言の識別子は暗黙のネット (§6.10、m-8)。
#[test]
fn tc43_11_implicit_nets_on_terminals() {
    let l = lower_body("and g(y, a, b);");
    l.assert_clean();
    let m = l.module("m");
    for n in ["y", "a", "b"] {
        let (_, d) = l.decl(m, n);
        assert!(d.implicit, "{n}");
        assert_eq!(d.kind, DeclKind::Net(NetKind::Wire));
    }
    assert_eq!(m.gates.len(), 1);
    let g = &m.gates[0];
    assert_eq!(g.kind, GateType::And);
    assert_eq!(g.terminals.len(), 3);
    assert_eq!(g.terminal_role(0), TerminalRole::Output);
    assert_eq!(g.terminal_role(2), TerminalRole::Input);
    // `default_nettype の型 (§22.8)
    let l = lower("`default_nettype tri1\nmodule m; buf (o, i); endmodule\n");
    l.assert_clean();
    let m = l.module("m");
    assert_eq!(l.decl(m, "o").1.kind, DeclKind::Net(NetKind::Tri1));
}

/// TC43 #12: `default_nettype none` なら端子の未宣言の識別子は誤り (SM0005)。
#[test]
fn tc43_12_default_nettype_none() {
    let codes = all_codes("`default_nettype none\nmodule m; and g(y, a, b); endmodule\n");
    assert_eq!(codes, vec!["SM0005", "SM0005", "SM0005"]);
}

/// ゲートの端子の個数 (§28.4〜§28.10、A.3.1)。
#[test]
fn gate_terminal_counts() {
    assert_eq!(body_codes("wire y; and g(y);"), vec!["SM0028"]);
    assert_eq!(body_codes("wire y, a; bufif1 g(y, a);"), vec!["SM0028"]);
    assert_eq!(body_codes("wire y, a, n; cmos g(y, a, n);"), vec!["SM0028"]);
    assert_eq!(body_codes("wire a, b, c; tran g(a, b, c);"), vec!["SM0028"]);
    assert_eq!(body_codes("wire a, b; pullup g(a, b);"), vec!["SM0028"]);
    assert!(body_codes("wire y1, y2, a; not g(y1, y2, a);").is_empty());
    assert!(body_codes("wire y, a, b, c, d; xor g(y, a, b, c, d);").is_empty());
    // 誤りのインスタンスは HIR に入れない
    let l = lower_body("wire y; and g(y);");
    assert!(l.module("m").gates.is_empty());
}

/// buf/not の複数出力 (§28.5): 最後の端子だけが入力。
#[test]
fn nout_terminal_roles() {
    let l = lower_body("wire y1, y2, a; not (y1, y2, a);");
    let g = &l.module("m").gates[0];
    assert_eq!(g.terminal_role(0), TerminalRole::Output);
    assert_eq!(g.terminal_role(1), TerminalRole::Output);
    assert_eq!(g.terminal_role(2), TerminalRole::Input);
    let l = lower_body("wire a, b, c; tranif1 (a, b, c); wire y, d, n, p; rcmos (y, d, n, p);");
    let m = l.module("m");
    assert_eq!(m.gates[0].terminal_role(0), TerminalRole::Inout);
    assert_eq!(m.gates[0].terminal_role(1), TerminalRole::Inout);
    assert_eq!(m.gates[0].terminal_role(2), TerminalRole::Control);
    assert_eq!(m.gates[1].kind, GateType::Rcmos);
    assert!(m.gates[1].kind.is_resistive());
    assert_eq!(m.gates[1].terminal_role(3), TerminalRole::Control);
}

/// 出力・双方向の端子はネットの左辺値 (A.3.3)。変数・式は誤り (SM0029)。入力は式でよい。
#[test]
fn gate_output_must_be_net() {
    assert_eq!(body_codes("reg r; wire a; buf (r, a);"), vec!["SM0029"]);
    assert_eq!(body_codes("wire a, b; tran (a & b, a);"), vec!["SM0029"]);
    assert_eq!(body_codes("reg r; wire a; tran (r, a);"), vec!["SM0029"]);
    assert!(body_codes("wire [3:0] v; wire a, b; and (v[2], a & b, ~a);").is_empty());
    assert!(body_codes("reg r; wire y; buf (y, r);").is_empty());
}

/// 幅が 1 でない端子は警告 SM0127 (最下位のビット。§28.3 記憶)。
#[test]
fn gate_terminal_width_warning() {
    assert_eq!(
        body_codes("wire [3:0] v; wire a; buf (v, a);"),
        vec!["SM0127"]
    );
    assert_eq!(
        body_codes("wire y; wire [1:0] a; and (y, a, a);"),
        vec!["SM0127", "SM0127"]
    );
}

/// ゲートのインスタンスの名前はモジュールの名前空間 (§3.13): 重複は SM0003。
#[test]
fn gate_name_conflicts() {
    assert_eq!(
        body_codes("wire y, a; buf g(y, a); wire g;"),
        vec!["SM0003"]
    );
    assert_eq!(body_codes("wire g, y, a; buf g(y, a);"), vec!["SM0003"]);
    assert_eq!(
        body_codes("wire y, a; buf g(y, a); not g(y, a);"),
        vec!["SM0003"]
    );
    // ゲートの名前を端子に書いても暗黙のネットにしない
    assert_eq!(body_codes("wire a; buf g(g, a);"), vec!["SM0003"]);
}

/// ゲートの配列は M2b (UN0204 のまま、HIR に入れない)。
#[test]
fn gate_array_still_un() {
    let l = lower_body("wire [3:0] y, a; buf g[3:0] (y, a);");
    assert_eq!(l.errors(), vec!["UN0204"]);
    assert!(l.module("m").gates.is_empty());
}

// ------------------------------------------------------------------------------------------------
// TC43: 手続き的連続代入 (§10.6、§6.21、m-18)
// ------------------------------------------------------------------------------------------------

/// TC43 #13: 変数のビット選択の force は誤り (§10.6.2)。
#[test]
fn tc43_13_force_var_select_is_error() {
    assert_eq!(
        body_errors("reg [3:0] r4; initial force r4[1] = 1;"),
        vec!["SM0030"]
    );
    assert_eq!(
        body_errors("reg [3:0] r4; initial release r4[3:2];"),
        vec!["SM0030"]
    );
}

/// TC43 #14: 右辺の automatic 変数は誤り (§6.21、m-18)。左辺も。
#[test]
fn tc43_14_automatic_in_force() {
    assert_eq!(
        body_errors("wire w; task automatic t; reg x; force w = x; endtask"),
        vec!["SM0031"]
    );
    assert_eq!(
        body_errors("task automatic t; reg x; assign x = 1; endtask"),
        vec!["SM0031"]
    );
}

/// TC43 #15: 手続きの `assign` の左辺がネットなら誤り (§10.6.1)。選択・配列の要素も誤り。
#[test]
fn tc43_15_proc_assign_net_is_error() {
    assert_eq!(body_errors("wire w; initial assign w = 1;"), vec!["SM0030"]);
    assert_eq!(
        body_errors("reg [3:0] r; initial assign r[0] = 1;"),
        vec!["SM0030"]
    );
    assert_eq!(
        body_errors("reg [3:0] m [0:3]; initial assign m[1] = 1;"),
        vec!["SM0030"]
    );
    assert_eq!(body_errors("wire w; initial deassign w;"), vec!["SM0030"]);
    assert_eq!(
        body_errors("parameter P = 1; initial force P = 1;"),
        vec!["SM0030"]
    );
}

/// 正しい force/release/assign/deassign の HIR (§10.6)。
#[test]
fn proc_cont_hir_ok() {
    let l = lower_body(
        "reg r; reg [3:0] q; wire w; wire [7:0] bus; integer i;\n\
         initial begin\n\
           assign r = 1; deassign r; assign {r, q} = 5'h3;\n\
           force w = r; force bus[3:0] = q; force {w, bus[7]} = 2'b10; force r = 0;\n\
           release w; release bus[3:0]; release r;\n\
         end",
    );
    l.assert_clean();
    let m = l.module("m");
    let kinds: Vec<_> = m
        .stmts
        .iter()
        .filter_map(|s| match s.kind {
            StmtKind::ProcCont { kind, .. } => Some(("set", kind)),
            StmtKind::ProcContEnd { kind, .. } => Some(("end", kind)),
            _ => None,
        })
        .collect();
    use ProcContKind::*;
    assert_eq!(
        kinds,
        vec![
            ("set", Assign),
            ("end", Assign),
            ("set", Assign),
            ("set", Force),
            ("set", Force),
            ("set", Force),
            ("set", Force),
            ("end", Force),
            ("end", Force),
            ("end", Force),
        ]
    );
    // 型検査も通る
    with_typeck(&l, "m", |cx| {
        assert!(ty_codes(cx).is_empty(), "{:?}", ty_codes(cx))
    });
}

/// force の対象のネットの選択は定数だけ (§10.6.2、SM0126)。unpacked 配列の全体は不可 (SM0102)。
#[test]
fn force_target_types() {
    assert_eq!(
        body_errors("wire [7:0] bus; integer i; initial force bus[i] = 1;"),
        vec!["SM0126"]
    );
    assert!(body_errors("wire [7:0] bus; parameter I = 2; initial force bus[I] = 1;").is_empty());
    assert_eq!(
        body_errors("reg [7:0] mem [0:3]; initial force mem = 0;"),
        vec!["SM0102"]
    );
    // 右辺は左辺の型への代入の文脈で型付けする
    let l = lower_body("reg [7:0] r; reg [3:0] q; initial force r = q;");
    with_typeck(&l, "m", |cx| {
        let rhs = cx
            .module
            .stmts
            .iter()
            .find_map(|s| match s.kind {
                StmtKind::ProcCont { rhs, .. } => Some(rhs),
                _ => None,
            })
            .unwrap();
        let id = cx.root(rhs).unwrap();
        assert_eq!(texpr_str(cx, &l.interner, id), "zext:u8(q:u4)");
    });
}

/// 関数は手続き的連続代入を含められない (SM0034。1364-2005 §10.4.4 記憶、[要VCS確認 V-121])。
/// 定数関数として呼んでも重ねて SM0108 にしない。タスクの中は良い。
#[test]
fn proc_cont_in_function() {
    let errs = body_errors(
        "function integer f(input integer x); begin f = x; force f = 1; end endfunction\n\
         parameter P = f(1);",
    );
    assert_eq!(errs, vec!["SM0034"]);
    let errs = body_errors(
        "reg r; wire w;\n\
         function integer g(input integer x); begin g = x; assign r = 1; deassign r;\n\
         force w = 1; release w; end endfunction",
    );
    assert_eq!(errs, vec!["SM0034", "SM0034", "SM0034", "SM0034"]);
    assert!(
        body_errors("reg r; wire w; task t; begin force w = 1; assign r = 1; end endtask")
            .is_empty()
    );
}

/// force の対象の変数の配列の要素は誤り (§10.6.2、SM0030。メッセージに配列の要素を含む)。
#[test]
fn force_var_array_element() {
    let l = lower_body("reg [3:0] mem [0:3]; initial force mem[1] = 0;");
    assert_eq!(l.errors(), vec!["SM0030"]);
    assert!(
        l.diags[0].message.contains("array element"),
        "{}",
        l.dump_diags()
    );
}

/// `@*` の対象に force の右辺が入る (§9.4.2.2) ことの確認として、automatic の変化待ちの検出が
/// 手続き的連続代入の右辺を見る (UN0212)。
#[test]
fn implicit_wait_sees_proc_cont() {
    let l = lower_body("wire w; task automatic t; reg x; @* force w = x; endtask");
    // 右辺の automatic は SM0031、@* の対象としても UN0212
    let mut e = l.errors();
    e.sort_unstable();
    assert_eq!(e, vec!["SM0031", "UN0212"]);
}

// ------------------------------------------------------------------------------------------------
// TC43: inout の接続 (§23.3.3)、vectored/scalared (§6.9.2)、%v (§21.2.1.5)
// ------------------------------------------------------------------------------------------------

/// TC43 #16 / TC36 #6, #7: inout の実引数。式は SM0018 (従来)、変数は SM0125、定数でない選択は
/// M2 の制限 UN0223。名前・定数の選択・連結は良い。
#[test]
fn tc43_16_inout_actuals() {
    let src = "module c(inout p); endmodule\n\
               module m; wire a, b; wire [3:0] bus; reg r; integer i;\n\
               c u1(.p(a)); c u2(.p(bus[1])); c u3(.p({a, b})); c u4(.p(a & b));\n\
               c u5(.p(r)); c u6(.p(bus[i])); c u7(.p(bus[f(2)]));\n\
               function integer f(input integer x); f = x + 1; endfunction\nendmodule\n";
    let l = lower(src);
    l.assert_clean();
    let m = l.module("m");
    let mut cx = TyCx::new(m, &l.interner, &NoHier, TyOptions::default());
    typeck_module(&mut cx);
    let mut per = Vec::new();
    for inst in &m.instances {
        let Conns::Named(v) = &inst.ports else {
            panic!()
        };
        let e = v[0].expr.unwrap();
        let before = cx.diagnostics().len();
        typeck_port_conn(&mut cx, e, svsim_mir::VType::LOGIC1, PortDir::Inout);
        let c: Vec<&str> = cx.diagnostics()[before..]
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| d.code.unwrap().0)
            .collect();
        per.push(c);
    }
    assert_eq!(
        per,
        vec![
            vec![],
            vec![],
            vec![],
            vec!["SM0018"],
            vec!["SM0125"],
            vec!["UN0223"],
            // 定数関数かもしれない添字は elab が畳み込む (M2-T14b)。
            vec![],
        ]
    );
}

/// TC43 #17: `vectored`/`scalared` は読んで無視 (診断なし)。HIR に残す。範囲が無ければ警告 SM0033。
#[test]
fn tc43_17_vectored_scalared() {
    let l = lower_body("wire vectored [7:0] v; wire scalared [7:0] s; tri scalared [1:0] t;");
    l.assert_clean();
    let m = l.module("m");
    let (v, _) = l.decl(m, "v");
    let (s, _) = l.decl(m, "s");
    assert_eq!(m.net_attrs(v).unwrap().vectoring, Some(Vectoring::Vectored));
    assert_eq!(m.net_attrs(s).unwrap().vectoring, Some(Vectoring::Scalared));
    assert_eq!(body_codes("wire vectored w;"), vec!["SM0033"]);
}

/// TC43 #18: `$display("%v", w)` は診断なし。`%u` は UN0218 のまま (m-23)。
#[test]
fn tc43_18_percent_v() {
    assert!(body_codes("wire w; initial $display(\"%v\", w);").is_empty());
    assert!(body_codes("wire [3:0] w; initial $strobe(\"%v %b\", w, w);").is_empty());
    assert_eq!(
        body_codes("wire w; initial $display(\"%u\", w);"),
        vec!["UN0218"]
    );
}

// ------------------------------------------------------------------------------------------------
// ネットの型 (§6.6、§6.7) と inout ポート (§23.2.2)
// ------------------------------------------------------------------------------------------------

/// 全ネット型が HIR に残る (UN0201 を出さない)。ポートのネット型も。
#[test]
fn all_net_kinds() {
    let l = lower(
        "module m(inout tri1 p, output wor q); wand a; wor b; tri0 c; tri1 d; trireg e;\n\
         supply0 f; supply1 g; triand h; trior i; uwire j; tri k; endmodule\n",
    );
    l.assert_clean();
    let m = l.module("m");
    let want = [
        ("p", NetKind::Tri1),
        ("q", NetKind::Wor),
        ("a", NetKind::Wand),
        ("b", NetKind::Wor),
        ("c", NetKind::Tri0),
        ("d", NetKind::Tri1),
        ("e", NetKind::Trireg),
        ("f", NetKind::Supply0),
        ("g", NetKind::Supply1),
        ("h", NetKind::Triand),
        ("i", NetKind::Trior),
        ("j", NetKind::Uwire),
        ("k", NetKind::Tri),
    ];
    for (n, k) in want {
        assert_eq!(l.decl(m, n).1.kind, DeclKind::Net(k), "{n}");
    }
    assert_eq!(m.ports[0].dir, PortDir::Inout);
    assert_eq!(NetKind::Trireg.keyword(), "trireg");
}

/// §23.2.2.4 (記憶): 既定値を書けるのは input ポートだけ。inout は SM0035 (M2-T16a)。方向を引き継いだ inout も。
/// output の `= 式` は変数の初期値 (A.2.1.2)。
#[test]
fn inout_port_default_is_an_error() {
    let codes = |s: &str| lower(s).codes();
    assert_eq!(
        codes("module m(inout [3:0] x, y = 1); endmodule\n"),
        ["SM0035"]
    );
    assert_eq!(
        codes("module m(inout x = 1, input y); endmodule\n"),
        ["SM0035"]
    );
    assert!(codes("module m(inout x, input y = 1, output reg z = 1); endmodule\n").is_empty());
}

/// 非 ANSI の inout ポートと、ネットの宣言の付加情報の順 (宣言の昇順で引ける)。
#[test]
fn nonansi_inout_and_net_attrs_order() {
    let l = lower("module m(a, b); inout a; inout [3:0] b; wire #2 b; wire #1 a; endmodule\n");
    l.assert_clean();
    let m = l.module("m");
    let (a, _) = l.decl(m, "a");
    let (b, _) = l.decl(m, "b");
    assert!(m.net_attrs(a).unwrap().delay.is_some());
    assert!(m.net_attrs(b).unwrap().delay.is_some());
    assert!(m.net_attrs.windows(2).all(|w| w[0].decl < w[1].decl));
    assert_eq!(
        m.ports.iter().filter(|p| p.dir == PortDir::Inout).count(),
        2
    );
}

/// 宣言の代入のあるネットの遅延は、ネットの遅延として HIR に残る (§6.7、§10.3.1 記憶)。
#[test]
fn net_decl_assign_delay() {
    let l = lower_body("wire a; wire #3 w = a;");
    l.assert_clean();
    let m = l.module("m");
    let (w, d) = l.decl(m, "w");
    assert!(d.init.is_some());
    assert!(m.net_attrs(w).unwrap().delay.is_some());
    assert!(m.cont_assigns.is_empty());
}
