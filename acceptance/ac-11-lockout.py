#!/usr/bin/env python
"""AC-11 连续 20 次错误临时密钥尝试后，该设备被锁定 15 分钟 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9，勘误 14 反转：ratelimit 实现在场）。
source: SRS §8.3 条目 11（基础 12 条）；refs: FR-5。
阈值（逐字自 §8.3 正文，进代码常量）：20 次 / 15 分钟
绑定物（T0 校准实名）：engine-level 单测 TestBackoffFor（ratelimit_test.go:10，无 build tag）；
链路面=go integration 5 个：TestDeviceLockWithin59sWindow / TestNewFailureAfter61sNotInOldWindow /
TestDeviceDimCountsOnlyFailures / TestIPWindowCountsAllAttempts（ratelimit_integration_test.go）
+ TestDeviceLockoutChain（httpapi/ratelimit_integration_test.go:85）。
单行态=BLOCKED-ENV（AC-08 同法：本机无 PG 全 SKIP，判绿=--- PASS 行数>0，CI integration=真跑面）；
TestBackoffFor 绿作 engine-level 注记（红则如实 FAIL）。"""
import sys

import _ac_common as C

GO_TESTS = [
    "TestDeviceLockWithin59sWindow",
    "TestNewFailureAfter61sNotInOldWindow",
    "TestDeviceDimCountsOnlyFailures",
    "TestIPWindowCountsAllAttempts",
    "TestDeviceLockoutChain",
]
RUN_FILTER = "^(%s)$" % "|".join(GO_TESTS)


def env_ok():
    """环境探测：单机即可；PG 缺失由探针按 SKIP 形态如实判 ENV（见 probe）。"""
    return True, ""


def impl_ok():
    """实现探测：被测产品是否存在（C-2 编译级判定）。"""
    return C.product_impl_ok()


def probe():
    """探针 + 断言：锁定实现面真跑（单测必须绿+integration 按SKIP/PASS 判）。阈值：20 次 / 15 分钟"""
    # 实现在场锚（勘误 14 反转依据）：server/internal/ratelimit/ratelimit.go lockouts+auth_attempts
    # -v 必带：非 verbose 输出无 `--- PASS` 行可断言（同勘误 4 判绿法）
    r = C.go(["test", "-v", "-count=1", "-run", "^TestBackoffFor$", "./internal/ratelimit/"])
    if r.returncode != 0 or "--- PASS: TestBackoffFor" not in r.stdout:
        print("FAIL: TestBackoffFor 单测未绿（锁定退避实现在场面失效）")
        return 1
    state, why = C.go_integration(RUN_FILTER, ["./internal/ratelimit/", "./internal/httpapi/"], GO_TESTS)
    if state == "FAIL":
        print("FAIL: %s" % why)
        return 1
    if state == "ENV":
        print("BLOCKED-ENV: %s; TestBackoffFor 单测绿(engine-level)" % why)
        return 3
    print("PASS: lockout 链路 %s; TestBackoffFor 单测绿" % why)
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
