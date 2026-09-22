package ws

// 握手层：Accept（服务端升级）与 Dial（客户端拨号）对库同名函数的薄封装。
// 握手失败（非 GET / 版本不符 / 缺 Upgrade 头等）由库完成协议拒绝并写 HTTP 响应：
// 实证（v1.8.15 accept.go verifyClientRequest）：非 GET → 405；版本 ≠ 13 →
// 400 + 响应头 Sec-WebSocket-Version: 13；HTTP<1.1 / 缺 Upgrade / 缺 Connection → 426。
// 失败均为纯状态码，无信封（§6）。

import (
	"context"
	"net/http"

	"github.com/coder/websocket"
)

// Accept 升级连接；握手成功返回适配 *Conn，失败返回库错误（响应已由库写出）。
func Accept(w http.ResponseWriter, r *http.Request) (*Conn, error) {
	c, err := websocket.Accept(w, r, &websocket.AcceptOptions{
		// R-Q11：不做 Origin 校验——库默认拒绝跨源 Origin（403），
		// 显式关闭校验使任意 Origin 可握手（Go 客户端本就不发 Origin，不受影响）
		InsecureSkipVerify: true,
	})
	if err != nil {
		return nil, err
	}
	return newConn(c), nil
}

// DialOptions 为库 DialOptions 的薄封装（仅暴露本项目所需字段）。
type DialOptions struct {
	HTTPHeader http.Header
	// HTTPClient 透传库自定义客户端（wsprobe -insecure-tls 需带 InsecureSkipVerify
	// 的 Transport 以支持 wss 自签场景）；nil = 库默认。仅增量字段，既有调用方
	// 均为 nil 或键面量（conn_test / integration tests），编译契约不变。
	HTTPClient *http.Client
}

// Dial 拨号 WS（http/https URL 由库按 ws/wss 解释）；
// 库返回的握手响应仅含握手细节，此处不上抛（§6 签名）。
func Dial(ctx context.Context, url string, opts *DialOptions) (*Conn, error) {
	var libOpts *websocket.DialOptions
	if opts != nil {
		libOpts = &websocket.DialOptions{HTTPHeader: opts.HTTPHeader, HTTPClient: opts.HTTPClient}
	}
	c, _, err := websocket.Dial(ctx, url, libOpts)
	if err != nil {
		return nil, err
	}
	return newConn(c), nil
}
