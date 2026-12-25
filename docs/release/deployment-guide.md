# SmartMediaPlayer — 部署、升级与实机冒烟测试指南（EGM Phase 11）

- **适用环境**：Linux + Docker Engine + Docker Compose v2（如目标主机 `192.168.9.165` Debian 13 + Intel Celeron N5095A `/dev/dri/renderD128`）
- **文档日期**：2026-12-25
- **版本**：`v0.2.0+`（`GO` 正式版 + 浏览/搜索/UI/UX 持续演进）
- **安全边界提醒**：本应用默认面向受信任局域网运行；如需公网远程访问，请前置 HTTPS 反向代理并启用 `SMP_ADMIN_TOKEN` 与 `SMP_TRUST_PROXY=true`。

---

## 1. 升级前备份与 `.env` 必检清单

### 1.1 备份现有 SQLite 数据库与密钥（防不可逆迁移）
```bash
cd /home/<user>/smart-media-player
mkdir -p ./backups
cp -a ./data/smart_media_player.db "./backups/smart_media_player.db.$(date +%Y%m%d-%H%M%S)"
cp -a ./config/secret.key "./backups/secret.key.$(date +%Y%m%d-%H%M%S)" 2>/dev/null || true
```

### 1.2 检查并升级 `.env`（重点：`SMP_INTERNAL_TOKEN`）
比对 [`.env.example`](../../.env.example) 确认以下关键项：

| 变量 | 升级要求 | 示例 / 命令 |
| :--- | :--- | :--- |
| **`SMP_INTERNAL_TOKEN`** | **必填强密钥（≥16 字符，禁止占位符）**，否则新容器拒绝启动 | `openssl rand -hex 32` |
| `SMP_HTTP_PORT` | 宿主机监听端口 | `18085` |
| `SMP_UID` / `SMP_GID` | 匹配宿主机持久化目录与媒体目录属主 | `1000` / `1000`（或 `997` / `984`） |
| `VIDEO_GID` / `RENDER_GID` | 匹配宿主机 `/dev/dri` 组 ID（无 GPU 见第 2 节） | 执行 `getent group video render` 查询 |
| `LIBVA_DRIVER_NAME` | Intel Gen8+ / JasperLake 用 `iHD`；AMD GPU 须留空或改 `radeonsi` | `iHD` |
| `SMP_ADMIN_TOKEN` | 可选；留空为局域网免登模式，填写后开启 `HttpOnly` Cookie 鉴权 | 留空或自定义强口令 |
| `SMP_TRUST_PROXY` | 仅前置可信 Nginx/Caddy 反代时设为 `true`，直连局域网保持 `false` | `false` |
| `SMP_SELF_URL` | 转码器回拉主服务内网地址，默认无需改 | `http://smart-media-player:8080` |
| `SMP_MEDIA_DIR` | 本地文件管理挂载目录 | `./media` 或宿主机绝对路径 |

> **目录属主复核**：若调整了 `SMP_UID`/`SMP_GID`，同步执行：
> `sudo chown -R ${SMP_UID}:${SMP_GID} ./data ./config ./cache ./logs`

---

## 2. 构建与启动容器

### 2.1 GPU 硬件加速开关（`ADR-0008`）
- **无 GPU 宿主机**：直接使用基础文件 `docker compose up -d` 即可纯 CPU 运行（无需注释配置）。
- **Intel / AMD VAAPI 核显宿主机（含 `/dev/dri`）**：叠加可选覆盖文件 `docker-compose.vaapi.yml`：
  ```bash
  docker compose -f docker-compose.yml -f docker-compose.vaapi.yml build --build-arg CARGO_MIRROR=rsproxy-sparse smart-media-transcoder
  docker compose -f docker-compose.yml -f docker-compose.vaapi.yml build --build-arg CARGO_MIRROR=rsproxy-sparse smart-media-player
  docker compose -f docker-compose.yml -f docker-compose.vaapi.yml up -d
  ```

### 2.2 顺序构建与启动（避免 BuildKit 共享 Cargo 缓存竞态 `RISK-010`）
```bash
# 1. 校验 Compose 语法与环境变量替换（确认 SMP_INTERNAL_TOKEN 未报错）
docker compose config > /dev/null

# 2. 顺序构建两镜像（Stage 1 已切换为 node:22-bookworm-slim + npm ci，Rust 锁定 1.91.1）
docker compose build smart-media-transcoder
docker compose build smart-media-player

# 3. 后台启动并观察健康状态
docker compose up -d
docker compose ps
```

### 2.3 启动日志与基础自检
```bash
# 检查两个容器健康状态与启动日志（确认无 secret.key 失配、无 internal token 拒启）
docker compose logs --tail=80 smart-media-transcoder
docker compose logs --tail=80 smart-media-player

# 宿主机健康探针（应返回 200 且 database_ok=true）
curl -sS http://127.0.0.1:${SMP_HTTP_PORT:-18085}/api/v1/health

# 确认转码器 8081 未对外发布
ss -lntp | grep 8081 || echo "OK: 8081 not published on host"
```

---

## 3. 实机冒烟测试清单（用于补完 Phase 9 L5 验证项）

在 Windows 11 Edge / Chrome 打开 `http://<宿主机IP>:18085` 依次核验：

1. **硬件与 `DecodeMode` 可观测性（补完 `QA-L5-02`）**：
   - 进入「设置」查看硬件探测报告，确认 Intel `/dev/dri/renderD128` VAAPI 为 `verified: true`；
   - 播放一个 **MP4 H.264+AAC** 片源 → 打开播放器诊断 HUD，确认 `Direct Play`；
   - 播放一个 **MKV HEVC/AC3** 片源（浏览器支持 HEVC）→ 确认 `Remux` 且 `decode_mode = remux_copy`；
   - 播放一个 **AVI / RMVB / WMV 或强制 720p 转码** 片源 → 打开诊断 HUD，确认 `active_acceleration = vaapi`、`decode_mode = full_hw` 或 `hybrid_cpu_decode`，拖动进度条与暂停续播无错误；
   - 确认播放期间及取消后 `docker exec smart-media-transcoder ps aux | grep ffmpeg` 无孤儿进程残留。
2. **外挂字幕与非 MP4 兼容**：
   - 播放带外挂 `.srt` / `.ass` 字幕片源，核验字幕正常加载渲染，且转码器容器内无上游媒体服务器密码/Token 出现在 `/proc/<pid>/cmdline`。
3. **可选 `SMP_ADMIN_TOKEN` 解锁流（若开启测试）**：
   - 确认未登录时 `/api/v1/files/stream` 与封面代理返回 `401`；
   - 在深色主题下通过弹窗输入令牌登录，确认正常播放、浏览并刷新后仍保持登录状态。
4. **本地文件管理器与媒体源浏览**：
   - 核验 Emby / Jellyfin / Plex / WebDAV / Samba 已有服务器可正常列出媒体库（同时验证 `Storage::verify_vault_key()` 密文兼容无破坏）；
   - 核验本地目录浏览与多词搜索正常。

---

## 4. 运维与本地开发常见注意事项

1. **务必同步备份 `config/secret.key` 与 `data/smart_media_player.db`**：数据库内媒体源凭据经 `secret.key` 进行 AES-256-GCM 加密，仅备份 `.db` 而不备份 `secret.key` 将导致无法解密已保存凭据。
2. **国内服务器构建加速**：若访问 `crates.io` 缓慢或超时，构建时传 `--build-arg CARGO_MIRROR=rsproxy-sparse` 可通过国内稀疏索引镜像加速。
3. **启动自动归档遗留审计记录**：升级重启 `smart-media-player` 时，启动日志若出现 `archived stale transcode jobs to expired on startup`，表示系统已自动清理上次重启前意外中断遗留的 `preparing/running` 审计记录（属正常自洁行为）。
4. **本地开发执行前端测试**：请使用 `CI=true npm --prefix apps/web test`，避免 Vitest 交互 watch 模式挂起。
5. **Windows 本地运行 `cargo test` 杀软误报**：`target\debug\deps\*.exe` 为未签名临时测试程序，可能触发卡巴斯基等杀软启发式误报；可仅将 `target\` 目录加入杀软排除项并在测试后执行 `cargo clean` 清理。

---

## 5. 快速回滚步骤

若实机测试出现阻塞问题需回退至升级前基线（`main@a572e7d`）：
```bash
cd /home/<user>/smart-media-player
docker compose down

# 1. 恢复备份的 SQLite 数据库（移除 0004 迁移列变更）
cp -a ./backups/smart_media_player.db.<timestamp> ./data/smart_media_player.db

# 2. 切回上一个稳定版本源码/镜像并重建启动
git checkout a572e7d
docker compose build smart-media-transcoder && docker compose build smart-media-player
docker compose up -d
```
