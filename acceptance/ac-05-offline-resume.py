#!/usr/bin/env python
"""AC-05 接收端离线后续传 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9）。
source: SRS §8.3 条目 5（基础 12 条）；refs: FR-6。
阈值（逐字自 §8.3 正文，进代码常量）：3 分钟离线 + 不重传
绑定物（引擎级续传/位图子集，T0 校准实名）：recv scenario2_interop_resume_fills_only_missing
（recv_loop.rs:391）+ send scenario2_bitmap_intersection_sends_only_missing（push_ack_loop.rs:401）
+ 单测 session::tests::resume_state_bitmaps_from_store（session.rs:833）
+ store::tests::bitmap_and_contiguous_hole_form（store.rs:461）。"""
import sys

import _ac_common as C

BINDINGS = [
    (["test", "-p", "aerofold-recv", "--test", "recv_loop"],
     "scenario2_interop_resume_fills_only_missing",
     ["scenario2_interop_resume_fills_only_missing"]),
    (["test", "-p", "aerofold-send", "--test", "push_ack_loop"],
     "scenario2_bitmap_intersection_sends_only_missing",
     ["scenario2_bitmap_intersection_sends_only_missing"]),
    (["test", "-p", "aerofold-recv", "--lib"],
     "resume_state_bitmaps_from_store",
     ["session::tests::resume_state_bitmaps_from_store"]),
    (["test", "-p", "aerofold-recv", "--lib"],
     "bitmap_and_contiguous_hole_form",
     ["store::tests::bitmap_and_contiguous_hole_form"]),
]


def env_ok():
    """环境探测：引擎级面单机即可。"""
    return True, ""


def impl_ok():
    """实现探测：被测产品是否存在（C-2 编译级判定）。"""
    return C.product_impl_ok()


def probe():
    """探针 + 断言：续传/位图四绑定面真跑绿。阈值：3 分钟离线 + 不重传"""
    for args, filt, names in BINDINGS:
        ok, why = C.cargo_test_ok(args, filt, names)
        if not ok:
            print("FAIL: %s" % why)
            return 1
    print("PASS(engine-level): 续传/位图交集 4 面绿; 真网档->runbooks/e2e-three-network-matrix.md")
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
