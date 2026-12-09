//! コーパスの段階の runner と部分集合の規則 (M1 plan.md §8.1、§8.3。M1-T7)。
//!
//! # runner (M1 plan.md §8.1)
//! - **Preprocess**: svsim-driver のフロントエンドをプリプロセスまで実行する。
//! - **Parse**: プリプロセス + パース (プリプロセスもやり直す。段階ごとに独立に実行するため)。
//! - Elaborate/Simulate は M1-T18 が足す (それまでは runner が無いので `NotImplemented`)。
//!
//! 結果の決め方 ([`outcome_of`]):
//! 1. 燃料切れ (`PP0007`、`SY0006`) があれば `Timeout` (壁時計は使わない。結果は実行環境の速さに依らない)。
//! 2. エラー診断が無ければ `Pass`。
//! 3. 最初のエラー診断 (発行順で最初のもの。[`FrontendOutput::first_emitted_error`]) が `UN` のコードなら
//!    `Unsupported { feature }`、
//!    それ以外は `Fail { category: <コード>, message: <その診断 1 行> }`。
//!
//! - UVM のケース (`:tags:` に `uvm`) は Preprocess の前に `Skipped { reason: "uvm library not available" }`。
//! - driver の panic は `catch_unwind` で捕まえて `Fail { category: "panic" }` にする。
//! - ファイルはチェックアウトの外に出ないことを検査してから読む (driver とプリプロセッサの読み込みのフックに
//!   [`CheckoutGuard`] を渡す。M1 plan.md §8.6)。入力ファイルの拒否は `DR0007`、include したファイルの
//!   拒否は `PP0016` (include のファイルが読めない) になる。チェックアウト自体が無ければ
//!   `Fail { category: "checkout-missing" }`。
//! - メッセージの中のチェックアウトのパスは取り除く (結果がキャッシュの場所に依らないように)。
//! - `include "..."` の探索の (1) カレントディレクトリは、チェックアウトのディレクトリにする
//!   (プロセスの作業ディレクトリに依らないように)。
//!
//! # 部分集合 `m1` (M1 plan.md §8.3)
//! ケースのファイルを 1800-2023 のキーワード表で字句解析し、(a) 1364-2005 に無いキーワード、
//! (b) SystemVerilog にしか無い演算子・区切り ([`SV_ONLY_PUNCTS`] と、キャスト `'(` 等の単独の `'`)、
//! (c) `'0 '1 'x 'z` のどれも含まないケース。UVM のケースは除く。注釈・文字列の中は字句解析で除かれる。
//! マクロの本体は字句として読む (指令の処理はしない)。

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;

use svsim_common::diag::DiagSink;
use svsim_common::source::{FileOrigin, SourceMap};
use svsim_corpus::Error;
use svsim_corpus::discover::TestCase;
use svsim_corpus::paths::CheckoutGuard;
use svsim_corpus::stage::{
    Pipeline, RunEnv, Stage, StageOutcome, StageRunner, UVM_SKIP_REASON, is_uvm,
};
use svsim_corpus::subset::SubsetRule;
use svsim_driver::frontend::{FrontStage, FrontendConfig, FrontendOutput, run_frontend};
use svsim_driver::output::one_line;
use svsim_preproc::{PreprocOptions, ReadHook};
use svsim_syntax::keywords::KeywordVersion;
use svsim_syntax::lexer::lex_file;
use svsim_syntax::token::{Punct, TokenKind};

/// M1 の runner (Preprocess、Parse) を登録したパイプライン。
pub fn pipeline() -> Pipeline {
    let mut p = Pipeline::new();
    p.register(Box::new(FrontendRunner {
        stage: Stage::Preprocess,
    }));
    p.register(Box::new(FrontendRunner {
        stage: Stage::Parse,
    }));
    p
}

/// フロントエンドの段階の runner。
pub struct FrontendRunner {
    /// 担当する段階 (`Preprocess` か `Parse`)。
    pub stage: Stage,
}

impl StageRunner for FrontendRunner {
    fn stage(&self) -> Stage {
        self.stage
    }

    fn run(&self, case: &TestCase, env: &RunEnv) -> StageOutcome {
        if is_uvm(case) {
            return StageOutcome::Skipped {
                reason: UVM_SKIP_REASON.into(),
            };
        }
        let upto = match self.stage {
            Stage::Preprocess => FrontStage::Preprocess,
            _ => FrontStage::Parse,
        };
        let cfg = match config_for(case, env) {
            Ok(c) => c,
            Err(e) => {
                // チェックアウトのディレクトリが無い・読めない (ケースの誤りではなく環境の問題)
                return StageOutcome::Fail {
                    category: CHECKOUT_MISSING.into(),
                    message: strip_checkout(&e.to_string(), env),
                };
            }
        };
        match catch_unwind(AssertUnwindSafe(|| run_frontend(&cfg, upto))) {
            Ok(out) => outcome_of(&out, env),
            Err(p) => StageOutcome::Fail {
                category: "panic".into(),
                message: panic_message(&*p),
            },
        }
    }
}

/// チェックアウトのディレクトリが無い・読めない (検査の準備ができない) ときの `Fail` の分類。
pub const CHECKOUT_MISSING: &str = "checkout-missing";

/// チェックアウトの外でも読んでよい唯一のファイル (中身は空)。
pub const DEV_NULL: &str = "/dev/null";

/// panic の内容を文字列にする。
fn panic_message(p: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic".to_string()
    }
}

/// ケースのフロントエンドの設定 (ファイル・incdir・define、チェックアウトの検査のフック)。
pub fn config_for(case: &TestCase, env: &RunEnv) -> Result<FrontendConfig, Error> {
    let guard = CheckoutGuard::new(&env.checkout_dir)?;
    let root = &env.checkout_dir;
    let defines = case
        .defines
        .iter()
        .map(|d| match d.split_once('=') {
            Some((n, v)) => (n.to_string(), Some(v.to_string())),
            None => (d.clone(), None),
        })
        .collect();
    let hook = Arc::new(move |p: &Path| {
        // `/dev/null` は中身が空と決まっているので、チェックアウトの外でも許す
        // (sv-tests の 5.6.4--compiler-directives-include が `include "/dev/null"` を使う)
        if p == Path::new(DEV_NULL) {
            return Ok(Vec::new());
        }
        guard.read(p).map_err(|e| e.to_string())
    });
    let preproc = PreprocOptions {
        cwd: root.clone(),
        incdirs: case.incdirs.iter().map(|d| root.join(d)).collect(),
        defines,
        // include したファイルにもチェックアウトの外に出ない検査を効かせる (M1-T7-fix M-1)
        read_hook: Some(ReadHook(hook.clone())),
        ..PreprocOptions::default()
    };
    Ok(FrontendConfig {
        files: case.files.iter().map(|f| root.join(f)).collect(),
        preproc,
        // ケースはコーパスの側で並列に実行するので、ケースの中のパースは 1 スレッド
        jobs: 1,
        read_hook: Some(hook),
        ..FrontendConfig::default()
    })
}

/// フロントエンドの結果から段階の結果を決める (モジュールの doc)。
pub fn outcome_of(out: &FrontendOutput, env: &RunEnv) -> StageOutcome {
    let timeout = out.diags.iter().any(|d| {
        d.code
            .is_some_and(|c| c == svsim_preproc::codes::PP0007 || c == svsim_syntax::codes::SY0006)
    });
    if timeout {
        return StageOutcome::Timeout;
    }
    // 最初のエラーは発行順 (入力を先頭から読んで最初に出会ったもの。include の中身は include の位置)。
    // 並べ替えた順 (ファイル ID の順) だと、include したファイルの中の UN が include する側の後ろの
    // SY より後になってしまう (M1-T7-fix m-1)。
    let Some(d) = out.first_emitted_error.as_ref() else {
        return StageOutcome::Pass;
    };
    let code = d.code.map_or("error", |c| c.0);
    if code.starts_with("UN") {
        return StageOutcome::Unsupported {
            feature: unsupported_feature(code, &d.message),
        };
    }
    StageOutcome::Fail {
        category: code.to_string(),
        message: strip_checkout(&one_line(&out.sm, d), env),
    }
}

/// `Unsupported` の機能の名前: `<コード>: <メッセージ>`。パーサの `UN0001` の
/// 「X is not supported yet (planned for M3)」は X だけにする (機能別の集計のため)。
pub fn unsupported_feature(code: &str, message: &str) -> String {
    let what = message
        .split_once(" is not supported yet")
        .map_or(message, |(w, _)| w);
    format!("{code}: {what}")
}

/// メッセージからチェックアウトのパス (`<checkout>/`) を取り除く。
fn strip_checkout(msg: &str, env: &RunEnv) -> String {
    let mut s = msg.to_string();
    let mut roots = vec![env.checkout_dir.clone()];
    if let Ok(c) = std::fs::canonicalize(&env.checkout_dir) {
        roots.push(c);
    }
    for r in roots {
        let prefix = format!("{}/", r.display());
        if prefix.len() > 1 {
            s = s.replace(&prefix, "");
            // 区切りの付かない言及 (「… is outside the checkout <dir>」) は名前に置き換える
            s = s.replace(&prefix[..prefix.len() - 1], "<checkout>");
        }
    }
    s
}

/// SystemVerilog にしか無い演算子・区切り (M1 plan.md §8.3 (b))。単独の `'` (キャスト `'(`、
/// `type'(...)`) は [`sv_only_reason`] が別に見る。
pub const SV_ONLY_PUNCTS: &[Punct] = &[
    Punct::PlusPlus,
    Punct::MinusMinus,
    Punct::PlusEq,
    Punct::MinusEq,
    Punct::StarEq,
    Punct::SlashEq,
    Punct::PercentEq,
    Punct::AmpEq,
    Punct::PipeEq,
    Punct::CaretEq,
    Punct::ShlEq,
    Punct::ShrEq,
    Punct::AShlEq,
    Punct::AShrEq,
    Punct::ColonColon,
    Punct::ApostropheLBrace,
    Punct::MinusGtGt,
    Punct::EqEqQuestion,
    Punct::BangEqQuestion,
    Punct::HashHash,
    Punct::HashMinusHash,
    Punct::HashEqHash,
    Punct::AtAt,
    Punct::PipeMinusGt,
    Punct::PipeEqGt,
    Punct::ColonEq,
    Punct::ColonSlash,
    Punct::LtMinusGt,
];

/// テキストに SystemVerilog にしか無い字句があれば、その説明 (`kw:logic`、`op:++`、`unbased` 等)。
pub fn sv_only_reason(text: &[u8]) -> Option<String> {
    let mut sm = SourceMap::new();
    let f = sm.add_file(
        FileOrigin::Virtual {
            name: "<subset>".into(),
        },
        text.to_vec(),
    );
    let mut sink = DiagSink::new();
    let ts = lex_file(
        sm.file(f).text(),
        f,
        Some(KeywordVersion::V1800_2023),
        &mut sink,
    );
    for t in ts.tokens() {
        match t.kind {
            TokenKind::Kw(k) if !k.is_reserved_in(KeywordVersion::V1364_2005) => {
                return Some(format!("kw:{}", k.as_str()));
            }
            TokenKind::Punct(p) if SV_ONLY_PUNCTS.contains(&p) => {
                return Some(format!("op:{}", p.as_str()));
            }
            TokenKind::Punct(Punct::Apostrophe) => return Some("op:'".into()),
            TokenKind::UnbasedUnsized => return Some("unbased".into()),
            _ => {}
        }
    }
    None
}

/// 部分集合の規則 `m1` (M1 plan.md §8.3)。
pub struct M1Rule;

impl SubsetRule for M1Rule {
    fn name(&self) -> &str {
        "m1"
    }

    fn includes(&self, case: &TestCase, env: &RunEnv) -> Result<bool, Error> {
        if is_uvm(case) {
            return Ok(false);
        }
        let guard = CheckoutGuard::new(&env.checkout_dir)?;
        for f in &case.files {
            let text = guard.read(f)?;
            if sv_only_reason(&text).is_some() {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use svsim_corpus::discover::Expectation;

    fn case(files: &[&str], tags: Option<&str>) -> TestCase {
        let mut meta = BTreeMap::new();
        if let Some(t) = tags {
            meta.insert("tags".to_string(), t.to_string());
        }
        TestCase {
            id: format!("t/{}", files.first().copied().unwrap_or("none")),
            files: files.iter().map(PathBuf::from).collect(),
            incdirs: vec![PathBuf::from("")],
            defines: vec![],
            top: None,
            expect: Expectation {
                should_fail: false,
                reason: None,
                target: Stage::Parse,
            },
            meta,
        }
    }

    fn setup(files: &[(&str, &str)]) -> (tempfile::TempDir, RunEnv) {
        let d = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let p = d.path().join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        let env = RunEnv {
            checkout_dir: d.path().to_path_buf(),
        };
        (d, env)
    }

    // M1 plan.md §8.1: Pass / Fail (最初のエラーのコード) / Unsupported (UN) / Timeout / UVM の Skipped
    #[test]
    fn runner_outcomes() {
        let (_d, env) = setup(&[
            ("ok.v", "module m; wire a; endmodule\n"),
            ("pp.v", "`undefined_macro\nmodule m; endmodule\n"),
            ("sy.v", "module m; wire a endmodule\n"),
            ("un.sv", "module m; logic a; endmodule\n"),
            (
                "inc.v",
                "`include \"dir/h.vh\"\nmodule m; wire `W; endmodule\n",
            ),
            ("dir/h.vh", "`define W a\n"),
        ]);
        let pp = FrontendRunner {
            stage: Stage::Preprocess,
        };
        let pa = FrontendRunner {
            stage: Stage::Parse,
        };
        assert_eq!(pp.run(&case(&["ok.v"], None), &env), StageOutcome::Pass);
        assert_eq!(pa.run(&case(&["ok.v"], None), &env), StageOutcome::Pass);
        assert_eq!(pa.run(&case(&["inc.v"], None), &env), StageOutcome::Pass);
        match pp.run(&case(&["pp.v"], None), &env) {
            StageOutcome::Fail { category, message } => {
                assert_eq!(category, "PP0001");
                // チェックアウトのパスは取り除く
                assert!(message.starts_with("pp.v:1:"), "{message}");
            }
            o => panic!("{o:?}"),
        }
        assert_eq!(pp.run(&case(&["sy.v"], None), &env), StageOutcome::Pass);
        match pa.run(&case(&["sy.v"], None), &env) {
            StageOutcome::Fail { category, .. } => assert_eq!(category, "SY0002"),
            o => panic!("{o:?}"),
        }
        match pa.run(&case(&["un.sv"], None), &env) {
            StageOutcome::Unsupported { feature } => {
                assert!(feature.starts_with("UN0001: "), "{feature}");
                assert!(!feature.contains("not supported yet"), "{feature}");
            }
            o => panic!("{o:?}"),
        }
        assert_eq!(
            pp.run(&case(&["ok.v"], Some("foo uvm")), &env),
            StageOutcome::Skipped {
                reason: UVM_SKIP_REASON.into()
            }
        );
        // ファイルが無い
        match pp.run(&case(&["missing.v"], None), &env) {
            StageOutcome::Fail { category, message } => {
                assert_eq!(category, "DR0001");
                assert!(!message.contains(&env.checkout_dir.display().to_string()));
            }
            o => panic!("{o:?}"),
        }
    }

    // 燃料切れは Timeout (壁時計を使わない。M1 plan.md §8.1)
    #[test]
    fn fuel_is_timeout() {
        let (_d, env) = setup(&[("big.v", "module m; wire a, b, c, d, e, f; endmodule\n")]);
        let mut cfg = config_for(&case(&["big.v"], None), &env).unwrap();
        cfg.parse.fuel = 5;
        let out = run_frontend(&cfg, FrontStage::Parse);
        assert_eq!(outcome_of(&out, &env), StageOutcome::Timeout);
        cfg.parse.fuel = u64::MAX;
        cfg.preproc.fuel = 3;
        let out = run_frontend(&cfg, FrontStage::Preprocess);
        assert_eq!(outcome_of(&out, &env), StageOutcome::Timeout);
    }

    // M1 plan.md §8.6: チェックアウトの外を指すシンボリックリンクは読まない
    #[cfg(unix)]
    #[test]
    fn symlink_outside_checkout_is_rejected() {
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("x.v"), "module x; endmodule\n").unwrap();
        let (d, env) = setup(&[]);
        std::os::unix::fs::symlink(outside.path().join("x.v"), d.path().join("link.v")).unwrap();
        let pp = FrontendRunner {
            stage: Stage::Preprocess,
        };
        match pp.run(&case(&["link.v"], None), &env) {
            StageOutcome::Fail { category, .. } => assert_eq!(category, "DR0007"),
            o => panic!("{o:?}"),
        }
    }

    // M1-T7-fix M-1: include したファイルもチェックアウトの外を読まない (`../..` と外を指すシンボリックリンク)
    #[cfg(unix)]
    #[test]
    fn include_outside_checkout_is_rejected() {
        let top = tempfile::tempdir().unwrap();
        std::fs::write(top.path().join("x.vh"), "`define OUT 1\n").unwrap();
        let co = top.path().join("w").join("co");
        std::fs::create_dir_all(&co).unwrap();
        std::fs::write(
            co.join("dotdot.v"),
            "`include \"../../x.vh\"\nmodule m; endmodule\n",
        )
        .unwrap();
        std::os::unix::fs::symlink(top.path().join("x.vh"), co.join("link.vh")).unwrap();
        std::fs::write(
            co.join("sym.v"),
            "`include \"link.vh\"\nmodule m; endmodule\n",
        )
        .unwrap();
        std::fs::write(co.join("in.vh"), "`define IN 1\n").unwrap();
        std::fs::write(co.join("ok.v"), "`include \"in.vh\"\nmodule m; endmodule\n").unwrap();
        let env = RunEnv {
            checkout_dir: co.clone(),
        };
        let pp = FrontendRunner {
            stage: Stage::Preprocess,
        };
        assert_eq!(pp.run(&case(&["ok.v"], None), &env), StageOutcome::Pass);
        for f in ["dotdot.v", "sym.v"] {
            match pp.run(&case(&[f], None), &env) {
                StageOutcome::Fail { category, message } => {
                    assert_eq!(category, "PP0016", "{f}: {message}");
                    assert!(message.contains("outside the checkout"), "{f}: {message}");
                }
                o => panic!("{f}: {o:?}"),
            }
        }
        // `/dev/null` だけは外でも許す (中身は空)
        std::fs::write(
            co.join("null.v"),
            "`include \"/dev/null\"\nmodule m; endmodule\n",
        )
        .unwrap();
        assert_eq!(pp.run(&case(&["null.v"], None), &env), StageOutcome::Pass);
        // メッセージにチェックアウトの絶対パスを残さない
        if let StageOutcome::Fail { message, .. } = pp.run(&case(&["sym.v"], None), &env) {
            assert!(!message.contains(&co.display().to_string()), "{message}");
        }
        // driver の API でも同じ (フックは PreprocOptions に入っている)
        let cfg = config_for(&case(&["sym.v"], None), &env).unwrap();
        assert!(cfg.preproc.read_hook.is_some());
    }

    // M1-T7-fix m-1: 最初のエラーは発行順。include した h.vh の中の UN0001 が、include する側の後ろの行の
    // SY0001 より先 (並べ替えた順ではファイル ID の小さい inc.sv の SY0001 が先になる)
    #[test]
    fn first_error_is_in_emission_order() {
        let (_d, env) = setup(&[
            ("h.vh", "module h; logic a; endmodule\n"),
            ("inc.sv", "`include \"h.vh\"\nmodule m; wire 1; endmodule\n"),
        ]);
        let cfg = config_for(&case(&["inc.sv"], None), &env).unwrap();
        let out = run_frontend(&cfg, FrontStage::Parse);
        assert_eq!(out.first_error().unwrap().code.unwrap().0, "SY0001");
        assert_eq!(
            out.first_emitted_error.as_ref().unwrap().code.unwrap().0,
            "UN0001"
        );
        let pa = FrontendRunner {
            stage: Stage::Parse,
        };
        assert!(
            matches!(
                pa.run(&case(&["inc.sv"], None), &env),
                StageOutcome::Unsupported { .. }
            ),
            "{:?}",
            pa.run(&case(&["inc.sv"], None), &env)
        );
    }

    // nit: チェックアウトが無いのは DR0007 (外を指す) ではなく checkout-missing
    #[test]
    fn missing_checkout() {
        let env = RunEnv {
            checkout_dir: PathBuf::from("/nonexistent/checkout/dir"),
        };
        let pp = FrontendRunner {
            stage: Stage::Preprocess,
        };
        match pp.run(&case(&["a.v"], None), &env) {
            StageOutcome::Fail { category, .. } => assert_eq!(category, CHECKOUT_MISSING),
            o => panic!("{o:?}"),
        }
    }

    // M1 plan.md §8.3 の規則 (a)〜(c)
    #[test]
    fn m1_rule_tokens() {
        let sv = |s: &str| sv_only_reason(s.as_bytes());
        assert_eq!(
            sv("module m; reg a; always @(posedge c) a <= b; endmodule"),
            None
        );
        assert_eq!(
            sv("module m; logic a; endmodule").as_deref(),
            Some("kw:logic")
        );
        assert_eq!(sv("initial i++;").as_deref(), Some("op:++"));
        assert_eq!(sv("initial a += 1;").as_deref(), Some("op:+="));
        assert_eq!(sv("x = p::q;").as_deref(), Some("op:::"));
        assert_eq!(sv("x = '{1, 2};").as_deref(), Some("op:'{"));
        assert_eq!(sv("x = int'(y);").as_deref(), Some("kw:int"));
        assert_eq!(sv("x = 8'(y);").as_deref(), Some("op:'"));
        assert_eq!(sv("x = '1;").as_deref(), Some("unbased"));
        assert_eq!(sv("x = a ==? b;").as_deref(), Some("op:==?"));
        assert_eq!(sv("##1 a;").as_deref(), Some("op:##"));
        assert_eq!(sv("->> e;").as_deref(), Some("op:->>"));
        // 注釈・文字列の中は数えない。1364-2005 のキーワード・演算子は SV ではない
        assert_eq!(sv("// logic ++\n/* int */ $display(\"bit '1\");"), None);
        assert_eq!(
            sv("assign a = b ? 4'b1x0z : c >>> 2; -> e; x = {a, b};"),
            None
        );
        assert_eq!(sv("`define F(x) x\ngenerate genvar i; endgenerate"), None);
    }

    #[test]
    fn m1_rule_cases() {
        let (_d, env) = setup(&[
            ("v.sv", "module m; wire a; endmodule\n"),
            ("s.sv", "module m; bit a; endmodule\n"),
        ]);
        assert!(M1Rule.includes(&case(&["v.sv"], None), &env).unwrap());
        assert!(!M1Rule.includes(&case(&["s.sv"], None), &env).unwrap());
        assert!(
            !M1Rule
                .includes(&case(&["v.sv"], Some("uvm")), &env)
                .unwrap()
        );
        assert!(M1Rule.includes(&case(&["nope.sv"], None), &env).is_err());
        assert_eq!(M1Rule.name(), "m1");
    }

    #[test]
    fn feature_names() {
        assert_eq!(
            unsupported_feature(
                "UN0001",
                "SystemVerilog data type `logic` is not supported yet (planned for M3)"
            ),
            "UN0001: SystemVerilog data type `logic`"
        );
        assert_eq!(
            unsupported_feature("UN0101", "encrypted"),
            "UN0101: encrypted"
        );
    }
}
