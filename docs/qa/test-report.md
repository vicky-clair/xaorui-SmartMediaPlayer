# SmartMediaPlayer — 质量保障测试报告（EGM Phase 9）

- **治理阶段**：Phase 9 — Quality Assurance
- **执行日期**：2026-12-20
- **测试基线**：`main@a572e7d` + Phase 8 `M0`–`M4`（未提交工作树，零生产改动）
- **测试环境**：
  - 操作系统：Windows 11（本地开发宿主机，支持符号链接 `SYMLINK_SUPPORTED=true`）
  - Rust 工具链：`rustc 1.91.1 (ed61e7d7e 2025-11-07)` / `cargo 1.91.1 (ea2d97820 2025-10-10)`（由 `rust-toolchain.toml` 锁定）
  - Node.js / npm：`node v24.22.1` / `npm 11.19.1`
  - 前端测试框架：`vitest 5.1.2` + `happy-dom`（`CI=true` 非交互执行）

---

## 1. 执行总览

| 维度 | 总项数 | `Passed` | `Failed` | `Blocked` | `Not Run` | 结论 |
| :--- | :---: | :---: | :---: | :---: | :---: | :--- |
| **L1 静态门禁、构建与安全审计** | 7 | **7** | 0 | 0 | 0 | 全部通过 |
| **L2 后端单元测试（12 crate）** | 50 | **50** | 0 | 0 | 0 | 全部通过 |
| **L3 前端单元测试（Vitest）** | 11 | **11** | 0 | 0 | 0 | 全部通过 |
| **L4 后端端到端 Mock 集成测试** | 3 | **3** | 0 | 0 | 0 | 全部通过 |
| **L5 远端 Linux Docker / GPU / 远端 CI / 实机样本** | 4 | 0 | 0 | 0 | **4** | 受生产红线与本机环境边界限制，待部署/推送门禁后验证 |
| **自动化总计（L1–L4）** | **71** | **71** | **0** | **0** | **0** | **非破坏性全套门禁 100% 通过** |

---

## 2. 实际执行命令与结果明细

### 2.1 L1：静态门禁、构建产物与依赖审计

| 项 | 实际执行命令 | 状态 | 实际观察输出 |
| :--- | :--- | :---: | :--- |
| Rust 格式检查 | `cargo fmt --all -- --check` | **`Passed`** | 退出码 `0`，零格式差异 |
| Rust Clippy 严格检查 | `cargo clippy --workspace --all-targets -- -D warnings` | **`Passed`** | 退出码 `0`，0 警告 / 0 错误 |
| 前端 TypeScript 类型检查 | `npm --prefix apps/web run lint`（`tsc --noEmit`，含 `strict`、`noUnusedLocals`、`noUnusedParameters`、`src/**/*.test.ts`） | **`Passed`** | 退出码 `0`，0 错误 |
| 前端 Vite 生产构建与产物核查 | `npm --prefix apps/web run build` + `Get-ChildItem apps/web/dist/assets` | **`Passed`** | 退出码 `0`（5.36s）；`dist/index.html`（824B）、`index-*.css`（69.49 kB）、`react-*.js`（12.35 kB）、`index-*.js`（466.39 kB）、`shaka-*.js`（779.91 kB，触发 Vite 单包 >500 kB 提示，见 `KI-004`） |
| 生产依赖漏洞审计 | `npm --prefix apps/web audit --omit=dev --json` | **`Passed`** | `{"info":0,"low":0,"moderate":0,"high":0,"critical":0,"total":0}` |
| 全量依赖漏洞审计（含 dev） | `npm --prefix apps/web audit --json` | **`Passed`** | `{"info":0,"low":0,"moderate":0,"high":0,"critical":0,"total":0}` |
| 敏感文件跟踪核查 | `git ls-files .env config/secret.key data/ cache/ logs/` | **`Passed`** | 返回空，零密钥或运行数据纳入 Git 跟踪 |

### 2.2 L2 + L4：Rust Workspace 全量自动化测试（53 / 53 `Passed`）

执行命令：`cargo test --workspace --all-targets`（退出码 `0`，`53 passed; 0 failed; 0 ignored`）

| Crate / 目标 | 用例数 | 状态 | 实测用例清单 |
| :--- | :---: | :---: | :--- |
| `smp-adapters` | 3 | **`Passed`** | `filename_codec_inference_handles_legacy_and_anime_mkv`、`filter_resolved_addrs_handles_dual_stack_and_blocks_metadata`、`multi_keyword_search_matches_title_and_path` |
| `smp-core` | 7 | **`Passed`** | `hmac_sha256_matches_rfc4231_vector_1`、`redact_text_secrets_masks_multiple_occurrences_and_jellyfin_admin_headers`、`redact_url_hides_tokens`、`validate_internal_token_enforces_fail_closed_and_placeholders`、`validate_smb_url_allows_lan_and_blocks_unsafe`、`validate_url_allows_lan_blocks_metadata`、`vault_roundtrip` |
| `smp-emby` | 1 | **`Passed`** | `emby_adapter_mock_server_flow` |
| `smp-hardware` | 2 | **`Passed`** | `pick_recommended_prefers_verified_hw_over_software`、`pick_recommended_skips_unverified_hw` |
| `smp-jellyfin` | 1 | **`Passed`** | `jellyfin_adapter_mock_server_crud_and_folders` |
| `smp-playback` | 10 | **`Passed`** | `hdr10_hevc_prefers_passthrough_direct_play_or_remux`、`hevc_main10_remuxes_while_hevc_444_or_12bit_transcodes`、`legacy_containers_avi_rm_wmv_transcode_cleanly`、`mkv_h264_ac3_uses_remux_without_video_reencode`、`mkv_h264_opus_and_flac_remux_converts_audio_to_aac`、`mkv_hevc_with_browser_hevc_uses_remux`、`mkv_hevc_without_browser_hevc_transcodes_with_vaapi`、`mp4_h264_aac_srt_uses_direct_play_with_sidecar_vtt`、`mp4_h264_high_444_or_10bit_forces_transcode`、`pgs_image_subtitle_forces_transcode_burn_in` |
| `smp-plex` | 1 | **`Passed`** | `plex_adapter_mock_server_flow` |
| `smp-samba` | 3 | **`Passed`** | `encode_decode_smb_id_blocks_traversal`、`parse_smb_ls_handles_spaces_cjk_folders_and_dates`、`parse_smb_ls_handles_zero_size_folder_with_d_and_zero_in_timestamp` |
| `smp-server (lib)` | 10 | **`Passed`** | `api_health_settings_and_servers_flow`、`byte_range_and_srt_helpers_work`、`cors_blocks_evil_origin_cancel_requires_session_and_optional_admin_auth_works`、`image_proxy_blocks_svg_xss_and_sets_nosniff_on_valid_png`、`internal_raw_stream_requires_valid_token`、`jailed_file_manager_crud_and_security`、`per_ip_rate_limiter_xff_rightmost_and_tcp_connect_info_work`、`plex_pin_escrow_hides_token_enforces_client_id_and_peeks_on_test`、`symlink_escape_and_root_wipe_protection`、`maps_actionable_transcoder_statuses_faithfully` |
| `smp-server (integration_playback)` | 3 | **`Passed`** | `end_to_end_emby_direct_play_and_subtitle_proxy`、`end_to_end_mock_transcoder_remux_fallback_409_and_cancel_ownership`、`end_to_end_security_ssrf_cors_cookie_stream_and_tcp_rate_limit` |
| `smp-storage` | 3 | **`Passed`** | `migration_0004_persists_decode_mode_on_transcode_jobs`、`storage_migrations_and_encrypted_server_crud`、`verify_vault_key_blocks_mismatch_and_allows_empty_db` |
| `smp-transcoder` | 8 | **`Passed`** | `burn_in_uses_libass_for_text_subs_and_overlay_for_bitmap_subs`、`remux_h264_uses_video_copy_and_mpegts`、`remux_hevc_uses_fmp4_and_hvc1_tag`、`transcode_vaapi_sets_device_and_hwupload`、`compute_decode_mode_covers_all_four_variants`、`studio_path_sanitizers_block_traversal`、`sweep_orphan_dirs_keeps_fframes_and_subtitles`、`transcoder_bridge_validator_blocks_upstream_urls_and_credentials` |
| `smp-webdav` | 1 | **`Passed`** | `webdav_adapter_mock_propfind_sort_and_subtitles` |

### 2.3 L3：前端 Vitest 单元测试（11 / 11 `Passed`）

执行命令：`$env:CI='true'; npm --prefix apps/web test -- --reporter=verbose`（退出码 `0`，4 文件 / 11 passed / 0 failed / 1.95s）

| 测试文件 | 用例数 | 状态 | 实测覆盖点 |
| :--- | :---: | :---: | :--- |
| `apps/web/src/lib/api.test.ts` | 3 | **`Passed`** | `listMedia` 透传 `AbortSignal` 与 `credentials: 'same-origin'`；非登录接口 `401` 触发 `unauthorizedHandler` 而 `/api/v1/auth/login` 不误触发；`isAbortError` 精确识别 |
| `apps/web/src/lib/capabilities.test.ts` | 2 | **`Passed`** | `hevc`/`av1` 受 fMP4 `MediaSource.isTypeSupported` 门控同时放行原生 WebM `vp9`；无 `MediaSource` 时平滑跳过门控 |
| `apps/web/src/lib/theme.test.ts` | 3 | **`Passed`** | 默认/非法存储值回落 `midnight`；深/浅主题 DOM class 与 `localStorage` 持久化；6 套唯一主题三语标签完整性 |
| `apps/web/src/lib/vtt.test.ts` | 3 | **`Passed`** | 去 UTF-8 BOM + ASS `\N`/`\h`/标签清洗；字幕偏移、去重与 `maxLines` 精简模式；短片与超 1 小时时间戳格式化 |

> **QA 调用方式观察记录（非缺陷，已记录于 `KI-005`）**：若在仓库根目录误用 `npx --prefix apps/web vitest run`（`npx` 不切换工作目录到 `apps/web`），Vitest 会因未加载 `apps/web/vitest.config.ts` 而回落到 `node` 环境导致 `window`/`localStorage` 报错；使用标准入口 `CI=true npm --prefix apps/web test`（或 CI 中的 `working-directory: apps/web`）可正确加载 `happy-dom` 并 11/11 通过。

---

## 3. 未执行项（L5：`Not Run`）与根因分类

以下 4 项严格遵循 `AGENTS.md §24`（开发测试期禁止触碰远端生产主机 `192.168.9.165`、禁止未授权推送 GitHub），在 Phase 9 中诚实标记为 `Not Run`：

| 项 ID | 测试内容 | 状态 | 根因分类 | 计划验证时机 |
| :--- | :--- | :---: | :--- | :--- |
| `QA-L5-01` | Linux Docker Compose 双容器冷构建（`node:22-bookworm-slim` + Rust `1.91.1`）与 `/api/v1/health` 容器健康检查 | **`Not Run`** | 环境/红线约束（本机为 Windows，远端 Linux 为生产机未授权改动） | Phase 11 发布部署经用户明确批准后实测 |
| `QA-L5-02` | Intel Celeron N5095A `/dev/dri/renderD128` 实机 VAAPI 全硬解 / 混合硬编 `decode_mode` HUD 端到端目视核验 | **`Not Run`** | 硬件/生产机红线约束（依赖远端核显节点） | 生产升级部署后按 `deployment-guide.md` 冒烟核验 |
| `QA-L5-03` | GitHub Actions 远端 Runner 实跑 `.github/workflows/ci.yml` | **`Not Run`** | 推送门禁约束（未获用户授权执行 `git commit`/`git push`） | 用户批准推送至 GitHub 后自动触发验证 |
| `QA-L5-04` | PGS 图形字幕、WebM (VP9+Opus)、AV1 真实媒体样本在 Windows 11 Edge/Chrome 中的实机播放矩阵补全 | **`Not Run`** | 测试样本缺失（远端媒体库与本机暂无对应样本） | 后续具备对应样本时补测并更新 `playback-matrix.md` |
