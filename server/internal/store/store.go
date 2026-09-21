// Package store 提供数据层基线：pgx 连接池、pgx stdlib 通路与 goose 嵌入迁移。
//
// 连接 DSN 来自 DATABASE_URL env（compose 提供 dev 默认值，见 Global Constraints GC2）。
package store

import (
	"context"
	"database/sql"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgconn"
	// 副作用导入：init 注册 database/sql 驱动名 "pgx"（pgx v5.11.0 未导出常量，名字以 Register 调用为准）
	"github.com/jackc/pgx/v5/pgxpool"
	_ "github.com/jackc/pgx/v5/stdlib"
	"github.com/pressly/goose/v3"
)

// MigrationsDir 为 embed FS 内的迁移目录（= internal/store/migrations/）。
const MigrationsDir = "migrations"

// Pool 包装 pgxpool.Pool，是全部业务包（auth/keys/allowlist/ratelimit/audit）的 DB 注入点。
type Pool struct {
	dsn  string
	pool *pgxpool.Pool
}

// NewPool 解析 DSN 并建池，不拨号（惰性连接：首次 Acquire 才建立）。
// DSN 非法在解析期即报错——本机无 PG 也可验证该路径。
func NewPool(ctx context.Context, dsn string) (*Pool, error) {
	pool, err := pgxpool.New(ctx, dsn)
	if err != nil {
		return nil, err
	}
	return &Pool{dsn: dsn, pool: pool}, nil
}

// Close 释放池内全部连接；对未建立过连接的池同样安全。
func (p *Pool) Close() { p.pool.Close() }

// SQLDB 返回 pgx stdlib 通路（迁移与集成测试 fixture 用）。
// 独立于 pgxpool 的 database/sql 池，用后由调用方 Close。
func (p *Pool) SQLDB() (*sql.DB, error) {
	// pgx stdlib 的 OpenConnector 只存 DSN 不解析：坏 DSN 到首次连接才报错（CI 验证）
	return sql.Open("pgx", p.dsn)
}

// Exec/Query/QueryRow 是业务包（auth/keys/ratelimit/allowlist/audit）的 SQL 通路。
// plan「内部包签名」的 Pool 只列 NewPool/Close/SQLDB，但同一节各业务包均持
// DB *store.Pool 直跑 SQL——故在此委托 pgx 池的最小入口，pgxpool 本体保持私有，
// 业务包无需感知池实现细节。
func (p *Pool) Exec(ctx context.Context, sql string, args ...any) (pgconn.CommandTag, error) {
	return p.pool.Exec(ctx, sql, args...)
}

func (p *Pool) Query(ctx context.Context, sql string, args ...any) (pgx.Rows, error) {
	return p.pool.Query(ctx, sql, args...)
}

func (p *Pool) QueryRow(ctx context.Context, sql string, args ...any) pgx.Row {
	return p.pool.QueryRow(ctx, sql, args...)
}

// Begin 开启 pgx 事务：keys Service 的「写路径与审计同事务」（F7）通路。
// audit.KeyEvent 形参是 pgx.Tx（plan 签名逐字），故必须走 pgx 事务而非 SQLDB 的
// database/sql Tx——与上方 Exec/Query/QueryRow 同为业务包的最小委托入口。
func (p *Pool) Begin(ctx context.Context) (pgx.Tx, error) {
	return p.pool.Begin(ctx)
}

// Migrate 将嵌入迁移应用到 goose 版本位（幂等，可重复执行）。
// 内部三步：SetDialect("postgres") → SetBaseFS(embedFS) → UpContext(ctx, db, MigrationsDir)。
func Migrate(ctx context.Context, db *sql.DB) error {
	if err := goose.SetDialect("postgres"); err != nil {
		return err
	}
	goose.SetBaseFS(migrationsFS)
	return goose.UpContext(ctx, db, MigrationsDir)
}
