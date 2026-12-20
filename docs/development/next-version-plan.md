# SmartMediaPlayer — 下一版本迭代研发计划（EGM Phase 13）

- **治理阶段**：Phase 13 — Next-Version Iteration Planning
- **规划日期**：2026-12-20
- **关联需求**：[next-version-requirements.md](../requirements/next-version-requirements.md)
- **前置说明**：本计划仅用于后续迭代排期与审批，**所有里程碑均需在用户实机测试反馈收集完毕并正式立项批准后方可启动实施**（严守 `AGENTS.md §24` 不越界）。

---

## 1. 迭代版本路线图总览

```mermaid
flowchart LR
    V01["当前基线\nM0-M4 已部署 192.168.9.165 实测\n(正式发布判定: NO-GO)"]
    V02["v0.2.0（安全与可用性闭环转 GO）\nR1: 安全止血 + 前端热修\nR2: 并发/播放/构建/文档收敛\n目标: 正式 GO + 打 v0.2.0 标签 + 跑通 GitHub CI"]
    V03["v0.3.0（性能、组件拆分与 RFC）\nR3: RFC-001 (ADR-0008) + GFR-016 优化\nR4: 前端组件拆分/ESLint/组件单测 + 兼容矩阵"]
    V04["v0.4.0+（可选演进）\nRFC-002 可吊销会话\nRFC-003 硬件 HDR 色调映射"]

    V01 -->|"收集实机反馈 + 批准"| V02
    V02 -->|"ADR-0008 批准"| V03
    V03 -->|"按需立项"| V04
```

---

## 2. `v0.2.0` 实施计划（推荐最高优先级 — 清零全部 `NO-GO` 阻断项）

### Milestone `R1`：阻断级安全止血与前端实机热修（对应 `NVR-BUG-001`–`004`）
- **目标**：一次性消除 Phase 10 全部 `1 Critical + 9 High` 代码缺陷（除涉架构拆分的 `CQR-011` 外；或与 `RFC-001` 合并处理）及用户在 `192.168.9.165` 实机测试新反馈的问题。
- **规划任务**：
  1. `NV-TASK-001`（`crates/samba`, `crates/core`）：封堵 `smbclient -c` `;` 与通配符注入（`CQR-001`）+ `validate_smb_url` 末尾点清理 + 单测。
  2. `NV-TASK-002`（`crates/server`, `crates/adapters`, `crates/{emby,jellyfin,plex}`）：`proxy_hls_file`/`fetch_job_file` 文件名白名单（`CQR-002`）、头令牌限流（`CQR-003`）、重定向/DNS/Samba 生产回环 SSRF 补齐（`CQR-004`）、上游 ID 路径校验（`CQR-012`）与直连流 `nosniff`/CSP（`CQR-013`）。
  3. `NV-TASK-003`（`apps/web/src/lib/capabilities.ts`, `ServersPanel.tsx`, `AdminUnlockModal.tsx`, `ErrorBoundary.tsx`, `i18n.ts`）：分数缩放 `Math.round()`（`CQR-005`）、Plex PIN `required` 修复与删除重复错误表单（`CQR-006`/`007`）、浅色主题按钮样式修复（`CQR-008`）+ Vitest 回归单测。
  4. `NV-TASK-004`（`crates/server/src/{routes.rs,fframes_ext.rs}`, `crates/hardware/src/lib.rs`）：`get_playback_session` 释放读锁再调 `get_job`（`CQR-009`）、`render_temp_intro` 信号量 + `smp-hardware` 超时与 `kill_on_drop` + `/hardware/refresh` 限流（`CQR-010`）+ 会话创建 Drop Guard（`CQR-018`）。
- **验收门禁**：`cargo fmt/clippy/test` 全绿、新增针对 `CQR-001`–`010` 的自动化回归测试全部通过、`CI=true npm --prefix apps/web test` 全绿。

### Milestone `R2`：播放/运维韧性、构建加速与文档漂移清零（对应 `NVR-BUG-005`–`007` + `RFC-001`）
- **目标**：消除 `Medium` 级可靠性问题、优化国内网络 Docker 冷构建速度（彻底避免 1 小时 `static.crates.io` 超时）、清零 Phase 12 全部 8 项文档漂移，完成正式 **`GO`** 发布与 GitHub Actions CI 首跑。
- **规划任务**：
  1. `NV-TASK-005`（`apps/web/src/{App.tsx,components/*,lib/{vtt.ts,api.ts}}`）：`loadingMore` 死锁修复、`FileManagerPanel`/`MediaDetailModal` 接入 `AbortController`、`VideoPlayer` 监听抖动/字幕加载/Loop 同步修复、`vtt.ts` Tab 切分与 `try/catch`/`stopPlayback` 补齐（`CQR-014`/`019`/`020`）。
  2. `NV-TASK-006`（`crates/playback`, `crates/transcoder`, `crates/server`, `crates/core`）：修复 `max_transcode_height` 生效（`CQR-015`）、烧录字幕 `-ss` PTS 同步（`CQR-016`）、复用 `parse_byte_range`（`CQR-017`）、`SIGTERM` 优雅停机与上游错误/Cookie 脱敏及能力日志补全（`CQR-022`/`033`）。
  3. `NV-TASK-007`（`docker/`, `docker-compose*.yml`, `.dockerignore`, `.env.example`, `crates/core`, `crates/server`）：在用户批准 `ADR-0008` (`RFC-001`) 后解耦 `smp-server -> smp-transcoder` DTO、拆分可选 `/dev/dri` Compose 配置、为 Dockerfile 增加 `--locked` 与可选 Cargo 镜像源 ARG、补齐 `.dockerignore` 与 `SMP_ALLOW_LOOPBACK_UPSTREAM`。
  4. `NV-TASK-008`（`docs/`, `README.md`, `*/README.md`）：同步更新 `openapi.yaml`、`THIRD-PARTY-LICENSES.md`、`README.md`、4 份目录 `README.md` 与 `SITEMAP.md`；复跑 Phase 10 差量复审 → Phase 11 转为 **`GO`** → 用户批准后提交、推送 GitHub（触发 CI 验证 `QA-L5-03`）、打 `v0.2.0` 标签并滚动更新 `192.168.9.165`。

---

## 3. `v0.3.0` 与远期规划（Enhancements & Optional RFCs）

| 里程碑 | 覆盖需求 | 关键交付与退出条件 |
| :--- | :--- | :--- |
| **`R3`（性能与后端精细化）** | `NVR-ENH-001` (`TASK-OPT-001` / `GFR-016`)、`NVR-ENH-004` | `fetch_job_file` 流式转发、`AtomicI64` 心跳、`FileManager` `spawn_blocking`、`transcode_jobs` 定期裁剪与未用依赖清理；压测对比内存与尾延迟 |
| **`R4`（前端模块化与质量护城河）** | `NVR-ENH-002` (`TASK-OPT-002`)、`NVR-ENH-003` (`TASK-OPT-003`) | `VideoPlayer.tsx` / `App.tsx` 结构拆分、ESLint + `react-hooks` 接入、核心 React 组件单测补齐、Shaka 懒加载、PGS/WebM/AV1 实片兼容矩阵补全与三语硬编码清理 |
| **`R5`（按需立项 RFC）** | `RFC-002` (`ADR-0009`)、`RFC-003` (`ADR-0010`) | 仅在用户明确需要可吊销管理员会话或硬件 HDR→SDR 色调映射时，先完成 ADR 与 N5095A 实机基准测试再排期实施 |
