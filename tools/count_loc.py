#!/usr/bin/env python3
"""临时脚本：统计仓库实际有效代码量（区分 代码行 / 注释行 / 空行）。

用法（仓库根目录执行）:
    python tools/count_loc.py            # 统计 git 跟踪的代码文件（自动排除 target/ 等被忽略目录）
    python tools/count_loc.py --walk     # 改为遍历文件系统（跳过常见构建/缓存目录）

口径说明:
- 代码行   = 除空白外含有任意代码 token 的行（字符串字面量跨行时，续行计入代码行）
- 注释行   = 行注释 / 块注释所覆盖且不含代码 token 的行
- 空行     = 全空白行
- Python 用 tokenize 精确分词；docstring 属字符串字面量，计入代码行（与 tokei 口径一致）
- 不计入: 纯数据/生成物 (.json/.lock/.sum/.txt) 与 Markdown 文档
"""

from __future__ import annotations

import io
import os
import re
import subprocess
import sys
import tokenize
from collections import defaultdict

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

SKIP_DIRS = {
    ".git", "target", "node_modules", ".gocache", ".gotmp", "dist", "build",
    ".campaign", ".caliber", ".file-hygiene", ".zcode", ".idea", ".vscode",
}

# 扩展名/文件名 -> 计数器种类
CLIKE = {".go", ".rs", ".css", ".js", ".ts", ".tsx", ".kt", ".kts", ".mjs", ".mod"}  # // 与 /* */，含字符串状态机
HASH = {".toml", ".yaml", ".yml", ".sh", ".bash", ".ps1", ".properties", ".pro", ".editorconfig",
        "dockerfile", "caddyfile", ".env", ".example", ".gitignore", ".dockerignore"}
SQL = {".sql"}
HTML = {".html"}

# 测试/验收类文件单独汇总（acceptance/ 目录整体视作验收；client/e2e 为链路测试）
TEST_PAT = re.compile(r"_test\.go$|(?:^|/)acceptance/|(?:^|/)tests?/|(?:^|/)e2e/|tests?\.rs$"
                      r"|(?:^|/)test_[^/]*\.py$|(?:^|/)[^/]*_test\.py$")


def classify(path: str) -> str | None:
    name = os.path.basename(path).lower()
    ext = os.path.splitext(name)[1]
    if ext in CLIKE:
        return "clike"
    if name in HASH or ext in HASH:
        return "hash"
    if ext in SQL:
        return "sql"
    if ext == ".xml":
        return "xml"
    if ext == ".bat":
        return "bat"
    if ext in HTML:
        return "html"
    if ext == ".py":
        return "python"
    return None


CHAR_LIT = re.compile(r"'(\\.[^']*|[^\\'])'")


def count_clike(text: str) -> tuple[int, int, int]:
    """C 家族状态机：跟踪块注释与字符串（含 Go 反引号原生字符串跨行）。"""
    blank = comment = code = 0
    in_block = False
    in_str = None  # None | '"' | '`'
    for line in text.splitlines():
        if not line.strip() and not in_block and in_str is None:
            blank += 1
            continue
        i, n = 0, len(line)
        code_seen = in_str is not None  # 字符串续行整行计入代码
        comment_seen = in_block
        while i < n:
            c = line[i]
            if in_block:
                j = line.find("*/", i)
                if j == -1:
                    i = n
                else:
                    in_block = False
                    comment_seen = True
                    i = j + 2
                continue
            if in_str:
                if in_str == '"':
                    while i < n:
                        if line[i] == "\\":
                            i += 2
                            continue
                        if line[i] == '"':
                            in_str = None
                            i += 1
                            break
                        i += 1
                    else:
                        i = n
                else:  # ` 原生字符串：无转义
                    j = line.find("`", i)
                    if j == -1:
                        i = n
                    else:
                        in_str = None
                        i = j + 1
                continue
            if c == "/" and i + 1 < n and line[i + 1] == "/":
                comment_seen = True
                break
            if c == "/" and i + 1 < n and line[i + 1] == "*":
                in_block = True
                comment_seen = True
                i += 2
                continue
            if c == '"':
                in_str = '"'
                i += 1
                continue
            if c == "`":
                in_str = "`"
                i += 1
                continue
            if c == "'":
                m = CHAR_LIT.match(line, i)
                if m:  # 字符字面量（Go/Rust）
                    code_seen = True
                    i = m.end()
                    continue
                code_seen = True  # Rust 生命周期等，按普通代码处理
                i += 1
                continue
            if not c.isspace():
                code_seen = True
            i += 1
        if code_seen:
            code += 1
        else:
            comment += 1
    return blank, comment, code


def count_python(text: str) -> tuple[int, int, int]:
    """tokenize 精确统计：COMMENT->注释，NL-only->空行，其余 token 触及的行->代码。"""
    code_lines: set[int] = set()
    comment_lines: set[int] = set()
    try:
        toks = list(tokenize.generate_tokens(io.StringIO(text).readline))
    except (tokenize.TokenError, SyntaxError, IndentationError):
        return count_hash(text)  # 语法不完整时退化为行注释口径
    total = text.count("\n") + (0 if text.endswith("\n") or not text else 1)
    for tok in toks:
        kind, start, end = tok.type, tok.start[0], tok.end[0]
        if kind in (tokenize.NL, tokenize.NEWLINE, tokenize.INDENT,
                    tokenize.DEDENT, tokenize.ENDMARKER, tokenize.ENCODING):
            continue
        if kind == tokenize.COMMENT:
            comment_lines.update(range(start, end + 1))
        else:
            code_lines.update(range(start, end + 1))
    comment = len(comment_lines - code_lines)
    code = len(code_lines)
    blank = total - code - comment
    return max(blank, 0), comment, code


def count_hash(text: str) -> tuple[int, int, int]:
    return _line_comments(text, "#")


def count_sql(text: str) -> tuple[int, int, int]:
    return _line_comments(text, "--")


def _line_comments(text: str, marker: str) -> tuple[int, int, int]:
    blank = comment = code = 0
    for line in text.splitlines():
        s = line.strip()
        if not s:
            blank += 1
        elif s.startswith(marker):
            comment += 1
        else:
            code += 1
    return blank, comment, code


COUNTERS = {"clike": count_clike, "python": count_python,
            "hash": count_hash, "sql": count_sql}


def count_html(text: str) -> tuple[int, int, int]:
    blank = comment = code = 0
    in_comment = False
    for line in text.splitlines():
        s = line.strip()
        if not s and not in_comment:
            blank += 1
            continue
        rest = line
        code_seen = False
        while rest:
            if in_comment:
                j = rest.find("-->")
                if j == -1:
                    rest = ""
                else:
                    in_comment = False
                    rest = rest[j + 3:]
                continue
            a, b = rest.find("<!--"), rest.find("-->")
            if a != -1 and (b == -1 or a < b):
                if rest[:a].strip():
                    code_seen = True
                in_comment = True
                rest = rest[a + 4:]
            else:
                if rest.strip():
                    code_seen = True
                rest = ""
        if code_seen:
            code += 1
        else:
            comment += 1
    return blank, comment, code


COUNTERS["html"] = count_html
COUNTERS["xml"] = count_html  # XML 注释同为 <!-- --> 形态，复用 HTML 状态机


def count_bat(text: str) -> tuple[int, int, int]:
    blank = comment = code = 0
    for line in text.splitlines():
        s = line.strip().lower()
        if not s:
            blank += 1
        elif s.startswith("::") or (s.startswith("rem") and (len(s) == 3 or not s[3].isalnum())):
            comment += 1
        else:
            code += 1
    return blank, comment, code


COUNTERS["bat"] = count_bat

LANG_BY_KIND = {"clike": None, "python": "Python", "hash": None, "sql": "SQL",
                "html": "HTML", "xml": "XML", "bat": "Batch"}


def lang_name(path: str, kind: str) -> str:
    if kind == "clike":
        return {"go": "Go", "rs": "Rust", "css": "CSS", "js": "JS", "ts": "TS", "tsx": "TSX",
                "kt": "Kotlin", "kts": "Kotlin", "mjs": "JS", "mod": "go.mod"}[
            os.path.splitext(path)[1].lstrip(".") or "mod"]
    if kind == "html":
        # docs/ 下的 HTML 属设计交付物（原型/报告导出），单列不与工程代码混计
        return "HTML[设计资产]" if path.startswith("docs/") else "HTML"
    if kind == "hash":
        name = os.path.basename(path).lower()
        if name in ("dockerfile", "caddyfile"):
            return name.capitalize()
        return {"toml": "TOML", "yaml": "YAML", "yml": "YAML", "sh": "Shell", "bash": "Shell",
                "ps1": "Shell"}.get(
            os.path.splitext(name)[1].lstrip("."), "Config")
    return LANG_BY_KIND[kind]


def collect_files(use_git: bool):
    if use_git:
        out = subprocess.run(["git", "ls-files", "-z"], cwd=REPO, capture_output=True, check=True)
        for p in out.stdout.decode("utf-8", "replace").split("\0"):
            if p:
                yield p
        return
    for root, dirs, files in os.walk(REPO):
        dirs[:] = [d for d in dirs if d not in SKIP_DIRS]
        for f in files:
            yield os.path.relpath(os.path.join(root, f), REPO).replace(os.sep, "/")


def estimate_inline_rust_tests() -> tuple[int, int]:
    """估算 #[cfg(test)] 内联模块行量（花括号配平粗估）。

    Rust 测试有两种形态：文件级（tests/ 目录、tests.rs，已被 TEST_PAT 计入）与
    #[cfg(test)] mod 内联（长在生产文件里，文件级口径不可见）。后者单列报告，
    不并入文件级数字，避免双重计数（tests.rs 本体不含 #[cfg(test)] 属性）。
    """
    total = nfiles = 0
    for rel in collect_files(True):
        if not rel.endswith(".rs"):
            continue
        try:
            lines = open(os.path.join(REPO, rel), encoding="utf-8", errors="replace").read().splitlines()
        except OSError:
            continue
        count, i = 0, 0
        while i < len(lines):
            if lines[i].strip() == "#[cfg(test)]":
                depth, started, body, j = 0, False, 0, i
                while j < len(lines):
                    t = lines[j]
                    depth += t.count("{") - t.count("}")
                    if "{" in t:
                        started = True
                    if started:
                        body += 1
                        if depth <= 0:
                            break
                    j += 1
                count += body
                i = j + 1
            else:
                i += 1
        if count:
            nfiles += 1
            total += count
    return nfiles, total


def main() -> int:
    use_git = "--walk" not in sys.argv
    stats: dict[str, list[int]] = defaultdict(lambda: [0, 0, 0, 0, 0])  # files blank comment code total
    test_stats = [0, 0, 0, 0, 0]  # files blank comment code total
    dir_stats: dict[str, list[int]] = defaultdict(lambda: [0, 0, 0, 0])

    for rel in collect_files(use_git):
        kind = classify(rel)
        if kind is None:
            continue
        path = os.path.join(REPO, rel)
        try:
            with open(path, encoding="utf-8", errors="replace") as fh:
                text = fh.read()
        except OSError:
            continue
        blank, comment, code = COUNTERS[kind](text)
        lang = lang_name(rel, kind)
        s = stats[lang]
        s[0] += 1; s[1] += blank; s[2] += comment; s[3] += code; s[4] += blank + comment + code
        top = rel.split("/", 1)[0]
        d = dir_stats[top]
        d[0] += blank; d[1] += comment; d[2] += code; d[3] += blank + comment + code
        if TEST_PAT.search(rel):
            t = test_stats
            t[0] += 1; t[1] += blank; t[2] += comment; t[3] += code; t[4] += blank + comment + code

    def fmt(n: int) -> str:
        return f"{n:,}"

    hdr = f"{'Language':<12}{'Files':>7}{'Blank':>9}{'Comment':>10}{'Code':>9}{'Total':>10}"
    print(hdr)
    print("-" * len(hdr))
    order = sorted(stats.items(), key=lambda kv: -kv[1][3])
    for lang, (files, blank, comment, code, total) in order:
        print(f"{lang:<12}{files:>7}{fmt(blank):>9}{fmt(comment):>10}{fmt(code):>9}{fmt(total):>10}")
    tf, tb, tc, tco, tt = (sum(v[i] for v in stats.values()) for i in range(5))
    print("-" * len(hdr))
    print(f"{'总计':<10}{tf:>7}{fmt(tb):>9}{fmt(tc):>10}{fmt(tco):>9}{fmt(tt):>10}")

    print(f"\n其中测试/验收类文件: {test_stats[0]} 个文件，代码 {fmt(test_stats[3])} 行"
          f"（总行 {fmt(test_stats[4])}）")
    nf, nl = estimate_inline_rust_tests()
    print(f"Rust 内联 #[cfg(test)]（粗估）: {nf} 个文件，约 {fmt(nl)} 行"
          f"——不包含在上方文件级口径内，求测试总量时两者相加")
    print("==> 生产代码（扣除测试/验收）:",
          f"代码 {fmt(tco - test_stats[3])} 行 / 注释 {fmt(tc - test_stats[2])} 行 / 空行 {fmt(tb - test_stats[1])} 行")

    print(f"\n{'目录':<14}{'Blank':>9}{'Comment':>10}{'Code':>9}{'Total':>10}")
    print("-" * 52)
    for top, (blank, comment, code, total) in sorted(dir_stats.items(), key=lambda kv: -kv[1][2]):
        print(f"{top:<14}{fmt(blank):>9}{fmt(comment):>10}{fmt(code):>9}{fmt(total):>10}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
