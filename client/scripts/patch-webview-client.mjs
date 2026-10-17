/* patch-webview-client（KI-061 冷启白屏自愈）——给 codegen 生成物 RustWebViewClient.kt 打
   同 URL 一次重试补丁。codegen 分支判定（2026-10-17 探针实证）：每次 `tauri android build`
   重生成该文件、文件内手改不存活（PATCH-MARK 探针构建后 grep=0）。codegen 生成不在任何
   前置阶段而在 gradle 图中段（rust 插件 BuildTask 全量重写生成 Kotlin——权威时序注释见
   build.gradle.kts「KI-061 挂载点」），故补丁取双时序约束：rustBuild* 完成后（finalizedBy）
   且 compile*Kotlin 前（dependsOn）运行本幂等脚本，当次 APK 即含补丁。
   幂等哨兵=补丁自身特征串：目标文件已含 retriedUrls 则整文件跳过；本脚本不写 PATCH-MARK
   （探针串归 T7 步骤 1 标记法独占，B 分支构建后 grep MARK 期望保持 =0）。
   锚定替换逐处断言唯一命中，命中 0/2+ 即 exit 1 硬失败——宁可构建红（可见），
   不可静默产出未补丁 APK（白屏回归不可见）。 */
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

// 从脚本位置推导生成物路径（client/scripts/../src-tauri/gen/...），与运行 cwd 解耦
const TARGET = join(
  dirname(fileURLToPath(import.meta.url)),
  "..",
  "src-tauri/gen/android/app/src/main/java/com/aerofold/app/generated/RustWebViewClient.kt"
);

let src;
try {
  src = readFileSync(TARGET, "utf8");
} catch (e) {
  // 补丁钩子阶段（rustBuild* 后/compile*Kotlin 前）生成物缺席=codegen 未跑，后续编译
  // 也必挂——此处硬失败给出更近的病灶
  // G4 禁路径入日志：只打错误码（如 ENOENT），不打含绝对路径的 e.message
  console.error(`[patch-webview-client] 生成物缺失（codegen 未跑？）: ${e.code}`);
  process.exit(1);
}

// retriedUrls 仅由本补丁引入、codegen 模板不含——命中即已打过，重复构建/重跑皆幂等
if (src.includes("retriedUrls")) {
  console.log("[patch-webview-client] 目标已含补丁（retriedUrls 在场），跳过");
  process.exit(0);
}

// KI-061 函数头两行说明（同 URL 重试一次=tauri.localhost 冷启竞态自愈）
const KI_COMMENT =
  "        // KI-061: 同 URL 重试一次 = tauri.localhost 冷启竞态自愈（Rust 核未就绪 → ERR_CONNECTION_REFUSED）\n" +
  "        // retriedUrls 保证同一 URL 只自动重试一次，二次失败交回 super 显示错误页\n";

// 三处锚定替换（锚串取自当前生成物原文；未来 tauri 升级改模板会在此硬失败暴露）
const EDITS = [
  {
    name: "类字段区加 retriedUrls",
    find: "    private var lastInterceptedUrl: Uri? = null\n",
    replace:
      "    private var lastInterceptedUrl: Uri? = null\n    private val retriedUrls = mutableSetOf<String>()\n",
  },
  {
    // Set.add 返回是否新增：同 URL 首次进重试臂、二次不进。括号归属：守卫 X/Y 必须罩住
    // (A||B) 整臂——缺括号会解析成 (X&&Y&&A)||B，add 单独为真即劫持主 WebView 导航
    // （审查 Important#1，2026-10-17 fix round 1）
    name: "onReceivedError 条件加同 URL 首次重试臂（括号保守卫）",
    find: "request.url != lastInterceptedUrl) {",
    replace: "(request.url != lastInterceptedUrl || retriedUrls.add(request.url.toString()))) {",
  },
  {
    name: "函数头注释补 KI-061 两行",
    find:
      "        // we get a net::ERR_CONNECTION_REFUSED when an external URL redirects to a custom protocol\n",
    replace:
      KI_COMMENT +
      "        // we get a net::ERR_CONNECTION_REFUSED when an external URL redirects to a custom protocol\n",
  },
];

for (const { name, find, replace } of EDITS) {
  const count = src.split(find).length - 1;
  if (count !== 1) {
    console.error(`[patch-webview-client] 锚串命中 ${count} 处（期望 1），放弃打补丁: ${name}`);
    process.exit(1);
  }
  src = src.replace(find, replace);
}

writeFileSync(TARGET, src);
console.log("[patch-webview-client] KI-061 补丁已写入 RustWebViewClient.kt");
