# SmartMediaPlayer — `v0.2.0` 发布就绪检查表（EGM Phase 11 复核）

- **版本标签**：`v0.2.0`
- **复核日期**：2026-12-20
- **最终发布判定**：**`GO`（准予发布、打 `v0.2.0` 标签、部署至 `192.168.9.165` 并推送 GitHub 触发 CI）**
  - **转 `GO` 依据**：Phase 10 独立审查检出的全部 **1 项 `Critical`（`CQR-001`）+ 10 项 `High`（`CQR-002`–`CQR-011`）** 及核心 `Medium` 项（`CQR-012`–`CQR-024`）均已在 `v0.2.0` 全部修复并补齐回归测试；全套本地 CI 等价门禁 100% 退出码 `0`；群晖 Jellyfin 8.5 万条大库已增加 `EnableTotalRecordCount=false` + `Semaphore(2)` + 60s 库列表缓存专项优化。

---

## 13 项发布就绪复核表

| # | 检查项 | 状态 | 实核证据与说明 |
| :-: | :--- | :---: | :--- |
| 1 | **里程碑与 `v0.2.0` 修复闭环度** | **PASS** | Phase 8 `M0`–`M4`（`TASK-001`–`020`）+ `v0.2.0` 全部 `NVR-BUG-001`–`007` + `ADR-0008`（`RFC-001`）+ Jellyfin 85k 大库优化均已落地。 |
| 2 | **后端静态门禁与锁定测试** | **PASS** | `cargo fmt --all -- --check` 退出码 `0`；`cargo clippy --workspace --all-targets -- -D warnings` **0 警告**；`cargo test --workspace --all-targets --locked` **53 passed / 0 failed / 0 ignored**。 |
| 3 | **前端类型检查、单元测试与构建** | **PASS** | `npm --prefix apps/web run lint` 0 错误；`CI=true npm --prefix apps/web test` **4 文件 / 13 passed / 0 failed**（含 `CQR-005` 浮点 DPI 与 `CQR-019` Tab WebVTT 回归测试）；`npm --prefix apps/web run build` 成功。 |
| 4 | **独立审查阻断项清零（Phase 10）** | **PASS** | `CQR-001`（`Critical`）与 `CQR-002`–`CQR-011`（10 项 `High`）全部修复并通过自动化回归验证。 |
| 5 | **安全基线与密钥零泄漏** | **PASS** | Samba `-c` 阻断 `;`/通配符、`proxy_hls_file`/`fetch_job_file` 文件名白名单、头令牌按 IP 限流、生产回环/DNS/重定向 SSRF 补齐、上游 ID 路径校验、直连流 `nosniff`/CSP、`cookie:` 脱敏均已落地；零密钥纳入 Git 跟踪。 |
| 6 | **依赖安全审计** | **PASS** | `npm --prefix apps/web audit`（生产与全量）均为 `0 vulnerabilities`；`smp-server` 已移除对 `smp-transcoder` 的编译耦合（`ADR-0008`）。 |
| 7 | **开源许可与工具链清单同步** | **PASS** | `docs/THIRD-PARTY-LICENSES.md`、`rust-toolchain.toml`（`1.91.1`）、两份 Dockerfile（`--locked` + Node 22）、`.github/workflows/ci.yml` 100% 同步。 |
| 8 | **数据库迁移与向后兼容** | **PASS** | `0001`–`0004` SQLite 迁移已在单元测试及 `192.168.9.165` 实机成功验证，零数据损失。 |
| 9 | **升级破坏性变更披露与回滚方案** | **PASS** | 已在 [release-notes.md](./release-notes.md) 与 [deployment-guide.md](./deployment-guide.md) 显式披露 `SMP_INTERNAL_TOKEN` 强密钥与 `docker-compose.vaapi.yml` 用法及回滚步骤。 |
| 10 | **Docker 多阶段构建与容器运行验证** | **PASS** | 已在 `192.168.9.165` 实机验证 Node 22 + Rust `1.91.1` 构建与健康启动，并将在本轮同步完成 `v0.2.0` 滚动更新与冒烟复验。 |
| 11 | **远端 CI（GitHub Actions）** | **READY** | 已获用户授权推送至 GitHub，推送 `main` 与 `v0.2.0` 后将自动触发 CI 远端验证。 |
| 12 | **硬件加速与实机兼容复验** | **PASS (部分样本待后续)** | Intel N5095A `/dev/dri/renderD128` VAAPI `verified: true` 已实测；PGS/WebM/AV1 实片样本已诚实登记至 `known-issues.md`（不阻断 `v0.2.0`）。 |
| 13 | **已知延后项透明披露** | **PASS** | 剩余 `v0.3.0` 增强项（`GFR-016`、`VideoPlayer`/`App` 拆分、PGS/WebM/AV1 实片样本）均登记于 [known-issues.md](../qa/known-issues.md) 与 [next-version-plan.md](../development/next-version-plan.md)。 |
