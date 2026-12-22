//! 黙って誤った値になっていた誤り (M2-FIX1。`docs/milestones/M2/test-report.md` §5.1 の B1〜B4) の E2E。
//!
//! 期待値は、式ごとの (幅, 符号, ビット) とリテラルの部品から、このファイルの中で規格の規則どおりに計算する
//! (シミュレータの crate は使わない)。

use std::fmt::Write as _;
use std::process::{Command, Output};

fn svsim(src: &str) -> Output {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("t.v"), src).unwrap();
    Command::new(env!("CARGO_BIN_EXE_svsim"))
        .current_dir(d.path())
        .args(["run", "t.v"])
        .output()
        .expect("run svsim")
}

/// 実行した標準出力の行。
fn run(src: &str) -> Vec<String> {
    let o = svsim(src);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(0), "{src}\n{err}");
    let s = String::from_utf8(o.stdout).unwrap();
    s.lines().map(str::to_owned).collect()
}

/// `tag|値` の行を期待値と比べ、違うものを全部並べて落とす。
fn check(src: &str, want: &[(String, String)]) {
    let got = run(src);
    let mut bad = String::new();
    for (i, (what, w)) in want.iter().enumerate() {
        let tag = format!("{i}|");
        let g: Vec<&str> = got.iter().filter_map(|l| l.strip_prefix(&tag)).collect();
        if g != [w.as_str()] {
            let _ = writeln!(bad, "{what}: got {g:?}, want {w:?}");
        }
    }
    assert!(bad.is_empty(), "{bad}");
}

// ---------------------------------------------------------------------------------------------
// B1: 式の型の符号 (§11.7、§11.8.1)
// ---------------------------------------------------------------------------------------------

/// 式と、その幅・符号・値 (符号を付ける前のビット)。
struct Ex(&'static str, u32, bool, u128);

impl Ex {
    /// 型どおりに読んだ値 (§11.8.1)。
    fn value(&self) -> i128 {
        if self.2 && (self.3 >> (self.1 - 1)) & 1 == 1 {
            self.3 as i128 - (1i128 << self.1)
        } else {
            self.3 as i128
        }
    }

    /// `%d` の自動の幅 (§21.2.1.3): その型の最大の値の桁数 (符号付きは符号の 1 文字を足す)。
    fn dec_width(&self) -> usize {
        if self.2 {
            (1u128 << (self.1 - 1)).to_string().len() + 1
        } else {
            ((1u128 << self.1) - 1).to_string().len()
        }
    }
}

const DECLS: &str = "
  parameter [7:0] PU = 8'hfe;
  parameter signed [7:0] PS = 8'hfe;
  reg [7:0] r; reg signed [7:0] s; reg c, cx; integer k;
  reg [7:0] mu [0:3]; reg signed [7:0] ms [0:3]; reg [64:0] wide;
  function signed [7:0] fs(input [7:0] a); fs = a; endfunction
  function [7:0] fu(input signed [7:0] a); fu = a; endfunction
";

/// 初期値: r = s = mu[k] = ms[k] = 8'hfe、c = 1、wide は全ビット 1。
const EXPRS: &[Ex] = &[
    Ex("r", 8, false, 0xfe),
    Ex("s", 8, true, 0xfe),
    Ex("$signed(r)", 8, true, 0xfe),
    Ex("$unsigned(s)", 8, false, 0xfe),
    Ex("$signed(8'hfe)", 8, true, 0xfe),
    Ex("$unsigned(-8'sd2)", 8, false, 0xfe),
    Ex("$signed($unsigned(s))", 8, true, 0xfe),
    Ex("$unsigned($signed(r))", 8, false, 0xfe),
    Ex("$signed($unsigned($signed(r)))", 8, true, 0xfe),
    Ex("$unsigned($signed(8'hfe))", 8, false, 0xfe),
    Ex("($signed(r))", 8, true, 0xfe),
    Ex("(($unsigned(s)))", 8, false, 0xfe),
    Ex("+$signed(r)", 8, true, 0xfe),
    Ex("-$signed(r)", 8, true, 0x02),
    Ex("-$unsigned(s)", 8, false, 0x02),
    Ex("~$unsigned(s)", 8, false, 0x01),
    Ex("$signed(+$unsigned(s))", 8, true, 0xfe),
    Ex("c ? $signed(r) : s", 8, true, 0xfe),
    Ex("c ? $signed(r) : r", 8, false, 0xfe),
    Ex("c ? s : $unsigned(s)", 8, false, 0xfe),
    Ex("cx ? $signed(r) : $signed(r)", 8, true, 0xfe),
    Ex("$signed(c ? r : 8'h0)", 8, true, 0xfe),
    Ex("c ? fs(r) : s", 8, true, 0xfe),
    Ex("c ? fs(r) : r", 8, false, 0xfe),
    Ex("$unsigned(c ? fs(r) : s)", 8, false, 0xfe),
    Ex("{$signed(r)}", 8, false, 0xfe),
    Ex("$signed({r})", 8, true, 0xfe),
    Ex("$signed({r[3:0], r[7:4]})", 8, true, 0xef),
    Ex("{2{$signed(r[3:0])}}", 8, false, 0xee),
    Ex("$signed({2{r[3:0]}})", 8, true, 0xee),
    Ex("$signed(r[3:0])", 4, true, 0xe),
    Ex("s[3:0]", 4, false, 0xe),
    Ex("$signed(s[7:4])", 4, true, 0xf),
    Ex("$signed(r[k])", 1, true, 1),
    Ex("($unsigned(s) : $signed(r) : 8'h0)", 8, true, 0xfe),
    Ex("($signed(r) : $unsigned(s) : s)", 8, false, 0xfe),
    Ex("PS", 8, true, 0xfe),
    Ex("PU", 8, false, 0xfe),
    Ex("$signed(PU)", 8, true, 0xfe),
    Ex("$unsigned(PS)", 8, false, 0xfe),
    Ex("$signed(fu(s))", 8, true, 0xfe),
    Ex("$unsigned(fs(r))", 8, false, 0xfe),
    Ex("fs(r)", 8, true, 0xfe),
    Ex("$signed(mu[k])", 8, true, 0xfe),
    Ex("$unsigned(ms[k])", 8, false, 0xfe),
    Ex("$signed(r) + 8'sd1", 8, true, 0xff),
    Ex("$signed(r) + 8'd1", 8, false, 0xff),
    Ex("$unsigned(s) + 8'sd1", 8, false, 0xff),
    Ex("$signed(r) >>> 1", 8, true, 0xff),
    Ex("$unsigned(s) >>> 1", 8, false, 0x7f),
    Ex("$signed(r) == s", 1, false, 1),
    Ex("$signed(wide[63:0])", 64, true, u64::MAX as u128),
    Ex(
        "$unsigned($signed(wide[63:0]))",
        64,
        false,
        u64::MAX as u128,
    ),
    Ex("$signed(wide)", 65, true, (1 << 65) - 1),
    Ex("$unsigned($signed(wide))", 65, false, (1 << 65) - 1),
];

/// 幅 40 の文脈で評価した値 (符号なし 40 ビット。§11.6.1、§11.8.2)。オペランドを式の型の符号で広げてから
/// 演算するので、単項の `-` と `~` は 8 ビットで計算した値の拡張とは違う。
fn ctx40(x: &Ex) -> u128 {
    let m = (1u128 << 40) - 1;
    match x.0 {
        "-$unsigned(s)" => (1 << 40) - 0xfe,
        "~$unsigned(s)" => m - 0xfe,
        _ => x.value() as u128 & m,
    }
}

/// 式の使い手ごとに、値が式の型の符号で読まれるか。`%d` 系 (§21.2.1)、実数への変換 (§6.12.1)、拡張
/// (§11.8.2)、比較・`case` (§11.4.4、§12.5)、`>>>` (§11.4.10)、引数 (§13.4)、連続代入 (§10.3)、force (§10.6.2)。
#[test]
fn signedness_reaches_every_consumer_11_7() {
    let mut want: Vec<(String, String)> = Vec::new();
    let mut body = String::new();
    let mut items = String::new();
    for x in EXPRS {
        let Ex(e, w, signed, _) = *x;
        let v = x.value();
        let mut add = |stmt: &str, val: String| {
            let n = want.len();
            let _ = writeln!(
                body,
                "    {}",
                stmt.replace("TAG", &format!("{n}|")).replace("EXPR", e)
            );
            want.push((format!("{stmt} with {e}"), val));
        };
        let d = v.to_string();
        let e40 = ctx40(x).to_string();
        let pad = format!("{v:>width$}", width = x.dec_width());
        add("$display(\"TAG%0d\", EXPR);", d.clone());
        add("$display(\"TAG%d\", EXPR);", pad.clone());
        add("$display(\"TAG\", EXPR);", pad.clone());
        add("$write(\"TAG\", EXPR, \"\\n\");", pad.clone());
        add("$write(\"TAG%0d\\n\", EXPR);", d.clone());
        add(
            "begin $sformat(str, \"%0d\", EXPR); $display(\"TAG%0s\", str); end",
            d.clone(),
        );
        add(
            "begin $swrite(str, EXPR); $display(\"TAG%0s\", str); end",
            pad.clone(),
        );
        // 後ろの引数に副作用がある。
        add("$display(\"TAG%0d%s\", EXPR, nul(0));", format!("{d}!"));
        let real = format!("{:.1}", v as f64);
        add("$display(\"TAG%.1f\", $itor(EXPR));", real.clone());
        add("$display(\"TAG%.1f\", EXPR);", real.clone());
        add(
            "begin x = EXPR; $display(\"TAG%.1f\", x); end",
            real.clone(),
        );
        add("$display(\"TAG%.1f\", rid(EXPR));", real.clone());
        add("begin rtask(EXPR); $display(\"TAG%.1f\", x); end", real);
        add(
            "$display(\"TAG%.1f\", (EXPR) + 0.5);",
            format!("{:.1}", v as f64 + 0.5),
        );
        add(
            "$display(\"TAG%b\", (EXPR) < 0.0);",
            u8::from(v < 0).to_string(),
        );
        if w < 40 {
            add(
                "begin u40 = EXPR; $display(\"TAG%0d\", u40); end",
                e40.clone(),
            );
            add("$display(\"TAG%0d\", id40(EXPR));", e40.clone());
            add(
                "begin task40(EXPR); $display(\"TAG%0d\", u40); end",
                e40.clone(),
            );
            add(
                "begin u40 <= EXPR; #1 $display(\"TAG%0d\", u40); end",
                e40.clone(),
            );
            // 32 ビットの符号付きの定数との演算: 式が符号なしなら全体が符号なし (§11.8.1)。
            add(
                "$display(\"TAG%b\", (EXPR) < 1);",
                u8::from(v < 1).to_string(),
            );
            add(
                "$display(\"TAG%b\", (EXPR) == -2);",
                u8::from(v == -2).to_string(),
            );
            add(
                "case (EXPR) -2: $display(\"TAGm\"); default: $display(\"TAGd\"); endcase",
                if v == -2 { "m" } else { "d" }.into(),
            );
            add(
                "case (-2) EXPR: $display(\"TAGm\"); default: $display(\"TAGd\"); endcase",
                if v == -2 { "m" } else { "d" }.into(),
            );
            add(
                "begin s40 = (EXPR) >>> 1; $display(\"TAG%0d\", s40); end",
                // 幅 40 の文脈で評価する。
                if signed {
                    (v >> 1).to_string()
                } else {
                    (ctx40(x) >> 1).to_string()
                },
            );
            add(
                "begin force f40 = EXPR; #0 $display(\"TAG%0d\", f40); release f40; end",
                e40.clone(),
            );
            // 連続代入とネットの宣言の代入 (呼び出しのある式も同じ)。
            let k = want.len();
            let _ = writeln!(items, "  wire [39:0] n{k}; assign n{k} = {e};");
            let _ = writeln!(items, "  wire [39:0] n{} = {e};", k + 1);
            let _ = writeln!(items, "  inp #(40) i{k} ({e});");
            let _ = writeln!(body, "    $display(\"{k}|%0d\", n{k});");
            let _ = writeln!(body, "    $display(\"{}|%0d\", n{});", k + 1, k + 1);
            let _ = writeln!(body, "    $display(\"{}|%0d\", i{k}.a);", k + 2);
            want.push((format!("assign with {e}"), e40.clone()));
            want.push((format!("net declaration with {e}"), e40.clone()));
            want.push((format!("port with {e}"), e40.clone()));
        }
    }
    let src = format!(
        "module inp #(parameter W = 8) (input [W-1:0] a); endmodule
module t; {DECLS}
  reg [8*32:1] str; real x; reg [39:0] u40, f40; reg signed [39:0] s40;
  function real rid(input real a); rid = a; endfunction
  function [39:0] id40(input [39:0] a); id40 = a; endfunction
  function [7:0] nul(input a); nul = \"!\"; endfunction
  task rtask(input real a); x = a; endtask
  task task40(input [39:0] a); u40 = a; endtask
{items}
  initial begin
    r = 8'hfe; s = 8'hfe; c = 1; cx = 1'bx; k = 1; wide = ~65'b0;
    mu[1] = 8'hfe; ms[1] = 8'hfe; f40 = 0;
    #1;
{body}
  end
endmodule
"
    );
    check(&src, &want);
}

/// `$strobe`・`$monitor` (§21.2.2、§21.2.3) と `%t` (§21.2.1.3)、遅延 (§9.4.1、§10.3.3)。
#[test]
fn signedness_in_strobe_monitor_time_and_delays() {
    let mut want = Vec::new();
    let mut mods = String::new();
    for (n, x) in EXPRS.iter().enumerate() {
        let (e, v) = (x.0, x.value());
        // `$monitor` は最後の 1 つだけが有効なので、式ごとに時刻を分ける。
        let k = 3 * n;
        let _ = writeln!(
            mods,
            "    #1 $strobe(\"{k}|%0d\", {e});\n    #1 $monitor(\"{}|%0d\", {e});\n    \
             #1 $display(\"{}|%0t\", {e});",
            k + 1,
            k + 2
        );
        want.push((format!("$strobe with {e}"), v.to_string()));
        want.push((format!("$monitor with {e}"), v.to_string()));
        want.push((format!("%0t with {e}"), v.to_string()));
    }
    let src = format!(
        "module t; {DECLS}
  initial begin
    r = 8'hfe; s = 8'hfe; c = 1; cx = 1'bx; k = 1; wide = ~65'b0;
    mu[1] = 8'hfe; ms[1] = 8'hfe;
{mods}
  end
endmodule
"
    );
    check(&src, &want);
    // 符号なしにした負の値は小さい正の遅延。符号付きのままなら起きない遅延になる (§9.4.1)。
    let l = run("module t; reg signed [3:0] s; reg a; wire w; reg n;
      assign #($unsigned(s)) w = a;
      initial begin s = -4'sd6; a = 0; #20 a = 1; n <= #($unsigned(s)) 1;
        #9 $display(\"%0t %b %b\", $time, w, n); #2 $display(\"%0t %b %b\", $time, w, n);
        #($unsigned(s)) $display(\"%0t\", $time); $finish; end
      endmodule");
    assert_eq!(&l[..3], ["29 0 x", "31 1 1", "41"]);
}

/// 定数式 (§11.2.1、§6.20.2): パラメータ・範囲・定数関数でも同じ符号。
#[test]
fn signedness_in_constant_expressions() {
    let mut want = Vec::new();
    let mut src = String::from(
        "module t;\n  parameter [7:0] PU = 8'hfe;\n  parameter signed [7:0] PS = 8'hfe;\n  function signed [39:0] w40(input signed [39:0] a); w40 = a; endfunction\n  function real rl(input real a); rl = a; endfunction\n",
    );
    let mut body = String::new();
    for Ex(e, w, signed, bits) in [
        Ex("$signed(8'hfe)", 8, true, 0xfe),
        Ex("$unsigned(-8'sd2)", 8, false, 0xfe),
        Ex("$signed(PU)", 8, true, 0xfe),
        Ex("$unsigned(PS)", 8, false, 0xfe),
        Ex("$signed($unsigned(PS))", 8, true, 0xfe),
        Ex("$unsigned($signed(PU))", 8, false, 0xfe),
        Ex("(1 ? $signed(PU) : PS)", 8, true, 0xfe),
        Ex("(1 ? $signed(PU) : PU)", 8, false, 0xfe),
        Ex("{$signed(PU)}", 8, false, 0xfe),
        Ex("$signed({PU})", 8, true, 0xfe),
        Ex("$signed(PU[3:0])", 4, true, 0xe),
        Ex("$signed(PU) >>> 1", 8, true, 0xff),
        Ex("(0 : $signed(PU) : 0)", 32, true, 0xffff_fffe),
    ] {
        // min:typ:max は選んだ式だけの型 (§11.11)。
        let x = if e.starts_with("(0 :") {
            Ex(e, 8, true, 0xfe)
        } else {
            Ex(e, w, signed, bits)
        };
        let v = x.value();
        let k = want.len();
        let _ = writeln!(
            src,
            "  parameter A{k} = {e}; localparam signed [39:0] B{k} = {e}; localparam real C{k} = {e};
  localparam D{k} = $itor({e}); localparam E{k} = w40({e}); localparam F{k} = rl({e});
  localparam G{k} = ({e}) < 1; localparam H{k} = ({e}) * 1.5;"
        );
        let _ = writeln!(
            body,
            "    $display(\"{k}|%0d %0d %.1f %.1f %0d %.1f %b %.1f\", A{k}, B{k}, C{k}, D{k}, E{k}, F{k}, G{k}, H{k});"
        );
        let f = v as f64;
        want.push((
            e.to_string(),
            format!(
                "{v} {v} {f:.1} {f:.1} {v} {f:.1} {} {:.1}",
                u8::from(v < 1),
                f * 1.5
            ),
        ));
    }
    let src = format!("{src}  initial begin\n{body}  end\nendmodule\n");
    check(&src, &want);
}

/// ポートの両側の符号が違うとき (§23.3.3)、それぞれの側では自分の宣言の符号で読む。格納を 1 つにまとめる
/// 接続 (名前だけ)、まとめない接続 (式・選択)、階層名 (§23.6)、変数のポートを全部見る。
#[test]
fn port_signedness_is_per_side() {
    let child = |name: &str, sg: &str| {
        format!(
            "module {name}(input {sg} [7:0] a, output {sg} [7:0] o, output reg {sg} [7:0] q, inout {sg} [7:0] io);
  reg [39:0] w; reg [7:0] n;
  assign o = a; initial #0 q = a;
  initial begin #1 n = a; w = a;
    $display(\"%m|%0d %0d %0d %0d %0d %.1f %.1f %.1f %0d %b\", a, o, q, io, $signed(a), $itor(a), $itor(q), 0.0 + io, w, a < 8'sd1);
    $strobe(\"%m.s|%0d %0d\", a, q); #($time) ;
  end
  initial begin #5; #(a & 8'h83) $display(\"%m.d|%0t\", $time); end
endmodule\n"
        )
    };
    let src = format!(
        "{}{}module t; wire [7:0] u = 8'hfe, ou, qu, iu = 8'hfd; wire signed [7:0] s = 8'hfe, os, qs, is = 8'hfd;
  reg [7:0] ru; reg signed [7:0] rs; wire [7:0] ou2, qu2, ou3, qu3, ou4, qu4;
  cs a(u, ou, qu, iu); cu b(s, os, qs, is); cs c(ru, ou2, qu2, iu); cu d(rs, ou3, qu3, iu); cs e(u + 8'd0, ou4, qu4, iu);
  initial begin ru = 8'hfe; rs = 8'hfe;
    #2 $display(\"t|%0d %0d %0d %0d %0d %0d\", ou, qu, iu, os, qs, is);
    $display(\"h|%0d %0d %0d %0d %0d %0d\", a.a, a.o, a.q, b.a, b.o, b.q);
    $display(\"r|%.1f %.1f\", $itor(a.a), $itor(b.a));
    $monitor(\"m|%0d %0d %0d\", a.a, b.a, u);
  end
endmodule\n",
        child("cs", "signed"),
        child("cu", "")
    );
    let got = run(&src);
    let mut want: Vec<String> = [
        "t|254 254 253 -2 -2 -3",
        "h|-2 -2 -2 254 254 254",
        "r|-2.0 254.0",
        "m|-2 254 254",
    ]
    .map(String::from)
    .to_vec();
    for i in ["a", "c", "e"] {
        want.push(format!(
            "t.{i}|-2 -2 -2 -3 -2 -2.0 -2.0 -3.0 {} 1",
            (1u64 << 40) - 2
        ));
        want.push(format!("t.{i}.s|-2 -2"));
    }
    for i in ["b", "d"] {
        want.push(format!("t.{i}|254 254 254 253 -2 254.0 254.0 253.0 254 0"));
        want.push(format!("t.{i}.s|254 254"));
    }
    for w in &want {
        assert!(got.contains(w), "missing {w:?} in {got:#?}");
    }
    // `a & 8'h83` はどちらの側も符号なしの 0x82 (相手は符号なし)。
    for i in ["a", "b", "c", "d", "e"] {
        assert!(got.contains(&format!("t.{i}.d|135")), "{i} {got:#?}");
    }
}

// ---------------------------------------------------------------------------------------------
// B2: 部品がばらばらの基数付きの数値 (§5.7.1、§22.5.1)
// ---------------------------------------------------------------------------------------------

/// 基数付きの数値を幅 40 の変数に代入した値 (`%b`)。§5.7.1: 桁を並べ、サイズで切るか、0 (最上位が x/z なら
/// その値) で埋める。サイズが無ければ 32 ビットで、最上位が x/z なら文脈の幅まで続く。代入の拡張は式の符号で行う。
/// `param` なら、型の無い `localparam` を通した値 (幅は 32 ビットに決まってから広がる。§6.20.2)。
fn expected40(size: Option<usize>, base: &str, digits: &str, param: bool) -> String {
    let signed = base.len() == 2;
    let radix = base.to_ascii_lowercase().chars().last().unwrap();
    let ds: Vec<char> = digits
        .to_ascii_lowercase()
        .chars()
        .filter(|c| *c != '_')
        .map(|c| if c == '?' { 'z' } else { c })
        .collect();
    let mut bits: String = if radix == 'd' {
        match ds[0] {
            c @ ('x' | 'z') => c.to_string(),
            _ => format!(
                "{:b}",
                ds.iter().collect::<String>().parse::<u64>().unwrap()
            ),
        }
    } else {
        let n = match radix {
            'b' => 1,
            'o' => 3,
            _ => 4,
        };
        ds.iter()
            .map(|c| match c.to_digit(16) {
                Some(v) => format!("{v:0n$b}"),
                None => c.to_string().repeat(n),
            })
            .collect()
    };
    let grow = |bits: &str, w: usize, fill: char| {
        let pad = w.saturating_sub(bits.len());
        let s = fill.to_string().repeat(pad) + bits;
        s[s.len() - w..].to_string()
    };
    let top = bits.chars().next().unwrap();
    let xz = matches!(top, 'x' | 'z');
    let w = size.unwrap_or(32);
    bits = grow(&bits, w, if xz { top } else { '0' });
    let top = bits.chars().next().unwrap();
    let fill = if signed || (size.is_none() && !param && matches!(top, 'x' | 'z')) {
        top
    } else {
        '0'
    };
    grow(&bits, 40, fill)
}

/// 大きさ・基数・桁をどう分けて書いても (マクロ、入れ子、引数、連結 ` `` `、空白・改行・コメント)、続けて
/// 書いたものと同じ値になる。実行時の式・`parameter`・`localparam` の範囲・`case` の項目で見る。
#[test]
fn split_based_numbers_have_the_value_of_the_joined_text_5_7_1() {
    let digits: &[(&str, &[&str])] = &[
        ("b", &["1010", "10xz", "x", "z01", "1_0", "?", "1?0", "0"]),
        ("o", &["17", "7x", "1_7", "x7"]),
        ("d", &["12", "200", "x", "7", "1_2"]),
        // `1e5` は実数、`1f` は 2 トークン、`12` は整数、`ff` は識別子に見える。
        (
            "h",
            &[
                "1F", "ff", "1e5", "12", "9x", "f1f", "3e1_2", "x1", "1x2z", "0a0b", "?f",
            ],
        ),
    ];
    let mut defs = String::from(
        "`define EMPTY
`define ID(x) x
`define SB(w,b,v) w'b v
`define SO(w,b,v) w'o v
`define SD(w,b,v) w'd v
`define SH(w,b,v) w'h v
`define CB(w,v) w'b``v
`define CO(w,v) w'o``v
`define CD(w,v) w'd``v
`define CH(w,v) w'h``v
`define P2(w,b,v) w``'b``v
`define P3(w,b,v) w'``b``v
`define NEST(w,b,v) `P3(w,b,v)
`define NEST2(w,b,v) `ID(`NEST(w,b,`ID(v)))
",
    );
    let (mut mods, mut body) = (String::new(), String::new());
    let mut want = Vec::new();
    let mut id = 0;
    for (b, list) in digits {
        let ub = b.to_ascii_uppercase();
        for d in *list {
            for sized in [Some(8usize), Some(5), Some(24), None] {
                for sign in ["", "s"] {
                    let base = format!("{sign}{b}");
                    let w = sized.map(|w| w.to_string()).unwrap_or_default();
                    id += 1;
                    let _ = write!(
                        defs,
                        "`define W{id} {w}\n`define D{id} {d}\n`define B{id} '{base}\n`define L{id} {base}\n\
                         `define LD{id} {base}{d}\n`define BD{id} '{base}{d}\n`define WB{id} {w}'{base}\n\
                         `define A{id} {w}'{base}{d}\n`define WN{id} `W{id}\n`define DN{id} `ID(`D{id})\n\
                         `define DC{id} {d} // comment\n"
                    );
                    let mut forms = vec![
                        format!("{w}'{base}{d}"),
                        format!("{w} '{base} {d}"),
                        format!("{w}\n'{base} /* c */\n{d}"),
                        format!("{w} /**/ '{base} // c\n {d}"),
                        format!("`W{id}'{base}{d}"),
                        format!("`W{id} '{base} {d}"),
                        format!("`WN{id}'{base}{d}"),
                        format!("{w}'{base}`D{id}"),
                        format!("{w}'{base} `D{id}"),
                        format!("{w}'{base}`DN{id}"),
                        format!("{w}'{base} `EMPTY `D{id}"),
                        format!("{w}'{base}`DC{id}\n"),
                        format!("`W{id}'{base}`D{id}"),
                        format!("`W{id} '{base}\n`DN{id}"),
                        format!("{w}'`L{id} {d}"),
                        format!("{w}'`L{id}`D{id}"),
                        format!("{w}'`L{id} `D{id}"),
                        format!("{w}'`LD{id}"),
                        format!("`W{id}'`LD{id}"),
                        format!("{w}`B{id} {d}"),
                        format!("`W{id}`B{id}`D{id}"),
                        format!("{w}`BD{id}"),
                        format!("`W{id} `BD{id}"),
                        format!("`WB{id} {d}"),
                        format!("`WB{id}`D{id}"),
                        format!("`A{id}"),
                        format!("`ID(`A{id})"),
                        format!("`ID({w}'{base})`ID({d})"),
                    ];
                    if sized.is_some() {
                        for m in ["P3", "NEST", "NEST2"] {
                            forms.push(format!("`{m}({w},{base},{d})"));
                            forms.push(format!("`{m}(`W{id},{base},{d})"));
                        }
                        if sign.is_empty() {
                            // 仮引数の名前 `b` は、本体の `'b`・`'d` の中では置き換わらない。
                            forms.push(format!("`S{ub}({w},0,{d})"));
                            forms.push(format!("`S{ub}(`W{id},0,`D{id})"));
                            forms.push(format!("`C{ub}({w},{d})"));
                            forms.push(format!("`C{ub}(`W{id},{d})"));
                            if *b == "b" {
                                forms.push(format!("`P2({w},0,{d})"));
                            }
                        }
                    }
                    if sign == "s" && d.starts_with('?') {
                        // `` 8'`L ?`` (`L` が `sb`) の `?` は条件演算子と区別できないので誤りになる。
                        forms.retain(|f| !f.contains("'`L"));
                    }
                    let e = expected40(sized, &base, d, false);
                    let q = expected40(sized, &base, d, true);
                    for f in forms {
                        let k = want.len();
                        let _ = writeln!(
                            mods,
                            "module m{k}; reg [39:0] r; parameter [39:0] P = {f}; localparam Q = {f};
  initial begin r = {f}; #{k} $write(\"{k}|%b %b\", r, P); r = Q; $write(\" %b\", r);
    r = 0; r <= {f}; #0 ; case (40'b{e}) {f}: $write(\" m\"); default: $write(\" d\"); endcase $display; end
endmodule"
                        );
                        let _ = writeln!(body, "  m{k} u{k}();");
                        // `case` は 40 ビットの符号なしの比較なので、符号付きの拡張はしない。
                        let c = expected40(sized, b, d, false) == e;
                        want.push((
                            format!("{f:?}"),
                            format!("{e} {e} {q} {}", if c { "m" } else { "d" }),
                        ));
                    }
                }
            }
        }
    }
    assert!(want.len() > 5000, "{}", want.len());
    let src = format!("{defs}{mods}module t;\n{body}endmodule\n");
    check(&src, &want);
    // `svsim preprocess` の出力を読み直しても同じ値 (部品の間に空白が入らない)。
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("t.v"), &src).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_svsim"))
        .current_dir(d.path())
        .args(["preprocess", "t.v"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0));
    let text = String::from_utf8(o.stdout).unwrap();
    assert!(!text.contains('`'));
    check(&text, &want);
}

/// `lit` を使った設計の診断 (終了コード 1 を確かめる)。
fn diag(defs: &str, lit: &str) -> String {
    let o = svsim(&format!(
        "{defs}\nmodule t; integer i; parameter W = 8;\ninitial begin i = {lit}; $display(\"%0d\", i); end endmodule\n"
    ));
    let e = String::from_utf8_lossy(&o.stderr).into_owned();
    assert_eq!(o.status.code(), Some(1), "{lit} with {defs}: {e}");
    e
}

/// 数値にならない部品の並びは、黙って一部を使わずに誤りにする (§5.7.1)。
#[test]
fn malformed_split_numbers_are_errors_5_7_1() {
    // 部品をつないだ数値の誤り。
    for (defs, lit) in [
        ("`define V 12", "4'b`V"),
        ("`define V 1f", "8'o`V"),
        ("`define V xyz", "8'h`V"),
        ("`define V 1.5", "8'h`V"),
        ("`define V 1xx", "8'd`V"),
        ("`define V 5ns", "8'h`V"),
        ("`define V _1", "8'h`V"),
        ("`define B b12", "8'`B"),
        ("`define B q12", "8'`B"),
        ("`define B b1", "8'`B 0"),
        ("`define B sq", "8'`B 0"),
        ("`define B(d) 8'b d", "`B(12)"),
        ("`define B b", "8'`B"),
        ("`define B sb", "8'`B ? 1 : 2"),
    ] {
        let e = diag(defs, lit);
        assert!(e.contains("SM0036"), "{lit} with {defs}: {e}");
    }
    // 構文・字句の誤り (コードは問わない)。
    for (defs, lit) in [
        ("", "8 8'hff"),
        ("", "8 9"),
        ("", "8'h f f"),
        ("", "8'h"),
        ("", "W'hff"),
        ("", "(8)'hff"),
        ("", "4' b1010"),
        ("", "8'hff'h1"),
        ("", "8'hfg"),
        ("`define W 8", "`W `W'hff"),
        ("`define W 8", "`W`W'hff"),
        ("`define V f f", "8'h`V"),
        ("`define V ff", "8'h`V `V"),
        ("`define V 8'hff", "8'h`V"),
        ("`define V", "8'h`V"),
        ("`define B b", "8' `B 1"),
        ("`define W 0", "`W'hff"),
        ("`define H(v) 8'hv", "`H(12)"),
    ] {
        diag(defs, lit);
    }
}

/// 遅延 (§9.4.1、A.2.2.3) の数値はサイズを持たない。マクロでも同じで、後ろの基数は次の式の一部。
#[test]
fn delay_value_before_a_based_number() {
    let l = run("`define D 3
`define V 1f
module t; integer i; initial begin i = #`D 'h`V; $display(\"%0t %0d\", $time, i);
  i <= #`D 'h10; #(`D'd7) $display(\"%0t %0d\", $time, i); #`D ; $display(\"%0t\", $time); end endmodule");
    assert_eq!(l, ["3 31", "10 16", "13"]);
}

/// `?:` の `?` は、桁のマクロの直後にあっても条件演算子。
#[test]
fn conditional_operator_after_a_digits_macro() {
    let l = run("`define V 1
`define X 1f
module t; initial $display(\"%0d %0d %0d\", 4'h`V?5:6, 8'h`X?5:6, 4'b0 ?5:6); endmodule");
    assert_eq!(l, ["5 5 6"]);
}

// ---------------------------------------------------------------------------------------------
// B3: 実数の `?:` (§11.4.11)、B4: 回数 0 の複製 (§11.4.12.1)
// ---------------------------------------------------------------------------------------------

/// 条件が x/z なら、両辺が等しければその値、等しくなければ実数の既定値 0.0 (表 7-1)。
#[test]
fn real_conditional_with_unknown_condition_11_4_11() {
    let mut want = Vec::new();
    let mut src = String::from(
        "module t; reg cx, cz; real a, b; integer n; parameter X = 1'bx;
  parameter P = X ? 6 : 6.0; parameter Q = X ? 6 : 6.5;
  function real f(input real v); begin n = n + 1; f = v; end endfunction
  initial begin cx = 1'bx; cz = 1'bz;\n",
    );
    for (t, f, w) in [
        ("6.0", "6.0", 6.0),
        ("6", "6.0", 6.0),
        ("6.5", "7", 0.0),
        ("-1.5", "1.5", 0.0),
        ("a", "b", 2.5),
        ("a", "b + 1", 0.0),
        ("f(a)", "f(b)", 2.5),
        ("f(a)", "f(1.0)", 0.0),
    ] {
        for c in ["cx", "cz", "X", "cx & 1'b1"] {
            let k = want.len();
            let calls = 2 * usize::from(t.starts_with('f'));
            let _ = writeln!(
                src,
                "    n = 0; a = 2.5; b = 2.5; a = ({c}) ? {t} : {f}; $display(\"{k}|%f %0d\", a, n);"
            );
            want.push((format!("{c} ? {t} : {f}"), format!("{w:.6} {calls}")));
        }
    }
    let k = want.len();
    let _ = writeln!(src, "    $display(\"{k}|%f %f\", P, Q); end");
    src.push_str("endmodule\n");
    want.push(("constant".into(), "6.000000 0.000000".into()));
    check(&src, &want);
}

/// 回数 0 の複製は値に入らないが、オペランドは 1 回だけ評価する。
#[test]
fn zero_replication_evaluates_its_operand_once_11_4_12_1() {
    let mut want = Vec::new();
    let mut body = String::new();
    for (e, value, calls) in [
        ("{{0{f(1)}}, 8'h5}", 0x05u64, 1),
        ("{8'h5, {0{f(1)}}}", 0x05, 1),
        ("{{0{f(1)}}, f(2)}", 0x02, 2),
        ("{f(3), {0{f(1)}}, f(2)}", 0x0302, 3),
        ("{{0{f(1), f(2)}}, 4'h7}", 0x7, 2),
        ("{{Z{f(1)}}, 4'h7}", 0x7, 1),
        ("{2{{0{f(1)}}, 4'h7}}", 0x77, 1),
        ("{2{4'h7, {0{f(1)}}, 4'h8}}", 0x7878, 1),
        ("{{0{{0{f(1)}}, f(2)}}, 4'h7}", 0x7, 2),
        ("{{0{{2{f(1)}}}}, 4'h7}", 0x7, 1),
        ("{{0{g(q)}}, 4'h7}", 0x7, 1),
        ("{{0{1'b1}}, 4'h7}", 0x7, 0),
        ("$signed({{0{f(1)}}, 4'h7})", 0x7, 1),
        ("c ? {{0{f(1)}}, 4'h7} : {{0{f(1)}}, 4'h7}", 0x7, 1),
        ("{{0{$random(seed)}}, 4'h7}", 0x7, 0),
    ] {
        let k = want.len();
        want.push((e.to_string(), format!("{value:x} {calls}")));
        let _ = writeln!(body, "    n = 0; r = {e}; $display(\"{k}|%0h %0d\", r, n);");
    }
    let k = want.len();
    // `$random` の種も 1 回進む。
    let _ = writeln!(
        body,
        "    seed = 1; r = {{{{0{{$random(seed)}}}}, 4'h7}}; s2 = 1; n = $random(s2);
    $display(\"{k}|%b\", seed == s2);"
    );
    want.push(("$random".into(), "1".into()));
    let src = format!(
        "module t; parameter Z = 0; reg [31:0] r; integer n, seed, s2; reg [7:0] q; reg c;
  function [7:0] f(input [7:0] a); begin n = n + 1; f = a; end endfunction
  function [7:0] g(input [7:0] a); begin n = n + 1; g = a; end endfunction
  function [3:0] pure_f(input [3:0] a); pure_f = a; endfunction
  parameter CP = {{{{0{{pure_f(4'd1)}}}}, pure_f(4'd9), {{2{{{{0{{pure_f(4'd1)}}}}, 2'b10}}}}}};
  // 連続代入は、複製の中で読む信号の変化でも評価し直す。
  integer m; wire [3:0] w = {{{{0{{h(q)}}}}, 4'h3}};
  function [3:0] h(input [7:0] a); begin m = m + 1; h = 0; end endfunction
  initial begin seed = 1; c = 1; q = 0;
{body}
    $display(\"cp %b\", CP);
    #1 m = 0; q = 1; #1 q = 2; #1 $display(\"m %0d %0d\", m, w);
  end
endmodule
"
    );
    check(&src, &want);
    let l = run(&src);
    assert!(l.contains(&"cp 10011010".to_string()), "{l:?}");
    assert!(l.contains(&"m 2 3".to_string()), "{l:?}");
}

/// `**` の底の符号は文脈の符号 (§11.8.2)。負の指数で底が -1 か大きい正の数かで値が違う (§11.4.3 Table 11-4)。
#[test]
fn power_base_takes_the_signedness_of_its_context_11_8_2() {
    let l = run(
        "module t; reg signed [6:0] v, s; reg signed [7:0] y; reg [6:0] u, r;
  localparam signed [6:0] P = -1; localparam signed [7:0] Y = -3;
  localparam [6:0] Q = (P ** Y) + 7'd0; localparam signed [6:0] S = (P ** Y) + 7'sd0;
  initial begin v = -1; y = -3; u = 0;
    r = (v ** y) + u; s = (v ** y) + 7'sd0;
    $display(\"%0d %0d %0d %0d\", r, Q, s, S);
  end
endmodule
",
    );
    assert_eq!(l, ["0 0 -1 -1"]);
}
