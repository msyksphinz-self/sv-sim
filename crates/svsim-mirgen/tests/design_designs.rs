//! 設計集 (`tests/designs/*`) の全設計を elab → mirgen (インスタンス側、M1-T14b) まで通し、
//! MIR の検証器 (plan.md §5.7) の誤りが 0 件であることを確かめる。

mod design_util;

use design_util::*;
use svsim_elab::ElabOptions;

/// `meta.toml` から `key = "..."` と `key = ["a", "b"]` を読む。
fn meta_value(meta: &str, key: &str) -> Option<Vec<String>> {
    for line in meta.lines() {
        let l = line.trim();
        let Some(rest) = l.strip_prefix(key) else {
            continue;
        };
        let Some(v) = rest.trim_start().strip_prefix('=') else {
            continue;
        };
        let items: Vec<String> = v
            .trim()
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
fn designs_generate_and_verify() {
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
    let mut n_sigs = 0;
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
        let g = gen_files(&refs, &opts);
        let Some(gen_) = &g.gen_ else {
            bad.push(format!("{}: no MIR\n{}", d.display(), g.dump()));
            continue;
        };
        if !g.gen_diags.is_empty() {
            bad.push(format!("{}: diagnostics\n{}", d.display(), g.dump()));
        }
        if let Err(es) = svsim_mir::verify(&gen_.design) {
            let v: Vec<String> = es.iter().take(10).map(|e| e.to_string()).collect();
            bad.push(format!("{}:\n  {}", d.display(), v.join("\n  ")));
        }
        // 表の長さの整合 (T14c が使う表)。
        let md = &gen_.design;
        assert_eq!(gen_.proc_src.len(), md.procs.len());
        assert_eq!(gen_.func_src.len(), md.funcs.len());
        assert_eq!(gen_.maps.len(), md.specs.len());
        // 全インスタンスの全スロットが実体を指す (信号の範囲の中)。
        assert!(
            md.inst_slots
                .iter()
                .all(|e| e.sig.as_u32() < md.signals.len() as u32)
        );
        n_sigs += md.signals.len();
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert!(n_sigs > 100);
}
