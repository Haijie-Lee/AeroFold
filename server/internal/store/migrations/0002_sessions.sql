-- +goose Up
-- sessions/transfer_events（U-M1-03 Task 4；列集逐字 SRS §6.4 :1894-1920/:1993-2000，
-- 按 plan 裁定做以下更正，其余逐字）：
--   ① id UUID → session_id TEXT PRIMARY KEY（R-ID-FORM：sess_ 前缀，与 dev_/key_ 同构；
--      U-M1-02 起全库 TEXT 主键口径）；
--   ② sender/receiver_device_id、key_id 同步 TEXT REFERENCES 既有 TEXT 主键表；
--   ③ 新增 pause_reason TEXT（plan A6：FR-4.6d 要求 paused(peer_offline) 可查询，
--      SRS §6.4 未列）；
--   ④ state 增 CHECK 13 态闭集（逐字 SRS §5.4 状态名，禁造状态）；
--   ⑤ transfer_events.session_id 更正为 TEXT NOT NULL REFERENCES sessions(session_id)
--      （SRS :1995 的 UUID 对不上 TEXT 主键，属类型漂移，plan 已裁定）；file_id 暂不加
--      FK——files 表挂 U-M1-04，由 0003 迁移补（plan 挂起⑭）。
-- C5/C8 列（path_*/relay_*/link_check_id 等）全量建出：U-M1-04 写入用，本单元只建不写。
CREATE INDEX idx_keys_prefix ON receive_keys(prefix);
CREATE TABLE sessions (
  session_id         TEXT PRIMARY KEY,
  sender_device_id   TEXT NOT NULL REFERENCES devices,
  receiver_device_id TEXT NOT NULL REFERENCES devices,
  key_id             TEXT REFERENCES receive_keys,
  key_type           TEXT NOT NULL,
  state              TEXT NOT NULL CHECK (state IN ('pending','accepted','rejected','expired','connecting','transferring','relay_verifying','awaiting_consent','paused','verifying','completed','failed','abandoned')),
  path_type          TEXT,             -- lan|ipv4_punch|tcp_punch|ipv6|relay（建链完成后写入，用于成本归因与排障）
  path_measured_mbps NUMERIC(8,2),     -- 链路择优时的实测吞吐
  path_selected_reason TEXT,           -- fastest|relay_faster_than_direct|strict_direct|health_prior|only_available（C7：择优必须可解释）
  -- ↓ C8 新增：回退路径速率验收相关字段（降级不再是黑箱）
  relay_region       TEXT,             -- 若走中继，记录实际选中的中继地域（多地域择优的结果，用于成本与体验归因）
  relay_accept_mbps  NUMERIC(8,2),     -- 中继速率验收探针的实测值（FR-10.2，与 path_measured_mbps 区分：前者是「入场前验收」）
  relay_accept_verdict TEXT,           -- accepted|below_floor|unusable（NFR-2.13 的门槛判定结论）
  relay_accept_probe_seconds INT,      -- 本次实际使用的验收探针时长（5 或 30，随 D20 结论与服务端策略变化）
  relay_node_switches INT NOT NULL DEFAULT 0, -- 中继节点切换次数（FR-10.3）
  failback_count     INT NOT NULL DEFAULT 0,  -- 回切直连成功次数（FR-10.6，用于统计限速的时变性）
  link_check_id      UUID,             -- 若本次选路采用了体检先验，记录来源（C7）
  fallback_count     INT NOT NULL DEFAULT 0, -- 运行中路径切换次数（用于质量看板）
  total_bytes        BIGINT NOT NULL DEFAULT 0,
  transferred_bytes  BIGINT NOT NULL DEFAULT 0,
  reject_reason      TEXT,
  pause_reason       TEXT,             -- A6：paused 会话的暂停原因（peer_offline 等，FR-4.6d 可查询）
  created_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
  accepted_at        TIMESTAMPTZ,
  ended_at           TIMESTAMPTZ,
  last_activity_at   TIMESTAMPTZ
);
CREATE INDEX idx_sessions_sender ON sessions(sender_device_id, created_at DESC);
CREATE INDEX idx_sessions_receiver_state ON sessions(receiver_device_id, state);
CREATE INDEX idx_sessions_state_activity ON sessions(state, last_activity_at);

-- 审计与事件（SRS :1993-2001 逐字 + 更正⑤）；type='session.state' 时
-- payload={from,to,reason}（plan A6 约定）。
CREATE TABLE transfer_events (
  id          BIGSERIAL PRIMARY KEY,
  session_id  TEXT NOT NULL REFERENCES sessions(session_id) ON DELETE CASCADE,
  file_id     TEXT,
  type        TEXT NOT NULL,
  payload     JSONB,
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_transfer_events_session ON transfer_events(session_id, created_at DESC);
