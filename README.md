# Pulseboard

![Platform](https://img.shields.io/badge/platform-Windows-0078D4?logo=windows&logoColor=white)
![Version](https://img.shields.io/badge/version-1.0.1-brightgreen)

Pulseboard 是一个面向 Windows 的本地项目看板，基于 Tauri 2、Rust、SQLite 与 React 构建。选择存放代码的文件夹后，即可在同一页面查看各项目的 Git 改动、最近提交、TODO/FIXME/HACK 待办与项目状态；扫描全程只读，无需账号或联网。

## 快速开始

### 直接运行

从 [GitHub Releases](https://github.com/Anoryn/Pulseboard/releases) 下载 `pulseboard.exe`，双击启动后选择项目根目录即可。运行需要 Windows 10/11 及 WebView2 运行时。

### 从源码启动

需要 Git、Node.js、pnpm 12 以及 Tauri 2 的 Windows 开发环境（Rust、C++ 生成工具与 WebView2）。在仓库根目录执行：

```powershell
pnpm install --allow-build=esbuild
pnpm tauri dev
```

### 构建可执行文件

```powershell
pnpm tauri build --bundles none
```

生成的可执行文件位于 `src-tauri/target/release/pulseboard.exe`。
