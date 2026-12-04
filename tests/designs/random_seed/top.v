// random_seed -- $random(seed) の系列 (seed 変数は呼ぶたびに更新される)、範囲を絞る使い方、
// 呼ばれない $random: `?:` の選ばれない枝 (条件が 0/1 に決まる場合)、&& の左辺が 0 で短絡される右辺、
// || の左辺が 1 で短絡される右辺 (plan N-3)。呼ばれなければ seed は変わらない。
// IEEE 1800-2023: §20.15.1 ($random)、Annex N (アルゴリズム)、§11.4.11 (条件演算子)、
// §11.4.7 (論理演算子)、§11.3.5 (演算子の短絡評価)。
// 避けるもの: seed なしの $random (初期 seed は処理系依存)、条件が x の ?: の両枝の $random (評価順)。
// 競合なし: プロセスは 1 つ。
`timescale 1ns/1ns

module top;
  integer seed, seed2, s0;
  integer r;
  integer k;
  reg [31:0] d;
  reg [7:0]  b8;
  reg        en;
  reg        hit;
  reg        zero, one;

  initial begin
    #1;
    // seed ごとの最初の 5 個
    seed = 0;
    for (k = 0; k < 5; k = k + 1) begin
      r = $random(seed);
      $display("seed0 #%0d r=%0d seed=%0d", k, r, seed);
    end
    seed = 1;
    for (k = 0; k < 5; k = k + 1) begin
      r = $random(seed);
      $display("seed1 #%0d r=%0d", k, r);
    end
    seed = -1;
    for (k = 0; k < 3; k = k + 1) begin
      d = $random(seed);
      $display("seed-1 #%0d d=%h", k, d);
    end
    seed = 42;
    for (k = 0; k < 5; k = k + 1) begin
      b8 = $random(seed) % 100;
      $display("seed42 #%0d %%100 -> b8=%0d", k, b8);
    end
    seed = 7;
    for (k = 0; k < 5; k = k + 1) begin
      r = {$random(seed)} % 10;
      $display("seed7 #%0d {}%%10 -> %0d", k, r);
    end

    // 2 つの独立な seed 変数は互いに影響しない
    seed = 123; seed2 = 123;
    r = $random(seed);
    r = $random(seed);
    $display("two seeds: seed=%0d seed2=%0d", seed, seed2);
    r = $random(seed2);
    $display("first_of_seed2=%0d seed2=%0d", r, seed2);

    // N-3: 呼ばれない $random は seed を変えない
    seed = 5; s0 = seed;
    zero = 1'b0; one = 1'b1;
    en = 1'b0;
    d = en ? $random(seed) : 32'd0;
    $display("?: false branch not taken: seed_unchanged=%b d=%0d", seed == s0, d);
    en = 1'b1;
    d = en ? 32'd0 : $random(seed);
    $display("?: true branch taken: seed_unchanged=%b d=%0d", seed == s0, d);
    hit = (zero && ($random(seed) & 1));
    $display("&& short-circuit: seed_unchanged=%b hit=%b", seed == s0, hit);
    hit = (one || ($random(seed) & 1));
    $display("|| short-circuit: seed_unchanged=%b hit=%b", seed == s0, hit);
    if (en == 1'b0 && $random(seed) > 0)
      $display("unexpected");
    $display("if && short-circuit: seed_unchanged=%b", seed == s0);
    // 左辺が真なら右辺を評価する (seed が変わる)
    hit = (one && ($random(seed) != 0));
    $display("&& evaluated: seed_unchanged=%b", seed == s0);
    $finish;
  end
endmodule
