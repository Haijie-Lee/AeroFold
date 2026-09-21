package store

import (
	"context"
	"testing"
)

// 本地无 PG：单测覆盖 DSN 解析错误路径与惰性建池（pgxpool.New 只解析不拨号）；
// 迁移与真实库行为由 CI integration job 验证（migrations_integration_test.go）。

func TestNewPoolInvalidDSNReturnsError(t *testing.T) {
	// sslmode 非法值在 pgx 配置解析阶段即报错，不需要真实库可达
	_, err := NewPool(context.Background(), "postgres://aerofold:aerofold_dev@127.0.0.1:5432/aerofold?sslmode=bogus")
	if err == nil {
		t.Fatal("expected error for invalid DSN, got nil")
	}
}

func TestNewPoolValidDSNIsLazy(t *testing.T) {
	// pgxpool.New 不建立连接：本机无 PG 也必须成功，首次 Acquire 才拨号
	p, err := NewPool(context.Background(), "postgres://aerofold:aerofold_dev@127.0.0.1:5432/aerofold?sslmode=disable")
	if err != nil {
		t.Fatalf("expected lazy pool creation to succeed, got %v", err)
	}
	defer p.Close()
}

func TestSQLDBReturnsUsableHandle(t *testing.T) {
	// 钉住 pgx 驱动注册：若 stdlib 副作用导入被移除，sql.Open 在此报 unknown driver。
	// 注意 pgx stdlib 的 OpenConnector 只存 DSN，坏 DSN 到首次连接才报错——
	// 该路径需真实拨号，归 CI integration 验证，不在本地单测范围。
	p, err := NewPool(context.Background(), "postgres://aerofold:aerofold_dev@127.0.0.1:5432/aerofold?sslmode=disable")
	if err != nil {
		t.Fatalf("NewPool: %v", err)
	}
	defer p.Close()

	db, err := p.SQLDB()
	if err != nil {
		t.Fatalf("SQLDB: %v", err)
	}
	// 测试内 Close 失败无处置意义；显式 _ = 满足 errcheck（golangci-lint v2.13.2）
	defer func() { _ = db.Close() }()
}
