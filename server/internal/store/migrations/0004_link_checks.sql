-- +goose Up
-- link_checks 链路体检结果（U-M1-05 Task 1；列集逐字 SRS §6.4「链路体检结果」表，
-- 按 plan 裁定做以下更正，其余逐字）：
--   ① id UUID → check_id UUID PRIMARY KEY（Q7 + R-ID 判例①同构：0002 sessions→session_id、
--      0003 files→file_id；0002 已建 sessions.link_check_id UUID 列，TEXT 主键会逼出 ALTER；
--      应用侧 crypto/rand UUIDv4——go.mod 无 google/uuid，不引依赖）；
--   ② device_id/peer_device_id/adopted_by_session 的 UUID REFERENCES devices(id)/sessions(id)
--      → TEXT REFERENCES devices(device_id)/sessions(session_id)（0002 判例⑤同口径：全库 TEXT
--      主键，UUID FK 指 TEXT PK 类型不兼容，goose 迁移直接失败）；
--   ③ profile CHECK 三值 quick|standard|deep（Q8：契约 §3.9 规范源；SRS :1929 注释两值属摘要降级）；
--   ④ sessions.link_check_id 补 FK（0002 建列时本表未建暂不加——U-M1-04 挂起⑭判例）；
--   ⑤ files.upload_id 补索引（PATCH 数据面高频按 upload_id 点查，无索引全表扫）。
CREATE TABLE link_checks (
  check_id               UUID PRIMARY KEY,
  device_id              TEXT NOT NULL REFERENCES devices(device_id),
  peer_device_id         TEXT NOT NULL REFERENCES devices(device_id),
  started_at             TIMESTAMPTZ NOT NULL,
  profile                TEXT NOT NULL CHECK (profile IN ('quick','standard','deep')),
  -- Layer A 本机网络画像（测量列全部可空：发起时未知，上报后落值）
  nat_type               TEXT CHECK (nat_type IN ('nat1','nat2','nat3','nat4','unknown')),
  cgnat                  BOOLEAN,
  multi_layer_nat        BOOLEAN,
  udp_outbound           BOOLEAN,
  ipv6_present           BOOLEAN,
  ipv6_inbound_reachable BOOLEAN,
  -- Layer C 带宽实测
  uplink_mbps            NUMERIC(8,2),
  downlink_mbps          NUMERIC(8,2),
  -- 流量计量（FR-9.11）
  probe_bytes_up         BIGINT NOT NULL DEFAULT 0,
  probe_bytes_down       BIGINT NOT NULL DEFAULT 0,
  probe_bytes_via_relay  BIGINT NOT NULL DEFAULT 0,
  -- 结论
  path_results           JSONB NOT NULL,    -- 发起时 '{}'
  bottleneck             TEXT CHECK (bottleneck IN ('uplink','qos_throttle','downlink','disk','none')),
  recommended_path       TEXT CHECK (recommended_path IN ('lan','ipv4_punch','tcp_punch','ipv6','relay')),
  adopted_by_session     TEXT REFERENCES sessions(session_id)  -- M1 不写（NULL），消费方后续单元
);
-- 前置防御：link_check_id 列 0002 建列后无写入方（C7 消费方后续单元才上线），存量值应恒 NULL；
-- 迁移内显式清一次，杜绝存量脏值炸 FK（B-R3-4）。
UPDATE sessions SET link_check_id = NULL WHERE link_check_id IS NOT NULL;
ALTER TABLE sessions ADD CONSTRAINT fk_sessions_link_check
  FOREIGN KEY (link_check_id) REFERENCES link_checks(check_id) ON DELETE SET NULL;
CREATE INDEX idx_files_upload_id ON files(upload_id);
CREATE INDEX idx_link_checks_device_started ON link_checks(device_id, started_at DESC);
