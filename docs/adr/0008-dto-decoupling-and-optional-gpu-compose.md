# ADR-0008：网关与转码器 DTO 解耦及可选 GPU Compose 覆盖拓扑

- **状态**：`Accepted & Verified (v0.2.0)`
- **日期**：2026-12-20
- **关联审查项与提案**：`RFC-001`、`CQR-011`、`CQR-024`、`DRIFT-UD-01`、`DRIFT-UD-02`

## 背景（Context）

1. **不必要的 Crate 耦合（`CQR-024`）**：`smp-server` 仅为了复用 4 个内部 HTTP 控制 DTO（`StartJobRequest`、`ExtractSubtitleRequest`、`RenderStudioClipRequest`、`RenderStudioClipResponse`）而在 `Cargo.toml` 直接依赖整个 `smp-transcoder`，导致网关二进制间接拉入 FFmpeg 参数构造器、转码管理器与 `smp-hardware`，违背「主服务与转码子系统仅经内部 HTTP 边界交互」的模块化边界。
2. **无 GPU 宿主机启动失败与驱动硬编码（`CQR-011`）**：原 `docker-compose.yml` 无条件挂载 `/dev/dri:/dev/dri`，导致无 GPU Linux 云主机/虚拟机执行 `docker compose up` 直接报错失败，违背 `AGENTS.md §10, §14`；同时在 Dockerfile 与 Compose 中硬编码 `LIBVA_DRIVER_NAME=iHD` 破坏了 AMD GPU（`mesa-va-drivers` / `radeonsi`）自动探测。

## 决策（Decision）

1. **DTO 上移至 `smp-core`**：将上述 4 个 serde DTO 迁入 `crates/core/src/models.rs`（`smp-transcoder::manager` 通过 `pub use` 保持向后导出），从 `crates/server/Cargo.toml` 移除 `smp-transcoder` 依赖。
2. **可选 VAAPI Compose 覆盖文件**：
   - 基础 `docker-compose.yml` 保持 100% 无 GPU 可启动，并将 `LIBVA_DRIVER_NAME` 默认留空（交由 `libva` 自动识别 Intel `iHD` 或 AMD `radeonsi`，仍支持 `.env` 显式覆盖）；
   - 新增 [`docker-compose.vaapi.yml`](../../docker-compose.vaapi.yml) 承载 `/dev/dri:/dev/dri` 与 `group_add`，配备 Intel/AMD 核显的宿主机执行 `docker compose -f docker-compose.yml -f docker-compose.vaapi.yml up -d` 启用硬件加速。

## 权衡（Trade-offs）

- **优点**：`smp-server` 编译边界彻底干净；任何无 GPU Linux 主机开箱 `docker compose up -d` 即可运行；Intel 与 AMD VAAPI 均可按需启用互不干扰。
- **代价**：启用 VAAPI 的主机需多传 `-f docker-compose.vaapi.yml`（已在 `README.md` 与 `deployment-guide.md` 显式给出复制即用命令）。
