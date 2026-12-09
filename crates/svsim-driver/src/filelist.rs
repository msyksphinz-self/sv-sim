//! filelist (`-f`/`-F`) の字句 (plan.md §7.1 R-18)。
//!
//! - 区切りは空白と改行。
//! - 注釈: 行注釈 `//`、ブロック注釈 `/* */` (行をまたいでよい)、行頭 (前の空白は可) の `#` から行末まで
//!   ([要VCS確認 V-39] の暫定: `#` で始まる行は行注釈)。`//` と `/*` は**語の先頭**にあるときだけ注釈にする
//!   (語の途中の `//` はパスの一部。`${ROOT}//rtl/a.v` を壊さない。M1-T7-fix m-3、[要VCS確認 V-39] に追記)。
//! - 環境変数 `$VAR`・`${VAR}` を展開する (`VAR` は `[A-Za-z_][A-Za-z0-9_]*`)。未定義はエラー
//!   (`DR0003`、STATUS M1-TP Q-8)。`$` の後が名前でなければ `$` はそのまま。
//! - 引用符は特別扱いしない (空白を含むパスは書けない。暫定)。
//!
//! 語の解釈 (オプション・ファイル名・相対パスの基準) は [`crate::options`] が行う。

/// filelist の 1 語。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Word {
    /// 環境変数を展開した後の綴り。
    pub text: String,
    /// 語の始まりの行 (1 始まり)。
    pub line: u32,
}

/// filelist の字句の誤り。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FilelistError {
    /// 未定義の環境変数 (`DR0003`)。
    UndefinedVar {
        /// 行 (1 始まり)。
        line: u32,
        /// 変数名。
        name: String,
    },
    /// 閉じていない `${` (`DR0004`)。
    UnclosedBrace {
        /// 行 (1 始まり)。
        line: u32,
    },
    /// 閉じていない `/*` (`DR0004`)。
    UnclosedComment {
        /// 注釈の始まりの行 (1 始まり)。
        line: u32,
    },
}

/// filelist のテキストを語に分ける。`env` で環境変数を引く。
///
/// 誤りがあっても残りの語は返す (未定義の変数を含む語は捨てる)。
pub fn split_words(
    text: &[u8],
    env: &dyn Fn(&str) -> Option<String>,
) -> (Vec<Word>, Vec<FilelistError>) {
    let mut words = Vec::new();
    let mut errors = Vec::new();
    let mut i = 0usize;
    let n = text.len();
    let mut line: u32 = 1;
    // 行頭 (改行の後、空白だけを読んだ) か
    let mut at_line_start = true;
    let mut cur: Vec<u8> = Vec::new();
    let mut cur_line = 1u32;

    let flush = |cur: &mut Vec<u8>,
                 cur_line: u32,
                 words: &mut Vec<Word>,
                 errors: &mut Vec<FilelistError>| {
        if cur.is_empty() {
            return;
        }
        let raw = String::from_utf8_lossy(cur).into_owned();
        cur.clear();
        match expand_env(&raw, cur_line, env) {
            Ok(text) => {
                if !text.is_empty() {
                    words.push(Word {
                        text,
                        line: cur_line,
                    })
                }
            }
            Err(e) => errors.push(e),
        }
    };

    while i < n {
        let b = text[i];
        if b == b'\n' {
            flush(&mut cur, cur_line, &mut words, &mut errors);
            line += 1;
            at_line_start = true;
            i += 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            flush(&mut cur, cur_line, &mut words, &mut errors);
            i += 1;
            continue;
        }
        if b == b'#' && at_line_start && cur.is_empty() {
            while i < n && text[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && cur.is_empty() && text.get(i + 1) == Some(&b'/') {
            while i < n && text[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && cur.is_empty() && text.get(i + 1) == Some(&b'*') {
            let start_line = line;
            i += 2;
            let mut closed = false;
            while i < n {
                if text[i] == b'*' && text.get(i + 1) == Some(&b'/') {
                    i += 2;
                    closed = true;
                    break;
                }
                if text[i] == b'\n' {
                    line += 1;
                }
                i += 1;
            }
            if !closed {
                errors.push(FilelistError::UnclosedComment { line: start_line });
            }
            // 注釈は空白と同じ (行頭の状態は変えない)
            continue;
        }
        if cur.is_empty() {
            cur_line = line;
        }
        at_line_start = false;
        cur.push(b);
        i += 1;
    }
    flush(&mut cur, cur_line, &mut words, &mut errors);
    (words, errors)
}

fn is_name_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_name_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// 語の中の `$VAR`・`${VAR}` を展開する。
pub fn expand_env(
    word: &str,
    line: u32,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<String, FilelistError> {
    let b = word.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    let mut lit_start = 0;
    while i < b.len() {
        if b[i] != b'$' {
            i += 1;
            continue;
        }
        let (name, end) = if b.get(i + 1) == Some(&b'{') {
            let Some(close) = word[i + 2..].find('}') else {
                return Err(FilelistError::UnclosedBrace { line });
            };
            (&word[i + 2..i + 2 + close], i + 2 + close + 1)
        } else if b.get(i + 1).is_some_and(|&c| is_name_start(c)) {
            let mut j = i + 2;
            while j < b.len() && is_name_continue(b[j]) {
                j += 1;
            }
            (&word[i + 1..j], j)
        } else {
            i += 1;
            continue;
        };
        out.push_str(&word[lit_start..i]);
        match env(name) {
            Some(v) => out.push_str(&v),
            None => {
                return Err(FilelistError::UndefinedVar {
                    line,
                    name: name.to_string(),
                });
            }
        }
        i = end;
        lit_start = end;
    }
    out.push_str(&word[lit_start..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(name: &str) -> Option<String> {
        match name {
            "HOME_X" => Some("/h".into()),
            "E" => Some("e".into()),
            _ => None,
        }
    }

    fn words(text: &str) -> Vec<(String, u32)> {
        let (w, e) = split_words(text.as_bytes(), &env);
        assert!(e.is_empty(), "{e:?}");
        w.into_iter().map(|w| (w.text, w.line)).collect()
    }

    // R-18: 空白・改行区切り、行注釈、ブロック注釈
    #[test]
    fn comments_and_separators() {
        assert_eq!(
            words("a.v  b.v\n// c.v\n/* d.v\n e.v */ f.v // g.v\n\th.v"),
            vec![
                ("a.v".into(), 1),
                ("b.v".into(), 1),
                ("f.v".into(), 4),
                ("h.v".into(), 5)
            ]
        );
        // m-3: 語の途中の // と /* は注釈ではない (パスの一部)
        assert_eq!(words("a.v//x"), vec![("a.v//x".into(), 1)]);
        assert_eq!(words("a/**/b"), vec![("a/**/b".into(), 1)]);
        assert_eq!(
            words("${E}//rtl/a.v // c\n/x/*.v /*c*/y.v"),
            vec![
                ("e//rtl/a.v".into(), 1),
                ("/x/*.v".into(), 2),
                ("y.v".into(), 2)
            ]
        );
    }

    // V-39 の暫定: 行頭の # は行注釈。語の途中・行の途中の # は普通の文字
    #[test]
    fn hash_line_comment() {
        assert_eq!(
            words("# x.v\n  # y.v\nz.v # w.v\na#b"),
            vec![
                ("z.v".into(), 3),
                ("#".into(), 3),
                ("w.v".into(), 3),
                ("a#b".into(), 4)
            ]
        );
    }

    // R-18: $VAR と ${VAR}
    #[test]
    fn env_expansion() {
        assert_eq!(
            words("$HOME_X/a.v ${HOME_X}/b.v x${E}y $E.v $ a$1 ${E}${E}"),
            vec![
                ("/h/a.v".into(), 1),
                ("/h/b.v".into(), 1),
                ("xey".into(), 1),
                ("e.v".into(), 1),
                ("$".into(), 1),
                ("a$1".into(), 1),
                ("ee".into(), 1)
            ]
        );
    }

    // Q-8: 未定義の変数はエラー。その語は捨てて続ける
    #[test]
    fn undefined_and_malformed() {
        let (w, e) = split_words(b"a.v\n$NOPE/b.v ${NOPE2} c.v ${E\n/* open", &env);
        assert_eq!(
            w.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(),
            ["a.v", "c.v"]
        );
        assert_eq!(
            e,
            vec![
                FilelistError::UndefinedVar {
                    line: 2,
                    name: "NOPE".into()
                },
                FilelistError::UndefinedVar {
                    line: 2,
                    name: "NOPE2".into()
                },
                FilelistError::UnclosedBrace { line: 2 },
                FilelistError::UnclosedComment { line: 3 },
            ]
        );
    }

    #[test]
    fn crlf_is_whitespace() {
        assert_eq!(
            words("a.v\r\nb.v\r\n"),
            vec![("a.v".into(), 1), ("b.v".into(), 2)]
        );
    }
}
