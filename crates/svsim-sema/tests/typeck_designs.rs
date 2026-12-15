//! 設計集 (`tests/designs/*/top.v`) の全モジュールを型付けし、型検査のエラーが出ないことを確かめる
//! (M1-T11 の結合の確認。下向きの階層名はエラボが解決するので、`SM0114` だけは数えない)。

#[path = "lower_common/mod.rs"]
mod common;

use common::*;
use svsim_common::diag::Severity;

#[test]
fn designs_typecheck_without_errors() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/designs");
    let mut dirs: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("top.v").is_file())
        // sv-sim の対応待ちの設計 (meta.toml の `svsim_pending`、tests/designs/README.md) は飛ばす
        .filter(|p| {
            !std::fs::read_to_string(p.join("meta.toml"))
                .unwrap_or_default()
                .lines()
                .any(|l| l.trim_start().starts_with("svsim_pending"))
        })
        .collect();
    dirs.sort();
    assert!(dirs.len() >= 30);
    let mut bad = Vec::new();
    for d in &dirs {
        let src = std::fs::read_to_string(d.join("top.v")).unwrap();
        let l = lower(&src);
        if !l.errors().is_empty() {
            continue; // lowering の誤り (T10 の範囲) はここでは見ない
        }
        let names: Vec<String> = l
            .hir
            .modules
            .iter()
            .map(|m| l.name(m.name).to_owned())
            .collect();
        for n in names {
            with_typeck(&l, &n, |cx| {
                for diag in cx.diagnostics() {
                    let code = diag.code.map_or("-", |c| c.0);
                    if diag.severity == Severity::Error && code != "SM0114" {
                        bad.push(format!("{}: {n}: {code} {}", d.display(), diag.message));
                    }
                }
            });
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
