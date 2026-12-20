# SmartMediaPlayer — 开发路线图与依赖关系（Development Roadmap）

- **治理阶段**：Phase 6 — Development Roadmap & Task Breakdown
- **日期**：2026-12-15
- **关联文档**：[milestones.md](./milestones.md)、[task-breakdown.md](./task-breakdown.md)、[review-resolution.md](../audits/review-resolution.md)

---

## 1. 里程碑执行顺序与关键路径

遵循 **"安全止血 → 纵深与稳定性 → 可观测与契约 → 前端工程化 → CI 与全量集成验证"** 的风险递减顺序：

```mermaid
flowchart LR
    M0["M0: P0 基线安全止血<br/>TASK-001 ~ TASK-005"] --> M1["M1: 纵深安全、进程可靠与配置收敛<br/>TASK-006 ~ TASK-011"]
    M1 --> M2["M2: 可观测性、状态码透传与模型收敛<br/>TASK-012 ~ TASK-015"]
    M2 --> M3["M3: 前端工程化与测试基线<br/>TASK-016 ~ TASK-018"]
    M3 --> M4["M4: CI 门禁、Docker 统一与集成测试<br/>TASK-019 ~ TASK-020"]
    M4 --> P9["Phase 9: QA 与实测验证"]

    OPT["隔离待办 TASK-OPT-001 ~ 003<br/>(未批准，顺延 Phase 13)"] -.-> P13["Phase 13: 下一版本规划"]
```

---

## 2. 任务级依赖拓扑（Critical Path & Parallelism）

### M0 内部依赖（P0 基线安全止血）
- `TASK-001`（外挂字幕脱离 argv + 移出 `smp-lan`）、`TASK-002`（`FileManager` 软链沙箱）、`TASK-003`（图片代理 XSS/OOM + `redact_text_secrets` + URL SSRF）彼此独立，可按序小步提交。
- `TASK-004`（后端 `SMP_ADMIN_TOKEN` Cookie 与豁免撤除）→ `TASK-005`（前端 401 解锁弹窗与 `api.ts` 集成）。

### M1 内部依赖（纵深安全、进程可靠性与配置收敛）
- `TASK-006`（`SMP_INTERNAL_TOKEN` 单点 fail-closed + 删 `config/default.toml` + `.env.example`/Compose）优先执行，奠定 `AppState` 构造签名与环境变量契约。
- `TASK-007`（1 行 AES-GCM 启动验密 + 原子 `0o600`）依赖 `TASK-006` 的 `main.rs` 清理（同改 `crates/server/src/main.rs`）。
- `TASK-008`（按 IP 滑动窗口限流 + `with_connect_info`）依赖 `TASK-004`（需涵盖 `POST /auth/login`）与 `TASK-006`（`state.rs`）。
- `TASK-009`（双栈安全 `SafeDnsResolver` + Samba 预解析）依赖 `TASK-003`（`crates/core/src/security.rs` 导出与规则对齐）。
- `TASK-010`（Plex PIN 托管）依赖 `TASK-008`（纳入 `auth_rate_limiter`）。
- `TASK-011`（全量子进程 `.kill_on_drop(true)`、信号量与目录清理）依赖 `TASK-001`（同改 `crates/transcoder/src/manager.rs`）与 `TASK-007`（同改 `crates/samba/src/lib.rs`）。

### M2 内部依赖（可观测性、状态码透传与模型收敛）
- `TASK-012`（`TranscoderClient` 状态码透传）独立，最先落地，为后续 `409`/`403` 测试扫清障碍。
- `TASK-013`（裁剪 `HdrRequiresToneMappingOrTranscode` 与 `Queued`）→ `TASK-014`（`DecodeMode` + `0004_transcode_decode_mode.sql` + `PlaybackSession` 同步 + OpenAPI）→ `TASK-015`（前端 HUD 与设置页展示）。

### M3 内部依赖（前端工程化与测试基线）
- `TASK-016`（`capabilities.ts` fMP4 MSE 探测）与 `TASK-017`（单 `AbortController` + `ErrorBoundary`）依赖 `TASK-005` / `TASK-015`（均改 `apps/web/src/lib/api.ts`、`App.tsx`、`i18n.ts`）。
- `TASK-018`（引入 Vitest + `happy-dom` + `noUnusedLocals/Parameters` + 4 个核心单测）依赖 `TASK-016` 与 `TASK-017`（测试直接覆盖新 MSE 探测与 `AbortController` 行为）。

### M4 内部依赖（CI 门禁、Docker 统一与集成测试）
- `TASK-019`（`docker/app.Dockerfile` 切 Node 22 + `npm ci`、`rust-toolchain.toml`、`.github/workflows/ci.yml`）依赖 `TASK-018`（需最新 `apps/web/package-lock.json` 与 `npm test` 脚本）。
- `TASK-020`（Mock Transcoder 与安全端到端集成测试）依赖 `M0`–`M2` 全部后端能力（`TASK-004`/`008`/`012`/`014`）。

---

## 3. 风险控制与门禁策略

1. **零跨里程碑改动**：在 `M0` 完成、自测全绿并获用户明确回复批准前，绝不启动 `M1` 代码修改；`M1`→`M2`→`M3`→`M4` 同理。
2. **禁止污染宿主机与生产环境**：Phase 8 所有测试均在本地临时目录/内存 SQLite/Mock HTTP Server 中运行，不触碰远端 `192.168.9.165` 生产容器与真实数据库（远端灰度部署仅在 Phase 11 获批后执行）。
3. **测试防挂起与真实执行**：所有前端测试命令强制 `CI=true npm test`；所有 Rust 校验命令必须真实运行并贴出实测通过数，禁止口头宣称“编译通过即完成”。
4. **文档同步随里程碑闭环**：每个里程碑完成后同步更新 `PROJECT-STATUS.md`（并将已实际修复并验证的审查项状态从 `Accepted` 推进为 `Verified`），确保任何时刻状态文档与代码库零漂移。
