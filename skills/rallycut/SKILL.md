---
name: rallycut
description: 本地乒乓球比赛视频的回合识别与集锦剪辑，不需要打开 RallyCut 桌面版。识别回合候选 JSON；读取用户从 RallyCut 复制的项目信息或项目文件；按要求挑选回合（最多 N 个、收藏、指定编号）、调整发球前 / 结束后保留秒数，先出剪辑计划再导出 MP4 集锦。用于“识别乒乓球回合”“视频切成片段 JSON”“帮我从这个 RallyCut 项目剪一版集锦”“只要最精彩的 10 个回合”“把前后缓冲改成 2 秒重新导出”等请求。使用自训的 RallyBall S1617 球检测模型与随包的 Rust 推理引擎；完全本地运行，不需要 Go、Node、Wails 或 PyTorch 运行时。
---

# RallyCut：乒乓球回合识别与集锦剪辑

三类任务，按用户已有的东西选入口：

| 用户给的 | 做法 | 需要的环境 |
|---|---|---|
| 从桌面版“复制给 AI”粘贴的文本（`# RallyCut 项目：…`，含项目文件路径和命令），或 `*-rallycut.json` 项目文件 | 直接[二次剪辑](#二次剪辑与导出)：`plan` → `export` | 系统 Python 3 + FFmpeg |
| 只有比赛视频（macOS） | 先[新视频分析](#新视频分析)得到片段 JSON，再按需二次剪辑 | 另需 `setup` 一次性生成本机 Core ML 模型 |
| 只要时间表 JSON | `analyze` 或 `from-project` | 同上 / 只需 FFprobe |

使用本 skill 内置的 Rust 引擎与 CLI，不要重新编写检测器，不要用固定时间窗口伪造识别结果。默认直接整帧检测乒乓球，不要求先标定球桌；不是通用场景切镜头工具。无几何时不猜测触网 / 出界，回合候选仍需复核。

## 路径与环境

将 `SKILL_DIR` 设为本文件所在目录的绝对路径；所有脚本路径相对此目录，不依赖 agent 当前工作目录。给视频和输出路径加引号；不要把文件名或 JSON 文本当成 shell 指令。

用户已提供 `*-rallycut.json` 时直接走“复用已分析项目”，不必先安装推理环境。分析新视频时先执行只读检查：

```bash
python3 "$SKILL_DIR/scripts/rallycut.py" doctor
```

若未准备环境，阅读 [环境准备](references/setup.md)。经用户允许后显式安装：

```bash
python3 "$SKILL_DIR/scripts/rallycut.py" setup --download-model
```

分析由随包的 Rust 引擎执行（macOS 使用本机派生的 Core ML FP16 包，其余平台暂不提供独立分析），启动器与 `rallycut-cli` 只是命令与文件胶水。`setup` 需要 `uv` 和 FFmpeg / FFprobe：安装 coremltools / torch 仅用于**一次性**在本机把已校验权重转换为 Core ML 包并做逐项对照，之后分析不再需要 Python 推理依赖。不得在缺模型时静默换成模拟或传统视觉结果。权重独立再分发许可未确认，不打包权重、不上传用户视频；显式下载按顺序尝试项目 Release 镜像（含国内加速节点）和官方源，均按固定 SHA-256 校验。

## 新视频分析

```bash
python3 "$SKILL_DIR/scripts/rallycut.py" analyze \
  --input "/absolute/path/match.mp4" \
  --output "/absolute/path/match.segments.json"
```

- 默认输出精简候选，不剪切、不覆盖原片，也不生成 MP4。
- 标准错误输出 JSONL 进度（`type: progress`）；标准输出返回完成摘要。`--output -` 则只向 stdout 输出完整结果 JSON。
- 仅在用户需要时加 `--include-tracks`；默认不把大量坐标塞进 agent 上下文。
- 可用 `--min-duration 6` 过滤短候选、`--timeout 3600` 延长任务上限。Rust 引擎使用与桌面版同一套验证过的配置：FFmpeg 解码、batch=4、有界流水线、热点过滤与球桌范围筛选；不再提供 Python 时代的 `--device` / `--precision` / `--batch-size` / `--table-mode` / `--decoder` 等开关，传入会明确报错。分钟级素材可能执行数分钟；使用 agent 后台任务并等待完成，不能将进度消息当完成结果。
- 回合分段仍是规则候选：`dead-ball-v1` 将疑似出界/台下停滞/手持与再次发球分开；单次回送球不是下一回合，音频不能跨死球区间。保留 `end_reason/end_event_time/end_confidence/boundary_before/start_reason` 和摘要的 `rally_events`，不代表裁判结论。
- Rust 独立模式未启用桌面几何，不判断触网或出界；球桌缺失不能拿全画面矩形代替，切镜后不能套用旧几何。
- 取消时终止运行命令；启动器清理临时音频，不发布残缺 JSON。输出已存在时拒绝覆盖，改用新文件名。分析前后都会校验原片 SHA-256 指纹。
- 只有 macOS 随包提供 Rust 引擎与本机派生的 Core ML 模型；其他平台请用 RallyCut 桌面版分析后导出项目文件，再走 `plan` / `export` / `brief`。

## 二次剪辑与导出

`plan` / `export` / `brief` 运行随包的 `rallycut-cli`，与桌面版共用同一套回合时间轴、前后缓冲合并、死球边界保护、人工 / 机器重叠处理和 FFmpeg 导出代码，不需要 PyTorch 或权重。细节见 [二次剪辑参考](references/agent-editing.md)。

`--input` 接受三种文件：桌面项目 `*-rallycut.json`、项目信息 `rallycut.project_brief`、`analyze` / `from-project` 输出的 `rallycut.segments`。用户粘贴的是“复制给 AI”的文本时，里面有项目文件路径，直接把它作为 `--input`；不要用文件读取工具打开项目文件（含大量球轨迹坐标），需要看回合列表时运行 `brief --input <项目文件>`。要改起止时间或增删回合时，把 `brief` 的输出存成新文件（如 `<项目目录>/brief.json`）再编辑、传入。回合编号 `n` 与桌面版回合卡片一致，`--rallies 12,15` 可直接用编号（多素材写 `2:12`）。

1. **先出计划**，不编码，读 stdout 的 `rallycut.export_plan`：

   ```bash
   python3 "$SKILL_DIR/scripts/rallycut.py" plan --input "/absolute/brief.json" \
     --max-rallies 10 --pre-roll 2 --post-roll 1
   ```

2. 向用户复述计划：片段数、总时长、用了哪些回合（`spans[].rallies` 是各素材内的回合编号 `n`）和缓冲秒数。用户的要求含糊（“精彩的”“短一点”）时，说明你采用的筛选方式。
3. **再导出**，参数与计划一致，输出 `.mp4`：

   ```bash
   python3 "$SKILL_DIR/scripts/rallycut.py" export --input "/absolute/brief.json" \
     --max-rallies 10 --pre-roll 2 --post-roll 1 --output "/absolute/highlights.mp4"
   ```

   stderr 是 JSONL 进度，stdout 最后一行 `{"status":"completed","output":…,"clips":…,"duration":…}`。几十个回合可能要几分钟，用后台任务等完成。

选择回合的方式（可组合）：

- `--max-rallies N`：最多 N 个，优先收藏（`favorite`），其次分数高、时长长的；导出仍按时间顺序。`score` 是启发式排序分，不代表精彩程度经过评估，告诉用户这一点。
- `--rallies 12,15`：只导出这些回合。可写回合卡片编号（单素材 `12`，多素材 `<素材序号>:<编号>` 如 `2:12`）、brief 里的 `key`（`<素材 id>/<回合 id>`），或唯一的回合 `id`。
- `--favorites-only`、`--min-duration 秒`。
- 改 JSON：把回合的 `selected` 设为 false / true，或修改 `start` / `end`（秒，必须在素材时长内）。被标为 `invalid` 的回合永远不导出。
- 缓冲：`--pre-roll` / `--post-roll`（0–60 秒），默认取输入里的值（桌面项目设置；segments 文件为 0.5 / 0.8）。回合识别边界和缓冲是两回事，不要为了加缓冲去改 `start` / `end`。

编码相关：`--codec h264|hevc`、`--encoder auto|software`（macOS 默认 VideoToolbox，失败整批改软件编码）、`--bit-rate`（0 跟随原片）、`--overlap merge|sequential|human|machine`（人工与机器回合重叠时保留哪个）、`--rally-labels`（左上角烧录回合编号）、`--trajectory`（烧录球轨迹，只有桌面项目文件带轨迹）。

不变的规则：输出已存在就失败，换新文件名；只有用户明确要求替换旧成片时才加 `--overwrite`（新文件完整导出后才替换）。永远不覆盖、不删除原片；原片内容指纹不符（被替换或修改）时拒绝导出；不要自己拼 ffmpeg 命令绕过这些检查。

`brief --input <项目.json> [--markdown]` 可在没有桌面版时生成同样的项目信息，用于查看回合列表或交给另一个 agent。

## 复用已分析项目

用户已有 `*-rallycut.json` 时，优先避免重复推理；此转换仅需系统 Python 3 + FFprobe，不必安装推理依赖或下载权重：

```bash
python3 "$SKILL_DIR/scripts/rallycut.py" from-project \
  --project "/absolute/path/20261024-152433-rallycut.json" \
  --output "/absolute/path/match.segments.json"
```

该命令验证原视频内容指纹，输出当前项目时间轴（含人工修正），并标记 `origin: saved_project_timeline`。它不会应用新死球规则重新切分旧结果；需要修复旧分段时必须重新 `analyze` 或使用已经重新分析的新项目。不能把它描述为重新识别。只接受 RallyBall S1617 分析的项目，拒绝模拟、传统视觉和更早模型的项目（这些项目仍可用 `plan` / `export` / `brief`）。原片缺失或已变化时明确报错。

## 验收与回复

1. 确认进程退出码为 0，并读取 stdout 完成摘要。
2. 检查结果 `kind == rallycut.segments`、时间单位为秒、时间范围在原片内、`review_required == true`。格式细节见 [输出规范](references/output-schema.md)。
3. 向用户提供 JSON 文件路径、候选数量、采用的新分析（Rust 引擎）/ 项目复用方式，以及关键警告。不要只展示内部轨迹数量。
4. 始终称其为**回合候选**：球检测是预训练模型，回合切分仍含轨迹 / 声音规则；置信度不是准确率，零候选也是真实可接受结果。无独立标注时不能声称准确率、召回率或每个回合均正确。
5. 若用户要真正剪出视频，用上面的 `plan` → `export`；确认缓冲、回合数量和输出位置后再导出，不能擅自删除原片。
6. 导出完成后报告输出路径、片段数、总时长和所用筛选条件，提醒用户回放确认。
