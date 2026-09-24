package relayticket

import (
	"errors"
	"strings"
	"testing"
	"time"

	"github.com/golang-jwt/jwt/v5"
)

// testKey/otherKey/testSID 均为测试域哑值（G4 约束的是真实 key/票据不入
// git/docs/日志；测试哑值不在此约束面）。
var (
	testKey  = []byte("relayticket-test-key-0123456789abcdef")
	otherKey = []byte("relayticket-other-key-fedcba9876543210")
	testSID  = "0123456789abcdef0123456789abcdef"
)

// baseClaims 返回全字段合法的哑 claims（host 起底，用例按需改单字段）。
func baseClaims(now time.Time) Claims {
	return Claims{
		V:         Version,
		SID:       testSID,
		Role:      RoleHost,
		FP:        "deadbeefcafebabe",
		MaxAttach: 16,
		RegisteredClaims: jwt.RegisteredClaims{
			IssuedAt:  jwt.NewNumericDate(now),
			ExpiresAt: jwt.NewNumericDate(now.Add(time.Hour)),
			ID:        "jti-dummy-0",
		},
	}
}

// signed 直连 jwt 库按指定算法铸票——Mint 钉死 HS256，构造「错 alg」用例必须绕开它。
func signed(t *testing.T, m jwt.SigningMethod, key any, c Claims) string {
	t.Helper()
	tok, err := jwt.NewWithClaims(m, c).SignedString(key)
	if err != nil {
		t.Fatalf("mint %s token: %v", m.Alg(), err)
	}
	return tok
}

// assertClaimsEqual 逐字段比对；时间只比 Unix 秒——NumericDate 过 JSON 编解码只剩秒。
func assertClaimsEqual(t *testing.T, got, want Claims) {
	t.Helper()
	if got.V != want.V {
		t.Errorf("v = %d, want %d", got.V, want.V)
	}
	if got.SID != want.SID {
		t.Errorf("sid = %q, want %q", got.SID, want.SID)
	}
	if got.Role != want.Role {
		t.Errorf("role = %q, want %q", got.Role, want.Role)
	}
	if got.FP != want.FP {
		t.Errorf("fp = %q, want %q", got.FP, want.FP)
	}
	if got.MaxAttach != want.MaxAttach {
		t.Errorf("max_attach = %d, want %d", got.MaxAttach, want.MaxAttach)
	}
	if got.ID != want.ID {
		t.Errorf("jti = %q, want %q", got.ID, want.ID)
	}
	if got.IssuedAt == nil || got.IssuedAt.Unix() != want.IssuedAt.Unix() {
		t.Errorf("iat = %v, want unix %d", got.IssuedAt, want.IssuedAt.Unix())
	}
	if got.ExpiresAt == nil || got.ExpiresAt.Unix() != want.ExpiresAt.Unix() {
		t.Errorf("exp = %v, want unix %d", got.ExpiresAt, want.ExpiresAt.Unix())
	}
}

// TestVerify 表驱动覆盖 §3.2 前四步的接受/拒绝两面：want 非 nil 期望全字段
// 还原，want nil 期望被拒且错误可 errors.Is 到 wantErr。
func TestVerify(t *testing.T) {
	now := time.Now()

	host := baseClaims(now)

	guest := baseClaims(now)
	guest.Role = RoleGuest

	expired := baseClaims(now)
	// 负 ttl 等价表达：Verify 无 now 参数，过期路径只能由票自身携带过期时刻
	expired.ExpiresAt = jwt.NewNumericDate(now.Add(-time.Minute))

	shortSid := baseClaims(now)
	shortSid.SID = "0123" // 非 32 hex

	upperSid := baseClaims(now)
	upperSid.SID = strings.ToUpper(testSID) // 大写 hex——形态钉小写

	nonHexSid := baseClaims(now)
	nonHexSid.SID = "g123456789abcdef0123456789abcdef" // 32 字符但含非 hex

	badRole := baseClaims(now)
	badRole.Role = "admin"

	noExp := baseClaims(now)
	noExp.ExpiresAt = nil // 无 exp 必须拒，不得当永不过期

	tests := []struct {
		name    string
		token   string
		key     []byte
		want    *Claims // nil = 期望拒绝
		wantErr error
	}{
		{"round-trip host 全字段还原", signed(t, jwt.SigningMethodHS256, testKey, host), testKey, &host, nil},
		{"round-trip 单 guest 票 verify 通过", signed(t, jwt.SigningMethodHS256, testKey, guest), testKey, &guest, nil},
		{"过期票", signed(t, jwt.SigningMethodHS256, testKey, expired), testKey, nil, ErrExpired},
		{"malformed 非 JWT 文本", "not-a-jwt", testKey, nil, ErrInvalid},
		{"malformed 空串", "", testKey, nil, ErrInvalid},
		{"alg=none 拒绝", signed(t, jwt.SigningMethodNone, jwt.UnsafeAllowNoneSignatureType, baseClaims(now)), testKey, nil, ErrInvalid},
		{"alg=HS512 拒绝（钉 HS256）", signed(t, jwt.SigningMethodHS512, testKey, baseClaims(now)), testKey, nil, ErrInvalid},
		{"错 key 验签失败", signed(t, jwt.SigningMethodHS256, testKey, baseClaims(now)), otherKey, nil, ErrInvalid},
		{"sid 不足 32 hex", signed(t, jwt.SigningMethodHS256, testKey, shortSid), testKey, nil, ErrInvalid},
		{"sid 大写 hex 拒", signed(t, jwt.SigningMethodHS256, testKey, upperSid), testKey, nil, ErrInvalid},
		{"sid 含非 hex 字符", signed(t, jwt.SigningMethodHS256, testKey, nonHexSid), testKey, nil, ErrInvalid},
		{"role 非法值", signed(t, jwt.SigningMethodHS256, testKey, badRole), testKey, nil, ErrInvalid},
		{"缺 exp", signed(t, jwt.SigningMethodHS256, testKey, noExp), testKey, nil, ErrInvalid},
		{"Verify 空 key", signed(t, jwt.SigningMethodHS256, testKey, baseClaims(now)), nil, nil, ErrInvalid},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got, err := Verify(tt.key, tt.token)
			if tt.want == nil {
				if err == nil {
					t.Fatalf("Verify 意外通过: %+v", got)
				}
				if !errors.Is(err, tt.wantErr) {
					t.Fatalf("err = %v, want %v", err, tt.wantErr)
				}
				return
			}
			if err != nil {
				t.Fatalf("Verify: %v", err)
			}
			assertClaimsEqual(t, got, *tt.want)
		})
	}
}

// TestMintEmptyKey 空 HMAC key 会产出可伪造票，铸造侧必须即报错。
func TestMintEmptyKey(t *testing.T) {
	if _, err := Mint(nil, baseClaims(time.Now())); err == nil {
		t.Fatal("Mint 空 key 意外成功")
	}
}
