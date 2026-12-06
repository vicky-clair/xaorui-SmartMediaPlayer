# Docker Compose 部署架构说明

## 服务拓扑
默认部署包含两个非 root 容器：
1. **`smart-media-player`（Web UI + API 网关）**
   - 构建文件：[`docker/app.Dockerfile`](../../docker/app.Dockerfile)（多阶段构建：Bun/Vite 构建前端 + Rust 编译静态后端 + Debian slim 最小运行时）。
   - 监听端口：容器内 `8080`，默认映射至宿主机 `${SMP_HTTP_PORT:-18085}:8080`（避免与常见 `8080`/`8077`/`18080` 冲突）。
   - 持久化挂载目录：
     - `./data:/app/data`（SQLite 数据库）
     - `./config:/app/config`（默认配置与自动生成的加密主密钥 `secret.key`）
     - `./cache/transcode:/app/cache/transcode`（与转码器共享临时缓存及可选 fframes 片源）
     - `./logs:/app/logs`（应用日志）
     - `./extensions-runtime:/app/extensions:ro`（可选 fframes 扩展运行时二进制，只读）
     - `${SMP_MEDIA_DIR:-./media}:/app/media`（受限本地媒体文件管理器根目录，可通过 `.env` 指向宿主机指定影片目录）
2. **`smart-media-transcoder`（内部转码子系统）**
   - 构建文件：[`docker/transcoder.Dockerfile`](../../docker/transcoder.Dockerfile)（基于 Debian slim + 官方 `ffmpeg` + 开源 `intel-media-va-driver` / `mesa-va-drivers`）。
   - 网络隔离：仅 `expose: 8081` 于内部网络 `smp-internal`，**不向宿主机发布端口**；所有请求必须校验 `X-Internal-Token`。
   - 硬件加速透传：可选映射 `/dev/dri:/dev/dri`，并通过 `group_add` 注入宿主机 `video` / `render` GID。

## UID / GID 权限配置要点
- 容器运行用户通过 `.env` 中的 `SMP_UID` / `SMP_GID` 控制（默认 `1000:1000`）。
- 若宿主机媒体目录（如外接硬盘 `/media/usb/视频文件`）属主为 `emby`（例如 `997:984`）且权限为 `0755`：
  1. 在 `.env` 中设置 `SMP_UID=997`、`SMP_GID=984`、`SMP_MEDIA_DIR=/media/usb/视频文件`。
  2. 将持久化目录属主同步调整为 `997:984`：`sudo chown -R 997:984 ./data ./config ./cache ./logs`。
  3. 重新创建容器：`docker compose up -d --force-recreate`。

## 安全基线
- 严禁挂载 Docker Socket（`/var/run/docker.sock`）。
- 严禁将宿主机根目录 `/` 挂载进容器。
- 开启 `security_opt: [no-new-privileges:true]` 与容器 `HEALTHCHECK`。
- 禁止对外发布转码器 `8081` 端口或数据库端口。
