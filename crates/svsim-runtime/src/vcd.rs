//! VCD の出力 (IEEE 1800-2023 §21.7、plan.md §6.7、M1-T17)。
//!
//! # 構成
//! - [`ChangeLog`] (M1-T13 のフック、N-10): `RtCtx::store`・NBA の反映・`RtCtx::trigger` で変化した信号の
//!   記録 (dirty リスト)。VCD が書き出し中のときだけ記録し、そうでなければ費用は bool の検査 1 回。
//! - [`VcdState`]: `$dumpfile` 等の状態、スコープの階層、前回の値、書き出し先。
//!   - [`VcdState::end_of_slot`]: 各時刻スロットの Postponed の最後 (`$strobe`・`$monitor` の後) に runtime が
//!     呼ぶ。最初の `$dumpvars` のスロットならヘッダと初期値 (`$dumpvars`)、以後はそのスロットで変化した
//!     信号の**最終値**だけを書く (同じスロットの中のグリッチは出さない。plan.md §6.7)。
//!   - [`VcdState::on_finish`]: シミュレーションが終わるときに呼ぶ。`$finish` のスロットは Postponed を
//!     実行しないので、そのスロットのそれまでの変化をここで書き、書き出し先を flush する
//!     (Icarus も `$finish` の時刻の変化を出す。`tests/designs/shift_register`)。
//! - システムタスク (`systask::sys_task` → `vcd_task`) は `dumpfile`/`dumpvars`/`dumpoff`/`dumpon`/
//!   `dumpall`/`dumplimit`/`dumpflush` を呼ぶ。
//!
//! # 書き出し先
//! ファイルを開くのは [`VcdOpener`] (ホストが [`VcdState::set_opener`] で与える)。与えなければ VCD の
//! タスクは状態だけを更新し、何も書かない (ライブラリとしての runtime はファイルシステムに勝手に書かない。
//! driver (M1-T18) が [`FileVcdOpener`] を与える。テスト・差分テストは [`MemoryVcd`])。
//! ファイルは最初の `$dumpvars` のスロットの終わりに開く (同じ時刻の `$dumpfile` の順に依らない)。
//! 開けない・書けないときは書き出しを止め、[`VcdState::io_error`] に記録する。runtime はそのスロットの
//! 終わり (`Simulation` の Postponed の後) か、シミュレーションの終了時、または次の VCD のタスクで、
//! 1 回だけ `RT0107` の警告 (時刻つき) を出す ([`VcdState::take_unreported_error`])。
//! VCD のタスクの使い方の誤り (ヘッダの後の `$dumpfile` 等) は `RT0108`、引数の誤りは `RT0106`。
//!
//! # 決定性
//! - 識別子コードは信号の番号 ([`SignalId`]) から作る ([`id_code`])。ポートコラプスの別名は同じコード。
//! - `$scope` の並びはインスタンスの前順 (`InstId` 順)、その中の名前付きブロック等は `MirScopeId` 順、
//!   `$var` は `SignalId` 順。同じスロットの値の行も `SignalId` 順 (スケジューラの実行順に依らないので、
//!   `--sched-order` を変えても競合の無い設計ならバイト単位で同じ VCD になる)。
//! - `$date` は既定で固定の文字列 ([`FIXED_DATE`])。[`VcdState::set_date`] で変えられる (`--vcd-date`)。
//!
//! # 未検証・制限 (報告済み)
//! - `$dumpvars` の階層の数え方: 名前付きブロック・タスク・関数のスコープも 1 段に数える
//!   (Icarus の `$dumpvars(1, top)` が関数のスコープを出さないことに合わせた。§21.7.1.2 はモジュールの
//!   インスタンスで説明しているので要 VCS 確認)。
//! - `$var` の種類と範囲 (§21.7.2.1) は MIR の宣言の情報 ([`svsim_mir::VarDecl`]。M1-T24) から出す
//!   (`$var reg 8 ! q [7:0] $end`)。範囲は幅が 2 以上か左端が 0 でないときだけ出す (`[0:0]` は出さない。
//!   Icarus の観察、[要VCS確認 V-49]。`shown_range`)。ポートコラプスの別名は子の宣言 ([`svsim_mir::SignalAlias::decl`]) で出す
//!   (Icarus と同じ)。宣言の情報が無い MIR (手で組んだテスト) では推測する: 4 値・符号付き・32 ビットの
//!   変数は `integer`、それ以外の変数は `reg`、ネットは `wire`、範囲は出さない。
//! - `$dumpvars` のスコープ・信号の引数は、backend が MIR の参照 ([`svsim_mir::ScopeRef`]・
//!   [`svsim_mir::SigRef`]) をインスタンスまで解決して渡す ([`DumpTarget`]。M1-T24)。信号の引数は、その
//!   インスタンスでの名前 (宣言、またはポートコラプスの別名) の変数だけを出す。同じ子のインスタンスの
//!   2 つのポートが同じ信号にコラプスしている場合は、両方の名前を出す (どちらの名前かを MIR が持たない)。
//!   出せない信号の引数 (メモリ・見えない信号) と不明なスコープは `RT0106` で警告して無視する。
//! - unpacked 配列 (メモリ) は出さない (§21.7 の 4 状態 VCD は配列を扱わない。Icarus も出さない)。
//! - `$dumpoff` の間の値 (§21.7.1.3): オフにした時刻に全変数 `x` を出す (実数・イベントは出さない)。
//! - 名前の無いスコープ (SV の名前の無い `begin` の中の宣言) は `$scope` を作らず、中の変数は名前のある
//!   外側のスコープに出す (要 VCS 確認)。
//! - `$dumplimit` (§21.7.1.5) はヘッダ (`$enddefinitions` まで) を数えず、値の部分 (初期値のダンプを含む)
//!   の大きさに適用する。
//!
//! # 費用
//! VCD が有効でも、[`ChangeLog`] は出す信号のマスクを持ち、それ以外の信号の変化を記録しない。
//! 書き込む側 (`RtCtx::store`) が [`ChangeLog::wants`] を見れば旧値との比較も省ける。
//!
//! VCD の書き出し状態はスナップショットに入れない (R-25)。

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use svsim_common::diag::DiagCode;
use svsim_common::{Idx, Interner, WordArena};
use svsim_mir::{InstId, MirDesign, MirScopeId, ScopeKind, SignalId, SignalKind, VType, VarDecl};

use crate::codes::{RT0106, RT0108};
use crate::sched::SimTime;
use crate::systask::format::sym_name;

/// 既定の `$date` の中身 (決定性のため固定。plan.md §6.7、test-plan TC73)。
pub const FIXED_DATE: &str = "(not recorded)";

/// `$dumpfile` を呼ばないときのファイル名 (§21.7.1.1)。
pub const DEFAULT_FILE: &str = "dump.vcd";

// ---------------------------------------------------------------------------------------------
// 変化の記録 (N-10、M1-T13)
// ---------------------------------------------------------------------------------------------

/// このスロットで変化した信号の記録 (N-10)。記録の順は最初に変化した順 (VCD は書くときに `SignalId` 順に
/// 並べ替える)。
///
/// 見る信号のマスク ([`set_watch`](Self::set_watch)) を持ち、マスクの外の信号は記録しない。書き込む側は
/// [`wants`](Self::wants) が偽なら旧値との比較も省ける。
#[derive(Clone, Debug, Default)]
pub struct ChangeLog {
    enabled: bool,
    mark: Vec<bool>,
    list: Vec<SignalId>,
    /// 見る信号 (空は全部)。
    watch: Vec<bool>,
}

impl ChangeLog {
    /// 信号 `n_signals` 個分の、無効な記録。
    pub fn new(n_signals: usize) -> Self {
        ChangeLog {
            enabled: false,
            mark: vec![false; n_signals],
            list: Vec::new(),
            watch: Vec::new(),
        }
    }

    /// 記録を有効・無効にする (無効にしたら記録を捨てる)。
    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
        if !on {
            self.clear();
        }
    }

    /// 記録が有効か。
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// 見る信号を決める (`watch[i]` が真の信号だけを記録する。空は全部)。
    pub fn set_watch(&mut self, watch: Vec<bool>) {
        self.watch = watch;
    }

    /// 信号 `sig` の変化を記録するか (有効で、マスクの中)。偽なら書き込む側は旧値と比べなくてよい。
    #[inline]
    pub fn wants(&self, sig: SignalId) -> bool {
        self.enabled
            && (self.watch.is_empty()
                || self
                    .watch
                    .get(sig.as_u32() as usize)
                    .copied()
                    .unwrap_or(false))
    }

    /// 信号 `sig` が変化した (無効、またはマスクの外なら何もしない)。
    #[inline]
    pub fn record(&mut self, sig: SignalId) {
        if !self.wants(sig) {
            return;
        }
        let i = sig.as_u32() as usize;
        if i >= self.mark.len() {
            self.mark.resize(i + 1, false);
        }
        if !self.mark[i] {
            self.mark[i] = true;
            self.list.push(sig);
        }
    }

    /// このスロットで変化した信号 (最初に変化した順、重複なし)。
    pub fn changed(&self) -> &[SignalId] {
        &self.list
    }

    /// 記録を空にする (容量は使い回す)。
    pub fn clear(&mut self) {
        for s in self.list.drain(..) {
            self.mark[s.as_u32() as usize] = false;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 書き出し先
// ---------------------------------------------------------------------------------------------

/// VCD のファイルを開くもの (ホストが与える)。
pub trait VcdOpener {
    /// `name` (`$dumpfile` の引数、または既定の `dump.vcd`) を書き込み用に開く (既存なら空にする)。
    fn open(&mut self, name: &str) -> std::io::Result<Box<dyn Write>>;
}

/// ファイルシステムに書く [`VcdOpener`]。相対パスは `dir` (与えなければプロセスの作業ディレクトリ) から。
#[derive(Clone, Debug, Default)]
pub struct FileVcdOpener {
    dir: Option<PathBuf>,
}

impl FileVcdOpener {
    /// 相対パスを `dir` から解決する (`None` は作業ディレクトリ)。
    pub fn new(dir: Option<PathBuf>) -> Self {
        FileVcdOpener { dir }
    }
}

impl VcdOpener for FileVcdOpener {
    fn open(&mut self, name: &str) -> std::io::Result<Box<dyn Write>> {
        let p = match &self.dir {
            Some(d) => d.join(name),
            None => PathBuf::from(name),
        };
        let f = std::fs::File::create(p)?;
        Ok(Box::new(std::io::BufWriter::new(f)))
    }
}

/// メモリに書く [`VcdOpener`] (テスト・差分テスト用)。`Clone` した値は同じ中身を共有する。
#[derive(Clone, Debug, Default)]
pub struct MemoryVcd {
    files: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
}

impl MemoryVcd {
    /// 空。
    pub fn new() -> Self {
        Self::default()
    }

    /// 開いたファイルの名前 (名前の順)。
    pub fn names(&self) -> Vec<String> {
        self.lock().keys().cloned().collect()
    }

    /// ファイル `name` の中身 (開いていなければ `None`)。
    pub fn get(&self, name: &str) -> Option<Vec<u8>> {
        self.lock().get(name).cloned()
    }

    /// ファイル `name` の中身を文字列で (UTF-8 として不正なバイトは置き換える)。
    pub fn get_string(&self, name: &str) -> Option<String> {
        self.get(name)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Vec<u8>>> {
        self.files.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl VcdOpener for MemoryVcd {
    fn open(&mut self, name: &str) -> std::io::Result<Box<dyn Write>> {
        self.lock().insert(name.to_string(), Vec::new());
        Ok(Box::new(MemoryVcdWriter {
            files: self.clone(),
            name: name.to_string(),
        }))
    }
}

struct MemoryVcdWriter {
    files: MemoryVcd,
    name: String,
}

impl Write for MemoryVcdWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.files
            .lock()
            .entry(self.name.clone())
            .or_default()
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// 識別子コードと値の書式 (§21.7.2)
// ---------------------------------------------------------------------------------------------

/// 信号の識別子コード (§21.7.2.1: 印字可能な ASCII `!`〜`~` の列)。信号の番号の 94 進 (下の桁から)。
/// 番号ごとに一意で、同じ番号なら常に同じ (決定的)。
pub fn id_code(sig: SignalId) -> String {
    let mut s = String::new();
    push_code(&mut s, sig);
    s
}

fn push_code(out: &mut String, sig: SignalId) {
    let mut n = sig.as_u32() as u64;
    loop {
        out.push(char::from(b'!' + (n % 94) as u8));
        n /= 94;
        if n == 0 {
            break;
        }
    }
}

/// 4 値のビット `i` の文字 (aval/bval のプレーン分離。0:(0,0) 1:(1,0) z:(0,1) x:(1,1))。
fn bit_char(a: &[u64], b: Option<&[u64]>, i: u32) -> char {
    let w = (i / 64) as usize;
    let s = i % 64;
    let av = (a[w] >> s) & 1;
    let bv = b.map_or(0, |b| (b[w] >> s) & 1);
    match (av, bv) {
        (0, 0) => '0',
        (1, 0) => '1',
        (0, _) => 'z',
        _ => 'x',
    }
}

/// ベクタの値の左側を縮めたときに残す最上位のビットの位置 (§21.7.2.3: 値は左を 0 (先頭が 0/1 のとき)・
/// x・z で伸ばして読まれる)。先頭が 0 の並びは、次が 1 なら全部、x/z なら 1 個を残して除く。
/// 先頭が x/z の並びは 1 個を残す。`bit(i)` はビット `i` の文字、`width` ≥ 1。
fn compressed_top(width: u32, bit: impl Fn(u32) -> char) -> u32 {
    let first = bit(width - 1);
    if first == '1' {
        return width - 1;
    }
    let mut k = 1; // 先頭と同じ文字の並びの長さ
    while k < width && bit(width - 1 - k) == first {
        k += 1;
    }
    if k == width {
        return 0;
    }
    if first == '0' && bit(width - 1 - k) == '1' {
        width - 1 - k
    } else {
        width - k
    }
}

/// 文字列のビット列 (MSB が先) を縮める (テスト用の補助。[`compressed_top`] と同じ規則)。
#[cfg(test)]
fn compress_bits(bits: &str) -> &str {
    let b = bits.as_bytes();
    let w = b.len() as u32;
    let top = compressed_top(w, |i| char::from(b[(w - 1 - i) as usize]));
    &bits[(w - 1 - top) as usize..]
}

/// 値 1 個の行 (改行付き) を `out` に足す。`x_all` なら値の代わりに全ビット x。
fn push_value(out: &mut String, ty: VType, words: &[u64], sig: SignalId, x_all: bool) {
    match ty {
        VType::Int {
            width, four_state, ..
        } => {
            let nw = width.div_ceil(64) as usize;
            let a = &words[..nw];
            let b = if four_state {
                Some(&words[nw..2 * nw])
            } else {
                None
            };
            if width == 1 {
                out.push(if x_all { 'x' } else { bit_char(a, b, 0) });
            } else {
                out.push('b');
                if x_all {
                    out.push('x');
                } else {
                    let top = compressed_top(width, |i| bit_char(a, b, i));
                    for i in (0..=top).rev() {
                        out.push(bit_char(a, b, i));
                    }
                }
                out.push(' ');
            }
        }
        VType::Real => {
            // §21.7.2.3: `r` + 実数。Rust の `{:?}` は往復で同じ値に戻る最短の表記 (決定的)。
            let _ = write!(out, "r{:?} ", f64::from_bits(words[0]));
        }
        VType::Event => out.push('1'),
        VType::Void => return,
    }
    push_code(out, sig);
    out.push('\n');
}

/// `$var` の型の名前とサイズ (§21.7.2.1)。宣言の情報があればその種類、無ければ推測する。
fn var_type(decl: Option<&VarDecl>, kind: SignalKind, ty: VType) -> (&'static str, u32) {
    if let Some(dc) = decl {
        let size = match ty {
            VType::Real => 64,
            VType::Event => 1,
            t => t.width().unwrap_or(1),
        };
        return (dc.var_type.name(), size);
    }
    match (kind, ty) {
        (_, VType::Event) | (SignalKind::Event, _) => ("event", 1),
        (_, VType::Real) => ("real", 64),
        (SignalKind::Net | SignalKind::Hidden, t) => ("wire", t.width().unwrap_or(1)),
        (_, t) if t == VType::INTEGER => ("integer", 32),
        (_, t) => ("reg", t.width().unwrap_or(1)),
    }
}

/// `$var` に出す範囲 (Icarus の観察どおり: 幅が 2 以上か、左端 (msb) が 0 でないときだけ出す。
/// `reg [0:0]` は出さず、`reg [1:1]` は出す。[要VCS確認 V-49])。`VarDecl::range` は宣言どおりの値を持ち、
/// 出すかどうかはここだけで決める (plan.md §6.7 の写し方の表)。
fn shown_range(r: Option<(i64, i64)>) -> Option<(i64, i64)> {
    r.filter(|&(m, l)| m != l || m != 0)
}

/// VCD に出す信号か (unpacked 配列・値の無いもの・幅 0 は出さない)。
fn dumpable(design: &MirDesign, sig: SignalId) -> bool {
    let info = &design.signals[sig];
    info.storage.array.is_none()
        && match info.ty {
            VType::Int { width, .. } => width > 0,
            VType::Real | VType::Event => true,
            VType::Void => false,
        }
}

// ---------------------------------------------------------------------------------------------
// スコープの階層
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct VarEntry {
    sig: SignalId,
    /// この名前が見えるインスタンス (宣言したインスタンス、または別名の子のインスタンス)。
    inst: InstId,
    name: String,
    /// 宣言の情報 (別名は子の宣言)。
    decl: Option<VarDecl>,
    /// `$dumpvars` が選んだ。
    selected: bool,
}

#[derive(Clone, Debug)]
struct Node {
    /// `$scope` の種類 (`module`/`begin`/`function`/`task`)。
    kind: &'static str,
    name: String,
    vars: Vec<VarEntry>,
    children: Vec<u32>,
}

/// VCD のスコープの木 (インスタンス + 特殊化の中のスコープ)。
#[derive(Clone, Debug, Default)]
struct Hier {
    nodes: Vec<Node>,
    roots: Vec<u32>,
    /// (InstId, MirScopeId) → ノード。
    index: BTreeMap<(u32, u32), u32>,
}

impl Hier {
    fn build(design: &MirDesign, names: Option<&Interner>) -> Hier {
        let mut h = Hier::default();
        // インスタンス (前順 = InstId 順。親は子より前)。
        for (inst, info) in design.insts.iter_enumerated() {
            let full = sym_name(names, info.hier_name);
            let name = match info.parent {
                Some(p) => {
                    let ph = sym_name(names, design.insts[p].hier_name);
                    match full.strip_prefix(&ph).and_then(|r| r.strip_prefix('.')) {
                        Some(local) => local.to_string(),
                        None => full.clone(),
                    }
                }
                None => full,
            };
            let root = design.specs[info.spec].root_scope;
            let id = h.push(
                Node {
                    kind: "module",
                    name,
                    vars: Vec::new(),
                    children: Vec::new(),
                },
                info.parent.map(|p| h.module_node(design, p)),
            );
            h.index.insert((inst.as_u32(), root.as_u32()), id);
        }
        // 変数 (SignalId 順) と別名。
        for (sig, info) in design.signals.iter_enumerated() {
            if !dumpable(design, sig) {
                continue;
            }
            // ソースに無い信号 (ドライバの枠、隠れたネット) は自分の名前では出さない。隠れたネットにつながった
            // ポートの名前 (別名) はソースにあるので出す。
            if !matches!(info.kind, SignalKind::DriverSlot | SignalKind::Hidden) {
                let n = h.scope_node(design, names, info.inst, info.scope);
                h.nodes[n as usize].vars.push(VarEntry {
                    sig,
                    inst: info.inst,
                    name: sym_name(names, info.name),
                    decl: info.decl,
                    selected: false,
                });
            }
            for a in &info.aliases {
                let n = h.module_node(design, a.inst);
                h.nodes[n as usize].vars.push(VarEntry {
                    sig,
                    inst: a.inst,
                    name: sym_name(names, a.name),
                    decl: a.decl,
                    selected: false,
                });
            }
        }
        h
    }

    fn push(&mut self, node: Node, parent: Option<u32>) -> u32 {
        let id = self.nodes.len() as u32;
        self.nodes.push(node);
        match parent {
            Some(p) => self.nodes[p as usize].children.push(id),
            None => self.roots.push(id),
        }
        id
    }

    fn module_node(&self, design: &MirDesign, inst: InstId) -> u32 {
        let root = design.specs[design.insts[inst].spec].root_scope;
        self.index[&(inst.as_u32(), root.as_u32())]
    }

    /// (inst, scope) のノード。無ければ外側から作る。
    fn scope_node(
        &mut self,
        design: &MirDesign,
        names: Option<&Interner>,
        inst: InstId,
        scope: MirScopeId,
    ) -> u32 {
        if let Some(&n) = self.index.get(&(inst.as_u32(), scope.as_u32())) {
            return n;
        }
        // 外側の鎖 (内側から)。スコープの親の鎖は検証器が見ないので、回数に上限を置く (環があっても止まる)。
        let mut chain = Vec::new();
        let mut cur = Some(scope);
        let mut parent_node = self.module_node(design, inst);
        let mut budget = design.scopes.len() + 1;
        while let Some(s) = cur {
            if budget == 0 {
                break;
            }
            budget -= 1;
            if let Some(&n) = self.index.get(&(inst.as_u32(), s.as_u32())) {
                parent_node = n;
                break;
            }
            let Some(si) = design.scopes.get(s) else {
                break;
            };
            if si.parent.is_none() {
                // 特殊化の最上位 (モジュール) のスコープ。
                break;
            }
            chain.push(s);
            cur = si.parent;
        }
        for s in chain.into_iter().rev() {
            let si = &design.scopes[s];
            // 名前の無いスコープ (SV の名前の無い begin の中の宣言) はノードを作らず、中の変数は名前の
            // ある外側のスコープに出す [要VCS確認]。
            let Some(sym) = si.name else {
                self.index.insert((inst.as_u32(), s.as_u32()), parent_node);
                continue;
            };
            let kind = match si.kind {
                ScopeKind::Module => "module",
                ScopeKind::Block => "begin",
                ScopeKind::Function => "function",
                ScopeKind::Task => "task",
            };
            let name = sym_name(names, sym);
            let id = self.push(
                Node {
                    kind,
                    name,
                    vars: Vec::new(),
                    children: Vec::new(),
                },
                Some(parent_node),
            );
            self.index.insert((inst.as_u32(), s.as_u32()), id);
            parent_node = id;
        }
        parent_node
    }

    /// ノード `n` から `levels` 段 (0 は全部) を選ぶ (§21.7.1.2)。
    fn select(&mut self, n: u32, levels: u32) {
        let mut stack = vec![(n, levels)];
        while let Some((n, lv)) = stack.pop() {
            for v in &mut self.nodes[n as usize].vars {
                v.selected = true;
            }
            if lv == 1 {
                continue;
            }
            let next = if lv == 0 { 0 } else { lv - 1 };
            for &c in &self.nodes[n as usize].children {
                stack.push((c, next));
            }
        }
    }

    /// インスタンス `inst` で見える信号 `sig` の変数を選ぶ (§21.7.1.2 の信号の引数)。宣言した
    /// インスタンスならその宣言のスコープ、そうでなければ `inst` のモジュールのスコープの別名。
    /// 選べる変数が無ければ (メモリ・`inst` に見えない信号) 偽。
    fn select_signal(
        &mut self,
        design: &MirDesign,
        names: Option<&Interner>,
        inst: InstId,
        sig: SignalId,
    ) -> bool {
        let Some(info) = design.signals.get(sig) else {
            return false;
        };
        if design.insts.get(inst).is_none() {
            return false;
        }
        let n = if info.inst == inst {
            self.scope_node(design, names, inst, info.scope)
        } else {
            self.module_node(design, inst)
        };
        let mut found = false;
        for v in &mut self.nodes[n as usize].vars {
            if v.sig == sig && v.inst == inst {
                v.selected = true;
                found = true;
            }
        }
        found
    }

    /// ノードごとに、部分木に選ばれた変数があるか。子のノードの番号は親より大きい (親を先に作る) ので、
    /// 後ろから 1 回なめれば決まる。
    fn subtree_has_vars(&self) -> Vec<bool> {
        let mut has: Vec<bool> = self
            .nodes
            .iter()
            .map(|n| n.vars.iter().any(|v| v.selected))
            .collect();
        for i in (0..self.nodes.len()).rev() {
            debug_assert!(self.nodes[i].children.iter().all(|&c| c as usize > i));
            if self.nodes[i].children.iter().any(|&c| has[c as usize]) {
                has[i] = true;
            }
        }
        has
    }

    fn write_scope(&self, design: &MirDesign, has: &[bool], n: u32, out: &mut String) {
        if !has[n as usize] {
            return;
        }
        let node = &self.nodes[n as usize];
        let _ = writeln!(out, "$scope {} {} $end", node.kind, node.name);
        for v in node.vars.iter().filter(|v| v.selected) {
            let info = &design.signals[v.sig];
            let (ty, size) = var_type(v.decl.as_ref(), info.kind, info.ty);
            let _ = write!(out, "$var {ty} {size} ");
            push_code(out, v.sig);
            // §21.7.2.1: reference ::= identifier | identifier [ msb_index : lsb_index ]
            match v.decl.and_then(|d| shown_range(d.range)) {
                Some((m, l)) => {
                    let _ = writeln!(out, " {} [{m}:{l}] $end", v.name);
                }
                None => {
                    let _ = writeln!(out, " {} $end", v.name);
                }
            }
        }
        for &c in &node.children {
            self.write_scope(design, has, c, out);
        }
        out.push_str("$upscope $end\n");
    }
}

// ---------------------------------------------------------------------------------------------
// 状態
// ---------------------------------------------------------------------------------------------

/// `$dumpvars` の対象 1 個 (§21.7.1.2。backend が MIR の参照を解決したもの。M1-T24)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DumpTarget {
    /// インスタンス `inst` の中のスコープ `scope` (`inst` の特殊化のスコープ。モジュールそのものは
    /// 特殊化の最上位のスコープ)。
    Scope {
        /// インスタンス。
        inst: InstId,
        /// スコープ。
        scope: MirScopeId,
    },
    /// インスタンス `inst` で見える信号 `sig` (宣言、またはポートコラプスの別名)。
    Signal {
        /// インスタンス。
        inst: InstId,
        /// 実体の信号。
        sig: SignalId,
    },
}

/// スロットの終わりに処理する `$dumpoff`/`$dumpon`/`$dumpall` (呼んだ順)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PendingOp {
    Off,
    On,
    All,
}

/// VCD の状態 (plan.md §6.7)。スナップショットに入らない (R-25)。
pub struct VcdState {
    /// 変化した信号の記録 (N-10)。
    pub changes: ChangeLog,
    opener: Option<Box<dyn VcdOpener>>,
    writer: Option<Box<dyn Write>>,
    file_name: String,
    /// CLI の `--vcd` で名前を決めた (`$dumpfile` を無視する)。
    file_locked: bool,
    date: Option<String>,
    hier: Option<Hier>,
    /// `$dumpvars` が何かを選んだ。
    selected: bool,
    /// ヘッダと初期値を書いた。
    header_done: bool,
    /// `$dumpon` の状態。
    on: bool,
    pending: Vec<PendingOp>,
    limit: Option<u64>,
    written: u64,
    /// 書き出しを止めた (`$dumplimit` に達した、または入出力の誤り)。
    dead: bool,
    io_error: Option<String>,
    io_error_reported: bool,
    /// 出す信号 (SignalId 順)。
    dumped: Vec<SignalId>,
    /// 信号 → `prev` の中の位置 (`u32::MAX` は出さない信号)。
    prev_off: Vec<u32>,
    /// 前回書いた値。
    prev: Vec<u64>,
    buf: String,
    scratch: Vec<SignalId>,
}

impl std::fmt::Debug for VcdState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VcdState")
            .field("file_name", &self.file_name)
            .field("selected", &self.selected)
            .field("header_done", &self.header_done)
            .field("on", &self.on)
            .field("limit", &self.limit)
            .field("written", &self.written)
            .field("dead", &self.dead)
            .field("io_error", &self.io_error)
            .finish_non_exhaustive()
    }
}

impl Default for VcdState {
    fn default() -> Self {
        VcdState {
            changes: ChangeLog::default(),
            opener: None,
            writer: None,
            file_name: DEFAULT_FILE.to_string(),
            file_locked: false,
            date: None,
            hier: None,
            selected: false,
            header_done: false,
            on: true,
            pending: Vec::new(),
            limit: None,
            written: 0,
            dead: false,
            io_error: None,
            io_error_reported: false,
            dumped: Vec::new(),
            prev_off: Vec::new(),
            prev: Vec::new(),
            buf: String::new(),
            scratch: Vec::new(),
        }
    }
}

impl VcdState {
    /// 設計に合わせた、無効な状態。
    pub fn new(design: &MirDesign) -> Self {
        VcdState {
            changes: ChangeLog::new(design.signals.len()),
            ..VcdState::default()
        }
    }

    // ---- ホストの設定 ----

    /// 書き出し先を与える (与えなければ VCD は何も書かない)。
    pub fn set_opener(&mut self, opener: Box<dyn VcdOpener>) {
        self.opener = Some(opener);
    }

    /// `$date` の中身 (`None` は固定の [`FIXED_DATE`]。`--vcd-date` で現在時刻を入れる)。
    pub fn set_date(&mut self, date: Option<String>) {
        self.date = date;
    }

    /// CLI の `--vcd <file>` (plan.md §6.7): 設計に `$dumpvars` が無くても、時刻 0 から全信号を出す
    /// (`$dumpfile(file); $dumpvars;` と同じ)。設計の `$dumpfile` は無視し、`$dumpvars` は何も足さない。
    /// 実行の前 (最初の `run`) に呼ぶ。
    pub fn dump_all(&mut self, design: &MirDesign, names: Option<&Interner>, file: &str) {
        self.file_name = file.to_string();
        self.file_locked = true;
        let _ = self.dumpvars(design, names, 0, &[]);
    }

    /// 書き出すファイルの名前 (`$dumpfile` の値、既定は `dump.vcd`)。
    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    /// 入出力の誤り (開けない・書けない)。あれば書き出しは止まっている。
    pub fn io_error(&self) -> Option<&str> {
        self.io_error.as_deref()
    }

    /// ヘッダを書いて、書き出しを続けているか。
    pub fn is_writing(&self) -> bool {
        self.header_done && !self.dead && self.writer.is_some()
    }

    /// `$dumplimit` で書き出しを止めたか、入出力の誤りで止めたか。
    pub fn is_stopped(&self) -> bool {
        self.dead
    }

    /// まだ報告していない入出力の誤り (一度だけ返す)。runtime がスロットの終わり・終了時・VCD のタスクで
    /// 見て `RT0107` の警告にする。
    pub fn take_unreported_error(&mut self) -> Option<String> {
        if self.io_error_reported {
            return None;
        }
        let e = self.io_error.clone()?;
        self.io_error_reported = true;
        Some(e)
    }

    // ---- システムタスク (§21.7.1) ----

    /// `$dumpfile(name)` (§21.7.1.1)。ファイルを開いた後なら警告文を返して無視する。
    pub fn dumpfile(&mut self, name: &str) -> Option<String> {
        if self.file_locked {
            return None;
        }
        if self.header_done {
            return Some(format!(
                "$dumpfile(\"{name}\"): the VCD file \"{}\" is already open; ignored",
                self.file_name
            ));
        }
        self.file_name = name.to_string();
        None
    }

    /// `$dumpvars(levels, targets…)` (§21.7.1.2)。`targets` が空なら全体 (最上位の全インスタンス)。
    /// スコープの対象は `levels` 段 (0 が全部、1 がそのスコープの変数だけ)。名前付きブロック・タスク・
    /// 関数のスコープも 1 段に数える (モジュールの説明の §21.7.1.2 と違いうる。Icarus に合わせた。
    /// 要 VCS 確認)。信号の対象は `levels` に関係なくその変数だけ。
    ///
    /// 戻り値は警告 (コード, 文) の列 (呼ぶ側が警告にする)。使い方の誤り (ヘッダの後の呼び出し) は
    /// `RT0108`、引数の誤り (メモリ・そのインスタンスに見えない信号・不明なスコープ) は `RT0106`。
    pub fn dumpvars(
        &mut self,
        design: &MirDesign,
        names: Option<&Interner>,
        levels: u32,
        targets: &[DumpTarget],
    ) -> Vec<(DiagCode, String)> {
        let mut warns = Vec::new();
        if self.header_done {
            if !self.file_locked {
                warns.push((
                    RT0108,
                    "$dumpvars: called after the VCD header was written; ignored".to_string(),
                ));
            }
            return warns;
        }
        let hier = self.hier.get_or_insert_with(|| Hier::build(design, names));
        if targets.is_empty() {
            let roots = hier.roots.clone();
            for r in roots {
                hier.select(r, levels);
            }
        } else {
            for &t in targets {
                match t {
                    DumpTarget::Scope { inst, scope } => {
                        let ok = design.insts.get(inst).is_some_and(|i| {
                            design.scopes.get(scope).is_some_and(|s| s.spec == i.spec)
                        });
                        if !ok {
                            warns.push((
                                RT0106,
                                format!(
                                    "$dumpvars: unknown scope #{} of instance #{}; ignored",
                                    scope.as_u32(),
                                    inst.as_u32()
                                ),
                            ));
                            continue;
                        }
                        let n = hier.scope_node(design, names, inst, scope);
                        hier.select(n, levels);
                    }
                    DumpTarget::Signal { inst, sig } => {
                        if !hier.select_signal(design, names, inst, sig) {
                            let what = design.signals.get(sig).map_or_else(
                                || format!("#{}", sig.as_u32()),
                                |si| sym_name(names, si.name),
                            );
                            warns.push((
                                RT0106,
                                format!(
                                    "$dumpvars: signal {what} cannot be dumped (memory or not \
                                     visible in the instance); ignored"
                                ),
                            ));
                        }
                    }
                }
            }
        }
        self.selected = true;
        if self.opener.is_some() && !self.dead {
            self.changes.set_enabled(self.on);
        }
        warns
    }

    /// `$dumpoff` (§21.7.1.3)。スロットの終わりに全変数を `x` にして書き出しを止める。
    pub fn dumpoff(&mut self) {
        if self.selected {
            self.pending.push(PendingOp::Off);
        }
    }

    /// `$dumpon` (§21.7.1.3)。スロットの終わりに全変数の今の値を書いて書き出しを再開する。
    pub fn dumpon(&mut self) {
        if self.selected {
            self.pending.push(PendingOp::On);
        }
    }

    /// `$dumpall` (§21.7.1.4)。スロットの終わりに全変数の今の値を書く。
    pub fn dumpall(&mut self) {
        if self.selected {
            self.pending.push(PendingOp::All);
        }
    }

    /// `$dumplimit(bytes)` (§21.7.1.5)。値の部分 (ヘッダの後。初期値のダンプを含む) の大きさが `bytes` を
    /// 超える書き出しをせず、注記 (`$comment`) を書いて止める。ヘッダは数えない。
    pub fn dumplimit(&mut self, bytes: u64) {
        self.limit = Some(bytes);
    }

    /// `$dumpflush` (§21.7.1.6)。
    pub fn dumpflush(&mut self) {
        if let Some(w) = self.writer.as_mut()
            && let Err(e) = w.flush()
        {
            self.fail(format!(
                "cannot flush the VCD file \"{}\": {e}",
                self.file_name
            ));
        }
    }

    // ---- runtime のフック (N-10) ----

    /// 時刻 `now` のスロットの Postponed の最後 (`$strobe`・`$monitor` の後) に呼ばれる (§21.7、N-10)。
    /// そのスロットで変化した信号の最終値を書き出し、記録を空にする。
    pub fn end_of_slot(&mut self, design: &MirDesign, arena: &WordArena, now: SimTime) {
        if !self.selected || self.dead || self.opener.is_none() {
            self.changes.clear();
            self.pending.clear();
            return;
        }
        self.write_slot(design, arena, now);
    }

    /// シミュレーションが終わるときに呼ばれる。`$finish` のスロットは Postponed を実行しないので、
    /// そのスロットのそれまでの変化をここで書く (Icarus と同じ)。書き出し先を flush する。
    pub fn on_finish(&mut self, design: &MirDesign, arena: &WordArena, now: SimTime) {
        self.end_of_slot(design, arena, now);
        self.dumpflush();
    }

    // ---- 書き出し ----

    fn fail(&mut self, msg: String) {
        self.io_error = Some(msg);
        self.dead = true;
        self.writer = None;
        self.changes.set_enabled(false);
        self.pending.clear();
    }

    fn write_slot(&mut self, design: &MirDesign, arena: &WordArena, now: SimTime) {
        let mut buf = std::mem::take(&mut self.buf);
        buf.clear();
        if !self.header_done {
            if !self.open() {
                self.buf = buf;
                return;
            }
            self.header_done = true;
            // ヘッダ (`$enddefinitions` まで) は `$dumplimit` に数えない (完全に書く)。
            self.write_header(design, &mut buf);
            self.emit(&buf, false);
            buf.clear();
            self.init_prev(design);
            let _ = writeln!(buf, "#{now}");
            buf.push_str("$dumpvars\n");
            self.push_all(design, arena, &mut buf, false);
            buf.push_str("$end\n");
        } else if self.on {
            let mut changed = std::mem::take(&mut self.scratch);
            changed.clear();
            changed.extend_from_slice(self.changes.changed());
            // 実行の順 (スケジューラの順) に依らないよう、SignalId の順に書く (決定性)。
            changed.sort_unstable();
            let mut time_written = false;
            for &sig in &changed {
                let Some(off) = self.prev_slot(sig) else {
                    continue;
                };
                let info = &design.signals[sig];
                let n = info.ty.storage_words() as usize;
                let cur = arena.slice(info.storage.off, n as u32);
                if info.ty != VType::Event {
                    let p = &mut self.prev[off..off + n];
                    if p == cur {
                        // 同じスロットの中で元に戻った (グリッチ)。
                        continue;
                    }
                    p.copy_from_slice(cur);
                }
                if !time_written {
                    let _ = writeln!(buf, "#{now}");
                    time_written = true;
                }
                push_value(&mut buf, info.ty, cur, sig, false);
            }
            self.scratch = changed;
            if !self.pending.is_empty() && !time_written {
                let _ = writeln!(buf, "#{now}");
            }
        } else if !self.pending.is_empty() {
            let _ = writeln!(buf, "#{now}");
        }
        self.changes.clear();
        let pending = std::mem::take(&mut self.pending);
        for &op in &pending {
            match op {
                PendingOp::Off if self.on => {
                    buf.push_str("$dumpoff\n");
                    self.push_all(design, arena, &mut buf, true);
                    buf.push_str("$end\n");
                    self.on = false;
                    self.changes.set_enabled(false);
                }
                PendingOp::On if !self.on => {
                    buf.push_str("$dumpon\n");
                    self.push_all(design, arena, &mut buf, false);
                    buf.push_str("$end\n");
                    self.on = true;
                    self.changes.set_enabled(true);
                }
                PendingOp::All if self.on => {
                    buf.push_str("$dumpall\n");
                    self.push_all(design, arena, &mut buf, false);
                    buf.push_str("$end\n");
                }
                _ => {}
            }
        }
        self.pending = pending;
        self.pending.clear();
        self.emit(&buf, true);
        self.buf = buf;
    }

    fn prev_slot(&self, sig: SignalId) -> Option<usize> {
        match self.prev_off.get(sig.index()) {
            Some(&o) if o != u32::MAX => Some(o as usize),
            _ => None,
        }
    }

    /// ファイルを開く。失敗したら止める。
    fn open(&mut self) -> bool {
        let Some(op) = self.opener.as_mut() else {
            return false;
        };
        match op.open(&self.file_name) {
            Ok(w) => {
                self.writer = Some(w);
                self.changes.set_enabled(self.on);
                true
            }
            Err(e) => {
                let m = format!("cannot open the VCD file \"{}\": {e}", self.file_name);
                self.fail(m);
                false
            }
        }
    }

    fn write_header(&self, design: &MirDesign, out: &mut String) {
        let date = self.date.as_deref().unwrap_or(FIXED_DATE);
        let _ = write!(
            out,
            "$date\n\t{date}\n$end\n$version\n\tsv-sim {}\n$end\n$timescale\n\t{}\n$end\n",
            env!("CARGO_PKG_VERSION"),
            design.time_precision.to_unit_string()
        );
        if let Some(h) = &self.hier {
            let has = h.subtree_has_vars();
            for &r in &h.roots {
                h.write_scope(design, &has, r, out);
            }
        }
        out.push_str("$enddefinitions $end\n");
    }

    /// 出す信号と前回の値の置き場所を決める (ヘッダを書くとき)。前回の値は書いた値で埋める。
    fn init_prev(&mut self, design: &MirDesign) {
        let n = design.signals.len();
        let mut want = vec![false; n];
        if let Some(h) = &self.hier {
            for node in &h.nodes {
                for v in node.vars.iter().filter(|v| v.selected) {
                    want[v.sig.index()] = true;
                }
            }
        }
        self.prev_off = vec![u32::MAX; n];
        self.dumped.clear();
        let mut total = 0u32;
        for (i, &w) in want.iter().enumerate() {
            if w {
                let sig = SignalId::new(i);
                self.prev_off[i] = total;
                total += design.signals[sig].ty.storage_words();
                self.dumped.push(sig);
            }
        }
        self.prev = vec![0; total as usize];
        // 出さない信号の書き込みは記録しない (m-3)。
        self.changes.set_watch(want);
    }

    /// 出す全信号の今の値 (`x_all` なら x) を書き、前回の値を更新する。イベントは書かない
    /// (起動の時だけ `1` を出す)。`x_all` では実数も書かない。
    fn push_all(&mut self, design: &MirDesign, arena: &WordArena, out: &mut String, x_all: bool) {
        for &sig in &self.dumped {
            let info = &design.signals[sig];
            if info.ty == VType::Event || (x_all && info.ty == VType::Real) {
                continue;
            }
            let n = info.ty.storage_words() as usize;
            let cur = arena.slice(info.storage.off, n as u32);
            let off = self.prev_off[sig.index()] as usize;
            if !x_all {
                self.prev[off..off + n].copy_from_slice(cur);
            } else {
                // オンに戻したら全部書き直すので、前回の値は使わない。
                self.prev[off..off + n].fill(u64::MAX);
            }
            push_value(out, info.ty, cur, sig, x_all);
        }
    }

    /// `text` を書く。`$dumplimit` を超えるなら注記を書いて止める。
    /// `counted` が偽 (ヘッダ) なら `$dumplimit` に数えない。
    fn emit(&mut self, text: &str, counted: bool) {
        if text.is_empty() || self.dead {
            return;
        }
        let Some(w) = self.writer.as_mut() else {
            return;
        };
        let len = text.len() as u64;
        let r = match self.limit {
            Some(lim) if counted && self.written + len > lim => {
                let r = w.write_all(b"$comment\n\tdump limit reached\n$end\n");
                if r.is_ok() {
                    let _ = w.flush();
                    self.dead = true;
                    self.changes.set_enabled(false);
                    self.pending.clear();
                    return;
                }
                r
            }
            _ => w.write_all(text.as_bytes()),
        };
        match r {
            Ok(()) => {
                if counted {
                    self.written += len;
                }
            }
            Err(e) => self.fail(format!(
                "cannot write the VCD file \"{}\": {e}",
                self.file_name
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn change_log_dedups_and_is_free_when_disabled() {
        let mut c = ChangeLog::new(4);
        c.record(SignalId::new(1));
        assert!(c.changed().is_empty());
        c.set_enabled(true);
        c.record(SignalId::new(2));
        c.record(SignalId::new(1));
        c.record(SignalId::new(2));
        assert_eq!(c.changed(), &[SignalId::new(2), SignalId::new(1)]);
        c.clear();
        assert!(c.changed().is_empty());
        c.record(SignalId::new(2));
        assert_eq!(c.changed(), &[SignalId::new(2)]);
    }

    /// 見る信号のマスクの外は記録しない (m-3)。
    #[test]
    fn change_log_watch_mask() {
        let mut c = ChangeLog::new(4);
        c.set_enabled(true);
        assert!(c.wants(SignalId::new(3)));
        c.set_watch(vec![true, false, true, false]);
        assert!(!c.wants(SignalId::new(1)));
        assert!(!c.wants(SignalId::new(7)));
        c.record(SignalId::new(1));
        c.record(SignalId::new(2));
        c.record(SignalId::new(0));
        assert_eq!(c.changed(), &[SignalId::new(2), SignalId::new(0)]);
        c.set_enabled(false);
        assert!(!c.wants(SignalId::new(0)));
    }

    /// §21.7.2.1: 識別子コードは `!`〜`~` の列で、番号ごとに一意。
    #[test]
    fn id_codes_are_printable_and_unique() {
        assert_eq!(id_code(SignalId::new(0)), "!");
        assert_eq!(id_code(SignalId::new(1)), "\"");
        assert_eq!(id_code(SignalId::new(93)), "~");
        assert_eq!(id_code(SignalId::new(94)), "!\"");
        let mut seen = std::collections::BTreeSet::new();
        for i in 0..20_000 {
            let c = id_code(SignalId::new(i));
            assert!(c.bytes().all(|b| (b'!'..=b'~').contains(&b)));
            assert!(seen.insert(c));
        }
    }

    /// §21.7.2.3: 左を伸ばして読まれる規則に合う縮め方。
    #[test]
    fn compress_follows_left_extension() {
        assert_eq!(compress_bits("0000"), "0");
        assert_eq!(compress_bits("0101"), "101");
        assert_eq!(compress_bits("00x1"), "0x1");
        assert_eq!(compress_bits("xxx0"), "x0");
        assert_eq!(compress_bits("xxxx"), "x");
        assert_eq!(compress_bits("zz10"), "z10");
        assert_eq!(compress_bits("1000"), "1000");
        assert_eq!(compress_bits("0z"), "0z");
    }

    /// §21.7.2.3: スカラー `0!`、ベクタ `b1010 !`、実数 `r1.5 !`、4 値の x/z。
    #[test]
    fn value_lines() {
        let s0 = SignalId::new(0);
        let mut o = String::new();
        push_value(&mut o, VType::LOGIC1, &[1, 0], s0, false);
        push_value(&mut o, VType::LOGIC1, &[0, 1], s0, false);
        push_value(&mut o, VType::LOGIC1, &[1, 1], s0, false);
        push_value(&mut o, VType::int(4, false, true), &[0b1010, 0], s0, false);
        push_value(
            &mut o,
            VType::int(4, false, true),
            &[0b0110, 0b0100],
            s0,
            false,
        );
        push_value(&mut o, VType::int(4, false, true), &[0, 0b1100], s0, false);
        push_value(&mut o, VType::int(8, false, false), &[3], s0, false);
        push_value(&mut o, VType::int(8, false, true), &[0, 0], s0, true);
        push_value(&mut o, VType::Real, &[1.5f64.to_bits()], s0, false);
        push_value(&mut o, VType::Event, &[7], s0, false);
        assert_eq!(
            o,
            "1!\nz!\nx!\nb1010 !\nb0x10 !\nbz00 !\nb11 !\nbx !\nr1.5 !\n1!\n"
        );
        // 65 ビット (2 ワード) の最上位
        let mut o = String::new();
        push_value(
            &mut o,
            VType::int(65, false, true),
            &[0, 1, 0, 0],
            s0,
            false,
        );
        assert_eq!(o, format!("b1{} !\n", "0".repeat(64)));
    }
}
