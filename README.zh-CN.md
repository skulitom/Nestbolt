# Nestbolt

[English](https://github.com/skulitom/Nestbolt/blob/main/README.md) · 简体中文 · [日本語](https://github.com/skulitom/Nestbolt/blob/main/README.ja.md)

> 本页是英文 README 开头部分的摘要翻译。如有出入，以[英文 README](https://github.com/skulitom/Nestbolt/blob/main/README.md) 为准。

Nestbolt 是免费、开源（MIT）的排样（套料）工具，面向在**固定尺寸板材**上切割的用户：激光切割机、CNC 雕刻机、等离子、水刀，以及布料和皮革。它会排布零件，让用料尽可能少。它可以[在浏览器中运行](https://skulitom.github.io/Nestbolt/)（不上传任何文件），也可以作为命令行工具，或作为供 AI 智能体调用的 MCP 服务器。

[打开浏览器版](https://skulitom.github.io/Nestbolt/) ·
[下载发布版本](https://github.com/skulitom/Nestbolt/releases) ·
[连接 AI 智能体](https://github.com/skulitom/Nestbolt/blob/main/docs/AGENT_INTERFACE.md) ·
[作为排样（套料）库嵌入自己的程序](https://github.com/skulitom/Nestbolt/blob/main/docs/EMBEDDING.md)（英文）

## 对比结果

在冻结的 v1 基准测试中，在相同的 60 秒时间预算下，与每个任务上 Deepnest、SVGnest 和 Sparrow 三者中最好的结果相比，按中位数计 Nestbolt **少用 8.5% 的材料**；在 300 秒预算下少用 9.6%。这是最终基准运行的结果（使用新的随机种子，并包含十个未参与调参的任务）。在 60 秒预算下，Sparrow 仍在 56 个任务中的 8 个上胜出。

| 时间预算 | Nestbolt 有效排样数 | 比最佳竞品少用的材料（中位数） | 胜出或持平 |
| --- | ---: | ---: | ---: |
| 60 秒 | 375/375 | **8.5%** | 56 个中的 48 个 |
| 300 秒（长任务子集） | 60/60 | **9.6%** | 11 个中的 11 个 |

最终验收运行（2026-10-13）：75 个冻结的板材任务（35 个学术任务、40 个创客任务，其中十个从未参与调参），各工具时间预算相同、各用一个 CPU 核心、每个任务五个新的随机种子，每个排样结果都经过独立验证器检查。详细数据见[英文 README 的对比部分](https://github.com/skulitom/Nestbolt/blob/main/README.md#how-it-compares)和[全部结果](https://skulitom.github.io/Nestbolt/results/)。

## 示例

![451 个字母轮廓排在一张板材上，小字母放在大字母的孔洞里](docs/images/showcase.png)

在一个 CPU 核心上用 120 秒，把 451 个零件排在一张 850 × 425 mm 的板材上：四种尺寸的 DejaVu Sans Bold 字形，使用精确的贝塞尔轮廓、90° 旋转和 1 mm 间距。其中 29 个字母放在其他字母的孔洞里，剩余材料在顶部保留为一整块干净的余料。该排样已通过独立验证器检查。

## 版本

- 从[最新稳定版](https://github.com/skulitom/Nestbolt/releases/latest)下载 [Windows 应用](https://github.com/skulitom/Nestbolt/releases/latest/download/nestbolt-app-windows-x64.zip)，解压后双击 `nestbolt-app.exe`。也可将[单个 HTML 文件](https://github.com/skulitom/Nestbolt/releases/latest/download/nestbolt-app.html)复制到没有网络的电脑上，用浏览器打开。可一次打开文件夹中的所有 DXF 文件，按文件名和序号查找零件，放大后单独旋转。导入 CSV 订单或粘贴表格数据后，可以核对每种零件的剩余数量，并打印带位置图的切割清单，方便分拣。无需选中零件即可用滚轮放大，用 **Pan** 平移视图。
- **Check sheet files** 可以离线核对 U 盘中的切割 ZIP 包或 DXF 文件夹，确认与当前任务是否一致。详见[订单操作指南](docs/ORDERS.md)（英文）。LightBurn 项目排样仍是预览功能。
- **[v0.7.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.7.0)**（2026-12-31）可以让较长的锥形零件头尾相对、让长 L 形零件错开排列，有时比 v0.6.4 少用板材。在浏览器版中，零件移到放不下的位置时，板材不再在指针下跳动。如果封闭的雕刻边框会被当作孔切掉，应用会先询问。代码页写为 `GB2312`、`BIG5`、`KSC5601` 或 `DOS932` 的旧版 DXF 文件现在可以打开。
- **[v0.6.4](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.4)**（2026-12-29）起，缩放或平移后，焦点会离开数值输入框。在宽 1500 mm、左右各留 10 mm 边距的板材上，可以排入宽 1479.95 mm 的面板。电脑较慢时，可启用 **Repeatable** 并调高 **Wait up to**，给同一次搜索留出更多时间。
- [v0.6.3](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.3)（2026-12-29）、[v0.6.2](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.2)（2026-12-29）、[v0.6.1](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.1)（2026-12-28）、[v0.6.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.0)（2026-12-28）、[v0.5.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.5.0)（2026-12-22）、[v0.4.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.4.0)（2026-12-17）、[v0.3.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.3.0)（2026-12-11）、[v0.2.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.2.0)（2026-11-28）和 v0.1.0 仍可下载。托管的浏览器版从 `main` 分支手动部署。
- 使用 v0.6.2 时，如果看到 `degenerate contour skipped`，请在切割前对照原图检查导出文件中的孔。即使数量与订单一致，轮廓自相交的孔也可能丢失。
- v0.2.0 修复了 AutoCAD 2007 格式的 DXF 导出问题。导入平面上的三维多段线时，Nestbolt 按世界坐标读取顶点，也会正确应用块参照的变换。图纸空间中的块参照会被跳过，标题栏里的图形不会进入零件列表。
- 共边切割默认保留孔内空间。启用嵌套排样（小零件排入大零件的孔内）和共边搜索后，13 个开发用例的切割距离降幅中位数在 0.2 mm 割缝下为 13.031%，在 1.5 mm 割缝下为 13.101%。在两种割缝宽度下，每个任务的用料增幅均未超过同间距普通排样的 1%。[各任务结果](benchmarks/results/h5-rigid-host-rows-20261120.md)。请在 CAM 中处理共享部分，避免重复切割。从 v0.4.0 起，已包含割缝的图纸可以使用 **Drawn lines are tool paths** 或 `--common-line --tool-paths`。此时导出会从 CUT 中移除检测到的共享边。[刀具路径的限制](docs/COMMON_LINES.md#lines-that-already-include-the-kerf)。
- `nestbolt completions <shell>` 可输出 bash、zsh、fish、elvish 或 PowerShell 的补全脚本，例如 `nestbolt completions fish > ~/.config/fish/completions/nestbolt.fish`。v0.4.0 之前的版本没有这个命令。
- **[v0.2.0-alpha.1 预览版](https://github.com/skulitom/Nestbolt/releases/tag/v0.2.0-alpha.1)**：可编辑的 LightBurn 项目排样（**预览功能**）、引入线（lead-in）余量，以及对大型曲线图纸的改进。提供 Windows x64、Linux x64 和 macOS Apple 芯片版工具，以及 Windows MCP 包。导入验收仍在进行中。v1.1 计划已完成 75%。上面的基准数据属于冻结的 `75cbb32` 构建，该预览版没有与竞品做新的对比。

## 供 AI 智能体使用

MCP 服务器 `nestbolt-mcp` 有七个工具：`import_parts`、`nest`、`validate_layout`、`export_layout`、`estimate_sheets`、`export_offcut` 和 `quote_layout`。它不需要网络、账号或凭据，所有路径必须位于其工作区内，并且从不覆盖文件。`estimate_sheets` 只给出下限，不是排样结果。Nestbolt 不提供任何机器安全或适配认证。

在 Claude Code 中也可以安装插件（需先把 最新发布包里的 `nestbolt-mcp` 放到 PATH 中）：

```text
/plugin marketplace add https://raw.githubusercontent.com/skulitom/Nestbolt/main/.claude-plugin/marketplace.json
/plugin install nestbolt@nestbolt
```

Claude Code 插件附带 `nestbolt` 技能。对于 Codex、Cursor、Kimi Code、OpenCode 以及开源 [skills CLI](https://skills.sh) 支持的其他智能体，可以用 `npx skills add skulitom/nestbolt-plugin` 安装同一个技能。这个小仓库里有同样的技能，所以 CLI 不必克隆本仓库（其中的基准测试结果约占 5 GB）。技能本身不会启动服务器，仍需另外注册 `nestbolt-mcp`（Kimi Code、OpenCode 和 DeepSeek Harness 见下文，Codex 等客户端见[智能体接口文档](https://github.com/skulitom/Nestbolt/blob/main/docs/AGENT_INTERFACE.md#connecting)）。技能自带的安装说明是按 Claude Code 写的；在其他智能体中，请按这里的方式注册服务器。skills CLI 需要 Node.js 22.20 或更高版本；除非设置了 `DISABLE_TELEMETRY=1` 或 `DO_NOT_TRACK=1`，它会把安装次数报告给 skills.sh 排行榜。

**Kimi Code、OpenCode 和 DeepSeek Harness。** 从 [最新发布页](https://github.com/skulitom/Nestbolt/releases/latest)下载对应平台的压缩包（可用 `SHA256SUMS` 校验），解压出 `nestbolt-mcp`，并填写它的绝对路径（Windows 上是 `nestbolt-mcp.exe`，可以使用正斜杠，例如 `C:/Tools/nestbolt-mcp.exe`）。请把 `NESTBOLT_WORKSPACE` 设为存放切割文件的文件夹，因为各客户端启动服务器时所在的文件夹并不相同。一次 `nest` 调用最长可运行 300 秒（设置 `time_limit_s` 时最长 600 秒）；Kimi Code 和 DeepSeek Harness 默认只等待工具 60 秒，所以下面的配置都允许 330 秒（如果设置了更长的 `time_limit_s`，请相应调大）；OpenCode 的 `timeout` 同样适用于工具调用。

- **Kimi Code CLI：** 写入 `~/.kimi-code/mcp.json`（或受信任项目中的 `.kimi-code/mcp.json`），`/mcp` 会显示它：

  ```json
  {
    "mcpServers": {
      "nestbolt": {
        "command": "/absolute/path/to/nestbolt-mcp",
        "args": [],
        "env": { "NESTBOLT_WORKSPACE": "/absolute/path/to/your/cutting/files" },
        "toolTimeoutMs": 330000
      }
    }
  }
  ```

- **OpenCode：** 添加到 `opencode.json`（项目中的，或 `~/.config/opencode/opencode.json`）的 `mcp` 下，`opencode mcp list` 会显示已连接：

  ```json
  {
    "$schema": "https://opencode.ai/config.json",
    "mcp": {
      "nestbolt": {
        "type": "local",
        "command": ["/absolute/path/to/nestbolt-mcp"],
        "environment": { "NESTBOLT_WORKSPACE": "/absolute/path/to/your/cutting/files" },
        "timeout": 330000
      }
    }
  }
  ```

- **DeepSeek Harness：** 添加到 `~/.dsh/cordis.patch.yml`，工具会以 `mcp__nestbolt__nest` 这样的名称出现：

  ```yaml
  - insert:
      - id: mcp-nestbolt
        name: '@deepseek-ai/dsh-mcp-client'
        config:
          serverName: nestbolt
          transport: stdio
          command: /absolute/path/to/nestbolt-mcp
          args: []
          env:
            NESTBOLT_WORKSPACE: /absolute/path/to/your/cutting/files
          toolCallTimeoutMs: 330000
  ```

2026 年 11 月 5 日在 Windows 上用 v0.1.0 服务器检查过：OpenCode 1.19.5 显示已连接；Kimi Code 2.5.0 找到全部五个工具；DeepSeek Harness 0.2.1-rc.5 能正确解析这段配置；但 DeepSeek Harness 本身需要 DeepSeek 密钥才能启动，所以这次没有用它实际启动服务器。直接通过 stdio 从其他文件夹启动时，服务器只在 `NESTBOLT_WORKSPACE` 内读写文件。

详见[智能体接口文档](https://github.com/skulitom/Nestbolt/blob/main/docs/AGENT_INTERFACE.md)（英文）。

## 许可

Nestbolt 采用 [MIT](https://github.com/skulitom/Nestbolt/blob/main/LICENSE) 许可。jagua-rs 是未经修改的 MPL-2.0 依赖；`crates/core/src/separate.rs` 中的分离器改编自 Sparrow（MIT）。
