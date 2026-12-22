//! コンパイラ指令の処理 (IEEE 1800-2023 §22.3〜§22.14)。
//!
//! 指令の引数の読み方:
//! - 規格が行の制約を書いている指令は同じ行から読む: `` `define`` の本体 (§22.5.1。行末で終わる)、
//!   `` `include`` (§22.4。同じ行には空白とコメントだけ)、`` `line`` (§22.12)、`` `pragma`` (§22.11)。
//!   Annex E の任意の指令 (`` `default_decay_time`` 等) も、引数を検査せず読み捨てるので同じ行に限る。
//! - それ以外の引数を取る指令 (`` `undef``、`` `ifdef``/`` `ifndef``/`` `elsif``、`` `timescale``、
//!   `` `default_nettype``、`` `unconnected_drive``、`` `begin_keywords``) は、規格に行の制約が無く、
//!   指令名と引数の間は空白 (改行を含む。§5.3) とコメント (§5.4) で区切られるだけなので、
//!   改行と複数行のコメントを越えて次のトークンを読む ([`ARG`])。
//!   引数が誤っているときは、同じ行の残りだけを読み飛ばす。
//!
//! マクロ展開の中に現れた指令は、展開の結果の続きから読む
//! (`` `define`` の本体はその展開の残り全部。plan.md §3.2 R-15)。

use std::path::{Path, PathBuf};
use std::rc::Rc;

use svsim_common::diag::Severity;
use svsim_common::index::Idx;
use svsim_common::source::{FileOrigin, Span};
use svsim_syntax::keywords::{KeywordVersion, keyword};
use svsim_syntax::token::{DirectiveKind, ExpnId, Punct, TokenFlags, TokenKind, directive_kind};
use svsim_syntax::trivia::TriviaKind;

use crate::codes;
use crate::engine::{
    Cond, MacroDef, Param, PeekMode, Preprocessor, Pulled, Src, TokList, X_DECIDED, XTok,
    read_source,
};
use crate::include::include_candidates;
use crate::state::{
    DefaultNettype, DirectiveState, IncludeTrace, PragmaRecord, TimeUnit, TimeValue, Timescale,
    UnconnectedDrive,
};

/// `` `ifdef`` 等の引数。
enum CondArg {
    Name(Vec<u8>),
    /// 括弧付きの式 (1800-2023。偽として扱う)。
    Expr,
    Missing,
}

/// 行の制約の無い指令の引数を探す範囲 (改行・コメントを越える。§5.3、§5.4、§22)。
const ARG: PeekMode = PeekMode::Any;

fn is_name(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Ident | TokenKind::EscapedIdent | TokenKind::Kw(_)
    )
}

/// `` `pragma protect`` の式の中で、暗号化エンベロープ (IEEE 1735) を示すキーワードか。
/// `begin_protected`/`end_protected` はエンベロープの始めと終わり、`key_block`/`data_block`/
/// `digest_block` は後ろに暗号化 (符号化) されたデータを持つ。
/// `encoding` 等の他のキーワードはそれだけでは暗号化データを持たないので含めない。
fn is_protect_envelope_keyword(s: &[u8]) -> bool {
    matches!(
        s,
        b"begin_protected" | b"end_protected" | b"key_block" | b"data_block" | b"digest_block"
    )
}

/// 文字列リテラルの綴りから引用符を除く (エスケープはそのまま)。
fn unquote(s: &[u8]) -> &[u8] {
    let s = s.strip_prefix(b"\"").unwrap_or(s);
    s.strip_suffix(b"\"").unwrap_or(s)
}

impl Preprocessor<'_> {
    /// 有効な区間の指令 `p` を処理する。
    pub(crate) fn directive(&mut self, p: Pulled) {
        let name = self.spelling(p.tok.span)[1..].to_vec();
        let Some(kind) = directive_kind(&name) else {
            // 字句解析器は指令名だけを Directive にするので、ここには来ない。
            self.expand(p);
            return;
        };
        use DirectiveKind as D;
        if matches!(kind, D::File | D::LineMacro) {
            self.builtin(p, kind);
            return;
        }
        self.absorb(TriviaKind::Directive, &p, true);
        let in_expn = matches!(p.src, Src::Expn(_));
        let line = PeekMode::SameLine;
        match kind {
            D::Define => self.define(p, if in_expn { PeekMode::Frame } else { line }),
            D::Undef => match self.peek(ARG) {
                Some((t, _)) if is_name(t.kind) => {
                    let n = self.take(ARG, TriviaKind::Directive).expect("peeked");
                    let name = self.spelling(n.tok.span).to_vec();
                    self.macros.remove(&name);
                }
                _ => self.error(
                    codes::PP0027,
                    p.tok.span,
                    "`undef needs a macro name (§22.5.2)",
                    p.expn(),
                ),
            },
            D::Undefineall => self.macros.clear(),
            D::Ifdef | D::Ifndef | D::Elsif | D::Else | D::Endif => self.conditional(kind, p),
            D::Include => self.include(p),
            D::Resetall => {
                if self.out.design.inside() {
                    self.error(
                        codes::PP0021,
                        p.tok.span,
                        "`resetall shall not be used inside a design element (§22.3)",
                        p.expn(),
                    );
                }
                self.state = DirectiveState::default();
                self.record_state();
            }
            D::Timescale => self.timescale(p),
            D::DefaultNettype => {
                let v = match self.peek(ARG) {
                    Some((t, _)) if is_name(t.kind) => {
                        DefaultNettype::from_bytes(self.spelling(t.span))
                    }
                    _ => None,
                };
                match v {
                    Some(v) => {
                        self.take(ARG, TriviaKind::Directive);
                        self.state.default_nettype = v;
                        self.record_state();
                    }
                    None => {
                        let at = self.peek(ARG).map_or(p.tok.span, |(t, _)| t.span);
                        self.error(
                            codes::PP0019,
                            at,
                            "`default_nettype needs one of wire, tri, tri0, tri1, wand, triand, wor, trior, trireg, uwire, none (§22.8)",
                            p.expn(),
                        );
                        self.skip_rest(line);
                    }
                }
            }
            D::UnconnectedDrive => {
                let v = match self.peek(ARG) {
                    Some((t, _)) => match self.spelling(t.span) {
                        b"pull0" => Some(UnconnectedDrive::Pull0),
                        b"pull1" => Some(UnconnectedDrive::Pull1),
                        _ => None,
                    },
                    None => None,
                };
                match v {
                    Some(v) => {
                        self.take(ARG, TriviaKind::Directive);
                        self.state.unconnected_drive = Some(v);
                        self.record_state();
                    }
                    None => {
                        let at = self.peek(ARG).map_or(p.tok.span, |(t, _)| t.span);
                        self.error(
                            codes::PP0020,
                            at,
                            "`unconnected_drive needs pull0 or pull1 (§22.9)",
                            p.expn(),
                        );
                        self.skip_rest(line);
                    }
                }
            }
            D::NounconnectedDrive => {
                if let Some((t, _)) = self.peek(line)
                    && matches!(self.spelling(t.span), b"pull0" | b"pull1")
                {
                    self.error(
                        codes::PP0020,
                        t.span,
                        "`nounconnected_drive takes no argument (§22.9)",
                        p.expn(),
                    );
                    self.take(line, TriviaKind::Directive);
                }
                self.state.unconnected_drive = None;
                self.record_state();
            }
            D::Celldefine => {
                self.state.celldefine = true;
                self.record_state();
            }
            D::Endcelldefine => {
                self.state.celldefine = false;
                self.record_state();
            }
            D::Pragma => self.pragma(p, if in_expn { PeekMode::Frame } else { line }),
            D::Line => self.line(p),
            D::BeginKeywords => {
                let ver = match self.peek(ARG) {
                    Some((t, _)) if t.kind == TokenKind::StringLit => {
                        KeywordVersion::from_specifier(unquote(self.spelling(t.span)))
                    }
                    _ => None,
                };
                match ver {
                    Some(v) => {
                        self.take(ARG, TriviaKind::Directive);
                        self.kw_stack.push((v, p.tok.span));
                    }
                    None => {
                        let at = self.peek(ARG).map_or(p.tok.span, |(t, _)| t.span);
                        self.error(
                            codes::PP0024,
                            at,
                            "`begin_keywords needs a version specifier string such as \"1800-2017\" (§22.14)",
                            p.expn(),
                        );
                        self.skip_rest(line);
                    }
                }
            }
            D::EndKeywords => {
                if self.kw_stack.pop().is_none() {
                    self.error(
                        codes::PP0025,
                        p.tok.span,
                        "`end_keywords without a matching `begin_keywords (§22.14)",
                        p.expn(),
                    );
                }
            }
            D::DefaultDecayTime | D::DefaultTriregStrength => {
                // Annex E (任意の指令): 引数を 1 個読んで無視する。
                self.take(line, TriviaKind::Directive);
            }
            D::DelayModeDistributed | D::DelayModePath | D::DelayModeUnit | D::DelayModeZero => {}
            D::File | D::LineMacro => unreachable!("handled above"),
        }
    }

    // ---------------------------------------------------------------------------------------------
    // `define (§22.5.1)

    fn define(&mut self, p: Pulled, mode: PeekMode) {
        let expn = p.expn();
        let Some((nt, _)) = self.peek(mode) else {
            self.error(
                codes::PP0009,
                p.tok.span,
                "`define needs a macro name (§22.5.1)",
                expn,
            );
            return;
        };
        if !is_name(nt.kind) {
            self.error(
                codes::PP0009,
                nt.span,
                "expected a macro name after `define (§22.5.1)",
                expn,
            );
            self.skip_rest(mode);
            return;
        }
        let n = self.take(mode, TriviaKind::Directive).expect("peeked");
        let name = self.spelling(n.tok.span).to_vec();
        if directive_kind(&name).is_some() {
            self.error(
                codes::PP0008,
                n.tok.span,
                format!(
                    "`{}` is a compiler directive and cannot be defined as a macro (§22.5.1)",
                    String::from_utf8_lossy(&name)
                ),
                expn,
            );
            self.skip_rest(mode);
            return;
        }
        let ver = self.cur_ver();
        let decide = !self.cmdline;
        let mut last_span = n.tok.span;

        // 仮引数の並び: 名前の直後 (空白なし) の `(` (§22.5.1)。
        let mut params: Option<Vec<Param>> = None;
        if let Some((t, _)) = self.peek(mode)
            && t.kind == TokenKind::Punct(Punct::LParen)
            && !t.flags.contains(TokenFlags::SPACE_BEFORE)
        {
            self.take(mode, TriviaKind::Directive);
            match self.formals(mode, ver, decide, n.tok.span, expn) {
                Some((ps, end)) => {
                    params = Some(ps);
                    last_span = end;
                }
                None => {
                    self.skip_rest(mode);
                    return;
                }
            }
        }

        // 本体: 行の残り (マクロ展開の中なら展開の残り)。
        let mut body = TokList::default();
        let formal = |s: &[u8]| {
            params
                .as_ref()
                .and_then(|ps| ps.iter().position(|q| q.name == s))
                .map_or(u32::MAX, |i| i as u32)
        };
        let mut formal_of: Vec<u32> = Vec::new();
        while let Some((next, _)) = self.peek(mode) {
            // 基数の後に空白を挟んで書いた仮引数 (`8'h v`) は、字句解析器には数字の並び (`IntDigits`) に
            // 見える。単語としては仮引数なので置き換える (§22.5.1)。空白が無い `8'hv` は 1 つの数値の一部。
            let is_digits = next.kind == TokenKind::IntDigits
                && (next.tv_len > 0 || next.flags.contains(TokenFlags::SPACE_BEFORE));
            let f = if is_name(next.kind) || is_digits {
                formal(self.spelling(next.span))
            } else {
                u32::MAX
            };
            self.mute_lex = is_digits && f != u32::MAX;
            let t = self.take(mode, TriviaKind::Directive);
            self.mute_lex = false;
            let Some(t) = t else { break };
            formal_of.push(f);
            last_span = t.tok.span;
            let mut x = t.tok;
            x.flags.remove(TokenFlags::AT_LINE_START);
            self.decide_kind(&mut x, ver, decide);
            if body.toks.is_empty() {
                x.flags.remove(TokenFlags::SPACE_BEFORE);
                body.push(x, &[], None);
            } else {
                body.push(x, &self.cur_triv, None);
            }
        }
        let def_span = if last_span.file == p.tok.span.file && last_span.hi >= p.tok.span.lo {
            Span::new(p.tok.span.file, p.tok.span.lo, last_span.hi)
        } else {
            p.tok.span
        };
        let def = MacroDef {
            name: name.clone(),
            name_span: n.tok.span,
            def_span,
            params,
            body,
            formal_of,
        };
        if let Some(old) = self.macros.get(&name)
            && !self.same_definition(old, &def)
        {
            let msg = format!(
                "macro `{}` redefined; the new definition is used (§22.5.1)",
                String::from_utf8_lossy(&name)
            );
            self.diag(Severity::Warning, codes::PP0010, n.tok.span, msg, expn);
        }
        self.macros.insert(name, Rc::new(def));
    }

    /// 定義時のキーワード表でトークンの種類を決める (Q-1)。コマンドラインの定義は使用位置で決める。
    fn decide_kind(&self, x: &mut XTok, ver: KeywordVersion, decide: bool) {
        if !decide || x.x & X_DECIDED != 0 {
            return;
        }
        if x.kind == TokenKind::Ident
            && let Some(k) = keyword(self.spelling(x.span), ver)
        {
            x.kind = TokenKind::Kw(k);
        }
        x.x |= X_DECIDED;
    }

    fn same_definition(&self, a: &MacroDef, b: &MacroDef) -> bool {
        let pa = a
            .params
            .as_ref()
            .map(|v| v.iter().map(|p| p.name.clone()).collect::<Vec<_>>());
        let pb = b
            .params
            .as_ref()
            .map(|v| v.iter().map(|p| p.name.clone()).collect::<Vec<_>>());
        pa == pb
            && crate::engine::spell_list(self.sm, &a.body)
                == crate::engine::spell_list(self.sm, &b.body)
    }

    /// 仮引数の並び (`(` の後から `)` まで)。戻り値は (仮引数、`)` の位置)。
    fn formals(
        &mut self,
        mode: PeekMode,
        ver: KeywordVersion,
        decide: bool,
        at: Span,
        expn: ExpnId,
    ) -> Option<(Vec<Param>, Span)> {
        let mut ps: Vec<Param> = Vec::new();
        // `()`: 仮引数 0 個。
        if let Some((t, _)) = self.peek(mode)
            && t.kind == TokenKind::Punct(Punct::RParen)
        {
            let r = self.take(mode, TriviaKind::Directive).expect("peeked");
            return Some((ps, r.tok.span));
        }
        loop {
            let Some(t) = self.take(mode, TriviaKind::Directive) else {
                self.error(
                    codes::PP0009,
                    at,
                    "unterminated formal argument list in `define (§22.5.1)",
                    expn,
                );
                return None;
            };
            if !is_name(t.tok.kind) {
                self.error(
                    codes::PP0009,
                    t.tok.span,
                    "expected a formal argument name (§22.5.1)",
                    expn,
                );
                return None;
            }
            let pname = self.spelling(t.tok.span).to_vec();
            if ps.iter().any(|q| q.name == pname) {
                self.error(
                    codes::PP0009,
                    t.tok.span,
                    format!(
                        "duplicate formal argument `{}` (§22.5.1)",
                        String::from_utf8_lossy(&pname)
                    ),
                    expn,
                );
                return None;
            }
            let mut param = Param {
                name: pname,
                default: None,
            };
            let Some(d) = self.take(mode, TriviaKind::Directive) else {
                self.error(
                    codes::PP0009,
                    t.tok.span,
                    "unterminated formal argument list in `define (§22.5.1)",
                    expn,
                );
                return None;
            };
            let mut delim = d;
            if d.tok.kind == TokenKind::Punct(Punct::Eq) {
                // 既定値: `,` か `)` まで (括弧の中のコンマは区切りにしない)。空でもよい。
                let mut def = TokList::default();
                let mut depth = 0u32;
                loop {
                    let Some(x) = self.take(mode, TriviaKind::Directive) else {
                        self.error(
                            codes::PP0009,
                            d.tok.span,
                            "unterminated default value in `define (§22.5.1)",
                            expn,
                        );
                        return None;
                    };
                    match x.tok.kind {
                        TokenKind::Punct(
                            Punct::LParen
                            | Punct::LBracket
                            | Punct::LBrace
                            | Punct::ApostropheLBrace,
                        ) => depth += 1,
                        TokenKind::Punct(Punct::RParen | Punct::Comma) if depth == 0 => {
                            delim = x;
                            break;
                        }
                        TokenKind::Punct(Punct::RParen | Punct::RBracket | Punct::RBrace) => {
                            depth = depth.saturating_sub(1)
                        }
                        _ => {}
                    }
                    let mut y = x.tok;
                    y.flags.remove(TokenFlags::AT_LINE_START);
                    self.decide_kind(&mut y, ver, decide);
                    if def.toks.is_empty() {
                        y.flags.remove(TokenFlags::SPACE_BEFORE);
                        def.push(y, &[], None);
                    } else {
                        def.push(y, &self.cur_triv, None);
                    }
                }
                param.default = Some(def);
            }
            ps.push(param);
            match delim.tok.kind {
                TokenKind::Punct(Punct::Comma) => continue,
                TokenKind::Punct(Punct::RParen) => return Some((ps, delim.tok.span)),
                _ => {
                    self.error(
                        codes::PP0009,
                        delim.tok.span,
                        "expected `,` or `)` in formal argument list (§22.5.1)",
                        expn,
                    );
                    return None;
                }
            }
        }
    }

    // ---------------------------------------------------------------------------------------------
    // 条件 (§22.6)

    /// `` `ifdef``/`` `ifndef``/`` `elsif``/`` `else``/`` `endif`` (有効・無効どちらの区間でも呼ぶ)。
    /// 指令のトークン自体は吸収済み。
    pub(crate) fn conditional(&mut self, kind: DirectiveKind, p: Pulled) {
        use DirectiveKind as D;
        let active = self.active();
        let base = self.innermost_file().map_or(0, |f| f.cond_base);
        match kind {
            D::Ifdef | D::Ifndef => {
                let arg = self.cond_arg(&p, active);
                let v = match arg {
                    CondArg::Name(n) => {
                        let d = self.macros.contains_key(&n);
                        if kind == D::Ifdef { d } else { !d }
                    }
                    CondArg::Expr | CondArg::Missing => false,
                };
                self.conds.push(Cond {
                    span: p.tok.span,
                    parent_active: active,
                    active: active && v,
                    any_taken: !active || v,
                    seen_else: false,
                });
            }
            D::Elsif | D::Else | D::Endif => {
                if self.conds.len() <= base {
                    let msg = format!("`{} without a matching `ifdef/`ifndef (§22.6)", kind.name());
                    if active {
                        self.error(codes::PP0011, p.tok.span, msg, p.expn());
                    }
                    if kind == D::Elsif {
                        let _ = self.cond_arg(&p, false);
                    }
                    return;
                }
                let top = *self.conds.last().expect("cond");
                if kind == D::Endif {
                    self.conds.pop();
                    return;
                }
                if top.seen_else && top.parent_active {
                    self.error(
                        codes::PP0013,
                        p.tok.span,
                        format!("`{} after `else (§22.6)", kind.name()),
                        p.expn(),
                    );
                }
                let evaluate = top.parent_active && !top.any_taken;
                let v = if kind == D::Else {
                    true
                } else {
                    match self.cond_arg(&p, top.parent_active) {
                        CondArg::Name(n) => self.macros.contains_key(&n),
                        CondArg::Expr | CondArg::Missing => false,
                    }
                };
                let c = self.conds.last_mut().expect("cond");
                c.active = evaluate && v;
                if c.active {
                    c.any_taken = true;
                }
                if kind == D::Else {
                    c.seen_else = true;
                }
            }
            _ => unreachable!("not a conditional directive"),
        }
    }

    /// `` `ifdef`` 等の引数: マクロ名、または 1800-2023 の括弧付きの式 (構文だけ読んで `UN`、偽)。
    fn cond_arg(&mut self, p: &Pulled, report: bool) -> CondArg {
        let line = ARG;
        match self.peek(line) {
            Some((t, _)) if is_name(t.kind) => {
                let n = self.take(line, TriviaKind::Directive).expect("peeked");
                CondArg::Name(self.spelling(n.tok.span).to_vec())
            }
            Some((t, _)) if t.kind == TokenKind::Punct(Punct::LParen) => {
                let ok = self.cond_expr();
                if report {
                    if ok {
                        self.error(
                            codes::UN0100,
                            p.tok.span,
                            "unsupported: expressions in `ifdef/`ifndef/`elsif (IEEE 1800-2023 §22.6) are not supported until M3; treated as false",
                            p.expn(),
                        );
                    } else {
                        self.error(
                            codes::PP0014,
                            p.tok.span,
                            "malformed expression in conditional directive (§22.6)",
                            p.expn(),
                        );
                    }
                }
                CondArg::Expr
            }
            _ => {
                if report {
                    self.error(
                        codes::PP0014,
                        p.tok.span,
                        "conditional directive needs a macro name (§22.6)",
                        p.expn(),
                    );
                }
                CondArg::Missing
            }
        }
    }

    /// 括弧付きの式を読む (識別子、`!`、`&&`、`||`、`->`、`<->`、括弧。§22.6)。形が正しければ `true`。
    /// 再帰を使わず、状態と括弧の深さだけで検査する。
    fn cond_expr(&mut self) -> bool {
        let line = ARG;
        let mut depth = 0u32;
        // true: 被演算子を待っている。
        let mut want_operand = true;
        loop {
            let Some((t, _)) = self.peek(line) else {
                return false;
            };
            let ok = match t.kind {
                TokenKind::Punct(Punct::LParen) if want_operand => {
                    depth += 1;
                    true
                }
                TokenKind::Punct(Punct::Bang) if want_operand => true,
                k if want_operand && is_name(k) => {
                    want_operand = false;
                    true
                }
                TokenKind::Punct(Punct::RParen) if !want_operand && depth > 0 => {
                    depth -= 1;
                    true
                }
                TokenKind::Punct(
                    Punct::AmpAmp | Punct::PipePipe | Punct::MinusGt | Punct::LtMinusGt,
                ) if !want_operand => {
                    want_operand = true;
                    true
                }
                _ => false,
            };
            if !ok {
                // 誤り: 括弧が閉じるまで読み飛ばす。
                while depth > 0 {
                    match self.take(line, TriviaKind::Directive) {
                        Some(x) if x.tok.kind == TokenKind::Punct(Punct::RParen) => depth -= 1,
                        Some(x) if x.tok.kind == TokenKind::Punct(Punct::LParen) => depth += 1,
                        Some(_) => {}
                        None => break,
                    }
                }
                return false;
            }
            self.take(line, TriviaKind::Directive);
            if depth == 0 {
                return true;
            }
        }
    }

    // ---------------------------------------------------------------------------------------------
    // `include (§22.4)

    fn include(&mut self, p: Pulled) {
        let line = PeekMode::SameLine;
        let expn = p.expn();
        // ファイル名: "file"、<file>、またはそれになるマクロ (22.4--include_via_define)。
        let mut guard = 0;
        let (name, angle, last) = loop {
            match self.peek(line) {
                Some((t, _)) if t.kind == TokenKind::StringLit => {
                    let s = self.take(line, TriviaKind::Directive).expect("peeked");
                    let name = unquote(self.spelling(s.tok.span)).to_vec();
                    break (name, false, s.tok.span);
                }
                Some((t, _)) if t.kind == TokenKind::Punct(Punct::Lt) => {
                    self.take(line, TriviaKind::Directive);
                    let mut name = Vec::new();
                    let mut first = true;
                    loop {
                        let Some(x) = self.take(line, TriviaKind::Directive) else {
                            self.error(
                                codes::PP0015,
                                t.span,
                                "unterminated <filename> in `include (§22.4)",
                                expn,
                            );
                            return;
                        };
                        if x.tok.kind == TokenKind::Punct(Punct::Gt) {
                            break;
                        }
                        if !first {
                            for tv in &self.cur_triv {
                                name.extend_from_slice(self.sm.snippet(tv.span));
                            }
                        }
                        first = false;
                        name.extend_from_slice(self.spelling(x.tok.span));
                    }
                    break (name, true, t.span);
                }
                Some((t, _)) if t.kind == TokenKind::MacroUsage && guard < 64 => {
                    guard += 1;
                    let m = self.consume();
                    self.expand(m);
                }
                Some((t, _)) if t.kind == TokenKind::Directive && guard < 64 => {
                    guard += 1;
                    let m = self.consume();
                    if self.is_builtin(&m) {
                        let k = directive_kind(&self.spelling(m.tok.span)[1..]).expect("builtin");
                        self.builtin(m, k);
                    } else {
                        self.error(
                            codes::PP0015,
                            m.tok.span,
                            "`include needs a filename \"file\" or <file> (§22.4)",
                            expn,
                        );
                        self.absorb(TriviaKind::Directive, &m, false);
                        self.skip_rest(line);
                        return;
                    }
                }
                other => {
                    let at = other.map_or(p.tok.span, |(t, _)| t.span);
                    self.error(
                        codes::PP0015,
                        at,
                        "`include needs a filename \"file\" or <file> (§22.4)",
                        expn,
                    );
                    self.skip_rest(line);
                    return;
                }
            }
        };
        let name_str = String::from_utf8_lossy(&name).into_owned();
        let from = if p.tok.span.file == last.file && last.hi >= p.tok.span.lo {
            Span::new(p.tok.span.file, p.tok.span.lo, last.hi)
        } else {
            p.tok.span
        };
        let includer_dir = self.includer_dir();
        let cands = include_candidates(
            &name_str,
            angle,
            &self.opts.cwd,
            includer_dir.as_deref(),
            &self.opts.incdirs,
        );
        // ディレクトリ以外で存在するもの (`/dev/null` のような特殊ファイルも受ける。sv-tests
        // 5.6.4--compiler-directives-include)。
        let chosen = cands
            .iter()
            .find(|c| std::fs::metadata(c).is_ok_and(|m| !m.is_dir()))
            .cloned();
        if self.opts.trace_includes {
            self.out.includes.push(IncludeTrace {
                at: from,
                name: name_str.clone(),
                angle,
                candidates: cands.clone(),
                chosen: chosen.clone(),
            });
        }
        let Some(path) = chosen else {
            self.error(
                codes::PP0016,
                from,
                format!("cannot find include file `{name_str}` (§22.4)"),
                expn,
            );
            return;
        };
        let depth = self
            .frames
            .iter()
            .filter(|f| matches!(f.kind, crate::engine::FrameKind::File(_)))
            .count() as u32;
        if depth > self.opts.max_include_depth {
            self.error(
                codes::PP0017,
                from,
                format!(
                    "`include nested too deeply (more than {}); recursive include of `{name_str}`?",
                    self.opts.max_include_depth
                ),
                expn,
            );
            return;
        }
        let text = match read_source(&path, self.opts.read_hook.as_ref()) {
            Ok(t) => t,
            Err(e) => {
                self.error(
                    codes::PP0016,
                    from,
                    format!("cannot read include file: {e}"),
                    expn,
                );
                return;
            }
        };
        let id = self.sm.add_file(FileOrigin::Include { path, from }, text);
        let cond_base = self.conds.len();
        let frame = crate::engine::lex_frame(self.sm, id, true, cond_base);
        self.frames.push(frame);
    }

    /// include している側のファイルのディレクトリ (§22.4 の探索の (2))。
    fn includer_dir(&self) -> Option<PathBuf> {
        let f = self.innermost_file()?;
        let p: &Path = match self.sm.file(f.file).origin() {
            FileOrigin::Disk(p) => p,
            FileOrigin::Include { path, .. } => path,
            _ => return None,
        };
        Some(p.parent().map(Path::to_path_buf).unwrap_or_default())
    }

    // ---------------------------------------------------------------------------------------------
    // `timescale (§22.7)

    fn timescale(&mut self, p: Pulled) {
        let expn = p.expn();
        let unit = self.time_value();
        let slash = match self.peek(ARG) {
            Some((t, _)) if t.kind == TokenKind::Punct(Punct::Slash) => {
                self.take(ARG, TriviaKind::Directive);
                true
            }
            _ => false,
        };
        let prec = if slash { self.time_value() } else { Err(()) };
        let (Ok(unit), Ok(precision)) = (unit, prec) else {
            self.error(
                codes::PP0018,
                p.tok.span,
                "malformed `timescale: expected `<1|10|100> <s|ms|us|ns|ps|fs> / <1|10|100> <unit>` (§22.7)",
                expn,
            );
            self.skip_rest(PeekMode::SameLine);
            return;
        };
        if precision.exponent() > unit.exponent() {
            self.error(
                codes::PP0018,
                p.tok.span,
                format!(
                    "`timescale precision {precision} is coarser than the time unit {unit} (§22.7)"
                ),
                expn,
            );
            return;
        }
        self.state.timescale = Some(Timescale { unit, precision });
        self.record_state();
    }

    /// `10 ns` または `10ns` を読む。
    fn time_value(&mut self) -> Result<TimeValue, ()> {
        let line = ARG;
        let Some((t, _)) = self.peek(line) else {
            return Err(());
        };
        let (num, unit): (Vec<u8>, Vec<u8>) = match t.kind {
            TokenKind::TimeLit => {
                self.take(line, TriviaKind::Directive);
                let s = self.spelling(t.span);
                let k = s
                    .iter()
                    .position(|b| !b.is_ascii_digit())
                    .unwrap_or(s.len());
                (s[..k].to_vec(), s[k..].to_vec())
            }
            TokenKind::UnsizedDecimal => {
                self.take(line, TriviaKind::Directive);
                let num = self.spelling(t.span).to_vec();
                match self.peek(line) {
                    Some((u, _)) if is_name(u.kind) => {
                        self.take(line, TriviaKind::Directive);
                        (num, self.spelling(u.span).to_vec())
                    }
                    _ => return Err(()),
                }
            }
            _ => return Err(()),
        };
        let magnitude = match &num[..] {
            b"1" => 1,
            b"10" => 10,
            b"100" => 100,
            _ => return Err(()),
        };
        let unit = TimeUnit::from_bytes(&unit).ok_or(())?;
        Ok(TimeValue { magnitude, unit })
    }

    // ---------------------------------------------------------------------------------------------
    // `pragma (§22.11)、`line (§22.12)

    fn pragma(&mut self, p: Pulled, mode: PeekMode) {
        let expn = p.expn();
        let name = match self.peek(mode) {
            Some((t, _)) if is_name(t.kind) => {
                self.take(mode, TriviaKind::Directive);
                String::from_utf8_lossy(self.spelling(t.span)).into_owned()
            }
            _ => {
                self.error(
                    codes::PP0022,
                    p.tok.span,
                    "`pragma needs a pragma name (§22.11)",
                    expn,
                );
                self.skip_rest(mode);
                return;
            }
        };
        let protect = name == "protect";
        // `pragma protect の暗号化エンベロープ (IEEE 1735 の begin_protected〜end_protected と、
        // 暗号化データを持つ key_block/data_block/digest_block) を含むか。
        let mut envelope = false;
        // 式の並び: 括弧の対応だけ検査する。
        let mut depth = 0i64;
        let mut bad = false;
        while let Some(t) = self.take(mode, TriviaKind::Directive) {
            if protect
                && is_name(t.tok.kind)
                && is_protect_envelope_keyword(self.spelling(t.tok.span))
            {
                envelope = true;
            }
            match t.tok.kind {
                TokenKind::Punct(Punct::LParen) => depth += 1,
                TokenKind::Punct(Punct::RParen) => {
                    depth -= 1;
                    if depth < 0 {
                        bad = true;
                    }
                }
                _ => {}
            }
        }
        if bad || depth != 0 {
            self.error(
                codes::PP0022,
                p.tok.span,
                "unbalanced parentheses in `pragma expression (§22.11)",
                expn,
            );
        }
        if protect {
            if envelope {
                // §22.11 / §34: 暗号化されたソースは M1 では扱わない (PLAN §10.3)。
                self.error(
                    codes::UN0101,
                    p.tok.span,
                    "unsupported: encrypted `pragma protect envelope (IEEE 1735) is not supported",
                    expn,
                );
            } else {
                // §22.11: 実装が知らない pragma は無視してよい。暗号化データを持たない `pragma protect
                // (暗号化前の入力の目印 `pragma protect begin`/`end` 等) は警告 1 件で無視する。
                self.diag(
                    Severity::Warning,
                    codes::PP0029,
                    p.tok.span,
                    "`pragma protect without an encrypted envelope is ignored (§22.11)".to_string(),
                    expn,
                );
            }
        }
        self.out.pragmas.push(PragmaRecord {
            span: p.tok.span,
            name,
            token_index: self.out.ts.len() as u32,
        });
    }

    fn line(&mut self, p: Pulled) {
        let line = PeekMode::SameLine;
        let expn = p.expn();
        let num = |pp: &mut Self| -> Option<(u64, Span)> {
            let (t, _) = pp.peek(line)?;
            if t.kind != TokenKind::UnsizedDecimal {
                return None;
            }
            pp.take(line, TriviaKind::Directive);
            let s: Vec<u8> = pp
                .spelling(t.span)
                .iter()
                .copied()
                .filter(|&b| b != b'_')
                .collect();
            let v = std::str::from_utf8(&s).ok()?.parse::<u64>().ok()?;
            Some((v, t.span))
        };
        let Some((n, _)) = num(self).filter(|&(n, _)| n >= 1 && n <= u64::from(u32::MAX)) else {
            self.error(
                codes::PP0023,
                p.tok.span,
                "`line needs a positive line number (§22.12)",
                expn,
            );
            self.skip_rest(line);
            return;
        };
        let fname = match self.peek(line) {
            Some((t, _)) if t.kind == TokenKind::StringLit => {
                self.take(line, TriviaKind::Directive);
                String::from_utf8_lossy(unquote(self.spelling(t.span))).into_owned()
            }
            _ => {
                self.error(
                    codes::PP0023,
                    p.tok.span,
                    "`line needs a filename string literal (§22.12)",
                    expn,
                );
                self.skip_rest(line);
                return;
            }
        };
        let Some((level, last)) = num(self).filter(|&(l, _)| l <= 2) else {
            self.error(
                codes::PP0023,
                p.tok.span,
                "`line needs a level of 0, 1 or 2 (§22.12)",
                expn,
            );
            self.skip_rest(line);
            return;
        };
        // 付け替えはファイルの中の位置に登録する (展開の中なら最上位の展開の使用位置)。
        let anchor = match p.src {
            Src::File { file, .. } if last.file == file => Span::new(file, p.tok.span.lo, last.hi),
            Src::File { .. } => p.tok.span,
            Src::Expn(e) => {
                let top = self.out.expn_info[e.index()].top;
                self.out.expansions[top].call_site
            }
        };
        self.sm
            .add_line_directive(anchor, n as u32, fname, level as u8);
    }
}
