# Pulseboard

本地优先的个人项目仪表盘（Windows 11 / Tauri 2 + Rust + SQLite + React/TS）。只读扫描项目目录，汇总 Git 状态、待办标记、技术栈和最近活动。扫描和评分无需启动任何模型。

## 快速开始

1. 在可写目录运行 `pulseboard.exe`。首次启动点击「选择项目目录」，或选择「手动输入路径」。已有项目时可在「根目录与忽略」继续添加。
2. 点击总览中的状态数字筛选项目，再点一次取消。按 `Ctrl+K` 搜索名称、路径、语言或技术栈，按 `Esc` 清空搜索。大列表每次显示 60 个项目，筛选和排序覆盖所有结果。
3. 点击卡片或列表行查看详情。项目位置默认简写，点击「查看完整路径」展开，或点击「在资源管理器中定位」打开目录。按 `Ctrl+Enter` 保存备注，清空后保存可删除备注。在「待办标记」中搜索内容或文件路径，按类型筛选，点击结果跳到编辑器对应行。在待办搜索框按 `Esc` 先清空搜索，再按一次关闭详情。
4. 需要中文摘要时，按下文的「本地 AI」说明启用。本地模型默认关闭，安装包不包含模型。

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
- 应用持久化数据集中在便携目录，配置、规则和增量缓存均在同目录写完后原子替换。检测到数据目录位于 C 盘时会提示迁移。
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
cargo test --features gui --lib                 # 核心单测（含规则引擎与 SQLite）
cargo clippy --features gui --all-targets -- -D warnings
cargo build --features gui --bin pulseboard     # 生成桌面应用
cargo tauri dev --features gui                  # 开发模式运行（前端热更新）
```

启动后：
1. 在「根目录与忽略」添加 1~N 个项目根目录，保存后自动触发增量扫描，顶部显示扫描进度。
2. 首页默认「该关注」排前，支持搜索、状态筛选、排序、卡片/列表切换；点击路径可在资源管理器中定位。
3. 在「规则设置」保存后，应用会按已有快照重新评估状态和排序。直接编辑 `cache\rules.json` 后可点击「刷新」应用改动。「待办提醒数量」可设为 1 到 300。旧值超过采集上限时会显示提醒，保存其他规则仍会保留该值。
4. 在「根目录与忽略」展开「定时刷新间隔」，可设为 10 到 86400 秒（默认 300 秒），或设为 0 关闭。开启后可在总览临时暂停。手动「刷新」始终可用。
5. 重启应用后，SQLite 快照、详情页备注、忽略列表与根目录配置均保留。

## M3 使用与验证（详情抽屉深度信息）

```bash
cd E:\Anoryn\Pulseboard
pnpm build
cd src-tauri
cargo test --features gui --lib                 # 核心单测
cargo clippy --features gui --all-targets -- -D warnings
```

点击任意项目打开详情抽屉后：

1. **我的备注**：文本框支持 Ctrl+Enter 保存，写入 `cache\pulseboard.sqlite` 的 `notes` 表并同步 `config.json`；清空后保存即删除备注，切换项目自动同步草稿。
2. **待办标记**支持 TODO、FIXME、HACK 三类筛选。输入内容、路径或 `src/main.rs:42` 即可搜索已采集的全部记录，支持 Windows 路径分隔符。每次显示 30 条，点击「加载更多」继续查看。点击条目调用 `open_todo` 在编辑器中定位到 `文件:行号`。默认尝试 VS Code（`code -g`），可通过 `PULSEBOARD_EDITOR` 指定编辑器，找不到时回退到资源管理器选中文件。
3. **最近提交**：只读采集最近 12 条提交（hash、标题、作者、时间），`git log` 调用沿用 5 秒超时与只读安全约束；非 Git 仓库或无提交显示空态。

安全边界：`open_todo` 拒绝绝对路径、`..` 与越界路径，仅允许打开项目目录内已存在的相对文件；`update_config` 始终以 SQLite 中的备注为准，避免旧配置覆盖备注。

## M4 构建、打包与验收

```bash
cd E:\Anoryn\Pulseboard
pnpm.cmd run build                             # 前端类型检查与构建
pnpm.cmd tauri build --bundles msi             # 在 Windows PowerShell 生成 MSI 安装包
cd src-tauri
cargo test --features gui --lib                # 核心单测
cargo test --features gui --bins               # 命令解析单测
cargo clippy --features gui --all-targets -- -D warnings
```

- `tauri.conf.json` 的 `build.features = ["gui"]` 确保打包选择 GUI 主程序（`pulseboard.exe`）而非 CLI；`bundle.icon` 指向多尺寸 `icons/icon.ico` 与 `icons/icon.png`。
- 产物：`src-tauri\target\release\bundle\msi\Pulseboard_0.1.0_x64_en-US.msi`（约 6.6 MiB，含桌面程序、命令行工具与产品图标）。
- CLI 端到端验收（3 个 fixture 仓库，独立 `PULSEBOARD_CACHE`）：首次增量扫描 3 项目 / 6 TODO / 215ms，二次增量复用 3 项缓存 / 204ms，全量扫描 199ms，加入忽略规则后 2 项目 / 5 TODO / 156ms，全程无警告。
- 便携目录约定：打包后 `cache\` 位于 exe 同目录。若安装到 `Program Files` 导致普通用户不可写，请将程序整体复制到可写目录后运行，或通过 `PULSEBOARD_CACHE` 指定数据目录。
- 编辑器定位：`PULSEBOARD_EDITOR` 支持带引号路径与参数，Windows 下 `.cmd/.bat` 启动器经 `cmd /C` 调用；备注以 SQLite 为权威存储，`config.json` 为同步镜像。

## 扫描、缓存与界面性能

- 项目发现和静态采集共用忽略规则。可按目录名、文件名或绝对路径排除项目及内部文件。排除内容不会参与待办、语言、依赖或测试统计。Git 未提交数仍是整个仓库的状态。缺失的根目录会在界面和 CLI 的 `warnings` 中提示。
- 元数据只遍历一次，目录层级并行处理。Git 信息与文件统计同时采集，提交或暂存变化无需重新读取未改动的源码。按遍历顺序分批查找待办，每个项目最多采集 300 条。总览只传前 30 条。打开详情后，超过 30 条的项目会从 SQLite 补齐同一份快照，搜索和筛选无需重新扫描。若快照已更新或不完整，界面提示预览范围并可重试。
- 增量指纹包含目录、文件名、大小、高精度修改时间及工作流目录状态。旧版指纹会在第一次扫描时自动更新。缓存命中时仍刷新 Git 状态，项目数据不变时跳过扫描缓存重写。若外部工具同时保留文件名、长度及修改时间，建议运行 CLI 的 `scan --full`。
- 后台进度通知按约 40 毫秒节流。保存根目录或规则时若扫描尚未完成，会合并为下一次刷新。只改刷新间隔不会触发全盘重扫。设置页和详情按需加载。切换页面时保留设置草稿，退出应用前需保存。

### 本机对照结果（2026-12-28）

用同一台机器、同一批 10 个项目（126,835 个文件）交替运行原基准程序和本次 release CLI，各 5 轮。每轮先全量、再增量，各用独立缓存。下表为 `duration_ms` 中位数，不含进程启动和打印 JSON 的时间。文件系统缓存和机器负载会影响结果。

| 扫描模式 | 原基准 | 本次 | 耗时下降 |
| --- | ---: | ---: | ---: |
| 全量 | 3,703 ms | 512 ms | 86.2% |
| 增量 | 1,645 ms | 473 ms | 71.2% |

增量每轮复用 10 个项目。末轮按项目 ID 比对，除 `scanned_at`、`cached`、`fingerprint` 外，所有项目字段一致。可在 PowerShell 中用独立目录复测当前版本，替换示例项目路径即可。

```powershell
$env:PULSEBOARD_CACHE = Join-Path $PWD 'src-tauri\target\bench'
$cli = '.\src-tauri\target\release\pulseboard-cli.exe'
foreach ($mode in '--full', '--incremental') {
    & $cli scan --root 'E:\Projects' $mode | ConvertFrom-Json |
        Select-Object duration_ms, reused_count, root_count, warnings
}
```

## 本地 AI（llama.cpp）

1. 准备支持对话的 GGUF 和 `llama.exe` 或 `llama-server.exe`。程序会查找环境变量 `PULSEBOARD_LLAMA_EXE` / `PULSEBOARD_LLAMA_BIN`、配置中的路径、程序目录、PATH 和 WindowsApps。统一版使用 `llama serve`，独立服务器直接传参。
2. 在「本地 AI」打开「启用本地 AI」，展开「程序和模型目录」确认路径，点击「保存配置」。默认扫描 `E:\AIModels` 及下两层，按文件名排除常见视觉投影、嵌入及重排文件。更换目录后先保存，再使用自动选择或手动指定模型。若已连接本机服务，模型由该服务提供。
3. 在详情中点击「AI 洞察」即可按需加载。也可在设置中点击「启动模型」。查看状态不会启动模型。托管进程空闲 5 分钟、配置改变、关闭功能或退出应用时自动停止。关闭开关并保存会保留上次保存的模型参数，隐藏详情中的「AI 洞察」。仅 Pulseboard 启动的进程可在应用中停止。
4. 默认参数为 `127.0.0.1:9940`、上下文 4096、GPU 卸载 99 层、单并发。显存不足时可以降低卸载层数，设为 0 使用 CPU。启动超时为 75 秒，日志在 `cache\logs\llama-pulseboard.log`。

若该端口已有外部服务，程序会检查 `/health` 是否返回正常状态，并通过 `/v1/chat/completions` 请求分析。请只使用可信的本机服务。分析会发送项目名称、状态及依据、Git 指标与最近提交摘要、技术栈、最多 12 条待办示例和已保存备注的前 600 个字符。外部服务的模型和数据处理方式由该服务控制。

「AI 洞察」会请求流式输出。支持 SSE 的服务可逐段显示中文结果。服务若忽略流式参数并直接返回完整 JSON，界面会在响应完成后显示摘要。点击「停止生成」保留并标明未完成的文字，点击「重新生成」可再次分析。关闭详情也会取消当前请求。取消只会断开这次分析，不会停止外部服务。外部服务是否立即停止计算取决于其实现。若服务意外中断，界面会提示重新生成。当前支持单项目分析，未提供批量分析或模型下载管理。

桌面回归使用独立的 WebView2 配置、SQLite 数据库和本机模拟服务，不需要下载模型。具体步骤见[项目详情测试方案](测试/项目详情-测试方案.md)。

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
5. 增量扫描按文件元数据校验静态缓存。Git 指标单独实时采集，项目路径决定持久化 ID。
