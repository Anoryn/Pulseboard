# Pulseboard

本地优先的个人项目仪表盘（Windows 11 / Tauri 2 + Rust + SQLite + React/TS）。零手工录入，所有信息从项目目录自动采集；对被管理的项目目录严格只读。

## 目录结构

```
D:\Pulseboard\
├── cache\                      # 全部持久化数据（随程序拷走即迁移）
│   ├── config.json             # 根目录、忽略列表、阈值、备注（M2/M3）
│   ├── scan_cache.json         # 增量扫描指纹与上次采集快照
│   └── (db.sqlite / logs / WebView 用户数据，M2/M3)
├── src\                        # React/TypeScript 前端（M2 起）
├── src-tauri\
│   ├── Cargo.toml              # default = 核心 + CLI；gui feature = Tauri 应用
│   ├── tauri.conf.json
│   ├── build.rs
│   └── src\
│       ├── lib.rs / main.rs
│       ├── bin\pulseboard-cli.rs
│       └── core\
│           ├── model.rs        # 共享数据结构与配置
│           ├── paths.rs        # 便携 cache 目录解析、C 盘警告
│           ├── discovery.rs    # 项目根识别、噪声跳过、嵌套去重、忽略
│           ├── git.rs          # 只读 git 采集
│           ├── static_info.rs  # TODO/FIXME/HACK、结构、依赖、mtime
│           └── scanner.rs      # 并行编排 + 增量指纹缓存
├── package.json / vite.config.ts / tsconfig.json / index.html
└── README.md
```

## 便携式存储约定

- 开发时：`cache\` 位于源码根目录（如 `D:\Pulseboard\cache`）；打包后：位于 exe 同目录。
- 不使用 `%APPDATA%`、用户目录或系统临时目录；检测到位于 C 盘时输出明显迁移警告。
- 数据目录可通过 `PULSEBOARD_CACHE` 环境变量覆盖（仅用于测试/迁移）。

## M1 使用与验证

```bash
cd D:\Pulseboard\src-tauri
cargo test --lib                 # 16 项扫描器单测
cargo run --bin pulseboard-cli -- roots add "D:\你的项目根目录"
cargo run --bin pulseboard-cli -- scan --incremental --pretty
cargo run --bin pulseboard-cli -- ignore add-name "sandbox"
cargo run --bin pulseboard-cli -- config
```

`scan` 向 stdout 输出完整 JSON（含 `duration_ms`、`reused_count`、`warnings`），向 stderr 输出警告。`--full` 强制全量，`--root` 可临时指定根目录，`--save-roots` 可同时写入配置。

基准（24 个含 .git/README/package.json/TODO 的 fixture 仓库，位于 D 盘）：冷扫描 720ms，增量刷新 690ms，均满足 15s / 2s 目标。

## 已记录的合理默认（歧义项）

1. 项目根特征：`.git`、README 各变体、`package.json`、`pyproject.toml`、`Cargo.toml`、`go.mod`、`pom.xml`、`build.gradle(.kts)`、`CMakeLists.txt`、`Makefile`、`requirements.txt`、`setup.py`、`composer.json`、`Gemfile`、`*.csproj`、`*.sln`、`mix.exs`、`pubspec.yaml`、`deno.json`、`Pipfile`、`flake.nix`、`build.zig`；命中任一即识别。
2. 嵌套项目仅保留最外层（monorepo 视为一个项目），不递归进入 `node_modules`/`.git`/`vendor`/`dist`/`target` 等噪声及隐藏目录。
3. 脏文件数 = `git status --porcelain=v2 -uall` 的非分支行数（含未跟踪文件）；所有 git 调用带 `--no-optional-locks` 且 `GIT_OPTIONAL_LOCKS=0`，不写 `.git/index`。
4. TODO/FIXME/HACK 仅扫描常见代码/文本扩展名，单文件上限 512KB，单项目最多 300 条；依赖清单只读解析 5 类常见 manifest，不运行包管理器。
5. 增量指纹 = 规范化路径 + 特征 + git 状态/HEAD + 文件数/总字节/最大 mtime；指纹未变则复用 TODO 与结构缓存，git 信息仍实时刷新。
