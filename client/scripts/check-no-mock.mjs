/* check:no-mock 退场闸（plan U-C-03 C-6）——生产路径禁 mock 驱动符号。
   形态注记：plan 原文为 grep 管道一行，Windows 下不可用（pnpm 默认 script-shell=cmd
   不支持 `;`/`$?`；Git for Windows grep 递归输出反斜杠路径，正斜杠 -v 过滤滤不掉），
   故按授权落 node 等价实现。语义对齐管道版：递归扫 src 下 *.ts/tsx，命中
   runScenario|mockReceiverOnline 的行若不在豁免名单（demoRun.ts/rest.ts 封装定义处）
   即 exit 1 使 script 失败；零残留命中 exit 0。 */
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

// 从脚本位置上推 src 根（client/scripts/../src），与运行 cwd 解耦
const SRC_ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "src");
// 豁免名单（plan C-6：仅 demo 驱动器与 rest.ts 封装定义处两文件允许命中）
// 键为相对 src 根的正斜杠路径（SRC_ROOT 本身即 src，故无 src/ 前缀）
const ALLOW = new Set(["demo/demoRun.ts", "lib/api/rest.ts"]);
const MOCK_SYMBOL = /runScenario|mockReceiverOnline/;
const TS_EXT = /\.(ts|tsx)$/;

const hits = [];
function walk(dir) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) {
      walk(full);
      continue;
    }
    if (!TS_EXT.test(entry.name)) continue;
    // 统一正斜杠口径比对豁免名单（Windows sep=反斜杠）
    const rel = relative(SRC_ROOT, full).split(sep).join("/");
    if (ALLOW.has(rel)) continue;
    readFileSync(full, "utf8")
      .split("\n")
      .forEach((line, i) => {
        if (MOCK_SYMBOL.test(line)) hits.push(`${rel}:${i + 1}: ${line.trim()}`);
      });
  }
}

walk(SRC_ROOT);
if (hits.length > 0) {
  console.error(`check:no-mock FAIL — 生产路径命中 ${hits.length} 处 mock 符号（豁免名单外）：`);
  for (const h of hits) console.error(`  ${h}`);
  process.exit(1);
}
console.log("check:no-mock OK — src 生产路径零 mock 命中（豁免：demoRun.ts/rest.ts 封装定义处）");
