# Pulseboard 修复进度

## 续作入口

从头读取 `docs/audit/audit-report.md`、本文件、`docs/audit/repair-notes.md`，再执行 `git status --short --branch` 和 `git diff`，检查未跟踪文件及代码是否与记录一致。以末尾最新记录为准。只重跑修改影响的验证和最终总回归。

## 2026-12-29 起点

- 基线为 `feat/insight-stream-and-todos` 分支的 `2e43e9a`。原有未提交的 `src-tauri/src/core/scanner.rs` 和 `static_info.rs` 已含 F-01 改动及用例。`docs/audit/audit-report.md` 原为根目录的未跟踪文件，现已归入 `docs/audit/`。保留上述内容。
- 已读原始报告、核对后端主入口、SQLite、配置、CLI 与前端调用。原报告只做静态检查，其结论须以实测更新。尚无本轮通过验证的修复。
- 正在并行处理扫描与 Git（F-01、07、08、11、12）、前端与回归（F-04、06）、窗口与编辑器（F-10）、数据和桌面集成（F-02、03、05、06、09、13、14）。`package.json` 和 `pnpm-lock.yaml` 已添加测试依赖，待构建与实测。
- 下一步先完成配置与数据库的安全写入、兼容迁移和隔离测试，再集成 Tauri 权限、窗口及扫描结果，执行全套构建和桌面回归。所有条目暂处核查中。

### Git 实测与第一批进展

- F-07 **不再适用**。Git 2.56.1.windows.2 的真实 `git mv` 只输出一行类型 2 记录，原计数正确。保留计数并在 `src-tauri/src/core/git.rs` 限定有效记录类型。F-12 **已修复**，保留标题分隔符，逐条处理异常。隔离运行 `cargo test --lib core::git::tests`，11/11 通过。Git 降级诊断待接入扫描。
- F-10 的 `src-tauri/src/editor.rs` 已写入，临时批处理参数原样传递试验通过，尚待 GUI 接线与 Rust 测试。F-09 依赖清理和桌面构建准备已开始。下一步验证后端数据处理和集成。

### 前端首轮构建

- `package.json`、`pnpm-lock.yaml` 已固定 playwright-core 1.66.1，增加 test:e2e。前端 `src/App.tsx`、`src/lib/api.ts`、`src/settings/RootSettings.tsx`、`src/details/DetailDrawer.tsx`、`src/dashboard/ProjectList.tsx` 处理刷新间隔、警告、并发备注与草稿。首轮 `pnpm.cmd build` 通过，桌面验证待执行。

### 续作核对和桌面接线

- 分支仍为 `feat/insight-stream-and-todos`，HEAD 仍为 `2e43e9a`。续作时有 20 个已跟踪文件被修改，另有三份记录和 `editor.rs`、`window_state.rs` 未跟踪。数据、扫描和小窗口样式已有未记入上轮进度的实现，`main.rs` 仍引用旧接口。本轮在原工作区上补齐接线，保留已有工作。
- F-01、08、11 的发现、扫描和静态解析定向测试 26/26 通过。隔离 CLI 连扫 5 次，验证等长、原时间戳的待办和清单覆写，损坏清单的诊断去重及修复后恢复。F-07、12 沿用上轮结论。
- F-02、03、06、14 的数据库、配置和规则定向测试 31/31 通过。临时 CLI 验证扫描和配置锁、损坏文件保护、临时忽略参数及历史备注保留。桌面命令接入 SQLite 单写和扫描锁。
- F-05、09、10、13 接入本地主窗口权限、CSP、事件日志、替身编辑器及运行时数据目录。桌面入口、编辑器和窗口定向测试 11/11 通过。首次 `pnpm.cmd tauri build --bundles msi` 成功，生成 Windows x64 MSI。下一步执行隔离 WebView2 回归并核对打包内容。

### 最终复核与交付验证（2026-12-29）

- 扫描、Git、规则、数据库、配置、编辑器、窗口与 AI 相关修复已接线。F-01、F-02、F-03、F-04、F-05、F-06、F-08、F-09、F-10、F-11、F-12、F-13、F-14 已完成。F-07 经真实 Git porcelain v2 输出复核后不构成缺陷，保留现有计数逻辑并补充记录测试。
- `cargo test --manifest-path src-tauri/Cargo.toml --all-targets` 通过，66 个核心测试全部通过。
- `cargo test --manifest-path src-tauri/Cargo.toml --features gui --all-targets` 通过，81 个核心测试和 11 个桌面入口、编辑器与窗口测试全部通过。
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --features gui -- -D warnings` 通过，`cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` 与 `git diff --check` 通过。
- `pnpm.cmd build`、`cargo check --manifest-path src-tauri/Cargo.toml --features gui --all-targets` 通过。
- `pnpm.cmd tauri build --bundles msi` 已从当前源码重新生成 `src-tauri/target/release/pulseboard.exe` 和 `src-tauri/target/release/bundle/msi/Pulseboard_0.1.0_x64_en-US.msi`。MSI 大小为 7,090,176 字节，生成的 WiX 文件确认打包当前 EXE 并包含 WebView2 版本检查。
- `pnpm.cmd test:e2e -- src-tauri/target/release/pulseboard.exe` 通过并返回 0。隔离 WebView2 回归覆盖备注 SQLite 唯一权威、AI 流取消与重试、待办分页和筛选、编辑器定位、设置冲突、响应式布局、缓存重评估、无效刷新间隔和模型目录切换等场景。测试脚本已兼容 pnpm 转发的字面量 `--` 参数，README 已补充运行命令。
- 当前工作区保留所有已有未提交修复与三份审计记录，没有执行重置、清理用户 `cache/` 或覆盖已有改动。

### 补充复核（2026-12-29）

- 续作时仍在 `feat/insight-stream-and-todos` 的 `2e43e9a`，26 个已跟踪文件有修改，另有三份记录、主窗口权限、编辑器与窗口模块未跟踪。上轮 MSI 的大小与记录一致。沿用上轮业务验证，补查 F-09 依赖公告、F-13 默认安装目录及报告复核结论。
- 旧版 CLI 在临时模拟的 `Program Files` 目录内仍选择程序旁的 `cache`。MSI 默认按计算机安装，普通用户可能无法写入。调整桌面端与 CLI 共用的路径函数，新增隔离子进程测试，覆盖安装、便携和显式覆盖三条路径。
- 首次 `pnpm audit` 未报漏洞。`cargo audit` 命中 RUSTSEC-2026-0459 和 RUSTSEC-2026-0543。升级内置 SQLite、替换 chrono，并将 GTK 间接依赖 field-offset 从撤回的 0.3.7 更新到 0.3.8。更新后两份锁文件通过 `pnpm.cmd run audit:deps`，Rust 侧使用当日拉取的 RustSec 数据库 `4884095`，启用 `--deny warnings`。
- 新依赖下默认构建 66 个核心测试和 1 个路径集成测试通过。GUI 构建 81 个核心、11 个桌面和 1 个路径集成测试通过。GUI 全目标 Clippy 以 `-D warnings` 通过。下一步核验重新打包的 MSI 和桌面数据落点。

### 复核收尾与交付（2026-12-29）

- 逐项复核 F-01～F-14 全部闭合（F-07 不构成缺陷）；MSI 7,155,712 字节，内嵌 EXE 与当前 release 可执行文件逐字节一致（仅 3 字节打包类型标记差异），CLI 完全一致，WiX 含 WebView2 检测与引导。
- 桌面数据落点由 `src-tauri/tests/cache_location.rs` 隔离子进程验证：模拟 Program Files 安装写入 `%LOCALAPPDATA%/Pulseboard/cache`，便携副本写入程序旁 `cache`，`PULSEBOARD_CACHE` 覆盖生效；README 已同步说明。
- 桌面回归发现本机 WebView2 Runtime 159 静默忽略环境变量 `--remote-debugging-port`（Runtime 154+ 行为变更）。新增默认关闭的 `e2e` Cargo 特性，由 `PULSEBOARD_WEBVIEW_ARGS` 仅在测试二进制转发浏览器参数；测试产物独立放在 `src-tauri/target/e2e`，正式 MSI 不含该特性。`pnpm build:e2e` 与 `pnpm test:e2e` 17 组场景全部通过。
- 已更新 `docs/audit/audit-report.md` 第 10 节复核结论与 `docs/audit/repair-notes.md` 决策记录；本轮全部修复提交 Git。
