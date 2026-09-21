// Package keys 提供密钥体系纯函数基元：Crockford Base32 编解码与 Argon2id 口令哈希。
// 常量块为密钥域参数的单一出处（plan「常量」表），后续 Service/HTTP 层直接消费。
package keys

import (
	"errors"
	"strings"
	"time"
)

const (
	crockfordAlphabet = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"
	FixedKeyChars     = 26
	TempKeyChars      = 8
	Argon2Memory      = 64 * 1024 * 1024 // 字节数（64 MiB）；argon2.IDKey 形参单位是 KiB，调用处 /1024 恰一次
	Argon2Time        = 3
	Argon2Threads     = 4
	TempKeyTTLDefault = 600 * time.Second
	TempKeyTTLMin     = 60 * time.Second
	TempKeyTTLMax     = 3600 * time.Second
	GracePeriod       = 120 * time.Second
	FixedKeyMaxSlots  = 5
)

// 编解码错误哨兵：调用方与测试用 errors.Is 区分拒绝原因。
var (
	// ErrInvalidEncoding 表示输入为空或含非 Crockford 字符（含 U、小写、连字符与别名残留）。
	ErrInvalidEncoding = errors.New("keys: invalid crockford encoding")
	// ErrNonCanonical 表示尾部填充位非零（严格解码拒绝非规范码，plan「常量」表 base32 规则行）。
	ErrNonCanonical = errors.New("keys: non-canonical trailing bits")
	// ErrOverflow 表示 Encode 输入熵超过 chars*5 位。
	ErrOverflow = errors.New("keys: input exceeds chars*5 bits")
)

// EncodeCrockford 将 b 按 MSB-first 编码为 chars 个 Crockford 字符，
// 有效位不足 chars*5 位时低位补零；len(b)*8 > chars*5 时报 ErrOverflow。
func EncodeCrockford(b []byte, chars int) (string, error) {
	if chars <= 0 {
		return "", errors.New("keys: chars must be positive")
	}
	totalBits := chars * 5
	if len(b)*8 > totalBits {
		return "", ErrOverflow
	}
	// 字段按大端位序容纳 totalBits 位：copy 使 b 的位对齐字段高位，尾部自然为零填充
	field := make([]byte, (totalBits+7)/8)
	copy(field, b)
	out := make([]byte, chars)
	for i := 0; i < chars; i++ {
		bitOff := i * 5
		// 5 位组可能跨字节：以 16 位窗口一次取出
		window := uint16(field[bitOff/8]) << 8
		if bitOff/8+1 < len(field) {
			window |= uint16(field[bitOff/8+1])
		}
		out[i] = crockfordAlphabet[(window>>(11-bitOff%8))&0x1F]
	}
	return string(out), nil
}

// DecodeCrockford 严格解码：归并 I,L→1、O→0；U 与其余非法字符报 ErrInvalidEncoding；
// 尾部填充位（len(s)*5 % 8 位）非零报 ErrNonCanonical；返回全部完整字节。
func DecodeCrockford(s string) ([]byte, error) {
	if len(s) == 0 {
		return nil, ErrInvalidEncoding
	}
	totalBits := len(s) * 5
	field := make([]byte, (totalBits+7)/8)
	for i := 0; i < len(s); i++ {
		c := s[i]
		switch c {
		case 'I', 'L':
			c = '1'
		case 'O':
			c = '0'
		case 'U':
			// U 不在字母表且 Crockford 严格解码不作归并（plan Review Focus 1）
			return nil, ErrInvalidEncoding
		}
		idx := strings.IndexByte(crockfordAlphabet, c)
		if idx < 0 {
			return nil, ErrInvalidEncoding
		}
		// 5 位组按大端位序写入，可能跨字节：高位落当前字节，溢出位落下一字节高位
		if shift := (i * 5) % 8; shift <= 3 {
			field[i*5/8] |= byte(idx << (3 - shift))
		} else {
			field[i*5/8] |= byte(idx >> (shift - 3))
			field[i*5/8+1] |= byte(idx << (11 - shift))
		}
	}
	// 严格规范校验：码流尾部不足一字节的填充位必须为零。
	// 大端位序下末字节恰为码流末尾：最高 pad 位即填充位，右移 (8-pad) 取出后非零即非规范
	if pad := totalBits % 8; pad > 0 && field[len(field)-1]>>(8-pad) != 0 {
		return nil, ErrNonCanonical
	}
	return field[:totalBits/8], nil
}

// Canonicalize 规范化密钥展示串：去连字符、大写，先做成员校验再经 Decode 校验
// （覆盖空串与填充位规范性），返回裸大写串。含别名 I/L/O 的输入直接报错——
// Decode 会静默归并，放行将产生两条不同"规范串"对应同一密钥的混淆。
func Canonicalize(s string) (string, error) {
	// ASCII 逐字节大写：strings.ToUpper 的 Unicode 特例（ß→SS、ﬁ→FI）会膨胀字符数，
	// 把垃圾输入映射成他人可验证的合法密钥；密钥域只有 ASCII，逐字节处理即安全
	clean := make([]byte, 0, len(s))
	for i := 0; i < len(s); i++ {
		c := s[i]
		if c == '-' {
			continue
		}
		if c >= 'a' && c <= 'z' {
			c -= 'a' - 'A'
		}
		clean = append(clean, c)
	}
	for i := 0; i < len(clean); i++ {
		if strings.IndexByte(crockfordAlphabet, clean[i]) < 0 {
			return "", ErrInvalidEncoding
		}
	}
	if _, err := DecodeCrockford(string(clean)); err != nil {
		return "", err
	}
	return string(clean), nil
}
