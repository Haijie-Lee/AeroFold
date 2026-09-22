package redisc

import (
	"context"
	"testing"
	"time"
)

// TestNewInvalidAddr 钉死 New 失败路径：地址不可达 → err（main.go 装配失败即 os.Exit(1) 的依据）。
// 真 Redis 的读写通路无本地 Docker，由 CI integration job（up postgres redis）覆盖——本文件零 tag。
func TestNewInvalidAddr(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	if _, err := New(ctx, "127.0.0.1:1", ""); err == nil {
		t.Fatal("New(不可达地址) 应返回错误")
	}
}
