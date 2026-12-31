---
version: alpha
name: Obsidian Gilded Blueprint
description: LeagueKit v2 desktop design system anchored in warm obsidian charcoal surfaces, 1px gilded chamfered brass architecture, and high-density Swiss tactical match telemetry.
---

# LeagueKit v2 — Obsidian Gilded Blueprint（暗曜鎏金蓝图）

## Overview

**Obsidian Gilded Blueprint（暗曜鎏金蓝图）** 是 LeagueKit v2 Windows 桌面客户端（Tauri + Vue 3）的唯一权威视觉规范，严格对齐 Stitch Canvas 融合定稿源码 `scratch/stitch-concepts/screens/hybrid-obsidian-hextech/ObsidianHextechMatchHistory.html`。体系抛弃了传统电竞客户端的高饱和霓虹涂装与通用 SaaS 的大圆角泡泡卡片，锚定三类具体的视觉参照物：

1. **暗曜鎏金典藏工坊（Obsidian & Gilded Brass Craft）**：以低眩光的黑曜石暖炭阶梯（`#0B0A09` → `#0E0C0A` → `#13110F` → `#191613` → `#221E19`）托底，用 `1px` `135deg` 鎏金渐变外包边（`.gilded-frame` / `.gilded-frame-gold`）、三级 45° 几何切角（`14px` / `10px` / `6px`）与 `6px` 45° 旋转菱形鎏金铆钉确立工坊器物感，长时间夜战海斗（ARAM: Mayhem）与排位复盘不刺眼、不发灰。
2. **桌面布局**。保留 `178px` 左侧导航和 `46px` 顶栏。战绩首屏依次展示玩家摘要、队列与视图切换、可展开的对局列表。诊断面板依据内容区可用宽度显示。
3. **铭文大字 + 工程数字双轨排印（Inscribed Serif & Tabular Telemetry）**：隐藏分（`2486`）、综合分（`7.82`）、单局分（`9.1`）与 `LEAGUEKIT` 品牌字标采用经典衬线体 `Cinzel` 确立典藏权重；胜率、KDA、LP、版本角标与 `5×2` / `101` 徽标采用硬朗工程体 `Rajdhani` / `Cascadia Mono`；所有中文叙事与 UI 采用 `Noto Sans SC`，全站强制 `tabular-nums` 等宽数字与防折行铁律。

### 适用范围与显式主题边界

- 桌面主窗口包括战绩、本局、海克斯、设置四个页面。
- **显式主题隔离（不纳入本色板覆盖）**：
  - **海斗年度报告（Annual Report）**：保持独立的「羊皮鎏金典藏弹窗」美学；本规范仅约束全景横幅右侧的典藏切角触发入口（`.gilded-frame-gold` + `.cta-gold-surface`）。
  - 五个悬浮窗保留鼠标穿透。选人、实时出装和本局十人显示同一侧栏热键。强化和阵亡提示独立显示。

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
- **精密数据与工程微标轨道（Tech / Telemetry）**：`Rajdhani, "Cascadia Mono", "Noto Sans SC", sans-serif`。专用于胜率百分比、KDA（`14/4/19`）、LP、伤害数值（`54.2k`）、召唤师编号（`#38492`）、版本角标（`v1.12.0`）、连接标识（`WS · SGP`）与导航数量微标（`5×2`、`101`）。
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
  - **顶部品牌区**：`28px` 六边形鎏金品牌徽标 + `LEAGUEKIT`（`Cinzel`）与 `v1.12.0`（`Rajdhani`）。
  - 导航使用 `战绩`、`本局`、`海克斯`、`设置` 四个短标签。收起导航时为图标保留可访问名称。
  - 左下角显示连接状态和当前玩家。悬停可查看连接来源、大区和战绩通道。
- **顶部 `46px` 实用顶栏（`topbar`）**：底色 `{colors.bg-chrome}`，底边界 `1px solid rgba(154, 123, 66, 0.30)`，兼任无边框窗口拖拽区。
  - 左侧放置玩家标签和搜索框，支持按昵称及编号查找玩家。切换玩家或昵称补全后，当前标签及关闭按钮应保持可见。
  - 常驻 `72px` 点阵拖动区，右上角三个窗口按钮各占 `46×46px`。更新日志和年度报告从顶栏下方开始显示，弹窗内的关闭按钮只关闭当前弹窗。
  - 支持原生标题栏的 WebView2 由系统识别拖动和双击，所有交互控件均排除在拖动区外。旧引擎以按下位置为锚点，松手时提交终点。取消、失焦、关闭或开始下一次拖动后，旧手势不能再移动窗口。
  - 主界面按需加载失败或等待超过 8 秒时，保留窗口控制并提供重新加载入口。切换界面应等待同一指针或空格键完成点击。
  - Windows 主窗口统一处理标题栏、托盘、系统还原和二次启动。后续用户操作优先，旧回执不能覆盖新的操作。点击 × 默认收回托盘，未能在 120 毫秒内确认注册时退到任务栏。截止时间限定的是回执有效期，实际绘制还取决于系统调度。
  - 托盘线程独立持有图标、菜单和消息窗口。关闭操作不等待资源管理器。程序退出时最多等待 300 毫秒确认图标清理。
  - 右侧显示已注册的侧栏快捷键、刷新连接、更新与窗口控制。侧栏隐藏时提示恢复操作，注册失败时提供设置入口。

### 2. 四大工作台延展规范

- **战绩**
  - 摘要保留玩家头像、昵称、编号、等级与梯队。胜率、场均 KDA 和综合评分使用 `24px` 数字。海斗环境分保留小型弧形表盘、非官方标识和样本质量。右侧是年度报告与备注入口。
  - 备注按需展开，失焦、按回车或切换玩家时保存到原玩家。保存失败时保留草稿并提供重试入口。同步失败和数据源降级提示仍在工具栏下方显示。
  - 左侧切换海克斯大乱斗、峡谷排位或极地大乱斗，右侧切换对局、组队、分析。工具栏保留「同步战绩」，列表底部提供翻页、已存场次、来源及继续收集。
  - 对局列表使用内容区容器查询。可用宽度达到 `1220px` 且有诊断数据时，右侧显示 `310px` 宽的诊断面板，两栏间距 `14px`。更窄时可在「分析」查看诊断。
  - 「组队」显示车队化学反应矩阵。「分析」汇总标签、伤害、承伤、经济、阵营分布和排位信息，展开估算依据可查看海斗样本覆盖和口径。
- **本局**
  - 工具栏提供刷新、展开近期战绩和局内识别强化。没有对局时合并为空状态。
  - 选人时按需显示备战席英雄和推荐信息。
  - 双方各一排五张卡，按从近到远的顺序标出同模式胜负，默认展示最近三场详情。展开后显示全部近期记录和打法标签，点击玩家名可查完整战绩。
- **工作台 3 — 海克斯数据（`101`）**：
  - **顶部三模式分段条**：沿用暗曜切角分段槽切换 `强化价值五档榜`、`英雄强度榜`、`个人符文审计` 三种模式，辅以棱彩/黄金/白银稀有度筛选与英雄/强化搜索框。
  - **内容区**：采用同套 `1px` 暗黄铜分割与切角卡片承载五档强化价值矩阵（按棱彩/黄金/白银槽底色编码）、英雄海斗梯队与核心三件套、以及基于个人本地战绩库的「选对/踩坑符文胜率差」审计表（同步执行 `<5` 与 `5–9` 样本门控）。
- **工作台 4 — 覆盖层与设置**：
  - **顶部单行健康体检条**：`10px` 切角横条，一行串联 LCU WebSocket、SGP 战绩通道、OCR 引擎与本地数据库健康状态。
  - 左栏设置热键、浮窗开关、停靠边和透明度，右栏选择胜率来源并按需展开出装联动规则。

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
- **`chamfer-sm` (`6px`)**：导航项、分段切换槽与按钮、顶栏搜索框、KPI 小卡、海克斯符文槽、梯队徽标、常用英雄行卡与同队胜率卡。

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
- 主窗口以切角为主。圆形用于连接状态、遥测点和战绩行强化图标，帮助区分装备与强化。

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
  - 海克斯强化保留稀有度边框。图标悬停和展开详情提供简体中文全名，图标缺失时显示名称首字。
  - 复盘摘要固定标题为 `10秒复盘`，按 `MM:SS 事件 · MM:SS 事件` 句式直陈关键胜负手。
- 按钮直述动作，如「刷新连接」「同步战绩」「展开近期战绩」。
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
- 主窗口只在顶栏显示快捷键提示，连接详情归入左下角状态卡。

### 2. 切角金属包边与铆钉原子（`gilded-frame`, `gilded-frame-gold`, `rivet-diamond`）
- 所有主卡片外层包裹 `{spacing.hairline}` (`1px`) 鎏金渐变容器，内层贴合 `14px` / `10px` 切角。
- `rivet-diamond` 为 `{spacing.sm}` (`6px`) 旋转 45° 菱形鎏金铆钉，作为横幅角标与右侧面板分节视觉锚点。

### 3. 全景召唤师指挥横幅与年度报告 CTA（`hero-banner`, `mmr-gauge-value`, `score-aggregate`, `kpi-tile`, `kpi-tile-victory`, `annual-report-cta`, `button-sync`, `button-deep-collect`）
- 摘要保留切角头像、金色渐变弧形表盘与 `.cta-gold-surface` 年度报告入口。海斗环境分使用后端估算结果，其他队列也明确标注海斗口径。
- 战绩页的常用同步和底部历史收集操作在进行中互斥。

### 4. 切角战绩卡与展开详情
- 胜局卡底 `{colors.surface-charcoal}` 配左 `4px` `{colors.victory}` 竖条；败局卡底 `{colors.surface-defeat}` 配左 `4px` `{colors.defeat}` 竖条。
- 收起时显示胜负、英雄、时长、KDA、参团、装备、技能、海克斯强化（悬停瞬时暗曜浮层查看全名与说明）、伤害与承伤条、`MVP` / `SVP` 荣誉槽（非荣誉局留白）和单局评分。英雄名 `16px`，KDA `18px`，评分 `23px`，次要信息至少 `12px`。
- 装备和饰品同排展示，技能与至多六个强化在下一排。详情超过四个时使用三列两行，其他列保持对齐。点击整行或按 Enter、空格切换详情，并同步 `aria-expanded`。
- 展开后复盘上方仅展示非 `MVP`/`SVP` 的本局高光勋章（五杀采用实心鎏金星标高光，无高光时自动折叠）与 10 秒复盘。总览按队展示十人，突出本人，点击玩家名可查战绩。其余标签为详尽表格、事件、构建和时间线。
- **单局评分与荣誉**：评分用 `typography.display-score-card`；`MVP` 实心 `{colors.primary}` 底配 `{colors.bg-obsidian}` 字，`SVP` 实心 `{colors.prismatic}` 底配 `{colors.bg-obsidian}` 字。

### 5. 右侧贯通诊断面板与五档梯队徽标（`diagnostic-panel`, `diagnostic-row`, `squad-card`, `badge-tier-*`）
- 诊断面板按数据展示结构弱点、常用英雄和近期同队。短昵称优先显示，编号可在悬停时查看。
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
- **Do** 使用 `.gilded-frame` 与 `1px` 鎏金包边区分模块，以 `.cta-gold-surface` 突出年度报告入口。
- **Do** 在 `1100×700` 的默认战绩视图检查首屏可读性，至少展示四条完整对局，并确保十人总览无需横向滚动。
- **Do** 对所有展示数字、隐藏分、评分、KDA、胜率、LP、场次与时长强制启用 `tabular-nums`（`fontFeature: "tnum" 1`），并在关键短标签、英雄名、海克斯名与时间戳上强制使用 `whitespace-nowrap`。
- **Do** 在 `本局对局 5×2`、`海克斯数据 101` 与 `车队化学反应矩阵` 中严格执行样本门控视觉纪律：`<5 场` 降噪标「样本不足」，`5–9 场` 强制套用 `1px dashed` 虚线边框。
- **Do** 保持年度报告独立主题。选人、实时出装、本局十人使用同一热键提示，默认 `F6`，跟随有效绑定。未绑定、注册失败或桌面预览时隐藏浮窗键帽。小尺寸十人窗并排显示双方各五人。

### 严禁出现（Don'ts）
- **Don't** 在任何组件中使用 `backdrop-filter` 毛玻璃模糊滤镜或重型彩色霓虹外发光。
- **Don't** 使用大圆角泡泡卡片（任何容器严禁使用 `border-radius`，圆形 `{rounded.full}` 仅允许用于极小状态心跳点与微点阵）。
- **Don't** 使用纯黑 `#000000` 或纯白 `#FFFFFF` 作为画布、表面、边框、文字或装备空槽填充色。
- **Don't** 将非文本架构色 `{colors.gold-dim}` (`#9A7B42`) 或 `{colors.gold-deep}` (`#785A28`) 直接用作文本前景色（对比度低于 WCAG AA 4.5:1）。
- **Don't** 在装备栏留出纯黑实心方块，空装备槽统一使用 `{colors.surface-panel}` + 低对比暗黄铜细边。
- **Don't** 避免用 `Cinzel` 排印长正文。不要隐藏展开详情中的强化全名或十人名单的本人高亮。
- **Don't** 在未先更新本 `DESIGN.md` 并通过 `npx -y @google/design.md lint` 校验的情况下，在前端代码中私自引入未登记色值、字体或圆角规则。
