//! プリプロセッサのテストの補助。
#![allow(dead_code)]

use svsim_common::diag::{DiagSink, Diagnostic, Severity, render_human};
use svsim_common::source::{FileId, FileOrigin, SourceMap};
use svsim_preproc::{
    PreprocOptions, PreprocState, PreprocessedFile, Preprocessor, render_spellings,
};
use svsim_syntax::token::TokenKind;

/// 実行結果。
pub struct Run {
    pub sm: SourceMap,
    pub diags: Vec<Diagnostic>,
    pub outs: Vec<PreprocessedFile>,
    pub state: PreprocState,
}

impl Run {
    /// `i` 番目のファイルの出力の綴り (空白 1 個区切り)。
    pub fn spell(&self, i: usize) -> String {
        render_spellings(&self.sm, &self.outs[i].tokens)
    }

    /// 1 個目のファイルの出力の綴り。
    pub fn out(&self) -> String {
        self.spell(0)
    }

    /// エラーと警告のコード (発行順)。
    pub fn codes(&self) -> Vec<&'static str> {
        self.diags
            .iter()
            .filter(|d| matches!(d.severity, Severity::Error | Severity::Warning))
            .map(|d| d.code.map_or("-", |c| c.0))
            .collect()
    }

    /// エラーのコード (発行順)。
    pub fn errors(&self) -> Vec<&'static str> {
        self.diags
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| d.code.map_or("-", |c| c.0))
            .collect()
    }

    /// 診断を人間向けに表示したもの (デバッグ用)。
    pub fn rendered(&self) -> String {
        self.diags
            .iter()
            .map(|d| render_human(&self.sm, d))
            .collect()
    }

    /// 出力トークンの種類 (Eof を除く)。
    pub fn kinds(&self, i: usize) -> Vec<TokenKind> {
        self.outs[i]
            .tokens
            .tokens()
            .iter()
            .map(|t| t.kind)
            .filter(|k| *k != TokenKind::Eof)
            .collect()
    }

    /// 全ての実ファイル (Virtual・Disk・Include) について、再構成が元のバイト列と一致することを確かめる。
    pub fn assert_lossless(&self) {
        for out in &self.outs {
            let mut ids: Vec<FileId> = out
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
            assert!(ids.contains(&out.file));
            for id in ids {
                let f = self.sm.file(id);
                if matches!(f.origin(), FileOrigin::MacroExpansion { .. }) {
                    continue;
                }
                if f.display_name() == "<command line>" {
                    continue;
                }
                let text = f.text();
                let back = out.tokens.reconstruct(id, text);
                assert!(
                    back == text,
                    "lossless reconstruction failed for {}:\n--- got\n{}\n--- want\n{}",
                    f.display_name(),
                    String::from_utf8_lossy(&back),
                    String::from_utf8_lossy(text)
                );
            }
        }
    }
}

/// 仮想ファイル (名前, 内容) を順に処理する。
pub fn run_files_with(files: &[(&str, &str)], opts: PreprocOptions) -> Run {
    let mut sm = SourceMap::new();
    let ids: Vec<FileId> = files
        .iter()
        .map(|(n, t)| {
            sm.add_file(
                FileOrigin::Virtual {
                    name: (*n).to_string(),
                },
                t.as_bytes().to_vec(),
            )
        })
        .collect();
    let mut diags = DiagSink::new();
    let mut pp = Preprocessor::new(opts, &mut sm, &mut diags);
    let outs: Vec<PreprocessedFile> = ids.iter().map(|&f| pp.process_source(f)).collect();
    let state = pp.finish();
    Run {
        sm,
        diags: diags.diagnostics().to_vec(),
        outs,
        state,
    }
}

/// 仮想ファイルを既定のオプションで処理する。
pub fn run_files(files: &[(&str, &str)]) -> Run {
    run_files_with(files, PreprocOptions::default())
}

/// `t.sv` 1 個を処理する。
pub fn pp(src: &str) -> Run {
    run_files(&[("t.sv", src)])
}

/// `t.sv` 1 個を処理し、エラー・警告が無く、ロスレスであることを確かめて出力の綴りを返す。
pub fn ok(src: &str) -> String {
    let r = pp(src);
    assert!(
        r.codes().is_empty(),
        "unexpected diagnostics:\n{}",
        r.rendered()
    );
    r.assert_lossless();
    r.out()
}

/// テスト用の一時ディレクトリ (cargo の CARGO_TARGET_TMPDIR の下。名前で分ける)。
pub fn tmpdir(name: &str) -> std::path::PathBuf {
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("svsim-preproc")
        .join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("create tmpdir");
    d
}
