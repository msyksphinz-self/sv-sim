//! テストの補助: ソース文字列から preproc → parse → sema の lowering → エラボまで通す
//! (plan.md §13.3 T10/T12: svsim_preproc と svsim_syntax::parse_file を直接呼ぶ。driver には依存しない、R-11)。

#![allow(dead_code)]

use std::sync::Arc;

use svsim_common::Interner;
use svsim_common::diag::{DiagSink, Diagnostic, Severity};
use svsim_common::source::{FileOrigin, SourceMap};
use svsim_elab::{ElabDesign, ElabOptions, InstId, ModuleResolver, NoResolver, elaborate_with};
use svsim_mir::{TimeExp, Timescale};
use svsim_preproc::{DefaultNettype, DirectiveState, PreprocOptions, Preprocessor};
use svsim_sema::hir::{
    DeclId, Hir, ModuleDef, ModuleDirectives, NetKind, NetTypeOrNone, UnconnectedDrive,
};
use svsim_sema::lower::{DirectiveTable, FileInput, lower_design, lower_into};
use svsim_syntax::parser::{ParseOptions, PreprocessedTokens, parse_file};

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

/// パース済みのファイル群 (lowering の入力)。
pub struct Parsed {
    pub trees: Vec<svsim_syntax::cst::SyntaxTree>,
    pub tables: Vec<DirectiveTable>,
}

/// `files` を `sm` に足してプリプロセスとパースを行う (マクロはファイルをまたいで有効)。
pub fn parse_into(sm: &mut SourceMap, diags: &mut DiagSink, files: &[(&str, &str)]) -> Parsed {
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
        let mut pp = Preprocessor::new(PreprocOptions::default(), sm, diags);
        for f in &ids {
            outs.push(pp.process_source(*f));
        }
    }
    let mut trees = Vec::new();
    let mut tables = Vec::new();
    for o in &outs {
        trees.push(parse_file(
            PreprocessedTokens {
                file: o.file,
                tokens: &o.tokens,
            },
            &ParseOptions::default(),
            diags,
        ));
        let ents = o.directive_state.entries();
        let mut tab = DirectiveTable::new(conv_state(&ents[0].1));
        for (i, st) in &ents[1..] {
            tab.push(*i, conv_state(st));
        }
        tables.push(tab);
    }
    Parsed { trees, tables }
}

/// エラボの結果。
pub struct Elab {
    pub sm: SourceMap,
    pub interner: Interner,
    /// エラボが成功したら設計。
    pub design: Option<ElabDesign>,
    /// lowering までの診断 (位置順)。
    pub front_diags: Vec<Diagnostic>,
    /// エラボの診断 (位置順)。
    pub diags: Vec<Diagnostic>,
}

/// `-y`/`-v` の代わりに、名前 → ソースの表からモジュールを読むフック (テスト用)。
pub struct MapResolver {
    pub sm: SourceMap,
    pub lib: Vec<(String, String)>,
    pub asked: Vec<String>,
}

impl ModuleResolver for MapResolver {
    fn resolve(
        &mut self,
        name: &str,
        hir: &mut Hir,
        interner: &mut Interner,
        diags: &mut DiagSink,
    ) -> bool {
        self.asked.push(name.to_owned());
        let Some((_, src)) = self.lib.iter().find(|(n, _)| n == name) else {
            return false;
        };
        let src = src.clone();
        let p = parse_into(&mut self.sm, diags, &[(&format!("{name}.v"), &src)]);
        let inputs: Vec<FileInput<'_>> = p
            .trees
            .iter()
            .zip(&p.tables)
            .map(|(tree, directives)| FileInput { tree, directives })
            .collect();
        lower_into(hir, &inputs, &self.sm, interner, diags);
        true
    }
}

/// 1 ファイルをエラボする。
pub fn elab(src: &str) -> Elab {
    elab_files(&[("t.v", src)], &ElabOptions::default())
}

/// 設定付きで 1 ファイルをエラボする。
pub fn elab_opts(src: &str, opts: &ElabOptions) -> Elab {
    elab_files(&[("t.v", src)], opts)
}

/// 複数のファイルをエラボする。
pub fn elab_files(files: &[(&str, &str)], opts: &ElabOptions) -> Elab {
    elab_with(files, opts, &mut NoResolver)
}

/// フック付きでエラボする。
pub fn elab_with<R: ModuleResolver>(
    files: &[(&str, &str)],
    opts: &ElabOptions,
    resolver: &mut R,
) -> Elab {
    let mut sm = SourceMap::new();
    let mut fd = DiagSink::new();
    let p = parse_into(&mut sm, &mut fd, files);
    let inputs: Vec<FileInput<'_>> = p
        .trees
        .iter()
        .zip(&p.tables)
        .map(|(tree, directives)| FileInput { tree, directives })
        .collect();
    let mut interner = Interner::new();
    let hir = lower_design(&inputs, &sm, &mut interner, &mut fd);
    let mut ed = DiagSink::new();
    let design = elaborate_with(hir, &mut interner, opts, resolver, &mut ed);
    Elab {
        sm,
        interner,
        design,
        front_diags: fd.into_sorted(),
        diags: ed.into_sorted(),
    }
}

/// HIR を作ってから `elaborate` (フックなし、`Arc<Hir>` 版) を呼ぶ。
pub fn elab_arc(src: &str, opts: &ElabOptions) -> Elab {
    let mut sm = SourceMap::new();
    let mut fd = DiagSink::new();
    let p = parse_into(&mut sm, &mut fd, &[("t.v", src)]);
    let inputs: Vec<FileInput<'_>> = p
        .trees
        .iter()
        .zip(&p.tables)
        .map(|(tree, directives)| FileInput { tree, directives })
        .collect();
    let mut interner = Interner::new();
    let hir = lower_design(&inputs, &sm, &mut interner, &mut fd);
    let mut ed = DiagSink::new();
    let design = svsim_elab::elaborate(Arc::new(hir), &interner, opts, &mut ed);
    Elab {
        sm,
        interner,
        design,
        front_diags: fd.into_sorted(),
        diags: ed.into_sorted(),
    }
}

fn dump(ds: &[Diagnostic]) -> String {
    ds.iter()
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

impl Elab {
    /// エラボの診断のコード。
    pub fn codes(&self) -> Vec<&'static str> {
        self.diags
            .iter()
            .map(|d| d.code.map_or("-", |c| c.0))
            .collect()
    }

    /// エラボのエラーのコード。
    pub fn errors(&self) -> Vec<&'static str> {
        self.diags
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| d.code.map_or("-", |c| c.0))
            .collect()
    }

    /// 全診断の表示。
    pub fn dump(&self) -> String {
        format!(
            "front:\n{}\nelab:\n{}",
            dump(&self.front_diags),
            dump(&self.diags)
        )
    }

    /// 前段にもエラボにも診断が無く、設計ができたこと。
    pub fn assert_clean(&self) -> &ElabDesign {
        assert!(
            self.front_diags.is_empty() && self.diags.is_empty(),
            "unexpected diagnostics:\n{}",
            self.dump()
        );
        self.design.as_ref().expect("design")
    }

    /// 前段に診断が無いこと (エラボの診断はあってよい)。
    pub fn assert_front_clean(&self) {
        assert!(
            self.front_diags.is_empty(),
            "unexpected front diagnostics:\n{}",
            self.dump()
        );
    }

    /// コード `code` の診断があること。
    pub fn assert_has(&self, code: &str) {
        assert!(
            self.codes().contains(&code),
            "expected {code}, got:\n{}",
            self.dump()
        );
    }

    /// 設計。
    pub fn d(&self) -> &ElabDesign {
        self.design
            .as_ref()
            .unwrap_or_else(|| panic!("no design:\n{}", self.dump()))
    }

    /// 名前。
    pub fn s(&self, sym: svsim_common::Symbol) -> &str {
        self.interner.resolve(sym)
    }

    /// 階層名でインスタンスを引く。
    pub fn inst(&self, hier: &str) -> InstId {
        let d = self.d();
        d.insts
            .iter_enumerated()
            .find(|(_, i)| i.hier_name == hier)
            .map(|(id, _)| id)
            .unwrap_or_else(|| panic!("no instance {hier}"))
    }

    /// インスタンスのモジュール。
    pub fn module_of(&self, inst: InstId) -> &ModuleDef {
        let d = self.d();
        &d.hir.modules[d.spec_of(inst).module]
    }

    /// インスタンス `inst` のモジュールの宣言 `name`。
    pub fn decl(&self, inst: InstId, name: &str) -> DeclId {
        let m = self.module_of(inst);
        m.decls
            .iter_enumerated()
            .find(|(_, d)| self.interner.resolve(d.name) == name)
            .map(|(id, _)| id)
            .unwrap_or_else(|| panic!("no decl {name}"))
    }

    /// インスタンスの階層名の一覧 (前順)。
    pub fn hier_names(&self) -> Vec<String> {
        self.d().insts.iter().map(|i| i.hier_name.clone()).collect()
    }

    /// パラメータの値 (整数)。
    pub fn param(&self, inst: InstId, name: &str) -> i64 {
        let d = self.decl(inst, name);
        self.d()
            .spec_of(inst)
            .typed
            .param_value(d)
            .and_then(|v| v.to_i64())
            .expect("integer parameter")
    }
}

/// lowering まで (エラボを別のスレッドで測るため)。前段の診断が無いことを確かめる。
pub fn lower_only(src: &str) -> (Interner, Hir) {
    let mut sm = SourceMap::new();
    let mut fd = DiagSink::new();
    let p = parse_into(&mut sm, &mut fd, &[("t.v", src)]);
    let inputs: Vec<FileInput<'_>> = p
        .trees
        .iter()
        .zip(&p.tables)
        .map(|(tree, directives)| FileInput { tree, directives })
        .collect();
    let mut interner = Interner::new();
    let hir = lower_design(&inputs, &sm, &mut interner, &mut fd);
    assert!(fd.is_empty(), "{}", dump(&fd.into_sorted()));
    (interner, hir)
}
