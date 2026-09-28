#!/usr/bin/env python
"""AC-03 服务端零存储验证 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9）。
source: SRS §8.3 条目 3（基础 12 条）；refs: FR-2。
阈值（逐字自 §8.3 正文，进代码常量）：快照零字节 + 重启续传
绑定物（T0 校准实名）：静态断言 范围=server/ 全树 *.go（含测试，无 vendor）、
模式=os.Create|os.CreateTemp|os.OpenFile|os.WriteFile|ioutil.WriteFile、期望命中=0
（实测 0；唯一近形 TestKeysCreateTempTTLValidation 为函数名子串非调用点）；
+ `go test ./...` 全 ok。"""
import os
import re
import sys

import _ac_common as C

WRITE_CALL_RE = re.compile(r"os\.Create|os\.CreateTemp|os\.OpenFile|os\.WriteFile|ioutil\.WriteFile")


def env_ok():
    """环境探测：单机即可。"""
    return True, ""


def impl_ok():
    """实现探测：被测产品是否存在（C-2 编译级判定）。"""
    return C.product_impl_ok()


def scan_hits():
    """静态断言：扫 server/ 全树 *.go 的落盘调用点，返回命中明细列表。"""
    hits = []
    for root, _dirs, files in os.walk(C.SERVER_DIR):
        for fn in files:
            if not fn.endswith(".go"):
                continue
            path = os.path.join(root, fn)
            with open(path, encoding="utf-8", errors="replace") as f:
                for lineno, line in enumerate(f, 1):
                    if WRITE_CALL_RE.search(line):
                        hits.append("%s:%d" % (os.path.relpath(path, C.REPO), lineno))
    return hits


def probe():
    """探针 + 断言：零存储静态断言 0 命中 + go test ./... 全绿。阈值：快照零字节"""
    hits = scan_hits()
    if hits:
        print("FAIL: server 落盘调用点 %d 处: %s" % (len(hits), ",".join(hits[:3])))
        return 1
    r = C.go(["test", "./...", "-count=1"])
    if r.returncode != 0:
        tail = (r.stdout.strip().splitlines() or [""])[-1][:80]
        print("FAIL: go test ./... 退出=%d: %s" % (r.returncode, tail))
        return 1
    print("PASS: server 全树 *.go 零落盘调用 0 命中 + go test ./... 全绿")
    return 0


def main():
    ok, why = env_ok()
    if not ok:
        print("BLOCKED-ENV: %s" % why)
        sys.exit(3)
    ok, why = impl_ok()
    if not ok:
        print("BLOCKED-IMPL: %s" % why)
        sys.exit(4)
    sys.exit(probe())


if __name__ == "__main__":
    main()
