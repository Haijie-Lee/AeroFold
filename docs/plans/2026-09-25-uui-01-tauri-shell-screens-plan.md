# U-UI-01 Tauri 壳与三屏骨架 — 实现 plan（ML 级）

> 程序：aerofold-ui ｜ 单元：U-UI-01 ｜ brief：`.campaign/program/U-UI-01-brief.md`
> 执行者按本文件逐字执行；每个值都有出处（实测 2026-09-25 或文件引用）。禁止越出本文件范围发挥。

## 对齐快照

- **目标重推**：建立 AeroFold 桌面壳 `client/`（Tauri 2 + React），静态渲染三屏骨架（发送/接收/设置），消费 `docs/designs/web-ui/` 设计六件（tokens 为视觉契约权威，禁写死色值）。门 = 壳启动 + 三屏静态渲染实录（`.campaign/evidence/ui/u01-shell-three-screens.md`）。
- **道层条款**：演示闭环优先于客户端全量；不可妥协项 = ①不写 `server/`、`crates/`、`wire/` 三个顶层目录与根 `Cargo.toml`/`Cargo.lock`（M2 线所有）②CONVENTIONS.md 只读 ③每任务恰一个 commit、显式路径暂存、禁 `git add -A`（G8）。失败形状 = 越权写共享文件 / tokens 失真 / 壳无法启动。
- **方案选定记录**：技术栈已裁——React + TypeScript(strict) + Vite + Tailwind v4 + Radix（已钉 @radix-ui/react-dialog，本单元仅 dialog 原语）+ Zustand + npm + eslint(flat)+prettier；依据 = SRS §6.7（Tailwind/Radix）+ ADR-0001 D3（Zustand）+ D6/D7（主题三预设/5 槽位）+ 编排者 2026-09-25 生态层默认裁定（npm/eslint，用户未另行裁定，随账可改）。
- **挂起项**：①首启角色引导页（onboarding）不在三屏范围——重访触发 = U-M2-08 汇合或 UI 线后续程序立项。②主题切换逻辑（本单元仅静态三选项陈列）——重访 = U-UI-03 全链路或后续单元。
- **前提清单**：①分支 `2026-09-25-u-ui-01-tauri-shell-screens` 已自 `line/ui-slice` 切出（编排者完成）②工具链实测在位：node v24.13.0 / npm 11.10.0 / cargo 1.98.1 / rustc 1.98.1 / ffmpeg n5.0.1（实测 2026-09-25）③设计六件在 `docs/designs/web-ui/`（ADR-0001 收编表）④KI-003：原型 `index.html`/`hifi.html` 内 KPI 数值已过时（如 NFR-3.4 应为 ≤45s），本单元骨架**不含任何 KPI 数值卡**，无需引用。

## Global Constraints

1. 写入面 = `client/` 全新目录 + 本 plan 文件 + `.campaign/evidence/ui/`；其余一概不碰（尤其根 `Cargo.toml`/`Cargo.lock`、`CONVENTIONS.md`、`docs/api/`）。
2. 组件禁写死色值，颜色一律 `var(--color-*)`（来源 `design-tokens.css` 语义层）；字体/间距同理消费 token。
3. `client/src-tauri/Cargo.toml` 必须含空 `[workspace]` 表，脱离根 workspace（根 workspace members=crates/*，归 M2 线）。
4. 每任务恰一个 commit（T5 除外，纯验证零 commit）；显式 `git add <路径>`；禁 `git add -A`/`git add .`。
5. 状态管理用 Zustand（ADR-0001 D3）；不用 xstate/reducer（收编勘误已否）。
6. brief 的「工程约定」节 + CONVENTIONS.md 全文有效；违反任一条 = verdict fail。
7. 执行通则：commit 步骤 = `git add <显式路径列表>` 后 `git commit -m "<message>"`（message 逐字取自任务块）；T5 零 commit。
8. 执行通则：所有验证断言命令在**仓库根**执行，不得依赖上一命令残留的工作目录（任务步骤显式给出 cd 的除外，且 cd 只属于该步骤）。
9. 执行通则：创建文件遇父目录不存在随建（mkdir -p）；禁则层（CONVENTIONS.md 与 brief「工程约定」节）与操作层（本 plan）冲突时停该步上报，不得自行取舍。

## Review Focus（审查员优先核查 ≤5）

1. **根 workspace 污染**：src-tauri 缺空 `[workspace]` → cargo 构建改写根 `Cargo.lock`（越权 M2 线文件）。验证锚 = T3-A2。
2. **tokens 失真**：拷贝 design-tokens.css 时改值/换行差异。验证锚 = T2-A1。
3. **写死色值**：组件十六进制色逃逸。验证锚 = T4-A1。
4. **原型数值污染**：从 index.html/hifi.html 抄了过时数值。验证锚 = T4-A2（骨架无 KPI 卡）。
5. **交互未接 Zustand**：三屏导航自管 state 绕过 store。验证锚 = T4-A3。

## 契约矩阵

| 契约项 | 值（逐字） | 消费任务 | 产出任务 |
|---|---|---|---|
| 包名 | `aerofold-ui`（package.json `name`） | T1 | T1 |
| npm scripts | `dev`=vite ｜ `build`=`tsc && vite build` ｜ `lint`=`eslint src` ｜ `preview`=`vite preview` ｜ `tauri`=tauri | T1,T5 | T1 |
| dev 端口 | 5173，`strictPort: true` | T3 | T1 |
| 视图枚举 | `"send" \| "receive" \| "settings"`（`ViewId`） | T4 | T4 |
| store | `useAppStore`：`{ view: ViewId; setView: (v: ViewId) => void }`，初始 `view: "send"` | T4 | T4 |
| 屏组件 | `SendScreen` / `ReceiveScreen` / `SettingsScreen`（`src/screens/`，命名导出） | T4 | T4 |
| 键盘切换 | 数字键 `1/2/3` → send/receive/settings（App 级 keydown） | T4,T5 | T4 |
| Tauri 窗口 | `productName` "AeroFold"；`identifier` "com.aerofold.app"；窗口 `title` "AeroFold"，1200×800 | T3,T5 | T3 |
| 版本钉（npm，实测 2026-09-25） | react `^19.3.0`、react-dom `^19.3.0`、typescript `~5.9.3`、vite `^8.3.1`、@vitejs/plugin-react `^6.1.1`、tailwindcss `^4.3.3`、@tailwindcss/vite `^4.3.3`、zustand `^5.0.15`、@tauri-apps/api `^2.11.1`、@tauri-apps/cli `^2.11.5`、@radix-ui/react-dialog `^1.1.23`、eslint `^9.39.5`、typescript-eslint `^8.70.1`、prettier `^3.9.9` | T1 | T1 |
| 版本钉（cargo） | tauri `"2"`、tauri-build `"2"`（首跑解析最新 2.x，执行时首跑验证） | T3 | T3 |

typescript 钉 `~5.9.3` 而非最新 7.0.2 的依据：typescript-eslint 8.70.1 peer 实测 `typescript >=4.8.4 <6.1.0`（2026-09-25 npm view），TS7 不兼容。

## 任务块

### T0（编排者已完成）：分支隔离

`git checkout -b 2026-09-25-u-ui-01-tauri-shell-screens`（自 line/ui-slice）。执行者开工前核对 `git branch --show-current` 输出 = `2026-09-25-u-ui-01-tauri-shell-screens`，否则停止并上报。

### T1 前端脚手架

画像: 性质=配置; 难度=机械; 领域词=[vite,react,typescript,eslint,tailwind]

步骤：
1. 创建 `client/` 下以下文件，内容逐字如下。

`client/package.json`：
```json
{
  "name": "aerofold-ui",
  "private": true,
  "version": "0.1.0",
  "type": "module",
  "scripts": {
    "dev": "vite",
    "build": "tsc && vite build",
    "preview": "vite preview",
    "lint": "eslint src",
    "tauri": "tauri"
  },
  "dependencies": {
    "@radix-ui/react-dialog": "^1.1.23",
    "@tauri-apps/api": "^2.11.1",
    "react": "^19.3.0",
    "react-dom": "^19.3.0",
    "zustand": "^5.0.15"
  },
  "devDependencies": {
    "@tailwindcss/vite": "^4.3.3",
    "@tauri-apps/cli": "^2.11.5",
    "@vitejs/plugin-react": "^6.1.1",
    "eslint": "^9.39.5",
    "prettier": "^3.9.9",
    "tailwindcss": "^4.3.3",
    "typescript": "~5.9.3",
    "typescript-eslint": "^8.70.1",
    "vite": "^8.3.1"
  }
}
```

`client/tsconfig.json`：
```json
{
  "compilerOptions": {
    "target": "ES2022",
    "lib": ["ES2022", "DOM", "DOM.Iterable"],
    "module": "ESNext",
    "moduleResolution": "bundler",
    "jsx": "react-jsx",
    "strict": true,
    "noUnusedLocals": true,
    "noUnusedParameters": true,
    "noFallthroughCasesInSwitch": true,
    "skipLibCheck": true,
    "noEmit": true
  },
  "include": ["src"]
}
```

`client/vite.config.ts`：
```ts
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: { port: 5173, strictPort: true },
});
```

`client/eslint.config.js`：
```js
import tseslint from "typescript-eslint";

export default tseslint.config(
  ...tseslint.configs.recommended,
  { ignores: ["dist", "src-tauri", "src/tokens/**"] }
);
```

`client/.prettierrc.json`：
```json
{ "singleQuote": false, "printWidth": 100 }
```

`client/.gitignore`：
```
node_modules/
dist/
```

`client/index.html`：
```html
<!doctype html>
<html lang="zh-CN">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <title>AeroFold</title>
  </head>
  <body>
    <div id="root"></div>
    <script type="module" src="/src/main.tsx"></script>
  </body>
</html>
```

`client/src/vite-env.d.ts`：
```ts
/// <reference types="vite/client" />
```

`client/src/main.tsx`：
```tsx
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import "./app.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>
);
```

（T1 阶段 App.tsx 与 app.css 先建最小占位，T4/T2 各自重写：`client/src/App.tsx` = `export default function App() { return <div>AeroFold</div>; }`；`client/src/app.css` = `@import "tailwindcss";`）

2. `cd client && npm install`（超时给足 300s；失败重试 ×2，仍败上报）。
3. 验证：
   - T1-A1：`cd client && npm run build` → 退出码 0，产物 `client/dist/index.html` 存在。
   - T1-A2：`cd client && npm run lint` → 退出码 0。
4. commit：`git add client/.gitignore client/.prettierrc.json client/eslint.config.js client/index.html client/package.json client/package-lock.json client/tsconfig.json client/vite.config.ts client/src`；commit message `feat(ui): U-UI-01 T1 前端脚手架（React+TS strict+Vite+Tailwind v4+eslint）`。

### T2 设计 tokens 接入

画像: 性质=配置; 难度=机械; 领域词=[design-tokens,tailwind]

步骤：
1. `cp docs/designs/web-ui/design-tokens.css client/src/tokens/design-tokens.css`（mkdir -p client/src/tokens）。逐字节拷贝，禁手改。
2. 重写 `client/src/app.css` 为：
```css
@import "tailwindcss";
@import "./tokens/design-tokens.css";

/* 语义层：组件只允许经这些类消费 token 色/字体，禁止在 tsx 写死色值 */
@layer base {
  body {
    background: var(--color-bg-page);
    color: var(--color-text-primary);
    font-family: var(--font-body);
    font-size: var(--fs-14);
    line-height: var(--lh-body);
  }
  :focus-visible {
    outline: 3px solid var(--color-focus-ring);
    outline-offset: 1px;
  }
}

@layer components {
  .af-card {
    background: var(--color-bg-surface);
    border: 1px solid var(--color-border);
    border-radius: 4px;
    padding: 16px;
  }
  .af-btn {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    border-radius: 4px;
    padding: 8px 16px;
    font-size: var(--fs-14);
    font-weight: 600;
    cursor: pointer;
  }
  .af-btn-primary {
    background: var(--color-action-primary);
    color: var(--color-text-inverse);
  }
  .af-btn-primary:hover {
    background: var(--color-action-primary-hover);
  }
  .af-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .af-muted {
    color: var(--color-text-secondary);
  }
  .af-panel {
    background: var(--color-bg-muted);
    border-radius: 4px;
    padding: 12px;
  }
}
```
（设计六件中其余五件本任务不拷贝——`hifi.html`/`index.html` 是非生产原型参照，`frontend-handoff.md`/`state-data-contract.md` 是文档参照，均留在 docs/ 原位。）
3. 验证：
   - T2-A1：`diff client/src/tokens/design-tokens.css docs/designs/web-ui/design-tokens.css && echo IDENTICAL` → 输出恰一行 `IDENTICAL`（退出码 0）。
   - T2-A2：`grep -c "color-action-primary" client/src/app.css` → 输出 `2`（BRE 计数；语义类消费了该 token 两次）。
   - T2-A3：`grep -oE "(--fs-14|--lh-body|--font-body|--font-display|--color-bg-page|--color-focus-ring|--color-text-inverse|--color-state-success|--color-state-danger)" client/src/tokens/design-tokens.css | sort -u | wc -l` → 输出恰 `9`（plan 消费的 token 变量在 tokens 文件逐一存在——CSS 变量缺失是静默失真，必须断言；此处 `-E` 竖线是**有意的交替**，非 learnings 陷阱 B 的误用形态）。
4. commit：`git add client/src/app.css client/src/tokens/design-tokens.css`；message `feat(ui): U-UI-01 T2 设计 tokens 接入（逐字节拷贝+语义类层）`。

### T3 Tauri 壳

画像: 性质=新增; 难度=集成; 领域词=[tauri,rust,cargo]

步骤：
1. 创建以下文件。

`client/src-tauri/Cargo.toml`：
```toml
[workspace]
# 独立于根 workspace：根 Cargo.toml members=crates/* 归 M2 线，本壳不得并入（空表即脱离）

[package]
name = "aerofold-ui"
version = "0.1.0"
edition = "2021"

[lib]
name = "aerofold_ui_lib"
crate-type = ["staticlib", "cdylib", "rlib"]

[build-dependencies]
tauri-build = { version = "2", features = [] }

[dependencies]
tauri = { version = "2", features = [] }
```

`client/src-tauri/build.rs`：
```rust
fn main() {
    tauri_build::build()
}
```

`client/src-tauri/tauri.conf.json`：
```json
{
  "$schema": "https://schema.tauri.app/config/2",
  "productName": "AeroFold",
  "version": "0.1.0",
  "identifier": "com.aerofold.app",
  "build": {
    "beforeDevCommand": "npm run dev",
    "devUrl": "http://localhost:5173",
    "beforeBuildCommand": "npm run build",
    "frontendDist": "../dist"
  },
  "app": {
    "windows": [
      { "label": "main", "title": "AeroFold", "width": 1200, "height": 800, "resizable": true }
    ],
    "security": { "csp": null }
  },
  "bundle": { "active": false, "icon": ["icons/icon.ico"] }
}
```
（`bundle.active=false`：本单元不打包安装器，但 Windows 资源嵌入仍需 icon——T3 步骤 2 生成占位图标；`csp: null` 仅开发期，收紧留 U-UI-03/04。capabilities 的 `$schema` 指针为首跑生成物，首跑前缺失无害。窗口显式 `label: "main"`，与 capability `windows:["main"]` 对应。）

`client/src-tauri/capabilities/default.json`：
```json
{
  "$schema": "../gen/schemas/desktop-schema.json",
  "identifier": "default",
  "description": "主窗口默认能力（骨架期零特权）",
  "windows": ["main"],
  "permissions": []
}
```

`client/src-tauri/src/lib.rs`：
```rust
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
```

`client/src-tauri/src/main.rs`：
```rust
// Prevents additional console window on Windows in release
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    aerofold_ui_lib::run();
}
```

`client/src-tauri/.gitignore`：
```
/target/
/gen/schemas/
```

2. 生成占位应用图标（tauri-build 在 Windows 嵌入资源需要 `icons/icon.ico`，缺席则 T3-A1 可红且风险表未覆盖此形态）。先创建 `client/make-icon.ps1`：
```powershell
Add-Type -AssemblyName System.Drawing
$b = New-Object System.Drawing.Bitmap 1024, 1024
$g = [System.Drawing.Graphics]::FromImage($b)
$g.Clear([System.Drawing.Color]::FromArgb(255, 0, 94, 184))
$f = New-Object System.Drawing.Font("Segoe UI", 280, [System.Drawing.FontStyle]::Bold)
$g.DrawString("AF", $f, [System.Drawing.Brushes]::White, 180, 300)
$b.Save("client/app-icon.png", [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose()
$b.Dispose()
```
   然后在仓库根执行：`powershell -NoProfile -ExecutionPolicy Bypass -File client/make-icon.ps1`，再 `cd client && npm run tauri icon app-icon.png && cd ..`（生成 `src-tauri/icons/` 全套）。
   验证：`test -s client/src-tauri/icons/icon.ico && echo ICON-OK` → 输出恰一行 `ICON-OK`。

验证（首次 cargo 构建下载数百 crate，给足 600s；在仓库根执行下列断言）：
- T3-A1：`cd client/src-tauri && cargo check` → 退出码 0。
- T3-A2：`git status --porcelain -- Cargo.toml Cargo.lock` → 输出为空（根 workspace 文件零改动）。
   - T3-A3：`git check-ignore -q client/src-tauri/target/debug && echo IGNORED` → 输出恰一行 `IGNORED`（`-q` 抑制路径回显，故恰一行）。
- T3-A4：`git status --porcelain` 输出中**不得出现**根 `Cargo.toml`、`Cargo.lock`、`CONVENTIONS.md`、`server/`、`crates/`、`wire/` 任何行。

commit：`git add client/src-tauri client/app-icon.png client/make-icon.ps1`；message `feat(ui): U-UI-01 T3 Tauri 2 壳（空 workspace 脱离根、占位图标、bundle 关闭）`。

### T4 三屏骨架

画像: 性质=新增; 难度=集成; 领域词=[react,zustand,组件骨架]

组件内容 = 静态骨架（无业务逻辑、无网络调用；开关/按钮视觉在位不接行为——U-UI-03 接线）。**以下逐项清单为完备权威**：`frontend-handoff.md` §2 仅作措辞参照，plan 未列的组件本单元不实现；**重建而非搬运**原型代码。实现形态钉死：除 `components/ui/` 下 StatusDot/Button 两件外，所有组件均为屏内内联 JSX；`FixedKeySlotTable` 用**字面 5 行 JSX**（禁 `.map` 生成——T4-A4 是源码字面断言）；SendScreen 离线原因段落 `id="send-offline-reason"`。

步骤：
1. `client/src/state/store.ts`：
```ts
import { create } from "zustand";

export type ViewId = "send" | "receive" | "settings";

interface AppState {
  view: ViewId;
  setView: (v: ViewId) => void;
}

export const useAppStore = create<AppState>((set) => ({
  view: "send",
  setView: (view) => set({ view }),
}));
```

2. `client/src/components/ui/StatusDot.tsx`：
```tsx
interface StatusDotProps {
  state: "online" | "offline" | "pending";
}

/* 状态双通道（NFR-6.2）：颜色 + 形状，离线=空心、在线=实心、未决=半填充 */
export default function StatusDot({ state }: StatusDotProps) {
  const cls =
    state === "online"
      ? "border-[var(--color-state-success)] bg-[var(--color-state-success)]"
      : state === "offline"
        ? "border-[var(--color-state-danger)] bg-transparent"
        : "border-[var(--color-text-secondary)] bg-[var(--color-text-secondary)]/50";
  return <span className={`inline-block h-3 w-3 rounded-full border-2 ${cls}`} aria-hidden="true" />;
}
```

3. `client/src/components/ui/Button.tsx`：
```tsx
import type { ButtonHTMLAttributes } from "react";

type Variant = "primary" | "ghost";

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: Variant;
}

export default function Button({ variant = "primary", className = "", ...rest }: ButtonProps) {
  const base = "af-btn";
  const byVariant = variant === "primary" ? "af-btn-primary" : "af-btn-ghost";
  return <button className={`${base} ${byVariant} ${className}`} {...rest} />;
}
```
（`af-btn-ghost` 追加进 app.css 的 components 层：`background: transparent; color: var(--color-action-primary); border: 1px solid var(--color-border);`）

4. 三屏（`client/src/screens/`，命名导出；骨架内容如下，布局用 Tailwind 工具类、颜色只经语义类/`var()`）：

`SendScreen.tsx` — 页题「发送文件」；`FileDropZone` 虚线框（文案「拖拽文件到此处，或点击选择」+ 副文案「单次最多 9 个文件」）；`KeyInput` 输入框（label「接收密钥 / 分享链接」，placeholder「粘贴 AF- 开头密钥或链接」）；`ReceiverStatusCard`（StatusDot state="offline" + 文本「对端离线」+ 副文案「上线后即可发送；已开启上线提醒」——诚实文案，禁只灰不加因，handoff §3）；`Button disabled`「发送」（`aria-describedby="send-offline-reason"`）。

`ReceiveScreen.tsx` — 页题「接收」；`TempKeyCard`（密钥值 `AF7K-••••`、倒计时占位 `--:--`、自动刷新开关（checkbox 样式开关，checked 态展示，label「自动刷新（默认开启）」）、Button「手动刷新」）；`FixedKeySlotTable`（标题「固定密钥槽位」+ 恰 5 行表格：槽位 1–5，每行「启用」开关占位 + 「更换」按钮占位；表下注释「未放入槽位的密钥进暂存区且不生效」）；`AllowlistTable`（标题「发送端白名单」+ 空态文案「尚无登记设备」+ Button「登记设备」）；`PauseReceivingBar`（panel 内文案「暂停接收将立即使全部密钥失效」+ Button variant="ghost"「暂停接收」）。

`SettingsScreen.tsx` — 页题「设置」；外观主题组（fieldset+legend「外观主题」，三个 radio：`NHS Blue (light)`（默认 checked）`Dark Clinical` `High Contrast`）；「镜像备份缓存」card（文案「会话期间缓存已传分片的镜像副本；空间不足时暂停新会话并提示，不自动降级为无缓存续传」+ 路径行 `client-mirror-cache/`（占位文本））；「临时密钥自动刷新」开关（checked，label「TTL 600s · 提前 120s 轮换 · 宽限 120s」）；「服务器地址」输入框（placeholder `wss://…`，值空）。

5. `client/src/App.tsx`：
```tsx
import { useEffect } from "react";
import { useAppStore, type ViewId } from "./state/store";
import { SendScreen } from "./screens/SendScreen";
import { ReceiveScreen } from "./screens/ReceiveScreen";
import { SettingsScreen } from "./screens/SettingsScreen";

const NAV: Array<{ id: ViewId; label: string; key: string }> = [
  { id: "send", label: "发送", key: "1" },
  { id: "receive", label: "接收", key: "2" },
  { id: "settings", label: "设置", key: "3" },
];

export default function App() {
  const view = useAppStore((s) => s.view);
  const setView = useAppStore((s) => s.setView);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const hit = NAV.find((n) => n.key === e.key);
      if (hit) setView(hit.id);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [setView]);

  return (
    <div className="flex h-screen">
      <nav className="w-48 shrink-0 border-r border-[var(--color-border)] p-4" aria-label="主导航">
        <div className="mb-4 text-lg font-bold" style={{ fontFamily: "var(--font-display)" }}>
          AEROFOLD
        </div>
        {NAV.map((n) => (
          <button
            key={n.id}
            data-view={n.id}
            onClick={() => setView(n.id)}
            aria-current={view === n.id ? "page" : undefined}
            className={`mb-1 block w-full rounded px-3 py-2 text-left ${
              view === n.id ? "af-panel font-semibold" : "hover:bg-[var(--color-bg-muted)]"
            }`}
          >
            {n.label}
          </button>
        ))}
      </nav>
      <main className="flex-1 overflow-auto p-8">
        {view === "send" && <SendScreen />}
        {view === "receive" && <ReceiveScreen />}
        {view === "settings" && <SettingsScreen />}
      </main>
    </div>
  );
}
```

6. 验证：
   - T4-A1：`grep -rEn "#[0-9a-fA-F]{3,8}\b" client/src --include=*.tsx` → 退出码 1（零命中；ts(x) 内不得出现十六进制色）。
   - T4-A2：`grep -rn "KPI" client/src --include=*.tsx` → 退出码 1；三屏内不出现任何 KPI 数值卡（KI-003 污染防护）。
   - T4-A3：`grep -c "useAppStore" client/src/App.tsx` → 输出 `3`（BRE 计数；import 行 + view + setView 三行命中）。
   - T4-A4：`grep -c "FixedKeySlotTable\|槽位" client/src/screens/ReceiveScreen.tsx` → ≥1 即过（5 槽位在位）；`grep -o "槽位" client/src/screens/ReceiveScreen.tsx | wc -l` → ≥5。
   - T4-A5：`cd client && npm run build && npm run lint` → 两命令退出码均 0。
7. commit：`git add client/src`；message `feat(ui): U-UI-01 T4 三屏骨架（发送/接收/设置，tokens 语义类消费）`。

### T5 壳启动 + 三屏静态渲染实录（纯验证，零 commit）

画像: 性质=操作; 难度=集成; 领域词=[tauri-dev,ffmpeg,gdigrab]

前置检查：
- WebView2：`reg query "HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" /v pv` → 有 `pv` 值即在位；**缺席 = 停止点**：不做录证、状态保持 in_progress、上报用户（不得自装系统组件）。

步骤：
1. `mkdir -p .campaign/evidence/ui/shots`（ffmpeg 不自建目录）；随后以后台任务启动 dev（ZCode Bash 的 run_in_background）：`cd client && npm run tauri dev`（首次 Rust 编译给足 600s）。
2. 轮询窗口（最多 300s，每 5s 一次），轮询与记录分两步（`\$` 为 bash 转义，照抄）：
   ```
   for i in $(seq 1 60); do powershell -NoProfile -Command "Get-Process | Where-Object { \$_.MainWindowTitle -eq 'AeroFold' } | Select-Object -First 1 Id,ProcessName" | grep -q . && break; sleep 5; done
   ```
   然后单独记录一次输出（壳启动实录素材，连同 dev 日志尾 20 行）：
   `powershell -NoProfile -Command "Get-Process | Where-Object { \$_.MainWindowTitle -eq 'AeroFold' } | Select-Object -First 1 Id,ProcessName"` → 非空行 = 壳已启动。
3. 三屏截图（gdigrab 按窗口标题抓取，免坐标计算）。
   对 `1`、`2`、`3` 依次执行（Add-Type 与前置窗口、按键在同一命令内；照抄含转义）：
   ```
   powershell -NoProfile -Command "Add-Type -AssemblyName System.Windows.Forms; (New-Object -ComObject WScript.Shell).AppActivate('AeroFold') | Out-Null; Start-Sleep -Milliseconds 500; [System.Windows.Forms.SendKeys]::SendWait('1')"
   ```
   等 2s 后抓帧：
   ```
   ffmpeg -y -f gdigrab -framerate 2 -i title=AeroFold -frames:v 1 .campaign/evidence/ui/shots/u01-screen-send.png
   ```
   `2`→`u01-screen-receive.png`，`3`→`u01-screen-settings.png`（SendWait 键与文件名同步替换）。结束后对窗口 AppActivate 后 `SendWait('%{F4}')` 退出，或终止后台任务。
   **fallback（title 抓取失败时）**：前台化后全屏抓 `-i desktop`，在实录中注明「全屏帧」；再败 = 上报，记录 dev server `http://localhost:5173` 三视图浏览器截图替代（差异如实注明，ruling 披露）。
4. 写证据 `.campaign/evidence/ui/u01-shell-three-screens.md`（gate 件），必含小节：①壳启动实录（命令、窗口进程输出、日志尾）②三屏渲染实录（三张截图相对路径 `shots/u01-screen-*.png` + 每屏静态内容核对清单：发送=拖拽区/密钥框/离线卡+原因；接收=临时密钥卡/5 槽位表/白名单空态/暂停条；设置=三主题/镜像缓存/自动刷新/服务器地址）③断言复核表（T1-A1…T4-A5 逐条命令+实际输出+判定）④环境实测（node/cargo 版本、构建耗时）。
5. 验证：
   - T5-A1：三张 png 存在且 `-size +5k`（`find .campaign/evidence/ui/shots -name "u01-screen-*.png" -size +5k | wc -l` → `3`）。
   - T5-A2：`test -s .campaign/evidence/ui/u01-shell-three-screens.md && echo EVIDENCE-OK` → 输出 `EVIDENCE-OK`。

## 执行编排预分配

coding 主导 plan（ENGINE = caliber:coder dispatch）→ 免产预分配表（plan-drafting 规则）；审查席 = 编排者独立复核（≠执行者上下文），复核 = 重跑 T1-A1/T2-A1/T3-A2/T4-A1/A3/A5 + diff 审阅。

## 风险登记

| ID | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 | 最新 major（TS7/Vite8/ESLint10）生态摩擦 | T1 构建红 | 可逆 | 已钉 ts ~5.9.3（peer 实测 <6.1.0）、eslint ^9.39.5；npm install/build 连续失败 ×2 → 降级对（vite ^7 + plugin-react ^5，实测存在）并记 ruling |
| R2 | tauri 首次 cargo 构建超 10 分钟/网络抖动 | T3/T5 时长 | 可逆 | timeout 600s、重试 ×1；仍败上报 |
| R3 | WebView2 运行时缺席（Win10 19043） | T5 无法启动 | 不可自修 | **停止点**：保持 in_progress 上报（装系统组件须用户裁定） |
| R4 | ffmpeg `title=AeroFold` 抓不到帧 | T5 录证降级 | 可逆 | fallback 全屏帧→浏览器截图，逐级注明差异并记 ruling |
| R5 | npm registry 网络 | T1 | 可逆 | 重试 ×2 → 上报 |
| R6 | 断言假绿（learnings 陷阱 B/D） | 验证可信度 | — | 全 plan 断言：BRE 计数不用 `-E` 裸竖线；`$VAR` 不跨命令；路径含空格加引号 |

## 技能消费裁定

routing.yaml 缺席（实测 2026-09-25）→ 工序 4 Phase 2 按规则跳过，报告留痕。编排者裁定：本 plan 全部任务为确定性文件创建 + 命令执行，无外部领域组件需预绑定；执行引擎 = caliber:coder dispatch，审查席 = 编排者独立复核。彩排（Phase 1 confusion-hunt）2026-09-25 完成：四类困惑点（check-ignore 输出行为、CWD 未钉、T5 漏 mkdir、Windows 图标资源、字面/.map 断言耦合、commit 形式、token 存在性无断言等）已全部回写修复，无未决项。

## 停止点委托备案

用户 2026-09-25 指令「开工之后不要停下来等我决策」：可逆偏离（如 R1 降级、R4 fallback）按本 plan 处置表执行并记 ruling；仅 R3 类（装系统组件/不可逆）保持暂停上报。
