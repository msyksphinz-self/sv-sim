//! 設計集 (`tests/designs/*`) の全設計をエラボし、エラーが 0 件であることを確かめる
//! (M1-T12 の完了条件。`meta.toml` の `files` (無ければ `top.v`) を順に読み、`top` をトップにする)。

mod common;

use common::*;
use svsim_common::diag::Severity;
use svsim_elab::ElabOptions;

/// `meta.toml` から `key = "..."` と `key = ["a", "b"]` を読む (toml crate に依存しないための簡単な読み方)。
fn meta_value(meta: &str, key: &str) -> Option<Vec<String>> {
    for line in meta.lines() {
        let l = line.trim();
        let Some(rest) = l.strip_prefix(key) else {
            continue;
        };
        let Some(v) = rest.trim_start().strip_prefix('=') else {
            continue;
        };
        let v = v.trim();
        let items: Vec<String> = v
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .map(|x| x.trim().trim_matches('"').to_owned())
            .filter(|x| !x.is_empty())
            .collect();
        return Some(items);
    }
    None
}

#[test]
fn designs_elaborate_without_errors() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/designs");
    let mut dirs: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("meta.toml").is_file())
        // sv-sim の対応待ちの設計 (meta.toml の `svsim_pending`、tests/designs/README.md) は飛ばす
        .filter(|p| {
            !std::fs::read_to_string(p.join("meta.toml"))
                .unwrap_or_default()
                .lines()
                .any(|l| l.trim_start().starts_with("svsim_pending"))
        })
        .collect();
    dirs.sort();
    assert!(dirs.len() >= 40, "designs: {}", dirs.len());
    let mut bad = Vec::new();
    let mut n_insts = 0;
    for d in &dirs {
        let meta = std::fs::read_to_string(d.join("meta.toml")).unwrap();
        let files = meta_value(&meta, "files").unwrap_or_else(|| vec!["top.v".to_owned()]);
        let top = meta_value(&meta, "top").and_then(|v| v.into_iter().next());
        let srcs: Vec<(String, String)> = files
            .iter()
            .map(|f| (f.clone(), std::fs::read_to_string(d.join(f)).unwrap()))
            .collect();
        let refs: Vec<(&str, &str)> = srcs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let opts = ElabOptions {
            tops: top.into_iter().collect(),
            ..ElabOptions::default()
        };
        let e = elab_files(&refs, &opts);
        let errs: Vec<String> = e
            .front_diags
            .iter()
            .chain(&e.diags)
            .filter(|x| x.severity == Severity::Error)
            .map(|x| format!("{:?} {}", x.code.map(|c| c.0), x.message))
            .collect();
        if !errs.is_empty() || e.design.is_none() {
            bad.push(format!("{}:\n  {}", d.display(), errs.join("\n  ")));
        } else {
            n_insts += e.d().insts.len();
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert!(n_insts >= 40);
}
