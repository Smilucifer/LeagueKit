# LeagueKit

**LeagueKit v1.1.0** 是一款面向《英雄联盟》国服（海克斯大乱斗 KIWI / 极地大乱斗 ARAM / 召唤师峡谷排位）的本地只读桌面辅助与复盘工具，基于 **Tauri 2 + Rust + Vue 3 + Tailwind CSS** 构建。

> **合规声明**：本工具严格只读，仅通过官方本地 LCU / SGP / Live Client Data (`127.0.0.1:2999`)、Win32 GDI 屏幕区域截图、纯 Rust 本地 PaddleOCR v4 ONNX（`tract-onnx`）与 Windows 原生 `Windows.Media.Ocr` 工作；**绝不读取游戏内存、绝不注入进程、绝不修改客户端文件、绝不安装底层键盘钩子**。

---

## 核心功能

- **战绩复盘与独立双评分引擎（v3）**
  - 海克斯大乱斗（2400/3270）与召唤师峡谷排位（420/440）物理隔离独立建模，五档梯队（S/A/B/C/D）、27 项趣味与实力标签、闪现 D/F 异位审计、开黑车队识别与海斗隐藏分预估（v2 稳健估计）。
- **零遮挡选人覆盖层（`overlay-draft`）**
  - 海斗 / 大乱斗：支持「选择你的英雄」首发 2/3 卡自动 OCR 识别与备战席 10 槽位 1:1 头像正下方对齐；评级严格按海斗胜率分位计算（S/A/B/C/D 与 `★` 推荐完全单调一致）。
  - 召唤师峡谷：自动切换分路 BP 简报模式。
- **海斗强化三/四选一推荐（`overlay-augments`）**
  - 近不透明黑曜石暗金海克斯 UI，悬浮于原生强化卡与金币堆上方零遮挡，兼容 3 选 1 与 4 选 1 奇遇。
  - 结合 101 本命评级、高分段千万场分轮胜率（识别后期慎抓陷阱）、对局敌我阵容冲突检测，以及等价金币估值（自动识别卡面赠金 / 锻造器 / 额外属性加成）。
- **符文联动 + 阵亡复盘动态出装（`overlay-build` & `overlay-death`）**
  - 解析 101 完整 6 神装高胜率出装表与 6 格后期备选神装池。
  - 深度联动已选海克斯符文（含设置页自定义特殊出装流程如「装甲冲击→锁子甲」「攻击附带法伤→界弓」，以及 7 大符文族自动配装）。
  - 每次阵亡自动核查敌方 5 人实时已购装备，针对叠甲、叠魔抗、堆血/心之钢、高回复、多盾、多暴击、多魔伤/物伤与强控给出点名针对出装与买装金币差额。
- **三引擎全局热键**
  - `RegisterHotKey` + `RIDEV_INPUTSINK` Raw Input + `30ms WM_TIMER GetAsyncKeyState` 三重冗余（默认 `F8` 手动触发强化 OCR、`F6` 显隐右侧浮窗），不拦截 `Esc`。
- **双通道高精度识别引擎（纯 Rust PaddleOCR v4 ONNX + 官方图标校验）**
  - 启动后按需下载 Apache-2.0 官方 `ch_PP-OCRv4_rec_mobile.onnx` 与字典至 `%APPDATA%\LeagueKit\models\`（强制 SHA-256 校验），零 Python / 零外部 DLL，自适应白字标题定位 + 官方 `large_Icon` 32×32 NCC 弱卡兜底 + 多帧不回退自愈；离线或下载中自动回退升级版 WinRT OCR。
- **应用内一键静默更新**
  - 自动检查 GitHub Releases 最新版本，支持直连与国内加速镜像回退，强制校验 `SHA256SUMS.txt` 后静默覆盖原安装目录并自动重启，战绩库、OCR 模型与布局配置全部保留。

---

## 使用要求

1. **游戏显示模式**：请在英雄联盟客户端内设置为 **无边框窗口模式（Borderless）**，独占全屏下 Windows 无法叠加外部覆盖层。
2. **管理员权限**：国服客户端 / WeGame 常以高完整性权限运行，Release 版本已内嵌 `requireAdministrator` 清单，启动时请允许 UAC 提权以保证覆盖层置顶与局内热键稳定生效。
3. **系统要求**：Windows 10 / 11（64 位），系统需已安装中文（简体）语言包以启用 `Windows.Media.Ocr`。

---

## 本地开发与构建

```bash
# 安装前端依赖
pnpm install

# 前端类型检查与构建
pnpm build

# Rust 单元测试与静态检查
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings

# 打包 Windows NSIS 安装包
pnpm tauri build --bundles nsis
```

---

## 隐私与网络连接说明

- 本程序**不含任何遥测、统计上报、广告或第三方用户数据收集**，所有战绩缓存与布局配置均仅保存在本地 `%APPDATA%\LeagueKit`。
- 网络访问仅限本机回环（`127.0.0.1` 的 LCU / Live Client Data 只读接口）、公开游戏数据接口（Riot Data Dragon、腾讯 101 / gtimg 与 SGP 只读战绩查询）、官方开源 OCR 模型下载（ModelScope / HuggingFace `RapidOCR` Apache-2.0 模型，带 SHA-256 校验）以及 GitHub Releases 版本检查与更新包下载（带 `SHA256SUMS.txt` 校验）。

---

## 代码签名与许可证

- 代码签名策略见 [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md)（已接入 [`.github/workflows/release.yml`](.github/workflows/release.yml) 公开源码构建与 SignPath Foundation 免费开源签名流水线；在开源签名审批生效前，Windows 11 开启「智能应用控制（Smart App Control）」的设备可能会阻止未签名安装包运行）。
- 本项目采用 [MIT License](LICENSE) 开源发布。

