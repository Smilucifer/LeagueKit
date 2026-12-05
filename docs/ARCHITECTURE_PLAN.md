# LeagueKit v2 — 架构规划与彻底重构方案（已定稿）

> **目标定位**：基于英雄联盟官方接口（LCU / Live Client Data / Data Dragon）与国服 101 公开数据，打造「**LeagueAkari 风格常规主窗口** + **HexBox 风格海克斯大乱斗（KIWI）五面悬浮 HUD**」的一体化桌面客户端。
> **重构对象**：彻底替代 `reverse-hexdata` 中割裂的 `aramlab`（Python Web 原型）与 `leaguekit`（Python sidecar + 裸 JS + Tauri 2 半成品）。
> **使用范围**：**仅限个人本地自用，不公开发布或分发**；零内存读取、零进程注入、不复制闭源资产。

---

## 1. 已确认的核心决策

| 决策项 | 最终拍板 | 选型依据 |
|---|---|---|
| **桌面内核** | **Tauri 2 (Rust)** | 彻底移除 Python sidecar：无端口冲突/僵尸进程，内存仅 ~50–80MB，Rust 原生接管 Win32 覆盖层、LCU WebSocket、Live Client Data、SQLite 与 WinRT `Windows.Media.Ocr`（OCR 延迟由 1~1.5s 降至 <300ms） |
| **前端框架** | **Vue 3 (`<script setup>`) + TypeScript + Vite + Tailwind CSS v4 + Pinia + Reka UI** | ① 细粒度响应式代理，局内高频刷新（Live Client 装备/复活倒计时/10 人异步更新）无 VDOM 整树开销；② 与 LeagueAkari 前端架构（Vue 3）心智 1:1 对齐，复用其成熟交互模式零摩擦；③ Tailwind v4 + Reka UI 摆脱默认组件库束缚，实现通透精致的桌面美学 |
| **常规主窗 UI** | **全面对标 LeagueAkari 并升级美感** | 左侧可缩放展开导航栏（展开 `192px` 小图标+文字 ⇄ 收起 `60px` 纯图标，带 Akari 式左侧发光指示轨与右边缘拖拽/切换手柄）、上下文感知标题栏（战绩页顶栏直接承载浏览器式多玩家标签条）；**本局对局**复刻 Akari 上下两行（5×2）竖向玩家卡 + 每人最近 10 场对应模式战绩（不足 10 场仅显已有）+ **闪现异位（D/F 双键位检测）**告警；**战绩查询**内置同局排位锚点反推的 **预估海斗隐藏分** |
| **覆盖层 UI** | **全面对标 HexBox 五面悬浮体系** | 5 个独立 Win32 透明置顶不抢焦点窗口（`-32000` 屏幕外隐藏零闪烁）：选人覆盖层、**紧贴游戏强化三选一选取 UI 正上方的紧凑强化推荐条（三槽 1:1 垂直对齐）**、顶部阵亡提示条、右侧实时流派参考、右侧本局十人速览 |
| **对局自动化** | **L2 可选扩展，默认全部关闭** | 自动接受、自动选/禁人、快捷发送战绩、导入符文等涉及 LCU 写入的能力隔离在独立分区，默认关闭并带风险提示 |
| **海斗核心指标** | **展示胜率 + 选取率 + 本命评级 + 协同理由** | 严格区分口径并实读 101 真字段：物品/加点为本英雄 101 实测胜率+选取率；强化为「101 全局胜率（标明全局口径）+ 101 本命 `augment_json_irank` 选取率 & S/A/B 评级 + 协同理由」，缺项显 `—` 绝不伪造 |

---

## 2. 彻底重构 `reverse-hexdata` 解决的 6 个历史痛点

1. **终结双代码库割裂**：统一为单一 `src-tauri/` + `src/` 现代工程，彻底清理探测脚本、裸 JS 与历史兼容包袱。
2. **终结 Python sidecar 痛点**：不再需要打包 Python 运行时、管理子进程端口或解决残留进程。
3. **轮询升级为事件驱动**：用 LCU WebSocket 订阅 `gameflow` / `champ-select` 事件驱动六窗状态机，断连 100ms 内隐藏并清空所有覆盖层。
4. **WinRT 原生 OCR 提速 4 倍 + 热键冲突规避**：Rust 直接调用 `Windows.Media.Ocr`，限定窗口类名 `RiotWindowClass`，默认热键改为本机实测零冲突的 **`F8`**（备选 `Alt+`` / `F7`，彻底避开微信 `Alt+A`、QQ/LoL 自施法 `Alt+Q`、Steam/LoL `F12`、NVIDIA Overlay `Alt+Z/R/F1~F10` 与 PowerToys `Alt+Space`），启动时自动执行 Win32 `RegisterHotKey` 冲突探测。
5. **突破 LCU 21 场查询上限**：首次查询如实标注 LCU 上限 ~21 场，同时用本地 SQLite 增量落库，长期使用自然沉淀完整历史与个人基准。
6. **固化全部实测口径与避坑规则**：WeGame 下 `lockfile` 为空自动回退 `LeagueClientUx` 日志；胜负以 `me.win` 推导绕开 ARAM 双 `true` 缺陷；队列严格隔离 `2400/3270 (KIWI)`、`450 (ARAM)`、`420/440 (CLASSIC)`。

---

## 3. 数据源与指标口径映射（基于实测代码 `hex101.py` 与 LCU 核验）

| 能力模块 | 数据源 | 证据等级 | 实测字段与口径说明 |
|---|---|---|---|
| **强化全局胜率 & 排名** | 101 `fuwen_aram_rune_rank_v2?augmentid_level=255` | **已验证** | 实测包含 `winRate`、`winRank`、`pickRate`、`pickRank`、`bestHeroIds`；UI 明确标注「全局胜率」 |
| **本命全量强化评级 & 选取率** | 101 `fuwen_hero_rank` → `augment_json_irank` | **已验证** | 必须读 `augment_json_irank`（`augment_json` 每品质截断前 10 会漏）；含本命 `pickRate`、`grade (S/A/B)`、`rank`；与全局胜率按官方 `augmentId` 合成 |
| **强化官方名称 & 真实图标** | `game.gtimg.cn/.../kiwi_augments.json`（241 条） | **已验证** | 提供 `name_cn`、`level`、`desc`、`large_Icon`，同时作为 OCR 名称匹配词典 |
| **海斗物品/加点胜率 & 选取率** | 101 `fuwen_hero_rank`（`itemout` / `itemshoes` / `itemcore_json` / `itemone_json` / `skill_json`） | **已验证** | 全部自带本英雄海斗 `winRate` 与 `pickRate`（`itemcore_json` / `skill_json` 率为万分之一单位） |
| **海斗英雄胜率 & 搭档** | 101 `fuwen_aram_hero_rank_v2` + `championid_json` | **已验证** | 173 位英雄含 `winRate` / `pickRate` 与 `dtstatdate`（无场次字段，绝不虚构场次） |
| **英雄头像 & 装备图标** | Riot Data Dragon CDN（当前 `16.23.1`）+ 本地磁盘缓存 | **已验证** | `/img/champion/<ID>.png`、`/img/item/<ID>.png`、`/img/champion/splash/<ID>_0.jpg` |
| **战绩 / 选人队友 / 实时装备** | LCU API + Live Client Data (`127.0.0.1:2999`) | **已验证** | 10 人 fan-out 5 并发异步加载（60s 缓存 + SQLite）；Live Client 提供已购装备、当前金币、复活倒计时 |
| **局内 10 人实时 PUUID 映射** | Live Client `playerlist` × LCU `gameflow/session` | **需实测验证** | 真机对局核验 `riotId` → `puuid` 绑定，未就绪项显式空态 |
| **预估海斗隐藏分（对标 HexBox）** | LCU 近期对局 × 同局玩家 `ranked-stats` | **可本地近似复现** | 官方无海斗 MMR 且 WeGame `teamelo` 已下线；复现 Hexdata/HexBox 同原理——抓取近 N 场同局非开黑玩家排位段位锚点加权反推匹配池水位，踢出好友车队去偏，显式标明「非官方 / 置信区间 / 锚点覆盖率」，有效对局 <5 场显式留空 |
| **闪现异位检测（复刻 Akari）** | LCU 玩家近期对局 `spell1Id / spell2Id` | **已验证** | 统计近期对局中闪现（ID=4）位于 D/F 键位的分布，双键位均出现即告警并展示 D/F 比例 |
| **海斗推荐符文 / 精确开黑** | LCU / 101 | **不可得** | 101 海斗无符文字段；LCU 无 `partyId`（仅通过好友列表标注「好友」）；个人评分使用透明四维自相对评分 |

> **合规与使用声明**：Riot 公开第三方开发者政策禁止面向公众分发的应用展示强化/竞技场及未获许可物品胜率。本工具按你的要求展示海斗强化与物品胜率，因此**定位为严格个人本地自用，不公开分发、不提供商业账号或远端分发服务**，且绝不触碰游戏内存或注入进程。

---

## 4. 仓库目录规划（`D:\ClaudeWorkspace\Code\LeagueKit`）

```text
LeagueKit/
├── docs/
│   ├── ARCHITECTURE_PLAN.md      # 架构与重构定稿方案
│   └── ui-design-preview.html    # Akari 主窗 × HexBox 覆盖层高保真静态设计稿
├── src-tauri/
│   ├── Cargo.toml
│   ├── tauri.conf.json           # 6 窗口声明 + capability ACL + 托盘驻留
│   └── src/
│       ├── main.rs               # 单实例锁、托盘、就绪探针后再显主窗
│       ├── fsm/                  # LCU WebSocket 驱动状态机
│       ├── lcu/                  # WeGame/Riot 凭据探测、HTTP、WSS
│       ├── live_client/          # 127.0.0.1:2999 实时数据（仅 InProgress）
│       ├── sources/              # 101 强化/出装/英雄榜 + gtimg 目录 + DDragon 缓存
│       ├── ocr/                  # RiotWindowClass 锚定 + WinRT OCR + 三级名称匹配
│       ├── overlay/              # Win32 样式、(-32000,-32000) 隐藏、1920x1080 归一化
│       ├── storage/              # SQLite 增量战绩、玩家备注、布局配置
│       ├── scoring/              # 四定位自适应百分制评分引擎（输出/硬辅坦/软辅功能/战士 + 上中下等马/车队大哥/混子标签）
│       └── automation/           # L2 默认关闭扩展（独立权限门控）
└── src/
    ├── design-system/            # 磨砂暗色玻璃 Token、稀有度语义组件、空态组件
    ├── stores/                   # Pinia Store（同步 Tauri Event）
    └── windows/
        ├── main/                 # Akari 风格主窗（可折叠侧栏 + 顶栏玩家标签 + 战绩/十人/海斗/工具/设置）
        ├── overlay-draft/        # HexBox 风格选人覆盖层（海斗 5 槽+备战席 / 峡谷 10 人板）
        ├── overlay-augments/     # HexBox 紧凑强化推荐条（紧贴选取 UI 正上方，三槽 1:1 对齐）
        ├── overlay-build/        # 实时流派参考侧栏（胜率+选取率+已购高亮+加点）
        ├── overlay-players/      # 局内十人紧凑浮层
        └── overlay-death/        # 阵亡倒计时 + 下一件大件差额条
```

---

## 5. 分阶段实施路线图（M0 → M4）

- **M0 · 壳与状态机基座**：初始化 Tauri 2 + Vue 3 + Tailwind v4；实现 6 窗口创建、Win32 覆盖层样式与 `-32000` 隐藏；完成 WeGame/Riot LCU 发现与 WebSocket FSM。
- **M1 · Akari 风格主窗口与战绩库**：可缩放左侧导航栏、顶栏多玩家标签条、SQLite 增量战绩库、`me.win` 胜负修正、自相对评分与数据口径页。
- **M2 · HexBox 风格海斗局内闭环**：101 `augment_json_irank` + `fuwen_aram_rune_rank_v2` + `gtimg` 聚合；选人覆盖层；Rust WinRT OCR 强化三选一横条（胜率+选取率+评级+协同理由）；实时流派参考（胜率+选取率+已购高亮）；阵亡提示。
- **M3 · 本局十人实时分析与峡谷适配**：真机验证局内 10 人 PUUID 映射、主窗/浮层 5v5 联动、峡谷选人 10 人板与分路出装符文。
- **M4 · 分级工具箱、布局编辑器与安装包**：L1/L2 工具箱（L2 默认关）、1920×1080 归一化拖拽编辑器、NSIS 安装分发。

---

## 6. 多维 Review 与评分引擎 v2 定稿补充（M0 实施准绳）

### 6.1 数据通道与限流策略
- **SGP 主通道 + LCU 自动降级**：优先通过本地 LCU `entitlements` token 调用腾讯 SGP `match-history-query/v1/.../SUMMARY?tag=q_2400`，1 次请求直接获取同模式完整 10 人明细（含 `totalHealsOnTeammates` / `totalDamageShieldedOnTeammates` / `damageSelfMitigated` / `timeCCingOthers` / `enemyChampionImmobilizations` / `playerAugment1..6`）并突破 LCU 21 场上限；SGP 不可用时自动平滑降级 LCU。
- **海斗隐藏分分层预算**：SQLite 持久化 `puuid -> ranked_tier`（7 天 TTL）；战绩页按 `4 req/s` 限速队列反推本人/选中玩家，本局十人页优先读缓存与排位段位、对陌生人按需补算，杜绝开局并发暴击 1000+ 接口。

### 6.2 覆盖层实战稳定性契约
- **全屏独占检测**：进入对局前只读检查 LoL `Config/game.cfg` 的 `WindowMode`（`0=全屏独占 / 1=窗口 / 2=无边框`），若为 `0` 主动在主窗与托盘提示切无边框（不擅自修改游戏配置）。
- **物理客户区 + 16:9 安全盒锚定**：所有覆盖层坐标与 OCR 裁剪框锚定 `RiotWindowClass` 的 `GetClientRect + ClientToScreen` 真实物理矩形，按高度反推 16:9 居中安全盒兼容多屏/DPI/带鱼屏；支持按住 `Alt` 临时解锁拖动微调。
- **热键体系（本机 Win32 `RegisterHotKey` 实测定稿）**：
  - 强化三选一 OCR：**`F8`**（默认，备选 `Alt+`` / `F7`）；刷新卡片再按一次 `F8` 重扫，`Esc` 或 15 秒自动收起；平时 **0 后台轮询截屏**；
  - 局内十人/流派侧栏显隐：**`F6`**；
  - 启动时自动执行 Win32 `RegisterHotKey` 冲突探测，规避 `Alt+A`（微信）、`Alt+Q`（QQ/LoL 自施法）、`F12`（Steam/LoL 截图）、`Alt+Space`（PowerToys）、`Alt+Z/R/F1~F10`（NVIDIA）与 `F1/F3`（Snipaste）。
- **断连去抖与清场**：主窗 LCU 断连 3 秒去抖防闪烁；游戏窗口消失或断连后覆盖层 **100ms 内归位 `(-32000, -32000)`**。

### 6.3 评分引擎 v2（三代理会审定稿）
1. **软混合 5 定位权重（彻底废除 `max()`）**：用 `champion.json` 先验 + 局内 `item.json` 成装属性算出 5 类倾向（输出 / 坦控前排 / 开团辅 / 软辅功能 / 战士）的软概率 $\vec{\alpha}$，线性混合出唯一权重 $\vec{w}_{\text{final}} = \sum \alpha_k \vec{w}_k$，根除双栖英雄 +4.8~9.6 分选择性膨胀。
2. **去零和截尾基准 `TrimMean_G`**：核心产出相对本局 10 人去掉最高/最低后的截尾均值与分均产出标定，防止天胡队友（如火男/歌利亚血牛）吸干正常队友占比或污染软辅分母。
3. **海斗专项公平性**：
   - 降低纯 KDA 权重，引入 `totalTimeSpentDead / gameDuration` 与封顶经济转化率 `min(1.0, goldSpent / goldEarned)`（实测 `q_2400.json` 存在 `goldSpent > goldEarned`），保护战略送死买装、识别憋钱铁王八；
   - 控场禁用注水的 `totalTimeCrowdControlDealt`，采用 `timeCCingOthers`（SGP 下融合 `enemyChampionImmobilizations`）；
   - 单局胜负外置为单次 `±3.5` 分，不与定位内权重重复计权；
   - LCU 降级缺软辅治盾字段时启用**掩码重归一化**，治盾显 `—` 并标橙色 `LCU口径·缺治盾`。
4. **贝叶斯收缩 + 无死区三层标签**：
   - 过滤 `<300s` 重开局；收缩分 $\hat{S} = (\sum w_t S_t + 3\times 70)/(\sum w_t + 3)$；`n < 5` 显 `—` 不贴标签，`5 <= n < 10` 标初评/低置信并屏蔽负面警示标签；
   - **主梯队（零死区）**：上等马 `>= 79` / 中等马 `[64, 79)` / 下等马 `< 64`；
   - **胜负形态后缀**：高分低胜标「尽力局」，低分高胜标「顺风躺赢」；
   - **独立叠加徽章**：「👑 车队大哥」（好友或共现 `>=3` 场，领先不含自己的其余车友均差：2人 `+9.0` / 3人 `+9.5` / 4–5人 `+10.5` 且 $\hat{S} \ge 79$）；「🐟 隐身混子」（`n >= 8`，参团 `<55%` 且主定位纯核心分 `<58` 且塔伤 `<10%`）；「⚡ 闪现异位」（带闪现局中少数键位 `>=2` 次且 `>=15%`）。

### 6.4 协同理由与版本缓存
- **强化协同理由**：纯本地确定性规则模板（强化词条标签 × 已购装备 × 敌方阵容特征 × 101 本命 rank），零延迟零编造；无命中规则时展示 `101 本命 Rank #X · 效果摘要`。
- **跨版本缓存自失效**：缓存绑定 `ddragon_version + 101_dtstatdate`，换大版本自动刷新。
