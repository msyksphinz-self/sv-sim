//! ivtest (Icarus Verilog の回帰テスト) のアダプタ (M1 plan.md §8.5、M1-T20。Q-4: M1 は取得と計測のみ)。
//!
//! ivtest のテストの一覧 [`IVTEST_LISTS`] (`<root>/regress-vlg.list`。1364-2005 のテスト) を読み、
//! 1 行を 1 ケースにする。ivtest のスクリプトは GPL なのでコードは写していない。固定コミット
//! (v13_0、`dfeee909`) の `vvp_reg.pl` と `perl-lib/RegressionList.pm` の**挙動**を読んで、
//! 次の規則にした。
//!
//! # 一覧の行
//!
//! - 行の区切りは `\n` (行末の `\r` は除く)。行末の `\` は継続で、次の行の先頭の空白を除いて連結する。
//! - 先頭の空白の後が `#` の行と、空白だけの行は飛ばす。それ以外は最初の `#` 以降を注釈として除く。
//! - 空白で区切って欄にする: `<名前> <種類>[,<追加引数>...] [<ディレクトリ>] [<4 欄目>] [<5 欄目>]`。
//!   欄が 2 つ未満の行はエラー ([`Discovery::errors`]。ivtest のスクリプトも止まる)。
//! - **名前**: `<接頭辞>:<名前>` の形は版や設定ごとの差し替えで、接頭辞が [`ICARUS_VERSION_PREFIX`]
//!   (固定コミットの版 `v13`) か空のものだけを使い、同じ名前の先の行を置き換える。それ以外の接頭辞の行は
//!   飛ばす。接頭辞の無い名前が 2 回出たら、先の行が勝つ (後の行は警告して飛ばす)。
//! - **種類と追加引数**: 2 欄目を `,` で分け、先頭が種類、残りが iverilog の追加引数。追加引数のうち `+`
//!   で始まるものは実行時の引数 (vvp の plusarg)、それ以外はコンパイラ (iverilog) の引数。
//! - **ディレクトリ**: 3 欄目 (無ければ `<root>` 自身)。
//! - **4 欄目・5 欄目** (ivtest のスクリプトの挙動のとおり):
//!   - 欄がちょうど 4 つ: `gold=<f>` / `unordered=<f>` ならゴールドが `gold/<f>`、`diff=<a>:<b>[:<n>]` なら
//!     出力ファイル `a` と期待 `b` の比較、それ以外はトップモジュール名。
//!   - 欄がちょうど 5 つ: 5 欄目が `gold=` / `unordered=` / `diff=` ならそれを使い、**トップモジュールは
//!     指定しない** (4 欄目のモジュール名はスクリプトが使わない。一覧の先頭の説明とは違うが、ゴールドを
//!     作った実行に合わせる)。
//!   - 6 欄以上: 4 欄目以降を使わない (スクリプトと同じ)。
//!
//!   ゴールドと比較の情報は `meta` に残すだけ (照合 = Compare 段階は M2。Q-4)。
//!
//! # ケース
//!
//! - **ID**: `<エントリ名>/<名前>` (ivtest はテストを名前で識別する。名前は一覧の中で一意)。
//! - **入力ファイル**: `<root>/<ディレクトリ>/<名前>.v` の 1 つ (ivtest のスクリプトは作業ディレクトリ
//!   `<root>` で `./<ディレクトリ>/<名前>.v` をコンパイルする)。`<ディレクトリ>/<名前>.v` は
//!   [`crate::paths::check_rel_path`] で検査し、不正なら警告してケースを除く。ファイルが無い
//!   (通常のファイルでない) ときはエラーにしてケースを除く (スクリプトでは「missing source file」の失敗)。
//! - **include のディレクトリ**: `<root>` (ivtest の `include "ivltests/x.v"` はスクリプトの作業
//!   ディレクトリ `<root>` からの相対。runner の探索の (1) カレントディレクトリはチェックアウトなので、
//!   `<root>` を incdir にして同じ結果にする)。
//! - **マクロ**: 追加引数の `-D<名前>[=<値>]` だけ。ivtest のスクリプトが既定 (strict でない設定) で付ける
//!   `-D__ICARUS_UNSIZED__` は付けない (Icarus 独自の「サイズ無しの定数を無制限の幅にする」拡張を前提に
//!   した分岐を選ぶ印で、規格どおりの側を測るため。strict の設定と同じ)。`__ICARUS__` も定義しない。
//! - **トップモジュール**: 上の 4 欄目の規則。
//!
//! # 種類 → 期待 ([`type_expectation`]、M1 plan.md §8.5)
//!
//! | 種類 | `target` | `should_fail` |
//! |---|---|---|
//! | `normal` | Simulate | いいえ |
//! | `CE` (コンパイルエラーが期待) | Elaborate | はい |
//! | `CO` (コンパイルだけ) | Elaborate | いいえ |
//! | `RE` (実行時エラーが期待) | Simulate | はい |
//! | それ以外 (`CN`、`EF`、`NI`、`TE` 等) | Preprocess | いいえ。`Skipped` の印を付ける |
//!
//! M1 は Simulate の合格を「実行時エラーが無い」だけで判定する (`PASSED` の検査とゴールドの照合は M2)。
//! plan に無い種類は評価しないので、`target` は最も前の段階にして、Preprocess の分母だけに
//! `Undetermined` として入れる。
//!
//! # 追加引数 → `Skipped` の印 ([`classify_args`])
//!
//! 次のケースには `Skipped` の印 ([`crate::discover::SKIP_META_KEY`]) を付ける。理由の文字列は
//! [`skip_reason_sv`] / [`skip_reason_option`] / [`skip_reason_type`] の形 (理由別に集計できるように)。
//! 判定は種類、SystemVerilog の世代、その他の引数の順で、最初に当たったもの。
//!
//! - SystemVerilog の世代の指定 [`SV_GENERATIONS`] (`-g2005-sv`、`-g2009`、`-g2012`、`-g2017`、`-g2023`):
//!   SV のテストなので M1 では評価しない (M1 plan.md §8.5)。
//! - ケースの入力を変える引数で、[`TestCase`] で表せないもの (`-f<コマンドファイル>`、`-y<ライブラリ>` 等。
//!   下の「受け付ける引数」以外のすべて)。
//!
//! 受け付ける引数 (印を付けない。`meta` の `ivl_args` に残す):
//!
//! - `-D<名前>[=<値>]` (マクロ。[`TestCase::defines`] に入れる)
//! - `-W<警告>` (警告の切り替え)
//! - `-g<それ以外>` (`-g2001`、`-g1995` などの Verilog の世代、`-gspecify`、`-gno-io-range-error`、
//!   `-gstrict-ca-eval`、`-grelative-include` 等の Icarus の動作の切り替え)
//! - `-T<min|typ|max>` (min:typ:max の選択)、`-S` (合成)、`-p<名前>=<値>` (Icarus の内部の設定)
//!
//! `+` で始まる実行時の引数は `meta` の `plusargs` に残す (Simulate の runner が使う。M1-T18)。
//!
//! # meta
//!
//! `type` (種類)、`list` (一覧のファイル名)、`line` (行番号)、`dir`、`ivl_args`、`plusargs`、`gold`、
//! `unordered` (`1`)、`diff` (`<a>:<b>[:<n>]`)、`skip` (印の理由)。空のものは入れない。

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::Error;
use crate::discover::{
    Diagnostic, Discovery, Expectation, SKIP_META_KEY, TestCase, checked_root, read_text,
};
use crate::paths::{check_rel_path, join_normalized};
use crate::stage::Stage;

/// 読む一覧 (`<root>` からの相対)。M1 plan.md §8.5 は 1364-2005 のテストの `regress-vlg.list` だけ。
pub const IVTEST_LISTS: [&str; 1] = ["regress-vlg.list"];

/// 版ごとの差し替えの行 (`<接頭辞>:<名前>`) のうち使う接頭辞 (固定コミット v13_0 の版)。
pub const ICARUS_VERSION_PREFIX: &str = "v13";

/// SystemVerilog の世代を選ぶ iverilog の引数。これを持つケースは `Skipped` (M1 plan.md §8.5)。
pub const SV_GENERATIONS: [&str; 5] = ["-g2005-sv", "-g2009", "-g2012", "-g2017", "-g2023"];

/// 一覧の 1 行 (解析した欄)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ListLine {
    /// 行番号 (1 始まり。継続した行は最初の行の番号)。
    pub line: usize,
    /// テストの名前 (接頭辞を除いたもの)。
    pub name: String,
    /// 種類 (`normal`、`CE` 等。2 欄目の最初の `,` の前)。
    pub ty: String,
    /// iverilog の追加引数 (`+` で始まらないもの。順序どおり)。
    pub ivl_args: Vec<String>,
    /// 実行時の引数 (`+` で始まるもの。順序どおり)。
    pub plusargs: Vec<String>,
    /// ディレクトリ (3 欄目。無ければ空)。
    pub dir: String,
    /// トップモジュール。
    pub top: Option<String>,
    /// ゴールドのファイル (`gold/<f>`)。
    pub gold: Option<String>,
    /// ゴールドを行の順序を無視して比べるか (`unordered=`)。
    pub unordered: bool,
    /// `diff=` の値 (`<a>:<b>[:<n>]`)。
    pub diff: Option<String>,
}

/// 一覧の解析の結果。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ParsedList {
    /// 行。一覧に最後に残った順 (差し替えた行は後ろに移る)。名前は一意。
    pub lines: Vec<ListLine>,
    /// 警告 `(行番号, 内容)`。
    pub warnings: Vec<(usize, String)>,
    /// エラー `(行番号, 内容)` (その行は使わない)。
    pub errors: Vec<(usize, String)>,
}

/// 一覧の文字列を解析する (モジュールの doc の「一覧の行」)。
pub fn parse_list(text: &str) -> ParsedList {
    let mut out = ParsedList::default();
    let raw: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let mut i = 0;
    while i < raw.len() {
        let line_no = i + 1;
        let mut line = raw[i].to_string();
        i += 1;
        // 行末の `\` は継続 (次の行の先頭の空白を除いて連結)
        while let Some(head) = line.strip_suffix('\\') {
            line = head.to_string();
            if i < raw.len() {
                line.push_str(raw[i].trim_start());
                i += 1;
            } else {
                break;
            }
        }
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let body = line.split_once('#').map_or(line.as_str(), |(b, _)| b);
        let fields: Vec<&str> = body.split_whitespace().collect();
        if fields.len() < 2 {
            out.errors.push((
                line_no,
                format!(
                    "a test line needs at least 2 fields (name and type), got {}",
                    fields.len()
                ),
            ));
            continue;
        }
        // 名前と、版・設定ごとの差し替えの接頭辞
        let (name, replace) = match fields[0].split_once(':') {
            Some((prefix, rest)) => {
                if prefix != ICARUS_VERSION_PREFIX && !prefix.is_empty() {
                    continue;
                }
                (rest.split(':').next().unwrap_or("").to_string(), true)
            }
            None => (fields[0].to_string(), false),
        };
        if name.is_empty() {
            out.errors.push((line_no, "empty test name".into()));
            continue;
        }
        let pos = out.lines.iter().position(|l| l.name == name);
        if let Some(p) = pos {
            if replace {
                out.lines.remove(p);
            } else {
                out.warnings.push((
                    line_no,
                    format!(
                        "test `{name}` is already defined on line {}; ignored",
                        out.lines[p].line
                    ),
                ));
                continue;
            }
        }
        // 種類と追加引数
        let mut parts = fields[1].split(',');
        let ty = parts.next().unwrap_or("").to_string();
        let (plusargs, ivl_args): (Vec<String>, Vec<String>) = parts
            .filter(|a| !a.is_empty())
            .map(str::to_string)
            .partition(|a| a.starts_with('+'));
        let dir = fields.get(2).copied().unwrap_or("").to_string();
        let mut l = ListLine {
            line: line_no,
            name,
            ty,
            ivl_args,
            plusargs,
            dir,
            top: None,
            gold: None,
            unordered: false,
            diff: None,
        };
        match fields.len() {
            4 => {
                if !apply_compare_field(&mut l, fields[3]) {
                    l.top = Some(fields[3].to_string());
                }
            }
            5 => {
                // 4 欄目 (モジュール名) は使わない (モジュールの doc)
                apply_compare_field(&mut l, fields[4]);
            }
            _ => {}
        }
        out.lines.push(l);
    }
    out
}

/// `gold=` / `unordered=` / `diff=` の欄を `l` に入れる。どれでもなければ `false`。
fn apply_compare_field(l: &mut ListLine, f: &str) -> bool {
    if let Some(v) = f.strip_prefix("diff=") {
        l.diff = Some(v.to_string());
    } else if let Some(v) = f.strip_prefix("gold=") {
        l.gold = Some(format!("gold/{v}"));
    } else if let Some(v) = f.strip_prefix("unordered=") {
        l.gold = Some(format!("gold/{v}"));
        l.unordered = true;
    } else {
        return false;
    }
    true
}

/// 種類から期待を決める (M1 plan.md §8.5)。plan に無い種類は `None` (`Skipped` にする)。
pub fn type_expectation(ty: &str) -> Option<(Stage, bool)> {
    match ty {
        "normal" => Some((Stage::Simulate, false)),
        "CE" => Some((Stage::Elaborate, true)),
        "CO" => Some((Stage::Elaborate, false)),
        "RE" => Some((Stage::Simulate, true)),
        _ => None,
    }
}

/// plan に無い種類の `Skipped` の理由。
pub fn skip_reason_type(ty: &str) -> String {
    format!("ivtest test type `{ty}` is not measured in M1")
}

/// SystemVerilog の世代の引数を持つケースの `Skipped` の理由。
pub fn skip_reason_sv(arg: &str) -> String {
    format!("SystemVerilog test ({arg})")
}

/// 受け付けない iverilog の引数を持つケースの `Skipped` の理由。
pub fn skip_reason_option(arg: &str) -> String {
    format!("unsupported iverilog option `{arg}`")
}

/// iverilog の追加引数を分類した結果 ([`classify_args`])。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ArgClass {
    /// `-D` のマクロ (`NAME` か `NAME=VALUE`)。
    pub defines: Vec<String>,
    /// `Skipped` にする理由 (SystemVerilog の世代が先、次に受け付けない引数の最初のもの)。
    pub skip: Option<String>,
}

/// iverilog の追加引数を分類する (モジュールの doc の「追加引数 → `Skipped` の印」)。
pub fn classify_args(args: &[String]) -> ArgClass {
    let mut c = ArgClass::default();
    let mut unsupported = None;
    let mut sv = None;
    for a in args {
        if SV_GENERATIONS.contains(&a.as_str()) {
            sv.get_or_insert_with(|| skip_reason_sv(a));
        } else if let Some(d) = a.strip_prefix("-D") {
            if d.is_empty() || d.starts_with('=') {
                unsupported.get_or_insert_with(|| skip_reason_option(a));
            } else {
                c.defines.push(d.to_string());
            }
        } else if !is_accepted_arg(a) {
            unsupported.get_or_insert_with(|| skip_reason_option(a));
        }
    }
    c.skip = sv.or(unsupported);
    c
}

/// ケースの入力を変えない (または M1 の計測に影響しない) ので受け付ける iverilog の引数か。
fn is_accepted_arg(a: &str) -> bool {
    matches!(a, "-Tmin" | "-Ttyp" | "-Tmax" | "-S")
        || a.strip_prefix("-W").is_some_and(|w| !w.is_empty())
        || a.strip_prefix("-g").is_some_and(|g| !g.is_empty())
        || a.strip_prefix("-p").is_some_and(|p| p.contains('='))
}

/// 1 行からケースを作る。`root` はチェックアウトからの `discover.root`、`list` は一覧のファイル名。
///
/// 入力ファイルのパスが不正なら `Err` (警告にしてケースを除く)。ファイルがあるかは見ない
/// ([`discover_ivtest`] が見る)。
pub fn ivtest_case(
    entry_name: &str,
    root: &Path,
    list: &str,
    l: &ListLine,
) -> Result<TestCase, String> {
    let rel = if l.dir.is_empty() {
        format!("{}.v", l.name)
    } else {
        format!("{}/{}.v", l.dir, l.name)
    };
    let rel_path = check_rel_path(&rel)
        .map_err(|e| format!("source path `{rel}` {}; case excluded", e.describe()))?;
    let file = join_normalized(root, &rel_path);

    let mut meta = BTreeMap::new();
    let mut put = |k: &str, v: String| {
        if !v.is_empty() {
            meta.insert(k.to_string(), v);
        }
    };
    put("type", l.ty.clone());
    put("list", list.to_string());
    put("line", l.line.to_string());
    put("dir", l.dir.clone());
    put("ivl_args", l.ivl_args.join(" "));
    put("plusargs", l.plusargs.join(" "));
    put("gold", l.gold.clone().unwrap_or_default());
    put("diff", l.diff.clone().unwrap_or_default());
    if l.unordered {
        put("unordered", "1".into());
    }

    let args = classify_args(&l.ivl_args);
    let (target, should_fail, skip) = match type_expectation(&l.ty) {
        Some((t, sf)) => (t, sf, args.skip),
        None => (Stage::Preprocess, false, Some(skip_reason_type(&l.ty))),
    };
    if let Some(r) = skip {
        meta.insert(SKIP_META_KEY.to_string(), r);
    }
    let reason = match l.ty.as_str() {
        "CE" => Some("ivtest CE: compilation errors are expected".to_string()),
        "RE" => Some("ivtest RE: runtime errors are expected".to_string()),
        _ => None,
    };
    Ok(TestCase {
        id: format!("{entry_name}/{}", l.name),
        files: vec![file],
        incdirs: vec![join_normalized(root, Path::new(""))],
        defines: args.defines,
        top: l.top.clone(),
        expect: Expectation {
            should_fail,
            reason,
            target,
        },
        meta,
    })
}

/// ivtest アダプタ。`root` はチェックアウトからの相対パス (マニフェストの `discover.root`)。
///
/// [`IVTEST_LISTS`] を読んでケースを作る。ケースは `id` のバイト順に並べる (決定性のため)。
pub fn discover_ivtest(
    entry_name: &str,
    checkout_dir: &Path,
    root: &Path,
) -> Result<Discovery, Error> {
    let root_abs = checked_root(checkout_dir, root)?;
    let mut d = Discovery::default();
    for list in IVTEST_LISTS {
        let list_rel = join_normalized(root, Path::new(list));
        let list_abs = root_abs.join(list);
        let is_file = fs::symlink_metadata(&list_abs).is_ok_and(|m| m.file_type().is_file());
        if !is_file {
            d.errors.push(Diagnostic {
                path: list_rel,
                message: "test list is missing or not a regular file".into(),
            });
            continue;
        }
        let text = match read_text(&list_abs) {
            Ok(t) => t,
            Err(message) => {
                d.errors.push(Diagnostic {
                    path: list_rel,
                    message,
                });
                continue;
            }
        };
        let parsed = parse_list(&text);
        let diag = |(line, msg): (usize, String)| Diagnostic {
            path: list_rel.clone(),
            message: format!("line {line}: {msg}"),
        };
        d.warnings.extend(parsed.warnings.into_iter().map(diag));
        d.errors.extend(parsed.errors.into_iter().map(diag));
        for l in &parsed.lines {
            let case = match ivtest_case(entry_name, root, list, l) {
                Ok(c) => c,
                Err(msg) => {
                    d.warnings.push(diag((l.line, msg)));
                    continue;
                }
            };
            // 入力ファイルが通常のファイルとしてあること (シンボリックリンクはたどらない)
            let src = &case.files[0];
            let exists =
                fs::symlink_metadata(checkout_dir.join(src)).is_ok_and(|m| m.file_type().is_file());
            if !exists {
                d.errors.push(Diagnostic {
                    path: src.clone(),
                    message: format!(
                        "line {}: source file of test `{}` is missing or not a regular file",
                        l.line, l.name
                    ),
                });
                continue;
            }
            d.cases.push(case);
        }
    }
    d.cases.sort_by(|a, b| a.id.as_bytes().cmp(b.id.as_bytes()));
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::skip_reason;
    use std::path::PathBuf;

    fn one(text: &str) -> ListLine {
        let p = parse_list(text);
        assert!(p.errors.is_empty() && p.warnings.is_empty(), "{p:?}");
        assert_eq!(p.lines.len(), 1, "{p:?}");
        p.lines.into_iter().next().unwrap()
    }

    fn case(text: &str) -> TestCase {
        ivtest_case(
            "ivtest",
            Path::new("ivtest"),
            "regress-vlg.list",
            &one(text),
        )
        .unwrap()
    }

    // TC59: 種類 → target / should_fail (M1 plan.md §8.5)
    #[test]
    fn types_map_to_expectations() {
        for (ty, target, sf) in [
            ("normal", Stage::Simulate, false),
            ("CE", Stage::Elaborate, true),
            ("CO", Stage::Elaborate, false),
            ("RE", Stage::Simulate, true),
        ] {
            let c = case(&format!("t1\t{ty}\tivltests\n"));
            assert_eq!(c.expect.target, target, "{ty}");
            assert_eq!(c.expect.should_fail, sf, "{ty}");
            assert_eq!(c.expect.reason.is_some(), sf, "{ty}");
            assert!(skip_reason(&c).is_none(), "{ty}");
            assert_eq!(c.meta["type"], ty);
        }
    }

    // plan に無い種類は Skipped の印 (理由付き)、target は Preprocess
    #[test]
    fn other_types_are_skipped() {
        for ty in ["CN", "EF", "NI", "TE", "bogus"] {
            let c = case(&format!("t1 {ty} ivltests\n"));
            assert_eq!(skip_reason(&c), Some(skip_reason_type(ty).as_str()));
            assert_eq!(c.expect.target, Stage::Preprocess);
            assert!(!c.expect.should_fail);
        }
    }

    // TC59: -g2005-sv 等の SV の世代は Skipped
    #[test]
    fn sv_generations_are_skipped() {
        for a in SV_GENERATIONS {
            let c = case(&format!("t1 CE,{a} ivltests\n"));
            assert_eq!(
                skip_reason(&c),
                Some(format!("SystemVerilog test ({a})").as_str())
            );
            // 期待は種類のまま
            assert_eq!(c.expect.target, Stage::Elaborate);
            assert!(c.expect.should_fail);
        }
        // SV の理由は、ほかの受け付けない引数より優先する
        let c = case("t1 normal,-yx,-gspecify,-g2005-sv ivltests\n");
        assert_eq!(skip_reason(&c), Some("SystemVerilog test (-g2005-sv)"));
        // SV でない世代は受け付ける
        for a in [
            "-g2001",
            "-g2001-noconfig",
            "-g1995",
            "-g2005",
            "-g2",
            "-g1",
        ] {
            let c = case(&format!("t1 normal,{a} ivltests\n"));
            assert!(skip_reason(&c).is_none(), "{a}");
        }
    }

    #[test]
    fn args_classification() {
        let c = case("t1 normal,-gspecify,-Ttyp,-Wtimescale,-S,-pRECURSIVE_MOD_LIMIT=5 ivltests\n");
        assert!(skip_reason(&c).is_none());
        assert_eq!(
            c.meta["ivl_args"],
            "-gspecify -Ttyp -Wtimescale -S -pRECURSIVE_MOD_LIMIT=5"
        );
        // -D はマクロにする
        let c = case("t1 normal,-DA=1,-DB ivltests\n");
        assert_eq!(c.defines, vec!["A=1".to_string(), "B".to_string()]);
        assert!(skip_reason(&c).is_none());
        // 入力を変えるが表せない引数は Skipped (最初のもの)
        for (a, first) in [
            ("-yivltests", "-yivltests"),
            ("-fivltests/a.cf,-fivltests/b.cf", "-fivltests/a.cf"),
            ("-Iinc", "-Iinc"),
            ("-D", "-D"),
            ("-W", "-W"),
            ("-Tbogus", "-Tbogus"),
            ("-pX", "-pX"),
        ] {
            let c = case(&format!("t1 CO,{a} ivltests\n"));
            assert_eq!(
                skip_reason(&c),
                Some(skip_reason_option(first).as_str()),
                "{a}"
            );
        }
    }

    // `+` で始まる引数は実行時の引数 (Skipped にしない)
    #[test]
    fn plusargs_are_runtime_args() {
        let l = one("t1 normal,+a=1,-gspecify,+b ivltests\n");
        assert_eq!(l.plusargs, vec!["+a=1", "+b"]);
        assert_eq!(l.ivl_args, vec!["-gspecify"]);
        let c = case("t1 normal,+option ivltests\n");
        assert_eq!(c.meta["plusargs"], "+option");
        assert!(!c.meta.contains_key("ivl_args"));
        assert!(skip_reason(&c).is_none());
    }

    // TC59: 注釈行・空行は無視。行内の注釈は除く。CRLF
    #[test]
    fn comments_and_blank_lines() {
        let p = parse_list(
            "# header\n\n   \n  # indented\r\na normal ivltests # trailing\r\nb CE ivltests#x\n",
        );
        assert!(p.errors.is_empty() && p.warnings.is_empty(), "{p:?}");
        let names: Vec<&str> = p.lines.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
        assert_eq!(p.lines[0].dir, "ivltests");
        assert_eq!(p.lines[0].line, 5);
        assert_eq!(p.lines[1].dir, "ivltests");
        assert_eq!(p.lines[0].top, None);
    }

    #[test]
    fn continuation_lines() {
        let p = parse_list("a normal \\\n     ivltests \\\n   top\nb CO ivltests\n");
        assert!(p.errors.is_empty(), "{p:?}");
        assert_eq!(p.lines.len(), 2);
        assert_eq!(p.lines[0].line, 1);
        assert_eq!(p.lines[0].dir, "ivltests");
        assert_eq!(p.lines[0].top.as_deref(), Some("top"));
        assert_eq!(p.lines[1].line, 4);
        // 最後の行の継続はそこで終わる
        let p = parse_list("a normal ivltests\\");
        assert_eq!(p.lines.len(), 1);
    }

    // 4 欄目・5 欄目 (ivtest のスクリプトの挙動)
    #[test]
    fn fourth_and_fifth_fields() {
        let l = one("t normal ivltests gold=t.gold\n");
        assert_eq!(l.gold.as_deref(), Some("gold/t.gold"));
        assert!(!l.unordered && l.top.is_none());
        let l = one("t normal ivltests unordered=t.gold\n");
        assert_eq!(l.gold.as_deref(), Some("gold/t.gold"));
        assert!(l.unordered);
        let l = one("t normal ivltests diff=out.txt:gold/x.txt:2\n");
        assert_eq!(l.diff.as_deref(), Some("out.txt:gold/x.txt:2"));
        assert!(l.gold.is_none() && l.top.is_none());
        let l = one("t normal ivltests main\n");
        assert_eq!(l.top.as_deref(), Some("main"));
        // 5 欄: 5 欄目を使い、4 欄目のモジュール名は使わない
        let l = one("t normal contrib pictest gold=pic.gold\n");
        assert_eq!(l.gold.as_deref(), Some("gold/pic.gold"));
        assert_eq!(l.top, None);
        // 6 欄以上: 4 欄目以降は使わない
        let l = one("t normal ivltests main gold=x extra\n");
        assert_eq!((l.top.as_ref(), l.gold.as_ref()), (None, None));
        // 3 欄目が無ければディレクトリは root
        let l = one("t normal\n");
        assert_eq!(l.dir, "");
        let c = ivtest_case("ivtest", Path::new("ivtest"), "x.list", &l).unwrap();
        assert_eq!(c.files, vec![PathBuf::from("ivtest/t.v")]);
        assert!(!c.meta.contains_key("dir"));
    }

    #[test]
    fn case_paths_and_meta() {
        let c = case("addsr normal ivltests main gold=x\n");
        assert_eq!(c.id, "ivtest/addsr");
        assert_eq!(c.files, vec![PathBuf::from("ivtest/ivltests/addsr.v")]);
        assert_eq!(c.incdirs, vec![PathBuf::from("ivtest")]);
        // __ICARUS_UNSIZED__ / __ICARUS__ は定義しない
        assert!(c.defines.is_empty());
        assert_eq!(c.top, None);
        assert_eq!(c.meta["list"], "regress-vlg.list");
        assert_eq!(c.meta["line"], "1");
        assert_eq!(c.meta["gold"], "gold/x");
        assert!(!c.meta.contains_key("skip"));
        let c = case("t normal ./ivltests/ top\n");
        assert_eq!(c.files, vec![PathBuf::from("ivtest/ivltests/t.v")]);
        assert_eq!(c.top.as_deref(), Some("top"));
    }

    // 取得したファイルは信頼しない: 外を指しうるパスは除外
    #[test]
    fn unsafe_paths_are_rejected() {
        for text in [
            "t normal ../x\n",
            "t normal /etc\n",
            "../t normal ivltests\n",
            "t normal C:/x\n",
            "t normal a\\b\n",
        ] {
            let p = parse_list(text);
            let l = &p.lines[0];
            let e = ivtest_case("ivtest", Path::new("ivtest"), "x.list", l).unwrap_err();
            assert!(e.contains("case excluded"), "{text:?}: {e}");
        }
    }

    #[test]
    fn short_lines_are_errors() {
        let p = parse_list("lonely\nok normal ivltests\n");
        assert_eq!(p.errors.len(), 1);
        assert_eq!(p.errors[0].0, 1);
        assert_eq!(p.lines.len(), 1);
        // 接頭辞の後の名前が空
        let p = parse_list("v13: normal ivltests\n");
        assert_eq!(p.errors.len(), 1);
        // 空の接頭辞は使う (スクリプトの設定が空のとき一致する)
        let p = parse_list(":x normal ivltests\n");
        assert!(p.errors.is_empty());
        assert_eq!(p.lines[0].name, "x");
    }

    // 名前の重複と、版ごとの差し替え
    #[test]
    fn duplicates_and_version_prefixes() {
        let p = parse_list("a normal d1\nb normal d\na CE d2\n");
        assert_eq!(p.lines.len(), 2);
        assert_eq!(p.lines[0].dir, "d1");
        assert_eq!(p.warnings.len(), 1);
        assert_eq!(p.warnings[0].0, 3);

        // v13: は差し替え (後ろに移る)。それ以外の版・設定は飛ばす
        let p = parse_list("a normal d1\nb normal d\nv13:a CE d2\nv12:b CE d3\n-S:b CO d4\n");
        assert!(p.warnings.is_empty(), "{p:?}");
        let got: Vec<(&str, &str, &str)> = p
            .lines
            .iter()
            .map(|l| (l.name.as_str(), l.ty.as_str(), l.dir.as_str()))
            .collect();
        assert_eq!(got, [("b", "normal", "d"), ("a", "CE", "d2")]);
        // 差し替えの後の接頭辞の無い同名は、先が勝つ
        let p = parse_list("v13:a CE d2\na normal d1\n");
        assert_eq!(p.lines.len(), 1);
        assert_eq!(p.lines[0].ty, "CE");
        assert_eq!(p.warnings.len(), 1);
    }

    fn write(dir: &Path, rel: &str, text: &str) {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    #[test]
    fn discovers_cases_from_list() {
        let d = tempfile::tempdir().unwrap();
        let co = d.path();
        write(
            co,
            "ivtest/regress-vlg.list",
            "# list\nzz normal ivltests\naa CE ivltests\nmissing normal ivltests\nsv CE,-g2005-sv ivltests\nbad normal ../x\n",
        );
        for f in ["zz", "aa", "sv"] {
            write(
                co,
                &format!("ivtest/ivltests/{f}.v"),
                "module m; endmodule\n",
            );
        }
        let disc = discover_ivtest("ivtest", co, Path::new("ivtest")).unwrap();
        let ids: Vec<&str> = disc.cases.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["ivtest/aa", "ivtest/sv", "ivtest/zz"]);
        assert_eq!(disc.errors.len(), 1, "{:?}", disc.errors);
        assert_eq!(
            disc.errors[0].path,
            PathBuf::from("ivtest/ivltests/missing.v")
        );
        assert_eq!(disc.warnings.len(), 1, "{:?}", disc.warnings);
        assert_eq!(
            disc.warnings[0].path,
            PathBuf::from("ivtest/regress-vlg.list")
        );
        assert!(disc.warnings[0].message.starts_with("line 6:"));
        let s = disc.stats();
        assert_eq!(s.by_type["normal"], 1);
        assert_eq!(s.by_type["CE"], 2);
        assert_eq!(s.keys["skip"], 1);
        assert_eq!(s.should_fail, 2);
    }

    #[test]
    fn missing_list_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("ivtest")).unwrap();
        let disc = discover_ivtest("ivtest", d.path(), Path::new("ivtest")).unwrap();
        assert!(disc.cases.is_empty());
        assert_eq!(disc.errors.len(), 1);
        assert!(discover_ivtest("ivtest", d.path(), Path::new("nope")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_sources_are_not_followed() {
        let d = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "x.v", "module x; endmodule\n");
        write(d.path(), "ivtest/regress-vlg.list", "x normal ivltests\n");
        fs::create_dir_all(d.path().join("ivtest/ivltests")).unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("x.v"),
            d.path().join("ivtest/ivltests/x.v"),
        )
        .unwrap();
        let disc = discover_ivtest("ivtest", d.path(), Path::new("ivtest")).unwrap();
        assert!(disc.cases.is_empty());
        assert_eq!(disc.errors.len(), 1);
    }
}
