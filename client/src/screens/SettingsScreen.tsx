import { useEffect, useState } from "react";
import StatusDot from "../components/ui/StatusDot";
import Button from "../components/ui/Button";
import { getSettings, isTauri, setSettings, toggleAutostart } from "../lib/api/invoke";

/* 设置屏：hifi.html 发送端 #sub-settings 满配展示态 1: 1 重建
   开关态：U-C-04 T1（C-1）起 strictDirect、U-P-03 T1 起 autostart 在 Tauri 形态接
   壳内持久化（settings.json）；其余开关与浏览器形态保留纯组件态演示交互（D-24
   裁定）：Enter/Space 可翻转。 */
export function SettingsScreen() {
  /* 开关布尔态：初值 false 对齐原硬编码类名，初渲染字节级不变（C-1 初值仅 Tauri 异步覆写） */
  const [switches, setSwitches] = useState({
    strictDirect: false, // 严格直连模式
    ipv6Path: true, // IPv6 机会性路径
    udpRotation: true, // UDP 端口轮换
    ctrlRedundancy: true, // 控制帧冗余双发
    failback: true, // 回切（Failback）
    autostart: false, // 开机自启（U-P-03 T1）
  });
  // C-1 初值归一：Tauri 形态 strictDirect 以壳内持久化值覆写（重进设置屏即回读）；
  // autostart 同面回读（U-P-03 T1：settings.autostart 为 boolean|null 镜像，null
  // 不能直赋 boolean → ?? false 归一）；浏览器形态不进（invoke 桥不存在，D-24
  // 纯组件态零改动）。
  useEffect(() => {
    if (!isTauri()) return;
    void getSettings().then((s) =>
      setSwitches((prev) => ({
        ...prev,
        strictDirect: s.strict_direct,
        autostart: s.autostart ?? false,
      })),
    );
  }, []);
  // Enter/Space 翻转由各 span 内联 onKeyDown 调用；Space preventDefault 防页面滚动（D-24 细则①）
  // strictDirect 翻转即持久化（C-1：开关接 set_settings）；写失败不回滚 UI（开关即时反馈，
  // 下次进屏以壳内值重新归一），错误呈现统一面属 T5。
  const toggleSwitch = (key: keyof typeof switches) => {
    setSwitches((s) => ({ ...s, [key]: !s[key] }));
    if (key === "strictDirect" && isTauri()) {
      void setSettings(!switches.strictDirect).catch(() => {
        // 静默面：持久化失败不阻断本地翻转（重进屏会以壳内值归一）；T5 统一错误呈现
      });
    }
    if (key === "autostart" && isTauri()) {
      // U-P-03 T1：翻转即 OS 自启注册项+settings 镜像同令持久化；写失败不回滚 UI
      // （真源=OS 注册项，重进屏以壳内值归一——同 strictDirect 判例）
      void toggleAutostart(!switches.autostart).catch(() => {
        // 静默面：同上——持久化失败不阻断本地翻转；T5 统一错误呈现
      });
    }
  };

  return (
    <section>
      <div className="af-page-title">设置 · 发送端</div>
      <div className="af-page-desc">
        服务器接入、镜像备份缓存与传输参数。路径类配置保存后生效，传输类参数对下一次会话生效。
      </div>

      <div className="af-g2">
        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">服务器连接</span>
          </div>
          <div className="af-card-b">
            <dl className="af-kv">
              <dt>服务端地址</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                relay.example.cn : 443
              </dd>
              <dt>连通性探测</dt>
              <dd className="inline-flex items-center gap-2">
                <StatusDot state="online" />
                延迟 28 ms · 服务端版本 v0.5.0
              </dd>
              <dt>备用地址</dt>
              <dd>已配置 1 个（主地址失败自动切换）</dd>
              <dt>自签证书</dt>
              <dd>未启用 · 启用后走 TOFU 首次信任 + 指纹校验</dd>
            </dl>
            <div style={{ display: "flex", gap: "10px", marginTop: "16px" }}>
              <Button variant="default" size="sm">
                测试连接
              </Button>
              <Button variant="default" size="sm">
                导入 / 导出配置
              </Button>
            </div>
          </div>
        </div>

        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">镜像备份缓存文件夹</span>
            <span className="af-tag">发送端本地 · 新增</span>
          </div>
          <div className="af-card-b">
            <div
              style={{ display: "flex", gap: "10px", alignItems: "center", marginBottom: "16px" }}
            >
              <input
                className="af-input"
                style={{ fontSize: "var(--fs-12)" }}
                value="D:\AeroFold\mirror-cache"
                readOnly
              />
              <Button variant="default" size="sm">
                浏览…
              </Button>
            </div>
            <dl className="af-kv" style={{ gridTemplateColumns: "120px 1fr" }}>
              <dt>用途</dt>
              <dd style={{ fontSize: "var(--fs-13)" }}>
                会话期间缓存已传分片镜像——原文件被移动 / 修改后仍可续传补发
              </dd>
              <dt>清理策略</dt>
              <dd style={{ fontSize: "var(--fs-13)" }}>
                会话 completed / failed / abandoned 后自动清理
              </dd>
              <dt>当前占用</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                38.2 GB · 2 个进行中会话
              </dd>
              <dt>磁盘余量</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                412 GB 可用
              </dd>
            </dl>
            <div className="af-annot" style={{ marginTop: "14px" }}>
              空间不足时暂停新会话并提示，<b>不自动降级为无缓存续传</b>。
            </div>
          </div>
        </div>
      </div>

      <div className="af-g2" style={{ marginTop: "24px" }}>
        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">传输参数</span>
          </div>
          <div className="af-card-b">
            <dl className="af-kv" style={{ gridTemplateColumns: "160px 1fr" }}>
              <dt>单次文件数上限</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                9 个（可配置）
              </dd>
              <dt>分片大小</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                8 MiB（1–32 MiB）
              </dd>
              <dt>单文件并发分片</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                4
              </dd>
              <dt>并行文件数</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                2
              </dd>
              <dt>失败重试</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                5 次 · 指数退避 1s→16s
              </dd>
              <dt>完整性校验</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                BLAKE3 + CRC32C
              </dd>
              <dt>重名文件策略</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                自动重命名（覆盖 / 询问）
              </dd>
            </dl>
          </div>
        </div>

        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">连接与路径</span>
          </div>
          <div className="af-card-b" style={{ padding: "0 20px 10px" }}>
            <div className="af-tbl-wrap">
              <table className="af-tbl">
                <thead>
                  <tr>
                    <th>选项</th>
                    <th>当前值</th>
                    <th style={{ width: "64px" }}>开关</th>
                  </tr>
                </thead>
                <tbody>
                  <tr>
                    <td>严格直连模式</td>
                    <td style={{ fontSize: "var(--fs-13)" }}>禁止中继兜底，直连失败明确报错</td>
                    <td>
                      <span
                        className={switches.strictDirect ? "af-switch af-switch-on" : "af-switch"}
                        role="switch"
                        aria-checked={switches.strictDirect ? "true" : "false"}
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleSwitch("strictDirect");
                          }
                        }}
                      >
                        <i></i>
                      </span>
                    </td>
                  </tr>
                  <tr>
                    <td>IPv6 机会性路径</td>
                    <td className="af-num">探测超时 200 ms · 不可达即静默跳过</td>
                    <td>
                      <span
                        className={switches.ipv6Path ? "af-switch af-switch-on" : "af-switch"}
                        role="switch"
                        aria-checked={switches.ipv6Path ? "true" : "false"}
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleSwitch("ipv6Path");
                          }
                        }}
                      >
                        <i></i>
                      </span>
                    </td>
                  </tr>
                  <tr>
                    <td>UDP 端口轮换</td>
                    <td className="af-num">周期 45 s（抗 QoS 限速）</td>
                    <td>
                      <span
                        className={switches.udpRotation ? "af-switch af-switch-on" : "af-switch"}
                        role="switch"
                        aria-checked={switches.udpRotation ? "true" : "false"}
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleSwitch("udpRotation");
                          }
                        }}
                      >
                        <i></i>
                      </span>
                    </td>
                  </tr>
                  <tr>
                    <td>控制帧冗余双发</td>
                    <td style={{ fontSize: "var(--fs-13)" }}>
                      低流量高关键性信令多路径双发；数据分片永不双发
                    </td>
                    <td>
                      <span
                        className={switches.ctrlRedundancy ? "af-switch af-switch-on" : "af-switch"}
                        role="switch"
                        aria-checked={switches.ctrlRedundancy ? "true" : "false"}
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleSwitch("ctrlRedundancy");
                          }
                        }}
                      >
                        <i></i>
                      </span>
                    </td>
                  </tr>
                  <tr>
                    <td>回切（Failback）</td>
                    <td className="af-num">每 120 s 重探 · ≥ 中继 1.2× 才切回</td>
                    <td>
                      <span
                        className={switches.failback ? "af-switch af-switch-on" : "af-switch"}
                        role="switch"
                        aria-checked={switches.failback ? "true" : "false"}
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleSwitch("failback");
                          }
                        }}
                      >
                        <i></i>
                      </span>
                    </td>
                  </tr>
                  <tr>
                    <td>开机自启</td>
                    <td style={{ fontSize: "var(--fs-13)" }}>
                      系统登录后自动启动 AeroFold 常驻接收
                    </td>
                    <td>
                      <span
                        className={switches.autostart ? "af-switch af-switch-on" : "af-switch"}
                        role="switch"
                        aria-checked={switches.autostart ? "true" : "false"}
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleSwitch("autostart");
                          }
                        }}
                      >
                        <i></i>
                      </span>
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
            {/* U-C-04 T5（C-6）：严格模式开关释义行——FR-8.8 语义一句话落位 */}
            <div className="af-annot">
              严格模式：禁用中继兜底，直连失败即停止（并给出原因与「可关闭严格模式」提示）。
            </div>
            <div className="af-annot">
              保活双阈值：探测 15 s / 判死 30 s（RFC 7675）；建链总预算 10 s。
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
