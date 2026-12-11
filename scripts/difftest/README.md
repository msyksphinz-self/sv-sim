# scripts/difftest — Icarus を使う差分テストの補助 (M1-T9a)

設計は `docs/milestones/M1/plan.md` §9。Icarus Verilog は**手元には入れず、CI (GitHub Actions) だけで使う** (U-2)。
sv-sim と期待出力の比較そのもの (`cargo test -p svsim-cli --test diff_designs`) は Icarus を使わない。

| ファイル | 内容 |
|---|---|
| `gen-icarus.sh` | 設計集 (`tests/designs`) を Icarus で実行して期待出力を作る。中身は `svsim-difftest gen-icarus` (`crates/svsim-difftest`) |
| `icarus-vcs-check.sh` | VCS 確認用テスト集 (`tests/vcs-check`) を Icarus でコンパイル・実行し、`VCSCHK` の行を集める |
| `emit-to-log.sh` | CI の結果ファイルをマーカーで囲んでジョブのログに出す (M1-T9c) |
| `import-from-log.sh` | ジョブのログ (gh api の REST) からマーカーの間を取り出してファイルに復元し、バイト数と sha256 を検証する (M1-T9c) |
| `selftest-log-import.sh` | 上の 2 つの自己テスト (偽のログから復元できるか。ネットワーク・Icarus 不要) |

## 1. CI のジョブ

| ジョブ | 起動 | 内容 | 成果物 | 失敗時 |
|---|---|---|---|---|
| `icarus-golden` | push / pull_request | `gen-icarus.sh --mode golden` で全設計の期待出力を作り直し、`git diff --exit-code tests/designs` | `icarus-golden` | 落とす |
| `icarus-designs` | workflow_dispatch (入力 `filter`) | `gen-icarus.sh --mode designs --filter <filter>` | `icarus-designs` | 落とさない |
| `icarus-vcs-check` | push / pull_request / workflow_dispatch | `icarus-vcs-check.sh` | `icarus-vcs-check` | 落とさない |

### 1.1 `gen-icarus.sh` のモード
- **golden**: コミット済みの `expected.icarus.txt` (と `expected.vcd.icarus`) を新しい出力で上書きし、差は次の
  `git diff` で検出する。`expected.icarus.txt` の無い設計は「未作成」(`uncreated`) として成果物だけ作り、失敗にしない
  (初回モード、plan.md §13.3)。期待出力がコミット済みの設計で `meta.toml` の誤り・コンパイルエラー・実行の失敗
  (制限時間超過)・VCD が無い/読めない場合は終了コード 1。
- **designs**: 設計集には書かない。成果物だけ作り、常に終了コード 0 (設計集を書く途中の往復用。R-10)。
- 実行の中身: 設計ごとに `<out>/<name>/work/` に設計のディレクトリを写し、そこで
  `iverilog -g2005 -s <top> -o sim.vvp [-D<defines>] <files>` → `vvp -n sim.vvp [plusargs]` (標準入力は空)。
- 成果物の中身 (`<out>/<name>/`): `expected.icarus.txt` (vvp の標準出力そのまま)、`expected.vcd.icarus`
  (`meta.vcd` がある設計。`$date` の中身は消す)、`iverilog.cmd`/`.stdout`/`.stderr`、`vvp.cmd`/`.stderr`/`.exit`、
  `status.txt`、`work/`。`<out>/summary.txt` に 1 行 1 設計の結果と合計 (`TOTAL ... result=PASS|FAIL`)。
- `meta.toml` のキーは `crates/svsim-difftest/src/meta.rs` の doc を参照 (見本: `tests/designs/{counter_sync,fifo_sync,task_bus}`)。
- 手元では Icarus が無いので動かない。`svsim-difftest list` で `meta.toml` の検査だけはできる:
  `cargo run -q -p svsim-difftest -- list`。

### 1.2 `icarus-vcs-check.sh` の対応
`tests/vcs-check/run_vcs.sh` と同じ実行名で、VCS のオプションを Icarus に読み替える。Icarus には `-sverilog` が無く、
拡張子で言語を変えないので、「`-sverilog` なし」を `-g2005`、「あり」を `-g2012` にした。`kw_sv_ext` (VCS の
`+systemverilogext+`) は対応するものが無いので流さない。`$stop` (V-24) は `vvp -n` (`stop_n`) と、`-n` なしで
標準入力を `/dev/null` にしたもの (`stop_null`) の 2 通り。`include` の探索 (V-36) は既定 (`inc`) と
`-grelative-include` (`inc_rel`) の 2 通り。filelist (V-39) は `-c` (= VCS の `-f`) と `-F`。
`summary.txt` の先頭の `## <run> compile=<exit> run=<exit> <VCSCHK-END の行>` の表で、どの実行がコンパイルできたかが分かる。

## 2. `icarus-designs` を起動して結果を取る (gh api の REST だけを使う)

この環境では gh の GraphQL を使うサブコマンド (`gh run`、`gh workflow`、`gh pr` など) が使えないので、
**すべて `gh api` の REST で行う**。`{owner}`/`{repo}` は `gh api` がカレントのリポジトリの remote から埋める
(リポジトリの中で実行する)。`<branch>` は push 済みの作業ブランチ。

### 2.1 起動
```sh
gh api -X POST repos/{owner}/{repo}/actions/workflows/ci.yml/dispatches \
  -f ref=<branch> -f 'inputs[filter]=counter_sync,fifo'
```
- 成功すると何も出力されない (HTTP 204)。`inputs[filter]` を省略するか空にすると全設計。
- 区切りは `,` か空白で、各語を設計名の部分文字列として照合する。
- 同じ workflow_dispatch で `proptest-long` (最長 180 分)、`corpus-fetch`、`icarus-vcs-check` も動く
  (既存のジョブの起動条件は T9a の範囲外で変えていない)。`icarus-designs` の成果物を取ったら、
  2.5 の手順で run を取り消してよい。

### 2.2 run を見つける
```sh
gh api "repos/{owner}/{repo}/actions/workflows/ci.yml/runs?event=workflow_dispatch&branch=<branch>&per_page=5" \
  --jq '.workflow_runs[] | [.id, .status, (.conclusion // "-"), .created_at, .head_sha[0:10]] | @tsv'
```
起動した時刻の後の `created_at` で、`head_sha` がブランチの先頭のものを選ぶ (起動直後は数秒出てこないことがある)。

### 2.3 `icarus-designs` ジョブの終わりを待つ
run 全体は proptest-long のため長いので、ジョブ単位で見る。
```sh
gh api "repos/{owner}/{repo}/actions/runs/<run_id>/jobs?per_page=50" \
  --jq '.jobs[] | select(.name == "icarus-designs") | [.id, .status, (.conclusion // "-")] | @tsv'
```
`completed` になるまで間をおいて繰り返す。ジョブのログ (テキスト) が要るときは
`gh api repos/{owner}/{repo}/actions/jobs/<job_id>/logs > job.log`。

### 2.4 結果を取る (ジョブのログから。M1-T9c)
この環境からは成果物の zip をダウンロードできない (保存先のホストがネットワーク設定で許可されていない)。
そのため 3 つの Icarus ジョブは、結果のファイルを `emit-to-log.sh` で**ジョブのログにも出す** (`if: always()`)。
```sh
scripts/difftest/import-from-log.sh --run <run_id> --job icarus-designs            # 一時ディレクトリに復元
scripts/difftest/import-from-log.sh --run <run_id> --job icarus-designs --out DIR  # DIR (新規か空) に復元
```
- 中では `gh api repos/{owner}/{repo}/actions/runs/<run_id>/jobs` でジョブ ID を引き、
  `gh api repos/{owner}/{repo}/actions/jobs/<job_id>/logs` でログを取る (REST だけ。リポジトリの中で実行する)。
  ログを既に保存してあれば `--log job.log` で渡せる (ネットワークを使わない)。
- 最後の行に復元先のディレクトリを出す。`--out` を省くと `mktemp -d` (`$TMPDIR`、既定 `/tmp`) に作るので、
  scratch に置きたいときは `TMPDIR=<scratch>` を付けるか `--out` を渡す。
- 各ファイルのバイト数と sha256 がマーカーと合わなければ、そのファイルは置かずに終了コード 1。
- `--into-designs` を**明示したときだけ**、復元した `summary.txt` で `ok` の設計について
  `expected.icarus.txt` と `expected.vcd.icarus` を `tests/designs/<name>/` に写す (そのディレクトリがある設計だけ)。
  写した後は `git diff tests/designs` で中身を確かめてからコミットする。
- ログに出るファイル: `icarus-golden`/`icarus-designs` は `summary.txt` と各設計の `expected.icarus.txt`、
  `expected.vcd.icarus`、`status.txt`、`iverilog.stderr`、`vvp.stderr`、`vvp.exit`。`icarus-vcs-check` は
  `summary.txt`。`work/` や `.vvp` は出さない。
- ログの形式: ファイルごとに `@@SVSIM-FILE-BEGIN <相対パス> <バイト数> <sha256>`、中身 (末尾に改行が無ければ
  1 つ足す)、`@@SVSIM-FILE-END <相対パス>`。1 ファイル 1 MiB、合計 16 MiB を超えるもの・NUL を含むもの・
  相対パスが `[A-Za-z0-9._/+-]` 以外を含むものは出さず、`@@SVSIM-FILE-SKIP <相対パス> <バイト数> <理由>` を出す
  (取り込み時に標準エラーに表示)。中身の行が `::` で始まってもワークフローコマンドとして解釈されないよう、
  `::stop-commands::` で止めている。GitHub がログの各行の先頭に付ける時刻 (`2026-12-04T01:02:03.1234567Z `) と
  先頭の BOM は取り込み時に除く。
- 自己テスト: `sh scripts/difftest/selftest-log-import.sh` (`icarus-golden` ジョブでも毎回流す)。

### 2.4.1 (参考) 成果物の zip を取る
ネットワークが許す環境なら、成果物の zip も取れる。
```sh
gh api "repos/{owner}/{repo}/actions/runs/<run_id>/artifacts" \
  --jq '.artifacts[] | [.id, .name, .size_in_bytes, .expired] | @tsv'
mkdir -p /path/to/new-empty-dir && cd /path/to/new-empty-dir
gh api repos/{owner}/{repo}/actions/artifacts/<artifact_id>/zip > icarus-designs.zip
unzip -o icarus-designs.zip -d icarus-designs     # unzip が無ければ: python3 -I -m zipfile -e icarus-designs.zip icarus-designs
cat icarus-designs/summary.txt
```
- `name` が `icarus-designs` の id を使う (`icarus-vcs-check` も同じ手順で取れる)。
- 成果物は、ジョブがアップロードし終われば run 全体の終了前でも一覧に出る。
- 成果物は外部から来たデータなので、新しい空のディレクトリに展開し、中のスクリプトを実行しない。

### 2.5 (任意) run を取り消す
```sh
gh api -X POST repos/{owner}/{repo}/actions/runs/<run_id>/cancel
```

### 2.6 期待出力の取り込み (マネージャ)
`summary.txt` で `ok` の設計について、成果物 (またはログから復元したもの) の `<name>/expected.icarus.txt`
(と `expected.vcd.icarus`) を `tests/designs/<name>/` に写してコミットする
(`import-from-log.sh --into-designs` でもできる)。以後は `icarus-golden` がその設計を毎回作り直して照合する。
コンパイルエラー (`compile-error`) は `<name>/iverilog.stderr`、実行の問題は `vvp.stderr`・`vvp.exit` を見て、
設計の担当 (M1-T9b) に返す。

## 3. 正規化と比較の規則 (要約。詳細は `crates/svsim-difftest` の doc)
- 標準出力は行ごとに比べる。最終行の改行の有無は区別しない。行末の空白は残す。
- 比べる前に除く行: Icarus の `VCD info: dumpfile ... opened for output.`、`<file>:<line>: $finish called at <t> (<unit>)`、
  同じ形の `$stop called at`、sv-sim の行頭の `$finish called at ...`/`$stop called at ...`。
- 終了コードは比べない。
- VCD は「信号の階層名 → (時刻、その時刻の最終値) の列」で比べる (識別子コード・ヘッダ・`$dumpvars` の書き方・
  同じ時刻のグリッチ・先頭の 0 の省略・`$timescale` の書き方は無視)。
- `known_diff` のある設計は `expected.svsim.txt` と比べる (`known_diff_reason` に理由を書く)。ID の形 (`V-<番号>`、`PLAN:<節>`、`ICARUS:<種類>`) と `svsim_exit_code`・`order_dependent` は `tests/designs/README.md` を参照 (M1-T26)。
- sv-sim を `--sched-order=fifo`、`reverse`、`shuffle:<seed>` (seed 1, 2, 3, 0xdeadbeef) で実行し、
  結果が違えば競合の疑いとして報告する (Q-11)。
