---
title: 成长：技能树、题单与成就
---

# 成长：技能树、题单与成就

在桌面端切换至「训练 → 成长」后，内容区顶部的次级标签行提供**技能树**、**题单**与**成就**三个子页。成长体系基于**全量历史训练数据**（`oj_sync.db`、工作区题库、`training/logs.jsonl` 与已验证算法模板）统一派生，不受总览页时间窗口影响，且所有核心能力均通过 `xcpc training` CLI 与 MCP 工具完整暴露。

![XCPC Workstation 成长视图：算法技能树 DAG 画布、领域进度栏与节点检查器](../assets/images/progression.png)

---

## 算法技能树（Skill Tree）

内置基于 StudyingFather 洛谷综合题单目录重构的 `builtin:xcpc-default` **10 大领域 × 110 节点**横向 DAG 图谱，覆盖从入门基础到计算几何的完整算法脉络。

### 统一 0–100 熟练度模型与单一口径

- **零 Rating 依赖的双路径计分**：
  - **路径 A（题单章节驱动）**：当节点绑定了题单章节时，按章节内必做/选做题目的完成度计算熟练度；
  - **路径 B（跨平台标签累积）**：按全平台已通过题目的算法标签累积计算熟练度；
  - 两条路径取较高值，并叠加关联的已验证**算法模板**（`snippets/`）所提供的 `+15` 加分，最终映射为 **5 档熟练度**：未接触（`untouched`）/ 学习中（`learning`）/ **入门（`novice`）/ 熟悉（`familiar`）/ 熟练（`proficient`）**。
- **全局统一的点亮与熟练口径**：实绩达标、由下游知识点（≥ 熟悉）自动反推得到的「熟练」，以及手动标记的「熟练」，在技能树画布、领域导航栏、总览进度带与里程碑成就中采用**同一套统计口径**，统一计入点亮与熟练计数。
- **信息分层**：领域栏顶部与总览进度带统一展示「点亮 x / 110」与进度条；画布节点卡仅以名称与熟练度条表达档位，来源说明（「做过 N 题」「由「X」推断」「手动标记」）仅在右侧检查器中展示。

### 推荐题目与手动覆写

- **领域与节点推荐**：在右侧检查器未选中具体节点时，列出当前领域最多 3 道具体推荐题目（`recommended_problems`）；选中节点时展示其前置依赖、关联题单章节、已验证算法模板与推荐练习题。
- **按平台练习**：使用技能树上方的「洛谷 / CF / AtCoder」切换练习平台。右侧检查器只显示当前平台的专项练习、领域推荐与最近通过的题目。专项练习会显示实绩进度，原有题单章节仍按各自的要求计算熟练度。
- **单节点与领域批量标记**：通过单节点或领域检查器的 `⋯` 菜单，可将节点标为「学习中 / 熟练」，或使用**「把本领域标为熟练」**批量标记，亦随时可**「恢复自动」**。
- **零污染原子落盘**：所有手动状态覆写原子写入工作区 `training/skill-states.toml`（同步记录 RFC 3339 `marked_at` 时间戳），绝不修改任何 `problem.toml`。

---

## 题单（Problem Sheets）

题单页采用统一的三层来源架构，按优先级自低向高合并：

1. **内置题单 `builtin:sfoi-luogu`**：改编自 **StudyingFather** 整理维护的 [SFOI-Team/luogu-problem-list](https://github.com/SFOI-Team/luogu-problem-list) v2.0，共 110 节 725 题，遵循 [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/deed.zh) 与 [SATA](https://github.com/zTrix/sata-license) 协议共享；页面底部与 CLI 均完整展示原作者署名、博客链接与许可声明。
2. **插件题单（`training_pack`）**：由已安装的纯声明式 `training_pack` 插件提供的专题题单。
3. **工作区可编辑题单（`training/sheets/*.toml`）**：存放在当前工作区并纳入 Git 管理的个人或队内题单；同名 ID 自动覆写低优先级来源。

### 计数口径与交互

- **纯实绩计数**：题单左栏、章节头与总进度统一按**「已过题数 / 题数」**计数（不跟随技能树下游推断）。
- **运行时 AC 派生**：每道题目的通过状态自动由 `oj_sync.db`、工作区题库与 `training/logs.jsonl` 合并派生，绝不将个人进度写入 `training/sheets/*.toml`。
- **高效练习闭环**：点击题名打开原题网页，仅有工作区副本时打开本地题面。点击题名旁的加号才将题目添加到本地题库。条目行同时支持查看平台难度和一键标记或撤销 AC。

---

## 里程碑成就（Achievements）

内置 **43 项**声明式成就，基于 **27 种声明式指标原语**构建：

- **20 项 4 阶实绩勋章**（铜 I / 银 II / 金 III / 满阶 IV 双圈）：覆盖刷题总量、连续活跃天数、高难突破、多平台涉猎、单域精通、题单完成度与算法模板沉淀；
- **15 项显式高光里程碑**与 **8 项隐藏彩蛋**（含 3 项题单进度成就）；
- **确定性日期回溯**：按全量提交、题单记录、推断/手动标记时间戳（`marked_at`）与工作区产物时间确定性回溯真实达成日期与触发题目；
- **跨平台难度阈值**：涉及高难阈值（如 1600+ / 1800+ / 2000+ / 2400+）的成就按插件 `effective_priority` 跨平台统一判定（描述中注明「相当于 CF xxxx+」）。

---

## 工作区自定义（`training/progression.toml`）

无需编写插件，在工作区新建 `training/progression.toml` 即可切换至插件预设、禁用内置或插件题单、补充个人常用标签别名，或在基底图谱上叠加自定义节点与声明式成就：

```toml
# 切换至已安装 training_pack 插件提供的预设（省略时默认 "builtin:xcpc-default"）
preset = "plugin:my-training-pack/icpc-sprint"

# 可选：禁用内置或插件题单（隐藏且不参与熟练度/推荐/成就计算）
disabled_sheets = ["builtin:sfoi-luogu"]

# 为已有节点追加自定义标签别名，匹配题库或外部 OJ 的细粒度标签
[tag_aliases]
segtree = ["segment-tree", "zkw-segtree"]

# 在基底图谱上叠加自定义节点
[[nodes]]
id = "slope-trick"
domain = "dp"
name = { zh = "斜率维护（Slope Trick）", en = "Slope Trick" }
prereqs = ["dp-cht"]
tags = ["slope-trick"]
```

完整配置字段与 27 种声明式成就指标说明，请参阅 [训练成长包插件](../plugins/training-packs.md) 与 [配置文件速查](../reference/workspace-files.md)。

---

## 成长相关 CLI 命令

以下子命令均隶属 `xcpc training`，支持全局 `--json` 输出；写操作均受 `--read-only` 门禁保护。

### `xcpc training progression` — 查看技能树、题单与成就进度

计算并输出全量历史技能树 0–100 熟练度、具体推荐题目（`recommended_problems`）、激活题单进度、已关联算法模板与全部成就进度及回溯达成日期：

```bash
# 查看当前工作区激活预设的成长进度
xcpc training progression

# 临时指定预设图谱并输出 JSON
xcpc training progression --preset builtin:xcpc-default --json
```

### `xcpc training skill-set` — 设置或清除单个技能节点状态

原子写入工作区 `training/skill-states.toml`（同步记录 `marked_at`）并输出更新后的节点派生状态：

```bash
# 将指定节点标记为学习中或熟练
xcpc training skill-set dsu proficient
xcpc training skill-set bbst learning

# 恢复为自动推导
xcpc training skill-set bbst auto
```

### `xcpc training domain-set` — 批量设置或清除整个领域状态

对指定算法领域下所有尚未达到目标状态的节点批量写入手动覆写，或清除该领域全部手动覆写（原子更新 `training/skill-states.toml`）：

```bash
# 将整个领域标记为熟练
xcpc training domain-set intro proficient

# 清除该领域的全部手动覆写，恢复为自动推导
xcpc training domain-set intro auto
```

### `xcpc training sheets` — 浏览与管理训练题单

查看内置、插件与工作区题单的完成进度及归属许可信息，或在工作区 `training/sheets/` 下创建与追加自定义题单：

```bash
# 列出全部激活题单（含来源、完成度与署名摘要）
xcpc training sheets list
xcpc training sheets list --json

# 查看指定题单的章节、题目 AC 状态与完整署名/许可信息
xcpc training sheets show builtin:sfoi-luogu

# 新建工作区题单并追加题目条目
xcpc training sheets create my-dp-sprint --name "动态规划专项" --name-en "DP Sprint"
xcpc training sheets add-item my-dp-sprint linear-dp \
  --platform luogu \
  --problem-key P1020 \
  --title "导弹拦截" \
  --url "https://www.luogu.com.cn/problem/P1020"
```

---

## 下一步

- 查看总览仪表盘、比赛日历、提交检索与手动记录：[数据视图与手动记录](./dashboard.md)
- 打包分发自定义技能树预设、题单与成就包：[训练成长包插件](../plugins/training-packs.md)
