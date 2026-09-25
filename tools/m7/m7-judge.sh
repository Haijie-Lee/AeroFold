#!/bin/bash
# m7-judge.sh — U-M2-07 T0 判分器（plan T0 步骤 3）：raw/ 四形态输入 → 逐轮一行
# 判定。判据由调用方逐字参数化（R1-B5——T2 各轮判据见 matrix-design.md §判据表，
# 冲突时以 plan T2 步骤内联为准）；缺件标 MISSING 留痕不判分。
#
# matrix-总表.md 七列表头定义（R3-PM3；T5 平移入 u07-matrix.md 五段③）：
#   | ROUND | exit(h/g) | promoted | fallback | bytes | close_code | 备注 |
#   ROUND      轮次标签（= raw/ 文件名前缀）
#   exit(h/g)  单进程轮=唯一进程 exit；pair 轮=host/guest 双 exit 以 / 分隔
#   promoted   末行 JSON "promoted" 值（单进程轮显示留空——R3-PM2 模板）
#   fallback   末行 JSON "fallback" 值（单进程轮显示留空）
#   bytes      末行 JSON "bytes" 值（pair 轮 host/guest 以 / 分隔；单进程轮留空）
#   close_code "closed code=N" 行提取值（单进程轮模板留空；quicprobe 无此行=空）
#   备注       MISSING/FAIL 明细与红轮分诊归因（R1-B8 落点）
#
# 输入四形态（raw/ 下，R1-P3-5/R2-A3/R3-A2）：
#   单进程轮  <label>.out（wsprobe 五行 NAME=value 或 quicprobe selftest 末行 JSON）
#   pair 轮   <label>.host.out + <label>.guest.out（quicprobe pair 双进程）
#   经中继轮  加 <label>.conns.log（conn 日志摘录；给 --expect-conns 即必查）
#   观测快照  <label>.metrics.json（m7-snapshot.sh after 的 delta 对象；给
#             --expect-metrics 即必查）
#   exit 实测值通道：--hexit/--gexit 显式回传，或 sidecar <label>.exit
#   （单进程轮=裸数字一行；pair 轮=h=N g=N 两行或同行）
#
# 用法:
#   bash tools/m7/m7-judge.sh --label <label> [--kind single|pair] [--raw-dir <dir>]
#        [--hexit <n>] [--gexit <n>]
#        [--expect-exit <n>]              # 单进程轮=该进程；pair 轮=双端同判
#        [--expect-promoted true|false]   # pair 轮=双端同判（单进程轮亦可判 selftest）
#        [--expect-fallback true|false]
#        [--expect-min-bytes <n>]         # bytes ≥ n（pair 轮=双端同判）
#        [--expect-bytes-equal]           # pair 轮 host bytes == guest bytes
#        [--expect-close-code <n>]
#        [--expect-conns <n>]             # conns.log 行数 ≥ n（经中继轮必给）
#        [--expect-metrics <spec>]        # 全指标名判据，逗号分隔，如:
#            relay_sessions_created_total>=1,relay_leg_bytes_total>0,relay_breaker_open=0
#        [--expect-last-json]             # 单进程轮末行为 JSON 对象（R1-B7 selftest 判据）
# 输出恰一行（可 tee -a 进 matrix-总表.md）：
#   ROUND <label> | exit=<h/g> | promoted=<h/g> fallback=<h/g> bytes=<h/g> | close_code=<cc> | <备注> | VERDICT=PASS|FAIL|MISSING
# 退出码：PASS=0 / FAIL=1 / MISSING=2（tee 不受影响，红轮在管道可见）
# 禁嵌 token/key：本脚本只读 raw 文件与参数，无任何凭据面。
set -u
RAW_DIR=".caliber/exec/2026-09-25-u-m2-07-acceptance-matrix/raw"
LABEL=""; KIND=""
HEXIT=""; GEXIT=""
EXPECT_EXIT=""; EXPECT_PROM=""; EXPECT_FALL=""
EXPECT_MIN_BYTES=""; EXPECT_BYTES_EQUAL=0; EXPECT_CLOSE=""
EXPECT_CONNS=""; EXPECT_METRICS=""; EXPECT_LAST_JSON=0

while [ $# -gt 0 ]; do
  case "$1" in
    --label) LABEL="$2"; shift 2 ;;
    --kind) KIND="$2"; shift 2 ;;
    --raw-dir) RAW_DIR="$2"; shift 2 ;;
    --hexit) HEXIT="$2"; shift 2 ;;
    --gexit) GEXIT="$2"; shift 2 ;;
    --expect-exit) EXPECT_EXIT="$2"; shift 2 ;;
    --expect-promoted) EXPECT_PROM="$2"; shift 2 ;;
    --expect-fallback) EXPECT_FALL="$2"; shift 2 ;;
    --expect-min-bytes) EXPECT_MIN_BYTES="$2"; shift 2 ;;
    --expect-bytes-equal) EXPECT_BYTES_EQUAL=1; shift ;;
    --expect-close-code) EXPECT_CLOSE="$2"; shift 2 ;;
    --expect-conns) EXPECT_CONNS="$2"; shift 2 ;;
    --expect-metrics) EXPECT_METRICS="$2"; shift 2 ;;
    --expect-last-json) EXPECT_LAST_JSON=1; shift ;;
    *) echo "m7-judge: unknown arg: $1" >&2; exit 2 ;;
  esac
done
[ -n "$LABEL" ] || { echo "m7-judge: --label required" >&2; exit 2; }

HOST_OUT="$RAW_DIR/$LABEL.host.out"
GUEST_OUT="$RAW_DIR/$LABEL.guest.out"
SINGLE_OUT="$RAW_DIR/$LABEL.out"
CONNS="$RAW_DIR/$LABEL.conns.log"
METRICS_JSON="$RAW_DIR/$LABEL.metrics.json"
EXIT_FILE="$RAW_DIR/$LABEL.exit"

missing=""; fails=""
note_missing() { missing="${missing}MISSING($1) "; }
note_fail() { fails="${fails}FAIL($1) "; }

# sidecar exit 读取：CLI --hexit/--gexit 优先，否则 <label>.exit（裸数字=h；h=N g=N=pair）
if [ -z "$HEXIT" ] && [ -f "$EXIT_FILE" ]; then
  sh=$(grep -o 'h=-\?[0-9]*' "$EXIT_FILE" 2>/dev/null | head -1 | cut -d= -f2)
  sg=$(grep -o 'g=-\?[0-9]*' "$EXIT_FILE" 2>/dev/null | head -1 | cut -d= -f2)
  if [ -n "$sh" ]; then HEXIT="$sh"; [ -n "$GEXIT" ] || GEXIT="${sg:-?}"
  else HEXIT="$(tr -d '[:space:]' < "$EXIT_FILE")"; fi
fi
[ -n "$HEXIT" ] || HEXIT="?"
if [ -z "$GEXIT" ] && [ "$KIND" = "pair" ]; then GEXIT="?"; fi

if [ -z "$KIND" ]; then
  if [ -f "$HOST_OUT" ]; then KIND=pair; else KIND=single; fi
fi

# jval <file> <key> → 末次出现的 JSON 标量（quicprobe 末行即汇总 JSON，tail 取末次）
jval() { grep -ao "\"$2\":\(true\|false\|[0-9][0-9]*\)" "$1" 2>/dev/null | tail -1 | cut -d: -f2; }
# close_code_of <file> → wsprobe "closed code=N" 行末次提取（quicprobe 无此行=空）
close_code_of() { grep -ao 'closed code=-\?[0-9]*' "$1" 2>/dev/null | tail -1 | cut -d= -f2; }

# 文件在场检查（R3-A10 四形态断言的判分侧）
if [ "$KIND" = "pair" ]; then
  [ -f "$HOST_OUT" ] || note_missing "<$LABEL.host.out>"
  [ -f "$GUEST_OUT" ] || note_missing "<$LABEL.guest.out>"
else
  [ -f "$SINGLE_OUT" ] || note_missing "<$LABEL.out>"
fi
if [ ! -f "$EXIT_FILE" ] && [ "$HEXIT" = "?" ]; then note_missing "<$LABEL.exit>"; fi
if [ -n "$EXPECT_CONNS" ] && [ ! -f "$CONNS" ]; then note_missing "<$LABEL.conns.log>"; fi
if [ -n "$EXPECT_METRICS" ] && [ ! -f "$METRICS_JSON" ]; then note_missing "<$LABEL.metrics.json>"; fi

# 实际值提取（单进程轮照 R3-PM2 显示留空，但提取值仍供判据消费）
if [ "$KIND" = "pair" ] && [ -f "$HOST_OUT" ] && [ -f "$GUEST_OUT" ]; then
  prom_h=$(jval "$HOST_OUT" promoted);    prom_g=$(jval "$GUEST_OUT" promoted)
  fall_h=$(jval "$HOST_OUT" fallback);    fall_g=$(jval "$GUEST_OUT" fallback)
  byte_h=$(jval "$HOST_OUT" bytes);       byte_g=$(jval "$GUEST_OUT" bytes)
  cc_h=$(close_code_of "$HOST_OUT");      cc_g=$(close_code_of "$GUEST_OUT")
  DISP_PROM="${prom_h:-?}/${prom_g:-?}";  DISP_FALL="${fall_h:-?}/${fall_g:-?}"
  DISP_BYTE="${byte_h:-?}/${byte_g:-?}";  DISP_CC="${cc_h:-}/${cc_g:-}"
  DISP_EXIT="$HEXIT/$GEXIT"
  JM="$HOST_OUT"
else
  prom_h=$(jval "$SINGLE_OUT" promoted);  fall_h=$(jval "$SINGLE_OUT" fallback)
  byte_h=$(jval "$SINGLE_OUT" bytes);     cc_h=$(close_code_of "$SINGLE_OUT")
  DISP_PROM=""; DISP_FALL=""; DISP_BYTE=""; DISP_CC=""; DISP_EXIT="$HEXIT"
  JM="$SINGLE_OUT"
fi

# —— 判据消费（全部参数化；未给的判据跳过）——
if [ -n "$EXPECT_EXIT" ]; then
  if [ "$KIND" = "pair" ]; then
    [ "$HEXIT" = "$EXPECT_EXIT" ] && [ "$GEXIT" = "$EXPECT_EXIT" ] \
      || note_fail "exit($HEXIT/$GEXIT!=$EXPECT_EXIT)"
  else
    [ "$HEXIT" = "$EXPECT_EXIT" ] || note_fail "exit($HEXIT!=$EXPECT_EXIT)"
  fi
fi
if [ -n "$EXPECT_PROM" ]; then
  if [ "$KIND" = "pair" ]; then
    [ "$prom_h" = "$EXPECT_PROM" ] && [ "$prom_g" = "$EXPECT_PROM" ] \
      || note_fail "promoted(${prom_h:-?}/${prom_g:-?}!=$EXPECT_PROM)"
  else
    [ "$prom_h" = "$EXPECT_PROM" ] || note_fail "promoted(${prom_h:-?}!=$EXPECT_PROM)"
  fi
fi
if [ -n "$EXPECT_FALL" ]; then
  if [ "$KIND" = "pair" ]; then
    [ "$fall_h" = "$EXPECT_FALL" ] && [ "$fall_g" = "$EXPECT_FALL" ] \
      || note_fail "fallback(${fall_h:-?}/${fall_g:-?}!=$EXPECT_FALL)"
  else
    [ "$fall_h" = "$EXPECT_FALL" ] || note_fail "fallback(${fall_h:-?}!=$EXPECT_FALL)"
  fi
fi
if [ -n "$EXPECT_MIN_BYTES" ]; then
  ok=$(awk -v n="$EXPECT_MIN_BYTES" -v a="${byte_h:-x}" -v b="${byte_g:-x}" \
    'BEGIN { r=(a!~/^[0-9]+$/||b!~/^[0-9]+$/)?0:(a>=n&&b>=n); print r }')
  [ "$ok" = 1 ] || note_fail "min-bytes(${byte_h:-?}/${byte_g:-?}!=$EXPECT_MIN_BYTES)"
fi
if [ "$EXPECT_BYTES_EQUAL" = 1 ]; then
  [ -n "${byte_h:-}" ] && [ "$byte_h" = "$byte_g" ] \
    || note_fail "bytes-not-equal(${byte_h:-?}/${byte_g:-?})"
fi
if [ -n "$EXPECT_CLOSE" ]; then
  if [ "$KIND" = "pair" ]; then
    [ "$cc_h" = "$EXPECT_CLOSE" ] || note_fail "close_code(${cc_h:-none}!=$EXPECT_CLOSE)"
  else
    [ "$cc_h" = "$EXPECT_CLOSE" ] || note_fail "close_code(${cc_h:-none}!=$EXPECT_CLOSE)"
  fi
fi
if [ -n "$EXPECT_CONNS" ]; then
  lines=$(grep -c '' "$CONNS" 2>/dev/null || echo 0)
  [ "${lines:-0}" -ge "$EXPECT_CONNS" ] 2>/dev/null \
    || note_fail "conns(${lines:-0}!=$EXPECT_CONNS)"
fi
if [ -n "$EXPECT_METRICS" ]; then
  if grep -q '"error"' "$METRICS_JSON" 2>/dev/null; then
    note_fail "metrics:error-shape"
  else
    IFS=',' read -ra TOKS <<< "$EXPECT_METRICS"
    for t in "${TOKS[@]}"; do
      # 运算符判序：>=/<= 必须先于 >/<=/=/单字符判（防 "a>=1" 被纯 ">" 吞掉切错）
      case "$t" in
        *">="*) name="${t%%>=*}"; want="${t##*>=}"; op=">=" ;;
        *"<="*) name="${t%%<=*}"; want="${t##*<=}"; op="<=" ;;
        *">"*)  name="${t%%>*}";  want="${t##*>}";  op=">"  ;;
        *"<"*)  name="${t%%<*}";  want="${t##*<}";  op="<"  ;;
        *"="*)  name="${t%%=*}";  want="${t##*=}";  op="="  ;;
        *) note_fail "metrics:bad-spec($t)"; continue ;;
      esac
      # metrics.json 为本脚本族自产扁平 delta 对象，全名精确键取值（末值取 head-1）
      v=$(grep -ao "\"$name\":-\?[0-9.]*" "$METRICS_JSON" 2>/dev/null | head -1 | cut -d: -f2-)
      if [ -z "$v" ]; then note_fail "metrics:$name:absent"; continue; fi
      awk -v a="$v" -v b="$want" -v o="$op" \
        'BEGIN { r=(o==">=")?(a>=b):(o==">")?(a>b):(o=="<=")?(a<=b):(o=="<")?(a<b):(a==b); exit !r }' \
        || note_fail "metrics:$name($v!$op$want)"
    done
  fi
fi
if [ "$EXPECT_LAST_JSON" = 1 ] && [ "$KIND" = "single" ] && [ -f "$JM" ]; then
  last=$(tail -n 1 "$JM" 2>/dev/null | tr -d '[:space:]')
  case "$last" in
    \{*\}) : ;;
    *) note_fail "last-json:absent" ;;
  esac
fi

# —— 汇总一行（七列映射：ROUND/exit/promoted/fallback/bytes/close_code/备注）——
remark="${missing}${fails}"
[ -n "$remark" ] || remark="-"
if [ -n "$missing" ]; then
  VERDICT=MISSING
elif [ -n "$fails" ]; then
  VERDICT=FAIL
else
  VERDICT=PASS
fi
echo "ROUND $LABEL | exit=$DISP_EXIT | promoted=$DISP_PROM fallback=$DISP_FALL bytes=$DISP_BYTE | close_code=$DISP_CC | $remark | VERDICT=$VERDICT"

if [ "$VERDICT" = "PASS" ]; then exit 0; fi
if [ "$VERDICT" = "FAIL" ]; then exit 1; fi
exit 2
