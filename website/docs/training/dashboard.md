---
title: 数据视图与手动记录
---

# 数据视图与手动记录

在桌面端切换至「训练」空间后，顶部工具栏提供**总览**、**成长**、**比赛日历**、**提交**、**题解**和**待做**六个子视图，以及「同步」与「记一题」快捷操作；所有核心指标与记录能力也均通过 `xcpc training` CLI 和 MCP 工具完整暴露。

![XCPC Workstation 训练看板总览界面](../assets/images/training.png)

---

## 六个子视图

### 1. 总览（Overview）

总览是一张全景仪表盘，自上而下依次为：**头部 → 进度带 → 热力图 → 难度与标签 → OJ 区**（先跨平台统一数据、后各 OJ 数据；从近期到长期）。各分区之间只用留白分隔。

- **头部**：居中排列的三列「**过题**（累计，副行「近 30 天 +N」）/ **连续**（N 天，副行「最长 N 天」）/ **今日**（过题数，副行「N 次提交」）」。口径固定，不受时间窗口影响；数值为 0 时与其他数字同样显示。
- **进度带**：「**点亮** x / y + 进度条」打开技能树（定位到下一个待点亮节点）；「**下一题** 题号 题名 知识点」直接打开该题的 OJ 页面；「**成就** x / y + 最近解锁」打开成就页。
- **过去一年热力图**：截至今日的近 52–53 周网格，每周从周一开始；颜色按本人过去一年活跃日题量的 P25 / P50 / P75 自适应分档，图例为「少 → 多」。读数行默认显示今天，悬停或点击某天时切换为该天（`过题 N，最难：<平台> <原生难度>`）。
- **难度与标签**：节标题右侧的时间窗口「**近 90 天 `90d`** / **近一年 `year`** / **全部 `all`**」（默认全部）**只作用于难度分布柱与标签表**。
  - **难度**：子标题右侧切换平台（只列出有难度数据的平台），按平台原生口径展示。`rating` 型平台（Codeforces、AtCoder 等）统一按 `<1200 / 1200–1599 / 1600–1999 / 2000–2399 / 2400–2799 / 2800+` 分档，`tiers` 型平台（如洛谷）按插件声明的原生等级分档；分布柱为单一品牌色，长度只表示数量。下方趋势图按月取点，每个点统计**近 6 个月**内过题的**中位数与 P25–P75 色带**，曲线连续平滑，固定展示全部历史，悬停时显示读数。
  - **标签**：跨平台统计各标签的过题数，标签名优先使用内置中文名，其次使用技能树别名；列表与左侧难度区等高，在内部滚动查看全部标签。
  - **点击任意难度柱或标签行**，都会带着对应筛选条件跳转到「提交」视图。
- **OJ 区**：每个有 Rating 的平台一个指标标签页（段位色点 + 平台名 / 当前 Rating / 最高 Rating，按当前 Rating 降序）；下方为所选平台的 Rating 曲线，横轴为真实时间，纵轴刻度标在插件 `[rating]` 声明的段位分数线上，悬停或点击可查看单场比赛的名称、排名与涨跌。没有任何平台有 Rating 时整个区域不显示。

### 2. 成长（Progression）

基于全量历史训练数据（不受总览页时间窗口影响）派生，提供**算法技能树**（10 领域 110 节点、统一 0–100 熟练度与单一口径）、**三层题单**（内置 SFOI 洛谷综合题单 + 插件题单 + 工作区题单）与 **43 项里程碑成就**。

完整说明、工作区自定义（`training/progression.toml`）与相关 CLI 用法，请参阅独立章节：[成长：技能树、题单与成就](./progression.md)。

### 3. 比赛日历（Contests）

聚合所有已启用 `oj_source` 插件同步到的赛程，按本地时间自动分组为**今天**、**本周**、**以后**（开启「显示已结束」开关后追加**已结束**分组）：

- 进行中的比赛实时显示剩余时间，未开始比赛显示倒计时与开赛时间；
- 存在多个平台时自动显示平台筛选条；
- 点击整行可直接在系统默认浏览器中打开对应比赛页面。

### 4. 提交检索与一键收入题库（Submissions）

集中检索 `oj_sync.db` 中的外部提交与本地记录，工具栏收拢为单行，默认按提交时间倒序展示。每条记录占一行：灰色题号列（如 `CF 165D`、`AT agc079_d`、`LG P5594`）、题名、同行标签（按技能树别名显示，匹配不上时显示 OJ 原文）、原生难度（色点 + 数字）、结果与时间（同一年内省略年份）：

- **两种模式**：
  - **按提交（Raw）**：按提交时间倒序查看全部提交明细；
  - **按题目（By Problem）**：按 `(platform, problem_key)` 聚合，显示最新状态、总尝试次数与是否已通过。
- **单行筛选工具栏**：提供自由文本搜索（题号、标题、比赛 ID）、平台下拉、结果下拉（全部 / 通过 / 未通过）以及从总览页下钻带入的标签筛选；仅当选定单一平台时出现难度筛选（`rating` 型平台使用上述统一分档，`tiers` 型平台使用原生档位）（桌面端不暴露优先级排序或单题覆写入口，如需按 `effective_priority` 排序或筛选未过题可使用下方 `xcpc training submissions` CLI）。
- **一键收入题库**：悬停任意未入库的外部题目即可点击收入当前工作区题库。Core 会按 `[[source]]` 自动去重，将平台原生难度写入 `[[source]].difficulty`（评分制写数值字符串，分档制写档位名如 `"入门"`，不再写入顶层 `rating`，留给出题人自填），从 `oj_sync.db` 补全标题与标签（优先采用插件 `[oj].slug_prefix` 生成建议 ID），并调用对应插件的 `fetchProblem` 自动将题面正文（`statement.md`，同时将站内相对链接改写为来源站绝对地址）与样例（`samples/01.in`、`01.ans` 等）原子落盘（离线或遇反爬时静默降级为仅写入元数据），同时在提示条中提供一键跳转到出版工作室「题解」标签页的入口；已在题库中的题目会直接显示「已在题库」与「打开」入口。

### 5. 题解聚合（Editorials）

左右分栏展示当前工作区所有包含非空 `editorial.md` 的题目，方便赛前复盘与专题复习：

- **左侧列表**：支持按关键词（题目 ID、标题、标签、题解摘要）、算法标签和难度区间筛选；
- **右侧预览**：选中条目后即时渲染该题目的 Typst 题解预览（`book = "editorial"`），点击编辑按钮可直接跳转至出版工作室修改 `editorial.md`。

---

### 6. 待做（To Do）

点击「添加待做」后，可输入题名、粘贴原题链接，或从当前工作区的题库中选择题目。列表展示题名、题号、平台、已有难度和标签，以及添加日期。点击题名打开原题网页，工作区独有的题目会打开本地题面。

状态会结合已同步的 OJ 提交和本地训练记录更新。已通过的题显示 **AC**，有明确的失败结果时显示「未通过」，只有尝试记录时显示「尝试过」，新题显示「未尝试」。每个工作区把名单保存在 `training/todo.toml`，移除按钮只删除这条待做记录。

## 手动记录与 `training/logs.jsonl`

对于非同步平台（如校内 OJ、洛谷、线下模拟赛、纸面推导）或需要手动标注补题状态（如将外部 AC 标记为 `upsolved`、将题库题目加入 `todo`）的场景，可以通过桌面端右上角**「记一题」**弹窗或 CLI 追加记录到工作区的 `training/logs.jsonl` 中。

在桌面端「记一题」弹窗中，支持三种录入方式：

1. **关联已有题库题目**：输入关键词实时检索当前工作区题目并标记状态；
2. **粘贴外部题目链接**：自动调用已启用插件离线解析平台与题号，并从 `oj_sync.db` 补全元信息；
3. **自由填写独立记录**：直接填写标题、可选难度 Rating、标签、日期与简短备注，无需先在题库建题；若选择**「保存并写题解」**，会自动在题库中创建或关联题目并打开题解编辑器。

---

## `xcpc training` 命令行用法

`xcpc training` 提供 11 个子命令，均支持全局 `--json` 参数输出结构化 JSON，便于脚本统计或外部集成。本页列出数据视图、手动记录与优先级管理相关的 7 个子命令；技能树、题单与成就相关的 4 个子命令（`progression` / `skill-set` / `domain-set` / `sheets`）见 [成长：技能树、题单与成就](./progression.md)。

### `xcpc training status` — 修改工作区题目的训练状态

为当前工作区已有题目追加一条状态变更记录到 `training/logs.jsonl`，并输出合并外部同步后的最新派生状态。

```bash
# 标记题库中的题目为已补题 / 待做 / 已尝试 / 通过
xcpc training status cf-1999a upsolved
xcpc training status tree-dp todo

# 清除该题目的手动状态覆盖（恢复为纯外部同步状态或 none）
xcpc training status cf-1999a clear
```

可选状态值：`todo`、`attempted`、`ac`、`upsolved`、`clear`。

### `xcpc training log` — 记录手动训练条目

支持为工作区题目标记状态，或记录一条独立的外站/线下训练条目；支持 `--create-in-library` 同步收入题库。

```bash
# 记录一条独立的外站/线下刷题条目
xcpc training log \
  --title "P3805 manacher" \
  --platform luogu \
  --rating 1800 \
  --tags string,manacher \
  --status ac \
  --note "注意边界哨兵字符"

# 通过外站链接记录并同步收入当前工作区题库
xcpc training log \
  --url "https://codeforces.com/problemset/problem/1999/A" \
  --status upsolved \
  --create-in-library

# 为工作区已有题目指定历史时间记录状态（RFC 3339）
xcpc training log --problem cf-1999a --status ac --at "2026-11-20T14:30:00Z"
```

常用选项：

| 选项 | 说明 |
| :--- | :--- |
| `--problem <ID>` | 关联工作区已有题目 ID（独立记录时省略） |
| `--title <TITLE>` | 题目标题（独立记录必填，除非可从 `--url` 或 `--problem` 解析） |
| `--status <STATUS>` | 训练状态：`ac`（默认）、`upsolved`、`attempted`、`todo`、`clear` |
| `--rating <INT>` | 统一难度 Rating |
| `--tags <T1,T2>` | 逗号分隔的标签列表 |
| `--platform <NAME>` | 平台标识（如 `codeforces`、`luogu`、`local`） |
| `--url <URL>` | 外部题目链接（已启用插件可识别时自动离线解析） |
| `--at <RFC3339>` | 记录时间戳（默认当前 UTC 时间） |
| `--note <TEXT>` | 简短备注 |
| `--create-in-library` | 同时在工作区题库中创建或关联对应题目 |

### `xcpc training dashboard` — 查看训练看板指标

输出各平台账号概况、KPI、连续活跃天数、热力图数据、Rating 曲线（全部历史）、按月难度趋势（每月取近 6 个月滚动窗口的中位数与 P25–P75，全部历史）、统一难度分档与标签分布。

```bash
# 默认查看全量时间窗
xcpc training dashboard

# 查看近 90 天指标，并仅统计 Rating >= 1900 的标签分布（JSON 输出）
xcpc training dashboard --window 90d --min-rating 1900 --json

# 指定热力图统计年份
xcpc training dashboard --year 2026
```

- `--window <30d|90d|year|all>`：统计时间窗（默认 `all`；`year` 为近 365 天），作用于窗口内过题统计、难度分档与标签分布。
- `--year <YYYY>`：热力图自然年（默认当年）。
- `--min-rating <INT>`：标签分布的最低统一 Rating 过滤阈值。

### `xcpc training contests` — 查询比赛日历

```bash
# 查看近期与进行中的全部平台比赛
xcpc training contests

# 仅查看 AtCoder 比赛并包含已结束赛程
xcpc training contests --platform atcoder --all
```

### `xcpc training submissions` — 检索提交记录

```bash
# 按题去重，仅列出未通过的 Codeforces 1600–2100 分题目
xcpc training submissions \
  --by-problem \
  --unsolved \
  --platform codeforces \
  --min-rating 1600 \
  --max-rating 2100

# 按标签、结果与关键词检索，并按跨平台优先级降序排序
xcpc training submissions --tag dp --verdict AC --search "tree" --sort-by priority_desc --limit 50 --offset 0 --json
```

常用选项：`--by-problem`、`--unsolved`、`--platform <ID>`、`--verdict <V>`、`--min-rating <INT>`、`--max-rating <INT>`、`--tag <TAG>`、`--search <TEXT>`、`--sort-by <submitted_at|priority_desc|priority_asc>`、`--limit <N>`（默认 `100`）、`--offset <N>`（默认 `0`）。

### `xcpc training editorials` — 检索工作区题解

列出当前工作区中所有包含非空 `editorial.md` 的题目及其摘要：

```bash
# 检索带有 dp 标签且难度 >= 1800 的题解
xcpc training editorials --tag dp --min-rating 1800

# 按关键词检索（匹配题目 ID、标题、标签与题解摘要）
xcpc training editorials --search "斜率优化" --max-rating 2400 --json
```

### `xcpc training priority` — 管理平台默认优先级与单题优先级覆写

查看各 `oj_source` 平台的原生 `[difficulty]` / `[rating]` / `[oj]` 声明，调整平台级默认优先级（写入 `<dataDir>/sync_config.json`）或设置单题优先级覆写（写入 `<dataDir>/oj_sync.db`，绝不写入工作区内容文件；写操作受 `--read-only` 拦截）。该能力面向 Core / CLI / MCP 的跨平台排序键与成就难度阈值判定，桌面端不提供对应的优先级配置界面：

```bash
# 查看已发现 OJ 平台的原生难度声明与当前平台级覆写
xcpc training priority platforms
xcpc training priority platforms --json

# 调整离散分档平台的档位权重，或为连续评分平台设置整体偏移量
xcpc training priority set-platform luogu --tier 5=2100 --tier 6=2450
xcpc training priority set-platform atcoder --offset 200
xcpc training priority reset-platform atcoder

# 查看、设置与清除单题优先级覆写
xcpc training priority list --platform luogu
xcpc training priority set luogu P1001 900
xcpc training priority reset luogu P1001
```
