# `docker/` — 双容器多阶段构建与部署契约

> 所属知识地图：[docs/SITEMAP.md](../docs/SITEMAP.md) · 部署编排：[docker-compose.yml](../docker-compose.yml)

## 1. 文件清单与镜像拓扑

| 文件 | 目标服务 | 构建阶段 | 运行时特征 |
| :--- | :--- | :--- | :--- |
| `docker/app.Dockerfile` | `smart-media-player` | `node:22-bookworm-slim` + `npm ci`（前端）+ `debian:bookworm-slim` Rust `1.91.1 --locked`（后端）→ 最小运行镜像 | 非 root（`USER smp`），含 `smbclient` + `libx264-164`，对外映射 `${SMP_HTTP_PORT:-18085}:8080`，健康检查 `/api/v1/health` |
| `docker/transcoder.Dockerfile` | `smart-media-transcoder` | `debian:bookworm-slim` Rust `1.91.1 --locked` → FFmpeg + VAAPI 运行镜像 | 非 root（`USER smp`），含开源 `ffmpeg` + `intel-media-va-driver` + `mesa-va-drivers` + `vainfo` + `libva-drm2`，**仅 `expose: 8081` 且仅挂载 `smp-internal`**，健康检查 `/internal/health` |
| `docker-compose.vaapi.yml` | 可选硬件加速覆盖 | 为配备 Intel/AMD `/dev/dri` 的宿主机按需注入设备与 `video`/`render` 组（`ADR-0008`） | 无 GPU 主机直接 `docker compose up -d`；VAAPI 主机使用 `docker compose -f docker-compose.yml -f docker-compose.vaapi.yml up -d` |

## 2. 安全与持久化红线

1. **网络隔离**：`smart-media-transcoder` 控制端口仅通过私有网络 `smp-internal`（`internal: true`）与主服务通信，严禁在 `docker-compose.yml` 中增加 `ports:` 对宿主机或局域网暴露 `8081`。
2. **最小权限**：两容器均配置 `no-new-privileges:true`、非 root 运行、**严禁挂载 `/var/run/docker.sock` 或完整宿主机根目录**；GPU 仅按需映射 `/dev/dri`。
3. **持久化挂载**：`./data`（SQLite）、`./config`（`secret.key` 0600）、`./cache/transcode`（HLS 分片 + `subtitles/` + `fframes/`）、`./logs`、`./media`、`./extensions-runtime:ro`。
4. **BuildKit 缓存并发提示**：两个 Dockerfile 共享 `/root/.cargo/registry` BuildKit cache mount；在完全清空 Docker Build Cache 后的首次冷构建建议先后执行 `docker compose build smart-media-transcoder && docker compose build smart-media-player`，避免并发解包同一 crate 触发竞态。

## 3. 运行时配置说明（`ADR-0006` / `ADR-0008`）

- 所有运行参数统一通过 `.env` 与 `docker-compose.yml` 环境变量注入（已移除 `config/default.toml`）；
- `SMP_INTERNAL_TOKEN` 在生产模式下强制要求 ≥16 字符非占位强随机令牌；
- 国内网络构建可传 `--build-arg CARGO_MIRROR=rsproxy-sparse` 加速 Cargo 依赖拉取。
