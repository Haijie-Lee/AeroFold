package keys

import (
	"crypto/rand"
	"crypto/subtle"
	"encoding/base64"
	"errors"
	"fmt"
	"strconv"
	"strings"

	"golang.org/x/crypto/argon2"
)

// 哈希错误哨兵：Verify 区分「串坏/参数漂移」（报错）与「口令不符」（false, nil）。
var (
	// ErrMalformedHash 表示编码串不符合 $argon2id$v=…$m=…$salt$tag 结构或 b64 非法。
	ErrMalformedHash = errors.New("keys: malformed argon2id encoding")
	// ErrParamMismatch 表示编码串内参数与包常量不一致——按 plan 拒绝静默重算。
	ErrParamMismatch = errors.New("keys: argon2 params mismatch")
)

// argon2KeyLen 为派生 tag 字节数；不进编码串，以常量钉死并由 Verify 经 tag 长度校验。
const argon2KeyLen = 32

// Hasher 以 Argon2id 派生密钥哈希；Pepper 为服务端秘密（GC2：≥32 字节随机串）。
type Hasher struct{ Pepper []byte }

// derive 按钉死顺序 canonical+Pepper 拼接口令并派生 tag（Hash/Verify 共用，防两处漂移）。
// 信号量在此唯一接线（U-M1-03 编排 R2）：并发超限时调用方阻塞在 argon2 派生之前，
// 防止 64 MiB × 并发的内存放大；探针顺序 before(acquire 前)→after(acquire 后) 由白盒测试钉死。
func (h *Hasher) derive(canonical string, salt []byte) []byte {
	if verifyHook != nil {
		verifyHook("before")
	}
	verifySem <- struct{}{}
	defer func() { <-verifySem }()
	if verifyHook != nil {
		verifyHook("after")
	}
	return argon2.IDKey(append([]byte(canonical), h.Pepper...), salt, Argon2Time, Argon2Memory/1024, Argon2Threads, argon2KeyLen)
}

// Hash 返回逐字格式 "$argon2id$v=19$m=65536,t=3,p=4$<b64salt>$<b64tag>"
// （b64 = RawStdEncoding 无填充）；盐取 16 随机字节（Argon2 推荐值）。
func (h *Hasher) Hash(canonical string) (string, error) {
	salt := make([]byte, 16)
	if _, err := rand.Read(salt); err != nil {
		return "", fmt.Errorf("keys: read salt: %w", err)
	}
	tag := h.derive(canonical, salt)
	// 头部由常量拼出而非硬编码字面量，保证与 Verify 的解析永不漂移；
	// IDKey 形参单位 KiB，Argon2Memory（字节）只在此处 /1024 一次
	header := fmt.Sprintf("$argon2id$v=%d$m=%d,t=%d,p=%d$", argon2.Version, Argon2Memory/1024, Argon2Time, Argon2Threads)
	return header + base64.RawStdEncoding.EncodeToString(salt) + "$" + base64.RawStdEncoding.EncodeToString(tag), nil
}

// Verify 解析 encoded 并校验参数与包常量逐一相等（不一致报 ErrParamMismatch，
// 结构/b64 非法报 ErrMalformedHash，均不静默重算），随后恒时比较重算 tag；
// 口令不符返回 (false, nil)。
func (h *Hasher) Verify(encoded, canonical string) (bool, error) {
	parts := strings.Split(encoded, "$")
	if len(parts) != 6 || parts[0] != "" || parts[1] != "argon2id" {
		return false, ErrMalformedHash
	}
	if !strings.HasPrefix(parts[2], "v=") {
		return false, ErrMalformedHash
	}
	ver, err := strconv.Atoi(parts[2][2:])
	if err != nil {
		return false, ErrMalformedHash
	}
	if ver != argon2.Version {
		return false, ErrParamMismatch
	}

	// 参数段形如 "m=65536,t=3,p=4"：键名与顺序逐字固定
	segs := strings.Split(parts[3], ",")
	if len(segs) != 3 {
		return false, ErrMalformedHash
	}
	var m, t, p int
	for i, seg := range segs {
		k, val, ok := strings.Cut(seg, "=")
		if !ok {
			return false, ErrMalformedHash
		}
		n, err := strconv.Atoi(val)
		if err != nil {
			return false, ErrMalformedHash
		}
		switch {
		case i == 0 && k == "m":
			m = n
		case i == 1 && k == "t":
			t = n
		case i == 2 && k == "p":
			p = n
		default:
			return false, ErrMalformedHash
		}
	}
	// 参数与常量不一致 → 报错而非按编码串参数重算（plan Review Focus 2）
	if m != Argon2Memory/1024 || t != Argon2Time || p != Argon2Threads {
		return false, ErrParamMismatch
	}

	salt, err := base64.RawStdEncoding.DecodeString(parts[4])
	if err != nil {
		return false, ErrMalformedHash
	}
	tag, err := base64.RawStdEncoding.DecodeString(parts[5])
	if err != nil {
		return false, ErrMalformedHash
	}
	if len(tag) != argon2KeyLen {
		return false, ErrParamMismatch
	}
	return subtle.ConstantTimeCompare(h.derive(canonical, salt), tag) == 1, nil
}
