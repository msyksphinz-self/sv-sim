//! プリプロセッサのオプション (plan.md §3.2)。

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use svsim_syntax::keywords::KeywordVersion;

/// ファイルの読み込みのフック (M1-T7-fix、plan.md §8.6)。パスを受け取り、内容か、拒否・失敗の理由を返す。
///
/// コーパスの runner が「チェックアウトの外に出ない」検査を `` `include`` したファイルにも効かせるために使う。
/// 大きさの検査 (4 GiB 以上は誤り) はフックの前にプリプロセッサが行う。
#[derive(Clone)]
pub struct ReadHook(pub Arc<ReadFn>);

/// [`ReadHook`] の関数の型。
pub type ReadFn = dyn Fn(&Path) -> Result<Vec<u8>, String> + Send + Sync;

impl fmt::Debug for ReadHook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReadHook(..)")
    }
}

/// プリプロセッサのオプション。
#[derive(Clone, Debug)]
pub struct PreprocOptions {
    /// `` `include "f"`` の探索の (1) カレントディレクトリ (§22.4、plan.md §3.2 R-9)。
    /// 空のパスはプロセスの作業ディレクトリ (相対パスのまま開く)。
    pub cwd: PathBuf,
    /// `+incdir+` のディレクトリ (指定順に探す。§22.4)。
    pub incdirs: Vec<PathBuf>,
    /// `--trace-includes`: 各 include の候補と選んだファイルを記録する
    /// ([`crate::PreprocessedFile::includes`])。
    pub trace_includes: bool,
    /// `+define+NAME=VAL` (値なしは `None`。本体は空)。コマンドラインの定義は仮想ファイル
    /// `<command line>` に書いて処理する。
    pub defines: Vec<(String, Option<String>)>,
    /// `` `begin_keywords`` が無い場所の既定のキーワード表 (plan.md §3.1、U-3)。コマンドラインの
    /// ファイルのパスで決め、include したファイルはそれを引き継ぐ。
    pub default_keywords: fn(&Path) -> KeywordVersion,
    /// include の入れ子の上限 (既定 200)。超えたら PP0017 (再帰 include の検出)。
    pub max_include_depth: u32,
    /// マクロ展開の入れ子の上限 (既定 1000)。超えたら PP0006 (再帰マクロの検出。R-7)。
    pub max_expansion_depth: u32,
    /// 燃料: 処理するトークン数 (ファイルから読んだトークンと展開で作ったトークンの合計) の上限。
    /// 尽きたら PP0007 を出して打ち切る (コーパスの時間切れの判定、plan.md §8.1)。
    /// 出力トークン数以上を数えるので、出力の無い指数的な展開も止まる。
    pub fuel: u64,
    /// ファイルの読み込みのフック ([`crate::Preprocessor::process_file`] と `` `include``)。
    /// 無ければ `std::fs::read` で読む。
    pub read_hook: Option<ReadHook>,
}

/// 既定のキーワード表 (plan.md §3.1、U-3): 拡張子 `.sv`/`.svh` は 1800-2023、それ以外は 1364-2005。
pub fn default_keywords_for_path(path: &Path) -> KeywordVersion {
    match path.extension().and_then(|e| e.to_str()) {
        Some("sv") | Some("svh") => KeywordVersion::V1800_2023,
        _ => KeywordVersion::V1364_2005,
    }
}

/// `-sverilog` 指定時の既定のキーワード表 (常に 1800-2023)。
pub fn sverilog_keywords(_path: &Path) -> KeywordVersion {
    KeywordVersion::V1800_2023
}

impl Default for PreprocOptions {
    fn default() -> Self {
        PreprocOptions {
            cwd: PathBuf::new(),
            incdirs: Vec::new(),
            trace_includes: false,
            defines: Vec::new(),
            default_keywords: default_keywords_for_path,
            max_include_depth: 200,
            max_expansion_depth: 1000,
            fuel: 1_000_000_000,
            read_hook: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// plan.md §3.1 (U-3) の既定。
    #[test]
    fn default_keywords_by_extension() {
        assert_eq!(
            default_keywords_for_path(Path::new("a/b.sv")),
            KeywordVersion::V1800_2023
        );
        assert_eq!(
            default_keywords_for_path(Path::new("b.svh")),
            KeywordVersion::V1800_2023
        );
        assert_eq!(
            default_keywords_for_path(Path::new("b.v")),
            KeywordVersion::V1364_2005
        );
        assert_eq!(
            default_keywords_for_path(Path::new("noext")),
            KeywordVersion::V1364_2005
        );
        assert_eq!(
            sverilog_keywords(Path::new("b.v")),
            KeywordVersion::V1800_2023
        );
    }
}
