-- ADR-0007 §1 & §3: 新增转码解码模式可观测列，并将历史遗留的 queued 状态规范为 expired
ALTER TABLE transcode_jobs ADD COLUMN decode_mode TEXT NOT NULL DEFAULT 'software';
UPDATE transcode_jobs SET status = 'expired' WHERE status = 'queued';
