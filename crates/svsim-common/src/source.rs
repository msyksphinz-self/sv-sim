//! ソースマップ: ファイル ID、span、行・列の計算 (plan.md §4.1、タスク M0-T10)。
//!
//! # 方針
//! - ソーステキストは**バイト列**で持つ。SystemVerilog のソースが UTF-8 とは限らず、
//!   字句解析もバイト単位で行うため。表示するときだけ損失のある変換をする。
//! - 1 ファイルの上限は 4 GiB (`u32` のオフセット)。[`Span`] は 12 バイト。
//! - 行の区切りは LF (`\n`) だけ。CRLF の `\r` は行のテキストから取り除く
//!   ([`SourceMap::line_text`])。単独の CR は行の区切りとして扱わない。
//!   (IEEE 1800-2023 §5.3 は改行を空白の一種として扱うだけで、行の区切りの
//!   バイト列を規定しない。ここでの規則は表示用の約束である。)
//! - 行・列はどちらも 1 始まり。列は行頭からの UTF-8 の文字数 + 1。
//!   不正な UTF-8 のバイトは 1 バイトを 1 文字として数える。
//! - `` `line`` 指令 (IEEE 1800-2023 §22.12) による行番号とファイル名の付け替えは
//!   [`SourceMap::add_line_directive`] で登録し、[`SourceMap::presented_location`] で引く。
//!   [`SourceMap::line_col`] は付け替えの影響を受けない (物理的な位置)。
//! - 仮想ファイル ([`FileOrigin::Virtual`]、[`FileOrigin::MacroExpansion`]) には
//!   [`SourceMap::append_text`] で追記できる。マクロの連結・文字列化の結果を、最上位の展開
//!   1 回につき 1 つの仮想ファイルにまとめるため (M1 plan.md §3.2、R-16)。
//!
//! # `FileId` の番号
//! `u32::MAX` は予約 ([`crate::index::RESERVED_INDEX`]、ID 型と同じ方針)。

use crate::index::RESERVED_INDEX;
use std::fmt;
use std::path::PathBuf;

/// [`SourceMap`] に登録したファイルの ID。登録順に 0, 1, 2, … が振られる。
/// 番号 `u32::MAX` は予約で、[`SourceMap::add_file`] は作らない。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct FileId(u32);

impl FileId {
    /// ファイル表の添字 (0 始まり)。
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// バイトオフセットの半開区間 `[lo, hi)`。
///
/// 順序 (`Ord`) は (ファイル ID、開始位置、終了位置) の辞書式。
/// 診断を決定的な順序に並べるのに使う (plan.md §4.2)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Span {
    /// ファイル。
    pub file: FileId,
    /// 開始バイトオフセット (含む)。
    pub lo: u32,
    /// 終了バイトオフセット (含まない)。
    pub hi: u32,
}

impl Span {
    /// `[lo, hi)` の span を作る。`lo <= hi` であること (デバッグビルドで検査する)。
    pub fn new(file: FileId, lo: u32, hi: u32) -> Self {
        debug_assert!(lo <= hi, "Span::new: lo ({lo}) > hi ({hi})");
        Span { file, lo, hi }
    }

    /// バイト長。
    pub fn len(self) -> u32 {
        self.hi.saturating_sub(self.lo)
    }

    /// 長さ 0 の span (位置だけを指す) なら `true`。
    pub fn is_empty(self) -> bool {
        self.hi <= self.lo
    }
}

/// ファイルの出どころ。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum FileOrigin {
    /// ディスク上のファイル。
    Disk(PathBuf),
    /// 仮想ファイル (コマンドラインの define など)。
    Virtual {
        /// 表示に使う名前。
        name: String,
    },
    /// `` `include `` で取り込んだファイル (IEEE 1800-2023 §22.4)。
    ///
    /// - 同じファイルを複数回 include すれば、そのたびに別の [`FileId`] として登録する
    ///   (include の位置ごとに、マクロや条件の状態が違いうるため)。
    /// - include の連鎖 (A が B を、B が C を include) は `from` でたどる: C の `from.file` は B、
    ///   B の `from.file` は A。最初のファイル (コマンドラインのファイル) は [`FileOrigin::Disk`] で、
    ///   そこで連鎖が終わる。`from.file` は常に自分より前に登録したファイルなので、連鎖は必ず終わる。
    /// - `path` は探索 (カレントディレクトリ、include する側のディレクトリ、`+incdir+`。
    ///   M1 plan.md §3.2) で選んだファイルのパス。表示名 ([`SourceFile::display_name`]) に使う。
    /// - include 指令自体がマクロ展開の中にあるとき (`` `include `FOO``)、`from` は綴りの位置
    ///   (展開の仮想ファイルの中) になりうる。
    ///
    /// M0 からの持ち越し (「設計の見直し」) は、この形のままで足りると判断した (M1 plan.md §8.6)。
    Include {
        /// 取り込んだファイルのパス。
        path: PathBuf,
        /// `` `include `` 指令の位置 (include する側のファイルの中)。
        from: Span,
    },
    /// マクロ展開で新しくできた綴り (トークンの連結 ``` `` ``` と文字列化 `` `" ``) を置く仮想ファイル
    /// (IEEE 1800-2023 §22.5.1)。
    ///
    /// 最上位の展開 1 回につき 1 つ作り、その展開の中の結果は [`SourceMap::append_text`] /
    /// [`SourceMap::append_line`] で同じファイルに追記する (M1 plan.md §3.2、R-16)。
    MacroExpansion {
        /// マクロを使った位置。
        call_site: Span,
        /// マクロを定義した位置。
        def_site: Span,
    },
}

/// 1 行・1 列から数える位置。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct LineCol {
    /// 行番号 (1 始まり)。
    pub line: u32,
    /// 列番号 (1 始まり、UTF-8 の文字単位。不正なバイトは 1 バイト = 1 文字)。
    pub col: u32,
}

/// `` `line`` 指令 (IEEE 1800-2023 §22.12) による付け替え 1 件。
///
/// 物理行 `from_line` 以降 (次の付け替えまで) の行を、ファイル `file_name` の行
/// `line + (物理行 - from_line)` として表示する。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct LineDirective {
    /// 付け替えが効き始める物理行 (1 始まり)。指令のある行の次の行。
    pub from_line: u32,
    /// 物理行 `from_line` に付ける行番号。
    pub line: u32,
    /// 付け替え後のファイル名。
    pub file_name: String,
    /// 指令の level (0: 無し、1: include したファイルに入った、2: include したファイルから出た)。
    /// 位置の表示には使わない。
    pub level: u8,
}

/// `` `line`` を反映した位置 ([`SourceMap::presented_location`])。
///
/// `Display` は `name:line:col`。付け替えがあれば、その後ろに物理的な位置を括弧で付ける
/// (`a.v:10:3 (gen.sv:5:3)`)。診断の表示のソース行と行番号は物理的なものなので、その対応を示すため。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct PresentedLoc {
    /// 表示するファイル名 (付け替えがあればその名前)。
    pub file_name: String,
    /// 表示する行・列 (列は付け替えない)。
    pub pos: LineCol,
    /// 付け替えがあれば、物理的なファイル名と位置。
    pub physical: Option<(String, LineCol)>,
}

impl fmt::Display for PresentedLoc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.file_name, self.pos.line, self.pos.col)?;
        if let Some((name, lc)) = &self.physical {
            write!(f, " ({}:{}:{})", name, lc.line, lc.col)?;
        }
        Ok(())
    }
}

/// 登録済みのソースファイル。
#[derive(Clone, Debug)]
pub struct SourceFile {
    origin: FileOrigin,
    text: Vec<u8>,
    /// 各行の先頭のバイトオフセット。常に 1 個以上あり、先頭は 0。
    line_starts: Vec<u32>,
    /// `` `line`` の付け替え。`from_line` の昇順で重複なし。
    line_directives: Vec<LineDirective>,
}

impl SourceFile {
    fn new(origin: FileOrigin, text: Vec<u8>) -> Self {
        assert!(
            u32::try_from(text.len()).is_ok(),
            "source file larger than 4 GiB is not supported (plan.md §4.1)"
        );
        let mut f = SourceFile {
            origin,
            text: Vec::new(),
            line_starts: vec![0u32],
            line_directives: Vec::new(),
        };
        f.push_text(&text);
        f
    }

    /// 末尾に `text` を足し、行の表を伸ばす。足した範囲 `[lo, hi)` を返す。
    fn push_text(&mut self, text: &[u8]) -> (u32, u32) {
        let lo = self.text.len();
        assert!(
            u32::try_from(lo + text.len()).is_ok(),
            "source file larger than 4 GiB is not supported (plan.md §4.1)"
        );
        self.text.extend_from_slice(text);
        self.line_starts.extend(
            text.iter()
                .enumerate()
                .filter(|&(_, &b)| b == b'\n')
                .map(|(i, _)| (lo + i + 1) as u32),
        );
        (lo as u32, self.text.len() as u32)
    }

    /// `` `line`` の付け替え (`from_line` の昇順)。
    pub fn line_directives(&self) -> &[LineDirective] {
        &self.line_directives
    }

    /// 物理行 `line` に効いている `` `line`` の付け替え。無ければ `None`。
    fn directive_for(&self, line: u32) -> Option<&LineDirective> {
        let k = self
            .line_directives
            .partition_point(|d| d.from_line <= line);
        k.checked_sub(1).map(|k| &self.line_directives[k])
    }

    /// `offset` の `` `line`` を反映した (表示名、行・列)。列は付け替えない。
    /// 付け替えが無ければ [`SourceFile::display_name`] と [`SourceFile::line_col`] と同じ。
    pub fn presented_line_col(&self, offset: u32) -> (String, LineCol) {
        let lc = self.line_col(offset);
        match self.directive_for(lc.line) {
            Some(d) => (
                d.file_name.clone(),
                LineCol {
                    line: d.line.saturating_add(lc.line - d.from_line),
                    col: lc.col,
                },
            ),
            None => (self.display_name(), lc),
        }
    }

    /// ファイルの出どころ。
    pub fn origin(&self) -> &FileOrigin {
        &self.origin
    }

    /// ファイルの内容 (バイト列)。
    pub fn text(&self) -> &[u8] {
        &self.text
    }

    /// バイト長。
    pub fn len(&self) -> u32 {
        self.text.len() as u32
    }

    /// 空のファイルなら `true`。
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// 行数。空のファイルは 1 行 (空の行) と数える。最後が改行で終わるファイルは、
    /// その後ろに空の行が 1 つあるものとして数える。
    pub fn line_count(&self) -> u32 {
        self.line_starts.len() as u32
    }

    /// 表示に使う名前。ディスク上のファイルと `` `include `` はパス、
    /// 仮想ファイルはその名前、マクロ展開は `<macro expansion>`。
    pub fn display_name(&self) -> String {
        match &self.origin {
            FileOrigin::Disk(p) => p.display().to_string(),
            FileOrigin::Include { path, .. } => path.display().to_string(),
            FileOrigin::Virtual { name } => name.clone(),
            FileOrigin::MacroExpansion { .. } => "<macro expansion>".to_string(),
        }
    }

    /// `offset` の行・列。`offset` がファイル長を超えるときはファイル末尾として扱う。
    ///
    /// `offset` が複数バイトの文字の途中を指すときは、その文字の途中までのバイトを
    /// 不正なバイトとして 1 バイトずつ数える。
    pub fn line_col(&self, offset: u32) -> LineCol {
        let offset = offset.min(self.len());
        // line_starts[0] == 0 なので、partition_point は 1 以上。
        let idx = self.line_starts.partition_point(|&s| s <= offset) - 1;
        let start = self.line_starts[idx] as usize;
        let col = count_chars(&self.text[start..offset as usize]) + 1;
        LineCol {
            line: idx as u32 + 1,
            col,
        }
    }

    /// `line` 行目 (1 始まり) のテキスト。行末の `\n` と、その直前の `\r` は含まない。
    ///
    /// # Panics
    /// `line` が 0 か、[`SourceFile::line_count`] を超えるとき。
    pub fn line_text(&self, line: u32) -> &[u8] {
        assert!(
            line >= 1 && line <= self.line_count(),
            "line_text: line {line} out of range (1..={})",
            self.line_count()
        );
        let idx = (line - 1) as usize;
        let start = self.line_starts[idx] as usize;
        let mut end = match self.line_starts.get(idx + 1) {
            Some(&next) => next as usize - 1, // `\n` の位置
            None => self.text.len(),
        };
        if end > start && self.text[end - 1] == b'\r' && end < self.text.len() {
            // CRLF の `\r` を除く。最終行 (改行なし) の末尾の単独の `\r` は残す。
            end -= 1;
        }
        &self.text[start..end]
    }

    /// `line` 行目 (1 始まり) の先頭のバイトオフセット。
    ///
    /// # Panics
    /// `line` が 0 か、[`SourceFile::line_count`] を超えるとき。
    pub fn line_start(&self, line: u32) -> u32 {
        assert!(
            line >= 1 && line <= self.line_count(),
            "line_start: line {line} out of range (1..={})",
            self.line_count()
        );
        self.line_starts[(line - 1) as usize]
    }
}

/// UTF-8 の文字数を数える。不正なバイトは 1 バイトを 1 文字とする。
fn count_chars(bytes: &[u8]) -> u32 {
    bytes
        .utf8_chunks()
        .map(|c| c.valid().chars().count() + c.invalid().len())
        .sum::<usize>() as u32
}

/// `len` 個登録済みのときに次に振るファイル番号。`u32::MAX` (予約) 以上になるなら panic。
fn next_file_number(len: usize) -> u32 {
    match u32::try_from(len) {
        Ok(n) if n != RESERVED_INDEX => n,
        _ => panic!("too many source files (u32::MAX is reserved)"),
    }
}

/// 全ソースファイルの表。
#[derive(Clone, Debug, Default)]
pub struct SourceMap {
    files: Vec<SourceFile>,
}

impl SourceMap {
    /// 空のソースマップ。
    pub fn new() -> Self {
        Self::default()
    }

    /// ファイルを登録して ID を返す。
    ///
    /// # Panics
    /// `text` が 4 GiB 以上のとき、またはファイル数が `u32::MAX` 個を超えるとき
    /// (`u32::MAX` は予約)。
    pub fn add_file(&mut self, origin: FileOrigin, text: Vec<u8>) -> FileId {
        let id = FileId(next_file_number(self.files.len()));
        self.files.push(SourceFile::new(origin, text));
        id
    }

    /// 仮想ファイルの末尾に `text` を追記し、追記した範囲の [`Span`] を返す。行の表も伸ばす。
    ///
    /// マクロの連結・文字列化の結果を、最上位の展開 1 回につき 1 つの仮想ファイルにまとめるための
    /// API (M1 plan.md §3.2、R-16)。既存の [`Span`] と [`LineCol`] は追記の後も変わらない
    /// (追記は末尾にだけ行う)。区切りは入れないので、前の内容が改行で終わっていなければ、
    /// 追記した内容は前の行の続きになる。1 件ずつ別の行にするには [`SourceMap::append_line`] を使う。
    ///
    /// # Panics
    /// `file` が [`FileOrigin::Virtual`] でも [`FileOrigin::MacroExpansion`] でもないとき
    /// (ディスク上のファイルの内容は元のバイト列と一致させる必要があるため)、
    /// または追記で 4 GiB 以上になるとき。
    pub fn append_text(&mut self, file: FileId, text: &[u8]) -> Span {
        let f = &mut self.files[file.index()];
        assert!(
            matches!(
                f.origin,
                FileOrigin::Virtual { .. } | FileOrigin::MacroExpansion { .. }
            ),
            "SourceMap::append_text: file {} is not a virtual file",
            file.index()
        );
        let (lo, hi) = f.push_text(text);
        Span::new(file, lo, hi)
    }

    /// [`SourceMap::append_text`] で `text` を追記し、続けて `\n` を 1 つ追記する。
    /// 返す [`Span`] は `text` の範囲 (`\n` を含まない)。
    ///
    /// 前の内容が改行で終わっていなければ、先に `\n` を足して新しい行から始める。
    /// こうすると、追記した 1 件が診断の表示で 1 行に収まる (`text` が改行を含まない場合)。
    ///
    /// # Panics
    /// [`SourceMap::append_text`] と同じ。
    pub fn append_line(&mut self, file: FileId, text: &[u8]) -> Span {
        let needs_break = {
            let t = self.file(file).text();
            !t.is_empty() && t.last() != Some(&b'\n')
        };
        if needs_break {
            self.append_text(file, b"\n");
        }
        let span = self.append_text(file, text);
        self.append_text(file, b"\n");
        span
    }

    /// `` `line`` 指令 (IEEE 1800-2023 §22.12) の付け替えを登録する。
    ///
    /// `directive` は指令の位置。指令の最後のバイトを含む行の**次の行**が、ファイル `file_name` の
    /// 行 `line` として表示される (§22.12: 指定した行番号は次の行の番号)。それ以降の行は 1 ずつ増え、
    /// 次の付け替えまで続く。同じ行に 2 回登録したら後のものが勝つ。順不同に登録してもよい。
    /// 引数の検査 (行番号が正の整数、level が 0〜2) は呼び出し側 (プリプロセッサ) が行う。
    ///
    /// # Panics
    /// `directive.file` がこのソースマップのものでないとき。
    pub fn add_line_directive(
        &mut self,
        directive: Span,
        line: u32,
        file_name: impl Into<String>,
        level: u8,
    ) {
        let f = &mut self.files[directive.file.index()];
        let last = if directive.hi > directive.lo {
            directive.hi - 1
        } else {
            directive.lo
        };
        let d = LineDirective {
            from_line: f.line_col(last).line + 1,
            line,
            file_name: file_name.into(),
            level,
        };
        let k = f
            .line_directives
            .partition_point(|x| x.from_line < d.from_line);
        match f.line_directives.get_mut(k) {
            Some(x) if x.from_line == d.from_line => *x = d,
            _ => f.line_directives.insert(k, d),
        }
    }

    /// `file` の `offset` の、`` `line`` を反映した位置 (表示用)。詳細は [`PresentedLoc`]。
    pub fn presented_location(&self, file: FileId, offset: u32) -> PresentedLoc {
        let f = self.file(file);
        let (file_name, pos) = f.presented_line_col(offset);
        let physical = if f.line_directives.is_empty() {
            None
        } else {
            let lc = f.line_col(offset);
            let name = f.display_name();
            if name == file_name && lc == pos {
                None
            } else {
                Some((name, lc))
            }
        };
        PresentedLoc {
            file_name,
            pos,
            physical,
        }
    }

    /// 登録済みのファイル数。
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// ファイルが 1 つも無ければ `true`。
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// ファイルを取り出す。
    ///
    /// # Panics
    /// `id` がこのソースマップのものでないとき。
    pub fn file(&self, id: FileId) -> &SourceFile {
        &self.files[id.index()]
    }

    /// `file` の `offset` の行・列 (1 始まり)。詳細は [`SourceFile::line_col`]。
    pub fn line_col(&self, file: FileId, offset: u32) -> LineCol {
        self.file(file).line_col(offset)
    }

    /// `file` の `line` 行目 (1 始まり) のテキスト。詳細は [`SourceFile::line_text`]。
    pub fn line_text(&self, file: FileId, line: u32) -> &[u8] {
        self.file(file).line_text(line)
    }

    /// `span` が指すバイト列。
    ///
    /// # Panics
    /// `span` がファイルの範囲外か、`lo > hi` のとき。
    pub fn snippet(&self, span: Span) -> &[u8] {
        &self.file(span.file).text[span.lo as usize..span.hi as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map_with(text: &[u8]) -> (SourceMap, FileId) {
        let mut sm = SourceMap::new();
        let id = sm.add_file(
            FileOrigin::Virtual {
                name: "t.sv".into(),
            },
            text.to_vec(),
        );
        (sm, id)
    }

    fn lc(line: u32, col: u32) -> LineCol {
        LineCol { line, col }
    }

    #[test]
    fn span_is_12_bytes() {
        assert_eq!(std::mem::size_of::<Span>(), 12);
    }

    #[test]
    fn file_ids_are_sequential() {
        let mut sm = SourceMap::new();
        assert!(sm.is_empty());
        let a = sm.add_file(FileOrigin::Disk("a.sv".into()), b"a".to_vec());
        let b = sm.add_file(FileOrigin::Disk("b.sv".into()), b"b".to_vec());
        assert_eq!(a.index(), 0);
        assert_eq!(b.index(), 1);
        assert!(a < b);
        assert_eq!(sm.len(), 2);
        assert_eq!(sm.file(b).text(), b"b");
        assert_eq!(sm.file(a).display_name(), "a.sv");
    }

    #[test]
    fn lf_lines() {
        let (sm, f) = map_with(b"ab\ncd\n");
        assert_eq!(sm.file(f).line_count(), 3);
        assert_eq!(sm.line_col(f, 0), lc(1, 1));
        assert_eq!(sm.line_col(f, 1), lc(1, 2));
        assert_eq!(sm.line_col(f, 2), lc(1, 3)); // `\n` 自身は前の行
        assert_eq!(sm.line_col(f, 3), lc(2, 1));
        assert_eq!(sm.line_col(f, 5), lc(2, 3));
        assert_eq!(sm.line_col(f, 6), lc(3, 1)); // EOF (改行の後ろの空行)
        assert_eq!(sm.line_text(f, 1), b"ab");
        assert_eq!(sm.line_text(f, 2), b"cd");
        assert_eq!(sm.line_text(f, 3), b"");
    }

    #[test]
    fn crlf_lines() {
        let (sm, f) = map_with(b"ab\r\ncd\r\nef");
        assert_eq!(sm.file(f).line_count(), 3);
        assert_eq!(sm.line_col(f, 4), lc(2, 1));
        assert_eq!(sm.line_col(f, 9), lc(3, 2));
        assert_eq!(sm.line_text(f, 1), b"ab");
        assert_eq!(sm.line_text(f, 2), b"cd");
        assert_eq!(sm.line_text(f, 3), b"ef");
        assert_eq!(sm.file(f).line_start(3), 8);
    }

    #[test]
    fn lone_cr_is_not_a_line_break() {
        let (sm, f) = map_with(b"a\rb\nc\r");
        assert_eq!(sm.file(f).line_count(), 2);
        assert_eq!(sm.line_col(f, 2), lc(1, 3));
        assert_eq!(sm.line_text(f, 1), b"a\rb");
        // 最終行の末尾の単独の CR は CRLF ではないので残す。
        assert_eq!(sm.line_text(f, 2), b"c\r");
    }

    #[test]
    fn no_trailing_newline() {
        let (sm, f) = map_with(b"line1\nlast");
        assert_eq!(sm.file(f).line_count(), 2);
        assert_eq!(sm.line_col(f, 10), lc(2, 5)); // EOF
        assert_eq!(sm.line_text(f, 2), b"last");
    }

    #[test]
    fn empty_file() {
        let (sm, f) = map_with(b"");
        assert!(sm.file(f).is_empty());
        assert_eq!(sm.file(f).line_count(), 1);
        assert_eq!(sm.line_col(f, 0), lc(1, 1));
        assert_eq!(sm.line_text(f, 1), b"");
        // 範囲外のオフセットは末尾として扱う。
        assert_eq!(sm.line_col(f, 100), lc(1, 1));
    }

    #[test]
    fn utf8_columns_count_chars() {
        // "é" は 2 バイト、"日" は 3 バイト。
        let text = "aé日b".as_bytes();
        let (sm, f) = map_with(text);
        assert_eq!(sm.line_col(f, 1), lc(1, 2));
        assert_eq!(sm.line_col(f, 3), lc(1, 3));
        assert_eq!(sm.line_col(f, 6), lc(1, 4));
        assert_eq!(sm.line_col(f, 7), lc(1, 5));
        // 文字の途中を指すと、途中までのバイトを 1 バイト 1 文字で数える。
        assert_eq!(sm.line_col(f, 2), lc(1, 3));
    }

    #[test]
    fn invalid_utf8_counts_bytes() {
        let (sm, f) = map_with(b"a\xff\xfeb\n\xc3x");
        assert_eq!(sm.line_col(f, 3), lc(1, 4));
        assert_eq!(sm.line_col(f, 4), lc(1, 5));
        assert_eq!(sm.line_col(f, 6), lc(2, 2)); // 不完全な \xc3 は 1 文字
        assert_eq!(sm.line_col(f, 7), lc(2, 3));
        assert_eq!(sm.line_text(f, 1), b"a\xff\xfeb");
    }

    #[test]
    fn snippet_and_span() {
        let (sm, f) = map_with(b"module m;\nendmodule\n");
        let s = Span::new(f, 7, 8);
        assert_eq!(sm.snippet(s), b"m");
        assert_eq!(s.len(), 1);
        assert!(!s.is_empty());
        assert!(Span::new(f, 3, 3).is_empty());
        assert_eq!(sm.snippet(Span::new(f, 10, 19)), b"endmodule");
    }

    #[test]
    fn span_order_is_file_lo_hi() {
        let mut sm = SourceMap::new();
        let a = sm.add_file(FileOrigin::Disk("a".into()), vec![0; 10]);
        let b = sm.add_file(FileOrigin::Disk("b".into()), vec![0; 10]);
        let mut v = vec![
            Span::new(b, 0, 1),
            Span::new(a, 3, 5),
            Span::new(a, 3, 4),
            Span::new(a, 1, 9),
        ];
        v.sort();
        assert_eq!(
            v,
            vec![
                Span::new(a, 1, 9),
                Span::new(a, 3, 4),
                Span::new(a, 3, 5),
                Span::new(b, 0, 1),
            ]
        );
    }

    #[test]
    fn display_names() {
        let mut sm = SourceMap::new();
        let d = sm.add_file(FileOrigin::Disk("dir/x.sv".into()), vec![]);
        let i = sm.add_file(
            FileOrigin::Include {
                path: "inc.svh".into(),
                from: Span::new(d, 0, 0),
            },
            vec![],
        );
        let m = sm.add_file(
            FileOrigin::MacroExpansion {
                call_site: Span::new(d, 0, 0),
                def_site: Span::new(d, 0, 0),
            },
            vec![],
        );
        assert_eq!(sm.file(d).display_name(), "dir/x.sv");
        assert_eq!(sm.file(i).display_name(), "inc.svh");
        assert_eq!(sm.file(m).display_name(), "<macro expansion>");
    }

    fn expansion_file(sm: &mut SourceMap, call: FileId) -> FileId {
        sm.add_file(
            FileOrigin::MacroExpansion {
                call_site: Span::new(call, 0, 1),
                def_site: Span::new(call, 0, 1),
            },
            Vec::new(),
        )
    }

    /// R-16: 1 つの仮想ファイルに追記を重ね、行の表が伸びる。前に返した span は変わらない。
    #[test]
    fn append_extends_line_table() {
        let (mut sm, d) = map_with(b"`define CAT(a,b) a``b\n");
        let v = expansion_file(&mut sm, d);
        assert_eq!(sm.file(v).line_count(), 1);
        let s1 = sm.append_line(v, b"foo_bar");
        let s2 = sm.append_line(v, b"\"str\"");
        assert_eq!((s1.lo, s1.hi), (0, 7));
        assert_eq!((s2.lo, s2.hi), (8, 13));
        assert_eq!(sm.snippet(s1), b"foo_bar");
        assert_eq!(sm.snippet(s2), b"\"str\"");
        assert_eq!(sm.file(v).line_count(), 3); // 末尾の改行の後ろの空行を含む
        assert_eq!(sm.line_col(v, s2.lo), lc(2, 1));
        assert_eq!(sm.line_text(v, 1), b"foo_bar");
        assert_eq!(sm.line_text(v, 2), b"\"str\"");
        // 生の追記は区切りを入れない
        let s3 = sm.append_text(v, b"ab");
        let s4 = sm.append_text(v, b"c\nd");
        assert_eq!((s3.lo, s4.lo, s4.hi), (14, 16, 19));
        assert_eq!(sm.line_text(v, 3), b"abc");
        assert_eq!(sm.line_text(v, 4), b"d");
        assert_eq!(sm.file(v).line_start(4), 18);
        // 改行で終わっていない内容への append_line は、新しい行から始める
        let s5 = sm.append_line(v, b"x");
        assert_eq!(sm.line_col(v, s5.lo), lc(5, 1));
        assert_eq!(sm.line_text(v, 4), b"d");
        // 追記の後でも前の span と位置は同じ
        assert_eq!(sm.snippet(s1), b"foo_bar");
        assert_eq!(sm.line_col(v, s1.hi), lc(1, 8));
        // 追記の結果は、最初から全部を渡して作ったファイルと同じ行の表を持つ
        let whole = sm.file(v).text().to_vec();
        let (sm2, w) = map_with(&whole);
        for off in 0..=whole.len() as u32 {
            assert_eq!(sm.line_col(v, off), sm2.line_col(w, off), "offset {off}");
        }
        // 仮想ファイル (Virtual) にも追記できる
        let (mut sm3, f) = map_with(b"");
        assert_eq!(sm3.append_line(f, b"`define X 1"), Span::new(f, 0, 11));
    }

    #[test]
    #[should_panic(expected = "not a virtual file")]
    fn append_to_disk_file_panics() {
        let mut sm = SourceMap::new();
        let d = sm.add_file(FileOrigin::Disk("a.sv".into()), b"x".to_vec());
        sm.append_text(d, b"y");
    }

    /// §22.12: `` `line`` の行番号は次の行の番号。後続の行は 1 ずつ増える。列は変えない。
    #[test]
    fn line_directive_22_12() {
        // 1: module m;
        // 2: `line 100 "orig.v" 0
        // 3:   wire w;
        // 4:   wire v;
        // 5: `line 7 "other.v" 1
        // 6: endmodule
        let text = b"module m;\n`line 100 \"orig.v\" 0\n  wire w;\n  wire v;\n`line 7 \"other.v\" 1\nendmodule\n";
        let (mut sm, f) = map_with(text);
        let l2 = sm.file(f).line_start(2);
        let l5 = sm.file(f).line_start(5);
        // 指令の span は改行を含まない
        sm.add_line_directive(Span::new(f, l2, l2 + 21), 100, "orig.v", 0);
        sm.add_line_directive(Span::new(f, l5, l5 + 20), 7, "other.v", 1);
        assert_eq!(sm.file(f).line_directives().len(), 2);
        assert_eq!(sm.file(f).line_directives()[0].from_line, 3);
        assert_eq!(sm.file(f).line_directives()[1].level, 1);

        let at = |sm: &SourceMap, line: u32, col: u32| {
            let off = sm.file(f).line_start(line) + col - 1;
            sm.presented_location(f, off)
        };
        // 指令の前 (と指令の行自体) は付け替えない
        let p = at(&sm, 1, 8);
        assert_eq!(
            (p.file_name.as_str(), p.pos, p.physical.clone()),
            ("t.sv", lc(1, 8), None)
        );
        assert_eq!(at(&sm, 2, 1).to_string(), "t.sv:2:1");
        // 3 行目 = orig.v:100、4 行目 = orig.v:101
        let p = at(&sm, 3, 3);
        assert_eq!(p.file_name, "orig.v");
        assert_eq!(p.pos, lc(100, 3));
        assert_eq!(p.physical, Some(("t.sv".to_string(), lc(3, 3))));
        assert_eq!(p.to_string(), "orig.v:100:3 (t.sv:3:3)");
        assert_eq!(at(&sm, 4, 1).to_string(), "orig.v:101:1 (t.sv:4:1)");
        assert_eq!(at(&sm, 5, 1).to_string(), "orig.v:102:1 (t.sv:5:1)");
        assert_eq!(at(&sm, 6, 4).to_string(), "other.v:7:4 (t.sv:6:4)");
        // line_col は物理的な位置のまま
        assert_eq!(sm.line_col(f, sm.file(f).line_start(3)), lc(3, 1));
    }

    /// 順不同の登録と、同じ行への再登録 (後勝ち)。名前も行も変わらない付け替えは物理位置を付けない。
    #[test]
    fn line_directive_order_and_override() {
        let (mut sm, f) = map_with(b"a\nb\nc\nd\n");
        sm.add_line_directive(Span::new(f, 4, 5), 50, "x.v", 0); // 3 行目の指令 → 4 行目から
        sm.add_line_directive(Span::new(f, 0, 1), 10, "y.v", 0); // 1 行目の指令 → 2 行目から
        sm.add_line_directive(Span::new(f, 0, 0), 20, "z.v", 0); // 同じく 2 行目から (後勝ち)
        let ds = sm.file(f).line_directives();
        assert_eq!(
            ds.iter().map(|d| d.from_line).collect::<Vec<_>>(),
            vec![2, 4]
        );
        assert_eq!(
            sm.presented_location(f, 2).to_string(),
            "z.v:20:1 (t.sv:2:1)"
        );
        assert_eq!(
            sm.presented_location(f, 4).to_string(),
            "z.v:21:1 (t.sv:3:1)"
        );
        assert_eq!(
            sm.presented_location(f, 6).to_string(),
            "x.v:50:1 (t.sv:4:1)"
        );
        // 付け替えた結果が物理と同じなら括弧を付けない
        let (mut sm, f) = map_with(b"a\nb\n");
        sm.add_line_directive(Span::new(f, 0, 1), 2, "t.sv", 0);
        assert_eq!(sm.presented_location(f, 2).to_string(), "t.sv:2:1");
    }

    /// `u32::MAX` は予約 (index と同じ方針)。
    #[test]
    fn file_number_reserves_max() {
        assert_eq!(next_file_number(0), 0);
        assert_eq!(next_file_number(u32::MAX as usize - 1), u32::MAX - 1);
    }

    #[test]
    #[should_panic(expected = "u32::MAX is reserved")]
    fn file_number_max_panics() {
        let _ = next_file_number(u32::MAX as usize);
    }

    #[test]
    #[should_panic]
    fn line_text_out_of_range_panics() {
        let (sm, f) = map_with(b"a\n");
        let _ = sm.line_text(f, 3);
    }
}
