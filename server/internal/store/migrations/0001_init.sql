-- +goose Up
CREATE TABLE devices (
  device_id TEXT PRIMARY KEY,
  public_key BYTEA UNIQUE NOT NULL,
  fingerprint TEXT NOT NULL,
  platform TEXT NOT NULL, name TEXT NOT NULL,
  receiving_paused BOOLEAN NOT NULL DEFAULT false,
  revoked_at TIMESTAMPTZ, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  last_seen_at TIMESTAMPTZ
);
CREATE TABLE device_auth_challenges (
  nonce TEXT PRIMARY KEY, device_id TEXT NOT NULL REFERENCES devices,
  expires_at TIMESTAMPTZ NOT NULL, used_at TIMESTAMPTZ
);
CREATE TABLE receive_keys (
  key_id TEXT PRIMARY KEY,
  device_id TEXT NOT NULL REFERENCES devices, type TEXT NOT NULL CHECK (type IN ('fixed','temp')),
  key_hash TEXT NOT NULL, prefix TEXT NOT NULL,
  ttl_seconds INT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  expires_at TIMESTAMPTZ NOT NULL, grace_expires_at TIMESTAMPTZ,
  used_at TIMESTAMPTZ, revoked_at TIMESTAMPTZ, rotated_from TEXT REFERENCES receive_keys
);
CREATE INDEX idx_keys_device ON receive_keys(device_id, type);
CREATE TABLE sender_allowlist (
  owner_device_id TEXT NOT NULL REFERENCES devices, sender_device_id TEXT NOT NULL,
  fingerprint TEXT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (owner_device_id, sender_device_id)
);
CREATE TABLE auth_attempts (
  subject_kind TEXT NOT NULL, subject TEXT NOT NULL, ok BOOLEAN NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_attempts ON auth_attempts(subject_kind, subject, created_at);
CREATE TABLE lockouts (
  subject_kind TEXT NOT NULL, subject TEXT NOT NULL, until TIMESTAMPTZ NOT NULL,
  reason TEXT NOT NULL, PRIMARY KEY (subject_kind, subject)
);
CREATE TABLE key_audit_log (
  seq BIGSERIAL PRIMARY KEY, actor_device_id TEXT, key_id TEXT, action TEXT NOT NULL,
  result TEXT NOT NULL, ip TEXT, ua TEXT, request_id TEXT,
  detail JSONB, created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
