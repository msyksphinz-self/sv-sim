//! lower_*.rs のテストの補助: ソース文字列から preproc → parse → sema の lowering まで通す
//! (plan.md §13.3 T10: svsim_preproc と svsim_syntax::parse_file を直接呼ぶ。driver には依存しない、R-11)。

#![allow(dead_code)]

use svsim_common::Interner;
use svsim_common::diag::{DiagSink, Diagnostic, Severity};
use svsim_common::source::{FileOrigin, SourceMap};
use svsim_mir::{TimeExp, Timescale};
use svsim_preproc::{DefaultNettype, DirectiveState, PreprocOptions, Preprocessor};
use svsim_sema::hir::{
    Decl, DeclId, Expr, ExprId, ExprKind, Hir, ModuleDef, ModuleDirectives, NetKind, NetTypeOrNone,
    Stmt, StmtId, UnconnectedDrive,
};
use svsim_sema::lower::{DirectiveTable, FileInput, lower_design};
use svsim_syntax::cst::SyntaxTree;
use svsim_syntax::parser::{ParseOptions, PreprocessedTokens, parse_file};

/// lowering の結果。
pub struct Lowered {
    pub sm: SourceMap,
    pub interner: Interner,
    pub hir: Hir,
    /// プリプロセッサ・パーサ・sema の全診断。
    pub diags: Vec<Diagnostic>,
}

fn conv_state(s: &DirectiveState) -> ModuleDirectives {
    let net = |n: DefaultNettype| match n {
        DefaultNettype::Wire => NetTypeOrNone::Net(NetKind::Wire),
        DefaultNettype::Tri => NetTypeOrNone::Net(NetKind::Tri),
        DefaultNettype::Tri0 => NetTypeOrNone::Net(NetKind::Tri0),
        DefaultNettype::Tri1 => NetTypeOrNone::Net(NetKind::Tri1),
        DefaultNettype::Wand => NetTypeOrNone::Net(NetKind::Wand),
        DefaultNettype::Triand => NetTypeOrNone::Net(NetKind::Triand),
        DefaultNettype::Wor => NetTypeOrNone::Net(NetKind::Wor),
        DefaultNettype::Trior => NetTypeOrNone::Net(NetKind::Trior),
        DefaultNettype::Trireg => NetTypeOrNone::Net(NetKind::Trireg),
        DefaultNettype::Uwire => NetTypeOrNone::Net(NetKind::Uwire),
        DefaultNettype::None => NetTypeOrNone::None,
    };
    ModuleDirectives {
        timescale: s.timescale.map(|t| Timescale {
            unit: TimeExp(t.unit.exponent()),
            precision: TimeExp(t.precision.exponent()),
        }),
        default_nettype: net(s.default_nettype),
        celldefine: s.celldefine,
        unconnected_drive: s.unconnected_drive.map(|u| match u {
            svsim_preproc::UnconnectedDrive::Pull0 => UnconnectedDrive::Pull0,
            svsim_preproc::UnconnectedDrive::Pull1 => UnconnectedDrive::Pull1,
        }),
    }
}

/// `t.v` (Verilog-2005 のキーワード表) として lowering する。
pub fn lower(src: &str) -> Lowered {
    lower_files(&[("t.v", src)])
}

/// 複数のファイルを順に lowering する (マクロはファイルをまたいで有効)。
pub fn lower_files(files: &[(&str, &str)]) -> Lowered {
    parse_files(files).lower()
}

/// パースまで済ませたもの (lowering だけを別のスレッドで測るため。スレッドに送れる)。
pub struct Parsed {
    pub sm: SourceMap,
    pub trees: Vec<SyntaxTree>,
    pub tables: Vec<DirectiveTable>,
    pub diags: DiagSink,
}

/// プリプロセスとパースだけを行う。
pub fn parse_files(files: &[(&str, &str)]) -> Parsed {
    let mut sm = SourceMap::new();
    let mut diags = DiagSink::new();
    let ids: Vec<_> = files
        .iter()
        .map(|(n, s)| {
            sm.add_file(
                FileOrigin::Virtual {
                    name: (*n).to_owned(),
                },
                s.as_bytes().to_vec(),
            )
        })
        .collect();
    let mut outs = Vec::new();
    {
        let mut pp = Preprocessor::new(PreprocOptions::default(), &mut sm, &mut diags);
        for f in &ids {
            outs.push(pp.process_source(*f));
        }
    }
    let mut trees = Vec::new();
    let mut tables = Vec::new();
    for o in &outs {
        let t = parse_file(
            PreprocessedTokens {
                file: o.file,
                tokens: &o.tokens,
            },
            &ParseOptions::default(),
            &mut diags,
        );
        trees.push(t);
        let ents = o.directive_state.entries();
        let mut tab = DirectiveTable::new(conv_state(&ents[0].1));
        for (i, st) in &ents[1..] {
            tab.push(*i, conv_state(st));
        }
        tables.push(tab);
    }
    Parsed {
        sm,
        trees,
        tables,
        diags,
    }
}

impl Parsed {
    /// lowering する。
    pub fn lower(self) -> Lowered {
        let Parsed {
            sm,
            trees,
            tables,
            mut diags,
        } = self;
        let inputs: Vec<FileInput<'_>> = trees
            .iter()
            .zip(&tables)
            .map(|(tree, directives)| FileInput { tree, directives })
            .collect();
        let mut interner = Interner::new();
        let hir = lower_design(&inputs, &sm, &mut interner, &mut diags);
        Lowered {
            sm,
            interner,
            hir,
            diags: diags.into_sorted(),
        }
    }
}

impl Lowered {
    /// 診断のコード (出現順ではなく位置順)。
    pub fn codes(&self) -> Vec<&'static str> {
        self.diags
            .iter()
            .map(|d| d.code.map_or("-", |c| c.0))
            .collect()
    }

    /// エラーの診断のコード。
    pub fn errors(&self) -> Vec<&'static str> {
        self.diags
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| d.code.map_or("-", |c| c.0))
            .collect()
    }

    /// 診断を 1 行ずつの文字列に (失敗時の表示用)。
    pub fn dump_diags(&self) -> String {
        self.diags
            .iter()
            .map(|d| {
                format!(
                    "{:?} {}: {}",
                    d.code.map(|c| c.0),
                    d.severity.as_str(),
                    d.message
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// 診断が無いこと。
    pub fn assert_clean(&self) {
        assert!(
            self.diags.is_empty(),
            "unexpected diagnostics:\n{}",
            self.dump_diags()
        );
    }

    /// コード `code` の診断があること。
    pub fn assert_has(&self, code: &str) {
        assert!(
            self.codes().contains(&code),
            "expected {code}, got:\n{}",
            self.dump_diags()
        );
    }

    /// コード `code` の診断が無いこと。
    pub fn assert_not(&self, code: &str) {
        assert!(
            !self.codes().contains(&code),
            "unexpected {code}:\n{}",
            self.dump_diags()
        );
    }

    /// 名前でモジュールを引く。
    pub fn module(&self, name: &str) -> &ModuleDef {
        let s = self.interner.get(name).expect("no such symbol");
        let id = self.hir.module_by_name(s).expect("no such module");
        &self.hir.modules[id]
    }

    /// 名前の文字列。
    pub fn name(&self, s: svsim_common::Symbol) -> &str {
        self.interner.resolve(s)
    }

    /// モジュール `m` のスコープ全体から名前 `n` の宣言を探す (最初のもの)。
    pub fn decl<'a>(&self, m: &'a ModuleDef, n: &str) -> (DeclId, &'a Decl) {
        m.decls
            .iter_enumerated()
            .find(|(_, d)| self.interner.resolve(d.name) == n)
            .unwrap_or_else(|| panic!("no decl {n}"))
    }
}

/// 式。
pub fn ex(m: &ModuleDef, e: ExprId) -> &Expr {
    &m.exprs[e]
}

/// 式の種類。
pub fn ek(m: &ModuleDef, e: ExprId) -> &ExprKind {
    &m.exprs[e].kind
}

/// 文。
pub fn st(m: &ModuleDef, s: StmtId) -> &Stmt {
    &m.stmts[s]
}
