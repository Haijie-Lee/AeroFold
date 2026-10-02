-- +goose Up
-- relay_sid_map（SEC-05 Task 3）：sid→session 解析面。sid=HMAC 派生不可逆，
-- hub 不回传 session_id，srv 侧唯一凭 sid 反查会话的存储面（T4 内部取数消费）。
CREATE TABLE IF NOT EXISTS relay_sid_map (
    sid        TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
-- Down 段不提供（forward-only 先例；本文件任何注释行禁含 goose 注解前缀 token——见 T0 fresh-F1）
