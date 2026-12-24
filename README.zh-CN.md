# `kb-eval-bench`

[English](README.md) · [简体中文](README.zh-CN.md)

[![CI](https://github.com/knowledge-base-rag/kb-eval-bench/actions/workflows/ci.yml/badge.svg)](https://github.com/knowledge-base-rag/kb-eval-bench/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-APACHE)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-orange.svg)](https://www.rust-lang.org)

**检验 AI 助手到底是真的读了你的文档，还是随口编造了一条看起来很像那么回事的引用。**

当你向 AI 询问自己的笔记、PDF 或 Word 文档里的内容时，模型很容易引用根本不存在的句子、在文件已经修改后继续复述旧数字，或者在文档里压根没写相关内容时硬编一个答案。大多数 RAG 评测之所以测不出这些问题，是因为它们只依赖模糊的 LLM 打分，或者只用几十篇玩具文档做测试。

`kb-eval-bench` 直接对照磁盘上的真实文件，评测任意个人知识库助手、RAG 流水线或 MCP 服务器：
- **零成本揪出虚假引用（`$0`）：** 直接将每条引用的文件路径、行号、页码和原句与磁盘上的真实文件逐字比对，无需调用 LLM 裁判。
- **测出文件修改后的过期幻觉：** 在测试中途实时修改磁盘上的 Markdown、PDF 和 Word 文档，检查系统是否立刻返回最新事实，而不是继续吐出旧版本缓存。
- **覆盖不可答陷阱与真实大规模知识库：** 每套题库均包含约 `25%` 的伪前提不可答陷阱题，并横跨三个规模层级——从 `83` 篇笔记、`1,240` 篇合成笔记（`585K` token），一直测到真实的 `6,557` 篇 Obsidian 官方文档库（`12.0M` token，达 1M 上下文窗口的 `11.44×`）。
- **公平可比的开源基线：** 所有开源基线均使用完全相同的模型（`deepseek-chat`，`temp = 0.0`）运行——包括整库 1M 长上下文、按最近更新时间截断的 128K 长上下文、单轮分块 RAG（`bm25-fixed`、`hybrid-open`）以及同等计算预算的多步代理基线（`agentic-open`）。全部原始轨迹公开可查，每一项权衡取舍均如实披露。

> **严格开源与零闭源边界（`MIT OR Apache-2.0`，`v0.4.0`）：** 本仓库**仅**包含中立的开源核验器代码（`crates/kb-eval-verifier`）、公平开源基线、通用黑盒 HTTP/MCP 适配器（`configs/*.example.json`）、合成诊断数据集（`datasets/personal_kb_v1` [不可变 `v0.1.0`]、`datasets/scale_kb_v2`、`datasets/pdf_docx_v1`）以及锁定版本的公开真实语料 `datasets/obsidian_help_v1`。仓库中不含任何闭源服务端/编排器代码，也不含任何私有用户数据。

---

## 3 秒零成本快速体验（无需 API Key）

```bash
git clone https://github.com/knowledge-base-rag/kb-eval-bench.git
cd kb-eval-bench
cargo run -p kb-eval-bench -- --offline-demo
```

生成确定性的 `1,240` 篇合成知识库（`< 250 ms`）、`15` 份数字版 PDF/DOCX 核验语料（`< 15 ms`），或拉取锁定版本的 `6,557` 篇真实 `obsidianmd/obsidian-help` 文档库（`commit 50c20c5bae84`）：

```bash
cargo run --release -p kb-eval-bench -- generate-scale-v2 --out-dir datasets/scale_kb_v2 --verify-manifest
cargo run --release -p kb-eval-bench -- generate-pdf-docx-v1 --out-dir datasets/pdf_docx_v1 --verify-manifest
cargo run --release -p kb-eval-bench -- fetch-obsidian-help --out-dir datasets/obsidian_help_v1 --verify-manifest
```

---

## 三层级如实评测总览（`v0.3.0`）

所有赛道均运行在同一模型（`deepseek-chat`，`temp = 0.0`）、`$0` 本地 `intfloat/multilingual-e5-small` 向量模型与 `$0` 确定性磁盘原文核验器之上。完整数据表、精确 `p` 值、`pass^3` 复测稳定率、分维度明细、跨模型家族 Gemini 4 Neon Rubric #3 逐句蕴含核验、原始轨迹，以及 **「基线与 `kb-rag` 持平或领先的维度」** 均完整记录在 [**`RESULTS.zh-CN.md`**](RESULTS.zh-CN.md)。

| 系统 | 小规模合成库（`83` 篇，`~16K` tok） | 大规模合成库（`1,240` 篇，`585K` tok） | 真实语料 `obsidian-help`（`6,557` 篇，`12.0M` tok） | 单条核验通过成本（大合成 → 真实库） | 中位延迟 p50（大合成 → 真实库） | 实时改稿测试（`scale_kb_v2`，6 题） | 服务端持久化存储（大合成 → 真实库） |
|---|---:|---:|---:|---:|---:|---:|---:|
| `long-context-1m` / `long-context` | **97.1%** | **97.9%** *(`p = 1.0000`)* | **0.0%** *(HTTP 400：`11.44×` 1M)* | `$0.04207` *(命中缓存；未命中 `$0.1581`)* → N/A | `1,733 ms` → N/A | 文件修改即击穿缓存 | **0 B** *(每次传 `2.10 MiB`)* → 超窗失败 |
| `long-context-128k` *（含二进制 `mtime`）* | N/A | **45.8%** *(`p = 0.0005`)* | **52.8%** *(`p = 0.0005`)* | `$0.01556` → `$0.01644` | `1,468 ms` → `1,474 ms` | 仅装入 `16.4%` / `1.3%` | **0 B** *(每次传 `342–364 KiB`)* |
| `bm25-fixed` *（单轮检索）* | **85.7%** | **89.6%** *(`p = 0.0615`)* | **66.7%** *(`p = 0.0005`)* | **`$0.00066`** → **`$0.00105`** | **`873 ms`** → **`1,124 ms`** | `0/6` *(`bm25-static`，无监听)* | `6.63 MiB` → `104.07 MiB` |
| `hybrid-open` *（单轮 BM25+E5）* | **88.6%** | **85.4%** *(`p = 0.0185`)* | **72.2%** *(`p = 0.0020`)* | `$0.00078` → `$0.00129` | `882 ms` → `1,170 ms` | `0/6` *(`hybrid-static`，无监听)* | `14.85 MiB` → `215.41 MiB` |
| `agentic-open` *（同等算力多步代理）* | N/A | **93.8%** *(`p = 0.2694`；`75%` `pass^3`)* | **100.0%** *(`p = 1.0000`；`100%` `pass^3`)* | `$0.00460` → `$0.00656` | `3,413 ms` → `3,089 ms` | 除非另配监听否则为静态索引 | `14.85 MiB` → `215.41 MiB` *（`13 分钟`向量化）* |
| **`kb-rag`** *（黑盒 REST）* | **97.1%** | **97.9%** *(`100%` `pass^3`)* | **100.0%** *(`91.7%` `pass^3`)* | `$0.00553` → `$0.00644` | `3,049 ms` → `3,478 ms` | **6/6 严格通过** *（0 过期泄露）* | **0 B** → **0 B** *（`<1 秒`建索引；DB `0/0/0`）* |

- **基线与 `kb-rag` 持平或领先的维度（坦诚说明）：**
  - `long-context-1m` 在 `scale_kb_v2` 上与 `kb-rag` 打平（`97.9%`，`p = 1.0000`），且延迟更低（`1,733 ms`）；代价是命中缓存时成本仍高出 `7.6×`（`$0.04207`）、改稿击穿缓存后高出 `28.6×`（`$0.1581`），每次请求需上传 `2.10 MiB` 带行号提示词（原始文档库 `1.91 MiB`），Rubric #3 逐句蕴含略低（`98.6%` 对比 `kb-rag` 的 `100.0%`），且在 `6,557` 篇真实文档库上彻底超窗不可用（`11,997,531` 实测 token = `11.44×` 1M）。
  - `agentic-open` 在真实语料 `obsidian_help_v1` 上与 `kb-rag` 打平（`100.0%`，`p = 1.0000`），且 p50 中位延迟略低（`3,089 ms` 对比 `3,478 ms`）、`pass^3` 更高（`100.0%` 对比 `91.7%`）、Rubric #3 逐句蕴含更高（`98.4%` 对比 `96.7%`）；但单条核验成本略高（`$0.00656` 对比 `$0.00644`），需要服务端持久化 `215.41 MiB` 索引并耗时 `13 分钟` MPS 向量化（对比 `kb-rag` 的 `0 B` 服务端存储和 `<1 秒`冷启动索引），且在 `scale_kb_v2` 的 `pass^3`（`75.0%` 对比 `100.0%`）、时效替代链 `temporal_superseded`（`66.7%` 对比 `100.0%`）、p50/p95 延迟（`3,413 / 8,853 ms` 对比 `3,049 / 6,620 ms`）及 `scale_kb_v2` Rubric #3（`91.3%` 对比 `100.0%`）上落后于 `kb-rag`。
  - 单轮检索 `bm25-fixed` 与 `hybrid-open` 速度更快（`3–3.5×`）、成本更低（`5–8×`），但在真实语料 `obsidian_help_v1` 上准确率大幅下滑至 `66.7%` / `72.2%`（`p <= 0.002`），跨文档交叉引用更是跌至 `20.0%`。

- **推理 Token 与可预测成本赛道（`scale_kb_v2`，`1,240` 篇 / `585K` token，`deepseek-reasoner`）：** 在完全相同的 `48` 道难题上（详见 [**`RESULTS.zh-CN.md`**](RESULTS.zh-CN.md) 第三部分），引入推理 Token **无法挽救** 128K 截断（`long-context-128k-reasoner` 仅为 `43.8%`，`p = 0.0005`，反而多烧了 `56%` 的推理 Token）。整库直传的 `long-context-1m-reasoner` 得分为 `95.8%`（对比 `kb-rag-reasoner` 的 `100.0%` 为 `p = 0.2694`；对比非思考模型 `kb-rag` `deepseek-chat` 的 `97.9%` 为 `p = 0.7651`——两道失分题 `tmp-02`/`tmp-06` 均答对了历史关键点，只是多附了对比脚注），延迟更低（`2,492 / 4,201 ms` 对比 `3,447 / 7,670 ms`）；而 `kb-rag-reasoner` 将提示词 Token 压低 `15.0×`（`1.87M` 对比 `28.08M`），平均/中位推理 Token 降低 `-8.9%` / `-23.6%`（`182 / 126` 对比 `200 / 165`），标准费率成本低 `9.5×`（`$0.00965` 对比 `$0.09176`；即使按 V4.1-Flash `$0.006/M` 缓存价也低 `2.7×`，改稿未命中缓存时低 `14.6×`），单次查询最高成本上限低 `9.7×`（`$0.03320` 对比 `$0.32223`），且 Rubric #3 蕴含更高（`98.9%` 对比 `94.4%`）。

- **公开数字版 PDF/DOCX 核验赛道（`datasets/pdf_docx_v1`，`15` 份二进制文件 / `22` 题）与 `$0` 本地 Ollama 开源权重支持：** 详见 [**`RESULTS.zh-CN.md`**](RESULTS.zh-CN.md) 第四部分。在 `8` 份多页数字版 PDF（10-K 财报与勘误、主服务协议与补充协议、技术规范、渗透测试报告、RFC）、`6` 份带结构化表格的 OOXML `.docx` 文件以及 `1` 份扫描图片型 PDF 陷阱题上，`kb-rag`（`--ingest-mode auto-verified-only`，前后实测 Postgres `0/0/0`）、`bm25-fixed` 与 `hybrid-open` 均取得 **`100.0%`（`22/22`，`100.0%` `pass^3`，`0.0%` FAR/FRR）**（`long-context-128k` 为 `95.5%`，`p = 0.6397`，仅在 `tbl-04` 因意译表格引文失分）。**扫描件局限说明：** 本赛道完整验证数字文本 PDF 与 OOXML `.docx`，而纯图片扫描件 PDF 会自动闭锁拒答（`trp-01`），OCR / 视觉模型路由仍在 `kb-rag-143` 中独立跟踪。本地 Ollama 回环端点（`--base-url http://127.0.0.1:11434/v1`）支持免 API Key 零费用运行（已通过本地回环 Mock HTTP 自动化测试验证；由于当前测试机未安装 Ollama，暂未收录实机 Ollama 轨迹）。

---

## 完整复现指南

### 1. 启动 `$0` 本地 `intfloat/multilingual-e5-small` 向量服务（自动识别 MPS/CUDA/CPU）

```bash
uv run --with sentence-transformers --with fastapi --with uvicorn \
  python scripts/local_embed_server.py --port 18090 --device auto --batch-size 128
```

### 2. 运行真实语料 `obsidian_help_v1`（`6,557` 篇笔记，6 条赛道合计约 `$1.27`）

```bash
export KB_BENCH_LLM_BASE_URL="https://api.deepseek.com/v1"
export KB_BENCH_LLM_MODEL="deepseek-chat"
export KB_BENCH_LLM_API_KEY="sk-..."

# 1. 拉取锁定版本的 obsidianmd/obsidian-help 并校验 BLAKE3 清单
cargo run --release -p kb-eval-bench -- fetch-obsidian-help \
  --out-dir datasets/obsidian_help_v1 \
  --verify-manifest

# 2. 运行整库超窗验证 + 单轮检索 + 同等算力多步代理基线（启用向量磁盘缓存）
cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/obsidian_help_v1 \
  --out-dir results/obsidian_help_v1 \
  --systems long-context,long-context-128k,bm25-fixed,hybrid-open,agentic-open \
  --embed-url http://127.0.0.1:18090/v1 \
  --embed-cache-dir .hillclimb/embed-cache \
  --pass-k 3 \
  --max-budget-usd 2.0 \
  --concurrency 4

# 3. 接入任意黑盒 HTTP REST 或 Streamable HTTP MCP 服务
export KB_RAG_BENCH_ENDPOINT="http://127.0.0.1:18080/api/v1/vaults/1/ask"
export KB_RAG_BENCH_TOKEN="kbr_pat_..."
cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/obsidian_help_v1 \
  --out-dir results/obsidian_help_v1 \
  --systems "" \
  --adapter configs/kb-rag.example.json \
  --pass-k 3 \
  --max-budget-usd 1.0 \
  --concurrency 4

# 4. 跨模型家族 Rubric #3 逐句蕴含裁判（经 agy-run 为 $0）与汇总报告
cargo run --release -p kb-eval-bench -- judge \
  --dataset-dir datasets/obsidian_help_v1 \
  --results-dir results/obsidian_help_v1 \
  --provider agy-run \
  --judge-model gemini-4-neon \
  --max-per-system 18

cargo run --release -p kb-eval-bench -- report \
  --results-dir results/obsidian_help_v1 \
  --dataset-name obsidian_help_v1 \
  --date 2026-12-19
```

### 3. 运行 `scale_kb_v2`（`1,240` 篇合成笔记，含 `agentic-open` 与串行 `long-context-1m`）

```bash
cargo run --release -p kb-eval-bench -- generate-scale-v2 --out-dir datasets/scale_kb_v2 --verify-manifest

# 串行运行 long-context-1m（--concurrency 1），先通过 2 次预热验证前缀缓存生效（缓存后约 $1.98）
cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/scale_kb_v2 \
  --out-dir results/scale_v2 \
  --systems long-context-1m \
  --pass-k 1 \
  --concurrency 1 \
  --max-budget-usd 2.50

# 运行同等算力 agentic-open + 单轮检索 + 128K 按时间截断基线
cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/scale_kb_v2 \
  --out-dir results/scale_v2 \
  --systems long-context-128k,bm25-fixed,hybrid-open,agentic-open \
  --embed-url http://127.0.0.1:18090/v1 \
  --embed-cache-dir .hillclimb/embed-cache \
  --pass-k 3 \
  --concurrency 4 \
  --max-budget-usd 2.00

# 在独立目录 results/reasoning_track_v1 中运行推理 Token 与可预测成本赛道（deepseek-reasoner）
KB_BENCH_LLM_MODEL="deepseek-reasoner" cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/scale_kb_v2 \
  --out-dir results/reasoning_track_v1 \
  --systems long-context-128k \
  --system-suffix -reasoner \
  --pass-k 1 \
  --concurrency 2 \
  --max-budget-usd 1.50

KB_BENCH_LLM_MODEL="deepseek-reasoner" cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/scale_kb_v2 \
  --out-dir results/reasoning_track_v1 \
  --systems long-context-1m \
  --system-suffix -reasoner \
  --pass-k 1 \
  --concurrency 1 \
  --max-budget-usd 5.00
```

### 4. 运行公开数字版 PDF/DOCX 赛道（`datasets/pdf_docx_v1`）或零云端本地 Ollama（`$0`）

```bash
# 重新生成并校验确定性的 15 份 PDF/DOCX 语料（8 份数字 PDF + 1 份扫描 PDF 陷阱 + 6 份 DOCX）
cargo run --release -p kb-eval-bench -- generate-pdf-docx-v1 \
  --out-dir datasets/pdf_docx_v1 --verify-manifest

# 零云端本地 Ollama 运行（127.0.0.1/localhost 无需 API Key，费用 $0.00，输出到独立目录）
# 若已启动本地 E5 向量服务，可配合 --embed-url http://127.0.0.1:18090/v1 一并运行 hybrid-open。
cargo run --release -p kb-eval-bench -- run \
  --dataset-dir datasets/pdf_docx_v1 \
  --out-dir results/pdf_docx_v1_ollama \
  --systems bm25-fixed,long-context-128k \
  --system-suffix -ollama-qwen2.5-7b \
  --base-url http://127.0.0.1:11434/v1 \
  --llm-model qwen2.5:7b \
  --max-budget-usd 0 \
  --pass-k 1 \
  --concurrency 1
```

---

## 仓库目录结构

- [`crates/kb-eval-verifier`](crates/kb-eval-verifier/) — 纯 Rust 确定性核验库：安全路径边界约束、带文件系统 `mtime` 的 Markdown/PDF/DOCX 磁盘提取器、逐字原句对齐、中日韩空格规范化、零命中伪前提校验、实时改稿新旧事实对照检查、BLAKE3 摘要校验、固定种子 Bootstrap 95% 置信区间（`SplitMix64`）、配对 Bootstrap `p` 值、`pass@1` 与 `pass^k`、成本可预测性（`p50`/`p95`/`max`/CV）与 Token 计费。
- [`crates/kb-eval-bench`](crates/kb-eval-bench/) — 纯 Rust 命令行工具（`--offline-demo`、`generate-scale-v2`、`generate-pdf-docx-v1`、`fetch-obsidian-help`、`run`、`mutate`、`judge`、`report`、`fetch-scale`），内置 CJK 友好的 Okapi BM25、按标题分块器、带磁盘向量缓存的 E5 RRF 混合检索基线、同等算力 `agentic-open` 多步工具循环、`long-context` / `long-context-1m`（预热验证串行前缀缓存）/ `long-context-128k`（含二进制 `mtime` 回退）、通用 HTTP/MCP 适配器以及实时改稿评测器。
- [`datasets/obsidian_help_v1`](datasets/obsidian_help_v1/) — `v0.3.0` 外部真实 `6,557` 篇（`12.0M` token）语料（`manifest.json` 锁定 `obsidianmd/obsidian-help@50c20c5bae84`，含 36 道客观中/英/跨文档/伪前提考题）。
- [`datasets/scale_kb_v2`](datasets/scale_kb_v2/) — 合成 `1,240` 篇诊断语料（含经过校验的 BLAKE3 目录哈希 `manifest.json`、确定性二进制 `mtime`、48 道考题与 6 道实时改稿考题）。
- [`datasets/pdf_docx_v1`](datasets/pdf_docx_v1/) — 公开数字版 PDF 与 DOCX 核验语料（确定性 BLAKE3 哈希 `7f345e5e...8335`，含 15 份二进制文件及 1 份扫描 PDF 拒答陷阱，22 道考题覆盖 `p.N`/`§N` 引用、表格计算、替代性补充协议与伪前提陷阱）。
- [`datasets/personal_kb_v1`](datasets/personal_kb_v1/) — 不可变 `v0.1.0` 83 篇合成知识库 + 70 道考题 + 8 道实时改稿考题。
- [`results/`](results/) — 不可变 `v0.1.0` 原始结果（`results/traces/`）、`scale_kb_v2` 结果（`results/scale_v2/`）、`v0.3.0` 真实语料 `obsidian_help_v1` 结果（`results/obsidian_help_v1/`）、推理 Token 与可预测成本赛道结果（`results/reasoning_track_v1/`）以及公开 PDF/DOCX 赛道结果（`results/pdf_docx_v1/`）。

## 参与贡献与安全披露

- 请阅读 [`CONTRIBUTING.md`](CONTRIBUTING.md) 与 [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md)。
- 如发现安全漏洞，请依照 [`SECURITY.md`](SECURITY.md) 私密上报。
- 本仓库采用 [`MIT`](LICENSE-MIT) 或 [`Apache-2.0`](LICENSE-APACHE) 双重开源协议。
