-- +goose Up
CREATE TABLE device_relay_usage (
    device_id  TEXT NOT NULL,
    month      TEXT NOT NULL,            -- 'YYYY-MM'（UTC 日历月；窗口键）
    bytes_used BIGINT NOT NULL DEFAULT 0,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (device_id, month)
);
CREATE TABLE relay_usage_events (
    session_id  TEXT NOT NULL,
    reporter    TEXT NOT NULL,           -- 'host'|'guest'|'diag'|'relay'|'checkup'（closed label 集；'relay'=SEC-05 服务端权威上报；
    --   'checkup'=PC-02 C9B 体检伪会话独立幂等槽，见 0007_checkup_relay_offers.sql）
    bytes       BIGINT NOT NULL,
    reported_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (session_id, reporter)   -- 幂等键：同会话同报告方恰一次
);
-- Down 段不提供（forward-only 先例；本文件任何注释行禁含 goose 注解前缀 token——见 T0 fresh-F1）
