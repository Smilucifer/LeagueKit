# LeagueKit

**LeagueKit v1.12.0** 是面向《英雄联盟》国服的桌面辅助与复盘工具，支持海克斯大乱斗（KIWI）、极地大乱斗（ARAM）和召唤师峡谷排位。应用基于 **Tauri 2 + Rust + Vue 3 + Tailwind CSS** 构建。

> **只读运行**　通过 LCU、SGP 和 Live Client Data 获取游戏数据，用 DXGI / Win32 GDI 截取指定区域，在本机识别文字与图标。不读取游戏内存、不注入进程、不修改客户端文件、不安装底层键盘钩子。

## 下载与更新

前往 [GitHub Releases](https://github.com/Smilucifer/LeagueKit/releases) 下载 Windows x64 版本。已安装的用户可点击左上角版本号，选择「检查更新」。首次从旧版升级前，请查看[旧战绩库升级与恢复](#旧战绩库升级与恢复)。

| 文件 | 用途 |
| --- | --- |
| `LeagueKit_1.12.0_x64-setup.exe` | 推荐安装版，内置 PP-OCRv5 和 v4 模型及词典。 |
| `LeagueKit_1.12.0_x64-portable.exe` | 免安装单文件。若本机缺少模型，首次启动会联网下载并校验。 |
| `SHA256SUMS.txt` | 两个程序的 SHA-256 校验值。可在下载目录用 PowerShell 执行 `Get-FileHash .\LeagueKit_1.12.0_x64-*.exe` 核对。 |

## 最新版本 · v1.12.0（2026-12-31）

- **单局卡片信息层级重构**　主行评分左侧荣誉槽收窄至 `48px` 并严格仅保留 `MVP` / `SVP`（普通局留白以凸显高光局）；展开区复盘上方移除重复的海克斯文字框，仅展示完整的本局高光勋章（无高光时自动折叠）。
- **多杀视觉阶梯与五杀强化**　将展开区首位的五杀升级为 `★ 五杀` 实心鎏金渐变徽章配暖金辉光，同步加深四杀亮金边框与底色，清晰拉开双/三杀、四杀、五杀三级视觉层次。
- **海克斯 0 延迟暗曜浮层**　外层海克斯圆标升级为挂载至顶层的无延迟暗曜浮层（按棱彩/黄金/白银着色并自动避让边缘、滚屏即关），彻底替代延迟明显的浏览器原生 `title`。

查看[完整更新历史](CHANGELOG.md)或[应用内更新日志](src/data/changelog.json)。

## 核心特性

- **战绩复盘**　[暗曜鎏金工作台](DESIGN.md)支持国服跨大区查询、伤害与承伤对比、10 秒复盘、组队表现和个人符文胜率分析。v3 表现评分为海斗（2400/3270）与排位（420/440）分别建模，独立于[海斗环境分](docs/LOBBY_SCORE.md)。
- **海斗年度报告**　按五种定位回顾年度战绩和高光。可导出 8 屏精华、13 屏完整报告或年度名片，支持 2 倍分辨率 PNG 和一键隐私打码。
- **局内覆盖层**　查看选人补位、版本变动、三选一或四选一强化推荐、符文联动、实时出装和阵亡复盘。默认按 `F6` 显隐，可在设置中更换热键。
- **强化搜索**　可按名称、编号、拼音、首字母或常用别名查找。例如输入 `zghs` 或「法爆」查找珠光护手。只有一个候选时按回车即可添加，还可以继续搜下一枚。
- **分次补录**　保存时会保留还没补齐的数量。地图直接发放的强化请选择「其他 / 地图奖励」，避免误算为质变结果。识别错了可点「忽略剩余」。校正只影响本局推荐，赛后战绩仍按客户端记录展示。
- **本地识别与更新**　PaddleOCR 双模型配合图标识别，支持多种屏幕比例。应用内更新会先对照 `SHA256SUMS.txt` 校验安装包，再执行覆盖安装。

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

## 使用要求

1. **系统环境**　Windows 10 / 11（64 位），无需额外安装 Windows 简体中文语言包。
2. **显示模式**　请在游戏内选择**无边框窗口模式（Borderless）**，以免独占全屏遮挡覆盖层。
3. **管理员权限**　正式版启动时会请求 UAC 提权，以便覆盖层和全局热键配合高权限运行的国服客户端或 WeGame。

---

## 旧战绩库升级与恢复

首次打开按局号存储的旧库时，LeagueKit 会检查数据库所在磁盘的可用空间。预留量为数据库逻辑大小的 3 倍加 16 MiB，用于备份、事务日志和索引构建。应用会先创建并校验 `%APPDATA%\LeagueKit\leaguekit.db.pre-match-key.bak`，备份包含已提交到 WAL 的数据。之后在一个事务中分批迁移。升级完成后备份留在本机，包含战绩和备注，请妥善保管。

若启动提示失败，请保留原库和备份，检查空间、权限及文件占用后重试。取消会退出程序。升级成功后，旧版无法直接使用新库。需要回退时，先退出所有 LeagueKit 实例，将当前 `leaguekit.db` 与同名的 `-wal`、`-shm`、`-journal` 文件（如有）一起另存到独立目录。确认原位置没有这些文件后，把备份**复制**为 `leaguekit.db`，再用旧版打开。备份只包含升级前的数据，回退时请保留新版写入的记录。

## 本地开发与构建

请在 Windows 上准备 Node.js 22、pnpm 9、Rust stable（含 Clippy）和 MSVC C++ 构建工具。在仓库根目录用 PowerShell 执行以下命令。前端测试、类型检查与 Rust 检查也会在 [GitHub Actions](.github/workflows/check.yml) 中运行。

```powershell
pnpm install --frozen-lockfile
pnpm test
pnpm build
./scripts/fetch-ocr-models.ps1
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
pnpm tauri build --bundles nsis
```

调试桌面应用可运行 `pnpm tauri dev`。安装包输出到 `src-tauri/target/release/bundle/nsis/`。客户端联动、旧库升级和局内识别的验证步骤见[实机测试清单](docs/REAL_MACHINE_TEST_CHECKLIST.md)。

### 项目结构

| 目录 | 内容 |
| --- | --- |
| [src](src) | Vue 窗口、组件、Pinia 状态和 IPC 类型 |
| [src-tauri/src/lcu](src-tauri/src/lcu) | 客户端通信、战绩同步、环境分与年报 |
| [src-tauri/src/storage](src-tauri/src/storage) | SQLite 读写、升级前备份和迁移 |
| [src-tauri/src/ocr](src-tauri/src/ocr) | 屏幕捕获、PaddleOCR、卡片匹配与跟踪 |
| [src-tauri/src/fsm](src-tauri/src/fsm) | 游戏阶段、覆盖层调度和赛后同步 |
| [tests](tests) | 前端回归测试。Rust 单元测试放在相应模块中 |

---

## 隐私、代码签名与许可证

- **本地存储**　安装版与免安装版共用 `%APPDATA%\LeagueKit` 下的战绩缓存和配置。程序不含遥测、统计上报或广告。联网功能包括战绩与段位查询、游戏数据与公告、OCR 模型下载和版本更新。
- **代码签名**　[发布工作流](.github/workflows/release.yml)支持可选的 SignPath 签名。签名状态以对应版本的发布说明为准，详见[代码签名策略](CODE_SIGNING_POLICY.md)。
- **开源协议**　本项目采用 [MIT License](LICENSE) 发布。
