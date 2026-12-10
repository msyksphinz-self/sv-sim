//! テストの補助: ソース文字列から preproc → parse → sema の lowering → エラボ → mirgen (インスタンス側)
//! まで通す (svsim-elab の tests/common を写したもの。driver には依存しない、R-11)。

#![allow(dead_code)]

use svsim_common::diag::{DiagSink, Diagnostic, Severity};
use svsim_common::source::{FileOrigin, SourceMap};
use svsim_common::{Interner, Symbol};
use svsim_elab::{ElabDesign, ElabOptions, InstId, NoResolver, elaborate_with};
use svsim_mir::{LocalSigId, MirDesign, SignalId};
use svsim_mir::{TimeExp, Timescale};
use svsim_mirgen::design::{Generated, generate_instances};
use svsim_preproc::{DefaultNettype, DirectiveState, PreprocOptions, Preprocessor};
use svsim_sema::hir::{DeclId, ModuleDirectives, NetKind, NetTypeOrNone, UnconnectedDrive};
use svsim_sema::lower::{DirectiveTable, FileInput, lower_design};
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

/// エラボと mirgen の結果。
pub struct Gen {
    pub sm: SourceMap,
    pub interner: Interner,
    /// エラボが成功したら設計。
    pub design: Option<ElabDesign>,
    /// lowering とエラボの診断 (位置順)。
    pub front_diags: Vec<Diagnostic>,
    /// mirgen の結果 (前段にエラーが無いときだけ作る)。
    pub gen_: Option<Generated>,
    /// mirgen の診断 (位置順)。
    pub gen_diags: Vec<Diagnostic>,
    /// mirgen (`generate_instances`) だけの時間。
    pub gen_time: std::time::Duration,
}

/// 複数のファイルをエラボして mirgen (インスタンス側) を通す。
pub fn gen_files(files: &[(&str, &str)], opts: &ElabOptions) -> Gen {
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
    let design = elaborate_with(hir, &mut interner, opts, &mut NoResolver, &mut fd);
    let mut gd = DiagSink::new();
    let t0 = std::time::Instant::now();
    let gen_ = if fd.has_errors() {
        None
    } else {
        design
            .as_ref()
            .and_then(|d| generate_instances(d, &mut interner, &mut gd))
    };
    let gen_time = t0.elapsed();
    Gen {
        gen_time,
        sm,
        interner,
        design,
        front_diags: fd.into_sorted(),
        gen_,
        gen_diags: gd.into_sorted(),
    }
}

/// 1 ファイルを通す。
pub fn gen_src(src: &str) -> Gen {
    gen_files(&[("t.v", src)], &ElabOptions::default())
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

impl Gen {
    /// 全診断の表示。
    pub fn dump(&self) -> String {
        format!(
            "front:\n{}\nmirgen:\n{}",
            dump(&self.front_diags),
            dump(&self.gen_diags)
        )
    }

    /// 前段のエラーが無いこと (警告はよい)。
    pub fn front_ok(&self) -> bool {
        !self
            .front_diags
            .iter()
            .any(|d| d.severity == Severity::Error)
    }

    /// 生成した結果 (無ければ診断を表示して落ちる)。
    pub fn g(&self) -> &Generated {
        self.gen_
            .as_ref()
            .unwrap_or_else(|| panic!("no MIR:\n{}", self.dump()))
    }

    /// MIR の設計。
    pub fn d(&self) -> &MirDesign {
        &self.g().design
    }

    /// エラボの設計。
    pub fn e(&self) -> &ElabDesign {
        self.design.as_ref().expect("elab design")
    }

    /// 名前。
    pub fn s(&self, sym: Symbol) -> &str {
        self.interner.resolve(sym)
    }

    /// 階層名でインスタンスを引く。
    pub fn inst(&self, hier: &str) -> InstId {
        self.e()
            .insts
            .iter_enumerated()
            .find(|(_, i)| i.hier_name == hier)
            .map(|(id, _)| id)
            .unwrap_or_else(|| panic!("no instance {hier}"))
    }

    /// インスタンスのモジュールの宣言 `name`。
    pub fn decl(&self, inst: InstId, name: &str) -> DeclId {
        let e = self.e();
        let m = &e.hir.modules[e.spec_of(inst).module];
        m.decls
            .iter_enumerated()
            .find(|(_, d)| self.interner.resolve(d.name) == name)
            .map(|(id, _)| id)
            .unwrap_or_else(|| panic!("no decl {name}"))
    }

    /// インスタンス `hier` の宣言 `name` の局所番号。
    pub fn slot(&self, hier: &str, name: &str) -> LocalSigId {
        let i = self.inst(hier);
        let d = self.decl(i, name);
        self.g().maps[self.d().insts[i].spec]
            .decl_slot(d)
            .unwrap_or_else(|| panic!("{name} has no slot"))
    }

    /// インスタンス `hier` の宣言 `name` の実体の信号。
    pub fn sig(&self, hier: &str, name: &str) -> SignalId {
        let i = self.inst(hier);
        self.d().slot(i, self.slot(hier, name)).sig
    }

    /// 検証器を走らせ、誤りが無いことを確かめる。
    pub fn assert_verified(&self) {
        if let Err(es) = svsim_mir::verify(self.d()) {
            let v: Vec<String> = es.iter().map(|e| e.to_string()).collect();
            panic!("verify errors:\n{}", v.join("\n"));
        }
    }
}

impl Gen {
    /// 本体側 (M1-T14c) まで通す。前段に誤りが無ければ、本体側の診断 (位置順) を返す。
    pub fn gen_bodies(&mut self) -> Option<Vec<Diagnostic>> {
        let design = self.design.as_ref()?;
        let g = self.gen_.as_mut()?;
        let mut d = DiagSink::new();
        svsim_mirgen::body::generate_bodies(g, design, &mut d);
        let v = d.into_sorted();
        self.gen_diags.extend(v.iter().cloned());
        Some(v)
    }
}

/// 1 ファイルを本体側まで通す (本体側の診断にエラーがあれば落ちる)。
pub fn gen_full(src: &str) -> Gen {
    let mut g = gen_src(src);
    if g.gen_.is_none() {
        panic!("no MIR:\n{}", g.dump());
    }
    let ds = g.gen_bodies().expect("bodies");
    if ds.iter().any(|d| d.severity == Severity::Error) {
        panic!("body errors:\n{}", g.dump());
    }
    g
}

/// 本体まで作った MIR をインタプリタで実行し、標準出力を返す。
pub fn run_design(g: &Gen, plusargs: &[String]) -> (String, svsim_runtime::SimResult) {
    let design = std::sync::Arc::new(g.d().clone());
    let sink = svsim_runtime::MemorySink::new();
    let opts = svsim_runtime::SimOptions {
        fuel: 200_000_000,
        plusargs: plusargs.to_vec(),
        ..svsim_runtime::SimOptions::default()
    };
    let mut sim = svsim_runtime::Simulation::new(
        design,
        svsim_interp::exec::Interp::default(),
        opts,
        Box::new(sink.clone()),
    );
    sim.set_interner(std::sync::Arc::new(g.interner.clone()));
    let r = sim.run();
    (sink.stdout_string(), r)
}
