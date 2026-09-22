-- +goose Up
-- files 表（U-M1-04 Task 1；列集逐字 SRS §6.4「文件」表，按 plan 裁定做以下更正，
-- 其余逐字）：
--   ① id UUID → file_id TEXT PRIMARY KEY（R-ID-FORM 判例延续：file_ 前缀 + 22 字符
--      base64url，NewID 归 internal/files——R-M3；U-M1-02 起全库 TEXT 主键口径）；
--   ② session_id UUID → TEXT NOT NULL REFERENCES sessions(session_id) ON DELETE
--      CASCADE（0002 判例⑤同口径的类型对齐：FK 指向 TEXT 主键）；
--   ③ state 增 CHECK 五值闭集（SRS §6.4 files.state 列注释枚举逐字，禁造状态）；
--   ④ upload_id 本单元只建列（U-M1-05 tus 接线时消费）。
-- hash_algo DEFAULT 'blake3' 与 transferred_bytes DEFAULT 0 即 Q8 裁定的 /pair 落行
-- 字段默认值载体（INSERT 不列这两列即得默认）；mime 请求体无 → 恒 NULL（列可空）。
-- 不加 (session_id, rel_path) 唯一约束（SRS schema 逐字；重复 rel_path 允许——
-- REVISION v1.3 A7「plain INSERT 语义」登记）。
CREATE TABLE files (
  file_id           TEXT PRIMARY KEY,
  session_id        TEXT NOT NULL REFERENCES sessions(session_id) ON DELETE CASCADE,
  rel_path          TEXT NOT NULL,
  size              BIGINT NOT NULL,
  mime              TEXT,             -- 请求体未携带（/pair 与 POST files 均无 mime 字段）→ 恒 NULL
  hash_algo         TEXT NOT NULL DEFAULT 'blake3',
  hash              TEXT,             -- 空串归 NULL（与 mime 同口径：未携带即无值）
  state             TEXT NOT NULL CHECK (state IN ('pending','transferring','verifying','completed','failed')),
  transferred_bytes BIGINT NOT NULL DEFAULT 0,
  upload_id         TEXT              -- tus 兼容的上传资源 ID（U-M1-05 消费，本单元只建列）
);
CREATE INDEX idx_files_session ON files(session_id);

-- 挂起⑭兑现：transfer_events.file_id 补 FK（0002 建列时暂不加——files 表挂本单元；
-- 该列 TEXT 可空，类型匹配、SET NULL 前提满足）。
ALTER TABLE transfer_events ADD CONSTRAINT fk_transfer_events_file
  FOREIGN KEY (file_id) REFERENCES files(file_id) ON DELETE SET NULL;
