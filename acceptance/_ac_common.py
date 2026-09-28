#!/usr/bin/env python
"""AC probe 公共调用面（U-P-01 T0 校准表 → plan §2 GC-C 常量落地）。
仅被 ac-*.py 导入；run_all.py 的 ac-*.py glob 不匹配本文件，不当探针跑。
纪律：probe 内部 subprocess timeout ≤100s（run_all 外层 120s 硬限）；python 标准库 only。"""
import os
import re
import shutil
import subprocess
import sys

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))  # acceptance/.. = 仓库根
IS_WIN = os.name == "nt"
TIMEOUT_S = 100
# Windows 直调 rustup 工具链全路径（火绒拦 ~/.cargo/bin shim，T0 实证先例）；CI(POSIX) 用 PATH
CARGO = (r"C:\Users\Administrator\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\cargo.exe"
         if IS_WIN else (shutil.which("cargo") or "cargo"))
TAURI_MANIFEST = os.path.join(REPO, "client", "src-tauri", "Cargo.toml")
SERVER_DIR = os.path.join(REPO, "server")
# T0 实证：.gotmp 留有陈旧 libtest 壳 e2e-*.exe（<1MB）——真件判定必须 mtime/大小双据
E2E_SIZE_MIN = 1024 * 1024


def tauri_target_dir():
    """tauri 面产物目录：与 child_env 钉定逻辑同源（Windows=.gotmp 热缓存；其余=env 或默认）。"""
    if IS_WIN:
        return os.path.join(REPO, ".gotmp", "rust-target")
    return os.environ.get("CARGO_TARGET_DIR") or os.path.join(REPO, "client", "src-tauri", "target")


def child_env():
    """剥代理五件套（本机 Clash 系代理不得进入 cargo/go 子进程）+Windows 钉热缓存目录。
    CI(POSIX) 不设 CARGO_TARGET_DIR/GOCACHE：随各步骤默认 target 目录，与段一/段二共享编译缓存。"""
    env = os.environ.copy()
    for k in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy"):
        env.pop(k, None)
    if IS_WIN:
        env["CARGO_TARGET_DIR"] = tauri_target_dir()
        env["GOCACHE"] = os.path.join(REPO, ".gotmp", ".gocache")
    return env


def run(args, cwd=None, timeout=TIMEOUT_S):
    try:
        return subprocess.run(args, cwd=cwd or REPO, env=child_env(), timeout=timeout,
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              text=True, encoding="utf-8", errors="replace")
    except subprocess.TimeoutExpired:
        # run_all 只读子进程 stdout（capture_output）——不接住则 traceback 走 stderr，
        # 摘要行只剩 "(no output)"；单行 FAIL 进 stdout 才能落 last-run 摘要（2026-09-28 审查 P3）
        print("FAIL: TIMEOUT>%ds" % timeout)
        sys.exit(1)


def cargo(args, manifest_path=None, timeout=TIMEOUT_S):
    a = [CARGO] + list(args)
    if manifest_path:
        a += ["--manifest-path", manifest_path]
    return run(a, timeout=timeout)


def go(args, timeout=TIMEOUT_S):
    return run([shutil.which("go") or "go"] + list(args), cwd=SERVER_DIR, timeout=timeout)


_TEST_OK_RE = re.compile(r"^test (\S+) \.\.\. ok$", re.M)


def cargo_test_ok(args, filt, expect_names):
    """跑 `cargo <args> <filt>` 并断言每个期望测试名都有 `test .. ok` 行。
    过滤器零命中时 cargo 仍 exit 0（假绿陷阱）——故以期望名逐一在绿名单中为准。"""
    r = cargo(list(args) + [filt])
    if r.returncode != 0:
        return False, "cargo test %s 退出=%d" % (filt, r.returncode)
    ran = set(_TEST_OK_RE.findall(r.stdout))
    missing = [n for n in expect_names
               if not any(x == n or x.endswith("::" + n) for x in ran)]
    if missing:
        return False, "断言名未绿: %s" % ",".join(missing)
    return True, ""


def product_impl_ok():
    """C-2 产品在场判定（product 类 15 条共用）：workspace metadata 可解析
    + e2e example「现构建」产物在位。陈旧壳陷阱（T0：.gotmp 残留 <1MB libtest 壳）→
    以 mtime≥源文件 且 大小>1MB 双据认件；缺/陈旧才现构建一次（热缓存秒级，单次构建共享；
    真执行留 CI 段二）。"""
    md = cargo(["metadata", "--no-deps", "--format-version", "1"])
    if md.returncode != 0:
        return False, "workspace cargo metadata 不可解析"
    tauri_dir = os.path.join(REPO, "client", "src-tauri")
    exe = os.path.join(tauri_target_dir(), "debug", "examples", "e2e.exe" if IS_WIN else "e2e")
    src = os.path.join(tauri_dir, "examples", "e2e.rs")

    def artifact_current():
        return (os.path.isfile(exe) and os.path.getsize(exe) > E2E_SIZE_MIN
                and os.path.getmtime(exe) >= os.path.getmtime(src))

    if not artifact_current():
        b = cargo(["build", "--example", "e2e"], manifest_path=TAURI_MANIFEST)
        if b.returncode != 0:
            return False, "e2e example 构建失败（exit=%d）" % b.returncode
    if not artifact_current():
        return False, "e2e 产物缺失或为陈旧壳（<1MB，T0 .gotmp 陷阱）"
    return True, ""


_GO_PASS_RE = re.compile(r"^--- PASS: (\S+)", re.M)
_GO_SKIP_RE = re.compile(r"^--- SKIP: (\S+)", re.M)
_GO_FAIL_RE = re.compile(r"^--- FAIL: (\S+)", re.M)


def go_integration(run_filter, packages, expect_names):
    """真跑 `go test -v -tags=integration -count=1` 并按勘误 4 判绿：
    --- PASS 行数>0 才 PASS；全 SKIP=BLOCKED-ENV（本机无 PG，CI integration job=真跑面）；
    绑定名一个都不出现（过滤器写错/被删）=FAIL（禁假绿）。返回 (state, why)。"""
    r = go(["test", "-v", "-tags=integration", "-count=1", "-run", run_filter] + list(packages))
    if r.returncode != 0:
        tail = (r.stdout.strip().splitlines() or [""])[-1][:80]
        return "FAIL", "go integration 退出=%d: %s" % (r.returncode, tail)
    passed = _GO_PASS_RE.findall(r.stdout)
    skipped = _GO_SKIP_RE.findall(r.stdout)
    failed = _GO_FAIL_RE.findall(r.stdout)
    if failed:
        return "FAIL", "integration 失败: %s" % ",".join(failed)
    missing = [n for n in expect_names if n not in passed and n not in skipped]
    if missing:
        return "FAIL", "绑定测试未出现: %s" % ",".join(missing)
    if passed:
        return "PASS", "%d 个 integration 测试真跑绿" % len(passed)
    if skipped:
        return "ENV", "本机无 PG，%d 个 integration 测试 SKIP（CI integration job=真跑面）" % len(skipped)
    return "FAIL", "无 --- PASS/--- SKIP 输出（绑定面失效）"
