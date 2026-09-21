package obs

import (
	"bytes"
	"encoding/json"
	"log/slog"
	"strings"
	"testing"
)

// TestNewLoggerJSON 钉 NFR-5.2：日志为 JSON 行，含 level 与 msg 字段。
func TestNewLoggerJSON(t *testing.T) {
	var buf bytes.Buffer
	logger := NewLogger(&buf)

	logger.Info("probe", "k", "v")

	line := strings.TrimSpace(buf.String())
	if line == "" {
		t.Fatal("no log output")
	}
	var rec map[string]any
	if err := json.Unmarshal([]byte(line), &rec); err != nil {
		t.Fatalf("log line not valid JSON: %v\n%s", err, line)
	}
	if rec["msg"] != "probe" {
		t.Errorf("msg = %v, want probe", rec["msg"])
	}
	if rec["level"] != slog.LevelInfo.String() {
		t.Errorf("level = %v, want %q", rec["level"], slog.LevelInfo.String())
	}
	if rec["k"] != "v" {
		t.Errorf("attr k = %v, want v", rec["k"])
	}
}
