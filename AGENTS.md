# AGENTS.md

# SmartMediaPlayer — AI Agent Development Rules

**Project:** SmartMediaPlayer
**Project Type:** Self-hosted Web Media Player
**Primary Platform:** Docker on Linux
**Primary Client:** Windows 11 Edge / Chrome
**Media Servers:** Emby + Jellyfin + Plex + WebDAV + Samba (per ADR-0002 / ADR-0003)
**Backend:** Rust + Axum
**Frontend:** React + TypeScript
**Media Engine:** FFmpeg / FFprobe
**Database:** SQLite
**Deployment:** Docker Compose

# 1. Project Mission

SmartMediaPlayer is an independent, self-hosted web media player that connects to existing Emby and Plex media servers.

The application provides a unified browser-based playback experience without replacing the original media servers or modifying their media libraries.

The primary goals are:

1. Support both Emby and Plex through independent adapters.
2. Provide a unified media browsing and playback interface.
3. Prefer Direct Play whenever the browser supports the original media.
4. Use Remux when container or stream packaging needs to change but video re-encoding is unnecessary.
5. Use Transcode only when required.
6. Support browser-side hardware decoding.
7. Support optional server-side hardware decoding and encoding.
8. Provide reliable playback progress reporting and session management.
9. Run independently through Docker Compose.
10. Preserve application configuration and data across container recreation.

The primary supported client environment is Windows 11 with Microsoft Edge and Google Chrome.

The application must also remain compatible with other standards-compliant modern browsers where practical.

# 2. Non-Goals

The following are explicitly outside the initial project scope:

- Replacing Emby or Plex as a media server.
- Rebuilding or importing original media libraries.
- Modifying original media files.
- Directly accessing or modifying Emby/Plex internal databases.
- Requiring all media to be transcoded.
- Requiring fframes for normal video playback.
- Implementing a custom video codec.
- Building a complete browser video decoder from scratch.
- Requiring GPU hardware for basic application operation.
- Exposing the transcoding API directly to the LAN.
- Requiring public internet access for LAN playback.

Do not introduce these features without an explicit architecture decision.

# 3. Architecture Principles

## 3.1 Modular Monolith

Use a modular monolith as the initial architecture.

Keep domain logic, adapters, playback strategy, storage, hardware detection and transcoding orchestration in independent modules.

Do not introduce microservices without a demonstrated operational or scaling requirement.

The transcoding worker may run as a separate Docker service, but it must remain a clearly defined internal subsystem.

## 3.2 Separation of Responsibilities

The frontend must not directly implement vendor-specific Emby or Plex API logic.

The backend must provide a unified application API.

Each media server adapter is responsible for translating its vendor-specific API into the internal domain model.

The playback engine must not depend on a particular vendor's response format.

## 3.3 Preserve Original Media

Never modify original media files.

Never write transcoded output into the original media library.

Temporary media output must remain inside the configured transcode directory.

## 3.4 Explicit Capabilities

Never assume a codec, container, GPU or hardware acceleration method is supported without verification.

Capabilities must be detected, recorded and evaluated.

Provide software fallback whenever hardware acceleration is unavailable or fails.

## 3.5 Observable Decisions

Every playback decision must have a machine-readable reason.

Every transcoding job must have a unique identifier and an observable lifecycle.

Failures must be logged with useful diagnostic information without exposing credentials.

# 4. Technology Stack

Use the following technologies unless a documented Architecture Decision Record (ADR) approves a change.

## Frontend

- React
- TypeScript
- Vite
- Tailwind CSS
- shadcn/ui
- HTMLVideoElement
- Media Source Extensions (MSE)
- Shaka Player for supported HLS/DASH workflows

Use native HTML video playback for compatible direct-play media.

Use MSE-based playback when adaptive streaming or segmented media delivery is required.

WebCodecs is an optional advanced capability. It must not become a mandatory dependency for the initial player.

## Backend

- Rust stable toolchain
- Tokio
- Axum
- Serde
- reqwest
- SQLx
- SQLite
- tracing
- tracing-subscriber
- uuid
- thiserror / anyhow where appropriate

Prefer strongly typed domain models and explicit error handling.

Avoid unnecessary dynamic dispatch and excessive abstraction.

## Media Processing

- FFmpeg
- FFprobe

FFmpeg is responsible for media probing, stream remuxing, audio conversion, video transcoding and subtitle processing.

FFmpeg must be invoked through a controlled process-management layer.

Never concatenate untrusted user input into shell commands.

Use structured process arguments.

## Deployment

- Docker
- Docker Compose
- Multi-stage Docker builds
- Persistent bind mounts
- Internal Docker networks
- Health checks

# 5. Repository Structure

Maintain a structure similar to:

apps/
web/

crates/
server/
core/
adapters/
emby/
plex/
playback/
transcoder/
hardware/
storage/

docker/
app.Dockerfile
transcoder.Dockerfile

config/
docs/
architecture/
adr/
api/
compatibility/

tests/
integration/
playback/
fixtures/

The exact structure may evolve, but module boundaries must remain explicit.

# 6. Domain Model

The application must define vendor-independent domain models.

Required concepts include:

- MediaServer
- MediaServerType
- ServerConnection
- ServerUser
- Library
- MediaItem
- MediaSource
- MediaStream
- VideoStream
- AudioStream
- SubtitleStream
- PlaybackSession
- PlaybackCapabilities
- PlaybackDecision
- TranscodeJob
- HardwareDevice

Use independent internal identifiers for media servers and their items.

Vendor-specific identifiers must be retained as external identifiers and must never be assumed globally unique.

A media item must preserve its source server identity.

# 7. Media Server Adapters

Define a common adapter contract.

Each adapter must implement only operations supported by the corresponding server API.

The common contract should cover:

- Connection validation
- Authentication
- Server information
- User information
- Library listing
- Media item listing
- Media item details
- Media source retrieval
- Stream metadata retrieval
- Playback URL or playback session preparation
- Playback started reporting
- Playback progress reporting
- Playback stopped reporting

Vendor-specific capabilities must be exposed through capability declarations rather than fabricated common behavior.

## 7.1 Emby Adapter

Implement:

- Emby authentication
- API key support where appropriate
- Library browsing
- Media item retrieval
- Media source retrieval
- Audio and subtitle stream selection
- Playback URL preparation
- Playback started reporting
- Playback progress reporting
- Playback stopped reporting

Verify actual API behavior against the supported Emby server versions.

## 7.2 Plex Adapter

Implement:

- Plex authentication
- Server connection validation
- Library browsing
- Media metadata retrieval
- Media source retrieval
- Stream metadata retrieval
- Playback preparation
- Playback timeline reporting where supported

Use a stable application client identifier.

Follow the current Plex authentication documentation.

Do not assume that legacy token acquisition is the preferred authentication mechanism for new applications.

Verify API behavior against actual supported Plex Media Server versions.

## 7.3 Adapter Isolation

Do not put Emby-specific request structures inside the Plex adapter.

Do not put Plex-specific request structures inside the Emby adapter.

Do not allow vendor-specific JSON structures to leak into the frontend.

# 8. Playback Architecture

The playback engine must support three strategies.

## 8.1 Direct Play

Use Direct Play when the client can handle the original media stream.

Requirements:

- Preserve original encoded video.
- Preserve original encoded audio where supported.
- Avoid unnecessary transcoding.
- Preserve seek support where the source server allows it.
- Report the actual playback method.

## 8.2 Remux

Use Remux when the video stream can remain unchanged but the original container or stream packaging is unsuitable.

Possible operations:

- Container remuxing
- Audio stream conversion
- Subtitle extraction or conversion
- Stream packaging for supported browser delivery

Do not re-encode video when remuxing is sufficient.

## 8.3 Transcode

Use Transcode when the client cannot decode the original video or when another playback requirement cannot be satisfied without conversion.

Possible operations:

- Video transcoding
- Audio transcoding
- Subtitle burn-in
- Resolution conversion
- Bitrate adaptation

Prefer hardware acceleration when verified and appropriate.

Fallback to software processing when hardware processing is unavailable or fails.

## 8.4 Playback Decision Engine

Implement the decision engine as an independent module.

The decision must consider:

- Container support
- Video codec support
- Audio codec support
- Subtitle format and rendering requirements
- Resolution
- Frame rate
- HDR characteristics
- Client decoding capabilities
- Server media source capabilities
- Network constraints
- Hardware acceleration capabilities

Each decision must contain:

- Selected playback method
- Target container
- Target video codec, if conversion is required
- Target audio codec, if conversion is required
- Subtitle processing mode
- Selected acceleration method
- Human-readable explanation
- Machine-readable decision reason

Never infer complete playback compatibility from video codec alone.

# 9. Browser Playback

The browser player must provide:

- Play and pause
- Seeking
- Volume control
- Fullscreen
- Playback speed
- Audio track selection
- Subtitle selection
- Subtitle offset where supported
- Playback quality selection where applicable
- Playback error reporting
- Resume playback
- Progress synchronization

The player must distinguish:

- Native browser playback
- MSE playback
- Server-provided transcoding playback

The browser must never receive media server credentials or long-lived server tokens unnecessarily.

Playback URLs containing credentials must not be written to ordinary application logs.

# 10. Hardware Acceleration

Hardware acceleration is optional.

The application must work without any GPU.

## 10.1 Client Hardware Decoding

Client-side decoding is controlled by the browser, operating system, drivers and hardware.

Do not claim that the server controls the client's GPU decoder.

Use browser capability APIs where available.

Record client capability information without collecting unnecessary personal information.

## 10.2 Linux Server Hardware Acceleration

Support architecture for:

- Intel VAAPI
- Intel QSV
- AMD VAAPI
- NVIDIA NVDEC
- NVIDIA NVENC

Do not assume every FFmpeg build supports every method.

Check the actual FFmpeg build configuration and available codecs.

For Intel and AMD, use appropriate DRM device mappings such as /dev/dri.

For NVIDIA, require the appropriate host driver and NVIDIA Container Toolkit.

## 10.3 Fallback

If hardware acceleration fails:

1. Record the failure.
2. Determine whether software fallback is permitted.
3. Retry using software processing if safe.
4. Report the selected processing mode.
5. Do not silently claim hardware acceleration succeeded.

# 11. Transcoding Job Management

Every transcoding task must have:

- Unique job ID
- Source media reference
- Target output configuration
- Start time
- Current status
- Progress where measurable
- Process identifier
- Cancellation state
- Exit status
- Error details
- Temporary output location

Required states (amended by ADR-0007 — `queued` removed in favor of immediate `409 Conflict` when concurrent capacity is reached):

- preparing
- running
- completed
- failed
- cancelled
- expired

Requirements:

- Limit concurrent jobs atomically under a single lock and return `409 Conflict` when full.
- Limit output resolution and bitrate according to configuration.
- Enforce process timeouts and `.kill_on_drop(true)` on every spawned media/network subprocess (`ffmpeg`, `ffprobe`, `smbclient`, `fframes-studio`).
- Support cancellation and wait for process exit confirmation before deleting segment directories.
- Clean expired temporary files and orphaned cache directories.
- Prevent orphaned FFmpeg processes.
- Prevent one user's job from cancelling another user's job (mandatory `session_id` ownership check).
- Validate all input paths and URLs; never pass upstream media-server credentials into FFmpeg `argv`.
- Never execute arbitrary user-supplied FFmpeg arguments.

# 12. Database and Persistence

Use SQLite for application-owned data.

Store:

- Media server connection metadata
- Encrypted credentials or protected secret references
- Application settings
- Playback preferences
- Optional cached metadata
- Transcoding job metadata
- Application version and migration state

Do not store original media files in SQLite.

Do not store media server passwords or tokens in plaintext.

Use versioned database migrations.

Container recreation must not destroy persistent data.

Database files must be located in a persistent mounted directory.

# 13. Security

Security requirements are mandatory.

- No public exposure by default.
- No database port publication.
- No public transcoder control port.
- No secrets committed to Git.
- No tokens in logs.
- No arbitrary shell execution.
- No unrestricted URL fetching.
- No unrestricted filesystem path access.
- Validate and restrict redirect destinations.
- Protect against SSRF.
- Restrict transcode resource consumption.
- Use secure secret storage.
- Use appropriate authentication for administrative functions.
- Apply rate limiting to sensitive endpoints.
- Validate all external server responses.
- Avoid trusting media metadata as executable input.

The application should initially operate on a trusted LAN, but LAN access must not be treated as equivalent to unrestricted trust.

# 14. Docker Deployment

The default deployment consists of:

1. smart-media-player
2. smart-media-transcoder

The web application and backend API may share one application container initially.

The transcoder must communicate with the application through a private Docker network.

Do not publish the transcoder port to the host by default.

Persistent paths:

- ./data
- ./config
- ./cache/transcode
- ./logs

Use restart policies and health checks.

Use non-root containers wherever practical.

Do not mount the Docker socket into application containers.

Do not mount the complete host filesystem.

GPU device access must be optional and documented.

# 15. fframes Integration Policy

fframes is an optional rendering and video-generation extension.

It is not the primary media playback engine.

It must not be required for:

- Direct Play
- Remux
- Standard FFmpeg transcoding
- Browser playback
- Emby integration
- Plex integration

Any future integration must be isolated behind an optional module interface.

Do not block the main project because fframes is unavailable.

# 16. API Design

Use versioned application APIs.

Initial API namespace:

/api/v1/

Suggested endpoint groups:

/api/v1/servers
/api/v1/libraries
/api/v1/media
/api/v1/playback
/api/v1/transcodes
/api/v1/hardware
/api/v1/settings

Use consistent response structures.

Return structured error codes and useful error descriptions.

Do not expose raw vendor API errors directly to the frontend.

Generate and maintain an OpenAPI specification for the application API.

# 17. Testing Requirements

Every major module must have tests.

## Unit Tests

Required for:

- Domain model conversions
- Playback decision rules
- Codec compatibility evaluation
- Media server identifier handling
- Transcode argument construction
- Configuration validation
- Database migrations

## Integration Tests

Required for:

- Emby connection
- Plex connection
- Library browsing
- Media item retrieval
- Playback session preparation
- Progress reporting
- Transcode job creation
- Transcode cancellation
- Container startup and health checks

Tests must support mock media server responses.

Real-server tests should be optional and require explicitly configured test instances.

## Playback Compatibility Tests

Maintain a test matrix containing:

- Container
- Video codec
- Audio codec
- Subtitle format
- Resolution
- Browser
- Selected playback method
- Expected result
- Actual result

Never mark a format as fully supported solely because FFmpeg can decode it.

# 18. Logging and Diagnostics

Use structured tracing.

Every playback attempt should record:

- Internal session ID
- Media server type
- Media item identifier
- Client capability summary
- Selected playback method
- Decision reason
- Transcoding job ID, if applicable
- Final result

Never record passwords, tokens or full credential-bearing URLs.

Provide useful diagnostics for:

- Adapter connection errors
- Authentication errors
- Unsupported codecs
- Missing GPU devices
- FFmpeg initialization failures
- Transcoding failures
- Browser playback errors

# 19. Dependency and License Management

Pin and verify important dependency versions.

Record:

- Rust toolchain version
- Node.js version
- FFmpeg version
- FFmpeg build configuration
- Frontend dependency lockfile
- Cargo.lock

Do not distribute FFmpeg binaries without reviewing the applicable FFmpeg and codec library licenses.

Document whether the selected FFmpeg build uses LGPL, GPL or other optional components.

Do not enable nonfree or GPL components without an explicit licensing decision.

Maintain a third-party license inventory.

# 20. AI Agent Working Rules

Before modifying code:

1. Inspect the repository.
2. Read this AGENTS.md.
3. Read relevant architecture documents.
4. Inspect existing implementation.
5. Identify the exact files and modules affected.
6. Report assumptions and missing information.
7. Do not invent existing implementation results.

When implementing:

- Make small, reviewable changes.
- Keep module responsibilities clear.
- Avoid unrelated refactoring.
- Add or update tests.
- Run formatting and linting.
- Run relevant unit and integration tests.
- Report commands executed and actual results.
- Do not claim tests passed if they were not executed.
- Do not fabricate benchmark results.
- Do not silently replace a selected technology.

When a design decision changes:

1. Explain why the current design is insufficient.
2. Propose the alternative.
3. Document trade-offs.
4. Create or update an ADR.
5. Wait for approval when the change materially affects the project architecture.

# 21. Required Development Documents

Maintain these documents:

- PROJECT-STATUS.md
- docs/SITEMAP.md
- docs/architecture/system-overview.md
- docs/architecture/playback-pipeline.md
- docs/architecture/media-server-adapters.md
- docs/architecture/hardware-acceleration.md
- docs/architecture/docker-deployment.md
- docs/api/openapi.yaml
- docs/compatibility/playback-matrix.md
- docs/adr/ (ADR-0001 through ADR-0007+)
- docs/requirements/
- docs/research/
- docs/development/
- docs/audits/

# 22. Definition of Done

A task is complete only when:

- Implementation matches the approved architecture (`ADR-0001`–`0007`).
- Relevant tests exist.
- Relevant tests have actually been executed (never skipped or fabricated; frontend tests must run with `CI=true`).
- Formatting and lint checks pass (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `npm --prefix apps/web run lint`).
- Error handling is implemented and upstream error status codes are preserved accurately.
- Security requirements are respected.
- Documentation and `PROJECT-STATUS.md` are updated.
- No secrets are committed.
- No unverified claims are made in the completion report.

A feature that only compiles but has not been tested must be reported as unverified.

# 23. Agent Roles, Helper Subagents & EGM Governance

This repository follows the **Engineering Governance Methodology (EGM)** 13-phase lifecycle tracked in `PROJECT-STATUS.md`:

- **Primary Coding Agent (Coordinator / Implementer)**:
  - Owns planning, task execution strictly within the currently approved milestone (`M0`–`M4` in `docs/development/task-breakdown.md`), verification, and user-facing gate reports.
  - Must NEVER combine unapproved optional backlog tasks (`TASK-OPT-*`) into an approved milestone.
- **Independent Read-Only Helper & Reviewer Subagents (Goldfish Protocol)**:
  - Architecture reviews (Phase 4) and independent code quality audits (Phase 10) MUST be executed by fresh-context, read-only subagents (`egm-design`, `egm-codebase-details`, `egm-implementation-readiness`, `egm-zoom-out`, etc.) that do NOT inherit the implementer's bias and make ZERO edits to code or docs.
  - Subagent findings are synthesized and resolved transparently in `docs/audits/review-resolution.md`.
- **Mandatory Approval Gates**:
  - Stop at every phase gate (Phases 0–13) and every milestone boundary (`M0` → verify → wait for approval → `M1` → ...).
  - Status honesty rule: NEVER mark planned code fixes as `Resolved` in audit/resolution docs — use `Accepted` until implemented and verified, reserving `Resolved` strictly for pure documentation fixes already edited and verified, and `Verified` for code fixes actually implemented and tested.

# 24. Non-Negotiable Hard Red Lines

Every agent working in this repository MUST obey these red lines without exception:

1. **No Unapproved Scope Creep**: Never execute `TASK-OPT-*` items or start the next milestone (`M(n+1)`) before the user explicitly approves completion of `M(n)`.
2. **No Secret Exposure or Plaintext Persistence**: Never commit `.env`, `secret.key`, tokens, or passwords; never pass upstream credentials into FFmpeg `argv`; never log unredacted tokens or credential-bearing URLs.
3. **No Sandbox or Access-Control Bypasses**: Never weaken `FileManager` canonicalized parent-dir/root-protection checks, SSRF/DNS rebinding defenses, CORS allowlists, or `SMP_ADMIN_TOKEN` auth checks to make a test pass.
4. **No Live Production Mutation During Dev/Test**: Never test directly against live remote host data (`192.168.9.165`) or real media libraries; use isolated temp directories, in-memory SQLite, and mock servers.
5. **No Hanging Test Runs**: Always set `CI=true` when executing frontend test runners (`vitest run`) so interactive watch mode can never hang.
6. **No Fabricated Verification or Coverage**: Report exact executed commands, pass/fail counts, and real file/symbol coverage; never invent percentages or claim untested behavior works.
7. **No Unapproved Git Publish / Push / Tag**: Never run `git commit`, `git push`, `git tag`, or deploy to remote servers unless explicitly instructed by the user.
8. **No Accidental Manifest / Lockfile Drift**: Always inspect `git diff --stat` before handoff to verify only approved files for the active milestone were touched.

# 25. Milestone Execution & Handoff Template

At the end of every Phase 8 milestone (`M0`–`M4`) or governance handoff, report strictly in this structure:

```markdown
## Milestone <M#> Completion Report

- **Approved Scope**: `TASK-XXX` – `TASK-YYY` (exact list of completed tasks)
- **Files Changed** (`git diff --stat`): `<list of modified/created/deleted files>`
- **Verification Commands & Actual Results**:
  - `<command 1>` → `<exact exit code & pass/fail counts>`
  - `<command 2>` → `<exact exit code & pass/fail counts>`
- **Audits / Findings Closed (`Accepted` → `Verified`)**: `<GFR-XXX, ...>`
- **Unverified / Remaining Items**: `<explicitly state None or list exact gaps>`
- **Gate Status**: Stopped at `<M#>` boundary. Awaiting user approval to proceed to `<M#+1 / Phase 9>`.
```

**End of AGENTS.md**

## UI/UX Design Rules

- UI/UX design tasks should use UI/UX Pro Max Skill when available.
- Analyze the existing project architecture before changing UI.
- Establish a consistent design system before implementing new interfaces.
- Use centralized design tokens for colors, typography, spacing, borders, and shadows.
- Prefer reusable components over duplicated UI implementations.
- Preserve existing business logic and application architecture.
- Verify responsive layouts, accessibility, keyboard navigation, and visual consistency.