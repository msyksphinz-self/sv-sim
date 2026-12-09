//! モジュールの解決と `-y`/`-v` のフック (plan.md §4.5 段階 1、§7.1)。

use svsim_common::diag::{DiagSink, Diagnostic, Label};
use svsim_common::intern::{Interner, Symbol};
use svsim_common::{Idx, IndexVec};
use svsim_sema::codes as sm;
use svsim_sema::hir::{Hir, ModuleId};

/// `-y`/`-v` で、HIR に無いモジュールを探して足すフック (driver が実装する。plan.md §4.5)。
pub trait ModuleResolver {
    /// モジュール `name` を探し、見つかればそのファイルを読んで `hir` に足す
    /// (`svsim_sema::lower::lower_into` を使う。同じファイルの他のモジュールも足してよい)。
    /// 足したら `true`。読み込み・パース・lowering の診断は `diags` に出す。
    /// 同じ名前では 1 回しか呼ばない。
    fn resolve(
        &mut self,
        name: &str,
        hir: &mut Hir,
        interner: &mut Interner,
        diags: &mut DiagSink,
    ) -> bool;
}

/// 何も探さない [`ModuleResolver`]。
#[derive(Clone, Copy, Debug, Default)]
pub struct NoResolver;

impl ModuleResolver for NoResolver {
    fn resolve(&mut self, _: &str, _: &mut Hir, _: &mut Interner, _: &mut DiagSink) -> bool {
        false
    }
}

/// 設計で辿りうるインスタンスのモジュール名を解決し、HIR に無いものをフックで探して足す。
///
/// 辿り始めるのは、`tops` が空なら HIR の全モジュール、空でなければその名前のモジュール (無ければ
/// フックで探す)。フックで足したモジュールの中のインスタンスと、フックで足したモジュールの
/// インスタンスを、UDP の形 (名前なし・遅延・強度) でないか検査する (`SM0011`。sema の
/// `check_instance_forms` は、lowering の時点で HIR にあったモジュール同士の分だけを検査済み)。
///
/// 戻り値は、モジュールごとの「フックで足した (ライブラリの) モジュール」の印 (`ModuleId` の添字)。
/// 見つからないモジュール名はここでは診断しない (段階 1 で、辿ったインスタンスについて `EL0001`)。
pub fn resolve_modules(
    hir: &mut Hir,
    interner: &mut Interner,
    tops: &[String],
    resolver: &mut dyn ModuleResolver,
    diags: &mut DiagSink,
) -> Vec<bool> {
    let n0 = hir.modules.len();
    let mut tried: Vec<Symbol> = Vec::new();
    let mut scanned: Vec<bool> = vec![false; n0];
    let mut work: Vec<ModuleId> = Vec::new();

    // フックを呼ぶ (同じ名前は 1 回)。見つかったモジュールを返す。
    let mut ask = |name: Symbol,
                   hir: &mut Hir,
                   interner: &mut Interner,
                   diags: &mut DiagSink,
                   tried: &mut Vec<Symbol>|
     -> Option<ModuleId> {
        if let Some(m) = hir.module_by_name(name) {
            return Some(m);
        }
        if tried.contains(&name) {
            return None;
        }
        tried.push(name);
        let s = interner.resolve(name).to_owned();
        if resolver.resolve(&s, hir, interner, diags) {
            hir.module_by_name(name)
        } else {
            None
        }
    };

    if tops.is_empty() {
        work.extend((0..n0).rev().map(ModuleId::new));
    } else {
        for t in tops.iter().rev() {
            let sym = interner.intern(t);
            if let Some(m) = ask(sym, hir, interner, diags, &mut tried) {
                work.push(m);
            }
        }
    }

    while let Some(m) = work.pop() {
        if scanned.len() < hir.modules.len() {
            scanned.resize(hir.modules.len(), false);
        }
        if scanned[m.index()] {
            continue;
        }
        scanned[m.index()] = true;
        let n_inst = hir.modules[m].instances.len();
        for k in 0..n_inst {
            let name = hir.modules[m].instances[k].module;
            if let Some(c) = ask(name, hir, interner, diags, &mut tried) {
                if scanned.len() < hir.modules.len() {
                    scanned.resize(hir.modules.len(), false);
                }
                if !scanned[c.index()] {
                    work.push(c);
                }
            }
        }
    }

    let n = hir.modules.len();
    let library: Vec<bool> = (0..n).map(|i| i >= n0).collect();
    check_library_instance_forms(hir, &library, interner, diags);
    library
}

/// フックで足したモジュールに関わるインスタンスの形の検査 (`SM0011`、§23.3、A.4.1.1)。
fn check_library_instance_forms(
    hir: &Hir,
    library: &[bool],
    interner: &Interner,
    diags: &mut DiagSink,
) {
    let modules: &IndexVec<ModuleId, _> = &hir.modules;
    for (mid, m) in modules.iter_enumerated() {
        for inst in &m.instances {
            let Some(c) = hir.module_by_name(inst.module) else {
                continue;
            };
            if !library[mid.index()] && !library[c.index()] {
                continue; // sema の check_instance_forms が検査済み
            }
            if let Some((what, span)) = inst.udp_only_form() {
                let n = interner.resolve(inst.module);
                diags.emit(
                    Diagnostic::error(format!(
                        "instance of module `{n}` has {what} (allowed only for UDP instances)"
                    ))
                    .with_code(sm::SM0011)
                    .with_label(Label::primary(span, "")),
                );
            }
        }
    }
}
