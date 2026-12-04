//! プリプロセッサを単体で動かす (デバッグ用。`svsim preprocess` の代わり)。
//!
//! ```text
//! cargo run -p svsim-preproc --example preprocess -- [+incdir+DIR] [+define+N=V] [--trace-includes] [--check] FILE...
//! ```
//! `--check` は出力の代わりに、各ファイルの診断の件数とロスレス再構成の検査結果だけを 1 行ずつ出す
//! (`<path>\t<errors>\t<roundtrip ok|NG>\t<first error code>`)。ファイルごとに新しいプリプロセッサを使う。

use std::path::PathBuf;

use svsim_common::diag::{DiagSink, render_human};
use svsim_common::source::{FileOrigin, SourceMap};
use svsim_preproc::{PreprocOptions, Preprocessor, render_include_trace, render_text};

fn main() {
    let mut opts = PreprocOptions::default();
    let mut files = Vec::new();
    let mut check = false;
    for a in std::env::args().skip(1) {
        if let Some(d) = a.strip_prefix("+incdir+") {
            opts.incdirs.extend(d.split('+').map(PathBuf::from));
        } else if let Some(d) = a.strip_prefix("+define+") {
            for def in d.split('+') {
                match def.split_once('=') {
                    Some((n, v)) => opts.defines.push((n.into(), Some(v.into()))),
                    None => opts.defines.push((def.into(), None)),
                }
            }
        } else if a == "--trace-includes" {
            opts.trace_includes = true;
        } else if a == "--check" {
            check = true;
        } else {
            files.push(PathBuf::from(a));
        }
    }
    if check {
        for f in &files {
            let mut sm = SourceMap::new();
            let mut diags = DiagSink::new();
            let mut pp = Preprocessor::new(opts.clone(), &mut sm, &mut diags);
            let r = pp.process_file(f);
            drop(pp);
            let Ok(out) = r else {
                println!("{}\tio-error\t-\t-", f.display());
                continue;
            };
            let mut ok = true;
            let mut ids: Vec<_> = out
                .tokens
                .tokens()
                .iter()
                .filter(|t| t.expn.is_none())
                .map(|t| t.span.file)
                .chain(
                    out.tokens
                        .trivia()
                        .iter()
                        .filter(|t| t.expn.is_none())
                        .map(|t| t.span.file),
                )
                .collect();
            ids.sort();
            ids.dedup();
            for fid in ids {
                if !matches!(
                    sm.file(fid).origin(),
                    FileOrigin::Disk(_) | FileOrigin::Include { .. }
                ) {
                    continue;
                }
                let text = sm.file(fid).text();
                if out.tokens.reconstruct(fid, text) != text {
                    ok = false;
                }
            }
            let first = diags
                .diagnostics()
                .iter()
                .find(|d| d.severity == svsim_common::diag::Severity::Error)
                .and_then(|d| d.code)
                .map_or("-", |c| c.0);
            println!(
                "{}\t{}\t{}\t{}",
                f.display(),
                diags.error_count(),
                if ok { "ok" } else { "NG" },
                first
            );
        }
        return;
    }
    let mut sm = SourceMap::new();
    let mut diags = DiagSink::new();
    let mut outs = Vec::new();
    {
        let mut pp = Preprocessor::new(opts, &mut sm, &mut diags);
        for f in &files {
            match pp.process_file(f) {
                Ok(o) => outs.push(o),
                Err(e) => eprintln!("error: {e}"),
            }
        }
    }
    for o in &outs {
        print!("{}", render_include_trace(&sm, o));
        print!("{}", render_text(&sm, o));
    }
    for d in diags.into_sorted() {
        eprint!("{}", render_human(&sm, &d));
    }
}
