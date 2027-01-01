# CodexE · 按需记忆

这是基于 [OpenAI Codex CLI 0.180.0](https://github.com/openai/codex/tree/rust-v0.180.0) 的独立实验分支。第一阶段保留 Codex 原有的对话、工具调用和权限流程，缩短大段工具输出，并在压缩或更换上下文时保留最近一条可见的模型回复。

## Windows 快速开始

将 Windows x64 压缩包完整解压，保留 `CodexE.cmd` 与 `dist` 的相对位置。在 PowerShell 里进入解压目录，执行以下命令。

```powershell
.\CodexE.cmd --version
.\CodexE.cmd login
.\CodexE.cmd
```

也可以在目标项目目录里用启动器的绝对路径运行，例如 `& 'D:\CodexE\CodexE.cmd'`。启动器沿用当前工作目录。使用自定义模型服务时，在独立目录 `%USERPROFILE%\.codexe\config.toml` 里单独配置。

- 启动器在当前进程中设置 `CODEX_HOME` 和 `CODEX_SQLITE_HOME`，均指向 `%USERPROFILE%\.codexe`。它不会复制原版的登录凭据、配置或会话，也不会修改系统 PATH。和原版一样，仍会遵守适用的项目指令及系统策略。
- 启动器默认启用 `on_demand_memory`。要在同一独立环境中做对照，运行 `.\CodexE.cmd --disable on_demand_memory`。可用 `.\CodexE.cmd features list` 检查开关。直接运行原版 `codex` 仍使用原版程序。
- 用 `.\CodexE.cmd resume` 恢复同一会话。不同会话的归档各自独立。关闭功能后，已有预览不会自动还原为原始输出，重新开启后可继续查询。

## 模型能看到什么

1. 普通请求继续携带对话中的模型回复和对应工具结果。发生压缩或换窗口时，如果最近一条可见的模型回复已经不在新历史里，CodexE 会按原顺序保留一次，沿用 `assistant` 角色和原有阶段。它跳过内部推理、压缩器生成的消息和明确排除的内容，超长回复沿用上游约 10,000 token 的保留上限。没有额外的模型调用。
2. 可归档的纯文本工具结果超过 8 KiB 时，本地保存采集到的文本，模型先收到编号和约 2 KiB 的首尾预览。命令执行状态、进程编号等仍在预览里。小输出、含图片或加密内容的结果沿用原流程。工具自身在采集时已经丢弃的字节无法恢复。
3. 模型可调用 `memory_search` 查找字面字符串，最多返回最近五条匹配的编号、位置和片段。空字符串列出最近的归档。用 `memory_read` 按编号读取，偏移从 0 开始，按 Unicode 字符计数。每页默认 2,048 字符，最多 4,096 字符，使用返回的 `next_offset` 继续读取。

可以直接对模型说「请在本次会话的工具输出里搜索 E_QUEUE_17，读出命中处附近 300 个字符，解释失败原因」。按需检索仍会产生工具调用和上下文开销，实际节省量取决于任务。

## 数据与边界

归档为**本机明文** SQLite FTS5 数据库，默认位于 `%USERPROFILE%\.codexe\tool-archives\<会话 ID>.sqlite3`。命令输出可能包含源码、凭据或其他敏感信息。预览及检索出的文字会作为工具结果发送给所选模型服务。请勿把归档或登录目录打包分享。

使用 `.\CodexE.cmd exec --ephemeral "任务"` 时不创建工具归档，也不提供检索工具。归档写入失败时保留 Codex 正常返回的结果。归档没有自动过期机制。需要清理时，先退出相关会话，再将对应数据库及其同名 `-wal`、`-shm` 文件移入回收站。清理后旧会话中的编号会失效，已有预览和对话记录仍保留。

## 从源码构建

仓库不跟踪编译产物。使用 [上游构建环境](../codex-rs/README.md) 和 `codex-rs/rust-toolchain.toml` 指定的工具链。Windows x64 需要 MSVC、Windows SDK、CMake、Ninja 和 Python。预编译 V8 的版本、校验清单与环境变量见 [上游工作流](../.github/actions/setup-rusty-v8/action.yml) 和 [源码准备脚本](../.github/scripts/prebuilt_v8_source.py)。

在已配置好构建环境的开发者 PowerShell 里，从仓库根目录运行以下命令。

```powershell
Set-Location codex-rs
cargo test --locked -p codex-state --lib tool_archive
cargo test --locked -p codex-core --lib tool_memory
$bins = 'codex','codex-code-mode-host','codex-exec-server','codex-command-runner','codex-windows-sandbox-setup','codex-windows-managed-deny-probe'
$binArgs = foreach ($bin in $bins) { '--bin'; $bin }
cargo build --locked --release @binArgs
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
New-Item -ItemType Directory -Force -Path ..\dist | Out-Null
foreach ($bin in $bins) { Copy-Item -LiteralPath "$target\release\$bin.exe" -Destination ..\dist }
Set-Location ..
.\CodexE.cmd --version
```
