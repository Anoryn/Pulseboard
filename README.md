# Pulseboard

Pulseboard 是一个运行在 Windows 上的本地项目看板。选中存放代码的文件夹，就能在同一页查看各个项目的 Git 改动、最近提交和代码待办。扫描只读取项目文件，日常使用无需启动 AI 模型。

## 第一次使用

1. 启动 Pulseboard，点击「选择项目目录」，选中包含多个项目的文件夹。需要添加其他目录、排除路径或调整刷新间隔时，打开「根目录与忽略」。
2. 在「总览」点击「该关注」「活跃中」或「已搁置」筛选项目。按 `Ctrl+K` 可按项目名、路径、语言或技术栈搜索。
3. 点击项目查看状态依据和最近提交。在「待办标记」中按内容或文件路径搜索 `TODO`、`FIXME` 和 `HACK`。点击结果可跳到编辑器对应行，找不到编辑器时会在资源管理器中选中文件。
4. 在详情中写下下一步计划，按 `Ctrl+Enter` 保存备注。留空再保存即可清除。

在「规则设置」中可以更改待办数量阈值、闲置天数和项目结构检查项。保存后，Pulseboard 会用已有快照重新判定项目状态。

## 数据与备份

开发时，数据默认保存在仓库根目录的 `cache/`。独立运行时，数据默认保存在 `pulseboard.exe` 同级的 `cache/`；通过 MSI 安装到 `Program Files` 时，数据保存在 `%LOCALAPPDATA%/Pulseboard/cache`，避免写入系统目录。可在启动前设置环境变量 `PULSEBOARD_CACHE`，统一指定其他可写目录（应用数据与 WebView 目录均随之迁移）。

**备份或迁移前请先退出应用**，再复制整个数据目录。这里存有项目配置、规则、快照和备注。Git 默认忽略仓库根目录的 `cache/`。

## 本地 AI（可选）

AI 洞察默认关闭。自行运行模型时，先准备好 llama.cpp 和支持对话的 GGUF 模型。

1. 打开「本地 AI」并启用该功能。
2. 展开「程序和模型目录」，指定 `llama.exe` 或 `llama-server.exe` 的路径和模型目录，点击「保存配置」。
3. 回到项目详情，点击「AI 洞察」生成摘要。

如果指定端口已有兼容服务，Pulseboard 会复用它。分析请求会包含项目名称、状态依据、Git 信息、技术栈、最多 12 条待办和已保存备注的前 600 个字符。请使用可信的本机服务。

## 检查更新

在「根目录与忽略」页点击「检查更新」，应用会查询 GitHub Releases 的最新正式版本，并在有新版本时显示发布地址。应用不会自动下载或安装更新；离线、网络受限或请求失败时仅显示通用提示。

## 从源码运行

准备 Git、Node.js、pnpm 12 和 Tauri 2 的 Windows 开发环境（Rust、C++ 生成工具和 WebView2），然后在仓库根目录运行以下命令。

```powershell
pnpm install --allow-build=esbuild
pnpm tauri dev
```

需要 Windows 安装包时，运行 `pnpm tauri build`。生成的 MSI 位于 `src-tauri/target/release/bundle/msi/`。

桌面回归测试使用独立的临时缓存、项目目录和 WebView2 配置，并构建启用了 `e2e` 特性的专用可执行文件（正式安装包不含该特性）。WebView2 Runtime 154 及以上版本不再接受通过环境变量传入的 `--remote-debugging-port`，因此需由测试二进制显式转发浏览器参数。

```powershell
pnpm build
pnpm build:e2e
pnpm test:e2e -- src-tauri/target/e2e/release/pulseboard.exe
```

## 代码导航

| 入口 | 内容 |
| --- | --- |
| [src/App.tsx](src/App.tsx) | 页面切换、扫描进度和应用状态 |
| [src/dashboard/](src/dashboard/) | 总览、搜索、筛选、卡片和列表视图 |
| [src/details/](src/details/) | 项目详情、备注、待办和 AI 洞察 |
| [src/settings/](src/settings/) | 目录、忽略规则、状态判定和本地 AI 配置 |
| [src/components/](src/components/) · [src/lib/](src/lib/) | 共用组件、桌面接口、图标和格式化工具 |
| [src-tauri/src/main.rs](src-tauri/src/main.rs) | 桌面窗口和 Tauri 命令 |
| [src-tauri/src/core/](src-tauri/src/core/) | 项目发现、扫描、状态判定、SQLite 存储和模型调用 |
| [src-tauri/src/bin/](src-tauri/src/bin/) | 命令行入口，可用 `pulseboard-cli help` 查看用法 |
| [tests/](tests/) | Windows 桌面回归脚本 |
| [docs/audit/](docs/audit/) | 代码审计报告、修复进度与技术决策记录 |
