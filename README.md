# LeagueKit

**LeagueKit v1.8.0** 是一款面向《英雄联盟》国服（海克斯大乱斗 KIWI / 极地大乱斗 ARAM / 召唤师峡谷排位）的本地只读桌面辅助与复盘工具，基于 **Tauri 2 + Rust + Vue 3 + Tailwind CSS** 构建。

> **合规声明**：本工具严格只读，仅通过官方本地 LCU / SGP / Live Client Data (`127.0.0.1:2999`)、DXGI / Win32 GDI 屏幕区域截图、本地静态链接 ONNX Runtime（`ort`）驱动的 PaddleOCR v5 + v4 双模型 ONNX 引擎与官方图标匹配工作；**绝不读取游戏内存、绝不注入进程、绝不修改客户端文件、绝不安装底层键盘钩子**。

---

## 核心特性

- **暗曜鎏金桌面工作台与双评分引擎（v3）**：采用全新「暗曜鎏金蓝图（Obsidian Gilded Blueprint）」设计系统（见 [DESIGN.md](DESIGN.md)），零 `backdrop-filter` 实体层级与 45° 鎏金切角覆盖战绩复盘、本局 5×2、海克斯数据 101 与 12 列双栏设置台；海克斯大乱斗（2400/3270）与召唤师峡谷排位（420/440）物理隔离独立建模，涵盖五定位软混合权重、海斗隐藏分半圆弧仪表盘、单局伤害/承伤双条、10 秒复盘错题本、车队化学反应矩阵、个人符文胜率审计与国服跨大区 SGP 自动探测。
- **海斗年度总结报告（13 屏典藏 & 2x PNG 导出）**：按需一键生成「羊皮鎏金」年度报告，支持五定位真实战绩分布、软辅/前排/输出自适应主高光、8 类怪癖诊断书与全出血黑曜年度典藏名片，提供 8 屏精华 / 13 屏完整 / 年度名片导出与一键隐私打码。
- **零遮挡局内覆盖层**：100% 点击穿透的选人备战席补位与版本变动角标、海斗强化三/四选一高分胜率与双符文质变联动、动态多流派实时出装切换、送泉/大赏金提醒与阵亡针对出装复盘（默认 `F6` 显隐，支持自定义热键录制）。
- **低开销本地运行与一键静默更新**：硬件加速 DXGI 捕获、安装包内置 PP-OCRv5 + v4 双模型本地识别（免语言包、支持多比例分辨率）、EcoQoS 后台线程池与本地图标磁盘缓存；顶栏按需检查 GitHub Releases，强制校验 `SHA256SUMS.txt` 后静默覆盖原安装目录并保留全部本地数据。

---

## 界面预览

### 1. 海斗年度总结报告 · 五定位自适应与典藏名片
![海斗年度总结报告五定位自适应与典藏名片](docs/screenshots/annual-report-roles.png)

### 2. 主窗口 · 战绩复盘、10 秒错题本与 v3 评分
![主窗口战绩复盘与10秒复盘](docs/screenshots/main-history.png)

### 3. 选人零遮挡覆盖层 · 阵容缺口体检与版本平衡角标
![选人零遮挡覆盖层](docs/screenshots/overlay-draft.png)

### 4. 局内海斗强化推荐与动态多流派针对出装（`F6` 显隐）
![海斗强化推荐覆盖层](docs/screenshots/overlay-augments.png)

<p align="center">
  <img src="docs/screenshots/overlay-build-death.png" alt="动态多流派实时切换与符文联动针对出装" width="520" />
</p>

<details>
<summary>展开更多界面截图（车队化学反应、个人符文审计、熟人雷达、更新弹窗）</summary>

- **车队化学反应矩阵**：![车队化学反应矩阵](docs/screenshots/main-duo-chemistry.png)
- **个人符文胜率审计**：![个人符文胜率审计](docs/screenshots/main-hex-audit.png)
- **本局 5v5 熟人雷达**：![本局对局与撞车熟人雷达](docs/screenshots/main-ongoing-radar.png)
- **应用内一键更新弹窗**：![应用内一键更新弹窗](docs/screenshots/update-modal.png)

</details>

---

## 最新版本 · v1.8.0（2026-12-29）

- **主窗口「暗曜鎏金蓝图」全新视觉重构与 `DESIGN.md` 落地**：全面重塑主窗口导航壳层、全景召唤师指挥横幅（半圆弧海斗隐藏分仪表盘 + 五维 KPI）、单局伤害/承伤双条与 10 人阵容、本局 5×2、海克斯数据 101、12 列双栏设置控制台与更新弹窗；全线零 `backdrop-filter` 渲染，完整保留所有既有功能、年度报告独立美学与 5 个局内透明覆盖层。
- **冷启动 LCU / WS 召唤师秒级同步与单写者强制刷新**：新增 `current-summoner` WS 实时订阅与 5s 握手超时，缺失召唤师/SGP 时自动快速探测并将 4 路次级探测并发执行，顶栏「刷新」直连 FSM 单写者通道并绕过断连防抖，彻底消除冷启动等待 30 秒才绑定账号的延迟。
- **全栈并发与边界可靠性加固**：修复同端口登出/切号导致的旧账号/SGP 残留与前端 `isSelf` 标签错乱，确保 `bootstrap()` 任意非关键 IPC 失败仍可靠触发 `frontend_ready` 唤醒局内浮层，并补齐全局通知 Toast、断连离线缓存态、设置页安全保存/卸载刷盘及多面板异步防竞态与重试。

完整更新历史请查阅 [CHANGELOG.md](CHANGELOG.md)（机器可读版本见 [src/data/changelog.json](src/data/changelog.json)）。

---

## 使用要求

1. **显示模式**：请在英雄联盟客户端内设为 **无边框窗口模式（Borderless）**，独占全屏下 Windows 无法叠加外部覆盖层。
2. **管理员权限**：国服客户端 / WeGame 常以高完整性权限运行，Release 版本已内嵌 `requireAdministrator` 清单，启动时请允许 UAC 提权以保证覆盖层置顶与全局热键生效。
3. **系统环境**：Windows 10 / 11（64 位）；OCR 模型与词典已随安装包内置，无需额外安装 Windows 简体中文语言包。

---

## 本地开发与构建

```bash
pnpm install
pnpm build
./scripts/fetch-ocr-models.ps1
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
pnpm tauri build --bundles nsis
```

---

## 隐私、代码签名与许可证

- **零遥测与本地存储**：本程序不含任何遥测、统计上报或广告，战绩缓存与配置仅保存在本机 `%APPDATA%\LeagueKit`；网络请求仅限本机回环只读接口、公开游戏静态数据/官方公告、Apache-2.0 开源 OCR 模型（SHA-256 校验）与 GitHub Releases 更新检查。
- **代码签名策略**：详见 [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md)（通过 [`.github/workflows/release.yml`](.github/workflows/release.yml) 公开源码构建并接入 SignPath Foundation 免费开源签名流水线）。
- **开源协议**：本项目采用 [MIT License](LICENSE) 发布。
