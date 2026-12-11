//! 設計集 (`tests/designs/<name>/`) の列挙 (plan.md §9.2)。
//!
//! - 設計は `tests/designs` の直下のディレクトリで、`meta.toml` を持つもの。`meta.toml` の無い
//!   ディレクトリと、`.` で始まる名前は無視する。
//! - 列挙の順は名前のバイト順 (決定的。TC39)。
//! - 1 つの設計の `meta.toml` の誤りで全体を止めないよう、設計ごとに `Result` を返す。

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::meta::{Meta, MetaError};
use crate::normalize::{NormalizedOutput, normalize_output};

/// Icarus の標準出力の期待値のファイル名。
pub const EXPECTED_ICARUS: &str = "expected.icarus.txt";
/// Icarus の VCD の期待値のファイル名。
pub const EXPECTED_VCD_ICARUS: &str = "expected.vcd.icarus";
/// `known_diff` がある設計の sv-sim の期待出力のファイル名。
pub const EXPECTED_SVSIM: &str = "expected.svsim.txt";
/// 設計ごとの設定のファイル名。
pub const META_FILE: &str = "meta.toml";

/// 1 つの設計。
#[derive(Debug, Clone, PartialEq)]
pub struct Design {
    /// 設計名 (ディレクトリ名)。
    pub name: String,
    /// 設計のディレクトリ。
    pub dir: PathBuf,
    /// `meta.toml` の中身。
    pub meta: Meta,
    /// 渡すソースファイル (`dir` からの相対パス。`meta.files` か、直下の `*.v` のバイト順)。
    pub files: Vec<String>,
}

/// 設計の読み込みの誤り。
#[derive(Debug)]
pub enum DesignError {
    /// ファイルの読み書きの誤り。
    Io(PathBuf, std::io::Error),
    /// `meta.toml` の誤り。
    Meta(PathBuf, MetaError),
    /// 内容の誤り (ファイルが無いなど)。
    Invalid(PathBuf, String),
}

impl fmt::Display for DesignError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DesignError::Io(p, e) => write!(f, "{}: {e}", p.display()),
            DesignError::Meta(p, e) => write!(f, "{}: {e}", p.display()),
            DesignError::Invalid(p, m) => write!(f, "{}: {m}", p.display()),
        }
    }
}

impl std::error::Error for DesignError {}

/// 設計集のディレクトリを列挙する。戻り値は (設計名、読み込みの結果) の列で、名前のバイト順。
///
/// ディレクトリそのものが読めない場合だけ `Err`。
#[allow(clippy::type_complexity)]
pub fn discover(root: &Path) -> Result<Vec<(String, Result<Design, DesignError>)>, DesignError> {
    let rd = fs::read_dir(root).map_err(|e| DesignError::Io(root.to_owned(), e))?;
    let mut names = Vec::new();
    for ent in rd {
        let ent = ent.map_err(|e| DesignError::Io(root.to_owned(), e))?;
        let Ok(name) = ent.file_name().into_string() else {
            continue; // UTF-8 でない名前は無視
        };
        if name.starts_with('.') || !ent.path().join(META_FILE).is_file() {
            continue;
        }
        names.push(name);
    }
    names.sort_unstable(); // String の順はバイト順
    Ok(names
        .into_iter()
        .map(|n| {
            let d = load(&root.join(&n));
            (n, d)
        })
        .collect())
}

/// 1 つの設計のディレクトリを読む。
pub fn load(dir: &Path) -> Result<Design, DesignError> {
    let name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| DesignError::Invalid(dir.to_owned(), "bad directory name".into()))?
        .to_owned();
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(DesignError::Invalid(
            dir.to_owned(),
            format!("design name `{name}` must be [A-Za-z0-9_-]+"),
        ));
    }
    let meta_path = dir.join(META_FILE);
    let text = fs::read_to_string(&meta_path).map_err(|e| DesignError::Io(meta_path.clone(), e))?;
    let meta = Meta::parse(&text).map_err(|e| DesignError::Meta(meta_path.clone(), e))?;
    let files = match &meta.files {
        Some(f) => f.clone(),
        None => {
            let mut v = Vec::new();
            let rd = fs::read_dir(dir).map_err(|e| DesignError::Io(dir.to_owned(), e))?;
            for ent in rd {
                let ent = ent.map_err(|e| DesignError::Io(dir.to_owned(), e))?;
                if let Ok(n) = ent.file_name().into_string()
                    && n.ends_with(".v")
                    && ent.path().is_file()
                {
                    v.push(n);
                }
            }
            v.sort_unstable();
            v
        }
    };
    if files.is_empty() {
        return Err(DesignError::Invalid(dir.to_owned(), "no *.v file".into()));
    }
    for f in &files {
        if !dir.join(f).is_file() {
            return Err(DesignError::Invalid(
                dir.to_owned(),
                format!("source file `{f}` does not exist"),
            ));
        }
    }
    if !meta.known_diff.is_empty() && !dir.join(EXPECTED_SVSIM).is_file() {
        return Err(DesignError::Invalid(
            dir.to_owned(),
            format!("known_diff is set but `{EXPECTED_SVSIM}` does not exist"),
        ));
    }
    Ok(Design {
        name,
        dir: dir.to_owned(),
        meta,
        files,
    })
}

/// 設計名の絞り込み。`filter` を `,` と空白で区切り、どれかを部分文字列として含む名前に一致する。
/// 空 (区切った結果が何も無い) なら全部に一致する。
pub fn matches_filter(name: &str, filter: &str) -> bool {
    let mut any = false;
    for tok in filter.split(|c: char| c == ',' || c.is_whitespace()) {
        if tok.is_empty() {
            continue;
        }
        any = true;
        if name.contains(tok) {
            return true;
        }
    }
    !any
}

/// sv-sim の出力を比べる相手。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expected {
    /// Icarus の期待出力 (`expected.icarus.txt`)。
    Icarus(NormalizedOutput),
    /// 既知の差がある設計の sv-sim の期待出力 (`expected.svsim.txt`) と、差の ID・理由。
    KnownDiff {
        /// 期待出力。
        output: NormalizedOutput,
        /// `known_diff` の ID。
        ids: Vec<String>,
        /// 差の理由。
        reason: String,
    },
}

impl Expected {
    /// 正規化した期待出力。
    pub fn output(&self) -> &NormalizedOutput {
        match self {
            Expected::Icarus(o) | Expected::KnownDiff { output: o, .. } => o,
        }
    }
}

impl Design {
    /// sv-sim の出力を比べる相手を読む (plan.md §9.3: `known_diff` があれば `expected.svsim.txt`)。
    /// 期待出力がまだ無い (未作成) 場合は `Ok(None)`。
    pub fn expected(&self) -> Result<Option<Expected>, DesignError> {
        let read = |f: &str| -> Result<Option<NormalizedOutput>, DesignError> {
            let p = self.dir.join(f);
            match fs::read_to_string(&p) {
                Ok(t) => Ok(Some(normalize_output(&t))),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(DesignError::Io(p, e)),
            }
        };
        if self.meta.known_diff.is_empty() {
            return Ok(read(EXPECTED_ICARUS)?.map(Expected::Icarus));
        }
        Ok(read(EXPECTED_SVSIM)?.map(|output| Expected::KnownDiff {
            output,
            ids: self.meta.known_diff.clone(),
            reason: self.meta.known_diff_reason.clone().unwrap_or_default(),
        }))
    }

    /// Icarus の期待出力 (`expected.icarus.txt`) を、`known_diff` の有無に関係なく読む。無ければ `Ok(None)`。
    ///
    /// `known_diff` の設計で、sv-sim の出力が Icarus と一致するようになった (既知の差が要らなくなった)
    /// ことを見つけるのと、`order_dependent` の設計で各実行順の出力を照合するのに使う。
    pub fn icarus_expected(&self) -> Result<Option<NormalizedOutput>, DesignError> {
        let p = self.dir.join(EXPECTED_ICARUS);
        match fs::read_to_string(&p) {
            Ok(t) => Ok(Some(normalize_output(&t))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(DesignError::Io(p, e)),
        }
    }

    /// 期待の VCD (`expected.vcd.icarus`) のパス。`meta.vcd` が無い設計か、ファイルが無ければ `None`。
    pub fn expected_vcd_path(&self) -> Option<PathBuf> {
        self.meta.vcd.as_ref()?;
        let p = self.dir.join(EXPECTED_VCD_ICARUS);
        p.is_file().then_some(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    fn write(p: &Path, s: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }

    /// TC39: 設計集の列挙は名前のバイト順で決定的。meta.toml の無いディレクトリは無視。
    #[test]
    fn discover_in_byte_order() {
        let t = TempDir::new("discover");
        for n in ["b", "a_2", "A", "a-1", "a_10"] {
            write(&t.path().join(n).join("meta.toml"), "top = \"t\"\n");
            write(&t.path().join(n).join("top.v"), "module t; endmodule\n");
        }
        fs::create_dir_all(t.path().join("no_meta")).unwrap();
        write(&t.path().join(".hidden/meta.toml"), "top = \"t\"\n");
        let names: Vec<_> = discover(t.path())
            .unwrap()
            .into_iter()
            .map(|(n, d)| {
                assert!(d.is_ok(), "{n}: {d:?}");
                n
            })
            .collect();
        assert_eq!(names, ["A", "a-1", "a_10", "a_2", "b"]);
    }

    #[test]
    fn default_files_are_sorted_v_files() {
        let t = TempDir::new("files");
        let d = t.path().join("d");
        write(&d.join("meta.toml"), "top = \"t\"\n");
        for f in ["top.v", "fifo.v", "x.vh", "data.hex"] {
            write(&d.join(f), "");
        }
        assert_eq!(load(&d).unwrap().files, ["fifo.v", "top.v"]);
    }

    #[test]
    fn load_errors() {
        let t = TempDir::new("errors");
        let d = t.path().join("d");
        write(&d.join("meta.toml"), "top = \"t\"\nfiles = [\"nope.v\"]\n");
        assert!(matches!(load(&d), Err(DesignError::Invalid(..))));
        write(&d.join("meta.toml"), "top = \"t\"\n");
        assert!(matches!(load(&d), Err(DesignError::Invalid(..))), "no *.v");
        write(&d.join("top.v"), "");
        write(&d.join("meta.toml"), "top = 1\n");
        assert!(matches!(load(&d), Err(DesignError::Meta(..))));
        write(
            &d.join("meta.toml"),
            "top = \"t\"\nknown_diff = [\"V-8\"]\nknown_diff_reason = \"r\"\n",
        );
        assert!(
            matches!(load(&d), Err(DesignError::Invalid(..))),
            "known_diff needs expected.svsim.txt"
        );
        let bad = t.path().join("bad name");
        write(&bad.join("meta.toml"), "top = \"t\"\n");
        write(&bad.join("top.v"), "");
        assert!(load(&bad).is_err());
    }

    /// TC39 known_diff: `known_diff = ["V-8"]` (M1-T26 以降は `PLAN:`・`ICARUS:` の形も) の設計は expected.svsim.txt と比べる (理由付き)。
    #[test]
    fn expected_selection() {
        let t = TempDir::new("expected");
        let d = t.path().join("d");
        write(&d.join("top.v"), "");
        write(&d.join("meta.toml"), "top = \"t\"\n");
        let des = load(&d).unwrap();
        assert_eq!(des.expected().unwrap(), None, "未作成");
        write(
            &d.join(EXPECTED_ICARUS),
            "a\nt.v:3: $finish called at 1 (1s)\n",
        );
        assert_eq!(
            des.expected().unwrap().unwrap().output().lines,
            vec!["a".to_owned()]
        );
        write(&d.join(EXPECTED_SVSIM), "b\n");
        write(
            &d.join("meta.toml"),
            "top = \"t\"\nknown_diff = [\"V-8\"]\nknown_diff_reason = \"Icarus: z\"\n",
        );
        let des = load(&d).unwrap();
        match des.expected().unwrap().unwrap() {
            Expected::KnownDiff {
                output,
                ids,
                reason,
            } => {
                assert_eq!(output.lines, vec!["b".to_owned()]);
                assert_eq!(ids, vec!["V-8".to_owned()]);
                assert_eq!(reason, "Icarus: z");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(des.expected_vcd_path(), None);
        // known_diff があっても Icarus の期待出力は別に読める (M1-T26)
        assert_eq!(
            des.icarus_expected().unwrap().unwrap().lines,
            vec!["a".to_owned()]
        );
    }

    #[test]
    fn filter() {
        assert!(matches_filter("fifo_sync", ""));
        assert!(matches_filter("fifo_sync", "  , "));
        assert!(matches_filter("fifo_sync", "fifo"));
        assert!(matches_filter("fifo_sync", "lfsr, sync"));
        assert!(matches_filter("fifo_sync", "lfsr sync"));
        assert!(!matches_filter("fifo_sync", "lfsr,alu"));
    }
}
