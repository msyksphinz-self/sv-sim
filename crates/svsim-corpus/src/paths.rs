//! 取得したリポジトリの中のパスの検査 (docs/milestones/M1/plan.md §8.6、タスク M1-T21)。
//!
//! 取得したファイル (メタデータの `:files:` 等) とマニフェストのパスは信頼しない入力なので、
//! リポジトリの外を読まないように 2 段階で検査する。
//!
//! 1. **字句の検査** ([`check_rel_path`]): メタデータやマニフェストに書かれた相対パスの文字列を、
//!    **実行している OS に依らず**同じ規則で検査し、正規化する。区切りは `/` だけ。
//!    `\` と `:` は常に拒否する (Windows のドライブ `C:`、UNC `\\srv\share`、`..\x` などを、
//!    Linux 上でも Windows 上でも同じく拒否するため。ファイル名に `\` や `:` を含むものも拒否するが、
//!    sv-tests の固定コミットにそういうパスは無い)。
//! 2. **実体の検査** ([`CheckoutGuard`]): ファイルを開く直前に、シンボリックリンクを解決した
//!    実際の場所がチェックアウトの中にあることを確かめる。runner (driver のファイル読み込みの
//!    フック。M1-T7) が使う。
//!
//! 結合したパスは [`join_normalized`] で正規化する (`.` や空の要素を含めない)。

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::Error;

/// [`check_rel_path`] が拒否した理由。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RelPathError {
    /// 空文字列。
    Empty,
    /// `/` で始まる (絶対パス)。
    Absolute,
    /// `..` の要素がある (途中にあるものも、中に戻るものも一律に拒否する)。
    ParentDir,
    /// `\` を含む (Windows の区切りや UNC パス)。
    Backslash,
    /// `:` を含む (Windows のドライブや代替データストリーム)。
    Colon,
    /// NUL などの制御文字を含む。
    Control,
}

impl RelPathError {
    /// 表示用の説明 (`path ... <説明>` の形で使う)。
    pub fn describe(self) -> &'static str {
        match self {
            RelPathError::Empty => "is empty",
            RelPathError::Absolute => "is absolute",
            RelPathError::ParentDir => "contains `..`",
            RelPathError::Backslash => "contains `\\` (only `/` is a separator)",
            RelPathError::Colon => "contains `:` (drive letters are not allowed)",
            RelPathError::Control => "contains a control character",
        }
    }
}

/// 信頼しない相対パスの文字列を、OS に依らない規則で検査して正規化する。
///
/// - 区切りは `/` だけ。空の要素 (`a//b`、末尾の `/`) と `.` は取り除く。
/// - 空文字列、`/` で始まるもの、`..` の要素を含むもの、`\`・`:`・制御文字を含むものは拒否する。
/// - `.` や `./` のように、取り除くと何も残らないものは空の [`PathBuf`] を返す (基準のディレクトリ自身)。
///
/// 返すパスは [`Component::Normal`] だけからなる。
pub fn check_rel_path(s: &str) -> Result<PathBuf, RelPathError> {
    if s.is_empty() {
        return Err(RelPathError::Empty);
    }
    // 文字の検査を先にする (`C:\x` は `:` の前に `\` で拒否されるが、どちらでも拒否には変わりない)
    if s.contains('\\') {
        return Err(RelPathError::Backslash);
    }
    if s.contains(':') {
        return Err(RelPathError::Colon);
    }
    if s.chars().any(char::is_control) {
        return Err(RelPathError::Control);
    }
    if s.starts_with('/') {
        return Err(RelPathError::Absolute);
    }
    let mut out = PathBuf::new();
    for part in s.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(RelPathError::ParentDir),
            p => out.push(p),
        }
    }
    Ok(out)
}

/// `base` と `rel` を結合し、[`Component::Normal`] 以外の要素 (`.` など) を取り除く。
///
/// どちらも検査済みの相対パス ([`check_rel_path`] の結果やマニフェストの `discover.root`) を渡す。
/// `..`、ルート、プレフィックスの要素は来ない前提だが、来た場合も捨てる (外を指すパスを作らない)。
/// 結果が空になるときは `.` を返す。
pub fn join_normalized(base: &Path, rel: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in base.components().chain(rel.components()) {
        if let Component::Normal(s) = c {
            out.push(s);
        }
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

/// チェックアウトの外にあるファイルを開かないための検査 (シンボリックリンクを解決して確かめる)。
///
/// 作るときにチェックアウトのディレクトリを正規化 ([`fs::canonicalize`]) しておき、
/// [`CheckoutGuard::check`] で、渡されたパスを正規化した結果がその中にあることを確かめる。
/// 字句の検査 ([`check_rel_path`]) だけでは、リポジトリの中のシンボリックリンク
/// (`tests/x.sv -> /etc/passwd` 等) で外に出るのを防げないため (STATUS の持ち越し作業、T13b)。
///
/// 検査と実際に開くまでの間にファイルが差し替えられる競合 (TOCTOU) は防がない。
/// 想定する脅威は「取得したリポジトリの内容」であり、ローカルで並行して書き換える攻撃者ではない。
/// [`CheckoutGuard::open`] は検査した正規化後のパスを開くので、途中のシンボリックリンクを
/// 改めてたどることはない。
#[derive(Clone, Debug)]
pub struct CheckoutGuard {
    /// 正規化したチェックアウトのディレクトリ。
    root: PathBuf,
}

impl CheckoutGuard {
    /// チェックアウトのディレクトリ `checkout_dir` を正規化して作る。
    pub fn new(checkout_dir: &Path) -> Result<CheckoutGuard, Error> {
        let root = fs::canonicalize(checkout_dir).map_err(|e| Error::io(checkout_dir, e))?;
        if !root.is_dir() {
            return Err(Error::Other(format!(
                "{} is not a directory",
                checkout_dir.display()
            )));
        }
        Ok(CheckoutGuard { root })
    }

    /// 正規化したチェックアウトのディレクトリ。
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `path` (絶対パス、またはチェックアウトからの相対パス) のシンボリックリンクと `..` を解決し、
    /// チェックアウトの中 (チェックアウト自身を含む) にあれば、正規化したパスを返す。
    ///
    /// 存在しないパスは [`Error::Io`]、外にあれば [`Error::OutsideCheckout`]。
    pub fn check(&self, path: &Path) -> Result<PathBuf, Error> {
        let joined = self.root.join(path);
        let canon = fs::canonicalize(&joined).map_err(|e| Error::io(&joined, e))?;
        if canon.starts_with(&self.root) {
            Ok(canon)
        } else {
            Err(Error::OutsideCheckout {
                path: path.to_path_buf(),
                resolved: canon,
                checkout: self.root.clone(),
            })
        }
    }

    /// [`CheckoutGuard::check`] で検査してから、通常のファイルとして開く。
    pub fn open(&self, path: &Path) -> Result<fs::File, Error> {
        let canon = self.check(path)?;
        let f = fs::File::open(&canon).map_err(|e| Error::io(&canon, e))?;
        let md = f.metadata().map_err(|e| Error::io(&canon, e))?;
        if !md.is_file() {
            return Err(Error::Other(format!(
                "{} is not a regular file",
                canon.display()
            )));
        }
        Ok(f)
    }

    /// [`CheckoutGuard::open`] で開いて、全体を読む。
    pub fn read(&self, path: &Path) -> Result<Vec<u8>, Error> {
        use std::io::Read;
        let mut f = self.open(path)?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).map_err(|e| Error::io(path, e))?;
        Ok(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(s: &str) -> PathBuf {
        check_rel_path(s).unwrap_or_else(|e| panic!("{s:?}: {e:?}"))
    }

    #[test]
    fn accepts_and_normalizes_relative_paths() {
        assert_eq!(ok("a.sv"), PathBuf::from("a.sv"));
        assert_eq!(ok("sub/x.sv"), PathBuf::from("sub/x.sv"));
        assert_eq!(ok("./sub/./x.sv"), PathBuf::from("sub/x.sv"));
        assert_eq!(ok("sub//x.sv"), PathBuf::from("sub/x.sv"));
        assert_eq!(ok("sub/dir/"), PathBuf::from("sub/dir"));
        assert_eq!(ok("."), PathBuf::new());
        assert_eq!(ok("./"), PathBuf::new());
        // 結果は Normal の要素だけ
        assert!(
            ok("./a/./b/")
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
        );
    }

    #[test]
    fn rejects_unsafe_paths() {
        for (s, want) in [
            ("", RelPathError::Empty),
            ("/etc/passwd", RelPathError::Absolute),
            ("//srv/share", RelPathError::Absolute),
            ("../x.sv", RelPathError::ParentDir),
            ("a/../../b.sv", RelPathError::ParentDir),
            ("a/../b.sv", RelPathError::ParentDir),
            ("a/..", RelPathError::ParentDir),
            ("a\0b", RelPathError::Control),
            ("a\nb", RelPathError::Control),
        ] {
            assert_eq!(check_rel_path(s), Err(want), "{s:?}");
        }
    }

    // Windows 形式のパス 4 例 (+α)。どの OS でも同じく拒否する (plan.md §8.6)。
    #[test]
    fn rejects_windows_style_paths_on_every_os() {
        for (s, want) in [
            // ドライブ付きの絶対パス
            ("C:\\Windows\\x.sv", RelPathError::Backslash),
            // `/` 区切りのドライブ付き絶対パス
            ("C:/Windows/x.sv", RelPathError::Colon),
            // UNC パス
            ("\\\\server\\share\\x.sv", RelPathError::Backslash),
            // `\` 区切りの `..`
            ("..\\x.sv", RelPathError::Backslash),
            // ドライブ相対 (`C:` だけ)
            ("C:x.sv", RelPathError::Colon),
            // 代替データストリーム
            ("x.sv:stream", RelPathError::Colon),
            // 区切りが混在
            ("sub\\..\\..\\x.sv", RelPathError::Backslash),
        ] {
            assert_eq!(check_rel_path(s), Err(want), "{s:?}");
        }
    }

    #[test]
    fn join_normalized_drops_dots() {
        let j = |a: &str, b: &str| join_normalized(Path::new(a), Path::new(b));
        assert_eq!(j("tests", "x.sv"), PathBuf::from("tests/x.sv"));
        assert_eq!(j("./tests/", "./sub/x.sv"), PathBuf::from("tests/sub/x.sv"));
        assert_eq!(j(".", "x.sv"), PathBuf::from("x.sv"));
        assert_eq!(j("tests", ""), PathBuf::from("tests"));
        assert_eq!(j(".", ""), PathBuf::from("."));
        assert_eq!(j("", "."), PathBuf::from("."));
        // `..` は来ない前提だが、来ても外を指すパスを作らない
        assert_eq!(j("tests", "../x"), PathBuf::from("tests/x"));
    }

    fn write(dir: &Path, rel: &str, text: &[u8]) {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    #[test]
    fn guard_accepts_files_inside() {
        let d = tempfile::tempdir().unwrap();
        write(d.path(), "tests/a.sv", b"module a; endmodule\n");
        let g = CheckoutGuard::new(d.path()).unwrap();
        let p = g.check(Path::new("tests/a.sv")).unwrap();
        assert!(p.starts_with(g.root()));
        // 絶対パスでもよい
        let p2 = g.check(&d.path().join("tests/a.sv")).unwrap();
        assert_eq!(p, p2);
        // 中に戻る `..` は (実体の検査では) 受け付ける
        assert_eq!(g.check(Path::new("tests/../tests/a.sv")).unwrap(), p);
        // ディレクトリとチェックアウト自身
        assert!(g.check(Path::new("tests")).is_ok());
        assert!(g.check(Path::new(".")).is_ok());
        assert_eq!(
            g.read(Path::new("tests/a.sv")).unwrap(),
            b"module a; endmodule\n"
        );
        // ディレクトリは開けない (通常のファイルでない)
        assert!(g.open(Path::new("tests")).is_err());
        // 無いファイルは Io
        assert!(matches!(
            g.check(Path::new("tests/none.sv")),
            Err(Error::Io { .. })
        ));
    }

    #[test]
    fn guard_rejects_lexical_escape() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("co")).unwrap();
        write(d.path(), "secret.sv", b"x");
        let g = CheckoutGuard::new(&d.path().join("co")).unwrap();
        assert!(matches!(
            g.check(Path::new("../secret.sv")),
            Err(Error::OutsideCheckout { .. })
        ));
        assert!(matches!(
            g.check(&d.path().join("secret.sv")),
            Err(Error::OutsideCheckout { .. })
        ));
        assert!(g.open(Path::new("../secret.sv")).is_err());
    }

    // チェックアウトの中のシンボリックリンクで外に出るものを拒否する (STATUS の持ち越し、T13b)
    #[cfg(unix)]
    #[test]
    fn guard_rejects_symlinks_leading_outside() {
        use std::os::unix::fs::symlink;
        let co = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "secret.sv", b"secret");
        write(co.path(), "tests/a.sv", b"a");
        // ファイルへのリンク
        symlink(
            outside.path().join("secret.sv"),
            co.path().join("tests/link.sv"),
        )
        .unwrap();
        // ディレクトリへのリンク (途中の要素)
        symlink(outside.path(), co.path().join("tests/dirlink")).unwrap();
        // 相対のリンクで外へ
        symlink("../../", co.path().join("tests/up")).unwrap();
        // 中を指すリンクは受け付ける
        symlink("a.sv", co.path().join("tests/inner.sv")).unwrap();

        let g = CheckoutGuard::new(co.path()).unwrap();
        for p in ["tests/link.sv", "tests/dirlink/secret.sv", "tests/dirlink"] {
            let e = g.check(Path::new(p)).unwrap_err();
            assert!(matches!(e, Error::OutsideCheckout { .. }), "{p}: {e}");
            assert!(e.to_string().contains("outside"), "{e}");
            assert!(g.open(Path::new(p)).is_err(), "{p}");
        }
        // `tests/up` はチェックアウトの親を指す
        assert!(matches!(
            g.check(Path::new("tests/up")),
            Err(Error::OutsideCheckout { .. })
        ));
        assert_eq!(g.read(Path::new("tests/inner.sv")).unwrap(), b"a");

        // チェックアウト自身がシンボリックリンクでもよい (正規化した場所で比べる)
        let links = tempfile::tempdir().unwrap();
        let co_link = links.path().join("co");
        symlink(co.path(), &co_link).unwrap();
        let g2 = CheckoutGuard::new(&co_link).unwrap();
        assert!(g2.check(Path::new("tests/a.sv")).is_ok());
        assert!(g2.check(&co_link.join("tests/a.sv")).is_ok());
        assert!(g2.check(Path::new("tests/link.sv")).is_err());
    }

    #[test]
    fn guard_requires_existing_directory() {
        let d = tempfile::tempdir().unwrap();
        assert!(CheckoutGuard::new(&d.path().join("none")).is_err());
        write(d.path(), "f", b"");
        assert!(CheckoutGuard::new(&d.path().join("f")).is_err());
    }
}
