import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import "./app.css";

// demo 模式（U-UI-03 T5）：?demo=N 时动态加载剧本；非 demo 路径零自动动作。
// 无 .ts 后缀：moduleResolution bundler 下 tsc 可解析，且过 T5-A1 的 grep。
const demo = new URLSearchParams(location.search).get("demo");
if (demo) import("./demo/demoRun").then((m) => m.run(demo));

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
