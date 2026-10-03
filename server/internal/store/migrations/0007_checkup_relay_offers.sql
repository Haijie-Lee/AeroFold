-- +goose Up
-- checkup_relay_offers（PC-02 C9B）：体检伪会话登记面。mint 时插行（与铸币同请求
-- 路径），internal relay-usage 解析链以本表存在性（TTL 内）判定「伪会话」——记账
-- 改走 (伪会话 id, 'checkup') 独立幂等槽（relay_usage_events reporter 闭集扩值，
-- 与真实 (真实会话, 'relay') 槽物理隔离，权威计量零触碰），月账归 requester 设备
-- （checkup 字节入 requester 月配额池，防体检旁路）。
-- 列型裁定：两 id 均 TEXT 非 plan 稿 UUID——0002 勘误①同判例（会话 id = sess_ 前缀
-- TEXT 非 uuid）；伪会话 id 为 32-hex 无连字符，uuid 列读回强制加连字符规范化，
-- 与 relay_sid_map（TEXT）同 id 双形态漂移。无 FK 沿计量表族判例（0005/0006 两表
-- 裸 TEXT——账面证据不随会话/设备删除级联消失）。
-- 过期清理：查询时 TTL 过滤判活（LookupCheckupRelayOffer 的 expires_at > now 条件，
-- device_auth_challenges 判例），无后台清扫——0005/0006 计量表族亦无清扫先例。
CREATE TABLE IF NOT EXISTS checkup_relay_offers (
    id                  TEXT PRIMARY KEY,      -- 伪会话 id（32-hex；relay_sid_map.session_id 伪行同值）
    parent_session_id   TEXT NOT NULL,         -- 铸币所骑真实会话 id（审计溯源；不参与解析链）
    requester_device_id TEXT NOT NULL,         -- 月账归属设备（checkup 字节入其配额池）
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at          TIMESTAMPTZ NOT NULL   -- 有效性上界（=票 TTL；TTL 过滤判活条件）
);
-- Down 段不提供（forward-only 先例；本文件任何注释行禁含 goose 注解前缀 token——见 T0 fresh-F1）
