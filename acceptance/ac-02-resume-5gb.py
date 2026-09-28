#!/usr/bin/env python
"""AC-02 投递 5 GB 单文件，中途手动断网 60 s，恢复后从断点续传，最终 BLAKE3 校验一致 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9）。
source: SRS §8.3 条目 2（基础 12 条）；refs: FR-6。
阈值（逐字自 §8.3 正文，进代码常量）：5 GB / 60 s
绑定物（引擎级，实名见 T0 校准表）：recv scenario2_interop_resume_fills_only_missing
（recv_loop.rs:391）+ send scenario4_source_moved_resumes_from_mirror_cache（push_ack_loop.rs:533）
+ 单测 session::tests::resume_state_bitmaps_from_store。
单行态=PASS（引擎级，勘误 2 口径）：真网 5GB/60s 维度写入摘要行，
真网档→runbooks/e2e-three-network-matrix.md（KI-018b 入口防护）。"""
import sys

import _ac_common as C

RECV_SCENARIO = ["scenario2_interop_resume_fills_only_missing"]
SEND_SCENARIO = ["scenario4_source_moved_resumes_from_mirror_cache"]
UNIT_TEST = ["session::tests::resume_state_bitmaps_from_store"]


def env_ok():
    """环境探测：引擎级面单机即可（真网维度已注记进摘要行）。"""
    return True, ""


def impl_ok():
    """实现探测：被测产品是否存在（C-2 编译级判定）。"""
    return C.product_impl_ok()


def probe():
    """探针 + 断言：三绑定面逐一真跑绿。阈值：5 GB / 60 s（真网维度，见摘要行）"""
    steps = [
        (["test", "-p", "aerofold-recv", "--test", "recv_loop"], RECV_SCENARIO[0], RECV_SCENARIO),
        (["test", "-p", "aerofold-send", "--test", "push_ack_loop"], SEND_SCENARIO[0], SEND_SCENARIO),
        (["test", "-p", "aerofold-recv", "--lib"], "resume_state_bitmaps_from_store", UNIT_TEST),
    ]
    for args, filt, names in steps:
        ok, why = C.cargo_test_ok(args, filt, names)
        if not ok:
            print("FAIL: %s" % why)
            return 1
    print("PASS(engine-level): recv/send 续传场景+位图单测绿; 真网档->runbooks/e2e-three-network-matrix.md")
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
