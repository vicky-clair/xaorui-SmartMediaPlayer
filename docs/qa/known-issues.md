# SmartMediaPlayer — 已知问题、限制与延后项台账（EGM Phase 9）

- **治理阶段**：Phase 9 — Quality Assurance
- **更新日期**：2026-12-20
- **严重度定义**：`Critical`（阻断发布）/ `High`（需显式风险说明或短期修复）/ `Medium`（可接受权衡或后续优化）/ `Low`（体验或工程提示）

---

## 1. 当前未关闭缺陷与限制总览

> **阻断级（`Critical` / `High`）未关闭缺陷：`0` 项**。所有 Phase 4 审计识别的 `Critical`（8 项）与 `High`（5 项）问题均已在 Phase 8 `M0`–`M2` 实施并通过自动化测试验证（`review-resolution.md` 共 17 `Verified` + 1 `Resolved`）。

| ID | 级别 | 根因分类 | 问题描述与影响 | 缓解措施 / 当前状态 | 计划归属 |
| :--- | :---: | :--- | :--- | :--- | :---: |
| `KI-001` | `Medium` | 性能/架构权衡（已批准延后 `GFR-016`） | 1. 网关 `fetch_job_file` 仍以整包 `bytes()` 缓冲约 2s HLS 分片；<br>2. `TranscodeManager` 心跳更新 `last_accessed` 仍持有任务映射写锁而非 `AtomicI64`；<br>3. `FileManager` 使用同步 `std::fs` 遍历未迁至 `spawn_blocking`。在 1–2 人家庭局域网下影响可控，但在极高并发或慢速机械盘大目录递归时可能增加内存抖动与 Tokio 工作线程占用。 | 已有 256 会话上限、并发转码数上限与请求限流兜底；不阻塞当前家庭局域网发布。 | Phase 13（`TASK-OPT-001`） |
| `KI-002` | `Medium` | 代码可维护性（已批准延后） | `apps/web/src/components/VideoPlayer.tsx`（约 2,200 行）与 `apps/web/src/App.tsx`（约 1,700 行）体量较大，尚未进行结构化拆分子组件与自定义 Hooks。 | 本轮已引入 `ErrorBoundary`、单 `AbortController` 与 `tsconfig` 严格未使用检查防止回归，暂不做高风险大重构。 | Phase 13（`TASK-OPT-002`） |
| `KI-003` | `Medium` | 兼容性验证缺口 | `docs/compatibility/playback-matrix.md` 中 PGS 图形字幕烧录（仅单元测试通过）、WebM (VP9+Opus) 与 MP4 (AV1) 尚缺实机浏览器媒体样本端到端验证。 | 决策引擎与 FFmpeg 滤镜参数已有单元测试覆盖；`playback-matrix.md` 诚实标注“待实测”。 | 具备样本后补测 / Phase 13 |
| `KI-004` | `Low` | 前端打包体量提示 | Vite 生产构建中 `shaka-*.js` 独立 chunk 为 `779.91 kB`（gzip `251.03 kB`），触发 Vite 默认 500 kB chunk 告警。 | Shaka Player 为按需加载 MSE 播放内核且已做独立 chunk 拆包，可正常走浏览器长缓存，不影响运行时正确性。 | Phase 13（按需动态 `import()` 懒加载播放器） |
| `KI-005` | `Low` | 开发者 CLI 用法边界 | 从仓库根目录执行 `npx --prefix apps/web vitest run` 不会切换 cwd，导致未加载 `apps/web/vitest.config.ts`；另外本机 Windows 开发环境运行 `node v24.22.1`，而 CI 与 Docker 锁定 `node:22`。 | 始终使用 `CI=true npm --prefix apps/web test`（CI 已设 `working-directory: apps/web`）；Docker 与 CI 均严格锁定 Node 22 + `npm ci`。 | 文档说明（`deployment-guide.md`） |
| `KI-006` | `Low` | 升级部署破坏性变更提醒 | 依据 `ADR-0006`（`GFR-008`），生产模式开启 `SMP_INTERNAL_TOKEN` fail-closed 校验，若宿主机 `.env` 仍保留旧占位值 `change-me-in-env-file` 或空值，新容器将主动拒绝启动并输出明确错误日志。 | 升级前务必生成 ≥16 位随机强密钥写入 `.env` 的 `SMP_INTERNAL_TOKEN`（详见 Phase 11 `deployment-guide.md` 与 `release-notes.md`）。 | Phase 11 发布指南显式提醒 |
| `KI-007` | `Low` | 远端验证待执行 | Linux Docker 多阶段构建（Node 22 + Rust `1.91.1`）、Intel VAAPI `decode_mode` 实机 HUD 目视核验与 GitHub Actions 远端 CI 尚未执行（`QA-L5-01..03`）。 | 本地已 100% 运行所有等价 Rust/Web CI 门禁命令并全部通过；需在用户批准发布/推送后完成最终实机冒烟。 | Phase 11 发布前/发布后核验 |

---

## 2. 外部环境说明

- **YAML 静态校验工具**：本机 Python 环境未安装 `PyYAML`（`ModuleNotFoundError: No module named 'yaml'`），因此 `docs/api/openapi.yaml`、`docker-compose.yml` 与 `.github/workflows/ci.yml` 本轮仅通过人工结构复核与对应工具消费核对（`docker compose config` 与 GitHub Actions 解析将在推送/部署阶段自动校验）。
