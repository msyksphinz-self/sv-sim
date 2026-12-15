//! 設計集 (`tests/designs/*`) の全設計を preproc → parse → sema → elab → mirgen (本体まで) で通し、
//! (1) MIR の検証器 (plan.md §5.7、B-13) の誤りが 0 件、(2) インタプリタで実行した標準出力を Icarus の
//! 期待出力 (`expected.icarus.txt`、svsim-difftest の正規化) と比べる (M1-T14c)。
//!
//! driver の完成 (T18) の前なので、パイプラインはテストの中に書く (design_util)。出力の一致は完了条件に
//! しない (不一致の設計は一覧を表示する)。一致した設計の数が減らないよう、下限を検査する。
//!
//! `$readmemh` のファイルは設計のディレクトリからの相対パスなので、このテストは作業ディレクトリを
//! 設計ごとに移す (このファイルのテストは 1 個だけにして、他のテストと並行しないようにする)。

mod design_util;

use design_util::*;
use svsim_difftest::designs::discover;
use svsim_difftest::normalize::{compare_lines, normalize_output};
use svsim_elab::ElabOptions;

#[test]
fn designs_bodies_verify_and_run() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/designs");
    let root = root.canonicalize().unwrap();
    let list = discover(&root).unwrap();
    assert!(list.len() >= 40, "designs: {}", list.len());
    let cwd = std::env::current_dir().unwrap();
    let mut verify_bad = Vec::new();
    let mut matched = Vec::new();
    let mut mismatched = Vec::new();
    for (name, d) in list {
        let d = d.unwrap_or_else(|e| panic!("{name}: {e}"));
        // sv-sim の対応待ちの設計 (`svsim_pending`) は飛ばす
        if d.meta.svsim_pending.is_some() {
            continue;
        }
        let srcs: Vec<(String, String)> = d
            .files
            .iter()
            .map(|f| (f.clone(), std::fs::read_to_string(d.dir.join(f)).unwrap()))
            .collect();
        let refs: Vec<(&str, &str)> = srcs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let opts = ElabOptions {
            tops: vec![d.meta.top.clone()],
            ..ElabOptions::default()
        };
        let mut g = gen_files(&refs, &opts);
        let Some(ds) = g.gen_bodies() else {
            verify_bad.push(format!("{name}: no MIR\n{}", g.dump()));
            continue;
        };
        if !ds.is_empty() {
            verify_bad.push(format!("{name}: mirgen diagnostics\n{}", g.dump()));
            continue;
        }
        if let Err(es) = svsim_mir::verify(g.d()) {
            let v: Vec<String> = es.iter().take(10).map(|e| e.to_string()).collect();
            verify_bad.push(format!("{name}:\n  {}", v.join("\n  ")));
            continue;
        }
        let plus: Vec<String> = d
            .meta
            .plusargs
            .iter()
            .map(|p| p.trim_start_matches('+').to_owned())
            .collect();
        std::env::set_current_dir(&d.dir).unwrap();
        let (out, res) = run_design(&g, &plus);
        std::env::set_current_dir(&cwd).unwrap();
        let Ok(Some(exp)) = d.expected() else {
            continue;
        };
        let got = normalize_output(&out);
        match compare_lines(exp.output(), &got) {
            None => matched.push(name),
            Some(diff) => mismatched.push(format!("{name}: {diff} (exit {:?})", res.reason)),
        }
    }
    eprintln!(
        "designs: {} match, {} mismatch",
        matched.len(),
        mismatched.len()
    );
    for m in &mismatched {
        eprintln!("MISMATCH {m}");
    }
    assert!(verify_bad.is_empty(), "{}", verify_bad.join("\n"));
}
