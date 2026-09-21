# AeroFold 前端交接说明书

> **收编状态（2026-09-21）**：本文件是设计侧交接说明，**含收编勘误**——原文保留，凡与 SRS / API 契约冲突处以勘误与 `docs/adr/ADR-0001-ui-contract-alignment.md` 为准。勘误见文内 `> 【收编勘误】`。

> 交付物 · 面向 macOS/Windows 桌面端前端实现
> 技术栈（需求文档 §4.3 / 附录）：Tauri 2 + Rust 本地 Agent + **React Web UI（单一代码库）**
> 视觉风格锁定：**NHSUK 蓝白**（见 `design-tokens.css` / `.json`）
> 参照原型：`hifi.html`（高保真，含全部 mock 数据）；`index.html`（线框）

---

## 0. 交接物清单

| 文件 | 作用 | 谁用 |
|---|---|---|
| `hifi.html` | 活的设计参照（结构与视觉的最终形态，含内联 mock） | 前端对照 |
| `design-tokens.css` | 视觉契约：组件禁止写死色值，只引用语义 token | 前端主题层 |
| `design-tokens.json` | 同上，供 Style Dictionary / Tailwind 转换 | 工程化 |
| `state-data-contract.md` | **状态机 ↔ REST/WS 数据契约**（实现命脉） | 前端 + 后端 + 测试 |
| 本文件 | 组件树、交互六态、无障碍、目录结构 | 前端 + 测试 |

> ⚠️ `hifi.html` 是**静态原型不是生产代码**：数据写死、无状态管理、无真实 IPC。前端应据此重建 React 组件，不要直接搬运。

---

## 1. 应用架构与角色模型

三端是**同一套 React Web UI 按角色裁剪导航**，底层共用连接管理器与传输引擎（需求 C5/§5.1）。

- **发送端 Sender**：本机生成设备密钥对（Ed25519），向服务端注册。功能面：发送 / 传输 / 链路体检 / 传输历史 / 设置。
- **接收端 Receiver**：常驻后台 Agent + 托盘，掌管密钥槽位、白名单、收件箱。**须保持在线**（C3：发送端必须看到接收端在线才能发）。
- **云端管理端 Cloud Console**：运营看板（FR-7.3），独立部署，非桌面壳。

UI 载体：Tauri WebView（`wry`）加载本地 React；也可用系统浏览器打开同一 UI（`localhost` Agent HTTP 服务）。首启用引导页选角色，可后续在设置改。

### 建议目录结构
```
src/
  tokens/            design-tokens.css（从交付物拷入，勿改值）
  lib/
    transport/       Rust 引擎的 Tauri command/event 客户端封装
    state/           会话状态机（xstate 或 reducer）
    api/             REST（§6.5）+ WebSocket（§6.6）客户端
  components/
    ui/              Button Badge Card Table Switch Dialog …（消费 token）
    sender/ receiver/ cloud/ onboarding/
  App.tsx            按角色装配侧导航 + 子页
```

> 【收编勘误】上文 `state/` 的「xstate 或 reducer」不采纳——状态管理以 SRS §6.7 为准，用 **Zustand**（ADR-0001 D3）。

---

## 2. 组件清单（data-component 已埋点在原型里）

### 发送端
| 组件 | 关键 props / 数据 | 需求锚点 |
|---|---|---|
| `FileDropZone` | 拖拽/点选，≤9 文件，超限拒绝 | FR-4.1~4.3 |
| `FileManifestTable` | name/size/type，单移除/全清，汇总 | FR-4.4/4.5 |
| `KeyInput` | 密钥/分享链接粘贴校验 | FR-4.6 |
| `ReceiverStatusCard` | 对端设备/平台/**在线态** | FR-4.6a/4.6b |
| `LinkCheckButton` | 对端离线置灰 | FR-9.1/9.2 |
| `PreFlightPanel` | 密钥/在线/体检三项门控 | FR-9 |
| `SessionCard` | 进度/速率/ETA/**链路类型+是否占服务端带宽** | FR-8.7/FR-4.8 |
| `DegradationNarrative` | 因果链文案（非状态词） | FR-10.10 |
| `AwaitingConsentDialog` | <门槛时三选：继续/取消/严格直连 | FR-10.4 |
| `LinkCheckReport` | 四项结论+路径表+衰减曲线 | FR-9.9 |
| `MirrorCacheSetting` | 镜像备份缓存路径（**新增隐式项**） | — |

### 接收端
| 组件 | 关键点 | 需求锚点 |
|---|---|---|
| `TempKeyCard` | 倒计时环+**自动刷新开关**+手动刷新(旧密钥立即失效) | FR-3.6 / C1 |
| `FixedKeySlotTable` | **5 槽位**，右列启用/禁用开关+更换；暂存区手动放入 | C2 |
| `AllowlistTable` | 设备指纹登记/移除/降级说明 | FR-3.11 |
| `PauseReceivingBar` | 暂停即全部密钥失效 | FR-3.9 |
| `IncomingConfirmDialog` | 发送方/IP/文件清单/总大小/记住设备 | FR-5.2 |
| `PartResidualsTable` | `.part` 保留期倒计时/清理二次确认 | FR-5.9/6.16 |
| `WebVariant` | 浏览器降级变体：顶置"必然走中继"限制告警 | Q6 |

---

## 3. 交互六态（每个组件必须实现）

default / hover / focus-visible（3px 蓝环）/ active / **selected** / disabled；列表类补 loading / empty / error / success。

- **禁用不可只靠灰**：发送按钮离线置灰须同时显示"离线原因 + 上线后提醒我"（FR-4.6b/4.6c）。
- **门控防竞态**：点"发送"时服务端二次校验在线，返回 `409 RECEIVER_OFFLINE` → UI 回退置灰（FR-4.6c）。
- **降级/回切可见**：`connecting`→"正在尝试直连…"→`已建立直连(62Mbps)`；降级走因果链文案（§5.3 步骤7）。

---

## 4. 无障碍（需求 §5.3 + 高保真已实现）

> 【收编勘误】上文引用「需求 §5.3」有误：SRS §5.3 是「关键流程」，**SRS 全文无无障碍需求**。无障碍已作为新需求补入 NFR-6.2（ADR-0001 D4）。

- 状态用**颜色 + 形状双通道**：在线=绿实心点、离线=空心、未决=半分点；不得只靠颜色。
- 全局 `:focus-visible` 3px `--color-focus-ring`；弹窗焦点陷阱 + Esc 关闭 + 破坏性操作二次确认。
- `prefers-reduced-motion` 下禁用过渡。
- 文本对比满足 WCAG AA（NHS 蓝白天然满足）。
- 图表（衰减曲线）带 `role="img"` + `aria-label` 数值摘要。
- 触摸目标：主按钮桌面优先，触屏端补到 44px。

---

## 5. 关键交互文案（保持"诚实优先于好看" FR-9.14）

- 体检是**先验非保证**：报告须带"传输中持续测速，实测低于预测 60% 自动重择优"声明（NFR-2.10）。
- 中继不达标不得静默：介于门槛(5Mbps)与绝对下限(1Mbps)间必弹 `AwaitingConsentDialog`，展示预计耗时 + 服务端带宽占用（FR-10.4）。
- 浏览器模式必显限制告警"无法 P2P、占用服务端带宽、无断点续传"（Q6）。

---

## 6. 联调准备

- 后端接口/事件见 `state-data-contract.md`；本地 mock 建议用 Tauri event 或 MSW。
- 端到端加密、QUIC 打洞、路径切换均在 Rust 引擎层，UI 只消费**状态与实测速率**，不感知打洞细节（§5.2 组件职责）。
- 断点续传权威方是接收端，UI 恢复态绑定 `resume.state`（流程 C）。
