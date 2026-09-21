# -*- coding: utf-8 -*-
"""把 AeroFold 方案 Markdown 渲染为带样式与矢量图的单文件 HTML 报告。"""
import re, io, os

BASE = r"C:\Users\Administrator\WorkBuddy\2026-09-20-19-14-14"
MD = os.path.join(BASE, "AeroFold-需求规格与技术架构方案.md")
OUT = os.path.join(BASE, "AeroFold-需求规格与技术架构报告.html")

# ------------------------------------------------------------------ SVG 素材
SVG_LADDER = """
<figure>
<svg viewBox="0 0 1080 500" xmlns="http://www.w3.org/2000/svg" font-family="-apple-system,Segoe UI,PingFang SC,Microsoft YaHei,sans-serif">
  <defs><marker id="lm" markerWidth="9" markerHeight="9" refX="7" refY="3.2" orient="auto"><path d="M0,0 L7,3.2 L0,6.4 z" fill="#0f766e"/></marker></defs>
  <text x="540" y="30" text-anchor="middle" font-size="17" font-weight="800" fill="#1f2328">图 1 · 连接建立：并行候选竞速 + 双门槛验收（可达 且 达标）</text>

  <text x="48" y="64" font-size="12.5" font-weight="700" fill="#0f766e">阶段 1 · 并行候选竞速（同时探测，先通先用；总预算 10 s，IPv6 短探测不占该预算）</text>

  <rect x="48" y="76" width="190" height="76" rx="8" fill="#effaf7" stroke="#c7ece4"/>
  <text x="143" y="98" text-anchor="middle" font-size="12.5" font-weight="700" fill="#1f2328">P1 局域网直连</text>
  <text x="143" y="118" text-anchor="middle" font-size="11" fill="#3d444d">同网段 mDNS 发现</text>
  <text x="143" y="136" text-anchor="middle" font-size="11" font-weight="700" fill="#15803d">&lt; 1 s · 带宽 0</text>

  <rect x="253" y="76" width="190" height="76" rx="8" fill="#dff5ef" stroke="#0f766e" stroke-width="1.6"/>
  <text x="348" y="96" text-anchor="middle" font-size="12.5" font-weight="700" fill="#0f766e">P2 IPv4 UDP 打洞</text>
  <text x="348" y="112" text-anchor="middle" font-size="10.5" font-weight="700" fill="#0f766e">★ 核心保底路径</text>
  <text x="348" y="130" text-anchor="middle" font-size="11" fill="#3d444d">NAT1/2/3 合计 89%</text>
  <text x="348" y="146" text-anchor="middle" font-size="11" font-weight="700" fill="#15803d">1–3 s · 带宽 0</text>

  <rect x="458" y="76" width="190" height="76" rx="8" fill="#fff7ed" stroke="#fed7aa"/>
  <text x="553" y="98" text-anchor="middle" font-size="12.5" font-weight="700" fill="#1f2328">P3 IPv4 TCP 打洞</text>
  <text x="553" y="118" text-anchor="middle" font-size="11" fill="#3d444d">UDP 被封时启用</text>
  <text x="553" y="136" text-anchor="middle" font-size="11" font-weight="700" fill="#15803d">3–10 s · 带宽 0</text>

  <rect x="663" y="76" width="190" height="76" rx="8" fill="#f8fafc" stroke="#d0d7de" stroke-dasharray="4 3"/>
  <text x="758" y="96" text-anchor="middle" font-size="12.5" font-weight="700" fill="#656d76">P4 IPv6 直连</text>
  <text x="758" y="112" text-anchor="middle" font-size="10.5" fill="#656d76">机会性 · 非一等形态</text>
  <text x="758" y="130" text-anchor="middle" font-size="11" fill="#3d444d">800 ms 可达性裁决</text>
  <text x="758" y="146" text-anchor="middle" font-size="11" fill="#656d76">双端可达概率低（C6）</text>

  <rect x="868" y="76" width="164" height="76" rx="8" fill="#f5f3ff" stroke="#ddd6fe"/>
  <text x="950" y="98" text-anchor="middle" font-size="12.5" font-weight="700" fill="#1f2328">P5 中继候选池</text>
  <text x="950" y="118" text-anchor="middle" font-size="11" fill="#3d444d">2–3 节点并行短探</text>
  <text x="950" y="136" text-anchor="middle" font-size="11" font-weight="700" fill="#b45309">带宽 2× 数据量</text>

  <text x="48" y="186" font-size="12.5" font-weight="700" fill="#0b6bcb">阶段 2 · 双门槛验收：任何进入数据面的路径都必须同时满足两个条件（门槛 ② 为 C8 新增）</text>

  <rect x="48" y="198" width="300" height="62" rx="8" fill="#eef5fd" stroke="#cfe2f8"/>
  <text x="198" y="222" text-anchor="middle" font-size="12.5" font-weight="700" fill="#0b6bcb">门槛 ① 可达 Reachable</text>
  <text x="198" y="244" text-anchor="middle" font-size="11" fill="#3d444d">连通性检查通过（paced，Ta ≈ 50 ms）</text>

  <line x1="356" y1="229" x2="376" y2="229" stroke="#0f766e" stroke-width="1.6" marker-end="url(#lm)"/>

  <rect x="384" y="198" width="320" height="62" rx="8" fill="#eef5fd" stroke="#cfe2f8"/>
  <text x="544" y="222" text-anchor="middle" font-size="12.5" font-weight="700" fill="#0b6bcb">门槛 ② 达标 Up to Standard</text>
  <text x="544" y="244" text-anchor="middle" font-size="11" fill="#3d444d">实测吞吐 ≥ 保底门槛（中继默认 5 Mbps）</text>

  <line x1="712" y1="229" x2="732" y2="229" stroke="#0f766e" stroke-width="1.6" marker-end="url(#lm)"/>

  <rect x="740" y="198" width="292" height="62" rx="8" fill="#effaf7" stroke="#c7ece4"/>
  <text x="886" y="222" text-anchor="middle" font-size="12.5" font-weight="700" fill="#15803d">→ 进入分片传输</text>
  <text x="886" y="244" text-anchor="middle" font-size="11" fill="#3d444d">UI 标注链路类型与是否占用服务端带宽</text>

  <rect x="48" y="280" width="984" height="76" rx="8" fill="#fef2f2" stroke="#fecaca"/>
  <text x="76" y="304" font-size="12.5" font-weight="700" fill="#b91c1c">门槛 ② 未通过 → 走「回退路径速率验收与降级链」（详见图 3）</text>
  <text x="76" y="326" font-size="11.5" fill="#3d444d">直连全部失败时中继是唯一路径，「择优」退化为「无选择」——因此中继必须自己接受速率验收：短探（≤3 节点）→ 5 s 验收 → 未达门槛换节点 → 端口轮换重试直连 → 仍不达标则弹窗由用户决定。</text>
  <text x="76" y="346" font-size="11.5" font-weight="700" fill="#b91c1c">⚠ 关键差异：RTC 可以「降码率保连接」，文件传输不能——字节数固定，只能用「换路径」保住速率。因此路径速率必须已知。</text>

  <rect x="48" y="370" width="984" height="112" rx="8" fill="#fff7ed" stroke="#fed7aa"/>
  <text x="76" y="394" font-size="12.5" font-weight="700" fill="#b45309">为何必须实测择优，而不能「默认直连优先」或「IPv6 优先」</text>
  <text x="76" y="416" font-size="11.5" fill="#3d444d">① 部分宽带对「P2P 直连 UDP」施加 QoS 限速（电信实测 2.8–3.2 Mbps），而「连接服务器的 UDP」不受限 → 直连可能反而不如中继；</text>
  <text x="76" y="436" font-size="11.5" fill="#3d444d">② 家庭 IPv6 长期「只出不进」（运营商集控光猫入站防火墙默认 Deny，超管密码普遍不可得）→ 按「有地址」采信会白等超时；</text>
  <text x="76" y="456" font-size="11.5" fill="#3d444d">③ 决策依据只能是实测：score = f(实测吞吐, RTT, 中继成本惩罚) → 取最优；运行中每 5 s 持续校正。</text>
</svg>
<figcaption>候选路径<b>并行竞速而非串行逐级尝试</b>：串行会在大概率不可达的路径上白耗预算，也做不到真正的择优。IPv4 打洞（P2/P3）是核心保底路径，IPv6（P4）为机会性候选（C6），中继（P5）为可用性与性能双兜底。<b>任何路径进入数据面都必须同时通过「可达」与「达标」两个门槛</b>——v0.4 只验收了前者，C8 补上了后者（见图 3）。</figcaption>
</figure>
"""

SVG_ARCH = """
<figure>
<svg viewBox="0 0 1080 790" xmlns="http://www.w3.org/2000/svg" font-family="-apple-system,Segoe UI,PingFang SC,Microsoft YaHei,sans-serif">
  <defs>
    <marker id="ar" markerWidth="9" markerHeight="9" refX="7" refY="3.2" orient="auto"><path d="M0,0 L7,3.2 L0,6.4 z" fill="#0b6bcb"/></marker>
    <marker id="ar2" markerWidth="9" markerHeight="9" refX="7" refY="3.2" orient="auto"><path d="M0,0 L7,3.2 L0,6.4 z" fill="#0f766e"/></marker>
    <marker id="ar3" markerWidth="9" markerHeight="9" refX="7" refY="3.2" orient="auto"><path d="M0,0 L7,3.2 L0,6.4 z" fill="#6d28d9"/></marker>
  </defs>
  <text x="540" y="34" text-anchor="middle" font-size="17" font-weight="800" fill="#1f2328">图 6 · AeroFold 总体架构（P2P 直连优先 · 服务端不在数据路径上）</text>

  <rect x="24" y="62" width="300" height="558" rx="12" fill="#eef5fd" stroke="#cfe2f8"/>
  <rect x="352" y="62" width="376" height="558" rx="12" fill="#f5f3ff" stroke="#ddd6fe"/>
  <rect x="756" y="62" width="300" height="558" rx="12" fill="#effaf7" stroke="#c7ece4"/>
  <text x="174" y="90" text-anchor="middle" font-size="14.5" font-weight="700" fill="#0b6bcb">发送端 · macOS / Win10</text>
  <text x="540" y="90" text-anchor="middle" font-size="14.5" font-weight="700" fill="#6d28d9">AeroFold Cloud · 无状态 · 零文件存储</text>
  <text x="906" y="90" text-anchor="middle" font-size="14.5" font-weight="700" fill="#0f766e">接收端 · macOS / Win10</text>

  <rect x="48" y="112" width="252" height="76" rx="8" fill="#ffffff" stroke="#0b6bcb" stroke-width="1.6"/>
  <text x="174" y="142" text-anchor="middle" font-size="13.5" font-weight="700" fill="#1f2328">Web UI（React）</text>
  <text x="174" y="163" text-anchor="middle" font-size="11.5" fill="#656d76">文件清单 ≤9 · 密钥输入 · 进度</text>
  <text x="174" y="180" text-anchor="middle" font-size="11.5" fill="#656d76">链路类型与实测速率</text>

  <rect x="48" y="208" width="252" height="76" rx="8" fill="#ffffff" stroke="#0b6bcb" stroke-width="1.6"/>
  <text x="174" y="238" text-anchor="middle" font-size="13.5" font-weight="700" fill="#1f2328">本地 Agent（常驻托盘）</text>
  <text x="174" y="259" text-anchor="middle" font-size="11.5" fill="#656d76">127.0.0.1 HTTP + WS</text>
  <text x="174" y="276" text-anchor="middle" font-size="11.5" fill="#656d76">配置 / 历史 / 系统通知</text>

  <rect x="48" y="300" width="252" height="76" rx="8" fill="#ffffff" stroke="#0b6bcb" stroke-width="1.6"/>
  <text x="174" y="330" text-anchor="middle" font-size="13.5" font-weight="700" fill="#1f2328">Rust 传输引擎</text>
  <text x="174" y="351" text-anchor="middle" font-size="11.5" fill="#656d76">分片 · 并发 · 断点状态</text>
  <text x="174" y="368" text-anchor="middle" font-size="11.5" fill="#656d76">seek 读取 · BLAKE3 校验</text>

  <rect x="48" y="396" width="252" height="88" rx="8" fill="#ffffff" stroke="#0f766e" stroke-width="2"/>
  <text x="174" y="424" text-anchor="middle" font-size="13.5" font-weight="700" fill="#0f766e">连接管理器（C5 新增）</text>
  <text x="174" y="445" text-anchor="middle" font-size="11.5" fill="#656d76">STUN · 打洞 · 端口预测</text>
  <text x="174" y="462" text-anchor="middle" font-size="11.5" fill="#656d76">候选交换 · 保活 · 路径切换</text>
  <text x="174" y="479" text-anchor="middle" font-size="11.5" fill="#656d76">多路径吞吐探测与择优</text>

  <rect x="48" y="504" width="252" height="76" rx="8" fill="#fff7ed" stroke="#fed7aa"/>
  <text x="174" y="532" text-anchor="middle" font-size="12.5" font-weight="700" fill="#b45309">本地 SQLite</text>
  <text x="174" y="552" text-anchor="middle" font-size="11.5" fill="#656d76">会话 / 已确认分片位图</text>
  <text x="174" y="569" text-anchor="middle" font-size="11.5" fill="#656d76">崩溃后可恢复</text>

  <rect x="376" y="112" width="156" height="84" rx="8" fill="#ffffff" stroke="#6d28d9" stroke-width="1.6"/>
  <text x="454" y="139" text-anchor="middle" font-size="12.5" font-weight="700" fill="#1f2328">信令服务</text>
  <text x="454" y="159" text-anchor="middle" font-size="11" fill="#656d76">WebSocket</text>
  <text x="454" y="176" text-anchor="middle" font-size="11" fill="#6d28d9">候选地址交换</text>

  <rect x="548" y="112" width="156" height="84" rx="8" fill="#ffffff" stroke="#6d28d9" stroke-width="1.6"/>
  <text x="626" y="139" text-anchor="middle" font-size="12.5" font-weight="700" fill="#1f2328">配对 / 密钥服务</text>
  <text x="626" y="159" text-anchor="middle" font-size="11" fill="#656d76">Argon2id · 白名单</text>
  <text x="626" y="176" text-anchor="middle" font-size="11" fill="#656d76">TTL · 轮换 · 限流</text>

  <rect x="376" y="212" width="328" height="64" rx="8" fill="#f5f3ff" stroke="#6d28d9" stroke-width="2"/>
  <text x="540" y="239" text-anchor="middle" font-size="13" font-weight="700" fill="#6d28d9">反向代理 + TLS（Caddy · ACME）</text>
  <text x="540" y="260" text-anchor="middle" font-size="11" fill="#656d76">所有控制面连接的统一入口 · HTTP/3 就绪</text>

  <rect x="376" y="292" width="156" height="76" rx="8" fill="#ffffff" stroke="#6d28d9" stroke-width="1.6"/>
  <text x="454" y="320" text-anchor="middle" font-size="12.5" font-weight="700" fill="#1f2328">在线状态 Presence</text>
  <text x="454" y="340" text-anchor="middle" font-size="11" fill="#656d76">心跳 15s · 45s 判离线</text>
  <text x="454" y="357" text-anchor="middle" font-size="11" fill="#656d76">门控「发送」按钮</text>

  <rect x="548" y="292" width="156" height="76" rx="8" fill="#ffffff" stroke="#0f766e" stroke-width="1.6"/>
  <text x="626" y="320" text-anchor="middle" font-size="12.5" font-weight="700" fill="#0f766e">STUN 服务</text>
  <text x="626" y="340" text-anchor="middle" font-size="11" fill="#656d76">反射地址 / NAT 类型</text>
  <text x="626" y="357" text-anchor="middle" font-size="11" fill="#656d76">不转发任何数据</text>

  <rect x="376" y="384" width="328" height="68" rx="8" fill="#ffffff" stroke="#6d28d9" stroke-width="1.8" stroke-dasharray="6 4"/>
  <text x="540" y="410" text-anchor="middle" font-size="13" font-weight="700" fill="#6d28d9">中继服务（兜底 · 约 10–15% 会话）</text>
  <text x="540" y="431" text-anchor="middle" font-size="11" fill="#656d76">无状态加密报文转发 · 不解密 · 不落盘 · 不解析业务语义</text>

  <rect x="376" y="468" width="156" height="64" rx="8" fill="#ffffff" stroke="#6d28d9" stroke-width="1.6"/>
  <text x="454" y="495" text-anchor="middle" font-size="12.5" font-weight="700" fill="#1f2328">PostgreSQL</text>
  <text x="454" y="515" text-anchor="middle" font-size="11" fill="#656d76">设备/密钥/白名单/会话元数据</text>

  <rect x="548" y="468" width="156" height="64" rx="8" fill="#ffffff" stroke="#6d28d9" stroke-width="1.6"/>
  <text x="626" y="495" text-anchor="middle" font-size="12.5" font-weight="700" fill="#1f2328">Redis</text>
  <text x="626" y="515" text-anchor="middle" font-size="11" fill="#656d76">在线状态 / TTL / 中继配额</text>

  <rect x="376" y="548" width="328" height="56" rx="8" fill="#f5f3ff" stroke="#c4b5fd"/>
  <text x="540" y="572" text-anchor="middle" font-size="12" font-weight="700" fill="#6d28d9">服务端不在常规数据路径上</text>
  <text x="540" y="592" text-anchor="middle" font-size="11" fill="#656d76">零文件存储 · 断点权威真源在接收端本地</text>

  <rect x="780" y="112" width="252" height="76" rx="8" fill="#ffffff" stroke="#0f766e" stroke-width="1.6"/>
  <text x="906" y="142" text-anchor="middle" font-size="13.5" font-weight="700" fill="#1f2328">Web UI（React）</text>
  <text x="906" y="163" text-anchor="middle" font-size="11.5" fill="#656d76">确认弹窗 · 进度 · 历史</text>
  <text x="906" y="180" text-anchor="middle" font-size="11.5" fill="#656d76">链路类型与实测速率</text>

  <rect x="780" y="208" width="252" height="76" rx="8" fill="#ffffff" stroke="#0f766e" stroke-width="1.6"/>
  <text x="906" y="238" text-anchor="middle" font-size="13.5" font-weight="700" fill="#1f2328">本地 Agent（常驻托盘）</text>
  <text x="906" y="259" text-anchor="middle" font-size="11.5" fill="#656d76">系统通知 · 开机自启 · 单实例</text>
  <text x="906" y="276" text-anchor="middle" font-size="11.5" fill="#656d76">127.0.0.1 HTTP + WS</text>

  <rect x="780" y="300" width="252" height="76" rx="8" fill="#ffffff" stroke="#0f766e" stroke-width="1.6"/>
  <text x="906" y="330" text-anchor="middle" font-size="13.5" font-weight="700" fill="#1f2328">Rust 接收引擎</text>
  <text x="906" y="351" text-anchor="middle" font-size="11.5" fill="#656d76">seek 定位写入 · 稀疏位图</text>
  <text x="906" y="368" text-anchor="middle" font-size="11.5" fill="#656d76">临时文件 + 原子改名</text>

  <rect x="780" y="396" width="252" height="88" rx="8" fill="#ffffff" stroke="#0f766e" stroke-width="2"/>
  <text x="906" y="424" text-anchor="middle" font-size="13.5" font-weight="700" fill="#0f766e">连接管理器（C5 新增）</text>
  <text x="906" y="445" text-anchor="middle" font-size="11.5" fill="#656d76">接收打洞连接 · 候选地址</text>
  <text x="906" y="462" text-anchor="middle" font-size="11.5" fill="#656d76">位图上报考知 · NAT 保活</text>
  <text x="906" y="479" text-anchor="middle" font-size="11.5" fill="#656d76">与发送端同一套打洞栈</text>

  <rect x="780" y="504" width="252" height="76" rx="8" fill="#fff7ed" stroke="#fed7aa"/>
  <text x="906" y="532" text-anchor="middle" font-size="12.5" font-weight="700" fill="#b45309">目标目录 + 本地 SQLite</text>
  <text x="906" y="552" text-anchor="middle" font-size="11.5" fill="#656d76">~/Downloads/AeroFold</text>
  <text x="906" y="569" text-anchor="middle" font-size="11.5" fill="#656d76">连续落盘偏移 + 分片位图（权威）</text>

  <line x1="300" y1="246" x2="372" y2="246" stroke="#0b6bcb" stroke-width="1.8" marker-end="url(#ar)"/>
  <text x="336" y="236" text-anchor="middle" font-size="10" font-weight="700" fill="#0b6bcb">WSS 信令</text>
  <line x1="780" y1="246" x2="708" y2="246" stroke="#0f766e" stroke-width="1.8" marker-end="url(#ar2)"/>
  <text x="744" y="236" text-anchor="middle" font-size="10" font-weight="700" fill="#0f766e">WSS 事件</text>

  <line x1="300" y1="430" x2="372" y2="414" stroke="#6d28d9" stroke-width="1.6" stroke-dasharray="5 4" marker-end="url(#ar3)"/>
  <text x="336" y="404" text-anchor="middle" font-size="10" font-weight="700" fill="#6d28d9">② 兜底</text>
  <line x1="708" y1="414" x2="776" y2="430" stroke="#6d28d9" stroke-width="1.6" stroke-dasharray="5 4" marker-end="url(#ar3)"/>
  <text x="744" y="404" text-anchor="middle" font-size="10" font-weight="700" fill="#6d28d9">10–15%</text>

  <path d="M300 440 C 340 800, 740 800, 780 440" stroke="#0f766e" stroke-width="4" fill="none" opacity="0.85"/>
  <path d="M300 440 L 336 440" stroke="#0f766e" stroke-width="4" fill="none"/>
  <path d="M744 440 L 780 440" stroke="#0f766e" stroke-width="4" fill="none"/>
  <rect x="214" y="668" width="652" height="60" rx="8" fill="#eef5fd" stroke="#cfe2f8"/>
  <text x="540" y="692" text-anchor="middle" font-size="12.5" font-weight="700" fill="#0b6bcb">① 直连数据面 · QUIC over UDP · 局域网 / IPv6 / 打洞</text>
  <text x="540" y="712" text-anchor="middle" font-size="11.5" fill="#3d444d">约 85% 的会话 · 数据不经服务器 · 端到端加密由 TLS 1.3 天然提供</text>
</svg>
<figcaption>发送端与接收端结构对称：均由本地常驻 Agent 承载文件系统操作，Web UI 仅作展示与交互层。C5 为两端各新增一个<b>连接管理器</b>，负责 STUN、打洞、多路径吞吐探测与择优。<b>云端已不在常规数据路径上</b>——只承担信令、在线状态、配对授权、STUN 与兜底中继；中继为无状态加密报文转发，仅约 10–15% 的会话使用。断点续传的权威状态落在接收端本地。</figcaption>
</figure>
"""

SVG_STATE = """
<figure>
<svg viewBox="0 0 1080 580" xmlns="http://www.w3.org/2000/svg" font-family="-apple-system,Segoe UI,PingFang SC,Microsoft YaHei,sans-serif">
  <defs><marker id="sm" markerWidth="9" markerHeight="9" refX="7" refY="3.2" orient="auto"><path d="M0,0 L7,3.2 L0,6.4 z" fill="#656d76"/></marker></defs>
  <text x="540" y="34" text-anchor="middle" font-size="17" font-weight="800" fill="#1f2328">图 7 · 传输会话状态机</text>

  <circle cx="64" cy="120" r="9" fill="#1f2328"/>
  <line x1="73" y1="120" x2="106" y2="120" stroke="#656d76" stroke-width="1.5" marker-end="url(#sm)"/>
  <rect x="110" y="92" width="134" height="56" rx="26" fill="#fff7ed" stroke="#b45309" stroke-width="1.8"/>
  <text x="177" y="126" text-anchor="middle" font-size="14" font-weight="700" fill="#b45309">pending</text>
  <text x="177" y="176" text-anchor="middle" font-size="11" fill="#656d76">临时密钥配对请求</text>

  <line x1="244" y1="106" x2="296" y2="76" stroke="#656d76" stroke-width="1.5" marker-end="url(#sm)"/>
  <rect x="300" y="52" width="120" height="48" rx="24" fill="#fef2f2" stroke="#b91c1c" stroke-width="1.6"/>
  <text x="360" y="82" text-anchor="middle" font-size="13" font-weight="700" fill="#b91c1c">rejected</text>
  <line x1="244" y1="134" x2="296" y2="164" stroke="#656d76" stroke-width="1.5" marker-end="url(#sm)"/>
  <rect x="300" y="142" width="120" height="48" rx="24" fill="#f1f5f9" stroke="#64748b" stroke-width="1.6"/>
  <text x="360" y="172" text-anchor="middle" font-size="13" font-weight="700" fill="#475569">expired</text>

  <rect x="426" y="92" width="120" height="56" rx="26" fill="#effaf7" stroke="#0f766e" stroke-width="1.8"/>
  <text x="486" y="126" text-anchor="middle" font-size="13.5" font-weight="700" fill="#0f766e">accepted</text>
  <line x1="244" y1="120" x2="422" y2="120" stroke="#656d76" stroke-width="1.5" marker-end="url(#sm)"/>
  <text x="333" y="112" text-anchor="middle" font-size="10.5" fill="#656d76">接收端接受 / 固定密钥直通</text>

  <rect x="590" y="92" width="104" height="56" rx="26" fill="#eef5fd" stroke="#0b6bcb" stroke-width="2"/>
  <text x="642" y="126" text-anchor="middle" font-size="12.5" font-weight="700" fill="#0b6bcb">connecting</text>
  <line x1="546" y1="120" x2="586" y2="120" stroke="#656d76" stroke-width="1.5" marker-end="url(#sm)"/>
  <text x="566" y="84" text-anchor="middle" font-size="10.5" fill="#656d76">开始建链</text>

  <rect x="738" y="92" width="164" height="56" rx="26" fill="#eef5fd" stroke="#0b6bcb" stroke-width="2.4"/>
  <text x="820" y="126" text-anchor="middle" font-size="14" font-weight="700" fill="#0b6bcb">transferring</text>
  <line x1="694" y1="120" x2="734" y2="120" stroke="#656d76" stroke-width="1.5" marker-end="url(#sm)"/>
  <text x="714" y="84" text-anchor="middle" font-size="10.5" fill="#656d76">路径择优</text>

  <rect x="738" y="222" width="164" height="50" rx="24" fill="#f1f5f9" stroke="#64748b" stroke-width="1.6"/>
  <text x="820" y="253" text-anchor="middle" font-size="13.5" font-weight="700" fill="#475569">paused</text>
  <path d="M820 148 L820 218" stroke="#656d76" stroke-width="1.5" marker-end="url(#sm)"/>
  <text x="838" y="188" font-size="11" fill="#656d76">暂停 / 断网</text>
  <path d="M768 218 L768 152" stroke="#656d76" stroke-width="1.5" marker-end="url(#sm)"/>
  <text x="666" y="196" font-size="11" fill="#656d76">断点续传恢复</text>

  <rect x="530" y="310" width="160" height="54" rx="26" fill="#f5f3ff" stroke="#6d28d9" stroke-width="1.8"/>
  <text x="610" y="343" text-anchor="middle" font-size="14" font-weight="700" fill="#6d28d9">verifying</text>
  <path d="M820 148 C 820 280, 720 336, 694 336" stroke="#656d76" stroke-width="1.5" fill="none" marker-end="url(#sm)"/>
  <text x="756" y="300" font-size="11" fill="#656d76">全部分片到位</text>
  <rect x="770" y="382" width="160" height="54" rx="26" fill="#f0fdf4" stroke="#15803d" stroke-width="2"/>
  <text x="850" y="415" text-anchor="middle" font-size="14" font-weight="700" fill="#15803d">completed</text>
  <path d="M672 364 L 766 400" stroke="#656d76" stroke-width="1.5" fill="none" marker-end="url(#sm)"/>
  <text x="676" y="400" font-size="11" fill="#656d76">哈希校验通过</text>

  <path d="M530 337 C 400 337, 372 162, 730 138" stroke="#b91c1c" stroke-width="1.4" stroke-dasharray="5 4" fill="none" marker-end="url(#sm)" opacity="0.75"/>
  <text x="500" y="262" font-size="11" fill="#b91c1c">校验失败 → 重传异常分片</text>

  <path d="M600 152 C 560 190, 440 200, 430 376" stroke="#b91c1c" stroke-width="1.4" stroke-dasharray="5 4" fill="none" marker-end="url(#sm)" opacity="0.75"/>
  <text x="150" y="320" font-size="10.5" fill="#b91c1c">10 s 内无可用路径 → failed（严格直连模式）</text>

  <rect x="334" y="382" width="150" height="54" rx="26" fill="#fef2f2" stroke="#b91c1c" stroke-width="1.6"/>
  <text x="409" y="415" text-anchor="middle" font-size="13.5" font-weight="700" fill="#b91c1c">failed</text>
  <path d="M820 272 C 620 272, 566 382, 490 406" stroke="#b91c1c" stroke-width="1.4" stroke-dasharray="5 4" fill="none" marker-end="url(#sm)" opacity="0.75"/>
  <text x="536" y="292" font-size="11" fill="#b91c1c">重试超限 / 空闲超时</text>

  <rect x="48" y="444" width="984" height="128" rx="8" fill="#fef2f2" stroke="#fecaca"/>
  <text x="68" y="468" font-size="12" font-weight="700" fill="#b91c1c">C8 新增：把「降级」在状态机上显式化（不再是一步隐式的 accepted → transferring）</text>
  <text x="68" y="484" font-size="10.5" fill="#3d444d">connecting 直连全败 → relay_verifying（验收中，此状态不得传输）→ 验收通过则进入 transferring；低于门槛则进入 awaiting_consent 等用户决定；候选全部不达标则 failed。</text>

  <rect x="68" y="494" width="118" height="46" rx="23" fill="#eef5fd" stroke="#0b6bcb" stroke-width="1.8"/>
  <text x="127" y="523" text-anchor="middle" font-size="11.5" font-weight="700" fill="#0b6bcb">connecting</text>
  <line x1="190" y1="517" x2="220" y2="517" stroke="#b91c1c" stroke-width="1.5" marker-end="url(#sm)"/>
  <rect x="226" y="494" width="152" height="46" rx="23" fill="#fff7ed" stroke="#b45309" stroke-width="1.8"/>
  <text x="302" y="523" text-anchor="middle" font-size="11.5" font-weight="700" fill="#b45309">relay_verifying</text>
  <line x1="382" y1="517" x2="412" y2="517" stroke="#b91c1c" stroke-width="1.5" marker-end="url(#sm)"/>
  <rect x="418" y="494" width="160" height="46" rx="23" fill="#fff7ed" stroke="#b45309" stroke-width="1.8"/>
  <text x="498" y="523" text-anchor="middle" font-size="11.5" font-weight="700" fill="#b45309">awaiting_consent</text>
  <line x1="582" y1="517" x2="612" y2="517" stroke="#0f766e" stroke-width="1.5" marker-end="url(#sm)"/>
  <rect x="618" y="494" width="130" height="46" rx="23" fill="#eef5fd" stroke="#0b6bcb" stroke-width="1.8"/>
  <text x="683" y="523" text-anchor="middle" font-size="11.5" font-weight="700" fill="#0b6bcb">transferring</text>
  <line x1="752" y1="517" x2="782" y2="517" stroke="#b91c1c" stroke-width="1.5" marker-end="url(#sm)"/>
  <rect x="788" y="494" width="120" height="46" rx="23" fill="#fef2f2" stroke="#b91c1c" stroke-width="1.6"/>
  <text x="848" y="523" text-anchor="middle" font-size="11.5" font-weight="700" fill="#b91c1c">failed</text>

  <text x="205" y="558" text-anchor="middle" font-size="10" font-weight="700" fill="#b91c1c">① 直连全败</text>
  <text x="397" y="558" text-anchor="middle" font-size="10" font-weight="700" fill="#b91c1c">② 低于门槛</text>
  <text x="597" y="558" text-anchor="middle" font-size="10" font-weight="700" fill="#15803d">③ 用户确认</text>
  <text x="767" y="558" text-anchor="middle" font-size="10" font-weight="700" fill="#b91c1c">④ 取消/超限</text>
  <text x="68" y="558" font-size="10" fill="#656d76">另有：</text>
  <text x="880" y="558" font-size="10" fill="#656d76">验收通过 → 直接进入 transferring</text>
</svg>
<figcaption>pending 与 accepted 是两个入口分支：临时密钥进入 pending 等待确认，固定密钥在通过白名单校验后直通 accepted。<b>connecting 是 C5 新增的建链阶段</b>——执行并行候选竞速与多路径吞吐探测（含 IPv6 机会性路径的短探测裁决），成功后进入 transferring。<b>relay_verifying 与 awaiting_consent 是 C8 新增的两个状态</b>：前者表示「已降级到中继但尚未验收速率」，位于其间的路径<b>不得承载任何数据分片</b>；后者表示「速率低于保底门槛，等待用户知情决策」。注意 transferring → relay_verifying（直连劣化后降级）同样需要重新验收——中继速率不是一劳永逸的，其逆操作即回切（FR-10.6）。paused ↔ transferring 之间为断点续传的恢复路径，恢复时需重新经过 connecting。图中未展开的 <b>abandoned</b> 终态：会话保留期（默认 7 天）超期后由 paused 进入。</figcaption>
</figure>
"""

SVG_CHUNK = """
<figure>
<svg viewBox="0 0 1080 400" xmlns="http://www.w3.org/2000/svg" font-family="-apple-system,Segoe UI,PingFang SC,Microsoft YaHei,sans-serif">
  <defs><marker id="cm" markerWidth="9" markerHeight="9" refX="7" refY="3.2" orient="auto"><path d="M0,0 L7,3.2 L0,6.4 z" fill="#0b6bcb"/></marker></defs>
  <text x="540" y="30" text-anchor="middle" font-size="17" font-weight="800" fill="#1f2328">图 8 · 分片传输与断点续传对账（接收端驱动）</text>
  <text x="48" y="86" font-size="13" font-weight="700" fill="#1f2328">中断前</text>
  <rect x="150" y="66" width="72" height="38" rx="5" fill="#d1fae5" stroke="#15803d"/><text x="186" y="90" text-anchor="middle" font-size="11" fill="#15803d">✓ 0</text>
  <rect x="226" y="66" width="72" height="38" rx="5" fill="#d1fae5" stroke="#15803d"/><text x="262" y="90" text-anchor="middle" font-size="11" fill="#15803d">✓ 1</text>
  <rect x="302" y="66" width="72" height="38" rx="5" fill="#d1fae5" stroke="#15803d"/><text x="338" y="90" text-anchor="middle" font-size="11" fill="#15803d">✓ 2</text>
  <rect x="378" y="66" width="72" height="38" rx="5" fill="#eef5fd" stroke="#0b6bcb" stroke-dasharray="4 3"/><text x="414" y="90" text-anchor="middle" font-size="11" fill="#0b6bcb">… 3</text>
  <rect x="454" y="66" width="72" height="38" rx="5" fill="#f1f5f9" stroke="#cbd5e1"/><text x="490" y="90" text-anchor="middle" font-size="11" fill="#94a3b8">4</text>
  <rect x="530" y="66" width="72" height="38" rx="5" fill="#f1f5f9" stroke="#cbd5e1"/><text x="566" y="90" text-anchor="middle" font-size="11" fill="#94a3b8">5</text>
  <rect x="606" y="66" width="72" height="38" rx="5" fill="#f1f5f9" stroke="#cbd5e1"/><text x="642" y="90" text-anchor="middle" font-size="11" fill="#94a3b8">6</text>
  <rect x="682" y="66" width="72" height="38" rx="5" fill="#f1f5f9" stroke="#cbd5e1"/><text x="718" y="90" text-anchor="middle" font-size="11" fill="#94a3b8">7</text>
  <rect x="758" y="66" width="72" height="38" rx="5" fill="#f1f5f9" stroke="#cbd5e1"/><text x="794" y="90" text-anchor="middle" font-size="11" fill="#94a3b8">8</text>
  <rect x="834" y="66" width="72" height="38" rx="5" fill="#f1f5f9" stroke="#cbd5e1"/><text x="870" y="90" text-anchor="middle" font-size="11" fill="#94a3b8">9</text>
  <rect x="910" y="66" width="72" height="38" rx="5" fill="#f1f5f9" stroke="#cbd5e1"/><text x="946" y="90" text-anchor="middle" font-size="11" fill="#94a3b8">10</text>
  <text x="150" y="128" font-size="11.5" fill="#656d76">绿色＝接收端已写入并已回传应用层回执的分片；服务端全程不保存任何分片</text>
  <path d="M1000 58 L1000 300" stroke="#b91c1c" stroke-width="1.6" stroke-dasharray="5 4"/>
  <text x="1014" y="180" font-size="11.5" font-weight="700" fill="#b91c1c">连接中断</text>
  <rect x="150" y="170" width="832" height="64" rx="8" fill="#f5f3ff" stroke="#c4b5fd"/>
  <text x="176" y="197" font-size="12.5" font-weight="700" fill="#6d28d9">恢复时对账（接收端驱动 · 路径无关）</text>
  <text x="176" y="220" font-size="11.5" fill="#3d444d">重建链路后：接收端推送稀疏分片位图 → 发送端算差集 → 仅推送缺失分片（本次走哪条路径由链路择优重新决定）</text>
  <line x1="540" y1="242" x2="540" y2="264" stroke="#0b6bcb" stroke-width="2" marker-end="url(#cm)"/>
  <text x="48" y="300" font-size="13" font-weight="700" fill="#0b6bcb">续传后</text>
  <rect x="150" y="278" width="72" height="38" rx="5" fill="#d1fae5" stroke="#15803d"/><text x="186" y="302" text-anchor="middle" font-size="11" fill="#15803d">跳过</text>
  <rect x="226" y="278" width="72" height="38" rx="5" fill="#d1fae5" stroke="#15803d"/><text x="262" y="302" text-anchor="middle" font-size="11" fill="#15803d">跳过</text>
  <rect x="302" y="278" width="72" height="38" rx="5" fill="#d1fae5" stroke="#15803d"/><text x="338" y="302" text-anchor="middle" font-size="11" fill="#15803d">跳过</text>
  <rect x="378" y="278" width="72" height="38" rx="5" fill="#fef3c7" stroke="#b45309" stroke-width="2"/><text x="414" y="302" text-anchor="middle" font-size="11" fill="#b45309">重传 3</text>
  <rect x="454" y="278" width="72" height="38" rx="5" fill="#fef3c7" stroke="#b45309"/><text x="490" y="302" text-anchor="middle" font-size="11" fill="#b45309">续 4</text>
  <rect x="530" y="278" width="72" height="38" rx="5" fill="#fef3c7" stroke="#b45309"/><text x="566" y="302" text-anchor="middle" font-size="11" fill="#b45309">续 5</text>
  <rect x="606" y="278" width="72" height="38" rx="5" fill="#fef3c7" stroke="#b45309"/><text x="642" y="302" text-anchor="middle" font-size="11" fill="#b45309">续 6</text>
  <rect x="682" y="278" width="72" height="38" rx="5" fill="#fef3c7" stroke="#b45309"/><text x="718" y="302" text-anchor="middle" font-size="11" fill="#b45309">续 7</text>
  <rect x="758" y="278" width="72" height="38" rx="5" fill="#fef3c7" stroke="#b45309"/><text x="794" y="302" text-anchor="middle" font-size="11" fill="#b45309">续 8</text>
  <rect x="834" y="278" width="72" height="38" rx="5" fill="#fef3c7" stroke="#b45309"/><text x="870" y="302" text-anchor="middle" font-size="11" fill="#b45309">续 9</text>
  <rect x="910" y="278" width="72" height="38" rx="5" fill="#fef3c7" stroke="#b45309"/><text x="946" y="302" text-anchor="middle" font-size="11" fill="#b45309">续 10</text>
  <rect x="150" y="336" width="832" height="30" rx="6" fill="#f0fdf4" stroke="#86efac"/>
  <text x="566" y="356" text-anchor="middle" font-size="12" font-weight="700" fill="#15803d">已确认分片不重传，仅补齐缺失部分 → 端到端 BLAKE3 比对通过后原子改名落盘</text>
</svg>
<figcaption>断点续传的关键是「对账」，而 C5 之后对账是<b>接收端驱动</b>的：接收端持有唯一权威真源（本地 <code>.part</code> 落盘偏移 + 稀疏分片位图 + 每片 CRC32C），推送位图后由发送端计算差集。该协议对底层路径完全无感知，因此续传时即使链路类型与中断前不同（如上次直连、本次中继）也不需要任何额外处理。接收端在续收前还需按本地记录的分片短哈希校验已落盘区段，防止断电导致「已回执但未落盘」的区域被误认为已完成。</figcaption>
</figure>
"""

SVG_RUNTIME = """
<figure>
<svg viewBox="0 0 1080 484" xmlns="http://www.w3.org/2000/svg" font-family="-apple-system,Segoe UI,PingFang SC,Microsoft YaHei,sans-serif">
  <text x="540" y="32" text-anchor="middle" font-size="17" font-weight="800" fill="#1f2328">图 5 · 桌面端技术栈分发特性对比：Rust + Tauri 2 vs Python + PyInstaller</text>

  <rect x="48" y="56" width="476" height="196" rx="10" fill="#effaf7" stroke="#c7ece4"/>
  <text x="286" y="86" text-anchor="middle" font-size="14.5" font-weight="800" fill="#0f766e">Rust + Tauri 2</text>
  <text x="76" y="120" font-size="12.5" fill="#1f2328">安装包体积　<tspan font-weight="700" fill="#15803d">3–15 MB</tspan></text>
  <text x="76" y="148" font-size="12.5" fill="#1f2328">运行时依赖　<tspan font-weight="700" fill="#15803d">无（仅需系统 WebView）</tspan></text>
  <text x="76" y="176" font-size="12.5" fill="#1f2328">杀软误报　　　<tspan font-weight="700" fill="#15803d">无此类问题</tspan></text>
  <text x="76" y="204" font-size="12.5" fill="#1f2328">托盘 / 自启 / 更新　<tspan font-weight="700" fill="#15803d">官方插件开箱可用</tspan></text>
  <text x="76" y="232" font-size="12.5" fill="#1f2328">常驻内存　　　<tspan font-weight="700" fill="#15803d">60–120 MB，无 GC 抖动</tspan></text>

  <rect x="556" y="56" width="476" height="196" rx="10" fill="#fff7ed" stroke="#fed7aa"/>
  <text x="794" y="86" text-anchor="middle" font-size="14.5" font-weight="800" fill="#b45309">Python + PyInstaller</text>
  <text x="584" y="120" font-size="12.5" fill="#1f2328">安装包体积　<tspan font-weight="700" fill="#b45309">40–120 MB</tspan></text>
  <text x="584" y="148" font-size="12.5" fill="#1f2328">运行时依赖　<tspan font-weight="700" fill="#b45309">须内嵌 CPython 与依赖树</tspan></text>
  <text x="584" y="176" font-size="12.5" fill="#1f2328">杀软误报　　　<tspan font-weight="700" fill="#b91c1c">有（onefile 自解压特征）</tspan></text>
  <text x="584" y="204" font-size="12.5" fill="#1f2328">托盘 / 自启 / 更新　<tspan font-weight="700" fill="#b45309">需多库组合自研</tspan></text>
  <text x="584" y="232" font-size="12.5" fill="#1f2328">常驻内存　　　<tspan font-weight="700" fill="#b45309">80–160 MB（含 GC 抖动）</tspan></text>

  <rect x="48" y="272" width="984" height="126" rx="10" fill="#eef5fd" stroke="#cfe2f8"/>
  <text x="76" y="300" font-size="13" font-weight="800" fill="#0b6bcb">两者完全相同的硬约束（与编程语言无关）</text>
  <text x="76" y="326" font-size="12" fill="#3d444d">Windows：需 OV 代码签名证书（约 $150–300/年）；自 2023-06-01 起私钥必须存于 FIPS 140-2 Level 2+ 硬件（USB Token / 云 HSM）</text>
  <text x="76" y="348" font-size="12" fill="#3d444d">Windows 10 另需 WebView2 Runtime 可用（1803+ 随系统分发，早期版本需 bootstrapper 安装）</text>
  <text x="76" y="370" font-size="12" fill="#3d444d">macOS：需 Apple Developer ID（$99/年）+ 签名 + 公证，否则 Gatekeeper 直接拦截</text>

  <rect x="48" y="416" width="984" height="46" rx="8" fill="#f0fdf4" stroke="#86efac"/>
  <text x="540" y="445" text-anchor="middle" font-size="12.5" font-weight="800" fill="#15803d">结论：签名成本两者一致；体积、误报与常驻内存行为才是真正的分水岭 —— 本项目负载偏向 Rust</text>
</svg>
<figcaption>跨平台兼容性的真实构成：WebView 运行时、代码签名、常驻能力与分发形态。前三项对两种语言是同一套约束，Python 无法规避；第四项（分发形态）才是实质差别，并且 Python 额外引入了解释器打包带来的杀软误报问题。<b>C5 之后这一结论更强</b>：NAT 穿越需要原生 UDP socket、原始套接字与零拷贝吞吐，这在扩展模块层是 Python 最难做的部分。</figcaption>
</figure>
"""

SVG_V6FIG = """
<figure>
<svg viewBox="0 0 1080 460" xmlns="http://www.w3.org/2000/svg" font-family="-apple-system,Segoe UI,PingFang SC,Microsoft YaHei,sans-serif">
  <text x="540" y="30" text-anchor="middle" font-size="17" font-weight="800" fill="#1f2328">图 2 · IPv6 支持的工作量增量：设计期纳入 vs 事后补齐</text>

  <rect x="48" y="52" width="512" height="320" rx="10" fill="#f8fafc" stroke="#e2e8f0"/>
  <text x="72" y="82" font-size="13" font-weight="800" fill="#0f766e">总量对比（增量人日，相对纯 IPv4）</text>

  <text x="72" y="116" font-size="12.5" fill="#1f2328">① 设计期纳入双栈（推荐）</text>
  <text x="536" y="116" text-anchor="end" font-size="12" font-weight="800" fill="#15803d">22–40 人日</text>
  <rect x="72" y="124" width="464" height="16" rx="4" fill="#eef2f7" stroke="#e2e8f0"/>
  <rect x="72" y="124" width="155" height="16" rx="4" fill="#059669"/>
  <text x="72" y="156" font-size="11" fill="#64748b">全项目 +4%~8%；连接与网络域 +15%~30%</text>

  <text x="72" y="190" font-size="12.5" fill="#1f2328">② 先交付 IPv4，事后补 IPv6</text>
  <text x="536" y="190" text-anchor="end" font-size="12" font-weight="800" fill="#b91c1c">60–120 人日</text>
  <rect x="72" y="198" width="464" height="16" rx="4" fill="#eef2f7" stroke="#e2e8f0"/>
  <rect x="72" y="198" width="464" height="16" rx="4" fill="#dc2626"/>
  <text x="72" y="230" font-size="11" fill="#64748b">为 ① 的 3~5 倍；且需重跑全部网络验收</text>

  <text x="72" y="264" font-size="12.5" fill="#1f2328">③ 仅 IPv6、放弃 IPv4</text>
  <text x="536" y="264" text-anchor="end" font-size="12" font-weight="800" fill="#64748b">负增量（不可行）</text>
  <rect x="72" y="272" width="464" height="16" rx="4" fill="#eef2f7" stroke="#e2e8f0"/>
  <rect x="72" y="272" width="18" height="16" rx="4" fill="#94a3b8"/>
  <text x="72" y="304" font-size="11" fill="#64748b">会丢掉固网大半用户（IPv6 流量占比仅 32.38%）</text>

  <text x="72" y="344" font-size="11" fill="#94a3b8">基数：28 周工期 / 团队 3–4 人 ≈ 420–560 人日</text>

  <rect x="592" y="52" width="440" height="320" rx="10" fill="#f8fafc" stroke="#e2e8f0"/>
  <text x="616" y="82" font-size="13" font-weight="800" fill="#0b6bcb">成本构成（路线 ①，人日区间）</text>

  <text x="616" y="118" font-size="11.5" fill="#3d444d">测试矩阵扩充</text>
  <rect x="756" y="107" width="140" height="14" rx="3" fill="#dbeafe"/>
  <text x="904" y="118" font-size="11" fill="#64748b">8–12</text>

  <text x="616" y="150" font-size="11.5" fill="#3d444d">地址枚举与过滤</text>
  <rect x="756" y="139" width="82" height="14" rx="3" fill="#dbeafe"/>
  <text x="904" y="150" font-size="11" fill="#64748b">4–7</text>

  <text x="616" y="182" font-size="11.5" fill="#3d444d">服务端双栈 socket</text>
  <rect x="756" y="171" width="70" height="14" rx="3" fill="#dbeafe"/>
  <text x="904" y="182" font-size="11" fill="#64748b">3–6</text>

  <text x="616" y="214" font-size="11.5" fill="#3d444d">链路类型 UI 与诊断</text>
  <rect x="756" y="203" width="58" height="14" rx="3" fill="#dbeafe"/>
  <text x="904" y="214" font-size="11" fill="#64748b">3–5</text>

  <text x="616" y="246" font-size="11.5" fill="#3d444d">限流改 /64 粒度</text>
  <rect x="756" y="235" width="47" height="14" rx="3" fill="#dbeafe"/>
  <text x="904" y="246" font-size="11" fill="#64748b">2–4</text>

  <text x="616" y="278" font-size="11.5" font-weight="700" fill="#0f766e">数据面（iroh）</text>
  <rect x="756" y="267" width="3" height="14" rx="1.5" fill="#059669"/>
  <text x="904" y="278" font-size="11" font-weight="700" fill="#15803d">0</text>

  <text x="616" y="316" font-size="11" fill="#64748b">第 6 项为 0 是本次评估的关键结论 ——</text>
  <text x="616" y="336" font-size="11" fill="#64748b">数据面复用 iroh 后，IPv6 在数据路径上近乎免费</text>

  <rect x="48" y="392" width="984" height="48" rx="8" fill="#eff6ff" stroke="#bfdbfe"/>
  <text x="540" y="421" text-anchor="middle" font-size="12.5" font-weight="800" fill="#1d4ed8">成本不由「是否支持 IPv6」决定，而由「何时决定支持」决定 —— 设计期纳入 +4%~8%，事后补齐 ×3~5</text>
</svg>
<figcaption>IPv6 的增量成本高度依赖「决策时点」而非「功能范围」。<b>设计期纳入（路线 ①）</b>下，数据面因复用 iroh 的 magicsock 而近乎零成本——它本就把 IPv4/IPv6 路径作为一等候选并行打洞；真正的开销集中在三处：<b>测试矩阵扩充</b>（占最大比重，覆盖「有地址无路由」「NAT64」「UDP 全封」等 7 类环境且难以并行压缩）、<b>地址枚举与过滤</b>（`getifaddrs` 单块网卡返回多地址，须按 `2000::/3` 过滤并剔除 Teredo `2001::/32`、6to4 `2002::/16`、ULA 与链路本地）、<b>跨平台 socket 语义</b>（`IPV6_V6ONLY` 默认值 Linux 为 0 而 Windows/macOS 为 1，不显式设置会导致 Windows 上静默只收 IPv6）。<b>路线 ②</b>（事后补齐）成本升至 3~5 倍，主因不是代码量而是<b>回归遗漏</b>——地址处理散落在日志、ACL、GeoIP、遥测与持久化 schema 中，且需重跑全部网络验收。<b>路线 ③</b>（仅 IPv6）虽在实现上略省（无需 NAT 穿越逻辑），但固网 IPv6 流量占比仅 32.38%，会直接丢掉大半用户，不可行。</figcaption>
</figure>
"""

SVG_FALLBACK = """
<figure>
<svg viewBox="0 0 1080 660" xmlns="http://www.w3.org/2000/svg" font-family="-apple-system,Segoe UI,PingFang SC,Microsoft YaHei,sans-serif">
  <defs><marker id="fs" markerWidth="9" markerHeight="9" refX="7" refY="3.2" orient="auto"><path d="M0,0 L7,3.2 L0,6.4 z" fill="#0f766e"/></marker></defs>
  <text x="540" y="30" text-anchor="middle" font-size="17" font-weight="800" fill="#1f2328">图 3 · 回退路径速率验收与降级链（C8）：降级 ≠ 成功</text>

  <text x="48" y="62" font-size="12.5" font-weight="700" fill="#0f766e">决策链：严格按序执行，任一环节达标即停止</text>

  <rect x="48" y="74" width="158" height="74" rx="8" fill="#fef2f2" stroke="#fecaca"/>
  <text x="127" y="96" text-anchor="middle" font-size="12" font-weight="700" fill="#b91c1c">① 直连全部失败</text>
  <text x="127" y="116" text-anchor="middle" font-size="10.5" fill="#3d444d">打洞预算 10 s 内</text>
  <text x="127" y="133" text-anchor="middle" font-size="10.5" fill="#3d444d">无任何可用路径</text>

  <line x1="212" y1="111" x2="230" y2="111" stroke="#0f766e" stroke-width="1.5" marker-end="url(#fs)"/>

  <rect x="236" y="74" width="158" height="74" rx="8" fill="#f5f3ff" stroke="#ddd6fe"/>
  <text x="315" y="96" text-anchor="middle" font-size="12" font-weight="700" fill="#6d28d9">② 中继池短探</text>
  <text x="315" y="116" text-anchor="middle" font-size="10.5" fill="#3d444d">≤ 3 节点并行</text>
  <text x="315" y="133" text-anchor="middle" font-size="10.5" fill="#3d444d">RTT + 粗吞吐排序</text>

  <line x1="400" y1="111" x2="418" y2="111" stroke="#0f766e" stroke-width="1.5" marker-end="url(#fs)"/>

  <rect x="424" y="74" width="158" height="74" rx="8" fill="#eef5fd" stroke="#cfe2f8"/>
  <text x="503" y="96" text-anchor="middle" font-size="12" font-weight="700" fill="#0b6bcb">③ 5 s 速率验收</text>
  <text x="503" y="116" text-anchor="middle" font-size="10.5" fill="#3d444d">必做 · 未验收不可传输</text>
  <text x="503" y="133" text-anchor="middle" font-size="10.5" fill="#3d444d">决定：5 s 或 30 s（D20）</text>

  <line x1="588" y1="111" x2="606" y2="111" stroke="#0f766e" stroke-width="1.5" marker-end="url(#fs)"/>

  <rect x="612" y="74" width="158" height="74" rx="8" fill="#fff7ed" stroke="#fed7aa"/>
  <text x="691" y="96" text-anchor="middle" font-size="12" font-weight="700" fill="#b45309">④ 未达标 → 换节点</text>
  <text x="691" y="116" text-anchor="middle" font-size="10.5" fill="#3d444d">最多 3 个节点</text>
  <text x="691" y="133" text-anchor="middle" font-size="10.5" fill="#3d444d">耗尽则进 ⑤</text>

  <line x1="776" y1="111" x2="794" y2="111" stroke="#0f766e" stroke-width="1.5" marker-end="url(#fs)"/>

  <rect x="800" y="74" width="232" height="74" rx="8" fill="#fff7ed" stroke="#fed7aa"/>
  <text x="916" y="96" text-anchor="middle" font-size="12" font-weight="700" fill="#b45309">⑤ 端口轮换后重试直连</text>
  <text x="916" y="116" text-anchor="middle" font-size="10.5" fill="#3d444d">限速按「映射生命周期」识别</text>
  <text x="916" y="133" text-anchor="middle" font-size="10.5" fill="#3d444d">换端口可重建干净映射 → 可能恢复</text>

  <rect x="48" y="160" width="984" height="52" rx="8" fill="#fef2f2" stroke="#fecaca"/>
  <text x="76" y="182" font-size="12" font-weight="700" fill="#b91c1c">⑥ 交还用户决定（前置确认）—— 这是 C8 的关键落点：产品不能替用户决定，更不能瞒着他开始</text>
  <text x="76" y="202" font-size="11" fill="#3d444d">≥ 1 Mbps 且 &lt; 门槛 → 弹窗展示「预计速率 / 预计耗时 / 服务端带宽开销 ≈ 2×数据量」，由用户选继续或取消 · &lt; 1 Mbps → 判不可用并报错归因</text>

  <text x="48" y="238" font-size="12.5" font-weight="700" fill="#0b6bcb">保底速率门槛：以 10 GB 文件为例（门槛的作用是触发一次知情决策，而不是阻止传输）</text>

  <rect x="48" y="250" width="984" height="26" rx="4" fill="#0f766e"/>
  <text x="60" y="268" font-size="11" font-weight="700" fill="#ffffff">中继实测速率</text>
  <text x="262" y="268" font-size="11" font-weight="700" fill="#ffffff">10 GB 预计耗时</text>
  <text x="482" y="268" font-size="11" font-weight="700" fill="#ffffff">门槛判定</text>
  <text x="702" y="268" font-size="11" font-weight="700" fill="#ffffff">产品行为</text>

  <rect x="48" y="276" width="984" height="26" fill="#f6fefb"/><rect x="48" y="276" width="984" height="26" fill="none" stroke="#e6ebf0"/>
  <text x="60" y="294" font-size="11" fill="#1f2328">100 Mbps</text><text x="262" y="294" font-size="11" fill="#1f2328">约 14 分钟</text><text x="482" y="294" font-size="11" font-weight="700" fill="#15803d">远优于门槛</text><text x="702" y="294" font-size="11" fill="#3d444d">直接开始</text>

  <rect x="48" y="302" width="984" height="26" fill="#ffffff"/><rect x="48" y="302" width="984" height="26" fill="none" stroke="#e6ebf0"/>
  <text x="60" y="320" font-size="11" fill="#1f2328">28 Mbps</text><text x="262" y="320" font-size="11" fill="#1f2328">约 47 分钟</text><text x="482" y="320" font-size="11" font-weight="700" fill="#15803d">优于门槛</text><text x="702" y="320" font-size="11" fill="#3d444d">直接开始（UI 标注「经中继」）</text>

  <rect x="48" y="328" width="984" height="26" fill="#fffbeb"/><rect x="48" y="328" width="984" height="26" fill="none" stroke="#fde68a"/>
  <text x="60" y="346" font-size="11" font-weight="700" fill="#b45309">5 Mbps（默认门槛）</text><text x="262" y="346" font-size="11" font-weight="700" fill="#b45309">约 4.4 小时</text><text x="482" y="346" font-size="11" font-weight="700" fill="#b45309">恰等于门槛</text><text x="702" y="346" font-size="11" fill="#3d444d">直接开始 + 显著提示预计耗时</text>

  <rect x="48" y="354" width="984" height="26" fill="#fef2f2"/><rect x="48" y="354" width="984" height="26" fill="none" stroke="#fecaca"/>
  <text x="60" y="372" font-size="11" font-weight="700" fill="#b91c1c">3 Mbps</text><text x="262" y="372" font-size="11" font-weight="700" fill="#b91c1c">约 7.4 小时</text><text x="482" y="372" font-size="11" font-weight="700" fill="#b91c1c">低于门槛 · 高于下限</text><text x="702" y="372" font-size="11" font-weight="700" fill="#b91c1c">弹窗确认，用户决定</text>

  <rect x="48" y="380" width="984" height="26" fill="#ffffff"/><rect x="48" y="380" width="984" height="26" fill="none" stroke="#e6ebf0"/>
  <text x="60" y="398" font-size="11" font-weight="700" fill="#b91c1c">0.8 Mbps</text><text x="262" y="398" font-size="11" font-weight="700" fill="#b91c1c">约 27 小时</text><text x="482" y="398" font-size="11" font-weight="700" fill="#b91c1c">低于绝对下限</text><text x="702" y="398" font-size="11" font-weight="700" fill="#b91c1c">判不可用 + 报错归因</text>

  <rect x="48" y="422" width="984" height="88" rx="8" fill="#eef5fd" stroke="#cfe2f8"/>
  <text x="76" y="446" font-size="12.5" font-weight="700" fill="#0b6bcb">回切 Failback：中继运行期间每 120 s、每次 ≤ 2 s 低占空比重探直连</text>
  <text x="76" y="468" font-size="11.5" fill="#3d444d">依据：限速属于「分流识别」而非永久拉黑，存在随策略变化而恢复的可能；中继节点拥塞也可能是暂时的。</text>
  <text x="76" y="488" font-size="11.5" fill="#3d444d">门槛：直连吞吐 ≥ 当前中继 × 1.2 才回切；连续失败 3 次则本会话内暂停回切（防抖）。</text>
  <text x="76" y="504" font-size="11.5" font-weight="700" fill="#b91c1c">占空比约束是必要的：重探本身是「短期突发小流」，可能自己制造出被限速的结果。</text>

  <rect x="48" y="522" width="984" height="120" rx="8" fill="#f8fafc" stroke="#d0d7de"/>
  <text x="76" y="546" font-size="12.5" font-weight="700" fill="#1f2328">为什么 RTC 行业不需要中继速率验收，而 AeroFold 必须做</text>
  <text x="76" y="570" font-size="11.5" fill="#3d444d">RTC：数据量自适应可变（可降码率）· 中继慢时的软着陆 = 降码率（1080p → 360p 仍可通话）· 1.6 Mbps 即可维持通话，TURN 的 20–80 ms 附加延迟可接受</text>
  <text x="76" y="592" font-size="11.5" fill="#b91c1c">文件传输：数据量固定且巨大· 中继慢时无软着陆，只能表现为等待时间线性拉长（3 Mbps 下 10 GB = 7.4 小时）· 中继速率是决定性的，不是次要的</text>
  <text x="76" y="614" font-size="11.5" font-weight="700" fill="#0b6bcb">结论：RTC 的核心动作是「降码率」，我们的核心动作只能是「换路径」——而换路径成立的前提，是每条路径的速率都已知。</text>
</svg>
<figcaption>降级链的六个环节：<b>直连全败 → 中继池短探 → 5 s 验收 → 换节点 → 端口轮换重试直连 → 交还用户决定</b>。中间三个环节是 C8 新增，目的是消除「静默进入低速传输」这类失败。右侧对比说明了为何这一步在 RTC 行业不必要、在本产品却是硬需求。</figcaption>
</figure>
"""

SVG_RTC = """
<figure>
<svg viewBox="0 0 1080 700" xmlns="http://www.w3.org/2000/svg" font-family="-apple-system,Segoe UI,PingFang SC,Microsoft YaHei,sans-serif">
  <text x="540" y="30" text-anchor="middle" font-size="17" font-weight="800" fill="#1f2328">图 4 · RTC 同业连接建立策略对照：可借鉴的机制与不适用的结论</text>

  <rect x="48" y="52" width="490" height="112" rx="8" fill="#effaf7" stroke="#c7ece4"/>
  <text x="68" y="74" font-size="13" font-weight="800" fill="#0f766e">微信</text>
  <text x="68" y="94" font-size="10.8" fill="#3d444d">连接：P2P 打洞 + 服务器转发混合；拓包显示同一会话内音频与视频可走不同路径</text>
  <text x="68" y="112" font-size="10.8" fill="#3d444d">中继：常备，且参与逐流分配</text>
  <text x="68" y="132" font-size="10.8" font-weight="700" fill="#0f766e">借鉴：按流特性分别选路——控制帧与数据流分开</text>
  <text x="68" y="150" font-size="10.8" fill="#b45309">边界：文件不能一分为二（等于一半流量经服务端），故仅用于控制帧</text>

  <rect x="554" y="52" width="490" height="112" rx="8" fill="#f8fafc" stroke="#d0d7de"/>
  <text x="574" y="74" font-size="13" font-weight="800" fill="#1f2328">钉钉</text>
  <text x="574" y="94" font-size="10.8" fill="#3d444d">连接：以云为中心——阿里云原生 + 达摩院音视频算法 + 自建骨干网</text>
  <text x="574" y="112" font-size="10.8" fill="#3d444d">中继：主干（非兜底）；跨国延迟 &lt; 150 ms，2800+ CDN 节点</text>
  <text x="574" y="132" font-size="10.8" font-weight="700" fill="#0f766e">借鉴：通话前网络检测做成显式产品能力</text>
  <text x="574" y="150" font-size="10.8" fill="#b45309">边界：两方 + 非实时场景无需全球质量一致性</text>

  <rect x="48" y="176" width="490" height="112" rx="8" fill="#effaf7" stroke="#c7ece4"/>
  <text x="68" y="198" font-size="13" font-weight="800" fill="#0f766e">飞书 / 火山引擎 RTC</text>
  <text x="68" y="218" font-size="10.8" fill="#3d444d">连接：多链路并发（WiFi + 4G/5G 同时传输），支持完全冗余双发</text>
  <text x="68" y="236" font-size="10.8" fill="#3d444d">中继：云中转为主；已在抖音、飞书会议落地</text>
  <text x="68" y="256" font-size="10.8" font-weight="700" fill="#0f766e">借鉴：多网卡并行候选 + 关键流冗余双发</text>
  <text x="68" y="274" font-size="10.8" fill="#b45309">边界：数据分片绝不双发（GB 级 = 双倍流量与时长）</text>

  <rect x="554" y="176" width="490" height="112" rx="8" fill="#fef2f2" stroke="#fecaca"/>
  <text x="574" y="198" font-size="13" font-weight="800" fill="#b91c1c">Skype（2003–2016）—— 最完整的反面教材</text>
  <text x="574" y="218" font-size="10.8" fill="#3d444d">连接：P2P + supernode → 专用 supernode（Azure）→ 完成云化</text>
  <text x="574" y="238" font-size="10.8" fill="#b91c1c">三条教训：P2P 暴露 IP 被用于 DDoS；supernode 客户端</text>
  <text x="574" y="254" font-size="10.8" fill="#b91c1c">崩溃致两次全球宕机；手机作全节点变「电池暖手宝」</text>
  <text x="574" y="274" font-size="10.8" font-weight="700" fill="#0f766e">落地：明示 IP 可见＋仅中继模式（D19）；绝不用用户机器做协调节点</text>

  <rect x="48" y="300" width="490" height="112" rx="8" fill="#fff7ed" stroke="#fed7aa"/>
  <text x="68" y="322" font-size="13" font-weight="800" fill="#b45309">Agora 声网 —— 最权威的反方</text>
  <text x="68" y="342" font-size="10.8" fill="#3d444d">连接：明确拒绝 P2P，全部走 SD-RTN 覆盖网（200+ 数据中心）</text>
  <text x="68" y="362" font-size="10.8" fill="#b45309">官方结论：P2P 架构不适合作为全球 RTC 底座，</text>
  <text x="68" y="378" font-size="10.8" fill="#b45309">「只能用于小型受限领域或作为有益补充」</text>
  <text x="68" y="398" font-size="10.8" font-weight="700" fill="#0f766e">回应：分歧只在「P2P 能否做主路径」，在「中继必须保留」上完全一致</text>

  <rect x="554" y="300" width="490" height="112" rx="8" fill="#f8fafc" stroke="#d0d7de"/>
  <text x="574" y="322" font-size="13" font-weight="800" fill="#656d76">米聊（2010–2021）—— 一个不相关的注脚</text>
  <text x="574" y="342" font-size="10.8" fill="#3d444d">连接：未公开；2021-02-19 12:00 停止服务并关闭服务器</text>
  <text x="574" y="362" font-size="10.8" fill="#3d444d">原因：竞争失利（微信依托 QQ 用户生态），与传输架构无关</text>
  <text x="574" y="382" font-size="10.8" fill="#656d76">启示：点对点产品的存亡由生态与网络效应决定，</text>
  <text x="574" y="398" font-size="10.8" fill="#656d76">不由打洞策略决定——技术选型要服务于产品</text>

  <rect x="48" y="424" width="490" height="176" rx="8" fill="#effaf7" stroke="#c7ece4"/>
  <text x="68" y="446" font-size="12.5" font-weight="700" fill="#0f766e">可借鉴（已落为本方案需求）</text>
  <text x="68" y="468" font-size="10.8" fill="#3d444d">· Trickle ICE 即时交换候选 → 建链 2–3 s 降到 &lt; 500 ms（FR-8.16）</text>
  <text x="68" y="486" font-size="10.8" fill="#3d444d">· 不要等 failed：disconnected 容忍 2–3 s 即介入（FR-8.18）</text>
  <text x="68" y="504" font-size="10.8" fill="#3d444d">· Consent Freshness 双阈值 15 s 探测 / 30 s 判死（FR-8.17）</text>
  <text x="68" y="522" font-size="10.8" fill="#3d444d">· 通话前检测：Agora 2 s / 30 s、TRTC 15 s 且分上下行 → 佐证 C7 / FR-9</text>
  <text x="68" y="540" font-size="10.8" fill="#3d444d">· 控制帧冗余双发（微信音频双发）→ FR-8.19</text>
  <text x="68" y="558" font-size="10.8" fill="#3d444d">· 多网卡并行候选（飞书多链路）→ iroh magicsock 已具备</text>
  <text x="68" y="580" font-size="10.8" fill="#b45309">⚠ 但它们测的是「端到边缘服务器」（last mile），</text>
  <text x="68" y="594" font-size="10.8" fill="#b45309">而本产品必须测端到端对端 → 无现成方案可复用，必须自研</text>

  <rect x="554" y="424" width="490" height="176" rx="8" fill="#fff7ed" stroke="#fed7aa"/>
  <text x="574" y="446" font-size="12.5" font-weight="700" fill="#b45309">不适用（场景差异是决定性的）</text>
  <text x="574" y="468" font-size="10.8" fill="#3d444d">· 多方会议 N² 建链 —— AeroFold 恒为两方（发送端 ↔ 接收端）</text>
  <text x="574" y="486" font-size="10.8" fill="#3d444d">· 延迟敏感（&lt;300 ms 且需 SLA）—— 文件传输只关心总时长</text>
  <text x="574" y="504" font-size="10.8" fill="#3d444d">· 全球质量一致性 —— 自托管工具，无需对每个会话承诺 QoE</text>
  <text x="574" y="522" font-size="10.8" fill="#b91c1c">· 降码率保连接 —— 文件字节数固定，没有软着陆</text>
  <text x="574" y="540" font-size="10.8" fill="#3d444d">· 移动端功耗 —— 传输是突发式，非常驻全节点</text>
  <text x="574" y="558" font-size="10.8" fill="#656d76">  （但 15 s 保活心跳在移动端仍有流量与耗电成本）</text>
  <text x="574" y="580" font-size="10.8" fill="#656d76">· 竞品存亡 —— 与传输架构无关（参见米聊）</text>

  <rect x="48" y="614" width="996" height="62" rx="8" fill="#eef5fd" stroke="#cfe2f8"/>
  <text x="76" y="638" font-size="12" font-weight="700" fill="#0b6bcb">核心结论：RTC 经验可以直接借的是「机制」（ICE 族、探测、冗余双发、Pacer、流量整形），不能直接借的是「架构结论」（P2P 是否做主路径）。</text>
  <text x="76" y="660" font-size="12" font-weight="700" fill="#0b6bcb">后者由场景决定——而所有厂商在「中继必须保留」这一点上是一致的，包括明确拒绝 P2P 的 Agora。</text>
</svg>
<figcaption>本图不提供「该学谁」的单一答案：微信与飞书提供可借鉴的机制，Skype 提供必须回避的坑，Agora 提供必须正面回应的反方论据。微信与飞书的传输细节均无官方技术文档，本图引用的是第三方拓包分析与厂商技术博客，<b>仅借用其结构性做法，不引用其具体比例数字</b>。</figcaption>
</figure>
"""

FLOW_0 = """
<div class="flow">
  <div class="step"><div class="n t">1</div><div class="body"><b>候选地址收集（含 IPv6 短探测裁决）</b><span>双方各自向 <b>STUN 服务</b>探测公网反射地址并判定 NAT 类型（含多层 NAT 识别）；同时收集局域网地址与 IPv6 GUA。IPv6 必须经 <b>800 ms 可达性短探测</b>裁决，不可达即剔除、不占用建链预算。</span></div></div>
  <div class="step"><div class="n t">2</div><div class="body"><b>候选地址交换（Trickle 即时上报）</b><span>候选一旦探测完成即经云端信令交换给对端，<b>不等全集</b>（RFC 8838 语义，可把建链从 2–3 s 压到亚秒级）。候选总数上限 24 条——连通性检查是 paced 的，候选越多建链越慢。</span></div></div>
  <div class="step"><div class="n t">3</div><div class="body"><b>并行候选竞速</b><span>对有效候选集<b>同时</b>发起建连：局域网 ∥ IPv4 UDP 打洞（含生日悖论端口预测）∥ IPv4 TCP 打洞 ∥ IPv6 直连 ∥ 中继候选池。首个成功者进入可用路径池，其余继续以参与择优。总预算 10 s。</span></div></div>
  <div class="step"><div class="n g">4</div><div class="body"><b>多路径吞吐探测与择优</b><span>在所有可用路径上各做 3 s 吞吐探测，计算 <b>score = f(实测吞吐, RTT, 中继成本惩罚)</b> → 取最优。中继参与竞争但非绝对劣势，也<b>不预设直连优先</b>。已有体检 path profile 时直接采用。</span></div></div>
  <div class="step"><div class="n a">5</div><div class="body"><b>回退路径速率验收（C8 · 仅当直连全部失败）</b><span>直连全败时中继是唯一路径，「择优」退化为「无选择」→ 因此中继必须自证速率：中继候选池并行短探（≤3 节点）→ 对最优节点做 <b>5 s 验收探针</b> → 未达门槛则换节点 → 候选耗尽则端口轮换后重试直连 → 仍不达标则按保底门槛弹窗由用户决定或判不可用报错。<b>未完成验收的中继路径不得承载任何数据分片。</b></span></div></div>
  <div class="step"><div class="n g">6</div><div class="body"><b>建立数据面</b><span>在选定路径上建立 QUIC 连接（ALPN 协商）→ 交换会话票据与文件清单 → 进入分片传输。UI 展示「已建立直连（62 Mbps）」或「已降级至中继（28.7 Mbps，占用服务端带宽）」。</span></div></div>
  <div class="step"><div class="n t">7</div><div class="body"><b>保活、劣化判定与切换 / 回切</b><span>保活采用<b>双阈值 15 s 探测 / 30 s 判死</b>（RFC 7675 语义）维持 NAT 映射；劣化在 <b>2–3 s</b> 容忍窗内即介入（不等 30 s 超时）；端口每 30–45 s 轮换以抗 QoS 限速。中继运行期间每 120 s 低占空比重探直连，满足条件则<b>无损回切</b>。全程<b>会话不中断、已确认分片不重传</b>。</span></div></div>
</div>
"""

FLOW_A = """
<div class="flow">
  <div class="step"><div class="n">0</div><div class="body"><b>前置</b><span>接收端生成固定密钥并带外分发给可信发送方；同时把该发送端的<b>设备公钥指纹加入白名单</b>（强制项）。接收端客户端上线，向云端注册在线状态。</span></div></div>
  <div class="step"><div class="n">1</div><div class="body"><b>发送端准备</b><span>拖入 ≤9 个文件 → 填入固定密钥 → <code>POST /pair/prepare</code> 预检，界面展示目标接收端信息与<b>在线状态</b>。</span></div></div>
  <div class="step"><div class="n a">2</div><div class="body"><b>在线门控</b><span>接收端离线 → 「发送」按钮<b>置灰</b>，流程止步；接收端在线 → 解锁「发送」。（C3：这也正是打洞所需的「双方同时在线」前置条件）</span></div></div>
  <div class="step"><div class="n">3</div><div class="body"><b>云端四重校验</b><span><code>POST /pair</code>：① Argon2id 密钥哈希命中固定密钥；② 密钥未吊销；③ 发送端在<b>白名单</b>内；④ <b>二次在线校验</b>（防竞态，离线返回 <code>409 RECEIVER_OFFLINE</code>）。</span></div></div>
  <div class="step"><div class="n g">4</div><div class="body"><b>直接建会话</b><span>状态直接置为 <code>accepted</code>，返回 <code>session_id</code> 与对端候选地址；同时向接收端推送 <code>transfer.incoming</code>（仅提示，无需操作）。</span></div></div>
  <div class="step"><div class="n t">5</div><div class="body"><b>建立直连（流程 0）</b><span>执行连接建立阶梯 → 多路径吞吐探测 → 择优。<b>数据面此后完全不经服务器</b>；仅当全部直连失败时才降级中继。</span></div></div>
  <div class="step"><div class="n">6</div><div class="body"><b>分片传输 · 写穿透回执</b><span>发送端经 QUIC 流并发推送分片 → 接收端 <code>seek</code> 写入 <code>.part</code> → 经控制流批量回传应用层回执（<b>写穿透凭证</b>）。</span></div></div>
  <div class="step"><div class="n g">7</div><div class="body"><b>校验落盘</b><span>整文件 BLAKE3 校验通过 → 原子改名 → 系统通知，可一键打开目录。</span></div></div>
</div>
"""

FLOW_B = """
<div class="flow">
  <div class="step"><div class="n">1</div><div class="body"><b>接收端生成临时密钥</b><span><code>POST /receive/keys {type: temp}</code> → 返回 <code>AF7K-2M9Q</code>，TTL 600 s，单次有效；界面以倒计时环展示剩余时间。</span></div></div>
  <div class="step"><div class="n">2</div><div class="body"><b>自动 / 手动轮换</b><span>剩余 ≤120 s 时自动生成新密钥，旧密钥进入 120 s 宽限期；若存在待确认或进行中会话则<b>暂停轮换</b>。用户点「刷新」→ 立即轮换且旧密钥<b>无宽限失效</b>。</span></div></div>
  <div class="step"><div class="n">3</div><div class="body"><b>带外告知</b><span>接收端通过口头 / IM / 二维码 / 分享链接把当前密钥交给发送方。</span></div></div>
  <div class="step"><div class="n">4</div><div class="body"><b>发送端预检</b><span>拖入文件、填入密钥 → <code>POST /pair/prepare</code> 预检在线状态与是否需要人工确认。</span></div></div>
  <div class="step"><div class="n a">5</div><div class="body"><b>在线门控</b><span>接收端离线 → 「发送」按钮置灰，流程止步，等待接收端上线（这是 C3 决策的直接体现）。</span></div></div>
  <div class="step"><div class="n a">6</div><div class="body"><b>校验并挂起</b><span><code>POST /pair</code>：校验哈希 + TTL / 宽限 + 未使用 + 限流 + <b>二次在线校验</b> → 创建会话，状态置 <code>pending</code>。</span></div></div>
  <div class="step"><div class="n a">7</div><div class="body"><b>接收端确认</b><span>云端推送 <code>pair.request</code> → 接收端弹窗展示发送方设备名、IP、文件清单、总大小 → 用户点「接受」或「拒绝」。可勾选「记住此设备」直接写入白名单。</span></div></div>
  <div class="step"><div class="n t">8</div><div class="body"><b>建立直连（流程 0）</b><span>会话转 <code>accepted</code> 后执行连接建立阶梯与路径择优。与流程 A 在此处完全汇合——<b>建链与密钥类型无关</b>。</span></div></div>
  <div class="step"><div class="n g">9</div><div class="body"><b>开始传输</b><span>在选定路径上进入分片传输与写穿透回执阶段，后续与流程 A 的步骤 6–7 一致。</span></div></div>
</div>
"""

FLOW_C = """
<div class="flow">
  <div class="step"><div class="n a">1</div><div class="body"><b>中断发生</b><span>断网、休眠、崩溃、用户主动暂停或<b>接收端离线</b>，连接断开。会话转入 <code>paused</code>，<b>服务端不保留任何分片</b>。</span></div></div>
  <div class="step"><div class="n">2</div><div class="body"><b>发送端保留状态</b><span>本地 SQLite 保留「已确认分片位图」（依据写穿透回执）；UI 显示「等待接收端上线」，已传进度不丢失。</span></div></div>
  <div class="step"><div class="n a">3</div><div class="body"><b>接收端上线并自检</b><span>读取本地 <code>.part</code> 长度与分片位图，并按记录的分片短哈希<b>校验已落盘区段</b>——防止断电后「已回执但未落盘」的区域被误认为已完成。</span></div></div>
  <div class="step"><div class="n a">4</div><div class="body"><b>上报并对账</b><span>接收端上报连续落盘偏移与稀疏分片位图 → 云端转发至发送端 → 发送端与本地位图取交集，计算缺失分片集合。<b>这是接收端驱动的对账。</b></span></div></div>
  <div class="step"><div class="n t">5</div><div class="body"><b>重建链路（流程 0）</b><span>NAT 映射通常已失效，必须重新执行连接建立阶梯。<b>路径可以与中断前不同</b>（如上次直连、本次因 QoS 限速改走中继）——续传逻辑与路径选择完全解耦。</span></div></div>
  <div class="step"><div class="n g">6</div><div class="body"><b>从偏移续传</b><span>仅推送缺失分片，经 QUIC 流直达接收端，写穿透回执照常；已确认落盘的分片一律不重传，最终以整文件 BLAKE3 兜底。</span></div></div>
</div>
"""

# ------------------------------------------------------------------ 读取 MD
with io.open(MD, "r", encoding="utf-8") as f:
    src = f.read()

# 1) 抽取并替换 mermaid 块（按出现顺序）
#    MD 中的顺序：1=5.1 架构总览  2=流程A  3=流程B  4=流程C  5=5.4 状态机
mermaid_blocks = re.findall(r"```mermaid\n(.*?)```", src, flags=re.S)
assert len(mermaid_blocks) == 5, "mermaid 块数量不符合预期: %d" % len(mermaid_blocks)
subs = [SVG_ARCH, FLOW_A, FLOW_B, FLOW_C, SVG_STATE]
for old, new in zip(mermaid_blocks, subs):
    src = src.replace("```mermaid\n%s```" % old, "\n\n@@MERMAID@@\n\n", 1)
for new in subs:
    src = src.replace("@@MERMAID@@", new, 1)

# 2) 在 4.1.3 末尾（即 4.1.4 之前）插入「连接建立阶梯」SVG（图 1）
src = re.sub(r"\n#### 4\.1\.4 ", "\n" + SVG_LADDER + "\n#### 4.1.4 ", src, count=1)

# 2.2) 在 4.1.9 之前插入「IPv6 工作量增量」SVG（图 2，位于 §4.1.8 末尾）
#      注：v0.5 起锚点由「### 4.2」改为「#### 4.1.9」——否则会落到 §4.1.11 之后，造成图号倒序
src = re.sub(r"\n#### 4\.1\.9 ", "\n" + SVG_V6FIG + "\n#### 4.1.9 ", src, count=1)

# 2.5) 在 4.4 之前插入技术栈对比 SVG（图 3）
src = re.sub(r"\n### 4\.4 决策四：", "\n" + SVG_RUNTIME + "\n### 4.4 决策四：", src, count=1)

# 2.7) 在 5.3 的「流程 0」标题之后插入其可视化步骤（叙述优先，参考表随后）
src = re.sub(r"(\n#### 流程 0：[^\n]*\n)",
             lambda m: m.group(1) + FLOW_0, src, count=1)

# 2.8) 在 4.1.10 与 4.1.11 之间插入「回退降级链」SVG（图 3）
src = re.sub(r"\n#### 4\.1\.11 ", "\n" + SVG_FALLBACK + "\n#### 4.1.11 ", src, count=1)

# 2.85) 在 4.1.11 末尾（4.2 之前）插入「RTC 同业对照」SVG（图 4）
src = re.sub(r"\n### 4\.2 决策二：", "\n" + SVG_RTC + "\n### 4.2 决策二：", src, count=1)

# 2.9) 在 6.2.3 之前插入分片示意 SVG（图 5）
src = re.sub(r"\n#### 6\.2\.3 接收端写入策略", "\n" + SVG_CHUNK + "\n#### 6.2.3 接收端写入策略", src, count=1)

# 3) 首次级标题
src = src.replace("# AeroFold 需求规格与技术架构方案\n", "", 1)

import markdown
html_body = markdown.markdown(
    src,
    extensions=["tables", "fenced_code", "sane_lists", "md_in_html", "attr_list"],
    output_format="html5",
)

# 3.5) 优先级单元格与「推荐」标记美化
html_body = re.sub(r"<td>P0</td>", '<td><span class="tag t-p0">P0</span></td>', html_body)
html_body = re.sub(r"<td>P1</td>", '<td><span class="tag t-p1">P1</span></td>', html_body)
html_body = re.sub(r"<td>P2</td>", '<td><span class="tag t-p2">P2</span></td>', html_body)
html_body = re.sub(r"<strong>([^<]*?)（推荐）</strong>",
                   r'<strong>\1</strong> <span class="tag t-rec">推荐</span>', html_body)

# 4) 给 h2/h3 加锚点 id，并据此生成侧栏导航
items = []
def _anchor(m):
    level = int(m.group(1)); text = m.group(2); htm = m.group(0)
    idx = len(items)
    hid = "h%d" % idx
    plain = re.sub(r"<[^>]+>", "", text)
    plain = re.sub(r"\s+", " ", plain).strip()
    items.append((level, hid, plain))
    return '<h%d id="%s">%s</h%d>' % (level, hid, text, level)

html_body = re.sub(r"<h([23])>(.*?)</h\1>", _anchor, html_body, flags=re.S)

nav = ['<a href="#s-top">封面与摘要</a>']
for level, hid, plain in items:
    cls = "toc-a" if level == 2 else "toc-a lv2"
    nav.append('<a href="#%s" class="%s">%s</a>' % (hid, cls, plain))
nav_html = "\n".join(nav)

CSS = r"""
:root{
  --bg:#fff; --page:#f5f6f8; --text:#1f2328; --muted:#656d76;
  --border:#d8dee4; --border-soft:#e8ebef;
  --blue:#0b6bcb; --blue-bg:#eef5fd; --teal:#0f766e; --teal-bg:#effaf7;
  --amber:#b45309; --amber-bg:#fff7ed; --red:#b91c1c; --red-bg:#fef2f2;
  --green:#15803d; --green-bg:#f0fdf4; --purple:#6d28d9; --purple-bg:#f5f3ff;
  --code-bg:#f6f8fa;
}
*{box-sizing:border-box}
html{scroll-behavior:smooth}
body{margin:0;background:var(--page);color:var(--text);font-size:15px;line-height:1.78;
 font-family:-apple-system,BlinkMacSystemFont,"Segoe UI","PingFang SC","Hiragino Sans GB","Microsoft YaHei",sans-serif;
 -webkit-font-smoothing:antialiased}
.layout{display:flex;max-width:1520px;margin:0 auto}
.toc{width:268px;flex:0 0 268px;position:sticky;top:0;height:100vh;overflow-y:auto;
 padding:30px 14px 60px 24px;border-right:1px solid var(--border-soft);background:#fff}
.toc h2{font-size:11.5px;letter-spacing:.14em;color:var(--muted);text-transform:uppercase;margin:0 0 14px;font-weight:700}
.toc a{display:block;color:var(--muted);text-decoration:none;font-size:13px;padding:5px 10px;
 border-radius:6px;border-left:2px solid transparent;margin-bottom:1px;line-height:1.5}
.toc a:hover{background:var(--blue-bg);color:var(--blue)}
.toc a.lv2{padding-left:20px;font-size:12.5px}
.main{flex:1;min-width:0;padding:0 0 90px}
.doc{background:#fff;margin:26px 30px;border:1px solid var(--border-soft);border-radius:12px;
 padding:0 0 52px;box-shadow:0 1px 3px rgba(16,24,40,.04)}
section,.doc>p,.doc>ol,.doc>ul,.doc>table,.doc>pre,.doc>blockquote,.doc>h1,.doc>figure{margin-left:58px;margin-right:58px}
h1{font-size:33px;font-weight:800;letter-spacing:-.6px;margin:48px 0 10px}
h1+p{color:var(--muted);margin-top:0}
h2{font-size:21px;font-weight:750;letter-spacing:-.3px;margin:38px 0 16px;padding-bottom:10px;
 border-bottom:2px solid var(--border-soft)}
h3{font-size:16.5px;font-weight:700;margin:28px 0 10px}
h4{font-size:14.5px;font-weight:700;margin:22px 0 8px;color:#30363d}
p{margin:9px 0}
ul,ol{margin:9px 0;padding-left:22px}
li{margin:5px 0}
code{background:var(--code-bg);border-radius:4px;padding:1.5px 5px;font-size:12.8px;color:#0a3069;
 font-family:ui-monospace,SFMono-Regular,Consolas,monospace}
pre{background:var(--code-bg);border:1px solid var(--border-soft);border-radius:8px;padding:14px 16px;
 overflow-x:auto;margin:12px 0}
pre code{background:none;padding:0;color:#1f2328;font-size:12.4px;line-height:1.62}
blockquote{margin:14px 0;padding:12px 18px;background:var(--amber-bg);
 border-left:3px solid var(--amber);border-radius:0 8px 8px 0;color:#3d444d;font-size:14px}
blockquote p{margin:4px 0}
table{width:100%;border-collapse:collapse;margin:14px 0;font-size:13.4px}
th{background:#f8fafc;text-align:left;font-weight:700;color:#30363d;padding:9px 11px;
 border:1px solid var(--border-soft)}
td{padding:9px 11px;border:1px solid var(--border-soft);vertical-align:top}
tr:nth-child(even) td{background:#fcfdfe}
hr{border:0;border-top:1px solid var(--border-soft);margin:28px 58px}
figure{margin:22px 0;text-align:center}
figure svg{max-width:100%;height:auto;background:#fcfdfe;border:1px solid var(--border-soft);border-radius:10px}
figcaption{font-size:12.5px;color:var(--muted);margin-top:9px;text-align:left}
.tag{display:inline-block;font-size:11.5px;font-weight:700;border-radius:5px;padding:1px 8px;white-space:nowrap}
.t-p0{background:#fee2e2;color:#b91c1c}.t-p1{background:#ffedd5;color:#b45309}.t-p2{background:#e0e7ff;color:#3730a3}
.t-rec{background:var(--green-bg);color:var(--green)}
.split-2 .flow{margin-top:0}
.flow{margin:14px 0}
.step{display:flex;gap:14px;position:relative;padding-bottom:14px}
.step:not(:last-child)::before{content:"";position:absolute;left:15px;top:34px;bottom:0;width:2px;background:var(--border)}
.step .n{flex:0 0 32px;height:32px;border-radius:50%;background:var(--blue);color:#fff;font-weight:800;
 font-size:14px;display:flex;align-items:center;justify-content:center;position:relative;z-index:1}
.step .n.g{background:var(--green)}.step .n.a{background:var(--amber)}.step .n.t{background:var(--teal)}
.step .body{flex:1;padding-top:3px}
.step .body b{display:block;margin-bottom:2px;font-size:14.5px}
.step .body span{font-size:13.5px;color:#3d444d}
.callout{border-radius:8px;padding:13px 17px;margin:15px 0;border-left:3px solid;font-size:14px}
.c-blue{background:var(--blue-bg);border-color:var(--blue)}
.c-amber{background:var(--amber-bg);border-color:var(--amber)}
.c-red{background:var(--red-bg);border-color:var(--red)}
.c-green{background:var(--green-bg);border-color:var(--green)}
@media (max-width:1080px){
 .toc{display:none}
 section,.doc>p,.doc>ol,.doc>ul,.doc>table,.doc>pre,.doc>blockquote,.doc>h1,.doc>figure,hr{margin-left:20px;margin-right:20px}
 .doc{margin:12px;padding-bottom:36px}
 table{font-size:12.4px}
}
"""

TPL = u"""<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="UTF-8"/>
<meta name="viewport" content="width=device-width,initial-scale=1"/>
<title>AeroFold 需求规格与技术架构方案</title>
<style>__CSS__</style>
</head>
<body>
<div class="layout">
<nav class="toc"><h2>AeroFold 方案</h2>__NAV__</nav>
<div class="main"><div class="doc">
<div id="s-top"></div>
<div style="padding:46px 58px 30px;border-bottom:1px solid var(--border-soft);background:linear-gradient(180deg,#fbfcfe,#fff)">
  <div style="font-size:33px;font-weight:800;letter-spacing:-.8px">AeroFold</div>
  <div style="color:var(--muted);font-size:15px;margin:8px 0 20px">跨局域网远程文件传递软件 · 需求规格与技术架构方案</div>
  <div style="display:flex;flex-wrap:wrap;gap:9px">
    <span style="font-size:12.5px;color:var(--muted);background:var(--page);border:1px solid var(--border-soft);border-radius:20px;padding:3px 12px">版本 v0.5（回退路径速率验收 + RTC 同业对照）</span>
    <span style="font-size:12.5px;color:var(--muted);background:var(--page);border:1px solid var(--border-soft);border-radius:20px;padding:3px 12px">2026-09-20</span>
    <span style="font-size:12.5px;color:var(--muted);background:var(--page);border:1px solid var(--border-soft);border-radius:20px;padding:3px 12px">客户端 macOS / Windows 10</span>
    <span style="font-size:12.5px;color:var(--muted);background:var(--page);border:1px solid var(--border-soft);border-radius:20px;padding:3px 12px">服务端 统一云端（不在数据路径上）</span>
    <span style="font-size:12.5px;color:var(--muted);background:var(--page);border:1px solid var(--border-soft);border-radius:20px;padding:3px 12px">UI 统一 Web UI</span>
    <span style="font-size:12.5px;color:var(--muted);background:var(--page);border:1px solid var(--border-soft);border-radius:20px;padding:3px 12px">传输 P2P 直连 + 中继兜底</span>
  </div>
</div>
__BODY__
</div></div>
</div>
</body>
</html>
"""

html = TPL.replace("__CSS__", CSS).replace("__NAV__", nav_html).replace("__BODY__", html_body)

with io.open(OUT, "w", encoding="utf-8") as f:
    f.write(html)

print("written:", OUT)
print("bytes:", len(html.encode("utf-8")))
print("headings:", len(items))
