# CodexE · 按需记忆

这是基于 [OpenAI Codex CLI 0.180.0](https://github.com/openai/codex/tree/rust-v0.180.0) 的独立实验分支。它让模型在每次输出时附上一条工作小结，并在后续请求中重发这段会话的全部小结。最近两条可见的模型回复、最近两条工具结果分别保留原文。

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
- 用 `.\CodexE.cmd resume` 恢复同一会话。小结随会话保存，各会话的工具归档独立。关闭功能后，后续请求使用原有历史，不再追加小结。旧版已经写入的预览和已经压缩掉的内容不会自动恢复。

## 模型能看到什么

- 每次普通对话请求都会带上从最早到最新的完整小结列表，包括仍保留原文的两条。一次模型输出即使发起多个工具调用，也只记一条。重发同一请求不会重复记。用户指令仍按 Codex 原有流程处理。
- 模型在同一次输出中写一行工作进展，包含查明的事实和发起的操作。客户端从回答中分离这行文字，单独存入会话元数据，不额外调用模型。没有提供小结时，本地使用可见回复的短摘录或工具名。每条最多保留 240 个字符，列表不按条数截断。工具还没执行时，小结只能描述本次请求的操作。
- 普通模型回复和工具输出各保留最近两条。第三条到来时，较早的模型正文由小结代替，可检索的工具结果换成归档编号。比如刚读完 A、B、C 三份文件，下一次请求包含三条小结、A 的编号、B 和 C 的正常输出。工具原有的采集和返回长度上限仍生效。
- 自动压缩或更换窗口时，保留所有已有小结，补回最近两条可见回复和最近两条可配对的纯文本工具结果。超长回复沿用上游约 10,000 token 的跨窗口上限。内部推理、压缩器的输出和明确排除的消息不会作为普通回复补回。
- `memory_search` 在当前会话已归档的文本中查找字面字符串，最多返回五条编号、位置和片段。空查询可列最近记录。`memory_read` 按编号读取，偏移从 0 开始，按 Unicode 字符计数，每页默认 2,048 字符，最多 4,096 字符。可用返回的 `next_offset` 继续读取。

可以对模型说「请在本次会话的工具输出里搜索 E_QUEUE_17，读出命中处附近 300 个字符，解释失败原因」。小结、最近两条原文和按需检索都会产生上下文开销。小结列表随调用次数增长，可能影响缓存命中。模型的总上下文长度仍是上限。

## 数据与边界

归档为**本机明文** SQLite FTS5 数据库，默认位于 `%USERPROFILE%\.codexe\tool-archives\<会话 ID>.sqlite3`。可归档的非空纯文本结果无论大小都可能写入，包括采集到但被工具返回长度上限截掉的文字。采集前已经丢弃的内容无法恢复。检索结果超过最近两条后只保留重新查询的提示，不重复归档。图片、混合内容和归档失败的结果沿用原流程。

本地会话、归档和工作小结可能包含源码或敏感信息。最近两条原文、全部小结和按需检索的内容会送到所选模型服务。不要分享归档或登录目录。归档不自动过期，清理前请退出对应会话，再将数据库及同名 `-wal`、`-shm` 文件移入回收站。清理后旧编号失效，会话记录中的小结仍会保留。

使用 `.\CodexE.cmd exec --ephemeral "任务"` 时不创建工具归档，也不注入小结或提供检索工具。严格 JSON 输出和内部审核请求不注入小结协议。

## 从源码构建

仓库不跟踪编译产物。使用 [上游构建环境](../codex-rs/README.md) 和 `codex-rs/rust-toolchain.toml` 指定的工具链。Windows x64 需要 MSVC、Windows SDK、CMake、Ninja 和 Python。预编译 V8 的版本、校验清单与环境变量见 [上游工作流](../.github/actions/setup-rusty-v8/action.yml) 和 [源码准备脚本](../.github/scripts/prebuilt_v8_source.py)。

在已配置好构建环境的开发者 PowerShell 里，从仓库根目录运行以下命令。上游打包脚本会校验并放入对应的 ripgrep、执行器和 Windows 沙箱组件，需要一个空的输出目录。

```powershell
$env:CODEX_REPO_ROOT = $PWD.Path
$env:STABLE_GIT_COMMIT = git rev-parse HEAD
Set-Location codex-rs
cargo test --locked -p codex-state --lib tool_archive
cargo test --locked -p codex-core --lib tool_memory
Set-Location ..
python scripts/build_codex_package.py --target x86_64-pc-windows-msvc --cargo-profile release --package-dir dist
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
.\CodexE.cmd --version
```
