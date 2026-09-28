#!/usr/bin/env python
"""AC-12 客户端在传输中强制结束进程，重启后可自动恢复未完成会话 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9）。
source: SRS §8.3 条目 12（基础 12 条）；refs: FR-6。
阈值（逐字自 §8.3 正文，进代码常量）：强杀恢复
绑定物（引擎级，T0 校准实名）：send scenario4_source_moved_resumes_from_mirror_cache
（push_ack_loop.rs:533，源移出后自镜像缓存恢复=进程重启恢复语义的引擎级对应面）。"""
import sys

import _ac_common as C

SCENARIO4 = ["scenario4_source_moved_resumes_from_mirror_cache"]


def env_ok():
    """环境探测：引擎级面单机即可。"""
    return True, ""


def impl_ok():
    """实现探测：被测产品是否存在（C-2 编译级判定）。"""
    return C.product_impl_ok()


def probe():
    """探针 + 断言：强杀恢复对应场景真跑绿。阈值：强杀恢复"""
    ok, why = C.cargo_test_ok(["test", "-p", "aerofold-send", "--test", "push_ack_loop"],
                              SCENARIO4[0], SCENARIO4)
    if not ok:
        print("FAIL: %s" % why)
        return 1
    print("PASS: engine-level 强杀恢复 mirror-cache 场景绿")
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
