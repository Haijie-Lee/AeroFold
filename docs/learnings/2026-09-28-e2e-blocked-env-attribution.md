# e2e blocked-env 归因方法论（U-R-04 夜班实证，v2 终局修订版）

- 日期：2026-09-28；单元：U-R-04（aerofold-recv 真链 e2e 矩阵）；证据：.campaign/evidence/recv/r04-e2e-matrix.md
- v2 修订注：本文 v1 的「双墙（出口指纹过滤+入口跨境丢弃）」结论在后续判定实验中被推翻——真凶=阿里云公网入口侧防护层单点。方法论教训反而更深：**本夜归因链换了四次结论，每次都有一发新探针翻案**。以下保留完整链供复盘。

## 现象

e2e 件（rustls 全栈）对 ECS 服务器连番 blocked-env。本夜经六阶段归因：出口指纹过滤→境外节点路→双墙→本机杀软（火绒）→运营商级→**终局：阿里云公网入口侧防护层（疑似按 ClientHello 形态/抗量子扩展白名单放行）**。

## 教训〇（v2 新增，最高级）：tcpdump 时间线+RST 源地址才是定音证据，本地注入 vs 中间盒 vs 宿主要三分

本夜最大弯路：从「同机 openssl 过/curl 切」直接跳到「本机杀软注入 RST」结论——错。抓包细读推翻：RST **源地址=客户端方向**（宿主机无辜）、抵达服务器时间=ClientHello 后 25-56μs（运营商在 35ms 外物理不可能）→ 只能是**紧贴服务器的公网入口设备**。三个必查锚点：
1. RST 的源地址（谁的方向发的）；
2. RST 与触发包的到达时间差（μs=贴身设备；ms~RTT=远端）；
3. 被击杀的包是否真的抵达了终点网卡（抵达+仍被杀=击杀点在终点之后的回程方向伪装）。

## 教训一：TLS 类阻断的最小归因探针组（成本 <2 分钟，全部只读）

按判定力排序，缺一发都可能得出错误结论（本夜实际犯过：先误判「IP 键控」，同机 openssl 对照一发翻案）：

1. **同机同路径指纹对照**：`openssl s_client -connect 域名:443` vs `curl`（schannel/LibreSSL）——openssl 过+curl 切=指纹键控；两者都切=IP/端口级；两者都过=应用层问题。这是定音探针。
2. **换 SNI 对照**：`curl --resolve 假域名:443:真IP https://假域名/`——同切=非 SNI 键控。
3. **明文端口对照**：80 端口有应答（哪怕 308）=服务器进程活着+TCP 链路通。
4. **外部视角**：经第三方云服务 fetch 同一 URL（本例 dashscope webfetch=阿里云视角）——通=服务器零嫌疑，墙在客户端侧出口。**没有这一发，我们差点把锅扣给服务器**。
5. **出口 IP 实证**：代理链路上 `curl -x 代理 https://api.ip.sb/ip`——「切了代理」不等于「换了出口」（Clash GeoIP,CN 对国内目标走直连，出口根本没变；本夜借道代理第一发 83ms 同切即此陷阱）。

## 教训二：借道代理验证 = 必须先证实出口真的换了

Clash 系代理的分流规则（GeoIP,CN 直连）会让「HTTPS_PROXY 指向代理」对国内目标完全无效。流程：控制面（mihomo：unix socket `/tmp/verge/verge-mihomo.sock`，TCP 控制口常为空——从 config 文件找 `external-controller-unix`）切 GLOBAL→节点 → curl 验出口 IP 已变 → 再跑目标请求。**境外 DC 节点到国内云还有第二段不确定性**（本夜 8 节点：7 条 SYN 丢弃+1 条 TLS 指纹切），跨境段质量是独立变量，别把两段混为一谈。

## 教训三：macmini「家宽」假设未经验证就进了 plan

campaign 假设 macmini=家宽网出口；实测 ssh 192.168.5.21 直达=同 LAN 同出口，且 macmini 本地挂 Clash TUN（DNS Fake-IP 198.18.x 叠加层）。**远程设备的网络位置要在写进 plan 前用一轮探针验证**（出口 IP+DNS 解析+代理进程三项，30 秒）。修复成本：plan 勘误 24。

## 教训四：授权边界的「用户目录工具链安装」裁定先例

macmini 无 Rust 工具链时，rustup 官方脚本用户级安装（~/.cargo+~/.rustup，免 sudo，可逆=删两目录）裁定为**不属**「禁改系统配置」——依据：用户夜班裁定「自助测试最大化」+安装面全在用户目录+完全可逆。配套：rsproxy 双镜像（RUSTUP_DIST_SERVER+~/.cargo/config.toml sparse 源）让家宽环境构建 1m17s 完成。回写触发条件：下次远程机器缺工具链时直接援引此先例，不再停手等裁定。

## 教训五（v2 新增）：「同库放行」≠「库名白名单」——算法组差异（抗量子）才是更优假说

初判「openssl 放行、rustls 被切」易滑向「按 TLS 库白名单」结论；但 OpenSSL 3.5.5（默认组含 X25519MLKEM768）与 OpenSSL 3.0/WSL（无 PQ 组）行为分裂（前者过后者死）揭示真正分界可能是**ClientHello 是否携带抗量子混合交换扩展**——Chrome/Firefox 新版均默认带 PQ，与「浏览器放行」观察完全兼容。验证法：`openssl s_client -groups X25519`（关 PQ 组）对照默认组——若前者被切即坐实（本实验因源 IP 被入口拉黑冷却未跑完，待复跑）。**先对照同库不同算法组，再谈库/浏览器白名单**。

## 教训六（U-P-01 补）：cargo fmt --all 的 workspace 爬升与 cargo metadata 不一致

从独立 workspace 的成员目录（client/src-tauri，空 [workspace] 表脱离根）跑 `cargo fmt --check --all` 会**向上爬到根 workspace**把 crates/ 全部债（158 处）误判入本包闸——而 `cargo metadata` 对同一位置正确解析 workspace_root=src-tauri。两工具的 workspace 发现规则不同。修法：fmt 闸一律 `-p <包名>` 显式选包（U-P-01 T2 段二实证）。凡「独立 workspace+根 workspace 并存」的双层仓，fmt/clippy 闸禁裸 --all。

## 验证纪律回写

- e2e 件终报三态（ok/error/blocked-env）+errors 码表设计在夜班归因中兑现了价值：83ms vs 15s 的 duration_millis 差异直接暴露了「即断」vs「超时」两种不同失败形态——**终报里带时序数据=免费归因信号**。
- 服务器健康判定禁用单一视角：本机视角死≠服务器死，外部视角通≠所有路径通（境外 SYN 丢弃即反例）。
