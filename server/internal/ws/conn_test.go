package ws

// 语义适配测试（Task 2）：钉死 coder/websocket v1.8.15 在本包映射面上的实际行为。
// 纪律：零 sleep——所有阻塞操作一律 context deadline + channel 同步（R-CONTRACT-5）。
// 库行为实证出处以「库实证」注释登记；与 plan/brief 预估不符处以实测为准。

import (
	"bytes"
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"

	"github.com/coder/websocket"
)

// testTimeout 是单个阻塞操作的 deadline 上限；同时充当防悬挂保险（handler 必须在此内退出）。
const testTimeout = 5 * time.Second

// serveWS 启动 WS 测试服务器：Accept 成功后同步执行 fn 作为服务端行为脚本，
// fn 返回后 handler 结束。fn 内所有阻塞操作必须带 deadline，保证 Cleanup 的
// ts.Close()（等待 handler 返回）不悬挂。
func serveWS(t *testing.T, fn func(c *Conn)) *httptest.Server {
	t.Helper()
	ts := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		c, err := Accept(w, r)
		if err != nil {
			// 握手拒绝（负向用例）：库已写 HTTP 响应，无 *Conn 可交付
			return
		}
		fn(c)
	}))
	t.Cleanup(ts.Close)
	return ts
}

// dialWS 以被测适配层自身拨号（同库客户端）；自动登记连接清理：
// Cleanup LIFO 保证先关客户端（完成关闭握手、服务端 drain Read 退出）再 ts.Close。
func dialWS(t *testing.T, ts *httptest.Server, header http.Header) *Conn {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), testTimeout)
	defer cancel()
	c, err := Dial(ctx, ts.URL, &DialOptions{HTTPHeader: header})
	if err != nil {
		t.Fatalf("Dial: %v", err)
	}
	t.Cleanup(func() { _ = c.Close(context.Background()) })
	return c
}

// ctx5 返回带 testTimeout 的 context。
func ctx5(t *testing.T) context.Context {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), testTimeout)
	t.Cleanup(cancel)
	return ctx
}

func TestTextRoundtrip(t *testing.T) {
	ts := serveWS(t, func(c *Conn) {
		ctx, cancel := context.WithTimeout(context.Background(), testTimeout)
		defer cancel()
		kind, p, err := c.ReadMessage(ctx)
		if err != nil {
			t.Errorf("server ReadMessage: %v", err)
			return
		}
		if kind != MessageText {
			t.Errorf("server kind = %v, want MessageText", kind)
			return
		}
		if err := c.WriteText(ctx, p); err != nil {
			t.Errorf("server WriteText: %v", err)
			return
		}
		// 继续读直到连接关闭：库要求连接必须被读，否则 close 等控制帧不会被处理，
		// 客户端收尾的关闭握手会悬挂至库内 5s 超时
		for {
			if _, _, err := c.ReadMessage(ctx); err != nil {
				return
			}
		}
	})
	c := dialWS(t, ts, nil)

	want := []byte("hello 适配")
	if err := c.WriteText(ctx5(t), want); err != nil {
		t.Fatalf("client WriteText: %v", err)
	}
	gotKind, got, err := c.ReadMessage(ctx5(t))
	if err != nil {
		t.Fatalf("client ReadMessage: %v", err)
	}
	if gotKind != MessageText {
		t.Fatalf("client kind = %v, want MessageText", gotKind)
	}
	if !bytes.Equal(got, want) {
		t.Fatalf("payload = %q, want %q", got, want)
	}
}

func TestBinaryKindMapping(t *testing.T) {
	ts := serveWS(t, func(c *Conn) {
		ctx, cancel := context.WithTimeout(context.Background(), testTimeout)
		defer cancel()
		kind, p, err := c.ReadMessage(ctx)
		if err != nil {
			t.Errorf("server ReadMessage: %v", err)
			return
		}
		if kind != MessageBinary {
			t.Errorf("server kind = %v, want MessageBinary", kind)
			return
		}
		// 白盒直用库写：适配层仅暴露 WriteText（§6），二进制回显走库 MessageType
		if err := c.conn.Write(ctx, websocket.MessageBinary, p); err != nil {
			t.Errorf("server echo binary: %v", err)
			return
		}
		// 同 TestTextRoundtrip：保持读直到连接关闭
		for {
			if _, _, err := c.ReadMessage(ctx); err != nil {
				return
			}
		}
	})
	c := dialWS(t, ts, nil)

	// 映射只发生在读侧：客户端以库直发二进制，验证 ReadMessage 上浮 MessageBinary
	want := []byte{0x00, 0x01, 0xfe, 0xff}
	if err := c.conn.Write(ctx5(t), websocket.MessageBinary, want); err != nil {
		t.Fatalf("client lib Write binary: %v", err)
	}
	gotKind, got, err := c.ReadMessage(ctx5(t))
	if err != nil {
		t.Fatalf("client ReadMessage: %v", err)
	}
	if gotKind != MessageBinary {
		t.Fatalf("client kind = %v, want MessageBinary", gotKind)
	}
	if !bytes.Equal(got, want) {
		t.Fatalf("payload = %v, want %v", got, want)
	}
}

func TestPingPong(t *testing.T) {
	pingErr := make(chan error, 1)
	ts := serveWS(t, func(c *Conn) {
		ctx, cancel := context.WithTimeout(context.Background(), testTimeout)
		defer cancel()
		// 库实证（v1.8.15 conn.go Ping doc）：Ping 发 ping 后阻塞等 pong，但自身不读连接——
		// pong 帧的解析必须由并发 Read 完成；对端（客户端）的 pong 回应同样由其 Read
		// 循环自动完成，不经 ReadMessage 上浮。故 WritePing 与本端 Read 循环并发。
		go func() { pingErr <- c.WritePing(ctx) }()
		for {
			if _, _, err := c.ReadMessage(ctx); err != nil {
				return
			}
		}
	})
	c := dialWS(t, ts, nil)

	// 先让客户端进入 Read（pong 的前提），再等服务端 WritePing 返回；
	// WritePing 在 pong 解析完成前不会返回，故此处无竞态、零 sleep。
	readDone := make(chan struct{})
	go func() {
		defer close(readDone)
		_, _, _ = c.ReadMessage(ctx5(t)) // 无数据消息可读，仅在控制帧处理期间阻塞
	}()
	if err := <-pingErr; err != nil {
		t.Fatalf("server WritePing: %v", err)
	}
	// 显式收尾：两侧均有读者，关闭握手即时完成，两侧读循环各自报错退出
	_ = c.Close(ctx5(t))
	<-readDone
}

func TestCloseRoundtripServerToClient(t *testing.T) {
	closeErr := make(chan error, 1)
	ts := serveWS(t, func(c *Conn) {
		ctx, cancel := context.WithTimeout(context.Background(), testTimeout)
		defer cancel()
		// 库实证（close.go Close）：发 close 帧并等待对端 close 回应（对端 Read 循环内自动回应）
		closeErr <- c.WriteClose(ctx, CloseAuthFailed, "auth failed")
	})
	c := dialWS(t, ts, nil)

	_, _, err := c.ReadMessage(ctx5(t))
	if err == nil {
		t.Fatal("client ReadMessage after server WriteClose: want error, got nil")
	}
	if got := websocket.CloseStatus(err); got != CloseAuthFailed {
		t.Fatalf("client close status = %d, want %d", got, CloseAuthFailed)
	}
	// 收到 close 帧后连接已关：再读必返回 error（库语义，钉死）
	if _, _, err := c.ReadMessage(ctx5(t)); err == nil {
		t.Fatal("read after close: want error, got nil")
	}
	if err := <-closeErr; err != nil {
		t.Fatalf("server WriteClose: %v", err)
	}
}

func TestCloseRoundtripClientToServer(t *testing.T) {
	readErr := make(chan error, 1)
	ts := serveWS(t, func(c *Conn) {
		ctx, cancel := context.WithTimeout(context.Background(), testTimeout)
		defer cancel()
		_, _, err := c.ReadMessage(ctx)
		readErr <- err
	})
	c := dialWS(t, ts, nil)

	if err := c.WriteClose(ctx5(t), CloseAuthFailed, "client bye"); err != nil {
		t.Fatalf("client WriteClose: %v", err)
	}
	err := <-readErr
	if err == nil {
		t.Fatal("server ReadMessage after client WriteClose: want error, got nil")
	}
	if got := websocket.CloseStatus(err); got != CloseAuthFailed {
		t.Fatalf("server close status = %d, want %d", got, CloseAuthFailed)
	}
}

func TestReadLimitClosesWith1009(t *testing.T) {
	readErr := make(chan error, 1)
	ts := serveWS(t, func(c *Conn) {
		c.SetReadLimit(MaxMessageBytes)
		ctx, cancel := context.WithTimeout(context.Background(), testTimeout)
		defer cancel()
		_, _, err := c.ReadMessage(ctx)
		readErr <- err
	})
	c := dialWS(t, ts, nil)

	// 库实证（read.go SetReadLimit/limitReader + errors.go）：超限时读端返回包装
	// ErrMessageTooBig 的错误，且库**自身**以 StatusMessageTooBig(1009) 关闭连接，
	// 无需应用层显式 WriteClose。
	big := make([]byte, MaxMessageBytes+1)
	if err := c.WriteText(ctx5(t), big); err != nil {
		t.Fatalf("client WriteText big: %v", err)
	}
	err := <-readErr
	if !errors.Is(err, websocket.ErrMessageTooBig) {
		t.Fatalf("server ReadMessage err = %v, want wraps websocket.ErrMessageTooBig", err)
	}
	_, _, err = c.ReadMessage(ctx5(t))
	if got := websocket.CloseStatus(err); got != websocket.StatusMessageTooBig {
		t.Fatalf("client close status = %d, want %d (1009)", got, websocket.StatusMessageTooBig)
	}
}

func TestSetReadDeadline(t *testing.T) {
	readErr := make(chan error, 1)
	ts := serveWS(t, func(c *Conn) {
		// SetReadDeadline 是库读超时（context deadline）的兜底薄封装（§6）：
		// 到期未读到消息 → ReadMessage 返回包装 context.DeadlineExceeded 的错误。
		if err := c.SetReadDeadline(time.Now().Add(100 * time.Millisecond)); err != nil {
			readErr <- err
			return
		}
		ctx, cancel := context.WithTimeout(context.Background(), testTimeout)
		defer cancel()
		_, _, err := c.ReadMessage(ctx)
		readErr <- err
	})
	// 客户端不发送任何消息（deadline 在服务端到期触发）；连接由 dialWS 的 Cleanup 关闭
	_ = dialWS(t, ts, nil)

	err := <-readErr
	if !errors.Is(err, context.DeadlineExceeded) {
		t.Fatalf("ReadMessage err = %v, want context.DeadlineExceeded", err)
	}
}

func TestHandshakeRejectsNonGET(t *testing.T) {
	ts := serveWS(t, func(c *Conn) { _ = c }) // 不应到达：握手必被拒

	req, err := http.NewRequestWithContext(ctx5(t), http.MethodPost, ts.URL, nil)
	if err != nil {
		t.Fatalf("NewRequest: %v", err)
	}
	// 补齐除方法外的全部握手头，隔离「非 GET」单一变量
	req.Header.Set("Connection", "Upgrade")
	req.Header.Set("Upgrade", "websocket")
	req.Header.Set("Sec-WebSocket-Version", "13")
	req.Header.Set("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")

	resp, err := ts.Client().Do(req)
	if err != nil {
		t.Fatalf("Do: %v", err)
	}
	defer func() { _ = resp.Body.Close() }()
	// 核心断言：绝不含 101
	if resp.StatusCode == http.StatusSwitchingProtocols {
		t.Fatal("non-GET handshake switched protocols (101)")
	}
	// 库实证（accept.go verifyClientRequest）：非 GET → 405 Method Not Allowed
	if resp.StatusCode != http.StatusMethodNotAllowed {
		t.Fatalf("status = %d, want 405", resp.StatusCode)
	}
}

func TestHandshakeRejectsOldVersion(t *testing.T) {
	ts := serveWS(t, func(c *Conn) { _ = c }) // 不应到达：握手必被拒

	req, err := http.NewRequestWithContext(ctx5(t), http.MethodGet, ts.URL, nil)
	if err != nil {
		t.Fatalf("NewRequest: %v", err)
	}
	req.Header.Set("Connection", "Upgrade")
	req.Header.Set("Upgrade", "websocket")
	req.Header.Set("Sec-WebSocket-Version", "8")
	req.Header.Set("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")

	resp, err := ts.Client().Do(req)
	if err != nil {
		t.Fatalf("Do: %v", err)
	}
	defer func() { _ = resp.Body.Close() }()
	if resp.StatusCode == http.StatusSwitchingProtocols {
		t.Fatal("old-version handshake switched protocols (101)")
	}
	// 库实证（accept.go:205-207）：版本 ≠ 13 → 400 Bad Request + 响应头
	// Sec-WebSocket-Version: 13。brief 预估「426」为笔误级偏差：426 实际用于
	// HTTP<1.1 / 缺 Upgrade / 缺 Connection 头（accept.go:186/192/198）——以实测为准。
	if resp.StatusCode != http.StatusBadRequest {
		t.Fatalf("status = %d, want 400", resp.StatusCode)
	}
	if got := resp.Header.Get("Sec-WebSocket-Version"); got != "13" {
		t.Fatalf("Sec-WebSocket-Version header = %q, want 13", got)
	}
}

func TestAcceptSkipsOriginCheck(t *testing.T) {
	// R-Q11：不做 Origin 校验。库默认拒绝跨源 Origin（403，accept.go authenticateOrigin），
	// Accept 封装以 InsecureSkipVerify 显式关闭；此用例钉死「跨源 Origin 也能握手成功」。
	ts := serveWS(t, func(c *Conn) {
		ctx, cancel := context.WithTimeout(context.Background(), testTimeout)
		defer cancel()
		// 保持读直到连接关闭（同 TestTextRoundtrip，保证客户端收尾的关闭握手即时完成）
		for {
			if _, _, err := c.ReadMessage(ctx); err != nil {
				return
			}
		}
	})
	header := http.Header{}
	header.Set("Origin", "https://evil.example.com")
	c := dialWS(t, ts, header)

	// 握手成功 + 数据消息可写即为断言本体；随后显式关闭完成关闭握手
	if err := c.WriteText(ctx5(t), []byte("hi")); err != nil {
		t.Fatalf("WriteText with cross-origin Origin: %v", err)
	}
	_ = c.Close(ctx5(t))
}
