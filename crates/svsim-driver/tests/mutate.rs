//! 変異テスト (受け入れ基準 S-5、test-plan TC30)。
//!
//! 種のファイルを決定的な乱数 (seed 固定の splitmix64) で壊し (トークンの削除・重複・隣との入れ替え、
//! バイトの置き換え)、driver でプリプロセス + パースする。panic が 0 件で、全件が終わる (燃料で必ず止まる)
//! ことを確かめる。時間切れ (燃料切れ `PP0007`/`SY0006`) は許すが件数を出す。
//!
//! - 種: リポジトリの `tests/designs/**/*.v` (常にある)。環境変数 `SVSIM_MUTATE_DIR` があれば、その下の
//!   `*.v`/`*.sv`/`*.vh`/`*.svh` も加える (sv-tests のチェックアウトの `tests/` を渡す想定。
//!   `cargo corpus fetch sv-tests` の後、`<cache>/sv-tests/<rev>/tests`)。
//! - 件数: 通常のテストは 1000 件 ([`mutate_1000`])、1 万件版は `#[ignore]` ([`mutate_10000`]。
//!   `cargo test -p svsim-driver --test mutate -- --ignored`)。
//! - 再現: 失敗したら seed と変異の番号を出す。`SVSIM_MUTATE_SEED`、`SVSIM_MUTATE_ONLY=<番号>` で 1 件だけ
//!   作り直せる。同じ seed なら同じ入力列になる ([`mutants_are_deterministic`])。

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use svsim_common::diag::DiagSink;
use svsim_common::source::{FileOrigin, SourceMap};
use svsim_driver::frontend::{FrontStage, FrontendConfig, run_frontend};
use svsim_syntax::lexer::lex_file;
use svsim_syntax::token::TokenKind;

const DEFAULT_SEED: u64 = 0x5EED_0005_5EED_0005;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn collect(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect(&p, exts, out);
        } else if p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| exts.contains(&e))
        {
            out.push(p);
        }
    }
}

/// 種のファイルの内容 (パスの順。決定的)。
fn seeds() -> Vec<Vec<u8>> {
    let mut files = Vec::new();
    let designs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/designs");
    collect(&designs, &["v"], &mut files);
    if let Some(d) = std::env::var_os("SVSIM_MUTATE_DIR") {
        collect(Path::new(&d), &["v", "sv", "vh", "svh"], &mut files);
    }
    let v: Vec<Vec<u8>> = files
        .iter()
        .filter_map(|p| std::fs::read(p).ok())
        .filter(|t| !t.is_empty() && t.len() < 1 << 20)
        .collect();
    assert!(!v.is_empty(), "no seed files under {}", designs.display());
    v
}

/// 変異 1 件: `i` 番目の入力を作る。
fn mutant(seeds: &[Vec<u8>], seed: u64, i: usize) -> Vec<u8> {
    let mut rng = Rng(seed ^ (i as u64).wrapping_mul(0xA24B_AED4_963E_E407));
    let src = &seeds[rng.below(seeds.len())];
    // トークンの範囲 (字句解析だけ。キーワード化しない)
    let mut sink = DiagSink::new();
    let mut sm = SourceMap::new();
    let fid = sm.add_file(
        FileOrigin::Virtual {
            name: "seed".into(),
        },
        src.clone(),
    );
    let ts = lex_file(src, fid, None, &mut sink);
    let spans: Vec<(usize, usize)> = ts
        .tokens()
        .iter()
        .filter(|t| t.kind != TokenKind::Eof)
        .map(|t| (t.span.lo as usize, t.span.hi as usize))
        .collect();
    let mut text = src.clone();
    let n_ops = 1 + rng.below(4);
    for _ in 0..n_ops {
        let op = rng.below(4);
        if spans.is_empty() || op == 3 {
            // バイトの置き換え
            if !text.is_empty() {
                let at = rng.below(text.len());
                const BYTES: &[u8] = b"();{}[]`'\"\\/*+-=@#$,.:?x0\n ";
                let b = BYTES[rng.below(BYTES.len())];
                text[at] = b;
            }
            continue;
        }
        // トークンの操作は元のテキストのトークンの範囲で行い、長さが変わったら範囲外は読み飛ばす
        let (lo, hi) = spans[rng.below(spans.len())];
        if hi > text.len() {
            continue;
        }
        match op {
            0 => {
                text.drain(lo..hi);
            }
            1 => {
                let tok = text[lo..hi].to_vec();
                text.splice(hi..hi, std::iter::once(b' ').chain(tok));
            }
            _ => {
                // 次のトークンと入れ替え
                let j = spans.iter().position(|s| *s == (lo, hi)).unwrap();
                if let Some(&(lo2, hi2)) = spans.get(j + 1)
                    && hi2 <= text.len()
                    && lo2 >= hi
                {
                    let a = text[lo..hi].to_vec();
                    let b = text[lo2..hi2].to_vec();
                    let mid = text[hi..lo2].to_vec();
                    let mut rep = b;
                    rep.extend(mid);
                    rep.extend(a);
                    text.splice(lo..hi2, rep);
                }
            }
        }
    }
    text
}

struct Report {
    panics: Vec<String>,
    timeouts: usize,
    with_errors: usize,
}

fn run_mutants(count: usize) -> Report {
    let seed: u64 = std::env::var("SVSIM_MUTATE_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(DEFAULT_SEED);
    let only: Option<usize> = std::env::var("SVSIM_MUTATE_ONLY")
        .ok()
        .and_then(|s| s.parse().ok());
    let seeds = seeds();
    let dir = tempfile::tempdir().unwrap();
    let next = AtomicUsize::new(0);
    let panics = Mutex::new(Vec::new());
    let timeouts = AtomicUsize::new(0);
    let with_errors = AtomicUsize::new(0);
    let indices: Vec<usize> = match only {
        Some(i) => vec![i],
        None => (0..count).collect(),
    };
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(8);
    std::thread::scope(|s| {
        for w in 0..workers {
            let (seeds, dir, next, panics, timeouts, with_errors, indices) = (
                &seeds,
                dir.path(),
                &next,
                &panics,
                &timeouts,
                &with_errors,
                &indices,
            );
            s.spawn(move || {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&i) = indices.get(k) else { break };
                    let text = mutant(seeds, seed, i);
                    let f = dir.join(format!("w{w}.v"));
                    std::fs::write(&f, &text).unwrap();
                    let cfg = FrontendConfig {
                        files: vec![f],
                        jobs: 1,
                        ..FrontendConfig::default()
                    };
                    match catch_unwind(AssertUnwindSafe(|| run_frontend(&cfg, FrontStage::Parse))) {
                        Ok(out) => {
                            let fuel = out.diags.iter().any(|d| {
                                d.code.is_some_and(|c| c.0 == "PP0007" || c.0 == "SY0006")
                            });
                            if fuel {
                                timeouts.fetch_add(1, Ordering::Relaxed);
                            }
                            if out.error_count() > 0 {
                                with_errors.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                        Err(_) => panics.lock().unwrap().push(format!(
                            "panic: SVSIM_MUTATE_SEED={seed} SVSIM_MUTATE_ONLY={i}"
                        )),
                    }
                }
            });
        }
    });
    let mut panics = panics.into_inner().unwrap();
    panics.sort();
    Report {
        panics,
        timeouts: timeouts.into_inner(),
        with_errors: with_errors.into_inner(),
    }
}

fn check(count: usize) {
    let r = run_mutants(count);
    eprintln!(
        "mutate: {count} inputs, {} with errors, {} timeouts (fuel), {} panics",
        r.with_errors,
        r.timeouts,
        r.panics.len()
    );
    assert!(r.panics.is_empty(), "{}", r.panics.join("\n"));
}

// S-5 (push の CI): 1000 件
#[test]
fn mutate_1000() {
    check(1000);
}

// S-5 (corpus-parse の定期): 1 万件
#[test]
#[ignore]
fn mutate_10000() {
    check(10_000);
}

// 同じ seed なら同じ入力列 (再現できる)
#[test]
fn mutants_are_deterministic() {
    let s = seeds();
    for i in [0, 1, 17, 999] {
        assert_eq!(mutant(&s, DEFAULT_SEED, i), mutant(&s, DEFAULT_SEED, i));
    }
    // 変異は元と違うものを作る (ほとんどの場合)
    let differ = (0..50)
        .filter(|&i| !s.contains(&mutant(&s, DEFAULT_SEED, i)))
        .count();
    assert!(differ > 40, "{differ}");
}
