//! `svsim-difftest` コマンド (M1-T9a、plan.md §9)。リポジトリの最上位で実行する。
//!
//! - `list [--designs DIR]`: 設計集の一覧と `meta.toml` の検査結果。誤りがあれば終了コード 1。
//! - `gen-icarus [--designs DIR] [--out DIR] [--filter S] [--mode golden|designs]
//!   [--iverilog CMD] [--vvp CMD] [--generation G]`: Icarus で期待出力を作る
//!   ([`svsim_difftest::icarus`])。golden で失敗した設計があれば終了コード 1。
//!   `--iverilog`/`--vvp` の既定は環境変数 `IVERILOG`/`VVP`、それも無ければ `iverilog`/`vvp`。
//! - `normalize FILE`: 正規化した出力を表示する (§9.3)。取り出した `$finish`/`$stop` の列は標準エラーに出す。
//! - `compare-vcd EXPECTED ACTUAL`: 2 つの VCD を比べる。違えば終了コード 1。
//!
//! 終了コード: 0 = 成功、1 = 失敗、2 = 使い方の誤り。

#![forbid(unsafe_code)]

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use svsim_difftest::designs;
use svsim_difftest::icarus::{GenOptions, IcarusConfig, Mode, generate};
use svsim_difftest::normalize::normalize_output;
use svsim_difftest::vcd::{compare_vcd, parse_vcd};

const USAGE: &str = "usage:
  svsim-difftest list [--designs DIR]
  svsim-difftest gen-icarus [--designs DIR] [--out DIR] [--filter S] [--mode golden|designs]
                            [--iverilog CMD] [--vvp CMD] [--generation G]
  svsim-difftest normalize FILE
  svsim-difftest compare-vcd EXPECTED ACTUAL";

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("svsim-difftest: {msg}\n{USAGE}");
    ExitCode::from(2)
}

/// `--key value` の形の引数を読む。
struct Opts {
    pairs: Vec<(String, String)>,
    positional: Vec<String>,
}

fn parse_opts(args: &[String], keys: &[&str]) -> Result<Opts, String> {
    let mut pairs = Vec::new();
    let mut positional = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if let Some(k) = a.strip_prefix("--") {
            let (k, v) = match k.split_once('=') {
                Some((k, v)) => (k.to_owned(), v.to_owned()),
                None => {
                    let v = it.next().ok_or(format!("--{k} needs a value"))?;
                    (k.to_owned(), v.clone())
                }
            };
            if !keys.contains(&k.as_str()) {
                return Err(format!("unknown option --{k}"));
            }
            pairs.push((k, v));
        } else {
            positional.push(a.clone());
        }
    }
    Ok(Opts { pairs, positional })
}

impl Opts {
    fn get(&self, k: &str) -> Option<&str> {
        self.pairs
            .iter()
            .rev()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.as_str())
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((cmd, rest)) = args.split_first() else {
        return usage_error("no subcommand");
    };
    match cmd.as_str() {
        "list" => cmd_list(rest),
        "gen-icarus" => cmd_gen(rest),
        "normalize" => cmd_normalize(rest),
        "compare-vcd" => cmd_compare_vcd(rest),
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        other => usage_error(&format!("unknown subcommand `{other}`")),
    }
}

fn cmd_list(args: &[String]) -> ExitCode {
    let o = match parse_opts(args, &["designs"]) {
        Ok(o) if o.positional.is_empty() => o,
        Ok(_) => return usage_error("list takes no positional argument"),
        Err(e) => return usage_error(&e),
    };
    let dir = PathBuf::from(o.get("designs").unwrap_or("tests/designs"));
    let list = match designs::discover(&dir) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("svsim-difftest: {e}");
            return ExitCode::from(1);
        }
    };
    let mut bad = 0;
    for (name, d) in &list {
        match d {
            Ok(d) => {
                let exp = if d.dir.join(designs::EXPECTED_ICARUS).is_file() {
                    "expected"
                } else {
                    "uncreated"
                };
                println!(
                    "{name}\ttop={}\tfiles={}\t{exp}{}",
                    d.meta.top,
                    d.files.join(","),
                    if d.meta.vcd.is_some() { "\tvcd" } else { "" }
                );
            }
            Err(e) => {
                bad += 1;
                println!("{name}\tERROR\t{e}");
            }
        }
    }
    println!("TOTAL designs={} errors={bad}", list.len());
    if bad == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn cmd_gen(args: &[String]) -> ExitCode {
    let keys = [
        "designs",
        "out",
        "filter",
        "mode",
        "iverilog",
        "vvp",
        "generation",
    ];
    let o = match parse_opts(args, &keys) {
        Ok(o) if o.positional.is_empty() => o,
        Ok(_) => return usage_error("gen-icarus takes no positional argument"),
        Err(e) => return usage_error(&e),
    };
    let mode = match o.get("mode").unwrap_or("golden") {
        "golden" => Mode::Golden,
        "designs" => Mode::Designs,
        m => return usage_error(&format!("unknown mode `{m}`")),
    };
    let env_or = |k: &str, env: &str, def: &str| {
        o.get(k)
            .map(str::to_owned)
            .or_else(|| std::env::var(env).ok().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| def.to_owned())
    };
    let defaults = IcarusConfig::default();
    let opts = GenOptions {
        designs_dir: PathBuf::from(o.get("designs").unwrap_or("tests/designs")),
        out_dir: PathBuf::from(o.get("out").unwrap_or("target/difftest/icarus")),
        filter: o.get("filter").unwrap_or("").to_owned(),
        mode,
        config: IcarusConfig {
            iverilog: env_or("iverilog", "IVERILOG", &defaults.iverilog),
            vvp: env_or("vvp", "VVP", &defaults.vvp),
            generation: o
                .get("generation")
                .unwrap_or(&defaults.generation)
                .to_owned(),
        },
    };
    match generate(&opts) {
        Ok(s) => {
            print!("{}", s.to_text());
            if s.failed() {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            eprintln!("svsim-difftest: gen-icarus: {e}");
            ExitCode::from(1)
        }
    }
}

fn read(path: &str) -> Result<String, ExitCode> {
    std::fs::read(path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .map_err(|e| {
            eprintln!("svsim-difftest: {path}: {e}");
            ExitCode::from(1)
        })
}

fn cmd_normalize(args: &[String]) -> ExitCode {
    let [file] = args else {
        return usage_error("normalize takes one FILE");
    };
    let text = match std::fs::read(file) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("svsim-difftest: {file}: {e}");
            return ExitCode::from(1);
        }
    };
    let n = normalize_output(&text);
    if let Err(e) = std::io::stdout().write_all(&n.to_bytes()) {
        eprintln!("svsim-difftest: {e}");
        return ExitCode::from(1);
    }
    for end in &n.ends {
        eprintln!("{end}");
    }
    ExitCode::SUCCESS
}

fn cmd_compare_vcd(args: &[String]) -> ExitCode {
    let [a, b] = args else {
        return usage_error("compare-vcd takes EXPECTED and ACTUAL");
    };
    let parse = |p: &str| -> Result<_, ExitCode> {
        parse_vcd(&read(p)?).map_err(|e| {
            eprintln!("svsim-difftest: {p}: {e}");
            ExitCode::from(1)
        })
    };
    let (ea, eb) = match (parse(a), parse(b)) {
        (Ok(x), Ok(y)) => (x, y),
        (Err(c), _) | (_, Err(c)) => return c,
    };
    match compare_vcd(&ea, &eb) {
        None => {
            println!("same");
            ExitCode::SUCCESS
        }
        Some(d) => {
            println!("{d}");
            ExitCode::from(1)
        }
    }
}
