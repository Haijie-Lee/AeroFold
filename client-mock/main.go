// client-mock — AeroFold 发送端 UI 的 Mock 服务端（U-UI-02）。
//
// 对 docs/api/contract-v1.md v1.0 快照实现**发送端所需 REST/WS 子集**：
//   - REST 子集 14 端点（health/devices×3/pair×2/sessions×8）+ mock 控制面 /__mock/*×4；
//   - WS /api/v1/ws：首帧 device.auth（Ed25519 挑战-响应），失败关 4401（契约 §4.1）；
//   - 错误信封/错误码逐字守契约 §2.1/§2.2；漂移只写 docs/api/DRIFT-LOG.md，契约文件只读。
//
// dev 简化（入对账注记，T5）：不透明 token 永不过期（无 JWT，对齐快照挂起①）；
// 心跳 15s/45s 不执法；打 HTTP 访问日志。
package main

import (
	"fmt"
	"net/http"
	"os"

	"github.com/Haijie-Lee/AeroFold/client-mock/internal/api"
	"github.com/Haijie-Lee/AeroFold/client-mock/internal/store"
)

func main() {
	addr := os.Getenv("MOCK_ADDR")
	if addr == "" {
		addr = "127.0.0.1:8091" // 契约矩阵：缺省 127.0.0.1:8091，冲突时 env 换口（R2）
	}

	st := store.New()
	srv := http.Server{
		Addr:    addr,
		Handler: api.NewServer(st).Handler(),
	}

	fmt.Printf("mock listening on %s\n", addr)
	if err := srv.ListenAndServe(); err != nil {
		fmt.Fprintln(os.Stderr, "mock server exit:", err)
		os.Exit(1)
	}
}
