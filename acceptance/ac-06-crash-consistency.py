#!/usr/bin/env python
"""AC-06 宕机一致性 — 验收探针（U-P-01 T1 实化，binding=T0 校准表 §9）。
source: SRS §8.3 条目 6（基础 12 条）；refs: FR-6。
阈值（逐字自 §8.3 正文，进代码常量）：分片短哈希损坏区段重传
绑定物（引擎级 crash/.part 子集，T0 校准实名）：
recv scenario6_interop_part_crash_window_resume_overwrites_safely（recv_loop.rs:706）
+ 单测 partfile::tests::crash_window_part_persists_and_reopen_overwrite_is_idempotent（partfile.rs:175）
+ session::tests::recovery_final_present_part_missing_commits_verified（session.rs:1677）
+ session::tests::recovery_verified_idempotent_rename_and_skip（session.rs:1720）。"""
import sys

import _ac_common as C

BINDINGS = [
    (["test", "-p", "aerofold-recv", "--test", "recv_loop"],
     "scenario6_interop_part_crash_window_resume_overwrites_safely",
     ["scenario6_interop_part_crash_window_resume_overwrites_safely"]),
    (["test", "-p", "aerofold-recv", "--lib"],
     "crash_window_part_persists_and_reopen_overwrite_is_idempotent",
     ["partfile::tests::crash_window_part_persists_and_reopen_overwrite_is_idempotent"]),
    (["test", "-p", "aerofold-recv", "--lib"],
     "session::tests::recovery",
     ["session::tests::recovery_final_present_part_missing_commits_verified",
      "session::tests::recovery_verified_idempotent_rename_and_skip"]),
]


def env_ok():
    """环境探测：引擎级面单机即可。"""
    return True, ""


def impl_ok():
    """实现探测：被测产品是否存在（C-2 编译级判定）。"""
    return C.product_impl_ok()


def probe():
    """探针 + 断言：crash/.part 恢复四测试真跑绿。阈值：分片短哈希损坏区段重传"""
    for args, filt, names in BINDINGS:
        ok, why = C.cargo_test_ok(args, filt, names)
        if not ok:
            print("FAIL: %s" % why)
            return 1
    print("PASS(engine-level): crash/.part 恢复子集 4 测试绿; 真网档->runbooks/e2e-three-network-matrix.md")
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
