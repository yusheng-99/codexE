# CodexE · 按需记忆

这是基于 [OpenAI Codex CLI 0.180.0](https://github.com/openai/codex/tree/rust-v0.180.0) 的独立实验分支。模型每次输出时附上一条工作小结，后续请求始终包含历次小结。默认优先复用此前的上下文，最近两条可见回复和两条工具结果都保留原文。

## Windows 快速开始

将 Windows x64 压缩包完整解压，保留 `CodexE.cmd` 与 `dist` 的相对位置。在 PowerShell 里进入解压目录，执行以下命令。

```powershell
.\CodexE.cmd --version
.\CodexE.cmd login
.\CodexE.cmd
```

也可以在目标项目目录里用启动器的绝对路径运行，例如 `& 'D:\CodexE\CodexE.cmd'`。启动器沿用当前工作目录。使用自定义模型服务时，在独立目录 `%USERPROFILE%\.codexe\config.toml` 里单独配置。

- 启动器在当前进程中设置 `CODEX_HOME` 和 `CODEX_SQLITE_HOME`，均指向 `%USERPROFILE%\.codexe`。它不会复制原版的登录凭据、配置或会话，也不会修改系统 PATH。和原版一样，仍会遵守适用的项目指令及系统策略。
- 启动器在独立环境中开启 `on_demand_memory` 和 `cache_first_memory`。可用 `.\CodexE.cmd features list` 检查。直接运行原版 `codex` 仍使用原版程序。
- 用 `.\CodexE.cmd resume` 恢复同一会话。小结随会话保存，各会话的工具归档独立。关闭功能后，后续请求使用原有历史，不再追加小结。旧版已经写入的预览和已经压缩掉的内容不会自动恢复。

## 选择保留方式

| 启动命令 | 行为 |
| --- | --- |
| `.\CodexE.cmd` | 优先复用缓存，小结留在各自的调用中，旧工具输出分批移出。 |
| `.\CodexE.cmd --enable lean_tool_output` | 节省模式，在缓存优先的基础上，从第一次发送时就对可找回的大段工具文本做节选。 |
| `.\CodexE.cmd --disable cache_first_memory` | 严格两条模式，每次重新汇总小结，第三条到来时移出较早的可归档原文。 |
| `.\CodexE.cmd --disable on_demand_memory` | 关闭记忆处理和工具节选，仍使用独立目录。 |

默认模式下，读完 A、B、C 三个文件，如果旧结果很小，下一次仍会带上三份原文。符合条件的旧输出累计达到 96 KiB 且不少于最近两条结果合计字节数的四倍时，才成批替换成归档编号。至多 1 KiB 的结果不参与替换。检索结果可重复查询，不再建一份归档。普通模型回复保留至原生上下文压缩。

对于范围明确的修复，两种缓存模式都建议模型尽量在同一次工具调用里完成修改和验证。先确认补丁成功，再运行指定检查，直接复现用户报告的问题。遇到错误或缺少证据时继续调查。模型仍自行决定调用次数。在支持增量工具声明的 Responses Lite 会话里，CodexE 将两个额外检索工具放在公共工具和基础说明之后，避免改写公共前缀。两者从第一次请求起即可用。

这些阈值按文本字节估计，不能保证一定省钱。动态改写历史前部会让后续请求失去[前缀缓存](https://developers.openai.com/api/docs/guides/prompt-caching)。即使总输入更大，稳定复用有时也更便宜。缓存是否命中取决于模型服务、过期时间和运行环境。

节省模式适合频繁读取长源码的任务。它保留原始用户消息、模型回复和历次小结。**最近两条工具输出也可能显示节选**。超过 8 KiB 的已归档纯文本优先显示开头、结尾及与当时任务中的名称匹配的代码附近，找不到明显匹配时只取首尾。明确标记为失败的结果不做这一步节选。此前没有归档的结果、图片和混合内容沿用原流程。

节选可能漏掉细节。模型可以用 `memory_search`、`memory_read` 补读。要恢复默认模式，退出后用 `.\CodexE.cmd resume` 打开相同会话。切换模式可能让一次请求失去缓存，已经被上游压缩或截断的文本仍受原有上限约束。若要审阅大段原文或完整日志，建议直接使用默认模式。

在提供 GPT-6.3 Astra 的环境中，可按以下方式临时指定模型和推理档位。参数只对这次启动生效。

```powershell
.\CodexE.cmd --enable lean_tool_output -m gpt-6.3-astra -c model_reasoning_effort=max
```

## 模型能看到什么

- 每次普通对话请求都会带上全部小结，包括仍保留原文的两条。默认模式按原始位置保留每条小结，避免每次都挪动一份不断增长的清单。压缩后，失去原始位置的小结合并到固定的历史记录。一次模型输出即使发起多个工具调用，也只记一条。重试不会重复记。用户指令仍按 Codex 原有流程处理。
- 模型在同一次输出中写一行工作进展，包含查明的事实和发起的操作。客户端从回答中分离这行文字，单独存入会话元数据，不额外调用模型。没有提供小结时，本地使用可见回复的短摘录或工具名。每条最多保留 240 个字符，列表不按条数截断。工具还没执行时，小结只能描述本次请求的操作。
- 在严格两条模式中，读完 A、B、C 三份可归档文件后，下一次请求包含三条小结、A 的编号、B 和 C 的正常输出。所有模式都遵守工具原有的采集和返回长度上限。
- 自动压缩或更换窗口时，保留所有已有小结，补回最近两条可见回复和最近两条可配对的纯文本工具结果。超长回复沿用上游约 10,000 token 的跨窗口上限。内部推理、压缩器的输出和明确排除的消息不会作为普通回复补回。
- `memory_search` 在当前会话已归档的文本中查找字面字符串，最多返回五条编号、位置和片段。空查询可列最近记录。`memory_read` 按编号读取，偏移从 0 开始，按 Unicode 字符计数，每页默认 2,048 字符，最多 4,096 字符。可用返回的 `next_offset` 继续读取。

可以对模型说「请在本次会话的工具输出里搜索 E_QUEUE_17，读出命中处附近 300 个字符，解释失败原因」。小结、最近两条原文和按需检索都会产生上下文开销。小结列表随调用次数增长，可能影响缓存命中。模型的总上下文长度仍是上限。

## 数据与边界

归档为**本机明文** SQLite FTS5 数据库，默认位于 `%USERPROFILE%\.codexe\tool-archives\<会话 ID>.sqlite3`。可归档的非空纯文本结果无论大小都可能写入，包括采集到但被工具返回长度上限截掉的文字。采集前已经丢弃的内容无法恢复。图片、混合内容和归档失败的结果沿用原流程。

本地会话、归档和工作小结可能包含源码或敏感信息。所有仍在上下文中的原文、全部小结和按需检索的内容会送到所选模型服务。不要分享归档或登录目录。归档不自动过期，清理前请退出对应会话，再将数据库及同名 `-wal`、`-shm` 文件移入回收站。清理后旧编号失效，会话记录中的小结仍会保留。

使用 `.\CodexE.cmd exec --ephemeral "任务"` 时不创建工具归档，也不注入小结或提供检索工具。严格 JSON 输出和内部审核请求不注入小结协议。

## 本地估算费用

用 Python 3 读取已结束会话的 JSONL 文件。脚本只在本机运行，不需要 API 密钥。会话通常在 `%USERPROFILE%\.codexe\sessions` 的日期子目录下。

```powershell
python -X utf8 .\scripts\codexe_cost.py 'D:\path\rollout-xxx.jsonl'
```

仅适用于包含逐次用量记录、全程使用 GPT-6.3 Astra 的会话。脚本按[标准文本单价](https://developers.openai.com/api/docs/models/gpt-6.3-astra)分别计算普通输入、缓存命中、两种缓存写入和输出。推理 token 已包含在输出中。只计算文件中记录的调用，不含其他会话、外部工具或订阅费用。结果用于对比，不代表账单。价格变化时需要同步脚本中的费率。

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
