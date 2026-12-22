//! ネットの組 ([`svsim_elab::NetClass`]) のランダム照合 (IEEE 1800-2023 §23.3.3、§23.3.3.7 推定、M2 plan.md
//! §4.2・§4.5)。
//!
//! ランダムな階層 (名前全体・部分選択・連結・配列の要素・幅違い・ポート式・ネット型の違う接続) を作り、
//! 1 ビットずつ展開して素集合でまとめるだけの素朴な参照モデルと、組のメンバ・ドライバ・型・型の由来・
//! `EL0013` の警告を全部比べる。参照モデルの型は全メンバを順に畳み込む (実装は要約だけを見る)。

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::*;
use svsim_common::diag::Severity;
use svsim_elab::{DriverKind, InstId, PortLinkKind, dominating_net_kind};
use svsim_sema::hir::{DeclId, NetKind as K, PortDir};

const KINDS: [K; 12] = [
    K::Wire,
    K::Tri,
    K::Wand,
    K::Triand,
    K::Wor,
    K::Trior,
    K::Trireg,
    K::Tri0,
    K::Tri1,
    K::Uwire,
    K::Supply0,
    K::Supply1,
];
const DIRS: [PortDir; 3] = [PortDir::Input, PortDir::Output, PortDir::Inout];

/// xorshift (依存 crate を足さないため)。
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % u64::from(n)) as u32
    }
    fn one_in(&mut self, n: u32) -> bool {
        self.below(n) == 0
    }
}

struct Net {
    name: String,
    kind: K,
    delay: bool,
    width: u32,
    lsb: i32,
    descending: bool,
    array: Option<(i32, i32)>,
}

impl Net {
    fn elems(&self) -> u32 {
        self.array.map_or(1, |(l, r)| l.abs_diff(r) + 1)
    }
    /// ビット `b` (LSB = 0) の添字。
    fn index(&self, b: u32) -> i32 {
        let b = b as i32;
        self.lsb + if self.descending { b } else { -b }
    }
    fn range(&self) -> String {
        format!("[{}:{}]", self.index(self.width - 1), self.lsb)
    }
    fn decl(&self) -> String {
        let delay = if self.delay { " #1" } else { "" };
        let array = self
            .array
            .map_or(String::new(), |(l, r)| format!(" [{l}:{r}]"));
        let (k, r) = (self.kind.keyword(), self.range());
        format!("{k} {r}{delay} {}{array};", self.name)
    }
}

/// 左辺値の葉: ネットの番号、要素、先頭のビット、幅。
type Leaf = (usize, u32, u32, u32);

struct Port {
    dir: PortDir,
    leaves: Vec<Leaf>,
}

struct Child {
    module: usize,
    conns: Vec<Option<Vec<Leaf>>>,
}

struct Module {
    nets: Vec<Net>,
    /// 先頭の `nports` 個のネットがポート。
    nports: usize,
    ports: Vec<Port>,
    children: Vec<Child>,
    assigns: Vec<Vec<Leaf>>,
}

fn width(v: &[Leaf]) -> u32 {
    v.iter().map(|l| l.3).sum()
}

fn text(nets: &[Net], v: &[Leaf]) -> String {
    let one = |&(n, e, lo, w): &Leaf| {
        let x = &nets[n];
        let mut s = x.name.clone();
        if let Some((l, r)) = x.array {
            s += &format!("[{}]", if l <= r { l + e as i32 } else { l - e as i32 });
        }
        if (lo, w) != (0, x.width) {
            s += &format!("[{}:{}]", x.index(lo + w - 1), x.index(lo));
        }
        s
    };
    let v: Vec<String> = v.iter().map(one).collect();
    if v.len() == 1 {
        v[0].clone()
    } else {
        format!("{{{}}}", v.join(", "))
    }
}

/// 左辺値のビット (LSB から): (ネット, 要素, ビット)。
fn bits(v: &[Leaf]) -> Vec<(usize, u32, u32)> {
    v.iter()
        .rev()
        .flat_map(|&(n, e, lo, w)| (lo..lo + w).map(move |b| (n, e, b)))
        .collect()
}

fn random_lvalue(r: &mut Rng, nets: &[Net]) -> Vec<Leaf> {
    let count = if r.one_in(3) { 1 + r.below(3) } else { 1 };
    (0..count)
        .map(|_| {
            let n = r.below(nets.len() as u32) as usize;
            let (x, e) = (&nets[n], r.below(nets[n].elems()));
            if r.one_in(3) {
                return (n, e, 0, x.width);
            }
            let lo = r.below(x.width);
            (n, e, lo, 1 + r.below(x.width - lo))
        })
        .collect()
}

/// モジュール `i` は番号の大きいモジュールだけをインスタンス化する。`mixed` ならネット型と遅延も混ぜる。
fn random_design(seed: u64, mixed: bool) -> Vec<Module> {
    let mut r = Rng(seed * 7919 + 12345);
    let count = 2 + r.below(4) as usize;
    let mut ms: Vec<Module> = Vec::new();
    for m in 0..count {
        let nports = if m == 0 { 0 } else { 1 + r.below(3) as usize };
        let nets: Vec<Net> = (0..nports + 1 + r.below(3) as usize)
            .map(|i| {
                let width = 1 + r.below(6);
                let descending = !r.one_in(3);
                let lsb = r.below(4) as i32 + if descending { 0 } else { width as i32 };
                let array =
                    (i >= nports && r.one_in(4)).then(|| (r.below(4) as i32, r.below(4) as i32));
                let kind = if mixed && r.one_in(2) {
                    KINDS[r.below(12) as usize]
                } else {
                    K::Wire
                };
                Net {
                    name: format!("m{m}n{i}"),
                    kind,
                    delay: mixed && r.one_in(4),
                    width,
                    lsb,
                    descending,
                    array,
                }
            })
            .collect();
        let dir = DIRS[r.below(3) as usize];
        let ports = if nports >= 2 && r.one_in(3) {
            // ポート式 (§23.2.2.1): 全部の連結、同じネットの 2 回目、部分選択。
            let w = nets[0].width;
            let part = (0, 0, 0, 1 + r.below(w));
            let all = (0..nports).map(|i| (i, 0, 0, nets[i].width)).collect();
            [all, vec![(0, 0, 0, w)], vec![part]]
                .map(|leaves| Port { dir, leaves })
                .into()
        } else {
            (0..nports)
                .map(|i| Port {
                    dir,
                    leaves: vec![(i, 0, 0, nets[i].width)],
                })
                .collect()
        };
        ms.push(Module {
            nets,
            nports,
            ports,
            children: Vec::new(),
            assigns: Vec::new(),
        });
    }
    for m in 0..count {
        let left = (count - m - 1) as u32;
        let n = match (left, m) {
            (0, _) => 0,
            (_, 0) => 1 + r.below(4),
            _ => r.below(3),
        };
        for _ in 0..n {
            let module = m + 1 + r.below(left) as usize;
            let mut conns = Vec::new();
            for p in &ms[module].ports {
                let w = width(&p.leaves);
                let nets = &ms[m].nets;
                let same: Vec<usize> = (0..nets.len())
                    .filter(|&i| nets[i].width == w && nets[i].array.is_none())
                    .collect();
                conns.push(if r.one_in(8) {
                    None
                } else if !same.is_empty() && !r.one_in(3) {
                    Some(vec![(same[r.below(same.len() as u32) as usize], 0, 0, w)])
                } else {
                    Some(random_lvalue(&mut r, nets))
                });
            }
            ms[m].children.push(Child { module, conns });
        }
        for _ in 0..r.below(4) {
            let l = random_lvalue(&mut r, &ms[m].nets);
            ms[m].assigns.push(l);
        }
    }
    ms
}

fn source(ms: &[Module]) -> String {
    let mut s = String::new();
    for (i, m) in ms.iter().enumerate() {
        let ports: Vec<String> = m.ports.iter().map(|p| text(&m.nets, &p.leaves)).collect();
        s += &format!("module m{i} ({});\n", ports.join(", "));
        for n in &m.nets[..m.nports] {
            let dir = match m.ports[0].dir {
                PortDir::Input => "input",
                PortDir::Output => "output",
                PortDir::Inout => "inout",
            };
            s += &format!("  {dir} {} {};\n", n.range(), n.name);
        }
        for n in &m.nets {
            s += &format!("  {}\n", n.decl());
        }
        for a in &m.assigns {
            s += &format!("  assign {} = 0;\n", text(&m.nets, a));
        }
        for (k, c) in m.children.iter().enumerate() {
            let show =
                |v: &Option<Vec<Leaf>>| v.as_ref().map_or(String::new(), |v| text(&m.nets, v));
            let conns: Vec<String> = c.conns.iter().map(show).collect();
            s += &format!("  m{} u{k} ({});\n", c.module, conns.join(", "));
        }
        s += "endmodule\n";
    }
    s
}

/// 階層名、ネットの名前、要素、ビット。
type Bit = (String, String, u32, u32);
/// 対象のビットと、書く側のインスタンス・構文・葉。
type Drive = (Bit, (String, String, u32));

/// 組 1 つ (1 ビット)。
#[derive(PartialEq, Debug)]
struct Class {
    drivers: BTreeSet<Drive>,
    kind: K,
    /// 型の由来 (階層名、ネットの名前)。
    from: (String, String),
}

type Classes = BTreeMap<BTreeSet<Bit>, Class>;

#[derive(Default)]
struct Reference {
    ids: BTreeMap<Bit, usize>,
    /// ネットの前順の番号 ((インスタンスの前順, 宣言の順)) と、型・遅延。
    nets: BTreeMap<(String, String), (usize, K, bool)>,
    joins: Vec<(Bit, Bit)>,
    drives: Vec<Drive>,
}

impl Reference {
    fn new(ms: &[Module]) -> Reference {
        let mut r = Reference::default();
        let used: BTreeSet<usize> = ms
            .iter()
            .flat_map(|m| m.children.iter().map(|c| c.module))
            .collect();
        // 前順 (トップはモジュールの名前の順)。
        let mut work: Vec<(usize, String)> = (0..ms.len())
            .rev()
            .filter(|i| !used.contains(i))
            .map(|i| (i, format!("m{i}")))
            .collect();
        while let Some((i, path)) = work.pop() {
            let m = &ms[i];
            for n in &m.nets {
                let no = r.nets.len();
                let key = (path.clone(), n.name.clone());
                r.nets.insert(key, (no, n.kind, n.delay));
                for e in 0..n.elems() {
                    for b in 0..n.width {
                        let id = r.ids.len();
                        r.ids.insert((path.clone(), n.name.clone(), e, b), id);
                    }
                }
            }
            let bit = |path: &str, m: &Module, (n, e, b): (usize, u32, u32)| -> Bit {
                (path.to_owned(), m.nets[n].name.clone(), e, b)
            };
            for (k, a) in m.assigns.iter().enumerate() {
                for (l, leaf) in a.iter().enumerate() {
                    for b in bits(&[*leaf]) {
                        let who = (path.clone(), format!("assign {k}"), l as u32);
                        r.drives.push((bit(&path, m, b), who));
                    }
                }
            }
            for (k, c) in m.children.iter().enumerate() {
                let (cpath, cm) = (format!("{path}.u{k}"), &ms[c.module]);
                for (p, (port, conn)) in cm.ports.iter().zip(&c.conns).enumerate() {
                    let Some(conn) = conn else { continue };
                    if port.dir == PortDir::Inout || width(conn) == width(&port.leaves) {
                        for (a, b) in bits(conn).into_iter().zip(bits(&port.leaves)) {
                            r.joins.push((bit(&path, m, a), bit(&cpath, cm, b)));
                        }
                        continue;
                    }
                    // 幅の違う入力・出力は連続代入 (接続先の全体を駆動する) [要VCS確認 V-89]。
                    let (tp, tm, target) = if port.dir == PortDir::Input {
                        (&cpath, cm, &port.leaves)
                    } else {
                        (&path, m, conn)
                    };
                    for (l, leaf) in target.iter().enumerate() {
                        for b in bits(&[*leaf]) {
                            let who = (path.clone(), format!("port {k} {p}"), l as u32);
                            r.drives.push((bit(tp, tm, b), who));
                        }
                    }
                }
            }
            for (k, c) in m.children.iter().enumerate().rev() {
                work.push((c.module, format!("{path}.u{k}")));
            }
        }
        r
    }

    /// 全メンバを外側から順に畳み込む (§23.3.3.7、V-122)。警告の文言も集める。
    fn fold(&self, s: &BTreeSet<Bit>, warnings: &mut BTreeSet<String>) -> (K, (String, String)) {
        let nets: BTreeSet<(usize, (String, String))> = s
            .iter()
            .map(|b| (b.0.clone(), b.1.clone()))
            .map(|n| (self.nets[&n].0, n))
            .collect();
        let mut nets = nets.into_iter().map(|x| x.1);
        let first = nets.next().unwrap();
        let (mut kind, mut decided) = (self.nets[&first].1, first.clone());
        let mut from = first;
        for n in nets {
            let (_, nk, delay) = self.nets[&n];
            let (k, warn) = dominating_net_kind(kind, nk);
            if warn {
                warnings.insert(format!(
                    "`{}` nets `{}` and `{}` nets `{}` are connected through a port; neither net \
                     type dominates, so `{}` is used (§23.3.3.7)",
                    kind.keyword(),
                    decided.1,
                    nk.keyword(),
                    n.1,
                    k.keyword()
                ));
            }
            let same = dominating_net_kind(kind, nk) == (kind, false)
                && dominating_net_kind(nk, kind) == (nk, false);
            if k == nk && k != kind {
                (kind, decided, from) = (k, n.clone(), n);
            } else if same && delay && !self.nets[&from].2 {
                from = n;
            }
        }
        (kind, from)
    }

    fn classes(&self) -> (Classes, BTreeSet<String>) {
        let mut up: Vec<usize> = (0..self.ids.len()).collect();
        let find = |up: &[usize], mut x: usize| {
            while up[x] != x {
                x = up[x];
            }
            x
        };
        for (a, b) in &self.joins {
            let (x, y) = (find(&up, self.ids[a]), find(&up, self.ids[b]));
            up[x] = y;
        }
        let mut sets: BTreeMap<usize, (BTreeSet<Bit>, BTreeSet<Drive>)> = BTreeMap::new();
        for (b, id) in &self.ids {
            sets.entry(find(&up, *id)).or_default().0.insert(b.clone());
        }
        for d in &self.drives {
            let root = find(&up, self.ids[&d.0]);
            sets.entry(root).or_default().1.insert(d.clone());
        }
        let mut warnings = BTreeSet::new();
        let classes = sets
            .into_values()
            .map(|(s, drivers)| {
                let (kind, from) = self.fold(&s, &mut warnings);
                (
                    s,
                    Class {
                        drivers,
                        kind,
                        from,
                    },
                )
            })
            .collect();
        (classes, warnings)
    }
}

/// エラボの組を 1 ビットずつに展開する。
fn actual(e: &Elab) -> Classes {
    let d = e.d();
    let t = &d.drivers;
    let name = |(i, x): (InstId, DeclId)| {
        let n = e.s(e.module_of(i).decls[x].name).to_owned();
        (d.insts[i].hier_name.clone(), n)
    };
    // 代表 → コラプスでまとめた全ネット。
    let mut shared: BTreeMap<(InstId, DeclId), Vec<(InstId, DeclId)>> = BTreeMap::new();
    for i in d.insts.indices() {
        for (x, _) in e.module_of(i).decls.iter_enumerated() {
            shared.entry(t.net_rep(i, x)).or_default().push((i, x));
        }
    }
    for l in &t.links {
        if let PortLinkKind::Collapse {
            parent_decl,
            child_decl,
            ..
        } = l.kind
        {
            let (a, b) = (
                t.net_rep(l.parent, parent_decl),
                t.net_rep(l.child, child_decl),
            );
            assert_eq!(a, b);
        }
    }
    // 要素ごとの組のある要素 (残りの全要素の組を展開するため)。
    let listed: BTreeSet<(InstId, DeclId, u64)> = t
        .class_members
        .iter()
        .filter_map(|m| Some((m.inst, m.decl, m.elem?)))
        .collect();
    let mut out = Classes::new();
    for c in &t.classes {
        let members = t.members(c);
        let m0 = members[0];
        let ty = d.spec_of(m0.inst).typed.decl_type(m0.decl);
        let elems: Vec<Option<u64>> = if ty.is_array() && m0.elem.is_none() {
            assert!(members.len() == 1 && t.drivers_of_class(c).is_empty());
            (0..ty.unpacked[0].len())
                .filter(|x| !listed.contains(&(m0.inst, m0.decl, *x)))
                .map(Some)
                .collect()
        } else {
            vec![None]
        };
        for el in elems {
            for i in 0..c.width {
                let mut set = BTreeSet::new();
                for m in members {
                    let el = el.or(m.elem).unwrap_or(0) as u32;
                    for &n in &shared[&(m.inst, m.decl)] {
                        let (h, n) = name(n);
                        assert!(set.insert((h, n, el, m.bit_lo + i)), "duplicate member");
                    }
                }
                let mut drivers = BTreeSet::new();
                for cd in t.drivers_of_class(c) {
                    let x = &t.drivers[cd.driver as usize];
                    let what = match x.kind {
                        DriverKind::ContAssign(k) => format!("assign {k}"),
                        DriverKind::PortIn { child, port }
                        | DriverKind::PortOut { child, port } => {
                            format!("port {} {port}", d.insts[child].def.unwrap())
                        }
                        k => panic!("unexpected driver {k:?}"),
                    };
                    let (h, n) = name((x.inst, x.decl));
                    let bit = (h, n, x.elem.unwrap_or(0) as u32, cd.bit_lo + i);
                    let who = (d.insts[x.writer].hier_name.clone(), what, x.leaf);
                    assert!(drivers.insert((bit, who)), "duplicate driver");
                }
                let (kind, from) = (c.kind, name(c.kind_from));
                let class = Class {
                    drivers,
                    kind,
                    from,
                };
                assert!(out.insert(set, class).is_none(), "duplicate class");
            }
        }
    }
    out
}

/// 設計 `seeds` を照合する。比べた件数を返す (`uwire` の多重ドライバなどで止まる設計は飛ばす)。
fn check(seeds: std::ops::Range<u64>, mixed: bool) -> usize {
    let mut compared = 0;
    for seed in seeds {
        let ms = random_design(seed, mixed);
        let src = source(&ms);
        let e = elab(&src);
        assert!(
            e.front_diags.iter().all(|d| d.severity != Severity::Error),
            "seed {seed}\n{src}\n{}",
            e.dump()
        );
        if !e.errors().is_empty() {
            assert!(
                mixed && e.errors().iter().all(|c| *c == "EL0014"),
                "seed {seed}\n{src}\n{}",
                e.dump()
            );
            continue;
        }
        compared += 1;
        let (want, warnings) = Reference::new(&ms).classes();
        let got = actual(&e);
        for (k, v) in &want {
            assert_eq!(got.get(k), Some(v), "seed {seed}, class {k:?}\n{src}");
        }
        assert_eq!(got.len(), want.len(), "seed {seed}\n{src}");
        let got: BTreeSet<String> = e
            .diags
            .iter()
            .filter(|d| d.code.is_some_and(|c| c.0 == "EL0013"))
            .map(|d| d.message.clone())
            .collect();
        assert_eq!(got, warnings, "seed {seed}\n{src}");
    }
    compared
}

#[test]
fn random_wires() {
    assert_eq!(check(0..400, false), 400);
}

#[test]
fn random_net_kinds() {
    assert!(check(0..600, true) > 300);
}

/// 長い照合: `cargo test --release -p svsim-elab --test classes_random -- --ignored`。
#[test]
#[ignore = "long random comparison"]
fn random_long() {
    let n = check(1_000..61_000, false) + check(1_000..61_000, true);
    println!("compared {n} designs");
}
