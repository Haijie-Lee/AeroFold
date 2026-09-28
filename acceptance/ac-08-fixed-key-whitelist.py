#!/usr/bin/env python
"""AC-08 固定密钥 + 白名单 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9）。
source: SRS §8.3 条目 8（基础 12 条）；refs: FR-4。
阈值（逐字自 §8.3 正文，进代码常量）：移除白名单后必须人工确认
绑定物（go integration，T0 校准实名 4 个）：TestAllowlistCRUDAndAllows（allowlist_integration_test.go:38）、
TestAllowlistFingerprintValidation（:113）、TestAllowlistPaginationAndCursor（:151）、
TestAllowlistLastDeliveredAtFollowsSessions（sessions_integration_test.go:759）。
判绿=解析 `--- PASS` 行数>0（勘误 4：SKIP+exit 0 是假绿形态）；本机无 PG→全 SKIP→BLOCKED-ENV
（CI server-ci integration job=真跑面，测试名列表写死于 GO_TESTS 作未来真跑面）。"""
import sys

import _ac_common as C

GO_TESTS = [
    "TestAllowlistCRUDAndAllows",
    "TestAllowlistFingerprintValidation",
    "TestAllowlistPaginationAndCursor",
    "TestAllowlistLastDeliveredAtFollowsSessions",
]
RUN_FILTER = "^(%s)$" % "|".join(GO_TESTS)


def env_ok():
    """环境探测：单机即可；PG 缺失由探针按 SKIP 形态如实判 ENV（见 probe）。"""
    return True, ""


def impl_ok():
    """实现探测：被测产品是否存在（C-2 编译级判定）。"""
    return C.product_impl_ok()


def probe():
    """探针 + 断言：allowlist integration 面真跑。阈值：移除白名单后必须人工确认"""
    state, why = C.go_integration(RUN_FILTER, ["./internal/httpapi/", "./internal/session/"], GO_TESTS)
    if state == "FAIL":
        print("FAIL: %s" % why)
        return 1
    if state == "ENV":
        # 测试名全列在 GO_TESTS（亦即 -run 过滤器），摘要行只报因；>100 字符会被 run_all 截断
        print("BLOCKED-ENV: %s" % why)
        return 3
    print("PASS: allowlist integration %s" % why)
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
