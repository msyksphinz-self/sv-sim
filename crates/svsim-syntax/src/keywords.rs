//! キーワード表と版 (`KeywordVersion`) (IEEE 1800-2023 §22.14、Annex B、M1-T2)。
//!
//! # 出典と作り方
//! 表は IEEE 1800-2023 Annex B (予約語の一覧) と、§22.14 の `` `begin_keywords`` の版ごとの表
//! (1364-1995 / 1364-2001 / 1364-2001-noconfig / 1364-2005 / 1800-2005 / 1800-2009 / 1800-2012 /
//! 1800-2017 / 1800-2023) の「その版で追加された予約語」から作った。各キーワードには、
//! **最初に予約語になった版** ([`Since`]) を付け、版 `v` の表は「`since <= v` のもの」とする。
//! 他の処理系 (Verilator、slang 等) の表は写していない (plan.md §13.3 T2)。
//!
//! 版ごとの追加 (規格の表の記憶に基づく。下記の件数はこのファイルの単体テストで検査する):
//! - 1364-1995: 102 語 (`always` 〜 `xor`)。
//! - 1364-2001: 21 語を追加。うち 10 語 (`cell config design endconfig incdir include instance
//!   liblist library use`) は configuration (1364-2001 §13) のもので、1364-2001-noconfig には含まない。
//! - 1364-2005: `uwire` を追加 (計 124)。
//! - 1800-2005: 97 語を追加 (計 221)。
//! - 1800-2009: 23 語を追加 (計 244。`accept_on` 〜 `weak`、`checker`、`let`、`unique0` 等)。
//! - 1800-2012: 4 語を追加 (計 248。`implements interconnect nettype soft`)。
//! - 1800-2017、1800-2023: 追加なし (計 248)。
//!
//! 注意 (未検証): 上の版ごとの分類と「1800-2017/2023 で追加なし」は規格本文との突き合わせが
//! 済んでいない (記憶)。sv-tests の chapter-22 (22.14 系) と chapter-5 で確認する。
//!
//! # キーワード化の時期
//! 字句解析器はキーワードを決めない (識別子として返す)。キーワードにするのはプリプロセッサで、
//! その位置で有効な版の表を [`keyword`] で引く (plan.md §3.1、Q-1)。

use std::fmt;

/// `` `begin_keywords`` の版 (IEEE 1800-2023 §22.14)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum KeywordVersion {
    /// `"1364-1995"`。
    V1364_1995,
    /// `"1364-2001"`。
    V1364_2001,
    /// `"1364-2001-noconfig"` (1364-2001 から configuration の 10 語を除いたもの)。
    V1364_2001NoConfig,
    /// `"1364-2005"`。
    V1364_2005,
    /// `"1800-2005"`。
    V1800_2005,
    /// `"1800-2009"`。
    V1800_2009,
    /// `"1800-2012"`。
    V1800_2012,
    /// `"1800-2017"`。
    V1800_2017,
    /// `"1800-2023"`。
    V1800_2023,
}

impl KeywordVersion {
    /// 全部の版 (規格の表の順)。
    pub const ALL: [KeywordVersion; 9] = [
        KeywordVersion::V1364_1995,
        KeywordVersion::V1364_2001,
        KeywordVersion::V1364_2001NoConfig,
        KeywordVersion::V1364_2005,
        KeywordVersion::V1800_2005,
        KeywordVersion::V1800_2009,
        KeywordVersion::V1800_2012,
        KeywordVersion::V1800_2017,
        KeywordVersion::V1800_2023,
    ];

    /// `` `begin_keywords`` の版指定の文字列 (引用符の中身) から引く。
    /// 例: `b"1800-2017"`。§22.14 の 9 種以外は `None`。
    pub fn from_specifier(spec: &[u8]) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|v| v.specifier().as_bytes() == spec)
    }

    /// 版指定の文字列 (例: `"1364-2001-noconfig"`)。
    pub fn specifier(self) -> &'static str {
        match self {
            KeywordVersion::V1364_1995 => "1364-1995",
            KeywordVersion::V1364_2001 => "1364-2001",
            KeywordVersion::V1364_2001NoConfig => "1364-2001-noconfig",
            KeywordVersion::V1364_2005 => "1364-2005",
            KeywordVersion::V1800_2005 => "1800-2005",
            KeywordVersion::V1800_2009 => "1800-2009",
            KeywordVersion::V1800_2012 => "1800-2012",
            KeywordVersion::V1800_2017 => "1800-2017",
            KeywordVersion::V1800_2023 => "1800-2023",
        }
    }

    /// 版の順位 (1364-2001 と 1364-2001-noconfig は同じ順位)。
    fn rank(self) -> u8 {
        match self {
            KeywordVersion::V1364_1995 => 0,
            KeywordVersion::V1364_2001 | KeywordVersion::V1364_2001NoConfig => 1,
            KeywordVersion::V1364_2005 => 2,
            KeywordVersion::V1800_2005 => 3,
            KeywordVersion::V1800_2009 => 4,
            KeywordVersion::V1800_2012 => 5,
            KeywordVersion::V1800_2017 => 6,
            KeywordVersion::V1800_2023 => 7,
        }
    }

    /// SystemVerilog (1800) の版なら `true`。
    pub fn is_systemverilog(self) -> bool {
        self.rank() >= 3
    }
}

impl fmt::Display for KeywordVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.specifier())
    }
}

/// キーワードが最初に予約語になった版 (§22.14 の版ごとの表)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Since {
    /// IEEE 1364-1995。
    V1995,
    /// IEEE 1364-2001 (configuration 以外)。
    V2001,
    /// IEEE 1364-2001 の configuration (1364-2001 §13) の予約語。1364-2001-noconfig には含まない。
    V2001Config,
    /// IEEE 1364-2005。
    V2005,
    /// IEEE 1800-2005。
    Sv2005,
    /// IEEE 1800-2009。
    Sv2009,
    /// IEEE 1800-2012。
    Sv2012,
}

impl Since {
    fn rank(self) -> u8 {
        match self {
            Since::V1995 => 0,
            Since::V2001 | Since::V2001Config => 1,
            Since::V2005 => 2,
            Since::Sv2005 => 3,
            Since::Sv2009 => 4,
            Since::Sv2012 => 5,
        }
    }

    /// 版 `ver` で予約語なら `true`。
    pub fn reserved_in(self, ver: KeywordVersion) -> bool {
        if self == Since::V2001Config && ver == KeywordVersion::V1364_2001NoConfig {
            return false;
        }
        self.rank() <= ver.rank()
    }
}

macro_rules! define_keywords {
    ($($name:ident = $text:literal, $since:ident;)*) => {
        /// 予約語 (IEEE 1800-2023 Annex B の 248 語)。綴りの辞書順に並べる。
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
        #[repr(u8)]
        pub enum Keyword {
            $(
                #[doc = concat!("`", $text, "`")]
                $name,
            )*
        }

        /// (キーワード、綴り、最初の版)。綴りの辞書順 (バイト順) に並ぶ (二分探索に使う)。
        const TABLE: &[(Keyword, &str, Since)] = &[
            $((Keyword::$name, $text, Since::$since),)*
        ];
    };
}

define_keywords! {
    AcceptOn = "accept_on", Sv2009;
    Alias = "alias", Sv2005;
    Always = "always", V1995;
    AlwaysComb = "always_comb", Sv2005;
    AlwaysFf = "always_ff", Sv2005;
    AlwaysLatch = "always_latch", Sv2005;
    And = "and", V1995;
    Assert = "assert", Sv2005;
    Assign = "assign", V1995;
    Assume = "assume", Sv2005;
    Automatic = "automatic", V2001;
    Before = "before", Sv2005;
    Begin = "begin", V1995;
    Bind = "bind", Sv2005;
    Bins = "bins", Sv2005;
    Binsof = "binsof", Sv2005;
    Bit = "bit", Sv2005;
    Break = "break", Sv2005;
    Buf = "buf", V1995;
    Bufif0 = "bufif0", V1995;
    Bufif1 = "bufif1", V1995;
    Byte = "byte", Sv2005;
    Case = "case", V1995;
    Casex = "casex", V1995;
    Casez = "casez", V1995;
    Cell = "cell", V2001Config;
    Chandle = "chandle", Sv2005;
    Checker = "checker", Sv2009;
    Class = "class", Sv2005;
    Clocking = "clocking", Sv2005;
    Cmos = "cmos", V1995;
    Config = "config", V2001Config;
    Const = "const", Sv2005;
    Constraint = "constraint", Sv2005;
    Context = "context", Sv2005;
    Continue = "continue", Sv2005;
    Cover = "cover", Sv2005;
    Covergroup = "covergroup", Sv2005;
    Coverpoint = "coverpoint", Sv2005;
    Cross = "cross", Sv2005;
    Deassign = "deassign", V1995;
    Default = "default", V1995;
    Defparam = "defparam", V1995;
    Design = "design", V2001Config;
    Disable = "disable", V1995;
    Dist = "dist", Sv2005;
    Do = "do", Sv2005;
    Edge = "edge", V1995;
    Else = "else", V1995;
    End = "end", V1995;
    Endcase = "endcase", V1995;
    Endchecker = "endchecker", Sv2009;
    Endclass = "endclass", Sv2005;
    Endclocking = "endclocking", Sv2005;
    Endconfig = "endconfig", V2001Config;
    Endfunction = "endfunction", V1995;
    Endgenerate = "endgenerate", V2001;
    Endgroup = "endgroup", Sv2005;
    Endinterface = "endinterface", Sv2005;
    Endmodule = "endmodule", V1995;
    Endpackage = "endpackage", Sv2005;
    Endprimitive = "endprimitive", V1995;
    Endprogram = "endprogram", Sv2005;
    Endproperty = "endproperty", Sv2005;
    Endsequence = "endsequence", Sv2005;
    Endspecify = "endspecify", V1995;
    Endtable = "endtable", V1995;
    Endtask = "endtask", V1995;
    Enum = "enum", Sv2005;
    Event = "event", V1995;
    Eventually = "eventually", Sv2009;
    Expect = "expect", Sv2005;
    Export = "export", Sv2005;
    Extends = "extends", Sv2005;
    Extern = "extern", Sv2005;
    Final = "final", Sv2005;
    FirstMatch = "first_match", Sv2005;
    For = "for", V1995;
    Force = "force", V1995;
    Foreach = "foreach", Sv2005;
    Forever = "forever", V1995;
    Fork = "fork", V1995;
    Forkjoin = "forkjoin", Sv2005;
    Function = "function", V1995;
    Generate = "generate", V2001;
    Genvar = "genvar", V2001;
    Global = "global", Sv2009;
    Highz0 = "highz0", V1995;
    Highz1 = "highz1", V1995;
    If = "if", V1995;
    Iff = "iff", Sv2005;
    Ifnone = "ifnone", V1995;
    IgnoreBins = "ignore_bins", Sv2005;
    IllegalBins = "illegal_bins", Sv2005;
    Implements = "implements", Sv2012;
    Implies = "implies", Sv2009;
    Import = "import", Sv2005;
    Incdir = "incdir", V2001Config;
    Include = "include", V2001Config;
    Initial = "initial", V1995;
    Inout = "inout", V1995;
    Input = "input", V1995;
    Inside = "inside", Sv2005;
    Instance = "instance", V2001Config;
    Int = "int", Sv2005;
    Integer = "integer", V1995;
    Interconnect = "interconnect", Sv2012;
    Interface = "interface", Sv2005;
    Intersect = "intersect", Sv2005;
    Join = "join", V1995;
    JoinAny = "join_any", Sv2005;
    JoinNone = "join_none", Sv2005;
    Large = "large", V1995;
    Let = "let", Sv2009;
    Liblist = "liblist", V2001Config;
    Library = "library", V2001Config;
    Local = "local", Sv2005;
    Localparam = "localparam", V2001;
    Logic = "logic", Sv2005;
    Longint = "longint", Sv2005;
    Macromodule = "macromodule", V1995;
    Matches = "matches", Sv2005;
    Medium = "medium", V1995;
    Modport = "modport", Sv2005;
    Module = "module", V1995;
    Nand = "nand", V1995;
    Negedge = "negedge", V1995;
    Nettype = "nettype", Sv2012;
    New = "new", Sv2005;
    Nexttime = "nexttime", Sv2009;
    Nmos = "nmos", V1995;
    Nor = "nor", V1995;
    Noshowcancelled = "noshowcancelled", V2001;
    Not = "not", V1995;
    Notif0 = "notif0", V1995;
    Notif1 = "notif1", V1995;
    Null = "null", Sv2005;
    Or = "or", V1995;
    Output = "output", V1995;
    Package = "package", Sv2005;
    Packed = "packed", Sv2005;
    Parameter = "parameter", V1995;
    Pmos = "pmos", V1995;
    Posedge = "posedge", V1995;
    Primitive = "primitive", V1995;
    Priority = "priority", Sv2005;
    Program = "program", Sv2005;
    Property = "property", Sv2005;
    Protected = "protected", Sv2005;
    Pull0 = "pull0", V1995;
    Pull1 = "pull1", V1995;
    Pulldown = "pulldown", V1995;
    Pullup = "pullup", V1995;
    PulsestyleOndetect = "pulsestyle_ondetect", V2001;
    PulsestyleOnevent = "pulsestyle_onevent", V2001;
    Pure = "pure", Sv2005;
    Rand = "rand", Sv2005;
    Randc = "randc", Sv2005;
    Randcase = "randcase", Sv2005;
    Randsequence = "randsequence", Sv2005;
    Rcmos = "rcmos", V1995;
    Real = "real", V1995;
    Realtime = "realtime", V1995;
    Ref = "ref", Sv2005;
    Reg = "reg", V1995;
    RejectOn = "reject_on", Sv2009;
    Release = "release", V1995;
    Repeat = "repeat", V1995;
    Restrict = "restrict", Sv2009;
    Return = "return", Sv2005;
    Rnmos = "rnmos", V1995;
    Rpmos = "rpmos", V1995;
    Rtran = "rtran", V1995;
    Rtranif0 = "rtranif0", V1995;
    Rtranif1 = "rtranif1", V1995;
    SAlways = "s_always", Sv2009;
    SEventually = "s_eventually", Sv2009;
    SNexttime = "s_nexttime", Sv2009;
    SUntil = "s_until", Sv2009;
    SUntilWith = "s_until_with", Sv2009;
    Scalared = "scalared", V1995;
    Sequence = "sequence", Sv2005;
    Shortint = "shortint", Sv2005;
    Shortreal = "shortreal", Sv2005;
    Showcancelled = "showcancelled", V2001;
    Signed = "signed", V2001;
    Small = "small", V1995;
    Soft = "soft", Sv2012;
    Solve = "solve", Sv2005;
    Specify = "specify", V1995;
    Specparam = "specparam", V1995;
    Static = "static", Sv2005;
    String = "string", Sv2005;
    Strong = "strong", Sv2009;
    Strong0 = "strong0", V1995;
    Strong1 = "strong1", V1995;
    Struct = "struct", Sv2005;
    Super = "super", Sv2005;
    Supply0 = "supply0", V1995;
    Supply1 = "supply1", V1995;
    SyncAcceptOn = "sync_accept_on", Sv2009;
    SyncRejectOn = "sync_reject_on", Sv2009;
    Table = "table", V1995;
    Tagged = "tagged", Sv2005;
    Task = "task", V1995;
    This = "this", Sv2005;
    Throughout = "throughout", Sv2005;
    Time = "time", V1995;
    Timeprecision = "timeprecision", Sv2005;
    Timeunit = "timeunit", Sv2005;
    Tran = "tran", V1995;
    Tranif0 = "tranif0", V1995;
    Tranif1 = "tranif1", V1995;
    Tri = "tri", V1995;
    Tri0 = "tri0", V1995;
    Tri1 = "tri1", V1995;
    Triand = "triand", V1995;
    Trior = "trior", V1995;
    Trireg = "trireg", V1995;
    Type = "type", Sv2005;
    Typedef = "typedef", Sv2005;
    Union = "union", Sv2005;
    Unique = "unique", Sv2005;
    Unique0 = "unique0", Sv2009;
    Unsigned = "unsigned", V2001;
    Until = "until", Sv2009;
    UntilWith = "until_with", Sv2009;
    Untyped = "untyped", Sv2009;
    Use = "use", V2001Config;
    Uwire = "uwire", V2005;
    Var = "var", Sv2005;
    Vectored = "vectored", V1995;
    Virtual = "virtual", Sv2005;
    Void = "void", Sv2005;
    Wait = "wait", V1995;
    WaitOrder = "wait_order", Sv2005;
    Wand = "wand", V1995;
    Weak = "weak", Sv2009;
    Weak0 = "weak0", V1995;
    Weak1 = "weak1", V1995;
    While = "while", V1995;
    Wildcard = "wildcard", Sv2005;
    Wire = "wire", V1995;
    With = "with", Sv2005;
    Within = "within", Sv2005;
    Wor = "wor", V1995;
    Xnor = "xnor", V1995;
    Xor = "xor", V1995;
}

impl Keyword {
    /// キーワードの綴り。
    pub fn as_str(self) -> &'static str {
        TABLE[self as usize].1
    }

    /// 最初に予約語になった版。
    pub fn since(self) -> Since {
        TABLE[self as usize].2
    }

    /// 版 `ver` で予約語なら `true`。
    pub fn is_reserved_in(self, ver: KeywordVersion) -> bool {
        self.since().reserved_in(ver)
    }

    /// 全キーワード (綴りの辞書順)。
    pub fn all() -> impl ExactSizeIterator<Item = Keyword> + Clone {
        TABLE.iter().map(|e| e.0)
    }

    /// 版を問わずに綴りから引く (1800-2023 の表、つまり Annex B の全部)。
    pub fn from_bytes(word: &[u8]) -> Option<Keyword> {
        TABLE
            .binary_search_by(|e| e.1.as_bytes().cmp(word))
            .ok()
            .map(|i| TABLE[i].0)
    }
}

impl fmt::Display for Keyword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 版 `ver` で `word` がキーワードなら、そのキーワード (§22.14)。
///
/// 綴りは大文字と小文字を区別する (§5.6: キーワードは小文字)。
pub fn keyword(word: &[u8], ver: KeywordVersion) -> Option<Keyword> {
    Keyword::from_bytes(word).filter(|k| k.is_reserved_in(ver))
}

/// 版 `ver` の予約語の一覧 (綴りの辞書順)。
pub fn keywords_of(ver: KeywordVersion) -> impl Iterator<Item = Keyword> {
    Keyword::all().filter(move |k| k.is_reserved_in(ver))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_sorted_and_indexed() {
        // 二分探索の前提: 綴りのバイト順に厳密に昇順。enum の値と表の位置が一致する。
        for w in TABLE.windows(2) {
            assert!(
                w[0].1.as_bytes() < w[1].1.as_bytes(),
                "{} {}",
                w[0].1,
                w[1].1
            );
        }
        for (i, e) in TABLE.iter().enumerate() {
            assert_eq!(e.0 as usize, i);
            assert_eq!(Keyword::from_bytes(e.1.as_bytes()), Some(e.0));
            // §5.6: キーワードは小文字の ASCII と数字と `_` だけ。
            assert!(
                e.1.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            );
        }
    }

    #[test]
    fn counts_per_version() {
        // §22.14 の各版の表の件数 (モジュールの doc を参照。記憶に基づく)。
        let n = |v| keywords_of(v).count();
        assert_eq!(n(KeywordVersion::V1364_1995), 102);
        assert_eq!(n(KeywordVersion::V1364_2001), 123);
        assert_eq!(n(KeywordVersion::V1364_2001NoConfig), 113);
        assert_eq!(n(KeywordVersion::V1364_2005), 124);
        assert_eq!(n(KeywordVersion::V1800_2005), 221);
        assert_eq!(n(KeywordVersion::V1800_2009), 244);
        assert_eq!(n(KeywordVersion::V1800_2012), 248);
        assert_eq!(n(KeywordVersion::V1800_2017), 248);
        assert_eq!(n(KeywordVersion::V1800_2023), 248);
    }

    #[test]
    fn version_specific_lookup() {
        use KeywordVersion::*;
        // §22.14: `logic` は 1800-2005 から。
        assert_eq!(keyword(b"logic", V1364_2005), None);
        assert_eq!(keyword(b"logic", V1800_2005), Some(Keyword::Logic));
        // `generate` は 1364-2001 から。
        assert_eq!(keyword(b"generate", V1364_1995), None);
        assert_eq!(
            keyword(b"generate", V1364_2001NoConfig),
            Some(Keyword::Generate)
        );
        // configuration の予約語は 1364-2001-noconfig では識別子。
        assert_eq!(keyword(b"config", V1364_2001), Some(Keyword::Config));
        assert_eq!(keyword(b"config", V1364_2001NoConfig), None);
        assert_eq!(keyword(b"config", V1364_2005), Some(Keyword::Config));
        // `uwire` は 1364-2005 から。
        assert_eq!(keyword(b"uwire", V1364_2001), None);
        assert_eq!(keyword(b"uwire", V1364_2005), Some(Keyword::Uwire));
        // 1800-2009: `checker`、`unique0`。
        assert_eq!(keyword(b"checker", V1800_2005), None);
        assert_eq!(keyword(b"unique0", V1800_2009), Some(Keyword::Unique0));
        // 1800-2012: `soft`、`nettype`。
        assert_eq!(keyword(b"soft", V1800_2009), None);
        assert_eq!(keyword(b"nettype", V1800_2023), Some(Keyword::Nettype));
        // 大文字は識別子 (§5.6)。
        assert_eq!(keyword(b"Module", V1800_2023), None);
        assert_eq!(keyword(b"module", V1364_1995), Some(Keyword::Module));
        assert_eq!(keyword(b"", V1800_2023), None);
        assert_eq!(keyword(b"modulex", V1800_2023), None);
    }

    #[test]
    fn versions_are_monotonic() {
        // 2001-noconfig ⊂ 2001 ⊂ 2005 ⊂ 1800-2005 ⊂ … ⊂ 1800-2023。
        use KeywordVersion::*;
        let chain = [
            V1364_1995,
            V1364_2001NoConfig,
            V1364_2001,
            V1364_2005,
            V1800_2005,
            V1800_2009,
            V1800_2012,
            V1800_2017,
            V1800_2023,
        ];
        for w in chain.windows(2) {
            for k in keywords_of(w[0]) {
                assert!(k.is_reserved_in(w[1]), "{k} in {} but not {}", w[0], w[1]);
            }
        }
    }

    #[test]
    fn specifier_roundtrip() {
        for v in KeywordVersion::ALL {
            assert_eq!(
                KeywordVersion::from_specifier(v.specifier().as_bytes()),
                Some(v)
            );
        }
        assert_eq!(KeywordVersion::from_specifier(b"1800-2020"), None);
        assert_eq!(KeywordVersion::from_specifier(b"\"1800-2017\""), None);
        assert!(!KeywordVersion::V1364_2005.is_systemverilog());
        assert!(KeywordVersion::V1800_2005.is_systemverilog());
    }
}
