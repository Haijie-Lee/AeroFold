import { useState } from "react";
import StatusDot from "../components/ui/StatusDot";
import Button from "../components/ui/Button";

/* 云端管理端：hifi.html #end-cloud 满配展示态 1:1 重建（纯静态；无侧栏壳，App 直接渲染本屏）。
   勘误：KPI「判定延迟」原文 ≤ 15 s 与 SRS v0.9 NFR-3.4 冲突，按 docs/designs/web-ui/README.md
   勘误指针（2026-09-22）统一为 ≤ 45 s。FR chips 为裁定排除项不渲染。
   开关为纯组件态演示交互（D-24 裁定）：Enter/Space 可翻转，关联静态文案联动挂起 M3+。 */
export function CloudScreen() {
  /* 开关布尔态=纯组件态演示交互（D-24 裁定 A）；初值对齐原硬编码类名，初渲染字节级不变 */
  const [switches, setSwitches] = useState({
    relayFallback: true, // 中继兜底
    policyPush: true, // 策略下发
  });
  // Enter/Space 翻转由各 span 内联 onKeyDown 调用；Space preventDefault 防页面滚动（D-24 细则①）
  const toggleSwitch = (key: keyof typeof switches) =>
    setSwitches((s) => ({ ...s, [key]: !s[key] }));

  return (
    <section>
      <div
        style={{
          display: "flex",
          alignItems: "center",
          gap: "16px",
          marginBottom: "8px",
          flexWrap: "wrap",
        }}
      >
        <div className="af-page-title" style={{ margin: 0 }}>
          AeroFold Cloud · 运营看板
        </div>
        <span className="af-tag">地域：华东（主）</span>
        <span className="af-tag">自托管 · Docker Compose</span>
        <div style={{ marginLeft: "auto", display: "flex", gap: "10px" }}>
          <Button size="sm">Prometheus 指标</Button>
          <Button size="sm">服务端版本 v0.5.0</Button>
        </div>
      </div>
      <div className="af-page-desc">
        在线设备、并发会话、流量统计与中继带宽占比。服务端无状态、零文件存储，仅承载信令 / 状态 /
        打洞协调与兜底中继。
      </div>

      <div className="af-g4" style={{ marginBottom: "24px" }}>
        <div className="af-kpi">
          <div className="kn">在线设备</div>
          <div className="kv2">128</div>
          <div className="kd">
            <StatusDot state="online" />
            心跳 15 s · 判定延迟 ≤ 45 s
          </div>
        </div>
        <div className="af-kpi">
          <div className="kn">并发会话</div>
          <div className="kv2">14</div>
          <div className="kd">直连 12 · 中继 2</div>
        </div>
        <div className="af-kpi">
          <div className="kn">24h 中继带宽占比</div>
          <div className="kv2">
            11.2<span style={{ fontSize: "var(--fs-26)" }}>%</span>
          </div>
          <div className="af-meter">
            <i style={{ width: "74%" }}></i>
          </div>
          <span className="af-meter-mark">目标 ≤ 15%</span>
        </div>
        <div className="af-kpi">
          <div className="kn">24h 传输总量</div>
          <div className="kv2">
            4.7<span style={{ fontSize: "var(--fs-26)" }}>TB</span>
          </div>
          <div className="kd">经服务器仅 0.53 TB（中继兜底）</div>
        </div>
      </div>

      <div className="af-g13">
        <div>
          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">24h 流量趋势</span>
              <span className="af-card-d">
                直连 vs 中继（堆叠）· 5 min 粒度 · 直连流量不过服务器，仅统计元数据
              </span>
              <div className="af-card-h-right">
                <span className="af-tag">直连</span>
                <span className="af-tag">中继</span>
              </div>
            </div>
            <div className="af-card-b">
              <div className="af-hatch" style={{ height: "180px" }}>
                图表占位 · 堆叠面积图（24h）
                <br />
                数据源：Prometheus · 单位 GB
              </div>
            </div>
          </div>

          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">会话列表</span>
              <div className="af-card-h-right">
                <span className="af-tag">按时间 / 对端 / 状态过滤</span>
              </div>
            </div>
            <div className="af-card-b" style={{ padding: "0 20px 10px" }}>
              <div className="af-tbl-wrap">
                <table className="af-tbl">
                  <thead>
                    <tr>
                      <th>会话</th>
                      <th>方向（发送端 → 接收端）</th>
                      <th>密钥</th>
                      <th>状态</th>
                      <th>路径</th>
                      <th>速率</th>
                      <th>进度</th>
                      <th>中继字节</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr>
                      <td className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                        s-8f31…
                      </td>
                      <td>WIN-OFFICE-BJ → MacBook-Pro-M4</td>
                      <td>
                        <span className="af-tag">临时</span>
                      </td>
                      <td>
                        <span className="af-statechip af-statechip-hl">transferring</span>
                      </td>
                      <td>直连</td>
                      <td className="af-num">62.4 Mbps</td>
                      <td className="af-num">8.0/17.1 GB</td>
                      <td className="af-num">0</td>
                    </tr>
                    <tr>
                      <td className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                        s-77a2…
                      </td>
                      <td>Lab-WS-01 → WIN-ARCHIVE-SZ</td>
                      <td>
                        <span className="af-tag">固定</span>
                      </td>
                      <td>
                        <span className="af-statechip">relay_verifying</span>
                      </td>
                      <td>中继·华东</td>
                      <td className="af-num">验收中…</td>
                      <td className="af-num">0/9.8 GB</td>
                      <td className="af-num">—</td>
                    </tr>
                    <tr>
                      <td className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                        s-5c9e…
                      </td>
                      <td>Lab-WS-01 → MacBook-Pro-M4</td>
                      <td>
                        <span className="af-tag">固定</span>
                      </td>
                      <td>
                        <span className="af-statechip">paused</span>
                      </td>
                      <td>—</td>
                      <td className="af-num">—</td>
                      <td className="af-num">40.3/64 GB</td>
                      <td className="af-num">0</td>
                    </tr>
                    <tr>
                      <td className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                        s-2d4b…
                      </td>
                      <td>WIN-SH-02 → Mac-mini-Lab</td>
                      <td>
                        <span className="af-tag">固定</span>
                      </td>
                      <td>
                        <span className="af-statechip">completed</span>
                      </td>
                      <td>直连</td>
                      <td className="af-num">88.1 Mbps</td>
                      <td className="af-num">32/32 GB</td>
                      <td className="af-num">0</td>
                    </tr>
                    <tr>
                      <td className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                        s-9e0f…
                      </td>
                      <td>WIN-OFFICE-BJ → Web 访客（浏览器）</td>
                      <td>
                        <span className="af-tag">临时</span>
                      </td>
                      <td>
                        <span className="af-statechip">completed</span>
                      </td>
                      <td>中继·华北</td>
                      <td className="af-num">21.5 Mbps</td>
                      <td className="af-num">1.2/1.2 GB</td>
                      <td className="af-num">2.4 GB</td>
                    </tr>
                  </tbody>
                </table>
              </div>
              <div className="af-annot">
                降级 / 回切 /
                每条中继路径实测速率与承载字节数均上报，用于成本核算与「长期只能走中继」网络组合识别。
              </div>
            </div>
          </div>
        </div>

        <aside>
          <div className="af-card" style={{ margin: 0 }}>
            <div className="af-card-h">
              <span className="af-card-t">中继节点池</span>
              <span className="af-card-d">无状态加密转发 · 不落盘</span>
            </div>
            <div className="af-card-b" style={{ padding: "0 20px 10px" }}>
              <div className="af-tbl-wrap">
                <table className="af-tbl">
                  <thead>
                    <tr>
                      <th>节点</th>
                      <th>状态</th>
                      <th>实测均值</th>
                      <th>负载</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr>
                      <td>中继 · 华东</td>
                      <td>
                        <span className="inline-flex items-center gap-2">
                          <StatusDot state="online" />
                          健康
                        </span>
                      </td>
                      <td className="af-num">28.7 Mbps</td>
                      <td className="af-num">31%</td>
                    </tr>
                    <tr>
                      <td>中继 · 华北</td>
                      <td>
                        <span className="inline-flex items-center gap-2">
                          <StatusDot state="online" />
                          健康
                        </span>
                      </td>
                      <td className="af-num">21.5 Mbps</td>
                      <td className="af-num">18%</td>
                    </tr>
                    <tr>
                      <td>中继 · 华南</td>
                      <td>
                        <span className="inline-flex items-center gap-2">
                          <StatusDot state="pending" />
                          拥塞
                        </span>
                      </td>
                      <td className="af-num">12.3 Mbps</td>
                      <td className="af-num">87%</td>
                    </tr>
                  </tbody>
                </table>
              </div>
              <div className="af-annot">
                单设备中继流量配额可配置；「严格直连模式」用户不消耗配额。
              </div>
            </div>
          </div>
          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">密钥与安全事件</span>
            </div>
            <div
              className="af-card-b"
              style={{ fontSize: "var(--fs-13)", color: "var(--color-text-primary)" }}
            >
              <div className="af-statlist-row">
                <span>临时密钥手动刷新</span>
                <span
                  className="af-mono"
                  style={{ fontSize: "var(--fs-12)", color: "var(--color-text-primary)" }}
                >
                  14:02
                </span>
              </div>
              <div className="af-statlist-row">
                <span>白名单移除设备 1 台</span>
                <span
                  className="af-mono"
                  style={{ fontSize: "var(--fs-12)", color: "var(--color-text-primary)" }}
                >
                  13:47
                </span>
              </div>
              <div className="af-statlist-row">
                <span style={{ color: "var(--color-state-danger)", fontWeight: 700 }}>
                  异常告警：异地 IP 尝试固定密钥
                </span>
                <span
                  className="af-mono"
                  style={{ fontSize: "var(--fs-12)", color: "var(--color-text-primary)" }}
                >
                  13:12
                </span>
              </div>
              <div className="af-statlist-row">
                <span>限流触发：单 IP 20 次 / 分钟</span>
                <span
                  className="af-mono"
                  style={{ fontSize: "var(--fs-12)", color: "var(--color-text-primary)" }}
                >
                  12:58
                </span>
              </div>
            </div>
          </div>
        </aside>
      </div>

      <div className="af-page-title" style={{ fontSize: "var(--fs-24)", marginTop: "24px" }}>
        服务端配置
      </div>
      <div className="af-page-desc">
        会话上限、限流与中继策略。修改即下发，客户端在下一个会话生效。
      </div>

      <div className="af-g3">
        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">会话与限流</span>
          </div>
          <div className="af-card-b">
            <dl className="af-kv" style={{ gridTemplateColumns: "140px 1fr" }}>
              <dt>单文件上限</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                200 GB
              </dd>
              <dt>单会话总量上限</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                200 GB
              </dd>
              <dt>会话空闲超时</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                30 min → expired
              </dd>
              <dt>配对限流</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                5 次 / 分钟（单设备）
              </dd>
              <dt>失败锁定</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                15 分钟
              </dd>
            </dl>
            <div className="af-annot">服务端零存储恒为 true（C3 决策，配置位保留但不可开启）。</div>
          </div>
        </div>

        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">中继与配额</span>
          </div>
          <div className="af-card-b">
            <dl className="af-kv" style={{ gridTemplateColumns: "140px 1fr" }}>
              <dt>中继兜底</dt>
              <dd>
                <span
                  className={switches.relayFallback ? "af-switch af-switch-on" : "af-switch"}
                  style={{ marginRight: "10px" }}
                  role="switch"
                  aria-checked={switches.relayFallback ? "true" : "false"}
                  tabIndex={0}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      toggleSwitch("relayFallback");
                    }
                  }}
                >
                  <i></i>
                </span>
                启用（关闭后全体客户端仅可直连）
              </dd>
              <dt>候选池地域</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                cn-south-1 · cn-east-1 · cn-north-1
              </dd>
              <dt>单设备配额</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                50 GB / 月
              </dd>
              <dt>超配行为</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                限速（可改 阻断 / 警告）
              </dd>
            </dl>
            <div className="af-annot">经中继的探针流量单列计量并计入带宽看板。</div>
          </div>
        </div>

        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">回退策略下发</span>
            <span className="af-tag">不发版调优</span>
          </div>
          <div className="af-card-b">
            <dl className="af-kv" style={{ gridTemplateColumns: "140px 1fr" }}>
              <dt>策略下发</dt>
              <dd>
                <span
                  className={switches.policyPush ? "af-switch af-switch-on" : "af-switch"}
                  style={{ marginRight: "10px" }}
                  role="switch"
                  aria-checked={switches.policyPush ? "true" : "false"}
                  tabIndex={0}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      toggleSwitch("policyPush");
                    }
                  }}
                >
                  <i></i>
                </span>
                启用
              </dd>
              <dt>保底速率门槛</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                5 Mbps（可按地域 / 套餐覆盖）
              </dd>
              <dt>绝对下限</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                1 Mbps
              </dd>
              <dt>验收探针时长</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                5 s（M0 实测中继被限速则调至 30 s）
              </dd>
              <dt>低于门槛行为</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                弹出用户确认
              </dd>
            </dl>
            <div className="af-annot">
              「客户端优先 or 服务端优先」为待决策项（D12），当前线框按服务端优先呈现。
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
