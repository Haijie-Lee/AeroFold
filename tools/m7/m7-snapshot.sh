#!/bin/bash
# m7-snapshot.sh — U-M2-07 T0 指标快照器（plan T0 步骤 2；工具资产长期复用）
# 抓取面：m2relay 私有 registry :9094（容器 loopback 发布=宿主 127.0.0.1 可达）
#         + server :8080/metrics（同 API 口）。8 指标名清单逐字 plan T0 步骤 2。
# 运行位置=本地 Git Bash（R1-P3-4 钉死唯一形态），内部 ssh 包裹抓取——本机不
# 直连 ECS 端口（9094 未对公网发布），ECS 面判据口径见 plan §3。
# CLI: bash tools/m7/m7-snapshot.sh before|after
#   before → 抓取写本地 tmp 基线（不落仓库盘、不产 stdout；失败清残留基线 exit 1）
#   after  → stdout 恰一行 JSON：
#              成功 = 8 指标逐指标 delta 对象（V3 逐指标断言的提取源；禁标量 delta）
#              基线缺失/抓取失败 = {"delta":0,"error":"..."}（空跑=漏跑 before 同落此形）
#   T2 调用形: bash tools/m7/m7-snapshot.sh after | tee <label>.metrics.json（仅 after 单件）
# delta 数值不带前导 +：plan 示例 {"k":+1} 的 + 为增量语义示意，严格 JSON 禁
# 前导 +（下游 python json.loads 验证以本实现为准）。
# 禁嵌 token/key：只读抓取，无鉴权面（plan Global Constraints）。
set -u
MODE="${1:-}"
if [ "$MODE" != "before" ] && [ "$MODE" != "after" ]; then
  echo "usage: bash tools/m7/m7-snapshot.sh before|after" >&2
  exit 2
fi

ECS="${M7_SSH_HOST:-ecs-prod}"                    # ssh 别名（~/.ssh/config，u01 先例）
BASELINE="${TMPDIR:-/tmp}/m7-metrics-baseline.json" # 固定 tmp 路径：跨进程 before→after 唯一交接

# 前 6 个=m2relay 面(:9094)，后 2 个=server 会合面(:8080)；两面板都全文 grep，
# 指标不落在哪面即不匹配（求和为 0 计入，不报错）。
METRICS="relay_sessions_active relay_sessions_created_total relay_session_close_total relay_leg_bytes_total relay_pair_rejected_total relay_breaker_open aerofold_relay_offers_total aerofold_relay_quota_rejections_total"

err_json() { printf '{"delta":0,"error":"%s"}\n' "$1"; }

# fetch <port> → stdout=指标全文；ssh/curl 非零或空体=抓取失败（返回非零）
fetch() {
  local out
  out=$(ssh "$ECS" "curl -s 127.0.0.1:$1/metrics") || return 1
  [ -n "$out" ] || return 1
  printf '%s\n' "$out"
}

# snapshot_all <9094 全文> <8080 全文> → stdout "指标名 值"×8（METRICS 序）
# 同名全部序列求和：labeled 行（name{...} v）与裸行（name v）皆收；HELP/TYPE
# 注释行 $1=="#" 天然排除；值非数值的行跳过；缺=0。锚定 $1 精确匹配，指标名
# 互为前缀（relay_sessions_*）不误收。
snapshot_all() {
  awk -v names="$METRICS" '
    BEGIN { n = split(names, arr, " ") }
    {
      v = $NF
      if (v !~ /^[0-9.eE+-]+$/) next
      for (i = 1; i <= n; i++)
        if ($1 == arr[i] || $1 ~ "^" arr[i] "\\{") s[arr[i]] += v
    }
    END { for (i = 1; i <= n; i++) printf "%s %.6f\n", arr[i], s[arr[i]] + 0 }
  ' <<<"$1"$'\n'"$2"
}

case "$MODE" in
before)
  m9094=$(fetch 9094) || { rm -f "$BASELINE"; echo "m7-snapshot: fetch :9094 failed" >&2; exit 1; }
  m8080=$(fetch 8080) || { rm -f "$BASELINE"; echo "m7-snapshot: fetch :8080 failed" >&2; exit 1; }
  # 原子写（tmp+mv）：防 after 读到半截基线被静默按 0 计
  snapshot_all "$m9094" "$m8080" > "$BASELINE.tmp" && mv -f "$BASELINE.tmp" "$BASELINE"
  exit 0
  ;;
after)
  # 基线检查先于 ssh：空跑快速确定性落 error 形，且不触网
  if [ ! -f "$BASELINE" ]; then
    err_json "baseline missing: run 'm7-snapshot.sh before' first"
    exit 1
  fi
  m9094=$(fetch 9094) || { err_json "fetch failed :9094 via ssh"; exit 1; }
  m8080=$(fetch 8080) || { err_json "fetch failed :8080 via ssh"; exit 1; }
  now=$(snapshot_all "$m9094" "$m8080")
  # 基线(文件)与 now(串)按指标名 join 出逐指标 delta；基线缺某名按 0 计。
  # 两输入都经参数传入（进程替换+文件）——awk 挂文件参数后不读管道 stdin
  awk -v names="$METRICS" '
    FNR == NR { nowv[$1] = $2 + 0; next }
    { was[$1] = $2 + 0 }
    END {
      n = split(names, arr, " ")
      printf "{"
      for (i = 1; i <= n; i++) {
        m = arr[i]
        d = nowv[m] - was[m]
        ds = (d == int(d)) ? sprintf("%d", d) : sprintf("%.6g", d)
        printf "%s\"%s\":%s", (i > 1 ? "," : ""), m, ds
      }
      printf "}"
    }' <(printf '%s\n' "$now") "$BASELINE"
  printf '\n'
  ;;
esac
