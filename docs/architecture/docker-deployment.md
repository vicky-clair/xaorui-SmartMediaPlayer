# Docker Compose 部署架构说明

## 1. 服务拓扑

默认部署包含两个非 root 容器：

1. **`smart-media-player`（Web UI + API 网关）**
   - 构建文件：[`docker/app.Dockerfile`](../../docker/app.Dockerfile)（多阶段构建：Stage 1 使用 `node:22-bookworm-slim` + `npm ci && npm run build`，与 CI 100% 共享 `apps/web/package-lock.json`；Stage 2 使用锁定版 Rust `1.91.1` (`rust-toolchain.toml`) 编译静态后端；运行时基于 Debian slim，内置 `smbclient` 用于无特权 SMB2/3 访问）。
   - BuildKit 缓存优化：Cargo 注册表与编译目标目录使用 `--mount=type=cache`，二次增量构建可控制在 1 分钟以内。
   - 监听端口：容器内 `8080`，默认映射至宿主机 `${SMP_HTTP_PORT:-18085}:8080`。
   - 持久化挂载目录：
     - `./data:/app/data`（SQLite 数据库）
     - `./config:/app/config`（自动生成的 AES-256-GCM 主密钥 `secret.key`，原子 `0600` 创建）
     - `./cache/transcode:/app/cache/transcode`（与转码器共享临时分片、WebVTT 字幕缓存与影院工坊成片）
     - `./logs:/app/logs`（应用日志）
     - `./extensions-runtime:/app/extensions:ro`（可选 `fframes` 扩展二进制，只读）
     - `${SMP_MEDIA_DIR:-./media}:/app/media`（受限本地媒体文件管理器根目录）

2. **`smart-media-transcoder`（内部转码子系统）**
   - 构建文件：[`docker/transcoder.Dockerfile`](../../docker/transcoder.Dockerfile)（多阶段构建 + BuildKit Cargo 缓存，运行时基于 Debian slim + 官方开源 `ffmpeg` + `intel-media-va-driver` / `mesa-va-drivers`）。
   - 网络隔离：仅挂载在私有内部网络 `smp-internal` 中 `expose: 8081`，**不向宿主机发布端口、不挂载 `smp-lan`**；所有请求必须校验 `X-Internal-Token` 且仅允许访问主服务的 `/api/v1/internal/*` 桥接路由与共享临时字幕目录。
   - 硬件加速透传：默认基础文件 `docker-compose.yml` 为纯 CPU 无 GPU 配置；需要启用 `/dev/dri` 核显时叠加 [`docker-compose.vaapi.yml`](../../docker-compose.vaapi.yml)（`ADR-0008`），通过 `group_add` 注入宿主机 `video` / `render` GID。
   - 临时缓存与历史审计自洁：取消转码任务后通过 `watch` 通道等待 FFmpeg 子进程确认退出（上限 5 秒）后再删除对应分片目录；转码容器启动时自动清扫历史孤儿 UUID 目录（保护 `fframes/` 与 `subtitles/`）；主服务启动时自动将上次重启遗留的 `preparing/running` 审计记录归档为 `expired`。
   - 国内构建镜像加速：两个 Dockerfile 均支持可选 `--build-arg CARGO_MIRROR=rsproxy-sparse`，构建默认开启 `--locked` 校验。
   - 配置来源说明（`ADR-0006` 已实施）：所有运行参数均由 `.env` 与 `docker-compose.yml` 环境变量统一注入（已移除未解析的 `config/default.toml`）；`SMP_INTERNAL_TOKEN` 在生产模式下强制 fail-closed 校验（拒绝空值、短于 16 字符及常见占位值），仅允许在 `SMP_ALLOW_DEV_TOKEN=true` 时放行开发令牌。

---

## 2. UID / GID 与宿主机挂载目录权限要点

- 容器运行用户由 `.env` 中的 `SMP_UID` / `SMP_GID` 控制（默认 `1000:1000`）。
- 若宿主机媒体目录（如外接硬盘 `/media/usb/视频文件`）属主为 `emby`（例如 `997:984`）且权限为 `0755`：
  1. 在 `.env` 中设置 `SMP_UID=997`、`SMP_GID=984`、`SMP_MEDIA_DIR=/media/usb/视频文件`。
  2. 同步持久化目录属主：`sudo chown -R 997:984 ./data ./config ./cache ./logs`。
  3. 确认共享目录权限：`chmod -R a+rX ./extensions-runtime`。
  4. 重新创建容器：`docker compose up -d --force-recreate`。
- 如仅需只读浏览播放本地目录、禁止一切修改/删除，可将 `docker-compose.yml` 中的挂载改为 `:ro`（`${SMP_MEDIA_DIR:-./media}:/app/media:ro`）。

---

## 3. 无 GPU 环境与安全基线

- **无 GPU 机器**：直接运行 `docker compose up -d` 即可纯 CPU 运行（无需注释或修改配置；原画直通与无损封装零 GPU 依赖）。如需启用 Intel/AMD VAAPI 核显，叠加 `-f docker-compose.vaapi.yml` 即可。
- **严禁挂载 Docker Socket**（`/var/run/docker.sock`）与宿主机根目录 `/`。
- **开启 `security_opt: [no-new-privileges:true]` 与 `HEALTHCHECK`**。
- **不向公网裸露端口**：默认仅面向受信任局域网；默认严格收敛 CORS 白名单并支持通过 `SMP_ADMIN_TOKEN` 开启管理鉴权（`ADR-0005` + `ADR-0006`：已升级为 `HttpOnly; SameSite=Strict` 会话 Cookie + 前端解锁弹窗，并已撤除 `/files/stream`、`/media/.../image`、`/extensions/fframes/{clips,assets}/*` 的免鉴权豁免）；如需远程访问，请前置 HTTPS 反代并启用强身份认证或经由 Tailscale / WireGuard 等私网访问。
- **BuildKit 冷构建提示**：清空 Docker Build Cache 后的首次全量构建建议顺序执行 `docker compose build smart-media-transcoder && docker compose build smart-media-player`，避免共享 Cargo registry 缓存卷并发解包竞态（`RISK-010`）。
