//! 深い入れ子のテスト (plan.md §3.5 R-7、test-plan M1-TC32 / S-7、M1-T6c)。
//!
//! すべて**モジュールの文脈** (`parse_file`) で、`max_nesting` の数え方ごとに
//! - 上限ちょうど (`max_nesting` 段) が 2 MiB のスタックのスレッドで診断なしに通る、
//! - 上限 + 1 段は `SY0003` が 1 件だけで、後続のモジュールが CST に残る、
//! - 10 万段でもスタックを溢れさせずに `SY0003` 1 件で終わる、
//!
//! を確かめる。数え方 (parser/mod.rs の doc): 括弧の式 `(`、連結・複製 `{`、選択 `[`・呼び出しの `(`、
//! `begin`/`fork`、本体に文を持つ複合文、generate のブロック・構文、ポートの並び・接続の並びの `(`、
//! 名前付きの接続の `(`、範囲の `[`。1 段の形は [`Kind`] の `open`/`close` で、モジュールの中の決まった深さ
//! (`overhead`) の位置に置く。
//!
//! T4 (`cst_parser.rs`)・T5 (`parse_expr.rs`)・T6a (`parse_stmt.rs`)・T6b (`parse_module.rs`) の入れ子の
//! テストは、それぞれの部分的な文法・文脈での確認として残す (ここは本物の文法の全体で通す)。
//!
//! `max_nesting` の既定値 512 の再測定は [`stack_probe`] (手で実行する、`#[ignore]`)。

mod common;

use common::*;
use svsim_common::diag::DiagSink;
use svsim_syntax::parser::{ParseOptions, PreprocessedTokens, parse_file};

/// 入れ子の形 1 種類。
struct Kind {
    /// 名前 (失敗の表示と [`stack_probe`] の `KIND`)。
    name: &'static str,
    /// 外側 (入れ子の前)。
    pre: &'static str,
    /// 1 段の開き。
    open: &'static str,
    /// 最も内側。
    inner: &'static str,
    /// 1 段の閉じ。
    close: &'static str,
    /// 外側 (入れ子の後)。
    post: &'static str,
    /// `pre` の位置ですでに数えている段数。
    overhead: usize,
    /// 1 回の繰り返し (`open`) で増える段数 (上限ちょうど = `(max_nesting - overhead) / per` 回、
    /// 割り切れる形だけを使う)。
    per: usize,
}

const KINDS: &[Kind] = &[
    // ---------------------------------------------------------------- 式 (§11)
    Kind {
        name: "paren",
        pre: "assign w = ",
        open: "(",
        inner: "a",
        close: ")",
        post: ";",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "concat",
        pre: "assign w = ",
        open: "{",
        inner: "a",
        close: "}",
        post: ";",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "select",
        pre: "assign w = ",
        open: "a[",
        inner: "0",
        close: "]",
        post: ";",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "call",
        pre: "assign w = ",
        open: "f(",
        inner: "0",
        close: ")",
        post: ";",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "paren_in_stmt",
        pre: "initial x = ",
        open: "(",
        inner: "a",
        close: ")",
        post: ";",
        overhead: 0,
        per: 1,
    },
    // ---------------------------------------------------------------- 文 (§9、§12)
    Kind {
        name: "begin",
        pre: "initial ",
        open: "begin ",
        inner: "x = 1;",
        close: " end",
        post: "",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "fork",
        pre: "initial ",
        open: "fork ",
        inner: "x = 1;",
        close: " join",
        post: "",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "if",
        pre: "initial ",
        open: "if (a) ",
        inner: "x = 1;",
        close: "",
        post: "",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "case",
        pre: "always ",
        open: "case (a) 1: ",
        inner: "x = 1;",
        close: " endcase",
        post: "",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "for",
        pre: "initial ",
        open: "for (i = 0; i < 1; i = i + 1) ",
        inner: "x = 1;",
        close: "",
        post: "",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "while",
        pre: "initial ",
        open: "while (a) ",
        inner: "x = 1;",
        close: "",
        post: "",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "repeat",
        pre: "initial ",
        open: "repeat (2) ",
        inner: "x = 1;",
        close: "",
        post: "",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "forever",
        pre: "initial ",
        open: "forever ",
        inner: "x = 1;",
        close: "",
        post: "",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "delay",
        pre: "initial ",
        open: "#1 ",
        inner: "x = 1;",
        close: "",
        post: "",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "event",
        pre: "always ",
        open: "@(posedge c) ",
        inner: "x = 1;",
        close: "",
        post: "",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "wait",
        pre: "initial ",
        open: "wait (a) ",
        inner: "x = 1;",
        close: "",
        post: "",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "attr_begin",
        pre: "initial ",
        open: "(* a *) begin ",
        inner: "x = 1;",
        close: " end",
        post: "",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "task_body_begin",
        pre: "task t; input a; ",
        open: "begin ",
        inner: "x = a;",
        close: " end",
        post: " endtask",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "function_body_if",
        pre: "function f; input a; ",
        open: "if (a) ",
        inner: "f = a;",
        close: "",
        post: " endfunction",
        overhead: 0,
        per: 1,
    },
    // ---------------------------------------------------------------- generate (§27)
    Kind {
        name: "generate_begin",
        pre: "generate ",
        open: "begin ",
        inner: "wire v;",
        close: " end",
        post: " endgenerate",
        overhead: 1,
        per: 1,
    },
    Kind {
        name: "generate_for",
        pre: "",
        open: "for (i = 0; i < 1; i = i + 1) ",
        inner: "wire v;",
        close: "",
        post: "",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "generate_if",
        pre: "",
        open: "if (a) ",
        inner: "wire v;",
        close: "",
        post: "",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "generate_case",
        pre: "",
        open: "case (a) 1: ",
        inner: "wire v;",
        close: " endcase",
        post: "",
        overhead: 0,
        per: 1,
    },
    Kind {
        name: "generate_if_begin",
        pre: "",
        open: "if (a) begin ",
        inner: "wire v;",
        close: " end",
        post: "",
        overhead: 0,
        per: 2,
    },
    // ---------------------------------------------------------------- インスタンス・ポート (§23)
    Kind {
        name: "instance_ordered",
        pre: "foo u (",
        open: "(",
        inner: "a",
        close: ")",
        post: ");",
        overhead: 1,
        per: 1,
    },
    Kind {
        name: "instance_named",
        pre: "foo u (.p(",
        open: "(",
        inner: "a",
        close: ")",
        post: "));",
        overhead: 2,
        per: 1,
    },
    Kind {
        name: "instance_param",
        pre: "foo #(",
        open: "(",
        inner: "1",
        close: ")",
        post: ") u ();",
        overhead: 1,
        per: 1,
    },
    Kind {
        name: "gate_terminal",
        pre: "and g (y, ",
        open: "(",
        inner: "a",
        close: ")",
        post: ");",
        overhead: 1,
        per: 1,
    },
];

/// 1 段を 1 回とする繰り返しの数が `n` の入力 (モジュール `m` の後にモジュール `after` を置く)。
/// ポートの並びの入れ子は [`port_src`]。
fn src(k: &Kind, n: usize) -> String {
    format!(
        "module m;\n{}{}{}{}{}\nendmodule\nmodule after; wire w; endmodule\n",
        k.pre,
        k.open.repeat(n),
        k.inner,
        k.close.repeat(n),
        k.post
    )
}

/// ポートの並びの中の範囲の式の括弧 (`PortList` の `(` と範囲の `[` で 2 段): `module m(input [((0)):0] a);`。
fn port_src(n: usize) -> String {
    format!(
        "module m(input [{}0{}:0] a);\nendmodule\nmodule after; wire w; endmodule\n",
        "(".repeat(n),
        ")".repeat(n)
    )
}

/// 2 MiB のスタックのスレッドでパースし、(診断のコード, 根の子のモジュールの数, ロスレスか) を返す。
fn parse_on_2mib(src: String) -> (Vec<&'static str>, usize, bool) {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let (sm, file, ts) = lex(&src, V);
            let mut d = DiagSink::new();
            let tree = parse_file(
                PreprocessedTokens { file, tokens: &ts },
                &ParseOptions::default(),
                &mut d,
            );
            let codes = d
                .diagnostics()
                .iter()
                .map(|x| x.code.map_or("-", |c| c.0))
                .collect();
            let modules = tree
                .root()
                .child_nodes()
                .filter(|n| n.kind() == svsim_syntax::syntax_kind::SyntaxKind::ModuleDecl)
                .count();
            let lossless = tree.text_of(tree.root_id(), &sm) == src.as_bytes();
            (codes, modules, lossless)
        })
        .expect("spawn")
        .join()
        .expect("parser thread panicked")
}

const MAX: usize = ParseOptions::DEFAULT_MAX_NESTING as usize;

/// 上限ちょうど: 診断なし、2 つのモジュールが残る。
fn assert_at_limit(name: &str, src: String) {
    let (codes, modules, lossless) = parse_on_2mib(src);
    assert_eq!(codes, Vec::<&str>::new(), "{name}: at the limit");
    assert_eq!(modules, 2, "{name}");
    assert!(lossless, "{name}");
}

/// 上限超え: SY0003 が 1 件、2 つのモジュールが残る。
fn assert_over_limit(name: &str, src: String) {
    let (codes, modules, lossless) = parse_on_2mib(src);
    assert_eq!(codes, ["SY0003"], "{name}: over the limit");
    assert_eq!(modules, 2, "{name}");
    assert!(lossless, "{name}");
}

/// 全種類で `max_nesting` ちょうどが通る (TC32 の 4 行目)。
#[test]
fn every_kind_exactly_at_limit() {
    for k in KINDS {
        assert_eq!((MAX - k.overhead) % k.per, 0, "{}", k.name);
        assert_at_limit(k.name, src(k, (MAX - k.overhead) / k.per));
    }
    assert_at_limit("port_list", port_src(MAX - 2));
}

/// 全種類で `max_nesting + 1` 段は SY0003 が 1 件 (TC32 の 5 行目)。
#[test]
fn every_kind_one_over_limit() {
    for k in KINDS {
        assert_over_limit(k.name, src(k, (MAX - k.overhead) / k.per + 1));
    }
    assert_over_limit("port_list", port_src(MAX - 1));
}

/// 10 万段 (TC32 の 1〜3 行目、括弧・`begin`・`if` と他の数え方): SY0003 が 1 件で正常に終わる。
#[test]
fn every_kind_100k() {
    for k in KINDS {
        assert_over_limit(k.name, src(k, 100_000));
    }
    assert_over_limit("port_list", port_src(100_000));
}

/// 数え方の混在: `begin`・`if`・タイミング制御・括弧を混ぜても、合計がちょうど上限なら通り、+1 で SY0003。
#[test]
fn mixed_kinds_count_together() {
    // 1 回の繰り返しで 3 段 (begin、if、#1)、最も内側の式に括弧 r 段。
    let make = |reps: usize, parens: usize| {
        format!(
            "module m;\ninitial {}x = {}a{};{}\nendmodule\nmodule after; wire w; endmodule\n",
            "begin if (a) #1 ".repeat(reps),
            "(".repeat(parens),
            ")".repeat(parens),
            " end".repeat(reps)
        )
    };
    let reps = MAX / 3;
    let rest = MAX - reps * 3;
    assert_at_limit("mixed", make(reps, rest));
    assert_over_limit("mixed", make(reps, rest + 1));
    // generate の中の always の中の文: generate の段と文の段は足し合わせる。
    let generate = |g: usize, b: usize| {
        format!(
            "module m;\n{}always {}x = 1;{}\nendmodule\nmodule after; wire w; endmodule\n",
            "if (a) ".repeat(g),
            "begin ".repeat(b),
            " end".repeat(b)
        )
    };
    assert_at_limit("generate+stmt", generate(MAX / 2, MAX - MAX / 2));
    assert_over_limit("generate+stmt", generate(MAX / 2, MAX - MAX / 2 + 1));
}

/// `max_nesting` の既定値の再測定用 (記録用、手で実行する):
/// `STACK_KB=<KiB> KIND=<種類> cargo test -p svsim-syntax --test nesting stack_probe -- --ignored`。
/// `KIND` の上限ちょうどの入れ子を指定の大きさのスタックでパースする (溢れるとプロセスが abort する
/// ので、大きさを変えて外から二分探索する)。`KIND=port_list` も可。
#[test]
#[ignore]
fn stack_probe() {
    let kb: usize = std::env::var("STACK_KB").map_or(2048, |s| s.parse().unwrap());
    let kind = std::env::var("KIND").unwrap_or_else(|_| "begin".into());
    let levels: usize = std::env::var("LEVELS").map_or(MAX, |s| s.parse().unwrap());
    let src = if kind == "port_list" {
        port_src(levels - 2)
    } else {
        let k = KINDS.iter().find(|k| k.name == kind).expect("unknown KIND");
        src(k, (levels - k.overhead) / k.per)
    };
    let codes = std::thread::Builder::new()
        .stack_size(kb << 10)
        .spawn(move || {
            let (_sm, file, ts) = lex(&src, V);
            let mut d = DiagSink::new();
            let opts = ParseOptions {
                max_nesting: u32::MAX,
                ..ParseOptions::default()
            };
            parse_file(PreprocessedTokens { file, tokens: &ts }, &opts, &mut d);
            d.diagnostics().len()
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(codes, 0);
}
