# Pulseboard 技术决策与兼容记录

## 续作和数据保护

- 恢复工作先读 `docs/audit/` 下三份文档，再查看 Git 状态。初始版本和用户未提交修改见 `docs/audit/repair-progress.md`。不要用重置工作区或删除现有生成目录来解决冲突。
- 不操作用户的 `cache/`。Rust 测试设置独立临时 `PULSEBOARD_CACHE`，桌面测试使用独立目录、WebView2 配置、回环模型和替身编辑器。PowerShell 中使用 `pnpm.cmd`，本机 `pnpm.ps1` 可能无输出。
- 计划保持 SQLite 作为备注唯一权威，保留旧配置中的历史值，防止清空后再次导入。升级只做可回退的增量变更，用临时旧库验证。不通过重建原库或写默认配置处理损坏。
- 保留原有状态规则、TODO 数量上限、前端预览和 CLI 能力。Git 重命名依据实际 porcelain v2 输出验证。窗口使用逻辑尺寸和显示器工作区，避免离屏。
- WebView2 Runtime 154+ 静默忽略由环境变量传入的 `--remote-debugging-port`，导致既有桌面回归脚本无法连接 CDP。为不削弱正式安装包的安全边界，新增默认关闭的 `e2e` Cargo 特性，仅在该特性下由 `PULSEBOARD_WEBVIEW_ARGS` 向 WebView2 转发浏览器参数；测试二进制构建到独立 `src-tauri/target/e2e` 目录，正式 MSI 不含该特性。
