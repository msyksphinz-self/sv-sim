//! マクロの展開: 実引数、既定値、置換、連結 (` `` `)、文字列化 (`` `" ``) (IEEE 1800-2023 §22.5.1)。
//!
//! 規則 (sv-tests の 22.5.1 系で確認したもの):
//! - 引数付きのマクロは括弧が必須 (既定値が全部あっても。22.5.1--define_expansion_18)。
//!   名前と `(` の間に空白・改行があってよい (`` `MACRO1 ( , 2, 3 )``、22.5.1--define_expansion_9)。
//! - 実引数はコンマで区切る。`()`、`[]`、`{}` の中のコンマと文字列の中のコンマは区切りにしない。
//!   実引数の前後の空白は捨てる。
//! - 空の実引数は、既定値があれば既定値、無ければ空 (22.5.1--define_expansion_4、_9)。
//!   実引数が足りないとき、残りの仮引数は全部既定値が要る (_6、_7、_12)。多すぎるのは誤り (_8)。
//! - 実引数は置換の前に展開しない。置換した結果を読み直すときに展開する (C のプリプロセッサと違い、
//!   規格に「先に展開する」記述が見当たらないため。報告事項)。
//! - 置換は識別子のトークン単位。文字列リテラルの中は置換しない (22.5.1--define_expansion_24)。
//! - 連結 ` `` ` は置換の後に行い、両側の綴りをつないで字句解析し直す (結果は使用位置のキーワード表。Q-1)。
//! - `` `"...`" `` は置換・連結の後に行い、中の埋め込みマクロも展開してから文字列にする。
//!   `` `\`" `` は `\"` になる。空白はそのまま、改行・注釈は空白 1 個にする。

use std::rc::Rc;

use svsim_common::index::Idx;
use svsim_common::source::Span;
use svsim_syntax::token::{DirectiveKind, ExpnId, Punct, TokenFlags, TokenKind, directive_kind};
use svsim_syntax::trivia::{Trivia, TriviaKind};

use crate::Expansion;
use crate::codes;
use crate::engine::{
    FrameKind, MAX_STRINGIFY_DEPTH, MacroDef, PeekMode, Preprocessor, Pulled, Src, TokList,
    X_DECIDED, X_PLACEMARKER, XTok, keep_flags,
};

/// 仮引数に結び付けた値。
enum Bound {
    /// 実引数 `args[i]`。
    Actual(usize),
    /// 既定値。
    Default,
    /// 空。
    Empty,
}

impl Preprocessor<'_> {
    /// マクロの使用 `p` を展開する (§22.5.1)。展開の結果は供給源のスタックに積む。
    pub(crate) fn expand(&mut self, p: Pulled) {
        let name = self.spelling(p.tok.span)[1..].to_vec();
        let parent = p.expn();
        self.absorb(TriviaKind::MacroUsage, &p, true);
        let Some(def) = self.macros.get(&name).cloned() else {
            self.undefined_macro(&name, p.tok.span, parent);
            return;
        };
        let mut call_site = p.tok.span;
        let mut args: Vec<TokList> = Vec::new();
        if def.params.is_some() {
            match self.peek(PeekMode::Any) {
                Some((t, _)) if t.kind == TokenKind::Punct(Punct::LParen) => {}
                _ => {
                    self.error(
                        codes::PP0004,
                        p.tok.span,
                        format!(
                            "macro `{}` has arguments; its use needs a parenthesized argument list (§22.5.1)",
                            String::from_utf8_lossy(&name)
                        ),
                        parent,
                    );
                    return;
                }
            }
            let lp = self.consume();
            self.absorb(TriviaKind::MacroUsage, &lp, false);
            let Some((a, rparen)) = self.collect_args(lp.tok.span, parent) else {
                return;
            };
            args = a;
            if rparen.file == call_site.file && rparen.hi >= call_site.lo {
                call_site = Span::new(call_site.file, call_site.lo, rparen.hi);
            }
        }
        let Some(bound) = self.bind_args(&def, &args, call_site, parent) else {
            return;
        };

        let depth = if parent.is_none() {
            1
        } else {
            self.out.expn_info[parent.index()].depth + 1
        };
        if depth > self.opts.max_expansion_depth {
            let top = self.out.expn_info[parent.index()].top;
            if self.out.aborted_top != Some(top) {
                self.error(
                    codes::PP0006,
                    p.tok.span,
                    format!(
                        "macro expansion nested too deeply (more than {}); recursive macro `{}`?",
                        self.opts.max_expansion_depth,
                        String::from_utf8_lossy(&name)
                    ),
                    parent,
                );
                self.out.aborted_top = Some(top);
            }
            self.abort_expansion(top);
            return;
        }
        let id = self.new_expansion(
            Expansion {
                macro_name: def.name_span,
                call_site,
                def_site: def.def_span,
                parent,
            },
            depth,
        );
        let list = substitute(&def, &args, &bound, id);
        let list = self.paste(list, id);
        let list = self.stringify(list, id);
        let mut fin = TokList::default();
        for t in &list.toks {
            if !t.is_placemarker() {
                fin.push(*t, list.trivia_of(t), None);
            }
        }
        self.pop_exhausted_expansions();
        self.frames.push(crate::engine::Frame {
            kind: FrameKind::Expn(id),
            list: fin,
            pos: 0,
        });
    }

    /// スタックの上の尽きたマクロ展開を外す (末尾の展開でスタックが伸び続けないように)。
    pub(crate) fn pop_exhausted_expansions(&mut self) {
        while let Some(top) = self.frames.last() {
            match top.kind {
                FrameKind::Expn(_) if top.pos >= top.list.toks.len() => {
                    self.frames.pop();
                }
                _ => break,
            }
        }
    }

    /// 最上位の展開 `top` に属する展開をスタックから全部外す (再帰の検出の後、PP0006)。
    fn abort_expansion(&mut self, top: svsim_syntax::token::ExpnId) {
        while let Some(f) = self.frames.last() {
            match f.kind {
                FrameKind::Expn(e) if self.out.expn_info[e.index()].top == top => {
                    self.frames.pop();
                }
                _ => break,
            }
        }
    }

    /// 実引数の並びを `)` まで読む。戻り値は (実引数、`)` の位置)。閉じなければ PP0005。
    fn collect_args(&mut self, lparen: Span, parent: ExpnId) -> Option<(Vec<TokList>, Span)> {
        let mut args = vec![TokList::default()];
        let mut depth = 0u32;
        loop {
            if self.peek(PeekMode::Any).is_none() {
                self.error(
                    codes::PP0005,
                    lparen,
                    "unterminated macro argument list (§22.5.1)",
                    parent,
                );
                return None;
            }
            let p = self.consume();
            self.absorb(TriviaKind::MacroUsage, &p, false);
            match p.tok.kind {
                TokenKind::Punct(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
                TokenKind::Punct(Punct::ApostropheLBrace) => depth += 1,
                TokenKind::Punct(Punct::RParen) if depth == 0 => return Some((args, p.tok.span)),
                TokenKind::Punct(Punct::RParen | Punct::RBracket | Punct::RBrace) => {
                    depth = depth.saturating_sub(1)
                }
                TokenKind::Punct(Punct::Comma) if depth == 0 => {
                    args.push(TokList::default());
                    continue;
                }
                _ => {}
            }
            let arg = args.last_mut().expect("arg");
            let mut t = p.tok;
            t.flags.remove(TokenFlags::AT_LINE_START);
            if arg.toks.is_empty() {
                // 実引数の前の空白は捨てる。
                t.flags.remove(TokenFlags::SPACE_BEFORE);
                arg.push(t, &[], None);
            } else {
                arg.push(t, &self.cur_triv, None);
            }
        }
    }

    /// 実引数を仮引数に結び付ける (§22.5.1)。誤りなら診断を出して `None`。
    fn bind_args(
        &mut self,
        def: &MacroDef,
        args: &[TokList],
        call_site: Span,
        parent: ExpnId,
    ) -> Option<Vec<Bound>> {
        let Some(params) = &def.params else {
            return Some(Vec::new());
        };
        let name = String::from_utf8_lossy(&def.name).into_owned();
        // `M()` は、仮引数が 0 個なら実引数 0 個、そうでなければ空の実引数 1 個。
        let n_args = if params.is_empty() && args.len() == 1 && args[0].toks.is_empty() {
            0
        } else {
            args.len()
        };
        if n_args > params.len() {
            self.error(
                codes::PP0002,
                call_site,
                format!(
                    "too many arguments to macro `{name}`: {n_args} given, {} expected (§22.5.1)",
                    params.len()
                ),
                parent,
            );
            return None;
        }
        let mut out = Vec::with_capacity(params.len());
        for (i, p) in params.iter().enumerate() {
            if i < n_args {
                if args[i].toks.is_empty() {
                    out.push(if p.default.is_some() {
                        Bound::Default
                    } else {
                        Bound::Empty
                    });
                } else {
                    out.push(Bound::Actual(i));
                }
            } else if p.default.is_some() {
                out.push(Bound::Default);
            } else {
                self.error(
                    codes::PP0003,
                    call_site,
                    format!(
                        "missing argument for parameter `{}` of macro `{name}`, which has no default (§22.5.1)",
                        String::from_utf8_lossy(&p.name)
                    ),
                    parent,
                );
                return None;
            }
        }
        Some(out)
    }

    /// 連結 ` `` ` (§22.5.1)。両側の綴りをつないで字句解析し直す。
    fn paste(&mut self, list: TokList, id: ExpnId) -> TokList {
        if !list
            .toks
            .iter()
            .any(|t| t.kind == TokenKind::Punct(Punct::MacroPaste))
        {
            return list;
        }
        let is_quote = |t: &XTok| {
            matches!(
                t.kind,
                TokenKind::Punct(Punct::MacroQuote | Punct::MacroEscapedQuote)
            )
        };
        let mut out = TokList::default();
        let mut i = 0;
        while i < list.toks.len() {
            let t = list.toks[i];
            if t.kind != TokenKind::Punct(Punct::MacroPaste) {
                out.push(t, list.trivia_of(&t), None);
                i += 1;
                continue;
            }
            // 右側 (連続する ` `` ` は 1 個とみなす)。
            let mut j = i + 1;
            while j < list.toks.len() && list.toks[j].kind == TokenKind::Punct(Punct::MacroPaste) {
                j += 1;
            }
            let right = list.toks.get(j).copied();
            i = j + 1;
            let Some(r) = right else { continue };
            let Some(l) = out.toks.last().copied() else {
                out.push(r, &[], None);
                continue;
            };
            if is_quote(&l) || is_quote(&r) || r.is_placemarker() {
                // 引用の記号とはつながない (区切りとして働くだけ)。空の右側は左側のまま。
                if !r.is_placemarker() || is_quote(&l) {
                    out.push(r, &[], None);
                }
                continue;
            }
            if l.is_placemarker() {
                let ltv: Vec<Trivia> = out.trivia_of(&l).to_vec();
                out.toks.pop();
                out.trivia.truncate(l.tv_start as usize);
                out.push(r, &ltv, None);
                continue;
            }
            let mut text = self.spelling(l.span).to_vec();
            text.extend_from_slice(self.spelling(r.span));
            if matches!(
                l.kind,
                TokenKind::IntBase | TokenKind::IntDigits | TokenKind::Punct(Punct::Apostrophe)
            ) {
                // 基数の後ろの桁 (`'h``v` の `v` が `1f` や `1?0`) は、字句解析器が桁と知らずに複数の
                // トークンに切っている。元のテキストで続いている分は 1 つの桁の並びとしてつなぐ (§5.7.1)。
                let mut end = r.span;
                while let Some(n) = list.toks.get(i)
                    && n.span.file == end.file
                    && n.span.lo == end.hi
                    && n.tv_len == 0
                    && matches!(
                        n.kind,
                        TokenKind::Ident
                            | TokenKind::UnsizedDecimal
                            | TokenKind::RealLit
                            | TokenKind::TimeLit
                            | TokenKind::Punct(Punct::Question)
                    )
                {
                    text.extend_from_slice(self.spelling(n.span));
                    end = n.span;
                    i += 1;
                }
            }
            let ltv: Vec<Trivia> = out.trivia_of(&l).to_vec();
            out.toks.pop();
            out.trivia.truncate(l.tv_start as usize);
            let new = self.relex(&text, id);
            for (k, nt) in new.toks.iter().enumerate() {
                let mut nt = *nt;
                if k == 0 {
                    nt.flags = keep_flags(l.flags, TokenFlags::SPACE_BEFORE)
                        | keep_flags(nt.flags, TokenFlags::MALFORMED);
                    out.push(nt, &ltv, None);
                } else {
                    out.push(nt, new.trivia_of(&new.toks[k]), None);
                }
            }
        }
        out
    }

    /// 文字列化 `` `"...`" `` (§22.5.1)。
    fn stringify(&mut self, list: TokList, id: ExpnId) -> TokList {
        if !list.toks.iter().any(|t| {
            matches!(
                t.kind,
                TokenKind::Punct(Punct::MacroQuote | Punct::MacroEscapedQuote)
            )
        }) {
            return list;
        }
        let mut out = TokList::default();
        let mut i = 0;
        while i < list.toks.len() {
            let t = list.toks[i];
            match t.kind {
                TokenKind::Punct(Punct::MacroQuote) => {
                    let Some(j) = (i + 1..list.toks.len())
                        .find(|&k| list.toks[k].kind == TokenKind::Punct(Punct::MacroQuote))
                    else {
                        self.error(
                            codes::PP0026,
                            t.span,
                            "unterminated `\" in macro text (§22.5.1)",
                            id,
                        );
                        i += 1;
                        continue;
                    };
                    let mut inner = TokList::default();
                    for k in i + 1..j {
                        let x = list.toks[k];
                        if !x.is_placemarker() {
                            inner.push(x, list.trivia_of(&x), None);
                        }
                    }
                    let items = self.expand_inner(inner, id, t.span);
                    let mut text = vec![b'"'];
                    for (x, tv) in &items {
                        for tr in tv {
                            match tr.kind {
                                TriviaKind::Whitespace => {
                                    text.extend_from_slice(self.spelling(tr.span))
                                }
                                TriviaKind::Newline
                                | TriviaKind::LineContinuation
                                | TriviaKind::LineComment
                                | TriviaKind::BlockComment => text.push(b' '),
                                _ => {}
                            }
                        }
                        if x.kind == TokenKind::Punct(Punct::MacroEscapedQuote) {
                            text.extend_from_slice(b"\\\"");
                        } else {
                            for &b in self.spelling(x.span) {
                                text.push(if b == b'\n' || b == b'\r' { b' ' } else { b });
                            }
                        }
                    }
                    text.push(b'"');
                    let new = self.relex(&text, id);
                    for (k, nt) in new.toks.iter().enumerate() {
                        let mut nt = *nt;
                        if k == 0 {
                            nt.flags = keep_flags(t.flags, TokenFlags::SPACE_BEFORE);
                            out.push(nt, list.trivia_of(&t), None);
                        } else {
                            out.push(nt, new.trivia_of(&new.toks[k]), None);
                        }
                    }
                    i = j + 1;
                }
                TokenKind::Punct(Punct::MacroEscapedQuote) => {
                    self.error(
                        codes::PP0026,
                        t.span,
                        "`\\`\" is only allowed inside `\"...`\" (§22.5.1)",
                        id,
                    );
                    i += 1;
                }
                _ => {
                    out.push(t, list.trivia_of(&t), None);
                    i += 1;
                }
            }
        }
        out
    }

    /// `` `"...`" `` の中身の埋め込みマクロを展開する。戻り値は (トークン、先行トリビア) の列。
    fn expand_inner(&mut self, inner: TokList, id: ExpnId, at: Span) -> Vec<(XTok, Vec<Trivia>)> {
        let has_macro = inner.toks.iter().any(|t| {
            t.kind == TokenKind::MacroUsage
                || (t.kind == TokenKind::Directive
                    && matches!(
                        directive_kind(&self.spelling(t.span)[1..]),
                        Some(DirectiveKind::File | DirectiveKind::LineMacro)
                    ))
        });
        if !has_macro || self.stringify_depth >= MAX_STRINGIFY_DEPTH {
            if has_macro {
                self.error(
                    codes::PP0028,
                    at,
                    format!(
                        "macros inside `\"...`\" nested too deeply (more than {MAX_STRINGIFY_DEPTH}); not expanded"
                    ),
                    id,
                );
            }
            return inner
                .toks
                .iter()
                .map(|t| (*t, inner.trivia_of(t).to_vec()))
                .collect();
        }
        self.stringify_depth += 1;
        self.frames.push(crate::engine::Frame {
            kind: FrameKind::Barrier,
            list: TokList::default(),
            pos: 0,
        });
        self.frames.push(crate::engine::Frame {
            kind: FrameKind::Expn(id),
            list: inner,
            pos: 0,
        });
        let base = self.pending.len();
        let mut res = Vec::new();
        while let Some(o) = self.next_out() {
            let tv: Vec<Trivia> = self.pending.drain(base..).collect();
            res.push((XTok::new(o.kind, o.span, o.flags, X_DECIDED), tv));
        }
        self.pending.truncate(base);
        while let Some(f) = self.frames.pop() {
            if matches!(f.kind, FrameKind::Barrier) {
                break;
            }
        }
        self.stringify_depth -= 1;
        res
    }

    /// `` `__FILE__``/`` `__LINE__`` なら `true` (§22.13)。
    pub(crate) fn is_builtin(&self, p: &Pulled) -> bool {
        matches!(
            directive_kind(&self.spelling(p.tok.span)[1..]),
            Some(DirectiveKind::File | DirectiveKind::LineMacro)
        )
    }

    /// `` `__FILE__`` と `` `__LINE__`` (§22.13)。使用位置 (展開の中なら最上位の展開の使用位置) の、
    /// `` `line`` を反映したファイル名と行番号にする。
    pub(crate) fn builtin(&mut self, p: Pulled, kind: DirectiveKind) {
        self.absorb(TriviaKind::MacroUsage, &p, true);
        let anchor = match p.src {
            Src::File { .. } => p.tok.span,
            Src::Expn(e) => {
                let top = self.out.expn_info[e.index()].top;
                self.out.expansions[top].call_site
            }
        };
        let loc = self.sm.presented_location(anchor.file, anchor.lo);
        let text = if kind == DirectiveKind::LineMacro {
            loc.pos.line.to_string().into_bytes()
        } else {
            let mut s = vec![b'"'];
            for c in loc.file_name.bytes() {
                if c == b'"' || c == b'\\' {
                    s.push(b'\\');
                }
                s.push(c);
            }
            s.push(b'"');
            s
        };
        let id = match p.src {
            Src::Expn(e) => e,
            Src::File { .. } => self.new_expansion(
                Expansion {
                    macro_name: p.tok.span,
                    call_site: p.tok.span,
                    def_site: p.tok.span,
                    parent: ExpnId::NONE,
                },
                1,
            ),
        };
        let mut list = self.relex(&text, id);
        if let Some(t) = list.toks.first_mut() {
            t.flags = keep_flags(p.tok.flags, TokenFlags::SPACE_BEFORE);
        }
        self.pop_exhausted_expansions();
        self.frames.push(crate::engine::Frame {
            kind: FrameKind::Expn(id),
            list,
            pos: 0,
        });
    }
}

/// 本体に実引数を代入する。トリビアの展開 ID は `id` にする。空の実引数は目印 (placemarker) にする。
fn substitute(def: &Rc<MacroDef>, args: &[TokList], bound: &[Bound], id: ExpnId) -> TokList {
    let mut out = TokList::default();
    let params = def.params.as_deref().unwrap_or(&[]);
    for (k, t) in def.body.toks.iter().enumerate() {
        let tv = def.body.trivia_of(t);
        let f = def.formal_of[k];
        if f == u32::MAX {
            out.push(*t, tv, Some(id));
            continue;
        }
        let f = f as usize;
        let src: Option<&TokList> = match bound.get(f) {
            Some(Bound::Actual(i)) => Some(&args[*i]),
            Some(Bound::Default) => params[f].default.as_ref(),
            _ => None,
        };
        match src {
            Some(l) if !l.toks.is_empty() => {
                for (m, a) in l.toks.iter().enumerate() {
                    let mut a = *a;
                    a.flags.remove(TokenFlags::AT_LINE_START);
                    if m == 0 {
                        a.flags.remove(TokenFlags::SPACE_BEFORE);
                        a.flags |= keep_flags(t.flags, TokenFlags::SPACE_BEFORE);
                        out.push(a, tv, Some(id));
                    } else {
                        out.push(a, l.trivia_of(&l.toks[m]), Some(id));
                    }
                }
            }
            _ => {
                let mut pm = XTok::new(TokenKind::Unknown, t.span, t.flags, X_PLACEMARKER);
                pm.span = Span::new(t.span.file, t.span.lo, t.span.lo);
                out.push(pm, tv, Some(id));
            }
        }
    }
    out
}
