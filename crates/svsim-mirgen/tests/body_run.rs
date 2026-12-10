//! 本体の下ろし方の意味論のテスト (M1-T14c): 小さなソースを mirgen (本体まで) → 検証器 → インタプリタで
//! 実行し、規格から導いた出力と比べる (test-plan TC43 の E-n、TC42、TC46 の値の欄)。

mod design_util;

use design_util::*;

/// ソースを本体まで通し、検証器を通して実行した標準出力 (`$finish` の行を除く)。
fn run(src: &str) -> String {
    let g = gen_full(src);
    g.assert_verified();
    let (out, _) = run_design(&g, &[]);
    out.lines()
        .filter(|l| !l.starts_with("$finish called at"))
        .map(|l| format!("{l}\n"))
        .collect()
}

fn module(body: &str) -> String {
    format!("`timescale 1ns/1ns\nmodule top;\n{body}\nendmodule\n")
}

/// §10.4.2: NBA は右辺をその場で評価し、スロットの NBA 領域で書く (E-1)。
#[test]
fn e1_nba_swap() {
    let s = module(
        "reg a = 0, b = 1;
         initial begin a <= b; b <= a; #1 $display(\"%b%b\", a, b); end",
    );
    assert_eq!(run(&s), "10\n");
}

/// §4.5: `#0` の後もまだ NBA の前 (E-2)。
#[test]
fn e2_zero_delay_before_nba() {
    let s = module(
        "reg a;
         initial begin a = 0; a <= 1; $display(\"%b\", a); #0 $display(\"%b\", a); #1 $display(\"%b\", a); end",
    );
    assert_eq!(run(&s), "0\n0\n1\n");
}

/// §21.2.2: `$strobe` は Postponed の値 (E-3)。
#[test]
fn e3_strobe_postponed() {
    let s = module(
        "reg a;
         initial begin a = 0; a <= 1; $display(\"d=%b\", a); $strobe(\"s=%b\", a); end",
    );
    assert_eq!(run(&s), "d=0\ns=1\n");
}

/// §21.2.3: `$monitor` は値が変わったスロットだけ表示し、`$time` は比較しない (E-4、N-20)。
#[test]
fn e4_monitor() {
    let s = module(
        "reg a;
         initial begin $monitor(\"%0t a=%b\", $time, a); a = 0; #5 a = 1; a = 0; a = 1; #5 a = 1; #5 $finish; end",
    );
    assert_eq!(run(&s), "0 a=0\n5 a=1\n");
}

/// §9.4.5: 代入内遅延の右辺はその場の値 (E-5、E-6)。
#[test]
fn e5_e6_intra_assignment_delay() {
    let s = module(
        "reg a, b;
         initial begin a = 1; b = #5 a; $display(\"%0t %b\", $time, b); end
         initial #2 a = 0;",
    );
    assert_eq!(run(&s), "5 1\n");
    let s = module(
        "reg a, b;
         initial begin a = 1; b <= #5 a; #2 a = 0; #4 $display(\"%b\", b); end",
    );
    assert_eq!(run(&s), "1\n");
}

/// §9.4.2.2: `@*` は右辺と左辺の添字の信号を待つ (E-7、E-8、R-27)。
#[test]
fn e7_e8_implicit_sensitivity() {
    let s = module(
        "reg [3:0] v; reg [1:0] i; reg y;
         always @* y = v[i];
         initial begin v = 4'b0101; i = 0; #1 $display(\"%b\", y); i = 1; #1 $display(\"%b\", y);
           v = 4'b0111; #1 $display(\"%b\", y); end",
    );
    assert_eq!(run(&s), "1\n0\n1\n");
    let s = module(
        "reg [3:0] o; reg [1:0] sel; reg d;
         always @* begin o = 4'b0; o[sel] = d; end
         initial begin d = 1; sel = 0; #1 $display(\"%b\", o); sel = 2; #1 $display(\"%b\", o); end",
    );
    assert_eq!(run(&s), "0001\n0100\n");
}

/// §10.4.2: NBA の左辺の添字は予約したときの値 (E-9)。
#[test]
fn e9_nba_index_at_schedule() {
    let s = module(
        "reg [1:0] m = 0; integer i;
         initial begin i = 0; m[i] <= 1'b1; i = 1; #1 $display(\"%b\", m); end",
    );
    assert_eq!(run(&s), "01\n");
}

/// §12.7.2: X/Z と負の回数は 0 回、回数は入口で 1 回だけ評価 (E-10)。
#[test]
fn e10_repeat_counts() {
    let s = module(
        "integer n; integer k;
         initial begin
           repeat (1'bx) $display(\"x\");
           repeat (-1) $display(\"neg\");
           n = 3; k = 0;
           repeat (n) begin n = n + 10; k = k + 1; end
           $display(\"%0d %0d\", k, n);
         end",
    );
    assert_eq!(run(&s), "3 33\n");
}

/// §12.5、§12.4: case は `===` で比べ、if の X は偽 (E-11、E-12)。
#[test]
fn e11_e12_case_if_x() {
    let s = module(
        "initial begin
           case (2'bx0) 2'b00: $display(\"a\"); 2'bx0: $display(\"b\"); default: $display(\"c\"); endcase
           if (1'bx) $display(\"t\"); else $display(\"e\");
           casez (4'b1011) 4'b0???: $display(\"z0\"); 4'b1?1?: $display(\"z1\"); endcase
         end",
    );
    assert_eq!(run(&s), "b\ne\nz1\n");
}

/// §11.5.1: 範囲外・X の添字の読み出しは X、書き込みは無視 (E-13)。
#[test]
fn e13_out_of_range_select() {
    let s = module(
        "reg [7:0] v = 8'hff; reg [3:0] ix = 4'bx;
         initial begin
           $display(\"%b %b %b\", v[ix], v[9], v[9:6]);
           v[ix] = 0; v[9] = 0; $display(\"%h\", v);
         end",
    );
    assert_eq!(run(&s), "x x xx11\nff\n");
}

/// §11.4.11: 条件が X なら両方の枝のビットごとの合成 (E-20)。§11.4.7 の X (E-21)。
#[test]
fn e20_e21_cond_and_logical_x() {
    let s = module(
        "reg c = 1'bx;
         initial begin
           $display(\"%b\", c ? 4'b1100 : 4'b1010);
           $display(\"%b %b %b %b\", 1'b0 && 1'bx, 1'b1 || 1'bx, 1'bx && 1'b0, 1'bx || 1'b1);
         end",
    );
    assert_eq!(run(&s), "1xx0\n0 1 0 1\n");
}

/// N-3: 選ばれない枝・短絡した右辺の `$random` は呼ばない (E-22)。
#[test]
fn e22_random_not_called() {
    let s = module(
        "integer seed = 5, s0; reg en = 0; reg [31:0] d;
         initial begin
           s0 = seed;
           d = en ? $random(seed) : 0;
           if (0 && ($random(seed) & 1)) ;
           $display(\"%0d\", seed == s0);
           d = 1 ? $random(seed) : 0;
           $display(\"%0d\", seed == s0);
         end",
    );
    assert_eq!(run(&s), "1\n0\n");
}

/// §15.5: 名前付きイベント (E-23)。§9.4.3: wait (E-24)。
#[test]
fn e23_e24_event_and_wait() {
    let s = module(
        "event e; reg done;
         initial #1 -> e;
         initial begin @e $display(\"got %0t\", $time); end
         initial begin wait (done) $display(\"w %0t\", $time); end
         initial begin done = 0; #3 done = 1; #1 wait (done) $display(\"again %0t\", $time); end",
    );
    assert_eq!(run(&s), "got 1\nw 3\nagain 4\n");
}

/// R-26: 初期化子は変化事象を起こさない (E-25)。§10.3.1: ネット宣言の代入 (E-26)。
#[test]
fn e25_e26_init_and_net_decl_assign() {
    let s = module(
        "reg a = 1; reg b = 0, c = 0;
         always @(a) $display(\"chg\");
         wire w = b & c;
         initial begin #1 $display(\"%b\", w); b = 1; c = 1; #1 $display(\"%b\", w); end",
    );
    assert_eq!(run(&s), "0\n1\n");
}

/// TC42 (5): `?:` の条件が X で両方の枝に副作用のある関数 (R-8)。
#[test]
fn tc42_cond_x_with_functions() {
    let s = module(
        "integer cnt; reg c; reg [3:0] y;
         function [3:0] f1(input d); begin cnt = cnt + 1; f1 = 4'b1100; end endfunction
         function [3:0] f2(input d); begin cnt = cnt + 1; f2 = 4'b1010; end endfunction
         initial begin
           cnt = 0; c = 1'bx; y = c ? f1(0) : f2(0); $display(\"%b %0d\", y, cnt);
           cnt = 0; c = 1; y = c ? f1(0) : f2(0); $display(\"%b %0d\", y, cnt);
           cnt = 0; c = 0; y = c ? f1(0) : f2(0); $display(\"%b %0d\", y, cnt);
         end",
    );
    assert_eq!(run(&s), "1xx0 2\n1100 1\n1010 1\n");
}

/// TC46: `&&`/`||` の右辺に副作用があるときの短絡 (§11.4.7、R-8)。
#[test]
fn tc46_short_circuit_with_function() {
    let s = module(
        "integer cnt; reg p; reg y;
         function f(input q); begin cnt = cnt + 1; f = q; end endfunction
         initial begin
           cnt = 0; p = 0; y = p && f(1); $display(\"%b %0d\", y, cnt);
           cnt = 0; p = 1; y = p && f(1); $display(\"%b %0d\", y, cnt);
           cnt = 0; p = 1'bx; y = p && f(0); $display(\"%b %0d\", y, cnt);
           cnt = 0; p = 1; y = p || f(0); $display(\"%b %0d\", y, cnt);
           cnt = 0; p = 0; y = p || f(1); $display(\"%b %0d\", y, cnt);
           cnt = 0; p = 1'bx; y = p || f(1); $display(\"%b %0d\", y, cnt);
         end",
    );
    assert_eq!(run(&s), "0 0\n1 1\n0 1\n1 0\n1 1\n1 1\n");
}

/// 左から右の評価: 後ろの関数が書き換える信号は、呼び出しの前の値で読む。
#[test]
fn left_to_right_with_side_effects() {
    let s = module(
        "integer a; integer r;
         function integer g(input integer x); begin a = a + 10; g = x; end endfunction
         initial begin a = 1; r = a + g(2); $display(\"%0d %0d\", r, a); end",
    );
    assert_eq!(run(&s), "3 11\n");
}

/// TC42 (1): automatic の再帰 (§13.4.2)。
#[test]
fn tc42_recursion() {
    let s = module(
        "function automatic integer f(input integer n);
           if (n <= 0) f = 0; else f = n + f(n - 1);
         endfunction
         function automatic integer g(input integer n);
           integer lv;
           begin lv = n * 2; if (n == 0) g = 0; else g = g(n - 1) + lv; end
         endfunction
         initial $display(\"%0d %0d %0d\", f(10), f(100), g(10));",
    );
    assert_eq!(run(&s), "55 5050 110\n");
}

/// TC42 (2)、(4): automatic タスクの並行呼び出しと、fork の子からの親の automatic 変数 (§9.3.2、Q-2)。
#[test]
fn tc42_auto_task_concurrent_and_fork() {
    let s = module(
        "reg clk = 0; integer r1, r2;
         always #5 clk = ~clk;
         task automatic wait_n(input integer n, input integer id);
           begin repeat (n) @(posedge clk); $display(\"%0t %0d\", $time, id); end
         endtask
         task automatic t(input integer base, output integer sum);
           integer a, b;
           begin
             fork begin #1 a = base + 1; end begin #2 b = base + 2; end join
             sum = a + b;
           end
         endtask
         initial wait_n(3, 1);
         initial wait_n(1, 2);
         initial begin t(10, r1); $display(\"%0t r1=%0d\", $time, r1); end
         initial begin t(100, r2); $display(\"%0t r2=%0d\", $time, r2); end
         initial #30 $finish;",
    );
    assert_eq!(run(&s), "2 r1=23\n2 r2=203\n5 2\n25 1\n");
}

/// N-16: output の書き戻し先の添字は呼び出し時の値 ([要VCS確認 V-40])。幅の違う書き込み先は代入と同じ変換。
#[test]
fn output_place_index_at_call_and_conversion() {
    let s = module(
        "reg [7:0] mem [0:3]; integer i; reg [3:0] narrow; reg [15:0] wide;
         task t(output [7:0] o); begin #2 o = 8'hab; end endtask
         task u(output [7:0] o); o = 8'hcd; endtask
         initial begin
           mem[0] = 0; mem[1] = 0; i = 0;
           fork t(mem[i]); #1 i = 1; join
           $display(\"%h %h\", mem[0], mem[1]);
           u(narrow); u(wide); $display(\"%h %h\", narrow, wide);
         end",
    );
    assert_eq!(run(&s), "ab 00\nd 00cd\n");
}

/// 連結の左辺 (§11.4.12) と、名前付きブロックの中の `%m` (§21.2.1.6)。
#[test]
fn concat_lvalue_and_nested_scope_m() {
    let s = module(
        "reg [3:0] a, b; reg c;
         initial begin : outer
           {c, a, b} = 9'b1_0110_1001;
           $display(\"%b %b %b\", c, a, b);
           $display(\"%m\");
           begin : inner
             $display(\"[%m]\");
             $strobe(\"s %m\");
           end
         end",
    );
    assert_eq!(
        run(&s),
        "1 0110 1001\ntop.outer\n[top.outer.inner]\ns top.outer.inner\n"
    );
}

/// §9.4.2 の形 2: `@(posedge a[i])`、`@(a + b)` (値が変わったときだけ起きる)。
#[test]
fn event_expression_form2() {
    let s = module(
        "reg [3:0] a; integer i; reg [3:0] x, y;
         initial begin a = 0; i = 1; x = 1; y = 2; end
         initial begin @(posedge a[i]) $display(\"pos %0t\", $time); end
         initial begin @(x + y) $display(\"sum %0t\", $time); end
         initial begin #1 a[0] = 1; #1 a[1] = 1; #1 x = 2; y = 1; #1 x = 3; end",
    );
    assert_eq!(run(&s), "pos 2\nsum 4\n");
}

/// 連続代入・ポート接続 (幅の違いの拡張と切り詰め、§23.3.3)、下向きの階層参照。
#[test]
fn ports_and_hier() {
    let s = "`timescale 1ns/1ns
        module child(input [7:0] i, output [3:0] o);
          assign o = i[3:0] + 1;
          reg [7:0] r;
        endmodule
        module top;
          reg [3:0] a; wire [7:0] w;
          child u(.i(a), .o(w));
          initial begin a = 4'd9; #1 $display(\"%h\", w); u.r = 8'h5a; #1 $display(\"%h\", u.r); end
        endmodule";
    assert_eq!(run(s), "0a\n5a\n");
}

/// `for`/`while`/`forever`、`$sformat`、`$display` の空の引数。
#[test]
fn loops_and_sformat() {
    let s = module(
        "integer i, s; reg [8*8:1] str; reg clk;
         initial begin
           s = 0; for (i = 0; i < 4; i = i + 1) s = s + i;
           while (i > 0) i = i - 2;
           $sformat(str, \"v=%0d\", s);
           $display(\"%0s|%0d\", str, i);
           $display(\"a\",, \"b\");
           clk = 0;
           forever begin #1 clk = ~clk; if ($time > 3) $finish; end
         end",
    );
    assert_eq!(run(&s), "v=6|0\na b\n");
}

// ---- M1-T14c-fix ----

/// §6.21: automatic のサブルーチンの中のブロックの局所変数は、ブロックに入るたびに初期化子を実行する
/// (ループの中のブロック、fork の子のブロックも)。
#[test]
fn fix_block_local_init_each_entry() {
    let s = module(
        "task automatic t(input integer n);
           integer a, i;
           begin
             a = n * 2;
             for (i = 0; i < 2; i = i + 1) begin : b
               integer c = a;
               c = c + 1;
               $display(\"c=%0d\", c);
             end
             fork
               begin : f1 integer d = a + 100; d = d + 1; $display(\"d=%0d\", d); end
             join
             fork
               begin : f2 integer d2 = a + 200; $display(\"d2=%0d\", d2); end
             join
           end
         endtask
         initial t(5);",
    );
    assert_eq!(run(&s), "c=11\nc=11\nd=111\nd2=210\n");
}

/// §12.5: 項目に副作用があるときは、一致した項目より後の項目を評価しない。
#[test]
fn fix_case_items_evaluated_in_order() {
    let s = module(
        "integer cnt;
         function integer f(input integer x); begin cnt = cnt + 1; f = x; end endfunction
         initial begin
           cnt = 0;
           case (1) f(1): $display(\"one\"); f(2): $display(\"two\"); endcase
           $display(\"cnt=%0d\", cnt);
           cnt = 0;
           casez (4'b0110) 4'b1???: $display(\"a\"); f(4'b01?0): $display(\"b\"); f(0): $display(\"c\"); endcase
           $display(\"cnt=%0d\", cnt);
           cnt = 0;
           case (7) f(1), f(2): $display(\"x\"); default: $display(\"dflt\"); f(3): $display(\"y\"); endcase
           $display(\"cnt=%0d\", cnt);
         end",
    );
    assert_eq!(run(&s), "one\ncnt=1\nb\ncnt=1\ndflt\ncnt=3\n");
}

/// §9.4.2: 名前付きイベントと単純な信号の混在 `@(e or a)` は形 1 で正しく起きる。
#[test]
fn fix_event_with_named_event() {
    let s = module(
        "event e; reg a;
         initial begin a = 0; #1 -> e; #1 a = 1; end
         initial begin @(e) $display(\"e %0t\", $time); end
         initial begin @(e or a) $display(\"ea %0t\", $time); @(e or a) $display(\"ea %0t\", $time); end",
    );
    assert_eq!(run(&s), "e 1\nea 1\nea 2\n");
}

/// §11.5.1: パラメータの選択で範囲外の部分は X (`P[i]`、`P[i -: 4]`)。
#[test]
fn fix_value_select_out_of_range() {
    let s = module(
        "parameter [7:0] P = 8'hA5; integer i;
         initial begin
           i = 9; $display(\"%b %b\", P[i], P[i -: 4]);
           i = -1; $display(\"%b %b\", P[i], P[i -: 4]);
           i = 2; $display(\"%b %b\", P[i], P[i -: 4]);
           i = 7; $display(\"%b %b\", P[i], P[i -: 4]);
           i = 'bx; $display(\"%b %b\", P[i], P[i -: 4]);
           $display(\"%b\", P[9:6]);
         end",
    );
    assert_eq!(run(&s), "x xx10\nx xxxx\n1 101x\n1 1010\nx xxxx\nxx10\n");
}

/// 左辺の添字に副作用のあるブロッキング代入: 右辺は添字の評価の前の値。
#[test]
fn fix_blocking_lhs_index_effects() {
    let s = module(
        "integer a; reg [7:0] m [0:3];
         function integer g(input integer x); begin a = a + 10; g = x; end endfunction
         initial begin a = 1; m[g(2)] = a; $display(\"%0d %0d\", m[2], a); end",
    );
    assert_eq!(run(&s), "1 11\n");
}

/// inout の引数 (§13.3): 呼び出しの時点の値を渡し、戻ったら書き戻す。幅が違えば代入と同じ変換。
#[test]
fn fix_inout_args() {
    let s = module(
        "reg [7:0] x; reg [3:0] n; reg [7:0] m [0:1]; integer i;
         task inc(inout [7:0] v); v = v + 1; endtask
         task inc2(inout [7:0] v); begin #1 v = v + 2; end endtask
         initial begin
           x = 8'd5; inc(x); $display(\"%0d\", x);
           n = 4'd15; inc(n); $display(\"%0d\", n);
           m[0] = 0; m[1] = 7; i = 1;
           fork inc2(m[i]); #0 i = 0; join
           $display(\"%0d %0d\", m[0], m[1]);
         end",
    );
    assert_eq!(run(&s), "6\n0\n0 9\n");
}

/// `$strobe` の引数の関数 (static の局所変数だけを書く) は Postponed で評価される (§21.2.2、B-2)。
#[test]
fn fix_strobe_with_function() {
    let s = module(
        "integer a;
         function integer g(input integer x); integer k; begin k = x * 2; g = k + 1; end endfunction
         initial begin a = 1; $strobe(\"s=%0d\", g(a)); a = 5; #1 $display(\"done\"); end",
    );
    assert_eq!(run(&s), "s=11\ndone\n");
}
