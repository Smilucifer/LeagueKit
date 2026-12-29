---
version: alpha
name: Obsidian Gilded Blueprint
description: LeagueKit v2 desktop design system anchored in warm obsidian charcoal surfaces, 1px gilded chamfered brass architecture, and high-density Swiss tactical match telemetry.
---

# LeagueKit v2 — Obsidian Gilded Blueprint（暗曜鎏金蓝图）

## Overview

**Obsidian Gilded Blueprint（暗曜鎏金蓝图）** 是 LeagueKit v2 Windows 桌面客户端（Tauri + Vue 3）的唯一权威视觉规范，严格对齐 Stitch Canvas 融合定稿源码 `scratch/stitch-concepts/screens/hybrid-obsidian-hextech/ObsidianHextechMatchHistory.html`。体系抛弃了传统电竞客户端的高饱和霓虹涂装与通用 SaaS 的大圆角泡泡卡片，锚定三类具体的视觉参照物：

1. **暗曜鎏金典藏工坊（Obsidian & Gilded Brass Craft）**：以低眩光的黑曜石暖炭阶梯（`#0B0A09` → `#0E0C0A` → `#13110F` → `#191613` → `#221E19`）托底，用 `1px` `135deg` 鎏金渐变外包边（`.gilded-frame` / `.gilded-frame-gold`）、三级 45° 几何切角（`14px` / `10px` / `6px`）与 `6px` 45° 旋转菱形鎏金铆钉确立工坊器物感，长时间夜战海斗（ARAM: Mayhem）与排位复盘不刺眼、不发灰。
2. **左侧导航 + 顶部实用栏的高密度战情桌（Dense Tactical Dossier Shell）**：采用 `178px` 左侧暗曜鎏金导航栏 + `46px` 顶部实用顶栏构成常驻骨架；战绩主屏由「上全幅切角全景召唤师指挥横幅 + 中队列/视图/同步工具条 + 下 `7:3` 非对称双栏」组成，左栏承载带 4 格中文海克斯槽与完整 10 人双列名单的切角战绩卡，右栏由单张贯通切角诊断面板整合结构弱点、常用英雄与近期同队，0.5 秒内直达决策信息。
3. **铭文大字 + 工程数字双轨排印（Inscribed Serif & Tabular Telemetry）**：隐藏分（`2486`）、综合分（`7.82`）、单局分（`9.1`）与 `LEAGUEKIT` 品牌字标采用经典衬线体 `Cinzel` 确立典藏权重；胜率、KDA、LP、版本角标与 `5×2` / `101` 徽标采用硬朗工程体 `Rajdhani` / `Cascadia Mono`；所有中文叙事与 UI 采用 `Noto Sans SC`，全站强制 `tabular-nums` 等宽数字与防折行铁律。

### 适用范围与显式主题边界

- **本规范强制覆盖（Phase 1 桌面主窗口）**：`178px` 左侧导航栏、`46px` 顶部实用栏以及 4 大核心工作台——**战绩查询**（含车队化学反应矩阵子视图）、**本局对局（5×2）**、**海克斯数据（101）**、**覆盖层与设置**。
- **显式主题隔离（不纳入本色板覆盖）**：
  - **海斗年度报告（Annual Report）**：保持独立的「羊皮鎏金典藏弹窗」美学；本规范仅约束全景横幅右侧的典藏切角触发入口（`.gilded-frame-gold` + `.cta-gold-surface`）。
  - **局内 5 个透明覆盖层（In-Game Overlays）**：留待第二阶段专项统一（需结合 DXGI 桌面合成、click-through 鼠标穿透与游戏暗景对比度独立校准）。

## Colors

色板严格遵循「黑曜石暖炭七级基底（零 `backdrop-filter`） + 香槟鎏金/暗黄铜架构收口 + 温润象牙白与古羊皮字阶 + 全业务领域语义色隔离」原则。全站禁用纯黑 `#000000` 与纯白 `#FFFFFF`，所有前景色与承载表面组合均按 sRGB 相对亮度核算，满足 **WCAG AA >= 4.5:1** 对比度门槛。

### 暗曜基底阶梯（零毛玻璃）

- **`bg-obsidian` (`#0B0A09`)**：最底黑曜石画布底色、等级微标底色，以及高亮度鎏金/棱彩实心徽标（`MVP` / `SVP`）上的深色反色文字（与 `{colors.primary}` 对比度 10.03:1，与 `{colors.prismatic}` 对比度 7.49:1）。
- **`bg-chrome` (`#0E0C0A`)**：左侧 `178px` 导航栏与顶部 `46px` 实用顶栏的常驻壳层底色。
- **`surface-charcoal` (`#13110F`)**：主工作区核心容器表面，承载全幅全景召唤师横幅、胜局战绩卡、右侧贯通诊断面板、底部 LCU 实时状态卡及顶栏搜索与分段槽。
- **`surface-defeat` (`#141111`)**：败局战绩卡专用的微暖暗红底面，在不破坏暗曜整体沉稳度的前提下形成一眼可辨的败局气氛区分。
- **`surface-panel` (`#191613`)**：二级内嵌面，承载 5 列 KPI 小卡、筛选/同步次级按钮、装备与白银海克斯符文槽、常用英雄行、同队胜率卡及五档实力梯队徽标底槽。
- **`surface-elevated` (`#221E19`)**：进度条底轨（伤害条、结构弱点诊断条、半圆弧隐藏分仪表盘底轨）与抬升交互底面。
- **`surface-active` (`#241D13`)**：激活导航项、顶栏选中召唤师标签、当前选中队列芯片与「增量同步」主按钮的暗金沉底。
- **专用槽位底面**：`surface-prismatic` (`#1E132B`) 专用于棱彩海克斯符文槽底；`surface-gold-slot` (`#241B0B`) 专用于黄金海克斯符文槽底；`surface-cta` (`#2A2112`) 为年度报告典藏入口 `.cta-gold-surface` 渐变起始主色（与 `{colors.gold-bright}` 对比度 11.42:1）。

### 鎏金与黄铜架构色

- **`primary` (`#D8B46A`，源码映射 `gold`)**：香槟鎏金主强调与图标色，用于六边形品牌徽标、导航图标、菱形铆钉、半圆弧仪表盘主段与 `MVP` 实心底（搭配 `{colors.bg-obsidian}` 文字）。
- **`gold-bright` (`#F0D9A0`)**：亮鎏金高光色，专用于核心数值与高阶聚焦点——综合评分 `7.82`、单局评分 `9.1`、年度报告标题、10 人名单中的本人高亮昵称、激活态导航/标签文字（在 `{colors.surface-active}` 上对比度 12.00:1）。
- **`gold-dim` (`#9A7B42`)**：暗黄铜架构色，**严格限定为非文本装饰与边框色**——常规边框、分割线、`1px` 鎏金外包边中段渐变与仪表盘刻度虚线，禁止直接作为文字前景色。
- **`gold-deep` (`#785A28`)**：深古铜金，**严格限定为非文本装饰与边框色**——`.gilded-frame-gold` 切角包边渐变尾色与八角徽章内盾渐变尾色，禁止用于文字或图标前景。

### 文字层级

- **`text-ivory` (`#F5EFE6`)**：温润象牙白主文字，承载召唤师昵称、英雄名、隐藏分 `2486`、KDA 主数值、10 秒复盘核心摘要与重点标题（在 `{colors.surface-charcoal}` 上对比度 16.51:1）。
- **`text-parchment` (`#A99E8E`)**：古羊皮暖灰次级文字，承载非激活导航项、搜索占位符、对局时间戳、10 人名单队友/对手昵称、排位次级标签与诊断辅助说明（在 `{colors.surface-charcoal}` 上对比度 **7.15:1**，在 `{colors.surface-panel}` 上 **6.84:1**，在 `{colors.surface-elevated}` 上 **6.29:1**，全表面稳超 WCAG AA）。

### 领域业务语义色

- **胜负与阵营**：
  - `victory` (`#7AA2F7`)：宝蓝色，用于胜局 4px 左侧竖条、胜率 KPI 数值（7.15:1）、LCU 在线心跳圆点与长手消耗阵正向诊断条。
  - `victory-text` (`#93C5FD`)：高对比亮宝蓝，用于「胜利」标签、连胜/四杀微标与胜局「10秒复盘」徽标文字（10.45:1）。
  - `defeat` (`#D9778A`)：复古玫瑰绯红，用于败局 4px 左侧竖条、阵亡数字高亮与结构弱点告警条（在 `{colors.surface-defeat}` 上 6.21:1）。
  - `defeat-text` (`#FDA4AF`)：高对比玫瑰粉，用于「失败」标签与败局「10秒复盘」告警文字（9.93:1）。
  - `remake` (`#94A3B8`)：冷灰蓝，用于重开对局与无效样本标识（7.35:1）。
- **五档实力梯队**（均坐落于 `{colors.surface-panel}` 切角徽标槽，对比度均 > 7.1:1）：
  - `tier-s` (`#F0D9A0`)：`S · 大腿`
  - `tier-a` (`#52E0A8`)：`A · 上等马`
  - `tier-b` (`#7AA2F7`)：`B · 中等马`
  - `tier-c` (`#FDBA74`)：`C · 下等马`
  - `tier-d` (`#FDA4AF`)：`D · 混子`
- **海克斯三档稀有度**：
  - 棱彩：`prismatic` (`#C084FC`) 用于棱彩槽边框、`SVP` 实心徽标底（配 `{colors.bg-obsidian}` 文字，7.49:1）与图表点缀；`prismatic-text` (`#E9D5FF`) 用于槽底 `{colors.surface-prismatic}` (`#1E132B`) 上的符文图标与中文名（13.03:1）。
  - 黄金：`rarity-gold` (`#D8B46A`) 与 `{colors.gold-bright}` 配合槽底 `{colors.surface-gold-slot}` (`#241B0B`)（对比度 8.62:1）。
  - 白银：`rarity-silver` (`#A99E8E`) 配合槽底 `{colors.surface-panel}` (`#191613`)（对比度 6.84:1），中文标签可用 `{colors.text-ivory}` 进一步强化可读性。

```yaml
colors:
  bg-obsidian: "#0B0A09"
  bg-chrome: "#0E0C0A"
  surface-charcoal: "#13110F"
  surface-defeat: "#141111"
  surface-panel: "#191613"
  surface-elevated: "#221E19"
  surface-active: "#241D13"
  surface-prismatic: "#1E132B"
  surface-gold-slot: "#241B0B"
  surface-cta: "#2A2112"
  primary: "#D8B46A"
  gold-bright: "#F0D9A0"
  gold-dim: "#9A7B42"
  gold-deep: "#785A28"
  text-ivory: "#F5EFE6"
  text-parchment: "#A99E8E"
  victory: "#7AA2F7"
  victory-text: "#93C5FD"
  defeat: "#D9778A"
  defeat-text: "#FDA4AF"
  remake: "#94A3B8"
  tier-s: "#F0D9A0"
  tier-a: "#52E0A8"
  tier-b: "#7AA2F7"
  tier-c: "#FDBA74"
  tier-d: "#FDA4AF"
  prismatic: "#C084FC"
  prismatic-text: "#E9D5FF"
  rarity-gold: "#D8B46A"
  rarity-silver: "#A99E8E"
```

## Typography

排印体系面向 Windows 11 高分屏（100% / 125% / 150% DPI）构建三轨精密分工，兼顾典藏仪式感与高密度遥测扫视效率：

- **展示数字与品牌铭文轨道（Display）**：`Cinzel, "Noto Sans SC", Georgia, serif`。严格限定用于预估海斗隐藏分（`2486`）、近 20 场综合评分（`7.82`）、单局评分（`9.1` / `8.4` / `8.7`）与左上角 `LEAGUEKIT` 品牌字标；禁止滥用于正文或表格行。
- **精密数据与工程微标轨道（Tech / Telemetry）**：`Rajdhani, "Cascadia Mono", "Noto Sans SC", sans-serif`。专用于胜率百分比、KDA（`14/4/19`）、LP、伤害数值（`54.2k`）、召唤师编号（`#38492`）、版本角标（`v1.7.0 · 典藏版`）、连接标识（`WS · SGP`）与导航数量微标（`5×2`、`101`）。
- **正文与中文 UI 轨道（UI Sans）**：`"Noto Sans SC", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif`。承载所有中文导航、召唤师昵称、英雄名、海克斯中文名、10 秒复盘摘要、结构弱点说明与设置表单。
- **双铁律**：
  1. 全站所有数值、评分、百分比、场次与时间列必须同时声明 `font-variant-numeric: tabular-nums` 与 `font-feature-settings: "tnum" 1`，杜绝跨行错位与刷新抖动。
  2. 导航标签、召唤师标签、实力梯队徽标（`S · 大腿`）、英雄名、海克斯中文名、胜负状态、连胜标签与时间戳必须附加 `whitespace-nowrap`，严防孤字折行。

```yaml
typography:
  display-mmr:
    fontFamily: 'Cinzel, "Noto Sans SC", Georgia, serif'
    fontSize: 26px
    fontWeight: 700
    lineHeight: 1
    letterSpacing: 0em
    fontFeature: '"tnum" 1'
  display-score-lg:
    fontFamily: 'Cinzel, "Noto Sans SC", Georgia, serif'
    fontSize: 23px
    fontWeight: 700
    lineHeight: 1
    letterSpacing: 0em
    fontFeature: '"tnum" 1'
  display-score-card:
    fontFamily: 'Cinzel, "Noto Sans SC", Georgia, serif'
    fontSize: 20px
    fontWeight: 700
    lineHeight: 1
    letterSpacing: 0em
    fontFeature: '"tnum" 1'
  brand-wordmark:
    fontFamily: 'Cinzel, "Noto Sans SC", Georgia, serif'
    fontSize: 14px
    fontWeight: 700
    lineHeight: 1
    letterSpacing: 0.06em
  data-kpi:
    fontFamily: 'Rajdhani, "Cascadia Mono", "Noto Sans SC", sans-serif'
    fontSize: 16px
    fontWeight: 700
    lineHeight: 1.1
    letterSpacing: 0em
    fontFeature: '"tnum" 1'
  data-kda:
    fontFamily: 'Rajdhani, "Cascadia Mono", "Noto Sans SC", sans-serif'
    fontSize: 15px
    fontWeight: 700
    lineHeight: 1.1
    letterSpacing: 0em
    fontFeature: '"tnum" 1'
  data-meta:
    fontFamily: 'Rajdhani, "Cascadia Mono", "Noto Sans SC", sans-serif'
    fontSize: 12px
    fontWeight: 700
    lineHeight: 1.2
    letterSpacing: 0.02em
    fontFeature: '"tnum" 1'
  data-badge:
    fontFamily: 'Rajdhani, "Cascadia Mono", "Noto Sans SC", sans-serif'
    fontSize: 10px
    fontWeight: 700
    lineHeight: 1.1
    letterSpacing: 0.04em
    fontFeature: '"tnum" 1'
  headline-summoner:
    fontFamily: '"Noto Sans SC", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif'
    fontSize: 19px
    fontWeight: 700
    lineHeight: 1.2
    letterSpacing: 0.02em
  headline-champion:
    fontFamily: '"Noto Sans SC", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif'
    fontSize: 14px
    fontWeight: 700
    lineHeight: 1.25
    letterSpacing: 0em
  headline-section:
    fontFamily: '"Noto Sans SC", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif'
    fontSize: 13px
    fontWeight: 700
    lineHeight: 1.25
    letterSpacing: 0.04em
  body-ui:
    fontFamily: '"Noto Sans SC", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif'
    fontSize: 12px
    fontWeight: 600
    lineHeight: 1.35
    letterSpacing: 0em
  label-control:
    fontFamily: '"Noto Sans SC", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif'
    fontSize: 11px
    fontWeight: 600
    lineHeight: 1.2
    letterSpacing: 0em
  caption-micro:
    fontFamily: '"Noto Sans SC", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif'
    fontSize: 10px
    fontWeight: 500
    lineHeight: 1.25
    letterSpacing: 0em
```

## Layout

桌面主窗口以 `1500×900` 为标准设计基准（向下自适应至 `1280×800` 无横向溢出），采用 **「左常驻 `178px` 暗曜鎏金导航栏 + 右主壳层（顶 `46px` 实用顶栏 + 主工作区）」** 的固定外骨架，为四大工作台提供一致的定位锚点与稳定的肌肉记忆。

### 1. 常驻应用壳层

- **左侧 `178px` 暗曜鎏金导航栏（`sidebar-rail`）**：底色 `{colors.bg-chrome}`，右边界 `1px solid rgba(154, 123, 66, 0.30)`。
  - **顶部品牌区**：`32px` 六边形鎏金品牌徽标 + `LEAGUEKIT`（`Cinzel`）与 `v1.7.0 · 典藏版`（`Rajdhani`）。
  - **中部 4 大导航项**：`战绩查询`、`本局对局`（右侧 `5×2` 鎏金微标）、`海克斯数据`（右侧 `101` 象牙白微标）、`覆盖层与设置`。激活项使用 `6px` 切角、`{colors.surface-active}` 暗金底、`{colors.primary}` 边框与右侧 `6px` 旋转 45° 亮鎏金菱形锚点。
  - **底部 LCU 实时状态卡**：`6px` 切角 `{colors.surface-charcoal}` 容器，显示 `8px` `{colors.victory}` 在线圆点、状态文案（如 `大厅空闲`）、协议标识（`WS · SGP`）、当前绑定召唤师名与全局唤起快捷键（`侧栏 F6`）。
- **顶部 `46px` 实用顶栏（`topbar`）**：底色 `{colors.bg-chrome}`，底边界 `1px solid rgba(154, 123, 66, 0.30)`，兼任无边框窗口拖拽区。
  - **左侧**：多召唤师切换标签组（`{colors.surface-charcoal}` 切角槽内嵌激活态 `{colors.surface-active}` 标签，如 `雾里看花 #38492` / `深海蓝鲸 #1104`）+ 当前队列指示（`当前队列：海克斯大乱斗 · KIWI`）。
  - **右侧**：`200px` 切角全局搜索框（`搜索 昵称#编号...`）+ 暗黄铜竖分隔线 + Windows 窗口控制三键（`─`、`□`、`✕`，关闭键悬停呈现柔和玫瑰绯红底）。

### 2. 四大工作台延展规范

- **工作台 1 — 战绩查询（主视图 + 车队化学反应矩阵子视图）**：
  - **顶部全幅全景召唤师指挥横幅（12 列栅格，`.gilded-frame` + `14px` 切角，顶部左右各嵌 `6px` 菱形鎏金铆钉）**：
    - 左 4 列：`70px` 八角鎏金徽章（底挂 `Lv.418` 标）+ 召唤师名/`#编号`/`S · 大腿` 切角梯队标 + 大区/本地备注槽 + 4 枚战术特征短签（含棱彩特征签）。
    - 中 5 列：半圆弧 SVG 鎏金隐藏分仪表盘（`2486 ±42` / `大师段区间 · 高置信`）+ 右侧近 20 场综合评分 `7.82`（含 `+18 表现修正`、`有效 50 局`）+ 5 列等宽 KPI 切角小卡（`胜率`、`场均KDA`、`参团率`、`伤害占比`、`经济占比`）。
    - 右 3 列：`.gilded-frame-gold` + `.cta-gold-surface` `10px` 切角年度报告典藏入口（`生成 2026 海斗年度报告 · 13 屏 · 导出长图 →`）+ 下方 2 列单双排位/灵活排位徽章卡。
  - **中段队列与视图工具栏**：左置队列分段槽（`海克斯大乱斗 · KIWI` / `峡谷排位` / `极地大乱斗`）与视图切换槽（`对局列表` / `车队化学反应`）；右置本地库容量标（`已存 248 场`）、`深度收集 +200` 次按钮与 `增量同步` 暗金主按钮。
  - **下部 `7:3` 非对称双栏（10 列栅格，列距 `14px`）**：
    - 左 7 列（战绩流）：`.gilded-frame` + `10px` 切角战绩卡（胜局 `{colors.surface-charcoal}` + 左 `4px` `{colors.victory}` 竖条；败局 `{colors.surface-defeat}` + 左 `4px` `{colors.defeat}` 竖条），主行自左向右依次排布：六边形英雄头像与胜负/时长、**4 格 `32px` 带下方中文名的海克斯符文槽**、KDA 与伤害占比条、4×2 装备与饰品网格（`20px` 槽）、`Cinzel` 单局评分与 `MVP`/`SVP`/连胜微标、右侧 `200px` **完整 10 人双列名单**（本人亮鎏金加粗，我方宝蓝方点、敌方绯红方点）；底部以暗黄铜细线分隔 **`10秒复盘`** 关键节点条与全场最高荣誉；点击战绩卡原地展开 **5 Tab 详情面板**（对局总览 / 评分拆解 / 海克斯与出装 / 伤害遥测 / 经济与节奏）。
    - 右 3 列（战术诊断面板）：单张贯通高度的 `.gilded-frame` + `14px` 切角面板，自上而下分节承载 `结构弱点诊断`（带 6px 进度条与告警标）、`常用英雄`（`6px` 切角行卡，带旋转菱形色标与场次胜率）、`近期同队`（2 列切角车队胜率卡）。
  - **子视图 — 车队化学反应矩阵**：切换到 `车队化学反应` 后，下部区域切换为全幅 `.gilded-frame` + `14px` 切角双人/多人协同矩阵与按同队场次排序的胜率增益表，沿用同套暗曜底面、鎏金高亮与样本门控虚线框规则。
- **工作台 2 — 本局对局（`5×2`）**：
  - **顶部实时状态栏**：`10px` 切角暗曜条，呈现当前阶段（英雄选择 / 载入中 / 游戏中）、队列模式、双方预估均分对比与一键刷新/复制简报操作。
  - **备战席 6 英雄条**：仅在大乱斗 / 海克斯大乱斗选人阶段渲染，横向 6 槽切角卡展示备战席英雄、海斗梯度、个人熟练度与推荐替换亮鎏金边。
  - **主体 `5×2` 双方十人竖卡矩阵**：上下两排或左右双列对称 10 张 `.gilded-frame` + `10px` 切角竖卡（我方顶边 `4px` `{colors.victory}`，敌方顶边 `4px` `{colors.defeat}`），展示召唤师名、实力梯队徽标、隐藏分/近 20 场评分、近期常用英雄、**开黑连线组标**、**熟人历史同队标记**与**闪现异位（D/F 键位变化）提示**；严格执行样本门控（`<5 场` 降噪标「样本不足」，`5–9 场` 套用 `1px dashed` 虚线边框）。
- **工作台 3 — 海克斯数据（`101`）**：
  - **顶部三模式分段条**：沿用暗曜切角分段槽切换 `强化价值五档榜`、`英雄强度榜`、`个人符文审计` 三种模式，辅以棱彩/黄金/白银稀有度筛选与英雄/强化搜索框。
  - **内容区**：采用同套 `1px` 暗黄铜分割与切角卡片承载五档强化价值矩阵（按棱彩/黄金/白银槽底色编码）、英雄海斗梯队与核心三件套、以及基于个人本地战绩库的「选对/踩坑符文胜率差」审计表（同步执行 `<5` 与 `5–9` 样本门控）。
- **工作台 4 — 覆盖层与设置**：
  - **顶部单行健康体检条**：`10px` 切角横条，一行串联 LCU WebSocket、SGP 战绩通道、OCR 引擎与本地数据库健康状态。
  - **主体双栏切角配置卡**：左栏负责全局快捷键录制（含 `F6` 侧栏唤起冲突检测）与 **5 面局内浮层独立开关及透明度滑块**；右栏提供 **海斗特殊出装联动规则图鉴**（切角规则卡列出关键海克斯与装备触发条件），底部明确注记「年度报告维持羊皮鎏金独立弹窗，5 面局内覆盖层视觉将于第二阶段专项统一」。

```yaml
spacing:
  hairline: 1px
  xxs: 2px
  xs: 4px
  sm: 6px
  md: 10px
  lg: 14px
  xl: 16px
  2xl: 20px
  sidebar-width: 178px
  topbar-height: 46px
  search-width: 200px
  roster-width: 200px
  augment-slot: 32px
  item-slot: 20px
```

## Elevation & Depth

纵深体系彻底放弃高斯模糊毛玻璃与重型彩色外发光，依靠 **不透明暗曜色阶（Tonal Stepping）**、**顶缘微弱鎏金氛围光** 与 **`1px` 鎏金渐变切角包边（`.gilded-frame`）** 建立克制而锋利的层次，确保 Windows 11 桌面端 60fps 零掉帧。

- **全局禁止 `backdrop-filter`**：所有壳层、卡片、展开面板、下拉联想与弹窗均不得使用 `backdrop-filter: blur(...)`，避免 DWM 合成性能抖动与暖炭黑底泛白发灰。
- **画布顶缘环境光**：仅允许在最底层 `body` 画布使用一层极微弱顶部径向环境光（`radial-gradient(circle at 55% 0%, rgba(216, 180, 106, 0.08) 0%, transparent 52%)` 叠加 `#0E0C0A → #0B0A09` 纵向渐变），卡片内部严禁叠加霓虹发光晕染。
- **不透明表面阶梯（由深到浅）**：
  1. `{colors.bg-obsidian}` (`#0B0A09`) — 最底黑曜石画布。
  2. `{colors.bg-chrome}` (`#0E0C0A`) — 常驻左侧 `178px` 导航栏与顶部 `46px` 顶栏。
  3. `{colors.surface-charcoal}` (`#13110F`) / `{colors.surface-defeat}` (`#141111`) — 主内容切角卡片（全景横幅、胜/败战绩卡、右侧贯通诊断面板）。
  4. `{colors.surface-panel}` (`#191613`) — 卡内二级嵌套单元（KPI 小卡、常用英雄行、装备与白银符文槽、同队卡）。
  5. `{colors.surface-elevated}` (`#221E19`) / `{colors.surface-active}` (`#241D13`) — 进度底轨与激活暗金焦点面。
- **双层金属包边工艺**：主要模块外层采用 `padding: 1px` 的渐变包边容器，内层贴合相同 `clip-path` 切角并填充不透明暗曜表面，以 1 物理像素的斜向光泽替代传统投影。

## Shapes

几何语言以 **「全系 45° 建筑切角 + `1px` 鎏金渐变包边 + 四角 `6px` 旋转菱形铆钉」** 为唯一主导轮廓，**严禁大圆角泡泡卡片**。

### 三级 45° 切角体系（CSS `clip-path`）

所有结构化容器按层级严格套用三档 45° 切角，内外层包边必须使用一致的切角尺寸以保证 `1px` 金属边线在斜角处等宽闭合：

```css
.chamfer-lg {
  clip-path: polygon(14px 0, calc(100% - 14px) 0, 100% 14px, 100% calc(100% - 14px), calc(100% - 14px) 100%, 14px 100%, 0 calc(100% - 14px), 0 14px);
}
.chamfer-md {
  clip-path: polygon(10px 0, calc(100% - 10px) 0, 100% 10px, 100% calc(100% - 10px), calc(100% - 10px) 100%, 10px 100%, 0 calc(100% - 10px), 0 10px);
}
.chamfer-sm {
  clip-path: polygon(6px 0, calc(100% - 6px) 0, 100% 6px, 100% calc(100% - 6px), calc(100% - 6px) 100%, 6px 100%, 0 calc(100% - 6px), 0 6px);
}
```

- **`chamfer-lg` (`14px`)**：全景召唤师指挥横幅、右侧贯通诊断面板、车队化学反应矩阵主容器。
- **`chamfer-md` (`10px`)**：战绩卡、年度报告典藏 CTA、`5×2` 本局对局玩家竖卡、健康体检条与设置分组卡。
- **`chamfer-sm` (`6px`)**：导航项、分段切换槽与按钮、顶栏搜索框、KPI 小卡、4 格海克斯符文槽、梯队徽标、常用英雄行卡与同队胜率卡。

### `1px` 鎏金包边与菱形铆钉工艺

```css
.gilded-frame {
  background: linear-gradient(135deg, rgba(216, 180, 106, 0.45) 0%, rgba(154, 123, 66, 0.16) 55%, rgba(240, 217, 160, 0.28) 100%);
  padding: 1px;
}
.gilded-frame-gold {
  background: linear-gradient(135deg, #F0D9A0 0%, #D8B46A 45%, #785A28 100%);
  padding: 1px;
}
.cta-gold-surface {
  background: linear-gradient(135deg, #2A2112 0%, #17130C 60%, #241C0F 100%);
}
```

- **`.gilded-frame`**：标准暗曜模块外包边（全景横幅、战绩卡、右侧诊断面板、`5×2` 竖卡）。
- **`.gilded-frame-gold` + `.cta-gold-surface`**：全屏最高仪式感单点入口——专用于「生成 2026 海斗年度报告」典藏 CTA，禁止滥用于常规次级按钮。
- **菱形鎏金铆钉**：`6px × 6px`（`{spacing.sm}`）正方形旋转 `45deg`（`rotate-45`），用于全景横幅左上/右上角铆钉、激活导航项右侧指示点、右侧诊断面板三处分节标题前置锚点以及常用英雄行色标。
- **圆角克制边界**：`{rounded.none}` (`0px`) 用于全站一切切角及直角建筑元素；`{rounded.full}` (`9999px`) **仅限** LCU 连接状态圆点与微小遥测点阵，全站严禁对任何卡片、按钮、输入框或面板使用 `border-radius`。

```yaml
rounded:
  none: 0px
  full: 9999px
```

## Motion & Micro-interaction

动效遵循 **「精密机械阻尼」**：干脆、克制、无弹性过冲、无常驻循环流光，仅动画 GPU 合成友好属性（`transform`、`opacity`、`color`、`background-color`、`border-color`）。

- **悬停与切换反馈（`state-change`, `100ms`）**：导航项、分段筛选标签、同步按钮与战绩卡悬停均在 `motion.state-change`（`100ms ease-out`）内完成底色与鎏金边线响应。
- **Tab 与子视图切换（`tab-switch`, `140ms`）**：工作台切换、对局列表/车队矩阵切换与战绩 5 Tab 详情切换采用减速曲线 `cubic-bezier(0.2, 0, 0, 1)`。
- **展开抽屉与弹窗入退场（`surface-enter`, `180ms` / `surface-exit`, `120ms`）**：入场略慢于退场，杜绝拖沓感。
- **无障碍与性能约束**：禁止按钮呼吸灯、背景流光扫掠或常驻闪烁动画（数据同步中的轻量旋转指示器除外）；全局尊重 `prefers-reduced-motion: reduce`，该模式下全部过渡归零为 `0ms`。

```yaml
motion:
  state-change:
    duration: 100ms
    delay: 0ms
    timingFunction: ease-out
  tab-switch:
    duration: 140ms
    delay: 0ms
    timingFunction: cubic-bezier(0.2, 0, 0, 1)
  surface-enter:
    duration: 180ms
    delay: 0ms
    timingFunction: cubic-bezier(0.2, 0, 0, 1)
  surface-exit:
    duration: 120ms
    delay: 0ms
    timingFunction: cubic-bezier(0.3, 0, 1, 1)
```

## Voice & Content Strategy

文案是暗曜鎏金蓝图的文字标尺：高密度、直给结论、克制准确，确保玩家在 20 秒选人倒计时与对局间隙内零歧义读懂信息。

- **语调定位**：冷静、凝练、战情简报口吻。不使用感叹号堆砌、情绪煽动或泛泛客套话。
- **中英文与大小写**：界面主文案统一简体中文；产品标识与专有指标保持统一大写或既定格式（`LEAGUEKIT`、`KIWI`、`KDA`、`LP`、`MVP`、`SVP`、`LCU`、`WS · SGP`、`OCR`、`S / A / B / C / D`）。
- **单一真相源领域术语**：
  - 四大工作台名称固定为 `战绩查询`、`本局对局`、`海克斯数据`、`覆盖层与设置`。
  - 五档实力梯队固定为 `S · 大腿`、`A · 上等马`、`B · 中等马`、`C · 下等马`、`D · 混子`。
  - 海克斯三档稀有度固定为 `棱彩`、`黄金`、`白银`，战绩卡 4 格符文必须附官方简体中文名（如 `珠光护手`、`银丝`、`秘术冲拳`、`炼狱导管`）。
  - 复盘摘要固定标题为 `10秒复盘`，按 `MM:SS 事件 · MM:SS 事件` 句式直陈关键胜负手。
- **操作动词规范**：按钮直述结果动作（`增量同步`、`深度收集 +200`、`生成 2026 海斗年度报告`、`复制对局简报`），禁用空泛的 `确定`、`提交`。
- **样本门控、空状态与报错规范**：
  - 样本 `<5 场` 统一降噪标 `样本不足 (n<5)`，禁止渲染高胜率金标；`5–9 场` 配合 `1px dashed` 虚线框标注 `低样本 (n=X)`。
  - LCU 未连接或无战绩时，显式交代原因与可行动作（如「未检测到英雄联盟客户端，启动游戏后自动接入 WS · SGP，或直接在顶栏搜索 昵称#编号」）。
  - 网络或 SGP 失败必须明示错误码、本地缓存回退状态与重试按钮，严禁静默显示空列表。
- **数字与时间格式**：隐藏分为整数加误差（`2486 ±42`），综合分保留 2 位小数（`7.82`），单局分保留 1 位小数（`9.1`），KDA 保留 2 位小数（`8.25`），百分比保留 0–1 位小数（`70%` / `68.4%`），对局时长统一 `MM:SS`（`18:24`），伤害超万统一 `k` 尾缀（`54.2k`）。

## Components

以下组件契约直接映射 `ObsidianHextechMatchHistory.html` 与四大工作台核心元素，所有前景色与底面组合均满足 WCAG AA >= 4.5:1，严禁组件内部私自硬编码未登记色值或圆角。

### 1. 壳层与导航家族（`app-canvas`, `sidebar-rail`, `brand-header`, `nav-item-*`, `nav-count-badge`, `lcu-status-card`, `lcu-status-dot`, `topbar`, `segment-group`, `segment-tab-active`, `input-search`）
- 左侧导航栏宽 `{spacing.sidebar-width}`，顶栏高 `{spacing.topbar-height}`，同享 `{colors.bg-chrome}` 底色与 `rgba(154, 123, 66, 0.30)` `1px` 分界线。
- 激活导航项与选中召唤师标签统一使用 `{colors.surface-active}` + `{colors.gold-bright}` + `6px` 切角；非激活项使用 `{colors.text-parchment}`，悬停抬升至 `{colors.surface-panel}` + `{colors.text-ivory}`。
- LCU 状态卡坐落于侧栏底部，内含 `{colors.victory}` 圆形心跳点（全站唯一允许 `{rounded.full}` 的元素之一）与 `WS · SGP`、`侧栏 F6` 快捷提示。

### 2. 切角金属包边与铆钉原子（`gilded-frame`, `gilded-frame-gold`, `rivet-diamond`）
- 所有主卡片外层包裹 `{spacing.hairline}` (`1px`) 鎏金渐变容器，内层贴合 `14px` / `10px` 切角。
- `rivet-diamond` 为 `{spacing.sm}` (`6px`) 旋转 45° 菱形鎏金铆钉，作为横幅角标与右侧面板分节视觉锚点。

### 3. 全景召唤师指挥横幅与年度报告 CTA（`hero-banner`, `mmr-gauge-value`, `score-aggregate`, `kpi-tile`, `kpi-tile-victory`, `annual-report-cta`, `button-sync`, `button-deep-collect`）
- 横幅左段八角徽章配 `{colors.primary}` 外描边与 `{colors.gold-bright}` 内衬线；中段半圆弧隐藏分仪表盘使用 `{colors.surface-elevated}` 底轨与 `gold-dim → primary → gold-bright` 渐变弧段，数值用 `typography.display-mmr`；右段年度报告 CTA 独占 `.gilded-frame-gold` + `.cta-gold-surface`（`{colors.surface-cta}` + `{colors.gold-bright}`）。
- 工具条同步操作分为次级 `button-deep-collect`（`{colors.surface-panel}` + `{colors.gold-bright}`）与主动作 `button-sync`（`{colors.surface-active}` + `{colors.text-ivory}`）。

### 4. 切角战绩卡、4 格中文海克斯与 10 人名单（`match-card-*`, `match-stripe-*`, `match-score-value`, `badge-mvp`, `badge-svp`, `tag-*`, `augment-slot-*`, `item-slot`, `match-roster`, `progress-track`）
- 胜局卡底 `{colors.surface-charcoal}` 配左 `4px` `{colors.victory}` 竖条；败局卡底 `{colors.surface-defeat}` 配左 `4px` `{colors.defeat}` 竖条。
- **4 格海克斯符文槽**：尺寸 `{spacing.augment-slot}` (`32px`)、`6px` 切角，正下方必须排布防折行中文名：棱彩用 `{colors.surface-prismatic}` + `{colors.prismatic-text}`，黄金用 `{colors.surface-gold-slot}` + `{colors.rarity-gold}`，白银用 `{colors.surface-panel}` + `{colors.rarity-silver}`。
- **装备与饰品网格**：4×2 排列 `{spacing.item-slot}` (`20px`) 槽位；空装备槽严禁纯黑实心块，统一保持 `{colors.surface-panel}` + 低对比暗黄铜描边。
- **右侧 `200px` 10 人双列名单（`match-roster`）**：暗黄铜左竖线分隔，2×5 紧凑列出 10 位玩家，本人高亮 `{colors.gold-bright}` 加粗 + 鎏金方点，队友配宝蓝方点，对手配绯红方点。
- **单局评分与荣誉**：评分用 `typography.display-score-card`；`MVP` 实心 `{colors.primary}` 底配 `{colors.bg-obsidian}` 字，`SVP` 实心 `{colors.prismatic}` 底配 `{colors.bg-obsidian}` 字。

### 5. 右侧贯通诊断面板与五档梯队徽标（`diagnostic-panel`, `diagnostic-row`, `squad-card`, `badge-tier-*`）
- 右侧 3 列为单张全高 `14px` 切角卡片（`{colors.surface-charcoal}`），内部三节（结构弱点诊断 / 常用英雄 / 近期同队）以 `1px` 暗黄铜横线分隔，进度条轨道统一使用 `{colors.surface-elevated}`、高 `{spacing.sm}` (`6px`)。
- 五档实力梯队徽标（`badge-tier-s` 至 `badge-tier-d`）统一坐落于 `{colors.surface-panel}` + `6px` 切角，样本 `5–9 场` 时外边框切换为 `1px dashed` 虚线提醒。

```yaml
components:
  app-canvas:
    backgroundColor: "{colors.bg-obsidian}"
    textColor: "{colors.text-ivory}"
    typography: "{typography.body-ui}"
    padding: "{spacing.2xl}"
    rounded: "{rounded.none}"
  sidebar-rail:
    backgroundColor: "{colors.bg-chrome}"
    textColor: "{colors.text-parchment}"
    typography: "{typography.headline-section}"
    width: "{spacing.sidebar-width}"
    padding: "{spacing.lg}"
    rounded: "{rounded.none}"
  brand-header:
    backgroundColor: "{colors.bg-chrome}"
    textColor: "{colors.text-ivory}"
    typography: "{typography.brand-wordmark}"
    padding: "{spacing.sm}"
    rounded: "{rounded.none}"
  nav-item-active:
    backgroundColor: "{colors.surface-active}"
    textColor: "{colors.gold-bright}"
    typography: "{typography.headline-section}"
    padding: "{spacing.md}"
    rounded: "{rounded.none}"
  nav-item-idle:
    backgroundColor: "{colors.bg-chrome}"
    textColor: "{colors.text-parchment}"
    typography: "{typography.headline-section}"
    padding: "{spacing.md}"
    rounded: "{rounded.none}"
  nav-item-hover:
    backgroundColor: "{colors.surface-panel}"
    textColor: "{colors.text-ivory}"
    typography: "{typography.headline-section}"
    padding: "{spacing.md}"
    rounded: "{rounded.none}"
  nav-count-badge:
    backgroundColor: "{colors.surface-panel}"
    textColor: "{colors.primary}"
    typography: "{typography.data-badge}"
    padding: "{spacing.xs}"
    rounded: "{rounded.none}"
  lcu-status-card:
    backgroundColor: "{colors.surface-charcoal}"
    textColor: "{colors.text-ivory}"
    typography: "{typography.label-control}"
    padding: "{spacing.md}"
    rounded: "{rounded.none}"
  lcu-status-dot:
    backgroundColor: "{colors.victory}"
    size: "{spacing.sm}"
    rounded: "{rounded.full}"
  topbar:
    backgroundColor: "{colors.bg-chrome}"
    textColor: "{colors.text-parchment}"
    typography: "{typography.label-control}"
    height: "{spacing.topbar-height}"
    padding: "{spacing.2xl}"
    rounded: "{rounded.none}"
  segment-group:
    backgroundColor: "{colors.surface-charcoal}"
    padding: "{spacing.xxs}"
    rounded: "{rounded.none}"
  segment-tab-active:
    backgroundColor: "{colors.surface-active}"
    textColor: "{colors.gold-bright}"
    typography: "{typography.label-control}"
    padding: "{spacing.sm}"
    rounded: "{rounded.none}"
  input-search:
    backgroundColor: "{colors.surface-charcoal}"
    textColor: "{colors.text-parchment}"
    typography: "{typography.label-control}"
    width: "{spacing.search-width}"
    padding: "{spacing.sm}"
    rounded: "{rounded.none}"
  gilded-frame:
    backgroundColor: "{colors.gold-dim}"
    padding: "{spacing.hairline}"
    rounded: "{rounded.none}"
  gilded-frame-gold:
    backgroundColor: "{colors.gold-deep}"
    padding: "{spacing.hairline}"
    rounded: "{rounded.none}"
  rivet-diamond:
    backgroundColor: "{colors.primary}"
    size: "{spacing.sm}"
    rounded: "{rounded.none}"
  hero-banner:
    backgroundColor: "{colors.surface-charcoal}"
    textColor: "{colors.text-ivory}"
    typography: "{typography.headline-summoner}"
    padding: "{spacing.lg}"
    rounded: "{rounded.none}"
  mmr-gauge-value:
    backgroundColor: "{colors.surface-charcoal}"
    textColor: "{colors.text-ivory}"
    typography: "{typography.display-mmr}"
    padding: "{spacing.xs}"
    rounded: "{rounded.none}"
  score-aggregate:
    backgroundColor: "{colors.surface-charcoal}"
    textColor: "{colors.gold-bright}"
    typography: "{typography.display-score-lg}"
    padding: "{spacing.xs}"
    rounded: "{rounded.none}"
  kpi-tile:
    backgroundColor: "{colors.surface-panel}"
    textColor: "{colors.text-ivory}"
    typography: "{typography.data-kda}"
    padding: "{spacing.sm}"
    rounded: "{rounded.none}"
  kpi-tile-victory:
    backgroundColor: "{colors.surface-panel}"
    textColor: "{colors.victory}"
    typography: "{typography.data-kda}"
    padding: "{spacing.sm}"
    rounded: "{rounded.none}"
  annual-report-cta:
    backgroundColor: "{colors.surface-cta}"
    textColor: "{colors.gold-bright}"
    typography: "{typography.body-ui}"
    padding: "{spacing.md}"
    rounded: "{rounded.none}"
  button-sync:
    backgroundColor: "{colors.surface-active}"
    textColor: "{colors.text-ivory}"
    typography: "{typography.label-control}"
    padding: "{spacing.sm}"
    rounded: "{rounded.none}"
  button-deep-collect:
    backgroundColor: "{colors.surface-panel}"
    textColor: "{colors.gold-bright}"
    typography: "{typography.label-control}"
    padding: "{spacing.sm}"
    rounded: "{rounded.none}"
  match-card-victory:
    backgroundColor: "{colors.surface-charcoal}"
    textColor: "{colors.text-ivory}"
    typography: "{typography.headline-champion}"
    padding: "{spacing.md}"
    rounded: "{rounded.none}"
  match-card-defeat:
    backgroundColor: "{colors.surface-defeat}"
    textColor: "{colors.text-ivory}"
    typography: "{typography.headline-champion}"
    padding: "{spacing.md}"
    rounded: "{rounded.none}"
  match-stripe-victory:
    backgroundColor: "{colors.victory}"
    width: "{spacing.xs}"
    rounded: "{rounded.none}"
  match-stripe-defeat:
    backgroundColor: "{colors.defeat}"
    width: "{spacing.xs}"
    rounded: "{rounded.none}"
  match-score-value:
    backgroundColor: "{colors.surface-charcoal}"
    textColor: "{colors.gold-bright}"
    typography: "{typography.display-score-card}"
    padding: "{spacing.xs}"
    rounded: "{rounded.none}"
  badge-mvp:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.bg-obsidian}"
    typography: "{typography.data-badge}"
    padding: "{spacing.xxs}"
    rounded: "{rounded.none}"
  badge-svp:
    backgroundColor: "{colors.prismatic}"
    textColor: "{colors.bg-obsidian}"
    typography: "{typography.data-badge}"
    padding: "{spacing.xxs}"
    rounded: "{rounded.none}"
  tag-victory:
    backgroundColor: "{colors.surface-charcoal}"
    textColor: "{colors.victory-text}"
    typography: "{typography.caption-micro}"
    padding: "{spacing.xs}"
    rounded: "{rounded.none}"
  tag-defeat:
    backgroundColor: "{colors.surface-defeat}"
    textColor: "{colors.defeat-text}"
    typography: "{typography.caption-micro}"
    padding: "{spacing.xs}"
    rounded: "{rounded.none}"
  tag-remake:
    backgroundColor: "{colors.surface-charcoal}"
    textColor: "{colors.remake}"
    typography: "{typography.caption-micro}"
    padding: "{spacing.xs}"
    rounded: "{rounded.none}"
  augment-slot-prismatic:
    backgroundColor: "{colors.surface-prismatic}"
    textColor: "{colors.prismatic-text}"
    typography: "{typography.caption-micro}"
    size: "{spacing.augment-slot}"
    rounded: "{rounded.none}"
  augment-slot-gold:
    backgroundColor: "{colors.surface-gold-slot}"
    textColor: "{colors.rarity-gold}"
    typography: "{typography.caption-micro}"
    size: "{spacing.augment-slot}"
    rounded: "{rounded.none}"
  augment-slot-silver:
    backgroundColor: "{colors.surface-panel}"
    textColor: "{colors.rarity-silver}"
    typography: "{typography.caption-micro}"
    size: "{spacing.augment-slot}"
    rounded: "{rounded.none}"
  item-slot:
    backgroundColor: "{colors.surface-panel}"
    size: "{spacing.item-slot}"
    rounded: "{rounded.none}"
  match-roster:
    backgroundColor: "{colors.surface-charcoal}"
    textColor: "{colors.text-parchment}"
    typography: "{typography.caption-micro}"
    width: "{spacing.roster-width}"
    padding: "{spacing.sm}"
    rounded: "{rounded.none}"
  progress-track:
    backgroundColor: "{colors.surface-elevated}"
    height: "{spacing.sm}"
    rounded: "{rounded.none}"
  diagnostic-panel:
    backgroundColor: "{colors.surface-charcoal}"
    textColor: "{colors.text-ivory}"
    typography: "{typography.headline-section}"
    padding: "{spacing.xl}"
    rounded: "{rounded.none}"
  diagnostic-row:
    backgroundColor: "{colors.surface-panel}"
    textColor: "{colors.gold-bright}"
    typography: "{typography.data-meta}"
    padding: "{spacing.sm}"
    rounded: "{rounded.none}"
  squad-card:
    backgroundColor: "{colors.surface-panel}"
    textColor: "{colors.gold-bright}"
    typography: "{typography.data-kpi}"
    padding: "{spacing.md}"
    rounded: "{rounded.none}"
  badge-tier-s:
    backgroundColor: "{colors.surface-panel}"
    textColor: "{colors.tier-s}"
    typography: "{typography.label-control}"
    padding: "{spacing.xs}"
    rounded: "{rounded.none}"
  badge-tier-a:
    backgroundColor: "{colors.surface-panel}"
    textColor: "{colors.tier-a}"
    typography: "{typography.label-control}"
    padding: "{spacing.xs}"
    rounded: "{rounded.none}"
  badge-tier-b:
    backgroundColor: "{colors.surface-panel}"
    textColor: "{colors.tier-b}"
    typography: "{typography.label-control}"
    padding: "{spacing.xs}"
    rounded: "{rounded.none}"
  badge-tier-c:
    backgroundColor: "{colors.surface-panel}"
    textColor: "{colors.tier-c}"
    typography: "{typography.label-control}"
    padding: "{spacing.xs}"
    rounded: "{rounded.none}"
  badge-tier-d:
    backgroundColor: "{colors.surface-panel}"
    textColor: "{colors.tier-d}"
    typography: "{typography.label-control}"
    padding: "{spacing.xs}"
    rounded: "{rounded.none}"
```

## Do's and Don'ts

### 必须遵守（Do's）
- **Do** 严格保持 `178px` 左侧暗曜鎏金导航栏 + `46px` 顶部实用顶栏常驻骨架，四工作台全部延展同一套暗曜暖炭表面阶梯与三级 45° 切角语言（`14px` / `10px` / `6px`）。
- **Do** 使用 `.gilded-frame` 1px 鎏金包边与 `6px` 45° 旋转菱形鎏金铆钉构建层级边界，将 `.gilded-frame-gold` + `.cta-gold-surface` 专留给「海斗年度报告」典藏入口。
- **Do** 在战绩卡中完整保留「4 格带中文名海克斯符文槽 + 右侧 10 人双列名单 + 底部 `10秒复盘` 条 + 点击展开 5 Tab 详情」的紧凑信息架构。
- **Do** 对所有展示数字、隐藏分、评分、KDA、胜率、LP、场次与时长强制启用 `tabular-nums`（`fontFeature: "tnum" 1`），并在关键短标签、英雄名、海克斯名与时间戳上强制使用 `whitespace-nowrap`。
- **Do** 在 `本局对局 5×2`、`海克斯数据 101` 与 `车队化学反应矩阵` 中严格执行样本门控视觉纪律：`<5 场` 降噪标「样本不足」，`5–9 场` 强制套用 `1px dashed` 虚线边框。
- **Do** 维持海斗年度报告的「羊皮鎏金典藏弹窗」独立主题不被本色板覆写，并将局内 5 面透明覆盖层的视觉统一留待第二阶段专项校准。

### 严禁出现（Don'ts）
- **Don't** 在任何组件中使用 `backdrop-filter` 毛玻璃模糊滤镜或重型彩色霓虹外发光。
- **Don't** 使用大圆角泡泡卡片（任何容器严禁使用 `border-radius`，圆形 `{rounded.full}` 仅允许用于极小状态心跳点与微点阵）。
- **Don't** 使用纯黑 `#000000` 或纯白 `#FFFFFF` 作为画布、表面、边框、文字或装备空槽填充色。
- **Don't** 将非文本架构色 `{colors.gold-dim}` (`#9A7B42`) 或 `{colors.gold-deep}` (`#785A28`) 直接用作文本前景色（对比度低于 WCAG AA 4.5:1）。
- **Don't** 在装备栏留出纯黑实心方块，空装备槽统一使用 `{colors.surface-panel}` + 低对比暗黄铜细边。
- **Don't** 将 `Cinzel` 展示衬线体滥用于正文、表单或长列表，或省略海克斯符文下方中文名、省略 10 人名单本人高亮。
- **Don't** 在未先更新本 `DESIGN.md` 并通过 `npx -y @google/design.md lint` 校验的情况下，在前端代码中私自引入未登记色值、字体或圆角规则。
