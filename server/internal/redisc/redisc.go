// Package redisc 封装 go-redis 客户端（U-M1-03 R1：新增外部依赖之一）。
// 只暴露本单元所需的最小命令面（plan §6 签名锁定），redis.Client 不跨包泄漏。
package redisc

import (
	"context"
	"errors"
	"fmt"
	"time"

	"github.com/redis/go-redis/v9"
)

// Client 为 go-redis 客户端薄包装；字段私有，上层经方法访问（§6：不泄漏库类型）。
type Client struct {
	cli *redis.Client
}

// New 建连 + PING 探活（5s 超时）；探活失败返回 err（main.go 装配失败即退出，编排 R1）。
func New(ctx context.Context, addr, password string) (*Client, error) {
	// Password 可空：redis:7-alpine 默认无密码，空串即无 AUTH
	cli := redis.NewClient(&redis.Options{Addr: addr, Password: password})
	// PING 单独 5s 有界：地址错/服务未起时启动即失败，而非带着半开连接继续运行
	pingCtx, cancel := context.WithTimeout(ctx, 5*time.Second)
	defer cancel()
	if err := cli.Ping(pingCtx).Err(); err != nil {
		_ = cli.Close() // 探活失败不泄漏底层连接；关闭错误无信息量，Ping 错误才是主因
		return nil, fmt.Errorf("redisc: ping %s: %w", addr, err)
	}
	return &Client{cli: cli}, nil
}

// Close 关闭底层连接；优雅停机路径由 main.go 在 srv.Shutdown 后调用（plan §9）。
func (c *Client) Close() error { return c.cli.Close() }

// Ping 探活；调用方自带 context 超时。
func (c *Client) Ping(ctx context.Context) error { return c.cli.Ping(ctx).Err() }

// SetString 写 string 键；ttl 为零值表示不过期（presence 路径恒传 PresenceTTL）。
func (c *Client) SetString(ctx context.Context, key, val string, ttl time.Duration) error {
	return c.cli.Set(ctx, key, val, ttl).Err()
}

// GetString 读 string 键；redis.Nil 区分「键不存在」（ok=false, err=nil）与真实错误。
func (c *Client) GetString(ctx context.Context, key string) (val string, ok bool, err error) {
	val, err = c.cli.Get(ctx, key).Result()
	if errors.Is(err, redis.Nil) {
		return "", false, nil
	}
	if err != nil {
		return "", false, err
	}
	return val, true, nil
}

// SetNX 原子占位写（key 不存在才写并设 TTL）；返回 false = 键已存在。U-C-01 T3
// 幂等占位门依赖其原子性——禁 GET-then-SET 替代（两步间竞态窗口会放行并发重放）。
func (c *Client) SetNX(ctx context.Context, key, val string, ttl time.Duration) (bool, error) {
	return c.cli.SetNX(ctx, key, val, ttl).Result()
}

// Del 删除零或多个键；Redis DEL 对不存在的键为 no-op，不报错。
func (c *Client) Del(ctx context.Context, keys ...string) error {
	return c.cli.Del(ctx, keys...).Err()
}

// TTL 返回键剩余存活时间；键不存在 = -2s、无过期 = -1s（Redis 协议语义透传，
// Task 3 集成测试断言 presence 键 TTL ∈ (0, 45] 依赖该语义）。
func (c *Client) TTL(ctx context.Context, key string) (time.Duration, error) {
	return c.cli.TTL(ctx, key).Result()
}
