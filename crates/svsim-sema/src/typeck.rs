//! 型検査と幅・符号の決定、`TExpr` (IEEE 1800-2023 §11.6, §11.8、plan.md §4.3、§4.4、M1-T11)。
//!
//! # 使い方 (エラボ、M1-T12)
//! 特殊化 (モジュール × パラメータ値) ごとに [`TyCx`] を作り、上書きするパラメータの値を
//! [`TyCx::set_param_override`] で与えてから [`typeck_module`] を呼ぶ。結果は
//! - [`TyCx::texprs`]: 型付きの式木 ([`TExpr`]) の表。すべてのノードに [`VType`] が付き、文脈で決まる
//!   拡張・切り詰め・実数変換・2/4 値の変換は [`TExprKind::Conv`] として挿入済み。
//! - [`TyCx::root`]: HIR の式 (文・連続代入・宣言の初期値・ポートの式・引数など、文の位置にある式) から
//!   その型付きの木への対応。式の内側のノードは対応を持たない。
//! - [`TyCx::decl_type`]: 宣言の型 ([`DeclType`])。[`TyCx::param_value`]: パラメータの値。
//! - [`TyCx::take_diags`] で診断を取り出す。
//!
//! 親の側のポート接続の式は [`typeck_port_conn`]、パラメータの上書きの式は [`typeck_expr`] +
//! [`crate::consteval::eval_const`] で、親の [`TyCx`] の中で型付けする。下向きの階層名の型は
//! [`HierTypes`] でエラボから受け取る。
//!
//! # 幅・符号の決め方 (§11.8.2 の手順。plan.md §4.3)
//! 1. 下から上 ([`TyCx::sd`]): 各ノードの自己決定の型 (幅、符号、実数か、2/4 値) を求める。
//! 2. 式全体の型を決める。代入なら左辺の幅も入れる (`max(右辺, 左辺)`、§11.6.1)。符号は文脈決定の
//!    オペランドがすべて符号付きのときだけ符号付き (§11.8.1。左辺の符号は使わない)。
//! 3. 上から下 (`TyCx::emit`): 文脈決定のオペランドに決まった型を伝え、それ以上伝わらない境界
//!    (葉、比較・論理演算・縮約・連結・選択・呼び出しなどの自己決定の結果) で [`ConvKind::Extend`] を
//!    挿入する。拡張の符号は**伝わってきた型の符号** (§11.8.2、M1-TP Q-5)。
//! 4. 実数: 文脈決定のオペランドのどれかが実数なら演算は実数。整数の部分木は、**それ自身の中で自己決定の
//!    型で評価してから** [`ConvKind::ToReal`] で変換する (§11.8.2 の例外、R-13)。
//! 5. 代入の最後: 左辺の幅への [`ConvKind::Truncate`]、2/4 値の変換。
//! 6. 比較: オペランドの拡張は比較の中だけ。両方が符号付きのときだけ符号付きの比較。結果は 1 ビット符号なし。
//! 7. 2/4 値の混在: 自己決定のオペランド (シフト量、`?:` の条件、べきの指数) を含め、4 値のオペランドが
//!    あれば演算は 4 値 (M0 plan §3.5.1)。例外: 選択の結果は元の値の 2/4 値 (2 値を X の添字で読むと 0)。
//! 8. 複製の回数は非負の定数。回数 0 は、正の幅の要素を他に含む連結の中でだけ許す (§11.4.12.1、R-32)。
//!
//! ノードの型の約束: 文脈決定の演算 (`+`、`&`、`?:` 等) のオペランドは、そのノードと同じ幅・同じ 2/4 値・
//! 同じ実数の別を持つ (符号は違ってよい。演算の符号はノードの型の符号)。
//!
//! # 規格で決まらず暫定で決めたこと (報告事項)
//! - 整数リテラル (文字列リテラルを含む) は 4 値。
//! - 変換ノードの順は「幅の変換 → 2/4 値の変換」。
//! - `===`/`!==` を含む比較の結果の 2/4 値はオペランドの 2/4 値に従う。
//! - 代入の切り詰めの警告 (`SM0122`) は lint 相当で、[`TyOptions::lint`] が真のときだけ出す (VCS は
//!   既定で出さない)。出すのは右辺が演算を含まない形 (名前、選択、連結、複製、サイズ付きリテラル、
//!   関数呼び出し) のときだけ (`a = a + 1` のような 32 ビットの定数による幅の広がりで警告しないため)。
//!   ポートの幅の違い (`SM0123`、§23.3.3) は既定で出す。
//! - 書式の誤り (`$display("%d %d", a)`) は警告 (`SM0113`、[要VCS確認 V-53])。
//! - 連結・複製の要素のサイズなしの定数 (`{1, a}`) はエラー (`SM0117`、§11.4.12、[要VCS確認 V-54])。
//! - 非 ANSI のポートで片方だけに範囲がある (`output [7:0] q; reg q;`) ときは、範囲のある方を使う。
//!
//! # M2a (M2-T5) で足した検査
//! - min:typ:max (§11.11) は [`TyOptions::delays`] で選んだ 1 つだけを型付けする (既定 typ。遅延に
//!   限らない。[要VCS確認 V-107])。
//! - 遅延: 連続代入の遅延は自己決定で型付けするだけ (定数でなくてよい)。ゲート・ネットの遅延は定数で
//!   なければ M2 の制限 `UN0222`。
//! - ゲートの端子: 出力・双方向は左辺値、入力・制御は自己決定。幅が 1 でなければ警告 `SM0127`
//!   (最下位のビットを使う。記憶。[要VCS確認 V-120])。実数などは `SM0115`。
//! - 手続き的連続代入 (§10.6): 対象の定数でない選択は `SM0126`、右辺は対象の型への代入の文脈。
//! - `inout` ポートの接続 (§23.3.3、[`typeck_port_conn`]): 変数は `SM0125`、定数でない選択は M2 の制限
//!   `UN0223`。演算などの式は従来どおり `SM0018`。
//! - `%v` (§21.2.1.5) は `UN0218` にしない。
//!
//! # 深さ
//! 式の木の深さは `max_expr_depth` (2048) で抑えられるので再帰でたどる。再帰の経路のフレームを小さく
//! 保つため、`emit`/`sd`/`own` は振り分けだけを行い、種類ごとの処理は `#[inline(never)]` の関数に分ける
//! (実測値は `tests/typeck_stack.rs`)。文は作業用の列で反復してたどる (else-if の連鎖は HIR で平ら)。

use std::collections::{HashMap, HashSet};

use svsim_common::diag::{DiagCode, DiagSink, Diagnostic, Label};
use svsim_common::intern::Interner;
use svsim_common::source::Span;
use svsim_common::{Idx, IndexVec};
use svsim_logic::fmt::FmtRadix;
use svsim_logic::literal::{LiteralError, Radix, parse_based, parse_unsized_decimal};
use svsim_logic::{LogicVec, MAX_WIDTH};
use svsim_mir::{ArgKind, FmtArg, FormatSpec, SysFuncId, VType};

use crate::codes;
use crate::consteval::{ConstError, ConstNote, ConstValue, eval_const, eval_const_noted};
use crate::hir::*;
use crate::types::{Bounds, DeclType, TypeError, value_type, with_sign};

svsim_common::define_index! {
    /// 型付きの式の ID ([`TyCx::texprs`] の添字)。
    pub struct TExprId;
}
svsim_common::define_index! {
    /// 定数の ID ([`TyCx::consts`] の添字)。
    pub struct ConstId;
}

/// 型付きの式 1 個 (plan.md §4.3)。
#[derive(Clone, Debug, PartialEq)]
pub struct TExpr {
    /// 形。
    pub kind: TExprKind,
    /// 型 (幅、符号、2/4 値、実数)。
    pub ty: VType,
    /// 位置。
    pub span: Span,
    /// 部分木に、利用者の関数呼び出し、または副作用を持つシステム関数 (`$random`、`$value$plusargs` 等。
    /// `SysFuncInfo::has_side_effects`) を含むか。`?:` と `&&`/`||` の下ろし方に使う (R-8、N-3)。
    pub effects: bool,
}

impl TExpr {
    /// 回数 0 の複製 (§11.4.12.1: 要素を 1 回評価し、値は連結に入れない) か。
    pub fn is_zero_repl(&self) -> bool {
        matches!(self.kind, TExprKind::Repl { count: 0, .. })
    }
}

/// 文脈決定の単項演算子 (§11.4.3、§11.4.8)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TUnaryOp {
    /// `+`
    Plus,
    /// `-`
    Minus,
    /// `~`
    BitNot,
}

/// 文脈決定の 2 項演算子 (§11.4.3、§11.4.8)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TBinaryOp {
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/` (整数なら符号はノードの型)
    Div,
    /// `%`
    Mod,
    /// `&`
    And,
    /// `|`
    Or,
    /// `^`
    Xor,
    /// `~^`
    Xnor,
}

/// シフト (§11.4.10)。シフト量は自己決定。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ShiftOp {
    /// `<<`
    Shl,
    /// `>>`
    Shr,
    /// `<<<`
    AShl,
    /// `>>>` (ノードの型が符号付きなら算術シフト)
    AShr,
}

/// 比較 (§11.4.4、§11.4.5)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum CompareOp {
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `===`
    CaseEq,
    /// `!==`
    CaseNe,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
}

/// 論理演算 (§11.4.7)。オペランドは自己決定。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum LogicalOp {
    /// `&&`
    And,
    /// `||`
    Or,
}

/// 縮約 (§11.4.9)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ReduceOp {
    /// `&`
    And,
    /// `~&`
    Nand,
    /// `|`
    Or,
    /// `~|`
    Nor,
    /// `^`
    Xor,
    /// `~^`
    Xnor,
}

/// 選択の種類 (§11.5)。ビット位置は LSB を 0 とする物理位置に正規化してある (MIR の `BitSel` と同じ)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SelectKind {
    /// unpacked 配列の要素 (1 次元分)。添字は宣言の範囲の値のまま (正規化は `ArrayLayout`)。
    Elem {
        /// 添字 (自己決定)。
        index: TExprId,
    },
    /// 静的なビット範囲 `[lo, lo + width)`。範囲外の部分は X (2 値は 0)。
    BitsConst {
        /// 先頭のビット位置 (LSB = 0。負や幅以上もありうる)。
        lo: i64,
        /// 幅。
        width: u32,
    },
    /// 動的なビット範囲。先頭のビット位置は `lo` の値 (符号は `lo` の型)。X なら全体が X。
    BitsDyn {
        /// 先頭のビット位置を計算する式。
        lo: TExprId,
        /// 幅。
        width: u32,
    },
}

/// 呼ぶ関数・タスク。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TCallee {
    /// このモジュールの関数・タスク。
    Subr(SubrId),
    /// 下向きの階層名 (HIR の呼び出しの式。エラボが解決する)。
    Hier(ExprId),
}

/// 変換の種類 (plan.md §4.3)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ConvKind {
    /// 拡張。`signed` なら符号拡張 (伝わってきた型の符号。§11.8.2、Q-5)。
    Extend {
        /// 符号拡張するか。
        signed: bool,
    },
    /// 上位を切り詰める。
    Truncate,
    /// 整数 → 実数。`signed` は元の整数の符号 (§6.12.1)。
    ToReal {
        /// 元の整数が符号付きか。
        signed: bool,
    },
    /// 実数 → 整数 (§6.12.1: 0 から遠い方へ四捨五入)。結果の型はノードの型。
    RealToInt,
    /// 2 値 → 4 値。
    ToFourState,
    /// 4 値 → 2 値 (§6.11.2: X/Z → 0)。
    ToTwoState,
}

/// 型付きの式の形 (plan.md §4.3)。
#[derive(Clone, Debug, PartialEq)]
pub enum TExprKind {
    /// 定数 (リテラル、パラメータの値)。
    Const(ConstId),
    /// このモジュールの変数・ネット・名前付きイベント。
    Signal(DeclId),
    /// 下向きの階層名 (HIR の `HierName` の式。エラボが解決する)。
    Hier(ExprId),
    /// 単項演算 (文脈決定)。
    Unary {
        /// 演算子。
        op: TUnaryOp,
        /// オペランド。
        arg: TExprId,
    },
    /// 2 項演算 (文脈決定)。
    Binary {
        /// 演算子。
        op: TBinaryOp,
        /// 左。
        lhs: TExprId,
        /// 右。
        rhs: TExprId,
    },
    /// シフト。
    Shift {
        /// 演算子。
        op: ShiftOp,
        /// シフトされる値 (文脈決定)。
        value: TExprId,
        /// シフト量 (自己決定、符号なしとして解釈)。
        amount: TExprId,
    },
    /// べき乗 (§11.4.3 表 11-4)。整数なら指数は自己決定、実数なら両方実数。
    Pow {
        /// 底。
        base: TExprId,
        /// 指数。
        exp: TExprId,
    },
    /// 比較。結果は 1 ビット符号なし。
    Compare {
        /// 演算子。
        op: CompareOp,
        /// 左。
        lhs: TExprId,
        /// 右。
        rhs: TExprId,
        /// 比較の中で決めた符号 (両方が符号付きのときだけ真)。
        signed: bool,
    },
    /// 論理演算。結果は 1 ビット符号なし。
    Logical {
        /// 演算子。
        op: LogicalOp,
        /// 左。
        lhs: TExprId,
        /// 右。
        rhs: TExprId,
    },
    /// `!x`。結果は 1 ビット符号なし。
    LogNot {
        /// オペランド (自己決定)。
        arg: TExprId,
    },
    /// 縮約。結果は 1 ビット符号なし。
    Reduce {
        /// 演算子。
        op: ReduceOp,
        /// オペランド (自己決定)。
        arg: TExprId,
    },
    /// `c ? t : e`。
    Cond {
        /// 条件 (自己決定)。
        c: TExprId,
        /// 真。
        t: TExprId,
        /// 偽。
        e: TExprId,
    },
    /// 連結 (先頭が MSB 側)。回数 0 の複製は、副作用が無ければ取り除いてある。あれば `count` が 0 の
    /// [`TExprKind::Repl`] で残る ([`TExpr::is_zero_repl`]。値には入れない)。
    Concat(Vec<TExprId>),
    /// 複製。`count` が 0 なら、要素を 1 回評価して値を捨てる (§11.4.12.1)。連結・複製の要素にだけ現れ、
    /// 型は意味を持たない (1 ビット)。
    Repl {
        /// 回数。
        count: u32,
        /// 要素 (連結と同じ)。
        items: Vec<TExprId>,
    },
    /// 選択。
    Select {
        /// 選択される値。
        base: TExprId,
        /// 選択。
        sel: SelectKind,
    },
    /// min:typ:max (§11.11)。選んだ式 ([`TyOptions::delays`]。既定は typ、V-38)。
    MinTypMax {
        /// 選んだ式。
        chosen: TExprId,
    },
    /// 関数呼び出し。引数は input なら仮引数の型に変換済み (代入と同じ)、output/inout なら左辺値。
    Call {
        /// 呼ぶ関数。
        callee: TCallee,
        /// 引数。
        args: Vec<TExprId>,
    },
    /// システム関数の呼び出し。表の `ArgKind::Memory`・`ScopeOrSignal` の引数と空の引数は `None`
    /// (HIR の式をそのまま使う)。
    SysCall {
        /// 関数。
        func: SysFuncId,
        /// 引数。
        args: Vec<Option<TExprId>>,
    },
    /// 変換。
    Conv {
        /// 元の式。
        arg: TExprId,
        /// 変換の種類。
        kind: ConvKind,
    },
    /// 誤り (診断済み)。
    Error,
}

/// 式の文脈 (plan.md §4.3)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ctx {
    /// 自己決定。
    SelfDetermined,
    /// 型 `lhs` の左辺への代入 (結果は左辺の幅・2/4 値に変換済み)。
    Assign {
        /// 左辺の型。
        lhs: VType,
    },
    /// 条件 (`if`、`while`、`?:` 等。自己決定。真理値は使う側が求める。§12.4)。
    Condition,
    /// 添字 (自己決定。実数は不可)。
    Index,
}

/// 関数・タスクの型 (仮引数と戻り値)。
#[derive(Clone, Debug, PartialEq)]
pub struct SubrSig {
    /// 関数かタスクか。
    pub kind: SubrKind,
    /// 戻り値の型 (タスクは `None`)。
    pub ret: Option<VType>,
    /// 仮引数の方向と型 (宣言の順)。
    pub args: Vec<(PortDir, VType)>,
}

/// 下向きの階層名の型 (エラボが与える。§23.6)。
pub trait HierTypes {
    /// 階層名の信号の型。分からなければ `None` (`SM0114`)。
    fn signal(&self, path: &HierPath) -> Option<DeclType>;
    /// 階層名の関数・タスクの型。分からなければ `None` (`SM0114`)。
    fn subr(&self, path: &HierPath) -> Option<SubrSig>;
}

/// 階層名を解決しない [`HierTypes`] (単体テスト・エラボ前)。
#[derive(Clone, Copy, Debug, Default)]
pub struct NoHier;

impl HierTypes for NoHier {
    fn signal(&self, _: &HierPath) -> Option<DeclType> {
        None
    }
    fn subr(&self, _: &HierPath) -> Option<SubrSig> {
        None
    }
}

/// 型検査と定数評価の設定。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TyOptions {
    /// 定数関数の呼び出しの深さの上限 (plan.md §4.2、R-7。ちょうどまで許す、Q-7)。
    pub max_call_depth: u32,
    /// 定数評価 1 回の燃料 (実行する文とループの回数)。
    pub const_fuel: u64,
    /// 定数評価の入れ子の上限 (式の評価と文の実行の入れ子を、定数関数の呼び出しをまたいで合計した数)。
    /// Rust の再帰で評価するので、2 MiB のスレッドで溢れない値を実測で決めた (`tests/typeck_stack.rs`)。
    /// 超えたら `SM0109`。
    pub max_eval_depth: u32,
    /// lint 相当の警告 (代入の切り詰め `SM0122`) を出す。既定は出さない (VCS は既定で出さない)。
    pub lint: bool,
    /// min:typ:max (§11.11) のどれを選ぶか。既定は typ (M1 の V-38)。driver の `--delays=min|typ|max`・
    /// `+mindelays` 等 (plan.md §4.11、M2-T16a が配線) で変える。遅延に限らず、すべての min:typ:max の
    /// 式に効く ([要VCS確認 V-107])。
    pub delays: DelaySelect,
}

impl Default for TyOptions {
    fn default() -> Self {
        TyOptions {
            max_call_depth: 256,
            const_fuel: 1_000_000,
            max_eval_depth: DEFAULT_MAX_EVAL_DEPTH,
            lint: false,
            delays: DelaySelect::Typ,
        }
    }
}

/// min:typ:max の選択 (§11.11、§28.16.1 推定。plan.md §4.11)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum DelaySelect {
    /// min
    Min,
    /// typ (既定)
    #[default]
    Typ,
    /// max
    Max,
}

impl DelaySelect {
    /// `(min, typ, max)` から選ぶ。
    pub fn pick<T>(self, min: T, typ: T, max: T) -> T {
        match self {
            DelaySelect::Min => min,
            DelaySelect::Typ => typ,
            DelaySelect::Max => max,
        }
    }
}

/// [`TyOptions::max_eval_depth`] の既定値。
pub const DEFAULT_MAX_EVAL_DEPTH: u32 = 3072;

#[derive(Clone, Debug)]
enum Slot<T> {
    Empty,
    Busy,
    Done(T),
}

/// 型検査の文脈 (特殊化 1 個分)。
pub struct TyCx<'a> {
    /// 対象のモジュール。
    pub module: &'a ModuleDef,
    interner: &'a Interner,
    hier: &'a dyn HierTypes,
    /// 設定。
    pub opts: TyOptions,
    /// 型付きの式。
    pub texprs: IndexVec<TExprId, TExpr>,
    /// 定数。
    pub consts: IndexVec<ConstId, ConstValue>,
    roots: Vec<Option<TExprId>>,
    own_memo: Vec<Option<TExprId>>,
    sd_memo: Vec<Option<VType>>,
    count_memo: HashMap<ExprId, Option<u32>>,
    xz_lits: HashSet<TExprId>,
    decl_types: Vec<Slot<DeclType>>,
    param_over: HashMap<DeclId, ConstValue>,
    param_vals: Vec<Slot<ConstValue>>,
    subr_state: Vec<u8>,
    /// 循環を診断したパラメータ (§6.20.2: パラメータは自分自身に依存できない)。
    param_cycle: HashSet<DeclId>,
    diags: DiagSink,
}

const LOGIC1: VType = VType::LOGIC1;

fn fs(t: VType) -> bool {
    t.is_four_state()
}

fn is_real(t: VType) -> bool {
    t == VType::Real
}

fn is_value(t: VType) -> bool {
    t.is_int() || is_real(t)
}

fn add_fs(t: VType, f: bool) -> VType {
    match t {
        VType::Int {
            width,
            signed,
            four_state,
        } => VType::int(width, signed, four_state || f),
        o => o,
    }
}

/// 文脈決定の 2 項演算の自己決定の型 (オペランドの型から)。
fn sd_binary_type(op: BinaryOp, a: VType, b: VType) -> VType {
    match op {
        BinaryOp::Pow => {
            if is_real(a) || is_real(b) {
                VType::Real
            } else {
                add_fs(a, fs(b))
            }
        }
        BinaryOp::Shl | BinaryOp::Shr | BinaryOp::AShl | BinaryOp::AShr => add_fs(a, fs(b)),
        _ => combine(a, b),
    }
}

/// 2 つの文脈決定のオペランドの共通の型 (§11.6.1、§11.8.1)。
fn combine(a: VType, b: VType) -> VType {
    match (a, b) {
        (VType::Real, x) | (x, VType::Real) if is_value(x) => VType::Real,
        (
            VType::Int {
                width: w1,
                signed: s1,
                four_state: f1,
            },
            VType::Int {
                width: w2,
                signed: s2,
                four_state: f2,
            },
        ) => VType::int(w1.max(w2), s1 && s2, f1 || f2),
        _ => LOGIC1,
    }
}

impl<'a> TyCx<'a> {
    /// 文脈を作る。
    pub fn new(
        module: &'a ModuleDef,
        interner: &'a Interner,
        hier: &'a dyn HierTypes,
        opts: TyOptions,
    ) -> Self {
        let ne = module.exprs.len();
        TyCx {
            module,
            interner,
            hier,
            opts,
            texprs: IndexVec::new(),
            consts: IndexVec::new(),
            roots: vec![None; ne],
            own_memo: vec![None; ne],
            sd_memo: vec![None; ne],
            count_memo: HashMap::new(),
            xz_lits: HashSet::new(),
            decl_types: vec![Slot::Empty; module.decls.len()],
            param_over: HashMap::new(),
            param_vals: vec![Slot::Empty; module.decls.len()],
            subr_state: vec![0; module.subrs.len()],
            param_cycle: HashSet::new(),
            diags: DiagSink::new(),
        }
    }

    /// パラメータ `d` の値を上書きする (§23.10.2。型付けの前に呼ぶ)。値は上書きの式の値そのもの。
    /// パラメータに型・範囲があれば、その型に変換する (§6.20.2)。
    pub fn set_param_override(&mut self, d: DeclId, v: ConstValue) {
        self.param_over.insert(d, v);
    }

    /// 宣言 `d` の型を与える (型付けの前に呼ぶ)。HIR の型の構文から作らずにこの型を使う。
    /// M1 のソースからは作れない 2 値の型を単体テストで使うため (test-plan TC76、Q-6)。
    pub fn set_decl_type(&mut self, d: DeclId, t: DeclType) {
        self.decl_types[d.index()] = Slot::Done(t);
    }

    /// 型付きの式。
    pub fn texpr(&self, id: TExprId) -> &TExpr {
        &self.texprs[id]
    }

    /// HIR の式 `e` (文の位置の式) の型付きの木。
    pub fn root(&self, e: ExprId) -> Option<TExprId> {
        self.roots[e.index()]
    }

    /// これまでの診断。
    pub fn diagnostics(&self) -> &[Diagnostic] {
        self.diags.diagnostics()
    }

    /// 診断を取り出す。
    pub fn take_diags(&mut self) -> DiagSink {
        std::mem::take(&mut self.diags)
    }

    fn error(&mut self, code: DiagCode, span: Span, msg: impl Into<String>) {
        self.diags.emit(
            Diagnostic::error(msg)
                .with_code(code)
                .with_label(Label::primary(span, "")),
        );
    }

    fn warn(&mut self, code: DiagCode, span: Span, msg: impl Into<String>) {
        self.diags.emit(
            Diagnostic::warning(msg)
                .with_code(code)
                .with_label(Label::primary(span, "")),
        );
    }

    fn name(&self, d: DeclId) -> &str {
        self.interner.resolve(self.module.decls[d].name)
    }

    fn espan(&self, e: ExprId) -> Span {
        self.module.exprs[e].span
    }

    // --------------------------------------------------------------------------------------------
    // ノードの作成
    // --------------------------------------------------------------------------------------------

    fn push(&mut self, kind: TExprKind, ty: VType, span: Span) -> TExprId {
        let ef = |id: &TExprId| self.texprs[*id].effects;
        let effects = match &kind {
            TExprKind::Const(_) | TExprKind::Signal(_) | TExprKind::Hier(_) | TExprKind::Error => {
                false
            }
            TExprKind::Call { .. } => true,
            TExprKind::SysCall { func, args } => {
                func.info().has_side_effects || args.iter().flatten().any(ef)
            }
            TExprKind::Unary { arg, .. }
            | TExprKind::LogNot { arg }
            | TExprKind::Reduce { arg, .. }
            | TExprKind::Conv { arg, .. }
            | TExprKind::MinTypMax { chosen: arg } => ef(arg),
            TExprKind::Binary { lhs, rhs, .. }
            | TExprKind::Compare { lhs, rhs, .. }
            | TExprKind::Logical { lhs, rhs, .. }
            | TExprKind::Shift {
                value: lhs,
                amount: rhs,
                ..
            }
            | TExprKind::Pow {
                base: lhs,
                exp: rhs,
            } => ef(lhs) || ef(rhs),
            TExprKind::Cond { c, t, e } => ef(c) || ef(t) || ef(e),
            TExprKind::Concat(v) | TExprKind::Repl { items: v, .. } => v.iter().any(ef),
            TExprKind::Select { base, sel } => {
                ef(base)
                    || match sel {
                        SelectKind::Elem { index: i } | SelectKind::BitsDyn { lo: i, .. } => ef(i),
                        SelectKind::BitsConst { .. } => false,
                    }
            }
        };
        self.texprs.push(TExpr {
            kind,
            ty,
            span,
            effects,
        })
    }

    fn push_const(&mut self, v: ConstValue, ty: VType, span: Span) -> TExprId {
        let c = self.consts.push(v);
        self.push(TExprKind::Const(c), ty, span)
    }

    fn err_node(&mut self, ty: VType, span: Span) -> TExprId {
        self.push(TExprKind::Error, ty, span)
    }

    /// `id` を型 `t` に変換する (幅 → 2/4 値の順。整数⇔実数)。
    fn coerce(&mut self, id: TExprId, t: VType) -> TExprId {
        let from = self.texprs[id].ty;
        let span = self.texprs[id].span;
        if matches!(self.texprs[id].kind, TExprKind::Error) {
            if from != t && is_value(t) {
                return self.err_node(t, span);
            }
            return id;
        }
        match (from, t) {
            (
                VType::Int {
                    width: fw,
                    four_state: ff,
                    ..
                },
                VType::Int {
                    width: tw,
                    signed: ts,
                    four_state: tf,
                },
            ) => {
                let mut cur = id;
                if fw < tw {
                    cur = self.push(
                        TExprKind::Conv {
                            arg: cur,
                            kind: ConvKind::Extend { signed: ts },
                        },
                        VType::int(tw, ts, ff),
                        span,
                    );
                } else if fw > tw {
                    cur = self.push(
                        TExprKind::Conv {
                            arg: cur,
                            kind: ConvKind::Truncate,
                        },
                        VType::int(tw, ts, ff),
                        span,
                    );
                }
                if ff != tf {
                    let kind = if tf {
                        ConvKind::ToFourState
                    } else {
                        ConvKind::ToTwoState
                    };
                    let s = self.texprs[cur].ty.is_signed();
                    cur = self.push(
                        TExprKind::Conv { arg: cur, kind },
                        VType::int(tw, s, tf),
                        span,
                    );
                }
                cur
            }
            (VType::Int { signed, .. }, VType::Real) => self.push(
                TExprKind::Conv {
                    arg: id,
                    kind: ConvKind::ToReal { signed },
                },
                VType::Real,
                span,
            ),
            (VType::Real, VType::Int { .. }) => self.push(
                TExprKind::Conv {
                    arg: id,
                    kind: ConvKind::RealToInt,
                },
                t,
                span,
            ),
            _ => id,
        }
    }

    // --------------------------------------------------------------------------------------------
    // 宣言の型とパラメータ
    // --------------------------------------------------------------------------------------------

    /// 宣言 `d` の型 (§6.8、§6.20.2、§7.4)。範囲の式を定数評価する。誤りは 1 回だけ診断する。
    pub fn decl_type(&mut self, d: DeclId) -> DeclType {
        match &self.decl_types[d.index()] {
            Slot::Done(t) => return t.clone(),
            Slot::Busy => {
                if matches!(self.module.decls[d].kind, DeclKind::Param { .. }) {
                    self.param_cycle_hit(d);
                    return DeclType::scalar(VType::INTEGER);
                }
                return DeclType::error();
            }
            Slot::Empty => {}
        }
        self.decl_types[d.index()] = Slot::Busy;
        let t = self.compute_decl_type(d);
        self.decl_types[d.index()] = Slot::Done(t.clone());
        t
    }

    #[inline(never)]
    fn compute_decl_type(&mut self, d: DeclId) -> DeclType {
        let m = self.module;
        let decl = &m.decls[d];
        match decl.kind {
            DeclKind::Param { .. } => {
                let _ = self.param_value(d);
                match &self.decl_types[d.index()] {
                    Slot::Done(t) => t.clone(),
                    _ => DeclType::error(),
                }
            }
            DeclKind::Event => DeclType::scalar(VType::Event),
            DeclKind::Genvar => DeclType::scalar(VType::INTEGER),
            DeclKind::Var | DeclKind::Net(_) => {
                let mut signing = decl.ty.signing;
                let mut packed = decl.ty.packed;
                if let DeclRole::Port {
                    port_ty: Some(pt), ..
                }
                | DeclRole::SubrArg {
                    port_ty: Some(pt), ..
                } = &decl.role
                {
                    // §23.2.2.1: どちらかが signed なら signed。範囲は同じでなければならない。
                    // 関数・タスクの旧形式の引数 (`input [7:0] x; reg [7:0] x;`) も同じ規則。
                    if pt.signing == Some(true) {
                        signing = Some(true);
                    }
                    match (pt.packed, packed) {
                        (Some(a), Some(b)) => {
                            let ba = self.eval_range(a);
                            let bb = self.eval_range(b);
                            if let (Some(x), Some(y)) = (ba, bb)
                                && x != y
                            {
                                let n = self.name(d).to_owned();
                                self.error(
                                    codes::SM0111,
                                    b.span,
                                    format!(
                                        "range of `{n}` differs from its port declaration \
                                         ([{}:{}] vs [{}:{}])",
                                        y.left, y.right, x.left, x.right
                                    ),
                                );
                            }
                        }
                        (Some(a), None) => packed = Some(a),
                        _ => {}
                    }
                }
                self.build_type(decl.ty.base, signing, packed, &decl.ty.unpacked, decl.span)
            }
        }
    }

    fn build_type(
        &mut self,
        base: BaseType,
        signing: Option<bool>,
        packed: Option<HirRange>,
        unpacked: &[HirRange],
        span: Span,
    ) -> DeclType {
        let pb = match packed {
            Some(r) => match self.eval_range(r) {
                Some(b) => Some(b),
                None => return DeclType::error(),
            },
            None => None,
        };
        let (vtype, packed) = match value_type(base, signing, pb) {
            Ok(v) => v,
            Err(TypeError::TooWide(w)) => {
                self.error(
                    codes::SM0106,
                    packed.map_or(span, |r| r.span),
                    format!("width {w} exceeds the maximum width ({MAX_WIDTH})"),
                );
                return DeclType::error();
            }
            Err(TypeError::RangeOnNonInteger) => {
                self.error(
                    codes::SM0115,
                    packed.map_or(span, |r| r.span),
                    "a packed range cannot be given to this type",
                );
                (
                    value_type(base, signing, None).map_or(LOGIC1, |v| v.0),
                    None,
                )
            }
        };
        let mut un = Vec::new();
        for r in unpacked {
            match self.eval_range(*r) {
                Some(b) => un.push(b),
                None => return DeclType::error(),
            }
        }
        DeclType {
            vtype,
            packed,
            unpacked: un,
        }
    }

    /// 範囲 `[l:r]` を評価する (§7.4。定数で X/Z を含まない整数)。
    fn eval_range(&mut self, r: HirRange) -> Option<Bounds> {
        let l = self.const_i64(r.left, "range bound")?;
        let rr = self.const_i64(r.right, "range bound")?;
        Some(Bounds::new(l, rr))
    }

    /// 定数式 `e` を整数として評価する。誤りは診断して `None`。
    fn const_i64(&mut self, e: ExprId, what: &str) -> Option<i64> {
        let id = typeck_expr(self, e, Ctx::SelfDetermined);
        let span = self.espan(e);
        match self.eval_required(id) {
            Ok(ConstValue::Int { v, signed }) => {
                if v.has_unknown() {
                    self.error(
                        codes::SM0108,
                        span,
                        format!("{what} must not contain x or z"),
                    );
                    return None;
                }
                match v.to_i64(signed) {
                    Some(x) => Some(x),
                    None => {
                        self.error(codes::SM0108, span, format!("{what} is too large"));
                        None
                    }
                }
            }
            Ok(ConstValue::Str(s)) => {
                let v = LogicVec::from_string_bytes(8 * (s.len().max(1) as u32), &s);
                match v.to_i64(false) {
                    Some(x) => Some(x),
                    None => {
                        self.error(codes::SM0108, span, format!("{what} is too large"));
                        None
                    }
                }
            }
            Ok(ConstValue::Real(_)) => {
                self.error(codes::SM0108, span, format!("{what} must be an integer"));
                None
            }
            Err(err) => {
                self.report_const_err(err, span, what);
                None
            }
        }
    }

    /// 定数式でなければならない位置 (パラメータの値、範囲、複製の回数) の式を評価し、評価中の
    /// 注意 ([`ConstNote`]) を警告にする。誤りの診断は呼び出し側 ([`Self::report_const_err`])。
    fn eval_required(&mut self, id: TExprId) -> Result<ConstValue, ConstError> {
        let (r, notes) = eval_const_noted(self, id);
        for n in notes {
            match n {
                ConstNote::Clog2Unknown(sp) => self.warn(
                    codes::SM0124,
                    sp,
                    "the argument of `$clog2` in a constant expression contains x or z; \
                     the result is x",
                ),
            }
        }
        r
    }

    /// 定数評価の誤りを診断する。
    pub(crate) fn report_const_err(&mut self, err: ConstError, span: Span, what: &str) {
        match err {
            ConstError::Diagnosed => {}
            ConstError::NotConstant(sp) => {
                self.error(
                    codes::SM0107,
                    span,
                    format!("{what} must be a constant expression"),
                );
                if sp != span {
                    // 位置の補足は 1 つ目の診断に付けない (簡単のため)。
                }
            }
            ConstError::DepthExceeded(sp) => self.error(
                codes::SM0109,
                sp,
                format!(
                    "constant evaluation is nested too deeply (limits: {} constant function calls, \
                     {} nested expressions and statements)",
                    self.opts.max_call_depth, self.opts.max_eval_depth
                ),
            ),
            ConstError::FuelExhausted(sp) => self.error(
                codes::SM0110,
                sp,
                "constant function evaluation did not finish (fuel exhausted)",
            ),
            ConstError::Unsupported(sp, msg) if msg == crate::consteval::UNSUPPORTED_ARRAY => self
                .error(
                    codes::UN0219,
                    sp,
                    format!("unsupported: {msg} (planned for M3)"),
                ),
            ConstError::Unsupported(sp, msg) => self.error(
                codes::SM0108,
                sp,
                format!("{msg} is not allowed in a constant function"),
            ),
        }
    }

    /// パラメータ `d` の値 (§6.20.2。型・範囲があればその型に変換済み)。誤りなら 0 (32 ビット)。
    pub fn param_value(&mut self, d: DeclId) -> ConstValue {
        match &self.param_vals[d.index()] {
            Slot::Done(v) => return v.clone(),
            Slot::Busy => {
                // 循環 (自分の値の計算の途中で自分を参照した。定数関数を経由する場合を含む)。
                // 型 (decl_type の Busy) と同じ 32 ビット符号付きの誤り値にそろえる。
                self.param_cycle_hit(d);
                return ConstValue::int(LogicVec::zero(32), true);
            }
            Slot::Empty => {}
        }
        self.param_vals[d.index()] = Slot::Busy;
        self.decl_types[d.index()] = Slot::Busy;
        let (t, v) = self.compute_param(d);
        self.decl_types[d.index()] = Slot::Done(t);
        self.param_vals[d.index()] = Slot::Done(v.clone());
        v
    }

    /// パラメータの循環を 1 回だけ診断する (`SM0116`)。
    #[cold]
    #[inline(never)]
    fn param_cycle_hit(&mut self, d: DeclId) {
        if self.param_cycle.insert(d) {
            let n = self.name(d).to_owned();
            let sp = self.module.decls[d].span;
            self.error(
                codes::SM0116,
                sp,
                format!("the value of parameter `{n}` depends on itself (§6.20.2)"),
            );
        }
    }

    #[inline(never)]
    fn compute_param(&mut self, d: DeclId) -> (DeclType, ConstValue) {
        let (t, v) = self.compute_param_inner(d);
        if self.param_cycle.contains(&d) {
            // 循環したパラメータは、型と同じ幅の 0 (誤り値) にする。
            return (t.clone(), ConstValue::zero_of(t.vtype));
        }
        (t, v)
    }

    #[inline(never)]
    fn compute_param_inner(&mut self, d: DeclId) -> (DeclType, ConstValue) {
        let m = self.module;
        let decl = &m.decls[d];
        let ty = &decl.ty;
        // §6.20.2: 型か範囲があればその型。
        let explicit = if ty.base != BaseType::Implicit || ty.packed.is_some() {
            Some(self.build_type(ty.base, ty.signing, ty.packed, &[], decl.span))
        } else {
            None
        };
        let raw = if let Some(v) = self.param_over.get(&d) {
            Some(v.clone())
        } else if let Some(init) = decl.init {
            let ctx = match &explicit {
                Some(t) if is_value(t.vtype) => Ctx::Assign { lhs: t.vtype },
                _ => Ctx::SelfDetermined,
            };
            let id = typeck_expr(self, init, ctx);
            match self.eval_required(id) {
                Ok(v) => Some(v),
                Err(e) => {
                    let n = format!("value of parameter `{}`", self.name(d));
                    self.report_const_err(e, m.exprs[init].span, &n);
                    None
                }
            }
        } else {
            let n = self.name(d).to_owned();
            self.error(
                codes::SM0107,
                decl.span,
                format!("parameter `{n}` has no value"),
            );
            None
        };
        let Some(raw) = raw else {
            let t = explicit.unwrap_or_else(|| DeclType::scalar(VType::INTEGER));
            let z = ConstValue::zero_of(t.vtype);
            return (t, z);
        };
        match explicit {
            Some(t) => {
                let v = raw.convert(t.vtype);
                (t, v)
            }
            None => {
                let vt = raw.natural_type();
                let vt = match ty.signing {
                    Some(s) => with_sign(vt, s),
                    None => vt,
                };
                let v = raw.convert(vt);
                (DeclType::scalar(vt), v)
            }
        }
    }

    /// 関数・タスク `s` の型。
    pub fn subr_sig(&mut self, s: SubrId) -> SubrSig {
        let m = self.module;
        let sd = &m.subrs[s];
        let ret = sd.ret.map(|r| self.decl_type(r).vtype);
        let mut args = Vec::new();
        for a in &sd.args {
            let dir = match &m.decls[*a].role {
                DeclRole::SubrArg { dir, .. } => *dir,
                _ => PortDir::Input,
            };
            args.push((dir, self.decl_type(*a).vtype));
        }
        SubrSig {
            kind: sd.kind,
            ret,
            args,
        }
    }

    /// 関数・タスク `s` の本体を型付けする (1 回だけ。定数関数の評価の前提)。
    pub fn ensure_subr_typed(&mut self, s: SubrId) {
        if self.subr_state[s.index()] != 0 {
            return;
        }
        self.subr_state[s.index()] = 1;
        let m = self.module;
        let sd = &m.subrs[s];
        for d in &m.scopes[sd.scope].decls {
            let _ = self.decl_type(*d);
        }
        check_stmt_tree(self, sd.body);
        self.subr_state[s.index()] = 2;
    }

    /// 計算済みの宣言の型 (定数評価から使う。未計算なら `None`)。
    pub(crate) fn cached_decl_vtype(&self, d: DeclId) -> Option<VType> {
        match &self.decl_types[d.index()] {
            Slot::Done(t) => Some(t.vtype),
            _ => None,
        }
    }

    /// 計算済みの宣言の型が unpacked 配列か。
    pub(crate) fn cached_is_array(&self, d: DeclId) -> bool {
        matches!(&self.decl_types[d.index()], Slot::Done(t) if t.is_array())
    }

    /// `s` の本体の型付けが済んでいるか。
    pub fn subr_typed(&self, s: SubrId) -> bool {
        self.subr_state[s.index()] == 2
    }

    // --------------------------------------------------------------------------------------------
    // 自己決定の型 (下から上)
    // --------------------------------------------------------------------------------------------

    /// 式 `e` の自己決定の型 (§11.6.1、§11.8.1)。
    pub fn sd(&mut self, e: ExprId) -> VType {
        if let Some(t) = self.sd_memo[e.index()] {
            return t;
        }
        let t = self.sd_compute(e);
        self.sd_memo[e.index()] = Some(t);
        t
    }

    #[inline(never)]
    fn sd_compute(&mut self, e: ExprId) -> VType {
        match self.emit_class(e) {
            EmitClass::Arith | EmitClass::OtherBinary => self.sd_binary(e),
            EmitClass::Unary => {
                let ExprKind::Unary { arg, .. } = self.module.exprs[e].kind else {
                    unreachable!()
                };
                self.sd(arg)
            }
            EmitClass::Cond => self.sd_cond(e),
            EmitClass::Leaf => {
                let id = self.own(e);
                self.texprs[id].ty
            }
        }
    }

    /// 文脈決定の 2 項演算の自己決定の型 (§11.6.1 表 11-21、§11.8.1)。
    #[inline(never)]
    fn sd_binary(&mut self, e: ExprId) -> VType {
        let ExprKind::Binary { op, lhs, rhs } = self.module.exprs[e].kind else {
            unreachable!()
        };
        let a = self.sd(lhs);
        let b = self.sd(rhs);
        sd_binary_type(op, a, b)
    }

    #[inline(never)]
    fn sd_cond(&mut self, e: ExprId) -> VType {
        match self.module.exprs[e].kind {
            ExprKind::Cond {
                cond,
                then_e,
                else_e,
            } => {
                let ct = self.sd(cond);
                let a = self.sd(then_e);
                let b = self.sd(else_e);
                add_fs(combine(a, b), fs(ct))
            }
            ExprKind::MinTypMax { min, typ, max } => {
                let x = self.opts.delays.pick(min, typ, max);
                self.sd(x)
            }
            _ => LOGIC1,
        }
    }

    // --------------------------------------------------------------------------------------------
    // 上から下
    // --------------------------------------------------------------------------------------------

    /// 自己決定で型付けする。
    pub(crate) fn emit_self(&mut self, e: ExprId) -> TExprId {
        let t = self.sd(e);
        self.emit(e, t)
    }

    /// 式 `e` を、伝わってきた型 `t` で型付けする (§11.8.2)。結果の幅・2/4 値・実数の別は `t` と同じ。
    pub(crate) fn emit(&mut self, e: ExprId, t: VType) -> TExprId {
        let s = self.sd(e);
        if !is_value(s) {
            return self.emit_nonvalue(e, s, t);
        }
        if is_real(s) != is_real(t) {
            return self.emit_boundary(e, s, t);
        }
        match self.emit_class(e) {
            EmitClass::Arith => self.emit_arith(e, t),
            EmitClass::OtherBinary => self.emit_binary(e, t),
            EmitClass::Unary => self.emit_unary(e, t),
            EmitClass::Cond => self.emit_cond(e, t),
            EmitClass::Leaf => self.emit_leaf(e, t),
        }
    }

    /// 実数と整数の境界 (§11.8.2 の例外、R-13): 自己決定で評価してから変換する。
    #[inline(never)]
    fn emit_boundary(&mut self, e: ExprId, s: VType, t: VType) -> TExprId {
        let id = self.emit(e, s);
        self.coerce(id, t)
    }

    /// `emit` の振り分け。
    #[inline(never)]
    fn emit_class(&self, e: ExprId) -> EmitClass {
        use BinaryOp as B;
        match &self.module.exprs[e].kind {
            ExprKind::Unary {
                op: UnaryOp::Plus | UnaryOp::Minus | UnaryOp::BitNot,
                ..
            } => EmitClass::Unary,
            ExprKind::Binary {
                op: B::Add | B::Sub | B::Mul | B::Div,
                ..
            } => EmitClass::Arith,
            ExprKind::Binary {
                op:
                    B::Mod
                    | B::BitAnd
                    | B::BitOr
                    | B::BitXor
                    | B::BitXnor
                    | B::Pow
                    | B::Shl
                    | B::Shr
                    | B::AShl
                    | B::AShr,
                ..
            } => EmitClass::OtherBinary,
            ExprKind::Cond { .. } | ExprKind::MinTypMax { .. } | ExprKind::Error => EmitClass::Cond,
            _ => EmitClass::Leaf,
        }
    }

    /// `+ - * /` (§11.4.3)。両方のオペランドに `t` を伝える。整数・実数どちらも可。
    #[inline(never)]
    fn emit_arith(&mut self, e: ExprId, t: VType) -> TExprId {
        let ExprKind::Binary { op, lhs, rhs } = self.module.exprs[e].kind else {
            unreachable!()
        };
        let a = self.emit(lhs, t);
        let b = self.emit(rhs, t);
        self.push_binary(op, a, b, t, e)
    }

    #[inline(never)]
    fn push_binary(
        &mut self,
        op: BinaryOp,
        a: TExprId,
        b: TExprId,
        t: VType,
        e: ExprId,
    ) -> TExprId {
        let bop = match op {
            BinaryOp::Add => TBinaryOp::Add,
            BinaryOp::Sub => TBinaryOp::Sub,
            BinaryOp::Mul => TBinaryOp::Mul,
            BinaryOp::Div => TBinaryOp::Div,
            BinaryOp::Mod => TBinaryOp::Mod,
            BinaryOp::BitAnd => TBinaryOp::And,
            BinaryOp::BitOr => TBinaryOp::Or,
            BinaryOp::BitXor => TBinaryOp::Xor,
            _ => TBinaryOp::Xnor,
        };
        let sp = self.espan(e);
        self.push(
            TExprKind::Binary {
                op: bop,
                lhs: a,
                rhs: b,
            },
            t,
            sp,
        )
    }

    #[inline(never)]
    fn emit_nonvalue(&mut self, e: ExprId, s: VType, t: VType) -> TExprId {
        let sp = self.espan(e);
        let id = self.own(e);
        if !matches!(self.texprs[id].kind, TExprKind::Error) {
            let what = if s == VType::Event {
                "a named event cannot be used as a value"
            } else {
                "this expression has no value"
            };
            self.error(codes::SM0102, sp, what);
        }
        self.err_node(t, sp)
    }

    #[inline(never)]
    fn emit_leaf(&mut self, e: ExprId, t: VType) -> TExprId {
        let id = self.own(e);
        if self.xz_lits.contains(&id) {
            return self.emit_xz(id, t);
        }
        self.coerce(id, t)
    }

    /// §5.7.1: 最左が x/z のサイズなしリテラルは、文脈の幅まで x/z で広げる。
    #[inline(never)]
    fn emit_xz(&mut self, id: TExprId, t: VType) -> TExprId {
        if let (Some(tw), Some(w)) = (t.width(), self.texprs[id].ty.width())
            && tw > w
            && let TExprKind::Const(c) = self.texprs[id].kind
            && let ConstValue::Int { v, signed } = &self.consts[c]
        {
            let nv = v.resize(tw, true);
            let signed = *signed;
            let sp = self.texprs[id].span;
            let nid = self.push_const(
                ConstValue::Int { v: nv, signed },
                VType::int(tw, signed, true),
                sp,
            );
            return self.coerce(nid, t);
        }
        self.coerce(id, t)
    }

    #[inline(never)]
    fn emit_unary(&mut self, e: ExprId, t: VType) -> TExprId {
        let ExprKind::Unary { op, arg } = self.module.exprs[e].kind else {
            unreachable!()
        };
        let sp = self.espan(e);
        let top = match op {
            UnaryOp::Plus => TUnaryOp::Plus,
            UnaryOp::Minus => TUnaryOp::Minus,
            _ => TUnaryOp::BitNot,
        };
        if top == TUnaryOp::BitNot && is_real(t) {
            self.error(
                codes::SM0101,
                sp,
                "operator `~` cannot be applied to a real",
            );
            return self.err_node(t, sp);
        }
        let a = self.emit(arg, t);
        self.push(TExprKind::Unary { op: top, arg: a }, t, sp)
    }

    /// `%`、ビット演算、べき、シフト (§11.4)。
    #[inline(never)]
    fn emit_binary(&mut self, e: ExprId, t: VType) -> TExprId {
        use BinaryOp as B;
        let ExprKind::Binary { op, lhs: l, rhs: r } = self.module.exprs[e].kind else {
            unreachable!()
        };
        let sp = self.espan(e);
        match op {
            B::Mod | B::BitAnd | B::BitOr | B::BitXor | B::BitXnor => {
                if is_real(t) {
                    return self.real_op_error(t, sp, "this operator");
                }
                let a = self.emit(l, t);
                let b = self.emit(r, t);
                self.push_binary(op, a, b, t, e)
            }
            B::Pow => {
                let (a, x) = if is_real(t) {
                    (self.emit(l, t), self.emit(r, VType::Real))
                } else {
                    let a = self.emit(l, t);
                    let x = self.emit_self(r);
                    (a, x)
                };
                self.push(TExprKind::Pow { base: a, exp: x }, t, sp)
            }
            _ => {
                let sop = match op {
                    B::Shl => ShiftOp::Shl,
                    B::Shr => ShiftOp::Shr,
                    B::AShl => ShiftOp::AShl,
                    _ => ShiftOp::AShr,
                };
                if is_real(t) || is_real(self.sd(r)) {
                    return self.real_op_error(t, sp, "a shift");
                }
                let v = self.emit(l, t);
                let a = self.emit_self(r);
                self.push(
                    TExprKind::Shift {
                        op: sop,
                        value: v,
                        amount: a,
                    },
                    t,
                    sp,
                )
            }
        }
    }

    #[cold]
    #[inline(never)]
    fn real_op_error(&mut self, t: VType, sp: Span, what: &str) -> TExprId {
        self.error(
            codes::SM0101,
            sp,
            format!("{what} cannot be applied to a real (§11.4, Table 11-1)"),
        );
        self.err_node(t, sp)
    }

    /// `?:` (§11.4.11)、min:typ:max (§11.11)、誤り。
    #[inline(never)]
    fn emit_cond(&mut self, e: ExprId, t: VType) -> TExprId {
        let ExprKind::Cond {
            cond,
            then_e,
            else_e,
        } = self.module.exprs[e].kind
        else {
            return self.emit_mtm(e, t);
        };
        let cc = self.emit_condition(cond);
        let a = self.emit(then_e, t);
        let b = self.emit(else_e, t);
        self.push_cond(cc, a, b, t, e)
    }

    #[inline(never)]
    fn push_cond(&mut self, c: TExprId, a: TExprId, b: TExprId, t: VType, e: ExprId) -> TExprId {
        let sp = self.espan(e);
        self.push(TExprKind::Cond { c, t: a, e: b }, t, sp)
    }

    #[inline(never)]
    fn emit_mtm(&mut self, e: ExprId, t: VType) -> TExprId {
        let sp = self.espan(e);
        let ExprKind::MinTypMax { min, typ, max } = self.module.exprs[e].kind else {
            return self.err_node(t, sp);
        };
        // §11.11: 選んだ 1 つだけを評価する (TyOptions::delays)。選ばない式は型付けしない。
        let x = self.opts.delays.pick(min, typ, max);
        let x = self.emit(x, t);
        let ty = self.texprs[x].ty;
        self.push(TExprKind::MinTypMax { chosen: x }, ty, sp)
    }

    /// 条件 (自己決定。実数も可)。
    pub(crate) fn emit_condition(&mut self, c: ExprId) -> TExprId {
        self.emit_self(c)
    }

    /// 添字 (自己決定。実数は `SM0104`)。
    fn emit_index(&mut self, e: ExprId) -> TExprId {
        let id = self.emit_self(e);
        if is_real(self.texprs[id].ty) {
            let sp = self.espan(e);
            self.error(codes::SM0104, sp, "an index must not be a real");
            return self.err_node(VType::INTEGER, sp);
        }
        id
    }

    /// 型 `lhs` への代入の右辺 (§11.6.1、§11.8.2、§10.7)。結果は左辺の幅・2/4 値。
    pub(crate) fn emit_assign(&mut self, rhs: ExprId, lhs: VType, warn: bool) -> TExprId {
        let s = self.sd(rhs);
        let sp = self.espan(rhs);
        match lhs {
            VType::Int {
                width: lw,
                four_state: lf,
                ..
            } => {
                if !is_value(s) {
                    return self.emit(rhs, lhs);
                }
                if is_real(s) {
                    let id = self.emit(rhs, VType::Real);
                    return self.coerce(id, lhs);
                }
                let (sw, ss, sf) = match s {
                    VType::Int {
                        width,
                        signed,
                        four_state,
                    } => (width, signed, four_state),
                    _ => unreachable!(),
                };
                let t = VType::int(sw.max(lw), ss, sf);
                let id = self.emit(rhs, t);
                if warn && self.opts.lint && sw > lw && self.is_simple(rhs) {
                    self.warn(
                        codes::SM0122,
                        sp,
                        format!("assignment truncates a {sw}-bit value to {lw} bits"),
                    );
                }
                self.coerce(id, VType::int(lw, ss, lf))
            }
            VType::Real => {
                if !is_value(s) {
                    return self.emit(rhs, lhs);
                }
                let id = self.emit(rhs, s);
                self.coerce(id, VType::Real)
            }
            _ => {
                self.error(codes::SM0115, sp, "cannot assign to this target type");
                let id = self.emit_self(rhs);
                let _ = id;
                self.err_node(lhs, sp)
            }
        }
    }

    /// 演算を含まない右辺か (切り詰めの警告の対象。暫定)。
    fn is_simple(&self, e: ExprId) -> bool {
        match &self.module.exprs[e].kind {
            ExprKind::Name(_)
            | ExprKind::HierName(_)
            | ExprKind::Index { .. }
            | ExprKind::Slice { .. }
            | ExprKind::Concat(_)
            | ExprKind::Repl { .. }
            | ExprKind::Call { .. } => true,
            ExprKind::IntLit(l) => matches!(&**l, IntLit::Based { size: Some(_), .. }),
            _ => false,
        }
    }

    // --------------------------------------------------------------------------------------------
    // 自己決定のノード (境界)
    // --------------------------------------------------------------------------------------------

    /// 自己決定のノードを 1 回だけ作る。
    fn own(&mut self, e: ExprId) -> TExprId {
        if let Some(id) = self.own_memo[e.index()] {
            return id;
        }
        let id = self.own_compute(e);
        self.own_memo[e.index()] = Some(id);
        id
    }

    /// 自己決定のノードの振り分け。式の木の深さだけ再帰しうるので、このフレームは小さく保ち、
    /// 種類ごとの処理には式の ID だけを渡す。
    #[inline(never)]
    fn own_compute(&mut self, e: ExprId) -> TExprId {
        match own_class(&self.module.exprs[e].kind) {
            OwnClass::Leaf => self.own_leaf(e),
            OwnClass::Unary => self.own_unary(e),
            OwnClass::Compare => self.own_compare(e),
            OwnClass::Logical => self.own_logical(e),
            OwnClass::Select => self.own_select(e),
            OwnClass::Other => self.own_other(e),
            OwnClass::Ctx => self.emit_self(e),
        }
    }

    #[inline(never)]
    fn own_leaf(&mut self, e: ExprId) -> TExprId {
        let m = self.module;
        let x = &m.exprs[e];
        let sp = x.span;
        match &x.kind {
            ExprKind::IntLit(l) => self.own_intlit(l, sp),
            ExprKind::RealLit { value, .. } => {
                self.push_const(ConstValue::Real(*value), VType::Real, sp)
            }
            ExprKind::StrLit(raw) => self.own_str(raw, sp),
            ExprKind::Name(d) => self.own_name(*d, sp),
            ExprKind::HierName(p) => self.own_hier(p, e, sp),
            _ => self.err_node(LOGIC1, sp),
        }
    }

    #[inline(never)]
    fn own_other(&mut self, e: ExprId) -> TExprId {
        let m = self.module;
        let x = &m.exprs[e];
        let sp = x.span;
        match &x.kind {
            ExprKind::Concat(items) => self.own_concat(items, sp),
            ExprKind::Repl { count, items } => self.own_repl(*count, items, sp),
            ExprKind::Call { callee, args } => self.own_call(callee, args, e),
            ExprKind::SysCall { func, args } => self.own_syscall(*func, args, sp),
            _ => self.err_node(LOGIC1, sp),
        }
    }

    #[inline(never)]
    fn own_intlit(&mut self, l: &IntLit, sp: Span) -> TExprId {
        let r = match l {
            IntLit::Decimal(t) => parse_unsized_decimal(t),
            IntLit::Based { size, base, digits } => parse_lit_based(size.as_deref(), base, digits),
        };
        match r {
            Ok(lit) => {
                if lit.truncated {
                    self.warn(
                        codes::SM0120,
                        sp,
                        "literal value is truncated to fit its size",
                    );
                }
                if lit.widened_unsized {
                    self.warn(
                        codes::SM0121,
                        sp,
                        format!(
                            "unsized literal needs {} bits (more than 32)",
                            lit.value.width()
                        ),
                    );
                }
                let ty = VType::int(lit.value.width(), lit.signed, true);
                let id = self.push_const(
                    ConstValue::Int {
                        v: lit.value,
                        signed: lit.signed,
                    },
                    ty,
                    sp,
                );
                if lit.xz_extend {
                    self.xz_lits.insert(id);
                }
                id
            }
            Err(LiteralError::TooWide { width }) => {
                self.error(
                    codes::SM0106,
                    sp,
                    format!("literal width {width} exceeds the maximum width ({MAX_WIDTH})"),
                );
                self.err_node(LOGIC1, sp)
            }
            Err(LiteralError::ZeroSize) => {
                self.error(codes::SM0106, sp, "literal size must not be zero");
                self.err_node(LOGIC1, sp)
            }
            // 桁の誤りは字句解析 (LX0004/LX0005) か lowering (SM0036) が診断済み。
            Err(_) => self.err_node(LOGIC1, sp),
        }
    }

    #[inline(never)]
    fn own_str(&mut self, raw: &[u8], sp: Span) -> TExprId {
        let bytes = svsim_mir::unescape(raw).map_or_else(|_| raw.to_vec(), |(b, _)| b);
        let w = 8 * bytes.len().max(1) as u64;
        if w > u64::from(MAX_WIDTH) {
            self.error(codes::SM0106, sp, "string literal is too long");
            return self.err_node(LOGIC1, sp);
        }
        self.push_const(
            ConstValue::Str(bytes),
            VType::int(w as u32, false, true),
            sp,
        )
    }

    #[inline(never)]
    fn own_name(&mut self, d: DeclId, sp: Span) -> TExprId {
        let decl = &self.module.decls[d];
        match decl.kind {
            DeclKind::Param { .. } => {
                let v = self.param_value(d);
                let t = self.decl_type(d).vtype;
                self.push_const(v, t, sp)
            }
            DeclKind::Var | DeclKind::Net(_) | DeclKind::Event => {
                let dt = self.decl_type(d);
                if dt.is_array() {
                    let n = self.name(d).to_owned();
                    self.error(
                        codes::SM0102,
                        sp,
                        format!("array `{n}` must be indexed to be used as a value"),
                    );
                    return self.err_node(dt.vtype, sp);
                }
                self.push(TExprKind::Signal(d), dt.vtype, sp)
            }
            DeclKind::Genvar => self.err_node(VType::INTEGER, sp),
        }
    }

    #[inline(never)]
    fn own_hier(&mut self, p: &HierPath, e: ExprId, sp: Span) -> TExprId {
        match self.hier.signal(p) {
            Some(dt) => {
                if dt.is_array() {
                    self.error(
                        codes::SM0102,
                        sp,
                        "an array must be indexed to be used as a value",
                    );
                    return self.err_node(dt.vtype, sp);
                }
                self.push(TExprKind::Hier(e), dt.vtype, sp)
            }
            None => {
                self.error(
                    codes::SM0114,
                    sp,
                    "cannot determine the type of this hierarchical name",
                );
                self.err_node(LOGIC1, sp)
            }
        }
    }

    /// `!`、縮約 (§11.4.7、§11.4.9)。オペランドは自己決定。
    #[inline(never)]
    fn own_unary(&mut self, e: ExprId) -> TExprId {
        let ExprKind::Unary { arg, .. } = self.module.exprs[e].kind else {
            unreachable!()
        };
        let a = self.emit_self(arg);
        self.push_unary(e, a)
    }

    #[inline(never)]
    fn push_unary(&mut self, e: ExprId, a: TExprId) -> TExprId {
        let ExprKind::Unary { op, .. } = self.module.exprs[e].kind else {
            unreachable!()
        };
        let sp = self.espan(e);
        let at = self.texprs[a].ty;
        let ty = VType::int(1, false, fs(at));
        if op == UnaryOp::LogNot {
            return self.push(TExprKind::LogNot { arg: a }, ty, sp);
        }
        let rop = match op {
            UnaryOp::RedAnd => ReduceOp::And,
            UnaryOp::RedNand => ReduceOp::Nand,
            UnaryOp::RedOr => ReduceOp::Or,
            UnaryOp::RedNor => ReduceOp::Nor,
            UnaryOp::RedXor => ReduceOp::Xor,
            _ => ReduceOp::Xnor,
        };
        if is_real(at) {
            self.error(codes::SM0101, sp, "a reduction cannot be applied to a real");
            return self.err_node(ty, sp);
        }
        self.push(TExprKind::Reduce { op: rop, arg: a }, ty, sp)
    }

    /// `&&`、`||` (§11.4.7)。オペランドは自己決定。
    #[inline(never)]
    fn own_logical(&mut self, e: ExprId) -> TExprId {
        let ExprKind::Binary { lhs, rhs, .. } = self.module.exprs[e].kind else {
            unreachable!()
        };
        let a = self.emit_condition(lhs);
        let b = self.emit_condition(rhs);
        self.push_logical(e, a, b)
    }

    #[inline(never)]
    fn push_logical(&mut self, e: ExprId, a: TExprId, b: TExprId) -> TExprId {
        let ExprKind::Binary { op, .. } = self.module.exprs[e].kind else {
            unreachable!()
        };
        let sp = self.espan(e);
        let f = fs(self.texprs[a].ty) || fs(self.texprs[b].ty);
        let lop = if op == BinaryOp::LogAnd {
            LogicalOp::And
        } else {
            LogicalOp::Or
        };
        self.push(
            TExprKind::Logical {
                op: lop,
                lhs: a,
                rhs: b,
            },
            VType::int(1, false, f),
            sp,
        )
    }

    /// 比較 (§11.4.4、§11.4.5)。§11.6.1: オペランドは max(L(i), L(j)) に揃える (比較の中だけ)。
    #[inline(never)]
    fn own_compare(&mut self, e: ExprId) -> TExprId {
        let ExprKind::Binary { lhs, rhs, .. } = self.module.exprs[e].kind else {
            unreachable!()
        };
        let a = self.sd(lhs);
        let b = self.sd(rhs);
        self.compare_finish(e, combine(a, b))
    }

    #[inline(never)]
    fn compare_finish(&mut self, e: ExprId, c: VType) -> TExprId {
        let ExprKind::Binary { op, lhs, rhs } = self.module.exprs[e].kind else {
            unreachable!()
        };
        let sp = self.espan(e);
        let cop = match op {
            BinaryOp::Eq => CompareOp::Eq,
            BinaryOp::Ne => CompareOp::Ne,
            BinaryOp::CaseEq => CompareOp::CaseEq,
            BinaryOp::CaseNe => CompareOp::CaseNe,
            BinaryOp::Lt => CompareOp::Lt,
            BinaryOp::Le => CompareOp::Le,
            BinaryOp::Gt => CompareOp::Gt,
            _ => CompareOp::Ge,
        };
        if is_real(c) && matches!(cop, CompareOp::CaseEq | CompareOp::CaseNe) {
            self.error(
                codes::SM0101,
                sp,
                "`===`/`!==` cannot be applied to a real (§11.4, Table 11-1)",
            );
            return self.err_node(LOGIC1, sp);
        }
        let x = self.emit(lhs, c);
        let y = self.emit(rhs, c);
        self.push(
            TExprKind::Compare {
                op: cop,
                lhs: x,
                rhs: y,
                signed: c.is_signed(),
            },
            VType::int(1, false, fs(c)),
            sp,
        )
    }

    /// 連結・複製の要素 (回数 0 の複製は除く)。`None` は誤り (診断済み)。
    fn concat_items(&mut self, items: &[ExprId]) -> Option<(Vec<TExprId>, u64, bool)> {
        let m = self.module;
        let mut parts = Vec::with_capacity(items.len());
        let mut total = 0u64;
        let mut f = false;
        let mut bad = false;
        for &it in items {
            if let ExprKind::Repl { count, items } = &m.exprs[it].kind
                && self.count(*count) == Some(0)
            {
                // §11.4.12.1: 回数 0 の複製は値としては無視するが、オペランドは 1 回評価する。
                // 副作用が無ければ評価しても見えないので取り除く。
                if items.iter().any(|&i| has_effects(m, i)) {
                    let sp = self.espan(it);
                    match self.concat_items(items) {
                        Some((items, _, _)) => {
                            let kind = TExprKind::Repl { count: 0, items };
                            parts.push(self.push(kind, LOGIC1, sp));
                        }
                        None => bad = true,
                    }
                }
                continue;
            }
            if let ExprKind::IntLit(l) = &m.exprs[it].kind
                && !matches!(&**l, IntLit::Based { size: Some(_), .. })
            {
                // §11.4.12: 連結の要素にサイズなしの定数は使えない [要VCS確認 V-54]。
                let sp = self.espan(it);
                self.error(
                    codes::SM0117,
                    sp,
                    "an unsized constant cannot be an operand of a concatenation (§11.4.12)",
                );
                bad = true;
                continue;
            }
            let id = self.emit_self(it);
            let t = self.texprs[id].ty;
            match t {
                VType::Int {
                    width, four_state, ..
                } => {
                    total += u64::from(width);
                    f |= four_state;
                }
                _ => {
                    if !matches!(self.texprs[id].kind, TExprKind::Error) {
                        let sp = self.espan(it);
                        self.error(
                            codes::SM0101,
                            sp,
                            "a real cannot be an operand of a concatenation",
                        );
                    }
                    bad = true;
                }
            }
            parts.push(id);
        }
        if bad { None } else { Some((parts, total, f)) }
    }

    #[inline(never)]
    fn own_concat(&mut self, items: &[ExprId], sp: Span) -> TExprId {
        let Some((parts, total, f)) = self.concat_items(items) else {
            return self.err_node(LOGIC1, sp);
        };
        if total == 0 {
            self.error(
                codes::SM0105,
                sp,
                "a concatenation must contain an operand of positive width (a zero replication \
                 is only allowed with other operands, §11.4.12.1)",
            );
            return self.err_node(LOGIC1, sp);
        }
        if total > u64::from(MAX_WIDTH) {
            self.error(
                codes::SM0106,
                sp,
                format!("width {total} exceeds the maximum width ({MAX_WIDTH})"),
            );
            return self.err_node(LOGIC1, sp);
        }
        self.push(
            TExprKind::Concat(parts),
            VType::int(total as u32, false, f),
            sp,
        )
    }

    #[inline(never)]
    fn own_repl(&mut self, count: ExprId, items: &[ExprId], sp: Span) -> TExprId {
        let Some(n) = self.count(count) else {
            return self.err_node(LOGIC1, sp);
        };
        if n == 0 {
            self.error(
                codes::SM0105,
                sp,
                "a replication with a zero count is only allowed inside a concatenation with \
                 other operands (§11.4.12.1)",
            );
            return self.err_node(LOGIC1, sp);
        }
        let Some((parts, total, f)) = self.concat_items(items) else {
            return self.err_node(LOGIC1, sp);
        };
        if total == 0 {
            self.error(
                codes::SM0105,
                sp,
                "a replication must contain an operand of positive width",
            );
            return self.err_node(LOGIC1, sp);
        }
        let w = total * u64::from(n);
        if w > u64::from(MAX_WIDTH) {
            self.error(
                codes::SM0106,
                sp,
                format!("width {w} exceeds the maximum width ({MAX_WIDTH})"),
            );
            return self.err_node(LOGIC1, sp);
        }
        self.push(
            TExprKind::Repl {
                count: n,
                items: parts,
            },
            VType::int(w as u32, false, f),
            sp,
        )
    }

    /// 複製の回数 (§11.4.12.1: 非負の定数、X/Z 不可)。誤りは 1 回だけ診断して `None`。
    pub(crate) fn count(&mut self, e: ExprId) -> Option<u32> {
        if let Some(v) = self.count_memo.get(&e) {
            return *v;
        }
        let r = self.count_compute(e);
        self.count_memo.insert(e, r);
        r
    }

    #[inline(never)]
    fn count_compute(&mut self, e: ExprId) -> Option<u32> {
        let id = typeck_expr(self, e, Ctx::SelfDetermined);
        let sp = self.espan(e);
        match self.eval_required(id) {
            Ok(ConstValue::Int { v, signed }) => {
                if v.has_unknown() {
                    self.error(
                        codes::SM0105,
                        sp,
                        "a replication count must not contain x or z",
                    );
                    return None;
                }
                match v.to_i64(signed) {
                    Some(x) if x < 0 => {
                        self.error(
                            codes::SM0105,
                            sp,
                            "a replication count must not be negative",
                        );
                        None
                    }
                    Some(x) if x <= i64::from(MAX_WIDTH) => Some(x as u32),
                    _ => {
                        self.error(
                            codes::SM0106,
                            sp,
                            format!("replication count exceeds the maximum width ({MAX_WIDTH})"),
                        );
                        None
                    }
                }
            }
            Ok(ConstValue::Str(_)) => {
                self.error(codes::SM0105, sp, "a replication count must be an integer");
                None
            }
            Ok(ConstValue::Real(_)) => {
                self.error(codes::SM0105, sp, "a replication count must be an integer");
                None
            }
            Err(err) => {
                self.report_const_err(err, sp, "a replication count");
                None
            }
        }
    }

    // ---- 選択 (§11.5) ----

    /// 選択 (§11.5)。`a[i][j]…` の連鎖を根の名前から順に適用する。添字の型付けで再帰するので、
    /// 再帰の経路 (`own_select` → `select_apply` → `select_step` → `select_operands`) のフレームを
    /// 小さく保ち、重い処理 (定数の判定、位置の計算) は再帰しない関数に分ける。
    #[inline(never)]
    fn own_select(&mut self, e: ExprId) -> TExprId {
        let (chain, root) = select_chain(self.module, e);
        match self.select_root(root, e) {
            Ok((node, dt)) => self.select_apply(e, &chain, node, &dt),
            Err(id) => id,
        }
    }

    /// 選択の根 (変数・ネット・パラメータ・階層名) のノードと型。誤りなら診断して誤りのノード。
    #[inline(never)]
    fn select_root(&mut self, cur: ExprId, e: ExprId) -> Result<(TExprId, DeclType), TExprId> {
        let m = self.module;
        let rsp = m.exprs[cur].span;
        let esp = m.exprs[e].span;
        match &m.exprs[cur].kind {
            ExprKind::Name(d) => match m.decls[*d].kind {
                DeclKind::Param { .. } => {
                    let v = self.param_value(*d);
                    let dt = self.decl_type(*d);
                    Ok((self.push_const(v, dt.vtype, rsp), dt))
                }
                DeclKind::Var | DeclKind::Net(_) => {
                    let dt = self.decl_type(*d);
                    Ok((self.push(TExprKind::Signal(*d), dt.vtype, rsp), dt))
                }
                DeclKind::Event => {
                    self.error(codes::SM0104, rsp, "a named event cannot be selected");
                    Err(self.err_node(LOGIC1, esp))
                }
                DeclKind::Genvar => Err(self.err_node(LOGIC1, esp)),
            },
            ExprKind::HierName(p) => match self.hier.signal(p) {
                Some(dt) => Ok((self.push(TExprKind::Hier(cur), dt.vtype, rsp), dt)),
                None => {
                    self.error(
                        codes::SM0114,
                        rsp,
                        "cannot determine the type of this hierarchical name",
                    );
                    Err(self.err_node(LOGIC1, esp))
                }
            },
            ExprKind::Error => Err(self.err_node(LOGIC1, esp)),
            _ => {
                self.error(
                    codes::SM0104,
                    rsp,
                    "only a variable, net or parameter can be selected",
                );
                Err(self.err_node(LOGIC1, esp))
            }
        }
    }

    #[inline(never)]
    fn select_apply(
        &mut self,
        e: ExprId,
        chain: &[ExprId],
        mut node: TExprId,
        dt: &DeclType,
    ) -> TExprId {
        let nu = dt.unpacked.len();
        for (k, &s) in chain.iter().enumerate() {
            node = match self.select_step(k, nu, s, node, dt) {
                Ok(n) => n,
                Err(x) => return x,
            };
        }
        if chain.len() < nu {
            return self.select_not_indexed(e, dt.vtype);
        }
        node
    }

    #[cold]
    #[inline(never)]
    fn select_not_indexed(&mut self, e: ExprId, t: VType) -> TExprId {
        let sp = self.espan(e);
        self.error(
            codes::SM0102,
            sp,
            "an array must be fully indexed to be used as a value",
        );
        self.err_node(t, sp)
    }

    /// 連鎖の `k` 番目の選択 `s` を `node` に適用する。
    #[inline(never)]
    fn select_step(
        &mut self,
        k: usize,
        nu: usize,
        s: ExprId,
        node: TExprId,
        dt: &DeclType,
    ) -> Result<TExprId, TExprId> {
        if k > nu {
            return Err(self.select_error(
                s,
                "too many selects (a bit-select or part-select cannot be selected again)",
            ));
        }
        if k < nu && !matches!(self.module.exprs[s].kind, ExprKind::Index { .. }) {
            return Err(self.select_error(s, "a part-select of an unpacked array is not allowed"));
        }
        let (li, ri) = self.select_operands(s);
        if k < nu {
            Ok(self.push_elem(node, li, dt.vtype, s))
        } else {
            Ok(self.packed_select(node, dt, s, li, ri))
        }
    }

    #[cold]
    #[inline(never)]
    fn select_error(&mut self, s: ExprId, msg: &str) -> TExprId {
        let sp = self.espan(s);
        self.error(codes::SM0104, sp, msg.to_owned());
        self.err_node(LOGIC1, sp)
    }

    /// 選択の添字 (と部分選択の右・幅) を型付けする。
    #[inline(never)]
    fn select_operands(&mut self, s: ExprId) -> (TExprId, Option<TExprId>) {
        match self.module.exprs[s].kind {
            ExprKind::Index { index, .. } => (self.emit_index(index), None),
            ExprKind::Slice { left, right, .. } => {
                let l = self.emit_index(left);
                let r = self.emit_index(right);
                (l, Some(r))
            }
            _ => unreachable!(),
        }
    }

    #[inline(never)]
    fn push_elem(&mut self, node: TExprId, i: TExprId, t: VType, s: ExprId) -> TExprId {
        let sp = self.espan(s);
        let i = self.fold_index(i);
        self.push(
            TExprKind::Select {
                base: node,
                sel: SelectKind::Elem { index: i },
            },
            t,
            sp,
        )
    }

    /// 配列要素の添字 `i` が定数式 (`m[I-1]`) なら定数のノードに畳み込む (§11.5.2。部分選択の
    /// `BitsConst` と同じ扱い。エラボのドライバ表が定数の要素を区別できるようにする)。
    /// [`Self::probe`] と同じ規則: 副作用を含む式 (`effects`) は畳み込まない (評価を消さないため)。
    /// X/Z を含む値・実数・誤りも畳み込まない (実行時の扱いのまま)。
    #[inline(never)]
    fn fold_index(&mut self, i: TExprId) -> TExprId {
        if self.texprs[i].effects || matches!(self.texprs[i].kind, TExprKind::Const(_)) {
            return i;
        }
        let ty = self.texprs[i].ty;
        if !ty.is_int() {
            return i;
        }
        match eval_const(self, i) {
            Ok(v @ ConstValue::Int { .. }) => {
                let v = v.convert(ty);
                match &v {
                    ConstValue::Int { v: lv, .. } if !lv.has_unknown() => {
                        let sp = self.texprs[i].span;
                        self.push_const(v, ty, sp)
                    }
                    _ => i,
                }
            }
            _ => i,
        }
    }

    /// 定数かどうかを調べる (診断しない)。
    fn probe(&mut self, id: TExprId) -> Probe {
        // 副作用のある呼び出しを含む式は畳み込まない (評価を消さないため)。
        if self.texprs[id].effects {
            return Probe::NotConst;
        }
        self.probe_const(id)
    }

    /// 定数式でなければならない位置 (部分選択の両端・幅。§11.5.1、§11.2.1) の値を調べる。実行時に評価しない
    /// 位置なので、定数関数の呼び出し (§13.4.3) も評価する。
    fn probe_const(&mut self, id: TExprId) -> Probe {
        match eval_const(self, id) {
            Ok(ConstValue::Int { v, signed }) => {
                if v.has_unknown() {
                    Probe::Unknown
                } else {
                    match v.to_i64(signed) {
                        Some(x) => Probe::Known(x),
                        None => Probe::Known(
                            if signed && v.bit(v.width() - 1) == svsim_logic::Logic::L1 {
                                i64::MIN
                            } else {
                                i64::MAX
                            },
                        ),
                    }
                }
            }
            Ok(ConstValue::Str(s)) => {
                let v = LogicVec::from_string_bytes(8 * (s.len().max(1) as u32), &s);
                Probe::Known(v.to_i64(false).unwrap_or(i64::MAX))
            }
            Ok(ConstValue::Real(_)) | Err(ConstError::Diagnosed) => Probe::Error,
            Err(_) => Probe::NotConst,
        }
    }

    #[inline(never)]
    fn packed_select(
        &mut self,
        node: TExprId,
        dt: &DeclType,
        s: ExprId,
        li: TExprId,
        ri: Option<TExprId>,
    ) -> TExprId {
        let m = self.module;
        let ssp = m.exprs[s].span;
        let Some(b) = dt.select_bounds() else {
            let what = if dt.vtype == VType::Real {
                "a bit-select or part-select of a real is not allowed (§6.12)"
            } else {
                "this value cannot be selected"
            };
            self.error(codes::SM0104, ssp, what);
            return self.err_node(LOGIC1, ssp);
        };
        // §11.5.1: スカラの選択は誤り。型の無いパラメータ (`parameter P = 1'b1;`) は値の幅の範囲を持つ
        // (§6.20.2) ので除く。
        if dt.is_scalar_bit() && !matches!(self.texprs[node].kind, TExprKind::Const(_)) {
            self.error(
                codes::SM0104,
                ssp,
                "a bit-select or part-select of a scalar is not allowed (§11.5.1)",
            );
            return self.err_node(LOGIC1, ssp);
        }
        let bf = fs(dt.vtype);
        let clamp = |x: i128| x.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
        match &m.exprs[s].kind {
            ExprKind::Index { .. } => {
                let i = li;
                let sel = match self.probe(i) {
                    Probe::Known(v) => SelectKind::BitsConst {
                        lo: clamp(b.offset_of(v)),
                        width: 1,
                    },
                    Probe::Unknown | Probe::Error => SelectKind::BitsDyn { lo: i, width: 1 },
                    Probe::NotConst => {
                        let lo = self.affine(i, b, 0);
                        SelectKind::BitsDyn { lo, width: 1 }
                    }
                };
                self.push(
                    TExprKind::Select { base: node, sel },
                    VType::int(1, false, bf),
                    ssp,
                )
            }
            ExprKind::Slice { kind, .. } => {
                let ri = ri.expect("slice operands");
                let pl = match kind {
                    SliceKind::Fixed => self.probe_const(li),
                    _ => self.probe(li),
                };
                let pr = self.probe_const(ri);
                match kind {
                    SliceKind::Fixed => {
                        let (l, r) = match (pl, pr) {
                            (Probe::Known(l), Probe::Known(r)) => (l, r),
                            (Probe::Error, _) | (_, Probe::Error) => {
                                return self.err_node(LOGIC1, ssp);
                            }
                            (Probe::Unknown, _) | (_, Probe::Unknown) => {
                                self.error(
                                    codes::SM0108,
                                    ssp,
                                    "part-select bounds must not contain x or z",
                                );
                                return self.err_node(LOGIC1, ssp);
                            }
                            _ => {
                                self.error(
                                    codes::SM0104,
                                    ssp,
                                    "part-select bounds must be constant expressions (§11.5.1)",
                                );
                                return self.err_node(LOGIC1, ssp);
                            }
                        };
                        if l != r && (l > r) != b.descending() {
                            self.error(
                                codes::SM0104,
                                ssp,
                                "part-select direction is opposite to the declared range (§11.5.1)",
                            );
                            return self.err_node(LOGIC1, ssp);
                        }
                        let w = l.abs_diff(r).saturating_add(1);
                        if w > u64::from(MAX_WIDTH) {
                            self.error(
                                codes::SM0106,
                                ssp,
                                format!("width {w} exceeds the maximum width ({MAX_WIDTH})"),
                            );
                            return self.err_node(LOGIC1, ssp);
                        }
                        let w = w as u32;
                        let sel = SelectKind::BitsConst {
                            lo: clamp(b.offset_of(r)),
                            width: w,
                        };
                        self.push(
                            TExprKind::Select { base: node, sel },
                            VType::int(w, false, bf),
                            ssp,
                        )
                    }
                    SliceKind::PlusIdx | SliceKind::MinusIdx => {
                        let w = match pr {
                            Probe::Known(w) if w > 0 && w <= i64::from(MAX_WIDTH) => w,
                            Probe::Error => return self.err_node(LOGIC1, ssp),
                            Probe::Known(_) => {
                                self.error(
                                    codes::SM0104,
                                    ssp,
                                    "the width of an indexed part-select must be a positive \
                                     constant (§11.5.1)",
                                );
                                return self.err_node(LOGIC1, ssp);
                            }
                            Probe::Unknown => {
                                self.error(
                                    codes::SM0108,
                                    ssp,
                                    "the width of an indexed part-select must not contain x or z",
                                );
                                return self.err_node(LOGIC1, ssp);
                            }
                            Probe::NotConst => {
                                self.error(
                                    codes::SM0104,
                                    ssp,
                                    "the width of an indexed part-select must be a constant \
                                     expression (§11.5.1)",
                                );
                                return self.err_node(LOGIC1, ssp);
                            }
                        };
                        // LSB 側の添字 = i + k。
                        let k: i64 = match (kind, b.descending()) {
                            (SliceKind::PlusIdx, true) | (SliceKind::MinusIdx, false) => 0,
                            (SliceKind::PlusIdx, false) => w - 1,
                            _ => -(w - 1),
                        };
                        let sel = match pl {
                            Probe::Known(i) => SelectKind::BitsConst {
                                lo: clamp(b.offset_of(i.saturating_add(k))),
                                width: w as u32,
                            },
                            Probe::Unknown | Probe::Error => SelectKind::BitsDyn {
                                lo: li,
                                width: w as u32,
                            },
                            Probe::NotConst => {
                                let lo = self.affine(li, b, k);
                                SelectKind::BitsDyn {
                                    lo,
                                    width: w as u32,
                                }
                            }
                        };
                        self.push(
                            TExprKind::Select { base: node, sel },
                            VType::int(w as u32, false, bf),
                            ssp,
                        )
                    }
                }
            }
            _ => unreachable!(),
        }
    }

    /// 動的な添字 `i` から、LSB 基準のビット位置 `offset_of(i + k)` を計算する式を作る (§11.5.1)。
    /// 降順なら `i + (k - right)`、昇順なら `(right - k) - i`。符号付きで、桁あふれしない幅で計算する。
    fn affine(&mut self, idx: TExprId, b: Bounds, k: i64) -> TExprId {
        let (desc, c) = if b.descending() {
            (true, i128::from(k) - i128::from(b.right))
        } else {
            (false, i128::from(b.right) - i128::from(k))
        };
        if desc && c == 0 {
            return idx;
        }
        let it = self.texprs[idx].ty;
        let sp = self.texprs[idx].span;
        let (iw, isg, ifs) = match it {
            VType::Int {
                width,
                signed,
                four_state,
            } => (width, signed, four_state),
            _ => (32, true, true),
        };
        // 添字の幅 + 2 (符号と桁あふれの分。添字自体が MAX_WIDTH に近ければ MAX_WIDTH で頭打ち。
        // そこまで広い添字の値はどのみち範囲外)。
        let w = (iw.max(64) + 2).min(MAX_WIDTH.max(66));
        let ty = VType::int(w, true, ifs);
        let x = if iw < w {
            self.push(
                TExprKind::Conv {
                    arg: idx,
                    kind: ConvKind::Extend { signed: isg },
                },
                ty,
                sp,
            )
        } else {
            idx
        };
        let cv = c.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
        let mut lv = LogicVec::from_i64(w, cv);
        if !ifs {
            lv = lv.to_bit_vec().to_logic_vec();
        }
        let cst = self.push_const(
            ConstValue::Int {
                v: lv,
                signed: true,
            },
            ty,
            sp,
        );
        let (op, lhs, rhs) = if desc {
            (TBinaryOp::Add, x, cst)
        } else {
            (TBinaryOp::Sub, cst, x)
        };
        self.push(TExprKind::Binary { op, lhs, rhs }, ty, sp)
    }

    // ---- 呼び出し ----

    fn call_args(
        &mut self,
        sig: &SubrSig,
        args: &[ExprId],
        sp: Span,
        name: &str,
    ) -> Option<Vec<TExprId>> {
        if sig.args.len() != args.len() {
            self.error(
                codes::SM0103,
                sp,
                format!(
                    "`{name}` takes {} argument(s) but {} were given (§13.5)",
                    sig.args.len(),
                    args.len()
                ),
            );
            for a in args {
                let _ = self.emit_self(*a);
            }
            return None;
        }
        let mut out = Vec::with_capacity(args.len());
        for (a, (dir, t)) in args.iter().zip(&sig.args) {
            let id = match dir {
                PortDir::Input => self.emit_assign(*a, *t, true),
                _ => typeck_lvalue(self, *a),
            };
            out.push(id);
        }
        Some(out)
    }

    #[inline(never)]
    fn own_call(&mut self, callee: &Callee, args: &[ExprId], e: ExprId) -> TExprId {
        let sp = self.espan(e);
        let (sig, tc, name) = match callee {
            Callee::Subr(s) => {
                let m = self.module;
                if m.subrs[*s].kind == SubrKind::Task {
                    return self.err_node(LOGIC1, sp); // SM0009 済み
                }
                self.ensure_subr_typed(*s);
                let n = self.interner.resolve(m.subrs[*s].name).to_owned();
                (self.subr_sig(*s), TCallee::Subr(*s), n)
            }
            Callee::Hier(p) => match self.hier.subr(p) {
                Some(sig) => (sig, TCallee::Hier(e), "function".to_owned()),
                None => {
                    self.error(
                        codes::SM0114,
                        sp,
                        "cannot determine the type of this hierarchical function",
                    );
                    return self.err_node(LOGIC1, sp);
                }
            },
        };
        let ret = sig.ret.unwrap_or(LOGIC1);
        match self.call_args(&sig, args, sp, &name) {
            Some(a) => self.push(
                TExprKind::Call {
                    callee: tc,
                    args: a,
                },
                ret,
                sp,
            ),
            None => self.err_node(ret, sp),
        }
    }

    #[inline(never)]
    fn own_syscall(&mut self, func: SysFuncId, args: &[Option<ExprId>], sp: Span) -> TExprId {
        let info = func.info();
        let mut targs = Vec::with_capacity(args.len());
        let mut bad = false;
        for (i, a) in args.iter().enumerate() {
            let Some(a) = *a else {
                targs.push(None);
                continue;
            };
            let id = match info.args.kind_of(i) {
                Some(ArgKind::Lvalue) => Some(typeck_lvalue(self, a)),
                Some(ArgKind::Memory) | Some(ArgKind::ScopeOrSignal) => None,
                Some(ArgKind::Real) => Some(self.emit(a, VType::Real)),
                Some(ArgKind::Int) | Some(ArgKind::ConstInt) => {
                    let id = self.emit_self(a);
                    if is_real(self.texprs[id].ty) {
                        let asp = self.espan(a);
                        self.error(
                            codes::SM0101,
                            asp,
                            format!("`{}` requires an integer argument", info.name),
                        );
                        bad = true;
                    }
                    Some(id)
                }
                _ => Some(self.emit_self(a)),
            };
            targs.push(id);
        }
        let arg0 = targs.first().copied().flatten().map(|i| self.texprs[i].ty);
        let ret = match info.ret_type(arg0) {
            Some(t) => t,
            None => {
                if !bad {
                    self.error(
                        codes::SM0101,
                        sp,
                        format!("`{}` requires an integer argument", info.name),
                    );
                }
                return self.err_node(LOGIC1, sp);
            }
        };
        if bad {
            return self.err_node(ret, sp);
        }
        self.push(TExprKind::SysCall { func, args: targs }, ret, sp)
    }
}

/// 式 `e` の評価に副作用 (利用者の関数の呼び出し、副作用のあるシステム関数) がありうるか。
fn has_effects(m: &ModuleDef, e: ExprId) -> bool {
    let mut work = vec![e];
    while let Some(e) = work.pop() {
        match &m.exprs[e].kind {
            ExprKind::IntLit(_)
            | ExprKind::RealLit { .. }
            | ExprKind::StrLit(_)
            | ExprKind::Name(_)
            | ExprKind::HierName(_)
            | ExprKind::Error => {}
            ExprKind::Unary { arg, .. } => work.push(*arg),
            ExprKind::Binary { lhs, rhs, .. } => work.extend([*lhs, *rhs]),
            ExprKind::Cond {
                cond,
                then_e,
                else_e,
            } => work.extend([*cond, *then_e, *else_e]),
            ExprKind::Concat(v) | ExprKind::Repl { items: v, .. } => work.extend(v),
            ExprKind::Index { base, index } => work.extend([*base, *index]),
            ExprKind::Slice {
                base, left, right, ..
            } => work.extend([*base, *left, *right]),
            ExprKind::MinTypMax { min, typ, max } => work.extend([*min, *typ, *max]),
            ExprKind::Call { .. } => return true,
            ExprKind::SysCall { func, args } => {
                if func.info().has_side_effects {
                    return true;
                }
                work.extend(args.iter().flatten());
            }
        }
    }
    false
}

/// 選択の連鎖 `a[i][j]…` (内側から順) と根の式。
fn select_chain(m: &ModuleDef, e: ExprId) -> (Vec<ExprId>, ExprId) {
    let mut chain = Vec::new();
    let mut cur = e;
    while let ExprKind::Index { base, .. } | ExprKind::Slice { base, .. } = &m.exprs[cur].kind {
        chain.push(cur);
        cur = *base;
    }
    chain.reverse();
    (chain, cur)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OwnClass {
    Leaf,
    Unary,
    Compare,
    Logical,
    Select,
    Other,
    /// 文脈決定の演算 (emit が扱う)。
    Ctx,
}

fn own_class(k: &ExprKind) -> OwnClass {
    use BinaryOp as B;
    match k {
        ExprKind::IntLit(_)
        | ExprKind::RealLit { .. }
        | ExprKind::StrLit(_)
        | ExprKind::Name(_)
        | ExprKind::HierName(_)
        | ExprKind::Error => OwnClass::Leaf,
        ExprKind::Unary {
            op: UnaryOp::Plus | UnaryOp::Minus | UnaryOp::BitNot,
            ..
        } => OwnClass::Ctx,
        ExprKind::Unary { .. } => OwnClass::Unary,
        ExprKind::Binary {
            op: B::Eq | B::Ne | B::CaseEq | B::CaseNe | B::Lt | B::Le | B::Gt | B::Ge,
            ..
        } => OwnClass::Compare,
        ExprKind::Binary {
            op: B::LogAnd | B::LogOr,
            ..
        } => OwnClass::Logical,
        ExprKind::Binary { .. } | ExprKind::Cond { .. } | ExprKind::MinTypMax { .. } => {
            OwnClass::Ctx
        }
        ExprKind::Index { .. } | ExprKind::Slice { .. } => OwnClass::Select,
        ExprKind::Concat(_)
        | ExprKind::Repl { .. }
        | ExprKind::Call { .. }
        | ExprKind::SysCall { .. } => OwnClass::Other,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum EmitClass {
    Arith,
    OtherBinary,
    Unary,
    Cond,
    Leaf,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Probe {
    Known(i64),
    Unknown,
    NotConst,
    Error,
}

/// 基数付きリテラルの綴りを解析する (§5.7.1)。
/// 基数付きの数値の部品から値を作る (§5.7.1)。
pub(crate) fn parse_lit_based(
    size: Option<&str>,
    base: &str,
    digits: &str,
) -> Result<svsim_logic::literal::Literal, LiteralError> {
    let size = match size {
        Some(s) => {
            let t: String = s.chars().filter(|c| *c != '_').collect();
            match t.parse::<u64>() {
                Ok(0) => return Err(LiteralError::ZeroSize),
                Ok(n) if n <= u64::from(MAX_WIDTH) => Some(n as u32),
                Ok(n) => return Err(LiteralError::TooWide { width: n }),
                Err(_) => {
                    return Err(LiteralError::TooWide { width: u64::MAX });
                }
            }
        }
        None => None,
    };
    let b = base.trim_start_matches('\'');
    let (signed, r) = match b.as_bytes() {
        [s, r] if s.eq_ignore_ascii_case(&b's') => (true, *r),
        [r] => (false, *r),
        _ => return Err(LiteralError::NoDigits),
    };
    let radix = match r.to_ascii_lowercase() {
        b'b' => Radix::Bin,
        b'o' => Radix::Oct,
        b'd' => Radix::Dec,
        b'h' => Radix::Hex,
        _ => return Err(LiteralError::NoDigits),
    };
    parse_based(size, signed, radix, digits)
}

/// 式 `e` を文脈 `ctx` で型付けする (plan.md §4.3)。結果は [`TyCx::root`] で引けるよう記録する
/// (同じ式を 2 回型付けしない)。
pub fn typeck_expr(cx: &mut TyCx<'_>, e: ExprId, ctx: Ctx) -> TExprId {
    if let Some(id) = cx.roots[e.index()] {
        return id;
    }
    let id = match ctx {
        Ctx::SelfDetermined => cx.emit_self(e),
        Ctx::Condition => cx.emit_condition(e),
        Ctx::Index => cx.emit_index(e),
        Ctx::Assign { lhs } => cx.emit_assign(e, lhs, true),
    };
    cx.roots[e.index()] = Some(id);
    id
}

/// 代入の左辺 (書き込み先) を型付けする。変換は挿入しない (型は書き込み先の型)。
pub fn typeck_lvalue(cx: &mut TyCx<'_>, e: ExprId) -> TExprId {
    if let Some(id) = cx.roots[e.index()] {
        return id;
    }
    let id = lvalue(cx, e);
    cx.roots[e.index()] = Some(id);
    id
}

fn lvalue(cx: &mut TyCx<'_>, e: ExprId) -> TExprId {
    let m = cx.module;
    let sp = m.exprs[e].span;
    match &m.exprs[e].kind {
        ExprKind::Name(d) => match m.decls[*d].kind {
            DeclKind::Var | DeclKind::Net(_) | DeclKind::Event => cx.own_name(*d, sp),
            _ => cx.err_node(LOGIC1, sp), // SM0018 済み
        },
        ExprKind::HierName(_) | ExprKind::Index { .. } | ExprKind::Slice { .. } => cx.own(e),
        ExprKind::Concat(items) => {
            let mut parts = Vec::with_capacity(items.len());
            let mut total = 0u64;
            let mut f = false;
            for it in items {
                let id = lvalue(cx, *it);
                match cx.texprs[id].ty {
                    VType::Int {
                        width, four_state, ..
                    } => {
                        total += u64::from(width);
                        f |= four_state;
                    }
                    _ => {
                        let isp = m.exprs[*it].span;
                        cx.error(
                            codes::SM0101,
                            isp,
                            "a real cannot be an operand of a concatenation",
                        );
                        return cx.err_node(LOGIC1, sp);
                    }
                }
                parts.push(id);
            }
            if total > u64::from(MAX_WIDTH) {
                cx.error(
                    codes::SM0106,
                    sp,
                    format!("width {total} exceeds the maximum width ({MAX_WIDTH})"),
                );
                return cx.err_node(LOGIC1, sp);
            }
            cx.push(
                TExprKind::Concat(parts),
                VType::int(total.max(1) as u32, false, f),
                sp,
            )
        }
        _ => cx.err_node(LOGIC1, sp), // SM0018 済み
    }
}

/// 親の側のポート接続の式を型付けする (§23.3.3)。入力ポートは代入と同じ (ポートの型へ変換)、
/// 出力ポートは左辺値。幅が違えば警告 `SM0123`。
pub fn typeck_port_conn(cx: &mut TyCx<'_>, e: ExprId, port: VType, dir: PortDir) -> TExprId {
    if let Some(id) = cx.roots[e.index()] {
        return id;
    }
    let s = cx.sd(e);
    // サイズなしのリテラル (`.a(0)`) は幅の違いを警告しない (暫定)。
    let unsized_lit = match &cx.module.exprs[e].kind {
        ExprKind::IntLit(l) => !matches!(&**l, IntLit::Based { size: Some(_), .. }),
        _ => false,
    };
    if let (Some(a), Some(b)) = (s.width(), port.width())
        && a != b
        && !unsized_lit
    {
        let sp = cx.espan(e);
        cx.warn(
            codes::SM0123,
            sp,
            format!("port connection width {a} does not match port width {b} (§23.3.3)"),
        );
    }
    let id = match dir {
        PortDir::Input => cx.emit_assign(e, port, false),
        _ => {
            if !port_lvalue_shape(cx.module, e) {
                // 演算・定数などの式 (§23.3.3: 出力・双方向のポートはネット・変数の左辺値だけ)。
                let sp = cx.espan(e);
                cx.error(
                    codes::SM0018,
                    sp,
                    "an output or inout port must be connected to a net or variable, or a select \
                     or concatenation of them (§23.3.3)",
                );
                let _ = cx.emit_self(e);
                let sp = cx.espan(e);
                cx.err_node(port, sp)
            } else {
                let id = lvalue(cx, e);
                if dir == PortDir::Inout {
                    check_inout_conn(cx, e, id);
                }
                id
            }
        }
    };
    cx.roots[e.index()] = Some(id);
    id
}

/// 出力・双方向ポートにつなげる形 (ネット・変数、その選択・連結、階層名) か (§23.3.3)。誤りの式は
/// 診断済みなので良いとする。
fn port_lvalue_shape(m: &ModuleDef, e: ExprId) -> bool {
    let mut work = vec![e];
    while let Some(e) = work.pop() {
        match &m.exprs[e].kind {
            ExprKind::Name(d) => {
                if !matches!(m.decls[*d].kind, DeclKind::Var | DeclKind::Net(_)) {
                    return false;
                }
            }
            ExprKind::HierName(_) | ExprKind::Error => {}
            ExprKind::Index { base, .. } | ExprKind::Slice { base, .. } => work.push(*base),
            ExprKind::Concat(items) => work.extend(items.iter().copied()),
            _ => return false,
        }
    }
    true
}

// ------------------------------------------------------------------------------------------------
// 文 (§4.4)
// ------------------------------------------------------------------------------------------------

/// モジュール全体を型付けする: パラメータ、宣言の型と初期値、ポートの式、連続代入、手続き、関数・タスク。
pub fn typeck_module(cx: &mut TyCx<'_>) {
    let m = cx.module;
    for &p in &m.params {
        let _ = cx.param_value(p);
    }
    for (d, decl) in m.decls.iter_enumerated() {
        let t = cx.decl_type(d);
        if let Some(init) = decl.init
            && !matches!(decl.kind, DeclKind::Param { .. })
        {
            if is_value(t.vtype) && !t.is_array() {
                let id = cx.emit_assign(init, t.vtype, true);
                cx.roots[init.index()] = Some(id);
            } else {
                let sp = m.exprs[init].span;
                cx.error(
                    codes::SM0115,
                    sp,
                    "this declaration cannot have an initial value",
                );
            }
        }
    }
    for p in &m.ports {
        if let Some(e) = p.expr {
            let _ = typeck_lvalue(cx, e);
        }
    }
    for ca in &m.cont_assigns {
        let l = typeck_lvalue(cx, ca.lhs);
        let lt = cx.texprs[l].ty;
        let _ = typeck_expr(cx, ca.rhs, Ctx::Assign { lhs: lt });
        // §10.3.3: 連続代入の遅延は定数でなくてよい (plan.md §4.11)。手続きの遅延と同じく自己決定。
        if let Some(d) = &ca.delay {
            for v in d.values() {
                let _ = typeck_expr(cx, v, Ctx::SelfDetermined);
            }
        }
    }
    // §6.7: ネットの遅延 (定数。定数でなければ M2 の制限 UN0222)。
    for a in &m.net_attrs {
        if let Some(d) = &a.delay {
            check_static_delay(cx, d, "a net delay");
        }
    }
    check_gates(cx);
    for p in &m.procs {
        check_stmt_tree(cx, p.body);
    }
    for (s, _) in m.subrs.iter_enumerated() {
        cx.ensure_subr_typed(s);
    }
}

/// 文の木を型付けする (作業用の列で反復。else-if の連鎖は HIR で平ら)。
pub fn check_stmt_tree(cx: &mut TyCx<'_>, root: StmtId) {
    let m = cx.module;
    let mut work = vec![root];
    while let Some(s) = work.pop() {
        let st = &m.stmts[s];
        match &st.kind {
            StmtKind::Null | StmtKind::Error => {}
            StmtKind::Assign {
                lhs, rhs, timing, ..
            } => {
                if let Some(t) = timing {
                    check_timing(cx, t);
                }
                check_assign(cx, *lhs, *rhs);
            }
            StmtKind::Block { stmts, .. } => work.extend(stmts.iter().rev().copied()),
            StmtKind::If { arms, else_stmt } => {
                for a in arms {
                    let _ = typeck_expr(cx, a.cond, Ctx::Condition);
                }
                if let Some(e) = else_stmt {
                    work.push(*e);
                }
                work.extend(arms.iter().rev().map(|a| a.body));
            }
            StmtKind::Case { kind, sel, items } => {
                check_case(cx, *kind, *sel, items, st.span);
                work.extend(items.iter().rev().map(|i| i.body));
            }
            StmtKind::For {
                init,
                cond,
                step,
                body,
            } => {
                let _ = typeck_expr(cx, *cond, Ctx::Condition);
                work.extend([*body, *step, *init]);
            }
            StmtKind::While { cond, body } | StmtKind::Wait { cond, body } => {
                let _ = typeck_expr(cx, *cond, Ctx::Condition);
                work.push(*body);
            }
            StmtKind::Repeat { count, body } => {
                let id = typeck_expr(cx, *count, Ctx::SelfDetermined);
                if is_real(cx.texprs[id].ty) {
                    // 実数の回数は整数に丸める (§12.7.2 は整数の式。暫定)。
                    let c = cx.coerce(id, VType::INTEGER);
                    cx.roots[count.index()] = Some(c);
                }
                work.push(*body);
            }
            StmtKind::Forever { body } => work.push(*body),
            StmtKind::Timed { control, body } => {
                check_timing(cx, control);
                work.push(*body);
            }
            StmtKind::Trigger { target } => {
                let id = typeck_lvalue(cx, *target);
                if cx.texprs[id].ty != VType::Event
                    && !matches!(cx.texprs[id].kind, TExprKind::Error)
                {
                    let sp = m.exprs[*target].span;
                    cx.error(
                        codes::SM0112,
                        sp,
                        "the target of `->` must be a named event (§15.5.1)",
                    );
                }
            }
            StmtKind::TaskCall { callee, args } => check_task_call(cx, callee, args, st.span),
            StmtKind::SysTask { task, args } => check_sys_task(cx, *task, args, st.span),
            StmtKind::ExprStmt(e) => {
                let _ = typeck_expr(cx, *e, Ctx::SelfDetermined);
            }
            StmtKind::ProcCont { kind, lhs, rhs } => {
                check_proc_cont_target(cx, *kind, *lhs);
                let l = cx.roots[lhs.index()].expect("typed above");
                let lt = cx.texprs[l].ty;
                let lt = if is_value(lt) { lt } else { LOGIC1 };
                let _ = typeck_expr(cx, *rhs, Ctx::Assign { lhs: lt });
            }
            StmtKind::ProcContEnd { kind, target } => check_proc_cont_target(cx, *kind, *target),
        }
    }
}

// ------------------------------------------------------------------------------------------------
// M2a (M2-T5): 遅延・ゲート・手続き的連続代入・inout の接続
// ------------------------------------------------------------------------------------------------

/// 静的な遅延 (ゲート・ネット。§28.16、§6.7): 各値を自己決定で型付けし、定数でなければ `UN0222`
/// (M2 の制限。plan.md §4.11: 遅延は静的な表に持つ)。実行時に評価しない位置なので、定数関数の呼び出し
/// (§13.4.3) も定数とみなす (値はエラボが評価する)。評価を打ち切ったとき (終わらない定数関数など) は、「定数でない」では
/// なく打ち切りの誤り (`SM0110`・`SM0109`) を、遅延の式と打ち切った位置を示して出す。
fn check_static_delay(cx: &mut TyCx<'_>, d: &HirDelay, what: &str) {
    for v in d.values() {
        let id = typeck_expr(cx, v, Ctx::SelfDetermined);
        let sp = cx.espan(v);
        let (code, at, why) = match eval_const(cx, id) {
            Ok(_) | Err(ConstError::Diagnosed) => continue,
            Err(ConstError::FuelExhausted(at)) => (
                codes::SM0110,
                at,
                "did not finish (fuel exhausted; a constant function may never return)",
            ),
            Err(ConstError::DepthExceeded(at)) => (codes::SM0109, at, "is nested too deeply"),
            Err(ConstError::NotConstant(_) | ConstError::Unsupported(..)) => {
                cx.error(
                    codes::UN0222,
                    sp,
                    format!(
                        "unsupported: {what} that is not a constant expression (§28.16; planned \
                         for a later milestone)"
                    ),
                );
                return;
            }
        };
        cx.diags.emit(
            Diagnostic::error(format!("the constant evaluation of {what} {why} (§13.4.3)"))
                .with_code(code)
                .with_label(Label::primary(sp, ""))
                .with_label(Label::secondary(at, "evaluation stopped here")),
        );
        return;
    }
}

/// ゲートの端子と遅延 (§28.3、§28.16)。出力・双方向の端子は左辺値、入力・制御の端子は自己決定で
/// 型付けする。幅が 1 でない端子は警告 `SM0127` (最下位のビットを使う。記憶。[要VCS確認 V-120])。
fn check_gates(cx: &mut TyCx<'_>) {
    let m = cx.module;
    for g in &m.gates {
        let kw = g.kind.keyword();
        for (i, &t) in g.terminals.iter().enumerate() {
            let id = match g.terminal_role(i) {
                TerminalRole::Output | TerminalRole::Inout => typeck_lvalue(cx, t),
                TerminalRole::Input | TerminalRole::Control => {
                    typeck_expr(cx, t, Ctx::SelfDetermined)
                }
            };
            if matches!(cx.texprs[id].kind, TExprKind::Error) {
                continue;
            }
            let sp = m.exprs[t].span;
            match cx.texprs[id].ty {
                VType::Int { width: 1, .. } => {}
                VType::Int { width, .. } => cx.warn(
                    codes::SM0127,
                    sp,
                    format!(
                        "a terminal of `{kw}` is {width} bits wide; only the least significant bit \
                         is used (§28.3)"
                    ),
                ),
                _ => cx.error(
                    codes::SM0115,
                    sp,
                    format!("a terminal of `{kw}` must be a 1-bit integral value (§28.3)"),
                ),
            }
        }
        if let Some(d) = &g.delay {
            check_static_delay(cx, d, &format!("a delay of `{kw}`"));
        }
    }
}

/// 型付きの左辺値の中の、定数でない選択 (`BitsDyn`、畳み込めなかった配列の添字)。
fn dynamic_select(cx: &TyCx<'_>, id: TExprId) -> Option<Span> {
    let mut work = vec![id];
    while let Some(x) = work.pop() {
        match &cx.texprs[x].kind {
            TExprKind::Concat(v) => work.extend(v.iter().copied()),
            TExprKind::Select { base, sel } => {
                match sel {
                    SelectKind::BitsDyn { .. } => return Some(cx.texprs[x].span),
                    SelectKind::Elem { index }
                        if !matches!(cx.texprs[*index].kind, TExprKind::Const(_)) =>
                    {
                        return Some(cx.texprs[x].span);
                    }
                    _ => {}
                }
                work.push(*base);
            }
            _ => {}
        }
    }
    None
}

/// 手続き的連続代入の対象の型 (§10.6.1、§10.6.2): 選択は定数だけ (`SM0126`)。unpacked 配列の全体は
/// 左辺値の型付けが `SM0102` にする。形の規則 (変数の選択の禁止等) は lowering の `SM0030`。
fn check_proc_cont_target(cx: &mut TyCx<'_>, kind: ProcContKind, e: ExprId) {
    let id = typeck_lvalue(cx, e);
    let what = match kind {
        ProcContKind::Assign => "`assign`/`deassign`",
        ProcContKind::Force => "`force`/`release`",
    };
    if let Some(sp) = dynamic_select(cx, id) {
        cx.error(
            codes::SM0126,
            sp,
            format!("a select in the target of {what} must be a constant select (§10.6.2)"),
        );
    }
}

/// `inout` ポートの接続 (§23.3.3): 変数は不可 (`SM0125`)、選択は定数だけ (M2 の制限 `UN0223`)。
/// 利用者の関数の呼び出しを含む添字は、定数関数 (§13.4.3) なら elab が後で畳み込むので、ここでは止めない (畳み込め
/// なければ mirgen の `EL0407`)。
fn check_inout_conn(cx: &mut TyCx<'_>, e: ExprId, id: TExprId) {
    let m = cx.module;
    let mut work = vec![e];
    while let Some(x) = work.pop() {
        match &m.exprs[x].kind {
            ExprKind::Name(d) => {
                if m.decls[*d].kind != DeclKind::Var {
                    continue;
                }
                let n = cx.name(*d).to_owned();
                let sp = m.exprs[x].span;
                cx.error(
                    codes::SM0125,
                    sp,
                    format!(
                        "an inout port must be connected to a net, but `{n}` is a variable (§23.3.3)"
                    ),
                );
            }
            ExprKind::Index { base, .. } | ExprKind::Slice { base, .. } => work.push(*base),
            ExprKind::Concat(v) => work.extend(v.iter().copied()),
            _ => {}
        }
    }
    if let Some(sp) = dynamic_select(cx, id)
        && !has_call(cx, id)
    {
        cx.error(
            codes::UN0223,
            sp,
            "unsupported: a non-constant select in an inout port connection (§23.3.3; planned for \
             a later milestone)",
        );
    }
}

/// 左辺値 `id` の選択の添字のどこかに、利用者の関数の呼び出しがあるか。
fn has_call(cx: &TyCx<'_>, id: TExprId) -> bool {
    let mut work = vec![id];
    while let Some(x) = work.pop() {
        match &cx.texprs[x].kind {
            TExprKind::Call { .. } => return true,
            TExprKind::Const(_) | TExprKind::Error | TExprKind::Signal(_) | TExprKind::Hier(_) => {}
            TExprKind::Unary { arg, .. }
            | TExprKind::LogNot { arg }
            | TExprKind::Reduce { arg, .. }
            | TExprKind::Conv { arg, .. } => work.push(*arg),
            TExprKind::MinTypMax { chosen } => work.push(*chosen),
            TExprKind::Binary { lhs, rhs, .. }
            | TExprKind::Compare { lhs, rhs, .. }
            | TExprKind::Logical { lhs, rhs, .. } => work.extend([*lhs, *rhs]),
            TExprKind::Shift { value, amount, .. } => work.extend([*value, *amount]),
            TExprKind::Pow { base, exp } => work.extend([*base, *exp]),
            TExprKind::Cond { c, t, e } => work.extend([*c, *t, *e]),
            TExprKind::Concat(items) | TExprKind::Repl { items, .. } => {
                work.extend(items.iter().copied());
            }
            TExprKind::Select { base, sel } => {
                match sel {
                    SelectKind::Elem { index } => work.push(*index),
                    SelectKind::BitsDyn { lo, .. } => work.push(*lo),
                    SelectKind::BitsConst { .. } => {}
                }
                work.push(*base);
            }
            TExprKind::SysCall { args, .. } => work.extend(args.iter().flatten().copied()),
        }
    }
    false
}

fn check_assign(cx: &mut TyCx<'_>, lhs: ExprId, rhs: ExprId) {
    let l = typeck_lvalue(cx, lhs);
    let lt = cx.texprs[l].ty;
    if lt == VType::Event {
        let sp = cx.espan(lhs);
        cx.error(codes::SM0115, sp, "a named event cannot be assigned");
        let _ = typeck_expr(cx, rhs, Ctx::SelfDetermined);
        return;
    }
    let _ = typeck_expr(cx, rhs, Ctx::Assign { lhs: lt });
}

fn check_timing(cx: &mut TyCx<'_>, t: &Timing) {
    match t {
        Timing::Delay(e) => {
            let _ = typeck_expr(cx, *e, Ctx::SelfDetermined);
        }
        Timing::Event(items) => {
            for it in items {
                check_event_item(cx, it);
            }
        }
        Timing::Repeat { count, events } => {
            let _ = typeck_expr(cx, *count, Ctx::SelfDetermined);
            for it in events {
                check_event_item(cx, it);
            }
        }
        Timing::Implicit => {}
    }
}

/// イベント式の項目 (§9.4.2)。名前付きイベントは辺なしだけ。実数に辺は付けられない。
fn check_event_item(cx: &mut TyCx<'_>, it: &EventItem) {
    let m = cx.module;
    let e = it.expr;
    let is_event = match &m.exprs[e].kind {
        ExprKind::Name(d) => m.decls[*d].kind == DeclKind::Event,
        _ => false,
    };
    if is_event || cx.sd(e) == VType::Event {
        let id = typeck_lvalue(cx, e);
        let _ = id;
        if it.edge != Edge::Any {
            cx.error(
                codes::SM0112,
                it.span,
                "`posedge`/`negedge` cannot be applied to a named event (§9.4.2)",
            );
        }
        return;
    }
    let id = typeck_expr(cx, e, Ctx::SelfDetermined);
    if is_real(cx.texprs[id].ty) && it.edge != Edge::Any {
        cx.error(
            codes::SM0112,
            it.span,
            "`posedge`/`negedge` cannot be applied to a real (§9.4.2)",
        );
    }
}

/// `case` (§12.5): 式と全ての項目を、それらの最大の幅に揃える。符号は全部が符号付きのときだけ符号付き。
fn check_case(cx: &mut TyCx<'_>, kind: CaseKind, sel: ExprId, items: &[CaseItem], span: Span) {
    let mut t = cx.sd(sel);
    for it in items {
        for l in &it.labels {
            let lt = cx.sd(*l);
            t = combine(t, lt);
        }
    }
    if !is_value(t) {
        t = LOGIC1;
    }
    if is_real(t) && kind != CaseKind::Case {
        cx.error(
            codes::SM0101,
            span,
            "`casez`/`casex` cannot be applied to a real",
        );
        t = VType::int(64, true, true);
    }
    let id = cx.emit(sel, t);
    cx.roots[sel.index()] = Some(id);
    for it in items {
        for l in &it.labels {
            if cx.roots[l.index()].is_none() {
                let id = cx.emit(*l, t);
                cx.roots[l.index()] = Some(id);
            }
        }
    }
}

fn check_task_call(cx: &mut TyCx<'_>, callee: &Callee, args: &[ExprId], span: Span) {
    let (sig, name) = match callee {
        Callee::Subr(s) => {
            cx.ensure_subr_typed(*s);
            let n = cx.interner.resolve(cx.module.subrs[*s].name).to_owned();
            (cx.subr_sig(*s), n)
        }
        Callee::Hier(p) => match cx.hier.subr(p) {
            Some(sig) => (sig, "task".to_owned()),
            None => {
                cx.error(
                    codes::SM0114,
                    span,
                    "cannot determine the type of this hierarchical task",
                );
                return;
            }
        },
    };
    if let Some(ids) = cx.call_args(&sig, args, span, &name) {
        for (a, id) in args.iter().zip(ids) {
            cx.roots[a.index()] = Some(id);
        }
    }
}

fn check_sys_task(
    cx: &mut TyCx<'_>,
    task: svsim_mir::SysTaskId,
    args: &[Option<ExprId>],
    span: Span,
) {
    let info = task.info();
    // no-op のタスク (`$fsdbDumpvars(0, tb)` 等、PLAN §10.4) の引数はスコープ・信号の名前でありうる
    // ので値として型付けしない (lowering はスコープ引数として下ろしてある。エラボも解決しない)。
    if info.support == svsim_mir::Support::NoOp {
        return;
    }
    let m = cx.module;
    for (i, a) in args.iter().enumerate() {
        let Some(a) = *a else { continue };
        match info.args.kind_of(i) {
            Some(ArgKind::Lvalue) => {
                let _ = typeck_lvalue(cx, a);
            }
            Some(ArgKind::ScopeOrSignal) | None => {}
            Some(ArgKind::Memory) => {
                // メモリ全体 (§21.4)。配列の名前であること。
                let ok = match &m.exprs[a].kind {
                    ExprKind::Name(d) => cx.decl_type(*d).is_array(),
                    ExprKind::HierName(p) => cx.hier.signal(p).is_some_and(|t| t.is_array()),
                    ExprKind::Error => true,
                    _ => false,
                };
                if !ok {
                    let sp = m.exprs[a].span;
                    cx.error(
                        codes::SM0102,
                        sp,
                        format!("`{}` requires a memory (an unpacked array)", info.name),
                    );
                }
            }
            Some(ArgKind::ConstInt) => {
                let id = typeck_expr(cx, a, Ctx::SelfDetermined);
                if cx.probe(id) == Probe::NotConst {
                    let sp = m.exprs[a].span;
                    cx.error(
                        codes::SM0107,
                        sp,
                        format!("this argument of `{}` must be a constant", info.name),
                    );
                }
            }
            Some(ArgKind::Real) => {
                let _ = typeck_expr(cx, a, Ctx::Assign { lhs: VType::Real });
            }
            Some(_) => {
                let _ = typeck_expr(cx, a, Ctx::SelfDetermined);
            }
        }
    }
    // 書式 (§21.2.1)。
    if let (Some(start), Some(radix)) = (info.args.format_start(), info.default_radix)
        && start <= args.len()
    {
        let mut fa: Vec<FmtArg<'_>> = Vec::new();
        let mut runtime = false;
        for (k, a) in args[start..].iter().enumerate() {
            fa.push(match a {
                None => FmtArg::Empty,
                Some(e) => match &m.exprs[*e].kind {
                    ExprKind::StrLit(raw) => FmtArg::Literal(raw),
                    _ => {
                        // `$sformat` の書式が変数なら実行時に解析する。
                        if k == 0 && info.args.kinds.get(start) == Some(&ArgKind::Formatted) {
                            runtime = true;
                        }
                        FmtArg::Value
                    }
                },
            });
        }
        if !runtime {
            check_format(cx, &fa, radix, span, info.name);
        }
    }
}

fn check_format(cx: &mut TyCx<'_>, fa: &[FmtArg<'_>], radix: FmtRadix, span: Span, name: &str) {
    match FormatSpec::from_args(fa, radix) {
        Ok(spec) => {
            // `%v` (§21.2.1.5) は M2 で実行する (M2-T5、m-23)。残りの未対応の変換は M3。
            let unsupported = spec.items.iter().find_map(|it| match it {
                svsim_mir::FmtItem::Conv { spec, .. }
                    if !spec.conv.m1_supported() && spec.conv != svsim_mir::FmtConv::Strength =>
                {
                    Some(spec)
                }
                _ => None,
            });
            if let Some(c) = unsupported {
                cx.error(
                    codes::UN0218,
                    span,
                    format!(
                        "unsupported: format specification '%{}' in `{name}` (planned for M3)",
                        c.conv.letter()
                    ),
                );
            }
        }
        // 書式の誤り・引数の不足は警告 (VCS は実行する。[要VCS確認 V-53])。
        Err(e) => cx.warn(codes::SM0113, span, format!("`{name}`: {e} (§21.2.1)")),
    }
}
