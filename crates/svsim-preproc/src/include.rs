//! `` `include`` のファイルの探索 (IEEE 1800-2023 §22.4、plan.md §3.2 R-9)。

use std::path::{Path, PathBuf};

/// `` `include`` のファイル名 `name` の候補を探索順に並べる。
///
/// - 絶対パスはそのまま (候補 1 個)。
/// - `"file"`: (1) カレントディレクトリ `cwd`、(2) include している側のファイルのディレクトリ
///   `includer_dir`、(3) `+incdir+` の指定順。(2) の順位は [要VCS確認 V-36] の暫定。
/// - `<file>`: `+incdir+` だけ (§22.4 の処理系定義の場所。M1 は incdir と同じに扱う)。
///
/// `cwd` が空のパスならプロセスの作業ディレクトリ (相対パスのまま)。同じ候補は 1 回だけ並べる。
pub fn include_candidates(
    name: &str,
    angle: bool,
    cwd: &Path,
    includer_dir: Option<&Path>,
    incdirs: &[PathBuf],
) -> Vec<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() {
        return vec![p.to_path_buf()];
    }
    let mut out: Vec<PathBuf> = Vec::new();
    let mut add = |c: PathBuf| {
        if !out.contains(&c) {
            out.push(c);
        }
    };
    if !angle {
        add(cwd.join(p));
        if let Some(d) = includer_dir {
            add(d.join(p));
        }
    }
    for d in incdirs {
        add(d.join(p));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// §22.4 / R-9: 探索順。
    #[test]
    fn candidate_order_22_4() {
        let incs = vec![PathBuf::from("/i1"), PathBuf::from("/i2")];
        let c = include_candidates(
            "h.vh",
            false,
            Path::new("/cwd"),
            Some(Path::new("/src")),
            &incs,
        );
        assert_eq!(
            c,
            vec![
                PathBuf::from("/cwd/h.vh"),
                PathBuf::from("/src/h.vh"),
                PathBuf::from("/i1/h.vh"),
                PathBuf::from("/i2/h.vh"),
            ]
        );
        let c = include_candidates(
            "h.vh",
            true,
            Path::new("/cwd"),
            Some(Path::new("/src")),
            &incs,
        );
        assert_eq!(
            c,
            vec![PathBuf::from("/i1/h.vh"), PathBuf::from("/i2/h.vh")]
        );
        let c = include_candidates("/abs/h.vh", false, Path::new("/cwd"), None, &incs);
        assert_eq!(c, vec![PathBuf::from("/abs/h.vh")]);
        // 空の cwd はプロセスの作業ディレクトリ (相対パス)。重複は 1 回。
        let c = include_candidates("h.vh", false, Path::new(""), Some(Path::new("")), &[]);
        assert_eq!(c, vec![PathBuf::from("h.vh")]);
    }
}
