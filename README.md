# Pulseboard

本地优先的个人项目仪表盘（Windows 11 / Tauri 2 + Rust + SQLite + React/TS）。零手工录入，所有信息从项目目录自动采集；对被管理的项目目录严格只读。

## 目录结构

```
E:\Anoryn\Pulseboard\
├── cache\                      # 全部持久化数据（随程序拷走即迁移）
│   ├── config.json             # 根目录、忽略列表、刷新间隔、备注
│   ├── rules.json              # 可读的状态判定阈值（含中文 _说明）
│   ├── pulseboard.sqlite       # 项目快照、状态评分与备注
│   ├── scan_cache.json         # 增量扫描指纹与上次采集快照
│   ├── webview\                # WebView2 用户数据（EBWebView）
│   └── webcache\ / logs\       # 应用缓存与日志
├── src\                        # React/TypeScript 前端
│   ├── lib\                    # Tauri 命令封装、格式化、状态映射、图标
│   ├── components\             # 侧栏、仪表盘、卡片/列表、详情抽屉、设置、本地 AI 设置、进度
│   └── styles.css              # 设计令牌与响应式样式
├── src-tauri\
│   ├── Cargo.toml              # default = 核心 + CLI；gui feature = Tauri 应用
│   ├── tauri.conf.json         # appDirectoriesOverride 便携目录
│   ├── icons\                  # 应用图标
│   ├── build.rs
│   └── src\
│       ├── lib.rs / main.rs    # 核心库导出 / Tauri 命令与窗口初始化
│       ├── bin\pulseboard-cli.rs
│       └── core\
│           ├── ai.rs           # 按需 llama.cpp 本地推理（127.0.0.1，自动发现/拉起/回收）
│           ├── model.rs        # 共享数据结构与配置
│           ├── paths.rs        # 便携 cache 目录解析、C 盘警告
│           ├── discovery.rs    # 项目根识别、噪声跳过、嵌套去重、忽略
│           ├── git.rs          # 只读 git 采集
│           ├── static_info.rs  # TODO/FIXME/HACK、结构、依赖、mtime
│           ├── scanner.rs      # rayon 并行编排 + 增量缓存 + 进度事件
│           ├── rules.rs        # 状态评分、中文理由、rules.json 读写
│           └── db.rs           # SQLite 迁移、快照与备注持久化
├── package.json / vite.config.ts / tsconfig.json / index.html
└── README.md
```

## 便携式存储约定

- 开发时：`cache\` 位于源码根目录（如 `E:\Anoryn\Pulseboard\cache`）；打包后：位于 exe 同目录。当前项目固定位于 `E:\Anoryn\Pulseboard`，不再使用 D 盘旧路径。
- 不使用 `%APPDATA%`、用户目录或系统临时目录；检测到位于 C 盘时输出明显迁移警告。
- Tauri 应用目录通过 `appDirectoriesOverride` 指向 `./cache`，窗口创建时显式指定 `cache\webview` 作为 WebView2 用户数据目录；数据库、配置、日志均在同一目录。
- 数据目录可通过 `PULSEBOARD_CACHE` 环境变量覆盖（仅用于测试/迁移）。

## M1 使用与验证（扫描器 CLI）

```bash
cd E:\Anoryn\Pulseboard\src-tauri
cargo test --lib                 # 扫描器单元测试
cargo run --bin pulseboard-cli -- roots add "D:\你的项目根目录"
cargo run --bin pulseboard-cli -- scan --incremental --pretty
cargo run --bin pulseboard-cli -- ignore add-name "sandbox"
cargo run --bin pulseboard-cli -- config
```

`scan` 向 stdout 输出完整 JSON（含 `duration_ms`、`reused_count`、`warnings`），向 stderr 输出警告。`--full` 强制全量，`--root` 可临时指定根目录，`--save-roots` 可同时写入配置。

基准（24 个含 .git/README/package.json/TODO 的 fixture 仓库，位于 D 盘）：冷扫描 720ms，增量刷新 690ms，均满足 15s / 2s 目标。

## M2 使用与验证（桌面仪表盘）

```bash
cd E:\Anoryn\Pulseboard
pnpm install --config.strict-dep-builds=false
pnpm build                                      # tsc + vite 构建前端
cd src-tauri
cargo test --features gui --lib                 # 30 项单测（含规则引擎与 SQLite）
cargo clippy --features gui --all-targets -- -D warnings
cargo build --features gui --bin pulseboard     # 生成桌面应用
cargo tauri dev --features gui                  # 开发模式运行（前端热更新）
```

启动后：
1. 在「根目录与忽略」添加 1~N 个项目根目录，保存后自动触发增量扫描，顶部显示扫描进度。
2. 首页默认「该关注」排前，支持搜索、状态筛选、排序、卡片/列表切换；点击路径可在资源管理器中定位。
3. 阈值可直接编辑 `cache\rules.json`（含中文 `_说明`），或在「规则设置」页面修改；保存后立即重新评估状态。
4. 定时刷新按 `config.json` 的 `refresh_interval_sec`（默认 300 秒）执行；右上角可手动「刷新」。
5. 重启应用后，SQLite 快照、详情页备注、忽略列表与根目录配置均保留。

## M3 使用与验证（详情抽屉深度信息）

```bash
cd E:\Anoryn\Pulseboard
pnpm build
cd src-tauri
cargo test --features gui --lib                 # 32 项单测
cargo clippy --features gui --all-targets -- -D warnings
```

点击任意项目打开详情抽屉后：

1. **我的备注**：文本框支持 Ctrl+Enter 保存，写入 `cache\pulseboard.sqlite` 的 `notes` 表并同步 `config.json`；清空后保存即删除备注，切换项目自动同步草稿。
2. **TODO / FIXME**：列出最多 30 条待办（超出显示剩余数量），点击条目调用 `open_todo` 在编辑器中定位到 `文件:行号`；默认尝试 VS Code（`code -g`），可通过 `PULSEBOARD_EDITOR` 指定编辑器，找不到时回退到资源管理器选中文件。
3. **最近提交**：只读采集最近 12 条提交（hash、标题、作者、时间），`git log` 调用沿用 5 秒超时与只读安全约束；非 Git 仓库或无提交显示空态。

安全边界：`open_todo` 拒绝绝对路径、`..` 与越界路径，仅允许打开项目目录内已存在的相对文件；`update_config` 始终以 SQLite 中的备注为准，避免旧配置覆盖备注。

## M4 构建、打包与验收

```bash
cd E:\Anoryn\Pulseboard
pnpm build                                     # 前端类型检查与构建
pnpm tauri build                               # 生成 MSI 安装包
cd src-tauri
cargo test --features gui --lib                # 32 项核心单测
cargo test --features gui --bins               # 1 项命令解析单测
cargo clippy --features gui --all-targets -- -D warnings
```

- `tauri.conf.json` 的 `build.features = ["gui"]` 确保打包选择 GUI 主程序（`pulseboard.exe`）而非 CLI；`bundle.icon` 指向多尺寸 `icons/icon.ico` 与 `icons/icon.png`。
- 产物：`src-tauri\target\release\bundle\msi\Pulseboard_0.1.0_x64_en-US.msi`（约 6.25 MiB，含 GUI 主程序与产品图标）。
- CLI 端到端验收（3 个 fixture 仓库，独立 `PULSEBOARD_CACHE`）：首次增量扫描 3 项目 / 6 TODO / 215ms，二次增量复用 3 项缓存 / 204ms，全量扫描 199ms，加入忽略规则后 2 项目 / 5 TODO / 156ms，全程无警告。
- 便携目录约定：打包后 `cache\` 位于 exe 同目录。若安装到 `Program Files` 导致普通用户不可写，请将程序整体复制到可写目录后运行，或通过 `PULSEBOARD_CACHE` 指定数据目录。
- 编辑器定位：`PULSEBOARD_EDITOR` 支持带引号路径与参数，Windows 下 `.cmd/.bat` 启动器经 `cmd /C` 调用；备注以 SQLite 为权威存储，`config.json` 为同步镜像。

## M5 性能优化与按需本地 AI

### 性能优化（基准：E:\Anoryn 下 9 个真实项目）

- 后端：`static_info.rs` 采用字节级 TODO 预筛选（绝大多数文件不再分配 UTF-8 字符串或跑正则）、扩展名 `match` 查表、manifest 单次解析复用、移除重复 README 目录枚举；`discovery.rs` 消除忽略规则启用时的逐目录 `canonicalize`；`scanner.rs` 缓存内容一致跳过写入并原子 rename、进度事件 40ms 节流；`main.rs` 复用 SQLite 连接并避免扫描后二次评估。
- 前端：`ProjectCard`/`ProjectList` 使用 `React.memo`、预计算小写搜索索引、设置/规则/详情/AI 页面懒加载与 React vendor 分包；首屏 JS 从 278.7 kB 降至 255.5 kB（-8.3%）。
- 实测（CLI debug，`PULSEBOARD_CACHE=cache/bench`）：全量 4208ms → 3547ms（约 -16%，多次均值约 -22%）；增量 1400~1455ms → 1308~1333ms（约 -7%）。增量剩余耗时主要在 159k 文件的目录枚举与 git 子进程。

### 按需本地 AI（llama.cpp）

- 默认 `enabled=false`、不随启动拉起任何模型；仅在「本地 AI」页点击「启动模型」或详情抽屉点击「AI 洞察」时按需调用 `llama-server.exe`。
- 模型根目录默认 `E:\AIModels`（不复制、不打包 GGUF，保持便携 cache 轻量）；支持 `PULSEBOARD_LLAMA_EXE` / `PULSEBOARD_LLAMA_BIN`、配置页指定可执行文件、自动扫描两层 `.gguf`（排除 mmproj 与 bge 嵌入/重排模型）、默认端口 9940、上下文 4096、`-ngl 99`。
- 服务仅绑定 `127.0.0.1`；端口已监听则复用外部服务，仅回收由 Pulseboard 自启的子进程（窗口销毁时清理）；日志写入 `cache\logs\llama-pulseboard.log`；分析请求 POST `/v1/chat/completions`，基于项目状态、Git 指标、最多 12 条 TODO、技术栈与备注生成中文洞察。
- 配置保存在 `cache\config.json` 的 `ai` 字段；旧配置文件无该字段时自动回退默认值。

### 当前前置条件（尚未具备）

1. 需在「本地 AI」设置中指定本机 `llama-server.exe` 路径（或设置 `PULSEBOARD_LLAMA_EXE`）；本机 PATH 中目前未检出该可执行文件。
2. 需在 `E:\AIModels` 中选定用于对话的 GGUF 模型（现有 `Gemma-4-12B` / `Inkling-2-Mini` 等为 7~8.7 GB，需相应显存或内存；`bge-m3` 与 `bge-reranker-v2-m3` 为嵌入/重排模型，不会被自动选为对话模型）。
3. 尚未实现流式输出、请求取消、批量项目洞察、嵌入检索（RAG）与离线模型下载管理。

## 状态规则（M2）

- 最后活动时间 = `max(文件最大 mtime, 最近 commit 时间)`。
- 未决项：脏文件 > 0、TODO/FIXME/HACK ≥ `todo_threshold`、启用检查时缺 README 或测试。
- 「该关注」：存在未决项，或闲置 ≥ `attention_stale_days` 且仍有 TODO / stash。
- 「已搁置」：无未决项且闲置 ≥ `stale_days`；其余为「活跃中」。
- 评分用于同状态内排序，并给出最多 3 条中文理由。

## 已记录的合理默认（歧义项）

1. 项目根特征：`.git`、README 各变体、`package.json`、`pyproject.toml`、`Cargo.toml`、`go.mod`、`pom.xml`、`build.gradle(.kts)`、`CMakeLists.txt`、`Makefile`、`requirements.txt`、`setup.py`、`composer.json`、`Gemfile`、`*.csproj`、`*.sln`、`mix.exs`、`pubspec.yaml`、`deno.json`、`Pipfile`、`flake.nix`、`build.zig`；命中任一即识别。
2. 嵌套项目仅保留最外层（monorepo 视为一个项目），不递归进入 `node_modules`/`.git`/`vendor`/`dist`/`target` 等噪声及隐藏目录。
3. 脏文件数 = `git status --porcelain=v2 -uall` 的非分支行数（含未跟踪文件）；所有 git 调用带 `--no-optional-locks`、`GIT_OPTIONAL_LOCKS=0` 与 `GIT_CEILING_DIRECTORIES`（不向上穿越父仓库），不写 `.git/index`。
4. TODO/FIXME/HACK 仅扫描常见代码/文本扩展名，单文件上限 512KB，单项目最多 300 条；依赖清单只读解析 5 类常见 manifest，不运行包管理器。
5. 增量指纹 = 规范化路径 + 特征 + git 状态/HEAD + 文件数/总字节/最大 mtime；指纹未变则复用 TODO 与结构缓存，git 信息仍实时刷新。
