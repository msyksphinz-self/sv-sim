//! ivtest (Icarus Verilog の回帰テスト) のアダプタ (M1 plan.md §8.5、M1-T20。Q-4: M1 は取得と計測のみ)。
//!
//! ivtest のテストの一覧 [`IVTEST_LISTS`] (`<root>/regress-fsv.list` と `<root>/regress-vlg.list`) を読み、
//! 1 行を 1 ケースにする。ivtest のスクリプトは GPL なのでコードは写していない。固定コミット
//! (v13_0、`dfeee909`) の `vvp_reg.pl` と `perl-lib/RegressionList.pm` の**挙動**を読んで、
//! 次の規則にした。
//!
//! # 一覧の組み合わせ (M1-T30 K-b)
//!
//! - ケースの集合は `regress-vlg.list` (1364-2005 のテスト) の名前。
//! - ivtest のドライバは SystemVerilog を強制する設定 (`--force-sv`) のとき `regress-fsv.list` を最初に読み、
//!   同じ名前は**先に読んだ定義が勝つ** (後の一覧の同名の行は読み飛ばす)。`regress-fsv.list` は「1800 に
//!   対応したシミュレータなら通るべきテスト」の定義 (1364 では誤りだが 1800 では合法、等) で、sv-sim は
//!   `.v` も構文・意味を 1800-2023 で解釈する (版ごとの検査は未定。ivtest-triage.md §4 の Q-1) ので、
//!   こちらに合わせる: `regress-vlg.list` の名前が `regress-fsv.list` にもあれば、fsv の行を使う
//!   (`list` は `regress-fsv.list`、元の vlg の 2 欄目は `meta` の `vlg_type` に残す)。
//! - `regress-fsv.list` にだけある名前 (`regress-synth.list` 等、M1 で読まない一覧のテスト) はケースにしない
//!   (ケースの集合を `regress-vlg.list` のまま保つ)。
//! - どちらの一覧も、無ければエラー ([`Discovery::errors`])。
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
//!   ゴールドと比較の情報は `meta` の `gold`・`unordered`・`diff` に一覧の値のまま残し、照合のしかたを
//!   [`crate::compare::CompareSpec`] の形でも書く (下の「Compare 段階」。M2-T4)。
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
//! | `normal` | Compare (M2-T4。M1 は Simulate) | いいえ |
//! | `CE` (コンパイルエラーが期待) | Elaborate | はい |
//! | `CO` (コンパイルだけ) | Elaborate | いいえ |
//! | `RE` (実行時エラーが期待) | Simulate | はい |
//! | それ以外 (`CN`、`EF`、`NI`、`TE` 等) | Preprocess | いいえ。`Skipped` の印を付ける |
//!
//! Simulate の合格は「実行時エラーが無い」だけで判定し、出力の照合 (ゴールド、`PASSED` の行) は
//! `normal` のケースの Compare 段階で行う (下の「Compare 段階」)。`CE`・`RE` のゴールドは Icarus の
//! エラーメッセージを含むので比べない ([`crate::compare`] の「対象のケース」)。
//! plan に無い種類は評価しないので、`target` は最も前の段階にして、Preprocess の分母だけに
//! `Undetermined` として入れる。
//!
//! # Compare 段階 (M2 plan.md §9.2、M2-T4)
//!
//! `target` が Compare のケース (種類 `normal` で、既知の差で期待をエラーに変えなかったもの) には、
//! 照合のしかた ([`crate::compare::CompareSpec`]) を `meta` に書く:
//!
//! - `gold=<f>` / `unordered=<f>`: ゴールドは `<root>/gold/<f>` (`compare_gold` はチェックアウトからの相対
//!   パス)。
//! - `diff=<a>:<b>[:<n>]`: 出力ファイル `a` はケースの作業ディレクトリからの相対パス (ivtest のドライバは
//!   作業ディレクトリ `<root>` で実行し、`work/<x>` に書かせる。sv-sim の runner はケースごとの一時
//!   ディレクトリを作業ディレクトリにする)。期待 `b` は `<root>/<b>`。
//! - どれも無い: 出力に `PASSED` の行があること。
//!
//! ゴールド・出力ファイルのパスは [`crate::paths::check_rel_path`] で検査し、不正なら警告してケースを除く
//! (入力ファイルと同じ)。
//!
//! # `regress-fsv.list` のゴールド (M2 plan-review m-22)
//!
//! fsv の行を使うケースは、照合も fsv の行のゴールド (`*-fsv.gold`、または fsv の行にゴールドが無ければ
//! `PASSED` の行) を使う。fsv の行は「1800 として解釈したときの期待」で、sv-sim の解釈 (`.v` も 1800-2023)
//! と合う。vlg の行のゴールドとの違いは基準の計測で確かめた (`docs/milestones/M2/ivtest-baseline.md`)。
//!
//! # min:typ:max の選択 (`-Tmin`/`-Ttyp`/`-Tmax`、M2 plan.md §4.11)
//!
//! 追加引数の最後の `-T<min|typ|max>` を `meta` の `delays` (`min` / `typ` / `max`) に残す。runner は
//! これを `--delays` と同じ設定にして実行する (無ければ既定の typ。M2-T16a、`runners.rs` の `compile_config_for`)。
//!
//! # 追加引数 → `Skipped` の印 ([`classify_args`])
//!
//! 次のケースには `Skipped` の印 ([`crate::discover::SKIP_META_KEY`]) を付ける。理由の文字列は
//! [`skip_reason_sv`] / [`skip_reason_option`] / [`skip_reason_type`] の形 (理由別に集計できるように)。
//! 判定は種類、SystemVerilog の世代、その他の引数の順で、最初に当たったもの。
//!
//! - SystemVerilog の世代の指定 [`SV_GENERATIONS`] (`-g2005-sv`、`-g2009`、`-g2012`、`-g2017`、`-g2023`):
//!   SV のテストなので M1 では評価しない (M1 plan.md §8.5)。
//! - 1364-1995 の世代の指定 [`V1995_GENERATIONS`] (`-g1995`、`-g1`): sv-sim は 1364-1995 の規則
//!   (宣言の初期値が無い、左辺の暗黙のネットが無い 等) を持たないので評価しない ([`skip_reason_v1995`]。
//!   M1-T30 K-a)。`-g2001`/`-g2001-noconfig`/`-g2`/`-g2005` は 1364-2005 と同じ扱いで受け付ける。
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
//! 受け付ける Icarus の引数のうち、期待に関わるものの扱い (M1-T30 K-c〜K-e):
//!
//! - `-gno-io-range-error` (非 ANSI のポートの範囲の食い違いをエラーから警告に下げる Icarus 独自の切り替え):
//!   IEEE 1800-2023 §23.2.2.1 (1364-2005 §12.3.3) では誤りなので、`normal`/`CO` のケースでも
//!   **期待はエラー** (`should_fail`、`target = Elaborate`) にする。既知の差 [`KNOWN_DIFF_NO_IO_RANGE_ERROR`]。
//! - `-gspecify` (specify を解釈する): `CE` のケースは specify の中の誤りを期待しているが、sv-sim は specify を
//!   読み飛ばして無視する (PLAN §0 の非目標、M1 plan.md §1.3) ので評価しない (`Skipped`、既知の差
//!   [`KNOWN_DIFF_PLAN0`])。`normal`/`CO` は specify を無視したまま測る (遅延の値の照合は Compare = M2)。
//! - `-Winfloop` (Icarus の「タイミング制御の無い always」の静的な検査の警告の切り替え): 警告だけなので
//!   受け付ける。その検査による `CE` は下の名前の表 (`ICARUS:INFLOOP`) で扱う。
//! - `-Ttyp`/`-Tmin`/`-Tmax` (min:typ:max の選択): 受け付ける。`-Ttyp` は Icarus と sv-sim の既定 (typ) と
//!   同じ。`-Tmin`/`-Tmax` は値が変わるが、M1 は出力を照合しないので影響しない (Compare = M2 で選択の
//!   仕組みが要る)。
//!
//! # 名前で決める既知の差 ([`KNOWN_DIFF_CASES`]。M1-T30 K-c、ivtest-triage.md)
//!
//! 一覧の期待が Icarus 独自の挙動に依るケースは、名前の表で既知の差の ID (`ICARUS:<種類>`) を
//! `meta` の `known_diff` に付け、期待を規格に合わせる:
//!
//! - `ICARUS:INFLOOP` (`CE`): タイミング制御の無い always を Icarus は誤りにするが、1800-2023 §9.2.2.1 は
//!   誤りにしない (実行が進まないだけ)。`Skipped` (理由に ID を書く)。
//! - `ICARUS:LENIENT` (`normal`): Icarus は警告で済ませるが、規格では誤り (例: `` `undef`` した後の
//!   マクロの使用。§22.5.1、§22.5.2)。期待はエラー。
//!
//! # meta
//!
//! `type` (種類)、`list` (一覧のファイル名)、`line` (行番号)、`dir`、`ivl_args`、`plusargs`、`gold`、
//! `unordered` (`1`)、`diff` (`<a>:<b>[:<n>]`)、`skip` (印の理由)、`vlg_type` (fsv の行を使ったときの
//! vlg の 2 欄目)、`known_diff` (既知の差の ID)、`delays` (`-T` の選択)、照合の指定
//! (`compare`、`compare_gold`、`compare_output`、`compare_skip`。[`crate::compare`])。空のものは入れない。

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::Error;
use crate::compare::{CompareSpec, split_diff_field};
use crate::discover::{
    Diagnostic, Discovery, Expectation, SKIP_META_KEY, TestCase, checked_root, read_text,
};
use crate::paths::{check_rel_path, join_normalized};
use crate::stage::Stage;

/// SystemVerilog を強制する設定でドライバが最初に読む一覧 (モジュールの doc の「一覧の組み合わせ」)。
pub const FSV_LIST: &str = "regress-fsv.list";

/// ケースの集合を決める一覧 (1364-2005 のテスト。M1 plan.md §8.5)。
pub const VLG_LIST: &str = "regress-vlg.list";

/// 読む一覧 (`<root>` からの相対)。読む順 (先の定義が勝つ)。
pub const IVTEST_LISTS: [&str; 2] = [FSV_LIST, VLG_LIST];

/// 1364-1995 の世代を選ぶ iverilog の引数。これを持つケースは `Skipped` (M1-T30 K-a)。
pub const V1995_GENERATIONS: [&str; 2] = ["-g1995", "-g1"];

/// 既知の差: タイミング制御の無い always を Icarus が誤りにする (1800-2023 §9.2.2.1 は誤りにしない)。
pub const KNOWN_DIFF_INFLOOP: &str = "ICARUS:INFLOOP";

/// 既知の差: Icarus が警告で済ませるが規格では誤り。
pub const KNOWN_DIFF_LENIENT: &str = "ICARUS:LENIENT";

/// 既知の差: `-gno-io-range-error` で Icarus が非 ANSI のポートの範囲の食い違いを許す (§23.2.2.1 では誤り)。
pub const KNOWN_DIFF_NO_IO_RANGE_ERROR: &str = "ICARUS:NO_IO_RANGE_ERROR";

/// 既知の差: specify を解釈する前提のケース (`-gspecify` の `CE`)。specify は PLAN §0 の非目標。
pub const KNOWN_DIFF_PLAN0: &str = "PLAN:0";

/// 名前で決める既知の差 (ivtest-triage.md §2・§3 の分類 B と OK)。`(名前, ID)`。
pub const KNOWN_DIFF_CASES: &[(&str, &str)] = &[
    ("always3.1.10A", KNOWN_DIFF_INFLOOP),
    ("always3.1.1A", KNOWN_DIFF_INFLOOP),
    ("always3.1.1B", KNOWN_DIFF_INFLOOP),
    ("always3.1.2A", KNOWN_DIFF_INFLOOP),
    ("always3.1.2B", KNOWN_DIFF_INFLOOP),
    ("always3.1.2C", KNOWN_DIFF_INFLOOP),
    ("always3.1.2D", KNOWN_DIFF_INFLOOP),
    ("always3.1.2E", KNOWN_DIFF_INFLOOP),
    ("always3.1.2F", KNOWN_DIFF_INFLOOP),
    ("always3.1.3A", KNOWN_DIFF_INFLOOP),
    ("always3.1.3B", KNOWN_DIFF_INFLOOP),
    ("always3.1.3C", KNOWN_DIFF_INFLOOP),
    ("always3.1.3D", KNOWN_DIFF_INFLOOP),
    ("always3.1.3E", KNOWN_DIFF_INFLOOP),
    ("always3.1.3F", KNOWN_DIFF_INFLOOP),
    ("always3.1.3G", KNOWN_DIFF_INFLOOP),
    ("always3.1.3H", KNOWN_DIFF_INFLOOP),
    ("always3.1.3J", KNOWN_DIFF_INFLOOP),
    ("no_if_statement", KNOWN_DIFF_INFLOOP),
    ("pr1862744b", KNOWN_DIFF_INFLOOP),
    ("undef", KNOWN_DIFF_LENIENT),
];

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
        "normal" => Some((Stage::Compare, false)),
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

/// 1364-1995 の世代の引数を持つケースの `Skipped` の理由。
pub fn skip_reason_v1995(arg: &str) -> String {
    format!("Verilog-1995 test ({arg}): sv-sim has no IEEE 1364-1995 rules")
}

/// 既知の差で評価しないケースの `Skipped` の理由。
pub fn skip_reason_known_diff(id: &str) -> String {
    let why = match id {
        KNOWN_DIFF_INFLOOP => {
            "Icarus rejects an always construct without timing control; IEEE 1800-2023 §9.2.2.1 does not make it an error"
        }
        KNOWN_DIFF_PLAN0 => {
            "the expected error is in a specify block (-gspecify); specify is read and ignored (PLAN §0 non-goal)"
        }
        _ => "Icarus-specific expectation",
    };
    format!("known difference {id}: {why}")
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
    /// `Skipped` にする理由 (SystemVerilog の世代が先、次に 1364-1995 の世代、次に受け付けない引数の
    /// 最初のもの)。
    pub skip: Option<String>,
    /// `-gno-io-range-error` がある (期待はエラー。モジュールの doc)。
    pub no_io_range_error: bool,
    /// `-gspecify` がある。
    pub specify: bool,
}

/// iverilog の追加引数を分類する (モジュールの doc の「追加引数 → `Skipped` の印」)。
pub fn classify_args(args: &[String]) -> ArgClass {
    let mut c = ArgClass::default();
    let mut unsupported = None;
    let mut sv = None;
    let mut v1995 = None;
    for a in args {
        if SV_GENERATIONS.contains(&a.as_str()) {
            sv.get_or_insert_with(|| skip_reason_sv(a));
        } else if V1995_GENERATIONS.contains(&a.as_str()) {
            v1995.get_or_insert_with(|| skip_reason_v1995(a));
        } else if let Some(d) = a.strip_prefix("-D") {
            if d.is_empty() || d.starts_with('=') {
                unsupported.get_or_insert_with(|| skip_reason_option(a));
            } else {
                c.defines.push(d.to_string());
            }
        } else if !is_accepted_arg(a) {
            unsupported.get_or_insert_with(|| skip_reason_option(a));
        }
        match a.as_str() {
            "-gno-io-range-error" => c.no_io_range_error = true,
            "-gspecify" => c.specify = true,
            _ => {}
        }
    }
    c.skip = sv.or(v1995).or(unsupported);
    c
}

/// 追加引数の最後の `-T<min|typ|max>` の値 (モジュールの doc の「min:typ:max の選択」)。
pub fn delay_selection(args: &[String]) -> Option<&'static str> {
    args.iter().rev().find_map(|a| match a.as_str() {
        "-Tmin" => Some("min"),
        "-Ttyp" => Some("typ"),
        "-Tmax" => Some("max"),
        _ => None,
    })
}

/// 照合の指定を作る (モジュールの doc の「Compare 段階」)。パスが不正なら `Err` (ケースを除く)。
fn compare_spec(root: &Path, l: &ListLine) -> Result<CompareSpec, String> {
    let in_root = |what: &str, rel: &str| -> Result<String, String> {
        let p = check_rel_path(rel)
            .map_err(|e| format!("{what} path `{rel}` {}; case excluded", e.describe()))?;
        Ok(join_normalized(root, &p).to_string_lossy().into_owned())
    };
    if let Some(d) = &l.diff {
        let (a, b, skip) = split_diff_field(d);
        let output = check_rel_path(a)
            .map_err(|e| format!("output path `{a}` {}; case excluded", e.describe()))?
            .to_string_lossy()
            .into_owned();
        let gold = b.map(|b| in_root("expected file", b)).transpose()?;
        return Ok(CompareSpec::File { output, gold, skip });
    }
    if let Some(g) = &l.gold {
        return Ok(CompareSpec::Gold {
            gold: in_root("gold", g)?,
            unordered: l.unordered,
        });
    }
    Ok(CompareSpec::Passed)
}

/// 名前で決める既知の差 ([`KNOWN_DIFF_CASES`]) の ID。
pub fn known_diff_of(name: &str) -> Option<&'static str> {
    KNOWN_DIFF_CASES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, id)| *id)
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
    let (mut target, mut should_fail, mut skip) = match type_expectation(&l.ty) {
        Some((t, sf)) => (t, sf, args.skip),
        None => (Stage::Preprocess, false, Some(skip_reason_type(&l.ty))),
    };
    let mut reason = match l.ty.as_str() {
        "CE" => Some("ivtest CE: compilation errors are expected".to_string()),
        "RE" => Some("ivtest RE: runtime errors are expected".to_string()),
        _ => None,
    };
    // 既知の差 (モジュールの doc)。種類が評価の対象のときだけ。
    let measured = type_expectation(&l.ty).is_some();
    let known = if !measured {
        None
    } else if let Some(id) = known_diff_of(&l.name) {
        Some(id)
    } else if args.no_io_range_error && !should_fail {
        Some(KNOWN_DIFF_NO_IO_RANGE_ERROR)
    } else if args.specify && l.ty == "CE" {
        Some(KNOWN_DIFF_PLAN0)
    } else {
        None
    };
    if let Some(id) = known {
        meta.insert("known_diff".to_string(), id.to_string());
        match id {
            KNOWN_DIFF_INFLOOP | KNOWN_DIFF_PLAN0 => {
                skip.get_or_insert_with(|| skip_reason_known_diff(id));
            }
            _ if !should_fail => {
                // 規格では誤り: 期待はエラー (CE と同じく Elaborate までに失敗すれば期待どおり)。
                target = Stage::Elaborate;
                should_fail = true;
                reason = Some(format!(
                    "known difference {id}: an error is expected by IEEE 1800-2023 (Icarus accepts it)"
                ));
            }
            _ => {}
        }
    }
    if let Some(r) = skip {
        meta.insert(SKIP_META_KEY.to_string(), r);
    }
    if let Some(d) = delay_selection(&l.ivl_args) {
        meta.insert("delays".to_string(), d.to_string());
    }
    if target == Stage::Compare {
        compare_spec(root, l)?.write_meta(&mut meta);
    }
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
/// [`IVTEST_LISTS`] を読んでケースを作る (モジュールの doc の「一覧の組み合わせ」)。ケースは `id` の
/// バイト順に並べる (決定性のため)。
pub fn discover_ivtest(
    entry_name: &str,
    checkout_dir: &Path,
    root: &Path,
) -> Result<Discovery, Error> {
    let root_abs = checked_root(checkout_dir, root)?;
    let mut d = Discovery::default();
    let read = |list: &str, d: &mut Discovery| -> Option<ParsedList> {
        let list_rel = join_normalized(root, Path::new(list));
        let list_abs = root_abs.join(list);
        let is_file = fs::symlink_metadata(&list_abs).is_ok_and(|m| m.file_type().is_file());
        if !is_file {
            d.errors.push(Diagnostic {
                path: list_rel,
                message: "test list is missing or not a regular file".into(),
            });
            return None;
        }
        let text = match read_text(&list_abs) {
            Ok(t) => t,
            Err(message) => {
                d.errors.push(Diagnostic {
                    path: list_rel,
                    message,
                });
                return None;
            }
        };
        let parsed = parse_list(&text);
        let diag = |(line, msg): (usize, String)| Diagnostic {
            path: list_rel.clone(),
            message: format!("line {line}: {msg}"),
        };
        d.warnings.extend(parsed.warnings.iter().cloned().map(diag));
        d.errors.extend(parsed.errors.iter().cloned().map(diag));
        Some(parsed)
    };
    let fsv = read(FSV_LIST, &mut d).unwrap_or_default();
    let Some(vlg) = read(VLG_LIST, &mut d) else {
        return Ok(d);
    };
    for vl in &vlg.lines {
        // 先に読んだ fsv の定義が勝つ
        let (list, l) = match fsv.lines.iter().find(|f| f.name == vl.name) {
            Some(f) => (FSV_LIST, f),
            None => (VLG_LIST, vl),
        };
        let list_rel = join_normalized(root, Path::new(list));
        let mut case = match ivtest_case(entry_name, root, list, l) {
            Ok(c) => c,
            Err(msg) => {
                d.warnings.push(Diagnostic {
                    path: list_rel,
                    message: format!("line {}: {msg}", l.line),
                });
                continue;
            }
        };
        if list == FSV_LIST {
            let mut ty = vl.ty.clone();
            for a in vl.ivl_args.iter().chain(&vl.plusargs) {
                ty.push(',');
                ty.push_str(a);
            }
            case.meta.insert("vlg_type".to_string(), ty);
        }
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
            ("normal", Stage::Compare, false),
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
        // SV でない 1364-2001/2005 の世代は受け付ける
        for a in ["-g2001", "-g2001-noconfig", "-g2005", "-g2"] {
            let c = case(&format!("t1 normal,{a} ivltests\n"));
            assert!(skip_reason(&c).is_none(), "{a}");
        }
    }

    // M1-T30 K-a: 1364-1995 の世代 (-g1995、-g1) は Skipped (理由付き)。SV の世代が優先
    #[test]
    fn v1995_generations_are_skipped() {
        for a in V1995_GENERATIONS {
            let c = case(&format!("t1 CE,{a} ivltests\n"));
            assert_eq!(skip_reason(&c), Some(skip_reason_v1995(a).as_str()), "{a}");
            assert!(c.expect.should_fail);
        }
        let c = case("t1 CE,-g1995,-g2009 ivltests\n");
        assert_eq!(skip_reason(&c), Some("SystemVerilog test (-g2009)"));
        // 受け付けない引数より優先
        let c = case("t1 CE,-yx,-g1 ivltests\n");
        assert_eq!(skip_reason(&c), Some(skip_reason_v1995("-g1").as_str()));
    }

    // M1-T30 K-d: -gno-io-range-error の normal/CO は「期待はエラー」(§23.2.2.1)
    #[test]
    fn no_io_range_error_expects_error() {
        for ty in ["normal", "CO"] {
            let c = case(&format!(
                "t1 {ty},-gno-io-range-error,-Wno-anachronisms ivltests\n"
            ));
            assert!(c.expect.should_fail, "{ty}");
            assert_eq!(c.expect.target, Stage::Elaborate);
            assert!(skip_reason(&c).is_none());
            assert_eq!(c.meta["known_diff"], KNOWN_DIFF_NO_IO_RANGE_ERROR);
            assert!(
                c.expect
                    .reason
                    .as_deref()
                    .unwrap()
                    .contains(KNOWN_DIFF_NO_IO_RANGE_ERROR)
            );
        }
        // CE はもともと期待はエラー
        let c = case("t1 CE,-gno-io-range-error ivltests\n");
        assert!(c.expect.should_fail);
        assert!(!c.meta.contains_key("known_diff"));
    }

    // M1-T30 K-e: -gspecify の CE は PLAN:0 で Skipped。normal/CO はそのまま測る
    #[test]
    fn specify_ce_is_skipped() {
        let c = case("par_x CE,-gspecify ivltests\n");
        assert_eq!(
            skip_reason(&c),
            Some(skip_reason_known_diff(KNOWN_DIFF_PLAN0).as_str())
        );
        assert_eq!(c.meta["known_diff"], KNOWN_DIFF_PLAN0);
        for ty in ["normal", "CO"] {
            let c = case(&format!("t1 {ty},-gspecify,-Ttyp ivltests\n"));
            assert!(skip_reason(&c).is_none(), "{ty}");
            assert!(!c.meta.contains_key("known_diff"));
        }
    }

    // M1-T30 K-c: 名前で決める既知の差
    #[test]
    fn known_diff_cases_by_name() {
        // ICARUS:INFLOOP の CE は Skipped
        let c = case("always3.1.1A CE ivltests\n");
        assert_eq!(
            skip_reason(&c),
            Some(skip_reason_known_diff(KNOWN_DIFF_INFLOOP).as_str())
        );
        assert_eq!(c.meta["known_diff"], KNOWN_DIFF_INFLOOP);
        let c = case("pr1862744b CE,-Winfloop ivltests\n");
        assert_eq!(c.meta["known_diff"], KNOWN_DIFF_INFLOOP);
        assert!(skip_reason(&c).is_some());
        // ICARUS:LENIENT の normal は期待はエラー
        let c = case("undef normal ivltests gold=undef.gold\n");
        assert!(c.expect.should_fail);
        assert_eq!(c.expect.target, Stage::Elaborate);
        assert!(skip_reason(&c).is_none());
        assert_eq!(c.meta["known_diff"], KNOWN_DIFF_LENIENT);
        // plan に無い種類なら既知の差は付けない (種類の Skipped のまま)
        let c = case("undef NI ivltests\n");
        assert!(!c.meta.contains_key("known_diff"));
        assert_eq!(skip_reason(&c), Some(skip_reason_type("NI").as_str()));
        // 表の名前は一意
        let mut names: Vec<&str> = KNOWN_DIFF_CASES.iter().map(|(n, _)| *n).collect();
        let n = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), n);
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

    // M2-T4 (M2 plan.md §9.2、§4.11): 照合の指定と -T の選択を meta に書く
    #[test]
    fn compare_spec_and_delays_in_meta() {
        let c = case("t normal ivltests gold=t.gold\n");
        assert_eq!(c.expect.target, Stage::Compare);
        assert_eq!(c.meta["compare"], "gold");
        assert_eq!(c.meta["compare_gold"], "ivtest/gold/t.gold");
        let c = case("t normal ivltests unordered=t.gold\n");
        assert_eq!(c.meta["compare"], "unordered");
        let c = case("t normal ivltests diff=work/t.vcd:gold/t.vcd:2\n");
        assert_eq!(c.meta["compare"], "diff");
        assert_eq!(c.meta["compare_output"], "work/t.vcd");
        assert_eq!(c.meta["compare_gold"], "ivtest/gold/t.vcd");
        assert_eq!(c.meta["compare_skip"], "2");
        let c = case("t normal ivltests\n");
        assert_eq!(c.meta["compare"], "passed");
        // CE・CO・RE と、既知の差で期待をエラーにした normal は照合しない
        for l in [
            "t CE ivltests gold=t.gold\n",
            "t CO ivltests\n",
            "t RE ivltests gold=t.gold\n",
            "undef normal ivltests gold=undef.gold\n",
        ] {
            assert!(!case(l).meta.contains_key("compare"), "{l}");
        }
        // 外を指すゴールド・出力ファイルはケースを除く
        for l in [
            "t normal ivltests gold=../../x\n",
            "t normal ivltests diff=../x:gold/a\n",
            "t normal ivltests diff=/tmp/x:gold/a\n",
            "t normal ivltests diff=work/x:/etc/passwd\n",
        ] {
            let e = ivtest_case("ivtest", Path::new("ivtest"), "x.list", &one(l)).unwrap_err();
            assert!(e.contains("case excluded"), "{l}: {e}");
        }
        // -T の選択は最後のもの
        let c = case("t normal,-Ttyp,-Tmax ivltests\n");
        assert_eq!(c.meta["delays"], "max");
        let c = case("t normal,-Tmin ivltests\n");
        assert_eq!(c.meta["delays"], "min");
        assert!(!case("t normal ivltests\n").meta.contains_key("delays"));
        assert_eq!(
            delay_selection(&["-Tmax".into(), "-Ttyp".into()]),
            Some("typ")
        );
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
        write(co, "ivtest/regress-fsv.list", "# fsv\n");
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

    // M1-T30 K-b: regress-fsv.list を先に読み、vlg の同名の定義を使わない。fsv だけの名前はケースにしない
    #[test]
    fn fsv_definitions_win() {
        let d = tempfile::tempdir().unwrap();
        let co = d.path();
        write(
            co,
            "ivtest/regress-vlg.list",
            "a CE ivltests\nb CE,-g1995 ivltests\nc normal ivltests\n",
        );
        write(
            co,
            "ivtest/regress-fsv.list",
            "# fsv\na normal ivltests gold=a-fsv.gold\nb normal ivltests\nonly_fsv normal ivltests\n",
        );
        for f in ["a", "b", "c", "only_fsv"] {
            write(
                co,
                &format!("ivtest/ivltests/{f}.v"),
                "module m; endmodule\n",
            );
        }
        let disc = discover_ivtest("ivtest", co, Path::new("ivtest")).unwrap();
        assert!(
            disc.errors.is_empty() && disc.warnings.is_empty(),
            "{disc:?}"
        );
        let ids: Vec<&str> = disc.cases.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["ivtest/a", "ivtest/b", "ivtest/c"]);
        let a = &disc.cases[0];
        assert!(!a.expect.should_fail);
        assert_eq!(a.expect.target, Stage::Compare);
        // m-22: 照合は fsv の行のゴールド
        assert_eq!(a.meta["compare_gold"], "ivtest/gold/a-fsv.gold");
        assert_eq!(a.meta["list"], FSV_LIST);
        assert_eq!(a.meta["line"], "2");
        assert_eq!(a.meta["gold"], "gold/a-fsv.gold");
        assert_eq!(a.meta["vlg_type"], "CE");
        // vlg の -g1995 は fsv の定義に置き換わるので Skipped にならない
        let b = &disc.cases[1];
        assert!(skip_reason(b).is_none());
        assert_eq!(b.meta["vlg_type"], "CE,-g1995");
        let c = &disc.cases[2];
        assert_eq!(c.meta["list"], VLG_LIST);
        assert!(!c.meta.contains_key("vlg_type"));
    }

    #[test]
    fn missing_list_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("ivtest")).unwrap();
        let disc = discover_ivtest("ivtest", d.path(), Path::new("ivtest")).unwrap();
        assert!(disc.cases.is_empty());
        // 2 つの一覧のどちらも無い
        assert_eq!(disc.errors.len(), 2, "{:?}", disc.errors);
        assert!(discover_ivtest("ivtest", d.path(), Path::new("nope")).is_err());
        // fsv だけ無いのもエラー (vlg のケースは作る)
        write(d.path(), "ivtest/regress-vlg.list", "a normal ivltests\n");
        write(d.path(), "ivtest/ivltests/a.v", "module a; endmodule\n");
        let disc = discover_ivtest("ivtest", d.path(), Path::new("ivtest")).unwrap();
        assert_eq!(disc.cases.len(), 1);
        assert_eq!(disc.errors.len(), 1);
        assert_eq!(
            disc.errors[0].path,
            PathBuf::from("ivtest/regress-fsv.list")
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_sources_are_not_followed() {
        let d = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "x.v", "module x; endmodule\n");
        write(d.path(), "ivtest/regress-vlg.list", "x normal ivltests\n");
        write(d.path(), "ivtest/regress-fsv.list", "");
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
