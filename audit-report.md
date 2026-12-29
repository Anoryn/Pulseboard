# Pulseboard 代码审计报告

> **修复复核已完成**。以下为原始静态审计，结论对应修复前的基线。过程与技术决策分别记在 [修复进度](repair-progress.md) 和 [修复说明](repair-notes.md)；最终结论以第 10 节为准。

审计日期：2026-12-29
审计对象：`E:/Anoryn/Pulseboard`（工作树 HEAD `2e43e9a`）
审计方式：只读静态分析、逐文件代码阅读、关键调用链追踪、只读 SQLite 结构检查；未执行构建、测试或任何写操作。

---

## 1. 项目概况

Pulseboard 是面向 Windows 的本地个人项目看板，采用 **Tauri 2 + Rust（后端核心）+ SQLite（WAL 模式）+ React 19 / TypeScript / Vite 6（前端）** 技术栈，无服务端、无账号体系、无远程 API。

核心模块：

| 层次 | 模块 | 职责 |
| --- | --- | --- |
| Rust 核心 | `src-tauri/src/core/discovery.rs` | 递归发现项目根目录、噪声目录与忽略规则过滤 |
| Rust 核心 | `src-tauri/src/core/static_info.rs` | 文件统计、TODO/FIXME/HACK 提取、语言/技术栈/依赖解析、增量指纹 |
| Rust 核心 | `src-tauri/src/core/git.rs` | 只读 `git` 子进程采集分支、改动、stash、提交数（5s 超时） |
| Rust 核心 | `src-tauri/src/core/scanner.rs` | Rayon 并行扫描、`scan_cache.json` 增量缓存与进度事件 |
| Rust 核心 | `src-tauri/src/core/rules.rs` | 状态判定（该关注/活跃中/已搁置）、评分与依据生成 |
| Rust 核心 | `src-tauri/src/core/db.rs` | SQLite 项目快照、备注与 `last_scan_at` 持久化（仅 `gui` feature） |
| Rust 核心 | `src-tauri/src/core/ai.rs`、`ai/stream.rs` | 可选本地 llama.cpp 管理、127.0.0.1 最小 HTTP/SSE 客户端、流式洞察与取消 |
| Rust 入口 | `src-tauri/src/main.rs` | 16 个 Tauri 命令、编辑器/资源管理器跳转、备注双写 |
| CLI | `src-tauri/src/bin/pulseboard-cli.rs` | `scan` / `roots` / `ignore` / `config` 只读扫描与配置维护 |
| 前端 | `src/App.tsx`、`dashboard/`、`details/`、`settings/`、`lib/` | 总览、详情抽屉、备注、待办检索、AI 设置与统一 IPC 封装 |

架构特征：前后端职责边界清晰；扫描全程只读用户项目文件；Git 子进程使用 `--no-optional-locks` 且环境变量隔离；所有 SQLite 查询均参数化；前端统一通过 `ApiError` 泛化原生错误文本。

---

## 2. 审计覆盖情况

### 已实际阅读并检查

- **全部后端源码（14 个 `.rs` 文件）**：`lib.rs`、`main.rs`、`build.rs`、`bin/pulseboard-cli.rs`，以及 `core/` 下 `model.rs`、`paths.rs`、`db.rs`、`discovery.rs`、`git.rs`、`rules.rs`、`scanner.rs`、`static_info.rs`、`ai.rs`、`ai/stream.rs`（含测试代码）。
- **全部前端源码（19 个 `.ts/.tsx` 文件）**：`main.tsx`、`App.tsx`、`lib/*.ts(x)`、`components/*`、`dashboard/*`、`details/*`、`settings/*`。
- **全部配置与测试**：`package.json`、`pnpm-lock.yaml`、`tsconfig.json`、`vite.config.ts`、`index.html`、`.gitignore`、`README.md`、`src-tauri/Cargo.toml`、`Cargo.lock`、`tauri.conf.json`、`tests/drawer-smoke.cjs`。
- **运行时数据（只读）**：`cache/rules.json`、`cache/pulseboard.sqlite`（表结构、索引、行数；当前均为空快照）。
- **关键调用链追踪**：
  1. 启动 → `get_dashboard` → `build_dashboard` → SQLite 快照 → `assess_owned` → 前端截断 30 条预览；
  2. 刷新 → `scan_projects_cmd` → `scan_with_progress`（发现 + Rayon 采集 + 缓存）→ `db.save_dashboard` → 进度事件；
  3. 待办详情 → `ProjectTodos` → `get_project_todos(id, fingerprint)` → 完整快照校验 → `open_todo` → 路径白名单 + `canonicalize` 前缀校验 → 编辑器启动；
  4. 备注保存 → `save_note` → `config.json` 镜像 + SQLite 双写与回滚；
  5. AI 洞察 → `ProjectInsight` → `aiAnalyzeProject` → `ActiveAnalysis` 单槽位 → `stream_project` → `start_or_reuse` → 127.0.0.1 HTTP/SSE → `cancel_ai_analysis` 取消链路。

### 未检查 / 未执行部分（明确声明）

1. 未执行 `cargo test`、`cargo check`、`pnpm build`、`tests/drawer-smoke.cjs` 及任何运行时动态测试（受"只读静态分析"限制，且构建会写入 `src-tauri/target/`）。因此所有问题均为静态代码分析结论，未做动态复现。
2. 未执行 `cargo audit`、`pnpm audit` 等依赖漏洞数据库比对；第三方依赖 CVE 状态标记为**待验证**。
3. `src/styles.css`（2566 行）仅检查响应式断点、溢出与关键布局规则，未逐行审计视觉样式；`src/lib/icons.tsx`（262 行）仅确认无动态脚本插入，未逐条核对 SVG 路径。
4. 未检查 MSI 安装包运行时行为、代码签名、WebView2 升级策略与 Windows 防火墙/杀软交互（仓库中不存在安装包生成产物与签名配置）。
5. 未对真实本地 llama.cpp 进程或真实编辑器执行集成验证；日志内容 `cache/logs/llama-pulseboard.log` 当前不存在。

---

## 3. 审计问题统计

| 风险等级 | 数量 | 修复优先级分布 |
| --- | --- | --- |
| Critical | 0 | — |
| High | 0 | — |
| Medium | 3 | P1 × 2，P2 × 1 |
| Low | 9 | P2 × 2，P3 × 7 |
| Info | 2 | P3 × 2 |
| **合计** | **14** | P1 × 2，P2 × 3，P3 × 9 |

其中**代码/配置事实已确认的问题 8 项**（F-01、F-02、F-04、F-06、F-07、F-08、F-09、F-14）；**已确认代码缺陷但实际触发条件或影响程度属潜在风险 / 待验证的 6 项**（F-03、F-05、F-10、F-11、F-12、F-13）。

---

## 4. 详细问题清单

### F-01

- 问题编号：F-01（已确认）
- 问题名称：测试文件检测条件过宽导致项目状态误判
- 风险等级：Medium
- 修复优先级：P1
- 所属模块：静态扫描 / 状态判定
- 涉及文件：`src-tauri/src/core/static_info.rs`、`src-tauri/src/core/rules.rs`
- 代码位置：`static_info.rs:674-676`、`rules.rs:198-205`、`rules.rs:250-265`
- 问题描述：`FileIndex::visit` 对任意文件名执行 `lower.contains("test") || lower.contains("spec")` 即置 `has_tests = true`，而非匹配常见测试命名模式。含 `test`/`spec` 子串的普通文件（`latest.json`、`contest.md`、`aspect.txt`、`prospect.yaml` 等）会被误判为存在测试。
- 触发条件：项目根目录及其子目录中存在名称含 `test` 或 `spec` 的非测试文件，且项目实际无测试目录/文件。
- 影响范围：`rules.rs` 中 `check_tests` 规则失效，`has_pending` 不触发，项目被错误标为「活跃中」而非「该关注」；`compute_score` 少计 15 分，`build_reasons` 不提示「缺少测试」；详情抽屉显示「测试 已检测到」。
- 问题依据：`static_info.rs:674` 明确使用子串匹配；`rules.rs:199` 与 `rules.rs:252` 直接以 `!project.structure.has_tests` 作为判定输入；`DetailDrawer.tsx:412-415` 将该布尔值呈现给用户。
- 修复建议：改为精确匹配测试目录（`TEST_DIRS`）与文件名模式，例如 `test_*.py`、`*_test.go`、`*.test.ts`、`*.spec.ts`、`*.test.tsx`、`tests.*`，避免泛化子串；对 `spec` 采用 `.spec.*` 或 `spec/` 目录判定。

### F-02

- 问题编号：F-02（已确认）
- 问题名称：备注保存跨配置文件与 SQLite 双写非原子，回滚可能覆盖外部配置变更
- 风险等级：Medium
- 修复优先级：P1
- 所属模块：备注持久化 / 配置一致性
- 涉及文件：`src-tauri/src/main.rs`、`src/lib/api.ts`
- 代码位置：`main.rs:299-326`（重点 304、314、316、318 行）、`api.ts:181-184`
- 问题描述：`save_note` 先以 `previous_config = load_config()` 为基底写入 `config.json` 镜像，再写入 SQLite；若 SQLite 失败则以 `previous_config` 回滚配置文件。存在两个缺陷：（1）写 `config.json` 与写 SQLite 之间无统一事务，若回滚本身失败，则 `config.json` 含新备注而 SQLite 不含，双存储长期不一致；（2）回滚使用命令开始时读取的旧配置，若期间 CLI（如 `pulseboard-cli roots add`）或手工修改了 `config.json`，回滚会覆盖这些合法变更。
- 触发条件：写 SQLite 时发生磁盘满、权限不足、WAL 锁等待超时（见 F-10），或外部进程在命令执行窗口内修改 `config.json`。
- 影响范围：用户备注丢失或「仅存在于 `config.json` 镜像」；根目录、忽略规则、刷新间隔、AI 配置可能被旧配置回滚覆盖。代码与前端 `api.ts:183` 已明确承认存在"备注可能未完整保存"的失败路径。
- 问题依据：`main.rs:314` 在 `db.save_note` 之前落盘 `config.json`；`main.rs:318` 用 `save_config(&previous_config)` 全量回滚；`api.ts:183` 对 `回滚配置文件失败` 给出风险提示。
- 修复建议：以 SQLite 为唯一权威存储，`config.json` 不再保存备注镜像（或在读取时按需合成）；若必须双写，应以单事务写入 SQLite 后异步重建镜像，并从回滚时重新读取磁盘最新配置而非使用命令起始快照。

### F-03

- 问题编号：F-03（已确认，潜在风险）
- 问题名称：SQLite 并发写使用 DEFERRED 事务且 `busy_timeout` 仅 5 秒
- 风险等级：Medium
- 修复优先级：P2
- 所属模块：数据库 / 并发控制
- 涉及文件：`src-tauri/src/core/db.rs`、`src-tauri/src/main.rs`
- 代码位置：`db.rs:99-101`、`db.rs:136-173`（重点 142-143 行）、`main.rs:179-211`、`main.rs:299-326`
- 问题描述：`Database::open` 配置 `journal_mode=WAL; synchronous=NORMAL; busy_timeout=5000`，`save_rows` 使用 `unchecked_transaction()`（即 `BEGIN DEFERRED`）。虽然前端以 `scanningRef` 串行化扫描请求，后端 Tauri 命令本身并无互斥：`scan_projects_cmd`（`spawn_blocking` 后台线程）与 `save_note`（主线程命令）可并发打开各自 SQLite 连接并写入。`DELETE FROM projects` 立即获取 RESERVED 锁，若快照写入事务耗时超过 5 秒，另一写者返回 `SQLITE_BUSY`。此外后端未对同一时刻的多个 `scan_projects_cmd` IPC 调用做单飞保护。
- 触发条件：项目数量大或磁盘缓慢时，扫描写快照与保存备注/另一次扫描重叠，且持锁时间 > 5s。
- 影响范围：备注保存失败（触发 F-02 回滚路径）或扫描返回错误；极端情况下重复扫描导致快照"后写覆盖先写"。
- 问题依据：`db.rs:142` 使用 `unchecked_transaction`；`db.rs:100` 固定 5s `busy_timeout`；`main.rs:180` 的扫描在 async runtime 后台线程执行，与主线程同步命令无锁协调。
- 修复建议：写事务改用 `BEGIN IMMEDIATE`（`TransactionBehavior::Immediate`）并按场景提高 `busy_timeout`；在后端为扫描增加单飞互斥（如 `Mutex` 或原子标志），与 `ActiveAnalysis` 的单槽位模式一致。

### F-04

- 问题编号：F-04（已确认）
- 问题名称：端到端回归脚本依赖 `playwright-core` 但未在项目依赖中声明
- 风险等级：Low
- 修复优先级：P2
- 所属模块：测试与部署
- 涉及文件：`tests/drawer-smoke.cjs`、`package.json`、`pnpm-lock.yaml`
- 代码位置：`tests/drawer-smoke.cjs:9`、`package.json:12-24`
- 问题描述：桌面回归脚本首行即 `require('playwright-core')`，但 `package.json` 与 `pnpm-lock.yaml` 均无任何 playwright 相关依赖。在干净环境执行 `pnpm install` 后无法运行该 E2E 回归。
- 触发条件：在无全局 `playwright-core` 的机器上执行 `node tests/drawer-smoke.cjs` 或 CI 回归。
- 影响范围：唯一端到端回归脚本不可用，发布前无法复现流式取消、待办分页、设置同步等 10 组验收场景。
- 问题依据：`tests/drawer-smoke.cjs:9` 与 `package.json`、`pnpm-lock.yaml` 全文检索结果对比。
- 修复建议：将 `playwright-core` 加入 `devDependencies` 并锁定版本，提供 `package.json` 脚本入口（如 `"test:e2e": "node tests/drawer-smoke.cjs"`）及前置构建说明。

### F-05

- 问题编号：F-05（已确认，潜在风险）
- 问题名称：Tauri 安全纵深防御不足：CSP 关闭且未约束可调用命令清单
- 风险等级：Low
- 修复优先级：P2
- 所属模块：安全配置 / Tauri 权限
- 涉及文件：`src-tauri/tauri.conf.json`、`src-tauri/build.rs`、`src-tauri/src/main.rs`
- 代码位置：`tauri.conf.json:32-34`、`build.rs:1-4`、`main.rs:522-539`
- 问题描述：`app.security.csp` 显式设为 `null`（禁用 CSP），仓库无 `src-tauri/capabilities/` 目录，`build.rs` 未通过 `AppManifest::commands` 限定命令范围。依据 Tauri 2 默认行为，`invoke_handler` 注册的 16 个命令对主窗口所有 WebView 内容开放，核心插件权限也未显式最小化。当前生产前端仅加载打包到本地的 `tauri://localhost` 资源，且全项目未使用 `dangerouslySetInnerHTML`/`innerHTML`/`eval`，**未确认存在可利用的 XSS 或远程 IPC 攻击路径**；本项属纵深防御缺口而非已证实漏洞。
- 触发条件：未来若引入远程页面、富文本渲染或 WebView2 内容注入缺陷，则缺少 CSP 与命令白名单两道防线；已声明但未初始化的 `tauri-plugin-shell` / `tauri-plugin-opener` 若后续启用，将扩大权限面。
- 影响范围：一旦 WebView 被攻破，攻击者可直接调用 `reveal_in_explorer`、`open_todo`、`save_note`、`update_config` 等全部本地命令。
- 问题依据：`tauri.conf.json:33` `"csp": null`；`src-tauri/` 下无 capabilities 文件；`main.rs:522-539` 一次性注册全部命令。
- 修复建议：配置严格 CSP（如 `default-src 'self'; script-src 'self'; connect-src 'self' http://127.0.0.1:*` 按需放行本地模型端口）；使用 `AppManifest::commands` 显式授权命令清单，并添加最小 capability（仅 `core:event:default`、`core:app:default` 等实际使用项）。

### F-06

- 问题编号：F-06（已确认）
- 问题名称：后端 `update_config` 未校验刷新间隔，与前端校验及定时器不一致
- 风险等级：Low
- 修复优先级：P3
- 所属模块：API 参数校验 / 前后端规则一致性
- 涉及文件：`src-tauri/src/main.rs`、`src/App.tsx`、`src/settings/RootSettings.tsx`
- 代码位置：`main.rs:214-224`、`App.tsx:178-191`、`RootSettings.tsx:166-175`
- 问题描述：前端 `RootSettings.saveInterval` 限制 `refresh_interval_sec` 为 `0` 或 `10..=86400`，但 `update_config` 命令直接信任反序列化后的 `AppConfig`，未做范围校验；`App.tsx:188` 又使用 `Math.max(10, intervalSec) * 1000` 设置定时器。若通过 IPC 设置 `1..=9` 秒，配置文件与实际刷新周期不一致；设置极大值则无上限保护。
- 触发条件：绕过前端表单直接调用 `update_config`，或手工编辑 `config.json` 后应用启动。
- 影响范围：定时刷新频率与显示/配置不符；非本意的高频扫描增加磁盘与 Git 子进程开销。
- 问题依据：`main.rs:214-224` 仅覆盖 `ai`/`rules`/`notes` 字段，无任何数值范围校验；`App.tsx:188` 存在隐式 `Math.max(10, ...)` 修正。
- 修复建议：在 `update_config` 与 `load_config` 中统一做归一化校验（0 或 10..=86400），并与前端共享同一规则；移除前端静默 `Math.max` 修正，改为校验失败提示。

### F-07

- 问题编号：F-07（已确认）
- 问题名称：Git porcelain v2 解析将重命名文件重复计为未提交文件
- 风险等级：Low
- 修复优先级：P3
- 所属模块：Git 元数据采集 / 业务数据准确性
- 涉及文件：`src-tauri/src/core/git.rs`、`src-tauri/src/core/rules.rs`
- 代码位置：`git.rs:138-142`、`rules.rs:147`、`rules.rs:178-188`
- 问题描述：`parse_status` 将所有非空非头行一律 `dirty_files += 1`。Git `--porcelain=v2` 对重命名/复制输出两行（`1 <XY> ...` 与 `2 <new-path>`），同一文件被计数两次。
- 触发条件：被扫描仓库的工作区存在 git 检测到的重命名或复制（已暂存或已追踪重命名检测命中）。
- 影响范围：「未提交文件」计数偏高；`compute_score` 每项多计 8 分（`rules.rs:147`），状态依据文案如「N 个未提交文件」不准确。
- 问题依据：`git.rs:138-142` 注释称"每一行代表一个脏路径"，未排除 `2 ` 续行；`rules.rs:147` 与 `rules.rs:178-188` 消费该计数。
- 修复建议：对以 `"2 "` 开头的行不计数（仅统计 `1 `、`u ` 等主记录行），并补充重命名场景单元测试。

### F-08

- 问题编号：F-08（已确认）
- 问题名称：`ProjectInfo.error` 字段恒为 `None`，扫描降级缺少项目级故障诊断
- 风险等级：Low
- 修复优先级：P3
- 所属模块：错误处理 / 可观测性
- 涉及文件：`src-tauri/src/core/model.rs`、`src-tauri/src/core/scanner.rs`、`src/dashboard/ProjectCard.tsx`、`src/details/DetailDrawer.tsx`
- 代码位置：`model.rs:75`、`scanner.rs:204`、`ProjectCard.tsx:113-117`、`DetailDrawer.tsx:314-316`
- 问题描述：`ProjectInfo.error` 被定义并在前端渲染「信息不完整」提示，但唯一生产赋值点为 `error: None`；`run_git` 超时、`detect_markers` 读取失败、`read_limited` 超限等均静默降级，不写入该字段，也不记录日志。
- 触发条件：项目目录权限不足、Git 命令 5s 超时、文件读取失败或清单超 1 MiB。
- 影响范围：用户看到空白/默认统计数据但无法判断数据是否完整；前端两处错误提示分支成为死代码。
- 问题依据：全仓库 `error:` 赋值检索仅见 `scanner.rs:204` 与测试/示例中的 `None`；`git.rs:45-66` 失败直接返回 `None`。
- 修复建议：让 `collect_git` / `inspect_static` 返回可降级诊断信息并填充 `ProjectInfo.error`，或移除该字段与死分支；同时引入基础日志输出记录降级原因。

### F-09

- 问题编号：F-09（已确认）
- 问题名称：声明但未初始化的可选 Tauri 插件依赖与缺失统一日志/依赖审计
- 风险等级：Info
- 修复优先级：P3
- 所属模块：依赖管理 / 运维
- 涉及文件：`src-tauri/Cargo.toml`、`src-tauri/src/main.rs`
- 代码位置：`Cargo.toml:20-38`、`main.rs:499-506`
- 问题描述：`gui` feature 引入 `tauri-plugin-shell` 与 `tauri-plugin-opener`，但 `main.rs` 仅初始化 `tauri_plugin_dialog::init()`；两个插件命令未注册。全项目无结构化日志框架，Tauri 命令错误仅在前端被泛化提示；未在仓库内提供依赖漏洞检查脚本或审计记录。注：`Cargo.lock` 显示 `tauri 2.13.1`（含 GHSA-w28w-mhc8-qvjv 通道 IPC 隔离修复）、`rusqlite 0.37.0`、`serde 1.0.230`、`regex 1.13.2`，主要依赖版本较新，但 CVE 状态**待验证**。
- 触发条件：构建打包时带入未使用依赖；线上出现难以定位的本地数据/模型故障时缺少后台日志。
- 影响范围：安装包体积与依赖树冗余；故障排查成本上升。
- 问题依据：`Cargo.toml:35,37` 与 `main.rs:501` 对比；全仓库无日志库依赖。
- 修复建议：移除未使用的 `tauri-plugin-shell`、`tauri-plugin-opener`；接入轻量日志（如 `tracing` + 文件滚动）并将 Tauri 命令错误写入 `cache/logs/`；在 CI 中加入 `cargo audit` 与 `pnpm audit`。

### F-10

- 问题编号：F-10（潜在风险 / 待验证）
- 问题名称：Windows 批处理编辑器启动存在 `cmd.exe` 环境变量展开与引号转义缺陷
- 风险等级：Low
- 修复优先级：P2
- 所属模块：编辑器跳转 / 命令构造
- 涉及文件：`src-tauri/src/main.rs`
- 代码位置：`main.rs:61-71`、`main.rs:90-103`、`main.rs:354-370`
- 问题描述：`spawn_editor` 对 `.cmd`/`.bat` 编辑器走 `cmd.exe /C ""<program>" <args...> <locator>"`。`quote_cmd_arg` 仅对 `" & | < > ^ % ( )` 加引号，并以 `arg.replace('"', "\"\"")` 处理双引号：但 `cmd.exe` 不会将双写引号解释为转义；且 `cmd.exe` 会展开双引号内的 `%VAR%`。Windows 路径允许包含 `%`，因此项目路径或文件名含 `%TEMP%`、`%PATH%` 等文本时，传给编辑器的 `locator` 会被环境变量值替换。
- 触发条件：用户通过 `PULSEBOARD_EDITOR` 指定 `.cmd`/`.bat` 编辑器（或回退到默认 `code.cmd -g`），且项目路径/文件名包含 `%...%`。
- 影响范围：跳转到错误文件或打开失败；理论上若某个环境变量值包含命令分隔符可能影响参数解析，但受限于本地用户可控配置与路径，未确认任意命令执行。
- 问题依据：`main.rs:64` 将 `%` 仅作为加引号触发条件而非转义；`main.rs:93-103` 直接构造 `/C ""...""` 原始命令行。
- 修复建议：避免经 `cmd.exe /C` 拼接原始字符串；改为直接调用目标解释器（如 `cmd.exe /C` 加独立参数数组，或使用 `CreateProcess` + 正确的 Windows 命令行转义），并对 `%` 做 `%%` 转义或拒绝含 `%` 的批处理分支。

### F-11

- 问题编号：F-11（潜在风险 / 待验证）
- 问题名称：增量缓存指纹不含内容哈希，特定覆写场景下可能漏检 TODO 变化
- 风险等级：Low
- 修复优先级：P3
- 所属模块：增量扫描 / 缓存一致性
- 涉及文件：`src-tauri/src/core/static_info.rs`
- 代码位置：`static_info.rs:667-670`、`static_info.rs:767-783`
- 问题描述：指纹由 `file_count`、`total_bytes`、`checksum`（文件名 + 长度 + 高分辨率 mtime 哈希）、`workflows` 组成，不包含文件内容摘要。若外部工具在保留 mtime 与文件大小的前提下覆写文件（如 `cp -p`、归档还原、某些编辑器原子替换保留时间戳），`fingerprint` 不变，`inspect_static` 直接复用旧 `todos`/`structure`，导致看板显示过期待办。
- 触发条件：文件内容变化但文件名、字节长度、修改时间三者同时保持不变。
- 影响范围：待办列表、TODO 数量与状态判定短暂失真，直至一次 `--full` 全量扫描。
- 问题依据：`static_info.rs:669` 仅哈希 `(name, len, mtime)`；`static_info.rs:771-783` 指纹命中直接返回缓存结果。
- 修复建议：这是典型基于 mtime 的性能/准确性权衡；可在设置中提供"强制全量扫描"入口（当前 GUI 的 `refresh` 始终传 `false`，CLI 支持 `--full`），或对超过阈值的可疑文件追加快速内容采样哈希。

### F-12

- 问题编号：F-12（潜在风险 / 待验证）
- 问题名称：提交信息含 ASCII 单元分隔符时 `parse_commits` 丢弃整批提交
- 风险等级：Low
- 修复优先级：P3
- 所属模块：Git 提交解析
- 涉及文件：`src-tauri/src/core/git.rs`
- 代码位置：`git.rs:259-291`（重点 267-281 行）
- 问题描述：`recent_commits` 以 `\x1f`（US）分隔 `%H%x1f%h%x1f%an%x1f%ct%x1f%s`，`parse_commits` 使用 `split('\x1f')` 并要求字段数恰好为 5。若某次提交标题本身包含 `\x1f`，`has_extra` 为真导致整个函数返回空 `Vec`，而非仅跳过该条。
- 触发条件：仓库最近提交的 subject 中含控制字符 `\x1f`；`collect_git` 的 `parse_last_commit` 使用 `splitn(2, '\x1f')` 不受影响。
- 影响范围：详情抽屉「最近提交」显示「未能读取最近提交，请重试」（`DetailDrawer.tsx:229-233`），尽管 Git 仓库正常。
- 问题依据：`git.rs:267` `split('\x1f')` + `git.rs:275-281` `has_extra` 时整体返回空 Vec。
- 修复建议：改用 `splitn(5, '\x1f')` 保留标题中可能存在的分隔符，或选用更不易冲突的分隔策略（如 JSON 输出）。

### F-13

- 问题编号：F-13（潜在风险 / 待验证）
- 问题名称：`PULSEBOARD_CACHE` 运行时覆盖与 `appDirectoriesOverride` 静态配置存在目录分离
- 风险等级：Low
- 修复优先级：P3
- 所属模块：配置管理 / 便携性
- 涉及文件：`src-tauri/tauri.conf.json`、`src-tauri/src/core/paths.rs`、`src-tauri/src/main.rs`
- 代码位置：`tauri.conf.json:14-20`、`paths.rs:9-18`、`main.rs:515-519`
- 问题描述：`paths::cache_dir()` 尊重 `PULSEBOARD_CACHE` 环境变量，且启动时将 WebView 数据目录显式设为 `cache_dir().join("webview")`；但 `tauri.conf.json` 的 `appDirectoriesOverride` 是编译期固定相对路径 `<exe>/cache`（含 `webcache`、`logs`）。设置 `PULSEBOARD_CACHE` 时，应用数据/快照位于覆盖目录，而 Tauri 插件与内部目录仍指向 `<exe>/cache`。按 Tauri 2 规则相对路径相对可执行文件目录解析，常规便携运行与 `paths::cache_dir()` 一致，故仅在显式覆盖环境变量时产生分歧。
- 触发条件：启动前设置 `PULSEBOARD_CACHE` 指向与 `<exe>/cache` 不同的位置。
- 影响范围：Tauri 内部缓存/插件目录与应用数据目录分离，备份 `PULSEBOARD_CACHE` 无法覆盖全部运行时产物；当前未启用文件系统类插件，实际影响有限，具体影响**待验证**。
- 问题依据：`paths.rs:10-14` 优先返回 `PULSEBOARD_CACHE`；`tauri.conf.json:14-20` 无环境变量引用；`main.rs:515-519` 单独设置 WebView 数据目录。
- 修复建议：运行时按 `cache_dir()` 动态构造 `Context` 的 `app_directories_override`（Tauri 支持 `config_mut()`），或移除 `PULSEBOARD_CACHE` 对插件目录的语义差异并在 README 中明确说明。

### F-14

- 问题编号：F-14（已确认）
- 问题名称：数据库缺少业务索引、存在冗余列且无增量迁移机制
- 风险等级：Info
- 修复优先级：P3
- 所属模块：数据库设计
- 涉及文件：`src-tauri/src/core/db.rs`
- 代码位置：`db.rs:24-46`、`db.rs:81-89`、`db.rs:176-200`
- 问题描述：`load_snapshot` 执行 `ORDER BY score DESC`，`projects` 表未在 `score`、`status`、`scanned_at` 上建索引；`name`、`path`、`status`、`score`、`scanned_at` 与 `data_json`/`assessment_json` 冗余存储（前者在读写代码中不被查询条件使用）；`migrate()` 仅处理 `user_version < 1`，无后续版本升级框架。
- 触发条件：项目数量增长至数千级别，或未来需要调整表结构。
- 影响范围：本地个人看板场景下当前性能影响可忽略；未来 schema 演进时缺乏受控迁移路径。
- 问题依据：`db.rs:179` 排序无索引；`db.rs:81-89` 仅有一次 `version < 1` 分支。
- 修复建议：按实际项目规模评估是否需要 `(status, score DESC)` 复合索引；在 `migrate()` 中预留按版本递增的迁移步骤；明确冗余列是否仅作调试用途，避免与 JSON 内容不同步。

---

## 5. 安全审计结果

| 检查项 | 结论 | 依据 |
| --- | --- | --- |
| SQL 注入 | **无风险（已确认）** | `db.rs` 全部 SQL 均为常量语句 + `rusqlite::params!` 参数绑定，无字符串拼接 |
| XSS | **无已确认风险** | 前端全量 React 文本渲染；`src/` 中无 `dangerouslySetInnerHTML`、`innerHTML`、`eval`、`document.write`；原生错误经 `api.ts:167-203` 白名单泛化 |
| CSRF | **不适用 / 无已确认风险** | 无 Cookie、无 HTTP 服务端；仅 127.0.0.1 本地模型 HTTP 客户端，且 `send_request` 路径固定（`/health`、`/v1/chat/completions`） |
| SSRF | **无已确认风险** | `ai.rs:22,406` 硬编码 `LLAMA_HOST=127.0.0.1`，端口来自本机配置；无外部 URL 请求代码 |
| 路径遍历 | **已防护** | `open_todo`（`main.rs:329-350`）拒绝 `:`、绝对路径、`Component::ParentDir`，并以 `canonicalize` + `starts_with(root_canon)` 阻止符号链接逃逸；`scan_cache.json` 污染亦受该校验约束 |
| 命令注入 | **无已确认的高危注入；存在低危参数展开风险** | `run_git` 与 `spawn_editor` 均不经 shell（批处理分支除外）；`PULSEBOARD_EDITOR` 属用户本机配置。批处理分支 `%VAR%` 展开见 F-10 |
| 文件上传/下载 | **不适用** | 无文件传输接口；`read_limited` 仅本地读，限 1 MiB |
| 身份认证 / JWT / Session / 密码存储 | **不适用** | 纯本地单用户应用，无账号、令牌或密码 |
| 硬编码密钥 | **无** | 无 API Key、证书私钥或令牌；`ALIAS="pulseboard"`、`port=9940`、`E:\AIModels` 为非敏感默认配置 |
| 敏感信息泄露 | **已防护（存在残余边界）** | `api.ts:describeError` 阻止原生路径/SQLite/模型响应体进入 UI，测试 `checkPresentation` 亦做断言；`build_prompt` 对网络共享根路径替换为「根目录项目」并限制备注 600 字；但 `ai.rs` 日志写入 `cache/logs/llama-pulseboard.log`（本地磁盘），且后台 Tauri 命令错误字符串不落盘 |
| CORS | **不适用** | 无 HTTP 服务端 |
| 权限 / IDOR | **不适用（单用户本地）** | 无多用户/多租户边界；Tauri 命令默认对主窗口全开，纵深防御缺口见 F-05 |
| 第三方依赖漏洞 | **待验证** | 未执行 `cargo audit` / `pnpm audit`；`Cargo.lock` 关键依赖版本较新（`tauri 2.13.1`、`rusqlite 0.37.0`、`regex 1.13.2`） |

---

## 6. 业务逻辑审计结果

关键流程核验：

1. **项目发现与状态判定**：`discover_filtered` 先按路径深度排序保证外层项目优先、去重并跳过噪声目录；`assess_owned` 按 `(status.rank, Reverse(score), name)` 排序。整体一致，但测试文件检测误判（F-01）会污染状态输入。
2. **增量扫描与缓存**：`FileIndex::collect`  breadth-first 分层并行、预留 `Position` 维持遍历顺序；`MAX_TODOS=300` 上限与前端 `MAX_PROJECT_TODOS=300` 一致；`build_dashboard` 截断预览至 30 条而 SQLite 保存完整列表，`load_todos` 以 `fingerprint` + `todos.len()==todo_count` 防止混用新旧快照，设计严谨。残余风险为 mtime/长度同不变的覆写漏检（F-11）。
3. **备注与配置同步**：以 SQLite 为权威、`config.json` 为镜像，扫描期间保存配置由 `savedVersionRef` 防止旧扫描覆盖，设计意图明确；但 F-02 的双写回滚与 F-10 的并发写超时会破坏该不变量。
4. **待办跳转**：`project_id + fingerprint` 双重校验 + 路径规范化校验完整，无越权或逃逸路径；Git 重命名计数偏差（F-07）与提交分隔符边界（F-12）为局部数据准确性问题。
5. **AI 洞察**：`ActiveAnalysis` 以 `Channel.id` 绑定取消目标，避免旧抽屉取消误伤新请求（含单元测试）；`MODEL_BUSY` 单槽位与 `STOP_GENERATION` 代际检查防止重复请求和过期启动；流式 SSE 解码独立于 TCP 分块边界并有 2 MiB 响应上限、3000 字符摘要上限。未见核心状态流转错误。
6. **幂等性**：`save_note` 清空备注走 `DELETE`，重复调用幂等；`update_config` / `update_rules` 为幂等覆盖；`scan_projects_cmd` 前端以 `scanningRef` 防重，后端无单飞保护（F-03）。

---

## 7. 数据库与性能审计结果

- **表结构与索引**：3 张表（`projects`、`notes`、`meta`），与实际 SQLite 文件一致；主键为 `TEXT PRIMARY KEY`，无业务二级索引（F-14）。全部查询参数化，无慢 SQL 或 N+1 查询；`load_snapshot` 单次读取全表并排序，`load_todos` 按主键单行读取。
- **事务与持久化**：WAL + `synchronous=NORMAL` + `busy_timeout=5000`；`save_rows` 以单事务 `DELETE` + 批量 `INSERT` 原子替换快照且保留 `notes`；`write_atomic` 使用同卷 `NamedTempFile::persist` 保证配置文件替换原子性。风险为 DEFERRED 事务并发写冲突（F-03）与备注双写非原子（F-02）。
- **并发与资源释放**：Rayon 并行采集 + 进度回调互斥与 40ms 节流；`run_git` 独立线程排空 stdout 并 5s 超时 `kill` + `wait`，无管道死锁；`AnalysisControl` 通过 `shutdown` + `AnalysisReader` 200ms 轮询取消连接；`release_when_idle` 通过 `Condvar` 在 5 分钟空闲后回收托管模型子进程。未发现明显资源/内存泄漏。
- **性能瓶颈**：单项目扫描为 BFS 分层遍历 + 字节级 TODO 预筛选 + 清单单次解析 + 64 文件批次并行读取，且缓存命中不打开源文件；主要开销为大规模目录树的 `Position: Vec<usize>` 内存与全量 `FileIndex` 构建，个人本地规模下可接受。未执行性能基准测试，实际耗时**待验证**。
- **备份与恢复**：README 明确要求退出应用后复制整个 `cache/` 目录；无自动备份、校验或恢复机制，符合本地单用户工具定位。

---

## 8. 最优先修复的问题

1. **F-01（Medium / P1）**：修复测试文件误判，避免核心状态分类错误；改动小、收益直接。
2. **F-02（Medium / P1）**：消除备注双写与回滚覆盖外部配置的一致性风险，统一以 SQLite 为权威。
3. **F-03（Medium / P2）**：扫描写事务改 `BEGIN IMMEDIATE` 并在后端增加扫描单飞互斥，降低并发写失败概率。
4. **F-04（Low / P2）**：补齐 `playwright-core` 依赖，恢复干净环境下的端到端回归能力。
5. **F-05（Low / P2）**：补充 CSP 与命令清单限制，提升 WebView 边界纵深防御。
6. **F-10（Low / P2）**：修复 Windows 批处理编辑器路径中 `%VAR%` 展开与引号处理问题。

---

## 9. 最终审计结论

**项目整体质量**：较高。Rust 核心与前端分层清晰，无循环依赖或明显废弃模块；对路径遍历、资源上限、Git 只读性、流式取消、错误文本泛化、原子文件替换和增量缓存一致性均有系统性设计，并配套了较完整的 Rust 单元测试与桌面回归脚本。未发现 Critical 或 High 级别问题。

**逐项结论**：

- 是否存在严重问题：**否**（0 Critical、0 High；3 项 Medium 均为局部业务准确性/数据一致性/并发韧性问题）。
- 是否存在安全漏洞：**未发现已确认的可利用安全漏洞**。SQL 注入、XSS、SSRF、路径遍历、硬编码密钥等主要项均已防护或验证不适用；仅存在 CSP 关闭与命令未白名单化的纵深防御缺口（F-05）及批处理参数展开隐患（F-10）。
- 是否存在数据一致性风险：**存在，中等**。备注在 `config.json` 与 SQLite 之间非原子双写及回滚覆盖风险（F-02），叠加 SQLite 并发写 5s 超时（F-03）；此外增量缓存存在低概率覆写漏检（F-11）。
- 是否存在核心业务缺陷：**存在，局部**。测试文件检测过宽导致状态误判（F-01）、Git 重命名计重（F-07）；AI 洞察、待办分页与编辑跳转、规则重算等主流程未见阻断性缺陷。
- 是否具备上线条件：**有条件具备**。作为本地单用户桌面工具，当前代码已达到可交付水平；上线（发布 MSI）前建议至少完成下列必须项，其余可按 P3 后续迭代。

**上线前必须修复（P0/P1）**：

- 无 P0 项。
- **P1**：F-01（测试文件误判）、F-02（备注双写一致性）。
- 强烈建议同批完成 **P2**：F-03（并发写事务与扫描单飞）、F-04（E2E 依赖补齐，以保证发布回归可执行）、F-05（CSP/命令白名单）、F-10（批处理路径展开）。

**遗留验证项**：受只读限制，未执行构建、单元测试、E2E 回归与依赖 CVE 扫描；正式发布前应在具备构建环境的机器上补齐上述验证，并核验 `tests/drawer-smoke.cjs` 与 MSI 安装包行为。

---

## 10. 修复复核结论（2026-12-29）

本轮以原报告第 4 节的 F-01～F-14 为清单，逐项核对当前代码与实测结果：

- **F-01、F-02、F-03、F-04、F-05、F-06、F-08、F-09、F-10、F-11、F-12、F-13、F-14 已全部修复并通过验证**。F-07 经真实 Git 2.56.1 porcelain v2 输出核验不构成缺陷，保留原计数逻辑并补充记录类型过滤与单元测试。
- 备注改为 SQLite 唯一权威；配置写入引入文件锁与变更检测；扫描引入单飞锁和 `BEGIN IMMEDIATE` 事务；SQLite 迁移框架升级至 schema v2 并建立评分索引；安装到 `Program Files` 时运行时动态将数据目录指向 `%LOCALAPPDATA%/Pulseboard/cache`。
- Tauri 主窗口启用严格 CSP、最小 capability 与 16 命令白名单；移除未使用的 shell/opener 插件；事件日志仅记录固定事件标识。
- 验证结果：Rust 默认构建 66 项核心测试 + 1 项跨进程目录测试、GUI 构建 81 项核心 + 11 项桌面入口 + 1 项目录测试全部通过；Clippy `-D warnings`、`cargo fmt --check`、`git diff --check`、`pnpm build` 通过；`pnpm audit` 无漏洞，`cargo audit --deny warnings` 在当日 RustSec 数据库 `4884095` 下无告警（本轮 Cargo.lock 未再变动，当前环境未安装 `cargo-audit` 可执行文件，沿用上轮结果）。
- MSI 复核：`Pulseboard_0.1.0_x64_en-US.msi`（7,155,712 字节，15:02 生成）内嵌 EXE 与当前 `src-tauri/target/release/pulseboard.exe` 除 3 字节 Tauri 打包类型标记外逐字节一致，CLI 完全一致，WiX 包含 WebView2 版本检测与引导。
- 桌面回归：本机 WebView2 Runtime 159 静默忽略环境变量传入的 `--remote-debugging-port`，因此新增默认关闭的 `e2e` Cargo 特性，仅在专用测试二进制中转发浏览器参数；正式 MSI 不含该特性。`pnpm build:e2e` + `pnpm test:e2e` 共 17 组场景全部通过。
- **最终结论**：原报告所列问题均已闭合，无 Critical/High 遗留项，具备交付条件。剩余约束为 WebView2 运行时依赖与 MSI 未做代码签名（符合原报告第 2 节未检查范围）。
