//! CST のノードの種類 `SyntaxKind` (plan.md §3.4、M1-T4)。
//!
//! 名前は IEEE 1800-2023 Annex A の生成規則に沿って付ける。M1 (§1.3 の文法範囲) の全構文を
//! ここに列挙する。SystemVerilog の構文は M3 で列挙子を足す (`#[non_exhaustive]` にはしない。
//! workspace 内で網羅的な `match` をしたいため)。
//!
//! # 木の形の約束 (T5/T6a/T6b と sema の間の契約)
//! 各列挙子の doc に「子」の並びを書く。表記:
//! - `'x'` はトークン (キーワード・記号)、`Ident` は識別子のトークン (単純・エスケープのどちらも)。
//! - `[...]` は省略可、`{...}` は 0 回以上の繰り返し、`Expr` は式のノード ([`SyntaxKind::is_expr`])。
//! - **属性** `(* ... *)` (§5.12) は、それを前置した構文のノードの先頭の子 ([`SyntaxKind::Attribute`])
//!   になる (属性を書ける位置は Annex A に従う。意味は持たない、R-6)。どの形にも暗黙に
//!   `{Attribute}` が前置されうるものとし、個々の doc には書かない。
//! - 構文エラーで読み飛ばしたトークンは [`SyntaxKind::Error`] の子になり、木のどこにでも現れうる。
//!
//! トリビアは木の子にならない (トークンの先行トリビアとして持つ。`cst.rs`)。

macro_rules! define_syntax_kinds {
    ($($(#[$meta:meta])* $name:ident,)*) => {
        /// CST のノードの種類 (Annex A の生成規則に対応)。
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
        #[repr(u16)]
        pub enum SyntaxKind {
            $($(#[$meta])* $name,)*
        }

        impl SyntaxKind {
            /// 全種類 (宣言順)。
            pub const ALL: &'static [SyntaxKind] = &[$(SyntaxKind::$name,)*];

            /// 名前 (CST のゴールドの文字列化に使う。列挙子の名前と同じ)。
            pub fn name(self) -> &'static str {
                match self {
                    $(SyntaxKind::$name => stringify!($name),)*
                }
            }
        }
    };
}

define_syntax_kinds! {
    // ---------------------------------------------------------------- 全体
    /// ファイル全体 (§3.12 source_text)。子: `{ModuleDecl | Unsupported | Error}` の後に、最後の子として `Eof` トークン
    /// (末尾のトリビアを持つ)。燃料切れ・エラー上限で打ち切ったときは、残りのトークンが
    /// `Error` ノードにまとめて `Eof` の前に入る。
    SourceText,
    /// 構文エラーで読み飛ばしたトークン、または入れ子・式の深さの上限を超えた構文 (§3.5)。
    /// 子は任意 (読み飛ばしたトークンと、途中まで作ったノード)。
    Error,
    /// 未対応の構文 (UDP、`config`、SystemVerilog の構文など。`UN` 診断済み) を読み飛ばしたもの (§1.3)。
    /// 子は読み飛ばしたトークン。
    Unsupported,

    // ---------------------------------------------------------------- 属性 (§5.12)
    /// 属性 `(* attr_spec {, attr_spec} *)` (§5.12、A.9.1 attribute_instance)。読んで無視する (R-6)。
    /// 子: `'('` `'*'` `AttrSpec {',' AttrSpec}` `'*'` `')'`。
    Attribute,
    /// 属性の 1 項目 `name [= constant_expression]` (A.9.1 attr_spec)。子: `Ident ['=' Expr]`。
    AttrSpec,

    // ---------------------------------------------------------------- 式 (§11)
    /// 単純識別子の参照 `a` (A.8.4 primary の hierarchical_identifier のうち 1 要素のもの)。
    /// 子: `Ident`。
    NameExpr,
    /// 階層名 `tb.dut.cnt` (§23.6)。子: `Ident {'.' Ident}` (要素が 2 つ以上)。
    /// 途中の要素の選択 (`u[1].x`、インスタンスの配列・generate) を読むなら `'[' Expr ']'` が要素の後に入る (M2)。
    HierNameExpr,
    /// リテラル (§5.7〜§5.9)。子はリテラルのトークン: `UnsizedDecimal` / `RealLit` / `StringLit` /
    /// `TimeLit` / `UnbasedUnsized`、または基数付きの数値 `[IntSize] IntBase IntDigits`
    /// (§5.7.1。空白を挟んでよいので 2〜3 トークン)。
    LiteralExpr,
    /// 括弧 `( Expr )` (A.8.4)。子: `'(' Expr ')'`。中身が min:typ:max なら `Expr` は [`SyntaxKind::MinTypMaxExpr`]。
    ParenExpr,
    /// min:typ:max 式 `a : b : c` (§11.11、A.8.3 mintypmax_expression)。子: `Expr ':' Expr ':' Expr`。
    /// 括弧の中と遅延の位置に現れる。
    MinTypMaxExpr,
    /// 単項演算 (§11.4、A.8.3)。子: `op {Attribute} Expr`。`op` は `+ - ! ~ & ~& | ~| ^ ~^ ^~`。
    UnaryExpr,
    /// 2 項演算 (§11.4、A.8.3)。子: `Expr op {Attribute} Expr`。
    BinaryExpr,
    /// 条件演算子 `a ? b : c` (§11.4.11、右結合)。子: `Expr '?' {Attribute} Expr ':' Expr`。
    CondExpr,
    /// 連結 `{a, b}` (§11.4.12)。子: `'{' Expr {',' Expr} '}'`。
    ConcatExpr,
    /// 複製 `{n{a, b}}` (§11.4.12.1)。子: `'{' Expr ConcatExpr '}'` (`Expr` は回数)。
    ReplicateExpr,
    /// ビット選択・配列要素 `a[i]` (§11.5.1, §11.5.2)。子: `Expr '[' Expr ']'`。
    IndexExpr,
    /// 部分選択 `a[m:l]`、`a[i+:w]`、`a[i-:w]` (§11.5.1)。子: `Expr '[' Expr (':' | '+:' | '-:') Expr ']'`。
    PartSelectExpr,
    /// 関数呼び出し `f(a, b)`、`top.u.f(x)` (§13.4)。子: `(NameExpr | HierNameExpr) {Attribute} ArgList`。
    CallExpr,
    /// システムタスク・関数の呼び出し `$display(a)`、`$time` (§20, §21)。子: `SystemIdent [ArgList]`。
    SystemCallExpr,
    /// 呼び出しの引数の並び `( a, , b )` (A.8.2 list_of_arguments)。子: `'(' [Arg {',' Arg}] ')'`。
    /// `Arg` は `Expr` か [`SyntaxKind::EmptyArg`]。
    ArgList,
    /// 空の引数 (`$display(a,,b)` の 2 番目)。子なし。
    EmptyArg,

    // ---------------------------------------------------------------- 範囲・遅延・強度
    /// 範囲 `[msb : lsb]` (packed/unpacked の次元、§7.4、A.2.5)。子: `'[' Expr ':' Expr ']'`。
    Range,
    /// 遅延 (§9.4.1 delay_control、A.2.2.3 delay3/delay2/delay_value)。
    /// 子: `'#' (LiteralExpr | NameExpr | '(' MinTypMaxExpr-or-Expr {',' Expr} ')')`。
    Delay,
    /// 駆動強度 `(strong0, weak1)` (§28.11、A.2.2.2)。子: `'(' strength ',' strength ')'` (キーワード)。構文のみ (M2)。
    DriveStrength,
    /// 電荷強度 `(large)` (§28.11、trireg)。子: `'(' strength ')'`。構文のみ (M2)。
    ChargeStrength,

    // ---------------------------------------------------------------- 宣言 (§6)
    /// 型の部分 (A.2.2.1 data_type_or_implicit の Verilog の部分)。
    /// 子: `['reg' | 'integer' | 'time' | 'real' | 'realtime' | 'event'] ['signed' | 'unsigned'] {Range}`。
    /// キーワードが無いものは暗黙の型 (`input [7:0] a` の `[7:0]`、`parameter signed P`)。
    DataType,
    /// ネットの宣言 `wire [3:0] w = a & b, x;` (§6.7、A.2.1.3 net_declaration)。
    /// 子: `net_type [DriveStrength | ChargeStrength] ['vectored' | 'scalared'] [DataType] [Delay]
    /// Declarator {',' Declarator} ';'`。`net_type` は `wire tri wand wor tri0 tri1 trireg supply0
    /// supply1 triand trior uwire` のキーワード (`wire`/`tri` 以外は構文のみ、M2)。
    NetDecl,
    /// 変数の宣言 `reg signed [7:0] a, b = 1;`、`integer i;`、`event e;` (§6.8、A.2.1.3)。
    /// 子: `DataType Declarator {',' Declarator} ';'`。
    VarDecl,
    /// パラメータの宣言 `parameter W = 8, D = W*2;`、`localparam`、`parameter real R = 1.5;` (§6.20)。
    /// 子: `('parameter' | 'localparam') [DataType] Declarator {',' Declarator} [';']`。
    /// `;` は本体の宣言のときだけ (ヘッダの [`SyntaxKind::ParamPortList`] の中では無い)。
    ParamDecl,
    /// 宣言の 1 項目 (A.2.4 net_decl_assignment / variable_decl_assignment / param_assignment)。
    /// 子: `Ident {Range} ['=' Expr]`。
    Declarator,
    /// `genvar i, j;` (§27.4)。子: `'genvar' Ident {',' Ident} ';'`。構文のみ (M2)。
    GenvarDecl,
    /// `specparam` の宣言 (§30.4、モジュール項目のものも)。中身は読み飛ばして無視する (§1.3)。
    /// 子: `'specparam'` と `';'` までのトークン。
    Specparam,

    // ---------------------------------------------------------------- モジュール (§23)
    /// モジュールの宣言 (§23.2、A.1.2 module_declaration)。
    /// 子: `('module' | 'macromodule') Ident [ParamPortList] [PortList] ';' {ModuleItem} 'endmodule'`。
    ModuleDecl,
    /// ヘッダのパラメータの並び `#(parameter W = 8, localparam X = 1)` (A.1.3 parameter_port_list)。
    /// 子: `'#' '(' ParamDecl {',' ParamDecl} ')'`。`parameter` を省いた続きの項目
    /// (`#(parameter A = 1, B = 2)` の `B = 2`) は `Declarator` として直前の `ParamDecl` に入れる。
    ParamPortList,
    /// ポートの並び `( ... )` (A.1.3 list_of_ports / list_of_port_declarations)。
    /// 子: `'(' [(AnsiPort | Port) {',' (AnsiPort | Port)}] ')'`。
    PortList,
    /// ANSI 形式のポート `input wire [7:0] a` (§23.2.2.2、A.1.3 ansi_port_declaration)。
    /// 子: `[direction] [net_type] [DataType] Ident {Range}`。方向・型を省いたもの (`, b`) は前のポートを引き継ぐ。
    AnsiPort,
    /// 非 ANSI 形式のポート `a`、`.a(b)`、`{a, b}` (§23.2.2.1、A.1.3 port)。
    /// 子: `[Expr]` または `'.' Ident '(' [Expr] ')'`。
    Port,
    /// 本体のポート宣言 `input [7:0] a, b;` (§23.2.2.1、A.2.1.2)。関数・タスクの旧形式の引数宣言もこれ。
    /// 子: `direction [net_type] [DataType] Declarator {',' Declarator} ';'`。
    PortDecl,
    /// 連続代入 `assign #1 a = b, c = d;` (§10.3、A.6.1 continuous_assign)。
    /// 子: `'assign' [DriveStrength] [Delay] NetAssign {',' NetAssign} ';'`。
    ContinuousAssign,
    /// 連続代入の 1 項目 (A.6.1 net_assignment)。子: `Expr '=' Expr`。
    NetAssign,
    /// `initial` (§9.2.1)。子: `'initial' Stmt`。
    InitialConstruct,
    /// `always` (§9.2.2)。子: `'always' Stmt`。
    AlwaysConstruct,
    /// モジュールのインスタンス化 `foo #(4) u1 (...), u2 (...);` (§23.3、A.4.1.1)。
    /// 子: `Ident [ParamValueAssign] HierInstance {',' HierInstance} ';'`。
    ModuleInstantiation,
    /// パラメータの上書き `#(4)`、`#(.W(4))` (§23.10.2、A.4.1.1 parameter_value_assignment)。
    /// 子: `'#' '(' [Connection {',' Connection}] ')'` (`Connection` は `OrderedConnection` か `NamedConnection`)。
    ParamValueAssign,
    /// 1 つのインスタンス `u1 [3:0] (a, .b(c))` (A.4.1.1 hierarchical_instance)。
    /// 子: `Ident [InstanceArray] '(' [Connection {',' Connection}] ')'`。
    HierInstance,
    /// インスタンスの配列の次元 `[3:0]` (§23.3.3.5、Verilog-2001。構文のみ、M2)。
    /// [`SyntaxKind::HierInstance`]・[`SyntaxKind::GateInstance`] の名前の後に置く。子: `Range {Range}`。
    InstanceArray,
    /// 位置指定の接続 `a` (A.4.1.1 ordered_port_connection / ordered_parameter_assignment)。
    /// 子: `[Expr]` (空の接続 `u(a, , b)` は子なし)。
    OrderedConnection,
    /// 名前付きの接続 `.a(x)`、`.a()` (A.4.1.1 named_port_connection / named_parameter_assignment)。
    /// 子: `'.' Ident '(' [Expr] ')'`。`.a` (括弧なし) と `.*` は SystemVerilog (`UN`)。
    NamedConnection,
    /// ゲートのインスタンス化 `and #5 g1 (y, a, b), g2 (...);` (§28、A.3.1)。構文のみ (M2)。
    /// 子: `gate_kw [DriveStrength] [Delay] GateInstance {',' GateInstance} ';'`。
    GateInstantiation,
    /// ゲートの 1 インスタンス (A.3.1)。子: `[Ident [InstanceArray]] '(' Expr {',' Expr} ')'`。
    GateInstance,
    /// `defparam u.W = 4, v.X = 1;` (§23.10.1)。構文のみ (M2)。子: `'defparam' DefparamAssign {',' DefparamAssign} ';'`。
    Defparam,
    /// `defparam` の 1 項目。子: `Expr '=' Expr`。
    DefparamAssign,
    /// `specify ... endspecify` (§30)。中身は読み飛ばして無視する (§1.3)。子: `'specify'` から `'endspecify'` までのトークン。
    SpecifyBlock,

    // ---------------------------------------------------------------- generate (§27、構文のみ M2)
    /// `generate ... endgenerate` (§27.3)。子: `'generate' {ModuleItem} 'endgenerate'`。
    GenerateRegion,
    /// ループの generate `for (i = 0; i < N; i = i + 1) ...` (§27.4)。
    /// 子: `'for' '(' [ 'genvar' ] VariableAssign ';' Expr ';' VariableAssign ')' GenerateItem`。
    LoopGenerate,
    /// 条件の generate `if (c) ... [else ...]` (§27.5)。子: `'if' '(' Expr ')' GenerateItem ['else' GenerateItem]`。
    IfGenerate,
    /// case の generate (§27.5)。子: `'case' '(' Expr ')' {CaseGenerateItem} 'endcase'`。
    CaseGenerate,
    /// case の generate の項目。子: `(Expr {',' Expr} | 'default') [':'] GenerateItem`。
    CaseGenerateItem,
    /// generate の名前付き・名前なしのブロック (§27.3)。子: `'begin' [':' Ident] {ModuleItem} 'end'`。
    GenerateBlock,

    // ---------------------------------------------------------------- 関数・タスク (§13)
    /// 関数の宣言 (§13.4、A.2.6)。
    /// 子: `'function' ['automatic'] [DataType] Ident [TfPortList] ';' {item} {Stmt} 'endfunction'`。
    /// `item` は `PortDecl`・`VarDecl`・`ParamDecl` 等の宣言。
    FunctionDecl,
    /// タスクの宣言 (§13.3、A.2.7)。
    /// 子: `'task' ['automatic'] Ident [TfPortList] ';' {item} {Stmt} 'endtask'`。
    TaskDecl,
    /// 関数・タスクの ANSI 形式の引数の並び `(input a, output [7:0] b)` (A.2.7 tf_port_list)。
    /// 子: `'(' [TfPortItem {',' TfPortItem}] ')'`。
    TfPortList,
    /// 引数 1 個 (A.2.7 tf_port_item)。子: `[direction] [DataType] Ident {Range}`。
    TfPortItem,

    // ---------------------------------------------------------------- 文 (§9〜§12)
    /// 空の文 `;` (A.6.4 statement_or_null)。子: `';'`。
    NullStmt,
    /// ブロッキング代入 `a = #5 b;` (§10.4.1)。子: `Expr '=' [Delay | EventControl | RepeatEventControl] Expr ';'`。
    BlockingAssignStmt,
    /// ノンブロッキング代入 `a <= b;` (§10.4.2)。子: `Expr '<=' [Delay | EventControl | RepeatEventControl] Expr ';'`。
    NonblockingAssignStmt,
    /// `for` の初期化・更新の代入 `i = 0` (A.6.2 variable_assignment。`;` を含まない)。子: `Expr '=' Expr`。
    VariableAssign,
    /// 手続き的連続代入 `assign a = b;` (§10.6.1)。構文のみ (M2)。子: `'assign' VariableAssign ';'`。
    ProcAssignStmt,
    /// `deassign a;` (§10.6.1)。構文のみ (M2)。子: `'deassign' Expr ';'`。
    DeassignStmt,
    /// `force a = 1;` (§10.6.2)。構文のみ (M2)。子: `'force' VariableAssign ';'`。
    ForceStmt,
    /// `release a;` (§10.6.2)。構文のみ (M2)。子: `'release' Expr ';'`。
    ReleaseStmt,
    /// 順次ブロック `begin [: name] {decl} {Stmt} end` (§9.3.1)。子: `'begin' [':' Ident] {item} {Stmt} 'end'`。
    SeqBlock,
    /// 並列ブロック `fork [: name] ... join` (§9.3.2)。子: `'fork' [':' Ident] {item} {Stmt} 'join'`
    /// (`join_any`/`join_none` は M7)。
    ParBlock,
    /// `if (c) s [else s]` (§12.4)。子: `'if' '(' Expr ')' Stmt ['else' Stmt]`。
    IfStmt,
    /// `case`/`casez`/`casex` (§12.5)。子: `('case' | 'casez' | 'casex') '(' Expr ')' {CaseItem} 'endcase'`。
    CaseStmt,
    /// case の項目 (A.6.7 case_item)。子: `(Expr {',' Expr} | 'default') [':'] Stmt` (`default` の後の `:` は省略可)。
    CaseItem,
    /// `for (init; cond; step) s` (§12.7.1)。子: `'for' '(' VariableAssign ';' Expr ';' VariableAssign ')' Stmt`。
    ForStmt,
    /// `while (c) s` (§12.7.3)。子: `'while' '(' Expr ')' Stmt`。
    WhileStmt,
    /// `repeat (n) s` (§12.7.2)。子: `'repeat' '(' Expr ')' Stmt`。
    RepeatStmt,
    /// `forever s` (§12.7.2)。子: `'forever' Stmt`。
    ForeverStmt,
    /// タイミング制御付きの文 `#5 s`、`@(posedge clk) s` (§9.4、A.6.5 procedural_timing_control_statement)。
    /// 子: `(Delay | EventControl | ImplicitEventControl) Stmt` (`Stmt` は `NullStmt` でもよい)。
    TimingControlStmt,
    /// イベント制御 `@(posedge clk or negedge rst)`、`@(a, b)`、`@ev`、`@(a + b)` (§9.4.2)。
    /// 子: `'@' ('(' EventExpr {('or' | ',') EventExpr} ')' | NameExpr | HierNameExpr)`。
    EventControl,
    /// 暗黙のイベント制御 `@*`、`@(*)`、`@( * )`、`@ (*)` (§9.4.2.2)。4 つの書き方はすべてこの種類 (属性にしない、R-6)。
    /// 子: `'@' '*'` または `'@' '(' '*' ')'`。
    ImplicitEventControl,
    /// イベント式の 1 項目 `posedge a[i]` (§9.4.2、A.6.5 event_expression)。子: `['posedge' | 'negedge' | 'edge'] Expr`。
    EventExpr,
    /// 代入内の `repeat (n) @(...)` (§9.4.5)。子: `'repeat' '(' Expr ')' EventControl`。
    RepeatEventControl,
    /// `wait (c) s` (§9.4.3)。子: `'wait' '(' Expr ')' Stmt`。
    WaitStmt,
    /// 名前付きイベントの起動 `-> ev;` (§15.5.1)。子: `'->' Expr ';'`。
    EventTriggerStmt,
    /// `disable blk;` (§9.6.2)。構文のみ (M2)。子: `'disable' Expr ';'`。
    DisableStmt,
    /// サブルーチン呼び出しの文 `t(a, b);`、`tb.dut.drive(1);`、`$display(...);`、`t;` (§13.3, A.6.9)。
    /// 子: `(CallExpr | SystemCallExpr | NameExpr | HierNameExpr) ';'`。
    CallStmt,
}

impl SyntaxKind {
    /// 式のノードなら `true` ([`crate::ast::expr::Expr`] に変換できる種類)。
    pub fn is_expr(self) -> bool {
        use SyntaxKind::*;
        matches!(
            self,
            NameExpr
                | HierNameExpr
                | LiteralExpr
                | ParenExpr
                | MinTypMaxExpr
                | UnaryExpr
                | BinaryExpr
                | CondExpr
                | ConcatExpr
                | ReplicateExpr
                | IndexExpr
                | PartSelectExpr
                | CallExpr
                | SystemCallExpr
        )
    }

    /// 文のノードなら `true` ([`crate::ast::stmt::Stmt`] に変換できる種類)。
    pub fn is_stmt(self) -> bool {
        use SyntaxKind::*;
        matches!(
            self,
            NullStmt
                | BlockingAssignStmt
                | NonblockingAssignStmt
                | ProcAssignStmt
                | DeassignStmt
                | ForceStmt
                | ReleaseStmt
                | SeqBlock
                | ParBlock
                | IfStmt
                | CaseStmt
                | ForStmt
                | WhileStmt
                | RepeatStmt
                | ForeverStmt
                | TimingControlStmt
                | WaitStmt
                | EventTriggerStmt
                | DisableStmt
                | CallStmt
        )
    }

    /// 宣言のノードなら `true` (モジュール・ブロック・関数・タスクの中の宣言)。
    pub fn is_decl(self) -> bool {
        use SyntaxKind::*;
        matches!(
            self,
            NetDecl | VarDecl | ParamDecl | GenvarDecl | Specparam | PortDecl
        )
    }

    /// モジュール項目のノードなら `true` (A.1.4 module_item。宣言を含む)。
    pub fn is_module_item(self) -> bool {
        use SyntaxKind::*;
        self.is_decl()
            || matches!(
                self,
                ContinuousAssign
                    | InitialConstruct
                    | AlwaysConstruct
                    | ModuleInstantiation
                    | GateInstantiation
                    | Defparam
                    | SpecifyBlock
                    | GenerateRegion
                    | LoopGenerate
                    | IfGenerate
                    | CaseGenerate
                    | GenerateBlock
                    | FunctionDecl
                    | TaskDecl
            )
    }

    /// 誤り・未対応のノードなら `true` (sema はこの下をたどらない)。
    pub fn is_error(self) -> bool {
        matches!(self, SyntaxKind::Error | SyntaxKind::Unsupported)
    }
}

impl std::fmt::Display for SyntaxKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_is_in_declaration_order_and_names_unique() {
        for (i, k) in SyntaxKind::ALL.iter().enumerate() {
            assert_eq!(*k as usize, i);
        }
        let mut names: Vec<&str> = SyntaxKind::ALL.iter().map(|k| k.name()).collect();
        let n = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), n);
        assert_eq!(SyntaxKind::BinaryExpr.to_string(), "BinaryExpr");
    }

    #[test]
    fn required_kinds_exist() {
        // plan.md §13.1 M1-T4: Attribute・MinTypMax・Specparam・インスタンスの配列を含む。
        for name in [
            "Attribute",
            "MinTypMaxExpr",
            "Specparam",
            "InstanceArray",
            "SpecifyBlock",
            "ImplicitEventControl",
            "Error",
        ] {
            assert!(SyntaxKind::ALL.iter().any(|k| k.name() == name), "{name}");
        }
    }

    #[test]
    fn categories_are_disjoint() {
        for &k in SyntaxKind::ALL {
            let n = [k.is_expr(), k.is_stmt(), k.is_module_item(), k.is_error()]
                .iter()
                .filter(|b| **b)
                .count();
            assert!(n <= 1, "{k}");
        }
    }
}
