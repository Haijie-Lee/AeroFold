# macOS 15 本地网络隐私：孤儿进程 unicast LAN 门控（EHOSTUNREACH）

> 日期：2026-10-01 ｜ 出处：lan-resume-b/LAN-01 N1 十一轮 punch_timeout 根因定案（账本 .caliber/exec/2026-10-01-lan-01-strict-verify-plan/progress.md、证据卡 3）
> 适用：任何在 macOS 15+ 上经 SSH/脚本无人值守跑「需要访问 LAN 主机」的进程（e2e/打洞/服务发现/裸 UDP/TCP  dial LAN 段）；排查「公网通、LAN 独挂、sendto 即 EHOSTUNREACH」类怪障时

## 症状签名（四元组，同时成立即高度怀疑本条）

1. 进程对 **LAN 地址** `sendto()` 返回 `No route to host (os error 65, EHOSTUNREACH)`，且**进程内新建 socket 同败**（进程级而非 socket 级）；
2. 同进程对**公网**地址发送正常（STUN/HTTPS/WS 全通）；
3. 同进程**接收** LAN 来包正常（仅出向被闸）；
4. 同刻同机**其他进程**（python/nc/rustc 探针）对同一 LAN 地址发送正常；`route get` / ARP / pf / ALF / Network Extension 全部干净。

## 根因

macOS 15（Sequoia）本地网络隐私（Local Network privacy）扩展到了 **unicast LAN**：进程访问局域网地址需持有「本地网络」授权。授权按**责任进程链**（responsible process attribution）判定——经登录会话（GUI/ssh 交互 shell）启动的进程继承会话授予；**被孤儿化的进程**（nohup/setsid/启动方 ssh 断开、重挂到 launchd 下）丢失会话责任链，按其自身二进制（无签名、无授权记录）独立评估 → 拒绝 → 内核对该进程的 LAN 出向发送返回 EHOSTUNREACH。公网路由不经过此闸，入向投递不经过此闸，loopback 不经过此闸。

## 决定性对拍实验（可复现，30 秒）

```bash
# 同一二进制（见下方最小探针），两种启动形态对拍：
/tmp/probe                       # 前台（ssh 会话内）：LAN SEND OK
( sleep 6; /tmp/probe ) < /dev/null > /tmp/p.log 2>&1 &  # 立即退出 ssh → 孤儿化
# 结果：孤儿形态下 LAN SEND ERR: No route to host (os error 65) ×3
```

最小探针语义：`UdpSocket::bind("0.0.0.0:0")` → 公网 STUN 一发 → `send_to` LAN 地址。LAN-01 实证：Win→mac 打洞 11 轮全灭均因此；修法落地后同代码同网络 246 Mbps 一次通过。

## 纪律（执行模式）

1. **mac 上需要访问 LAN 的无人值守进程，必须保持其进程树挂在存活会话内**：经 ssh 跑就收端/发端进程放该 ssh 前台，ssh 连接保持到进程退出（编排侧 `ssh macmini 'bash -s' < recv.sh &` + `wait`）；**禁** `nohup … &` 后立即断开。
2. 排查「LAN 独挂」先问启动形态，再查防火墙——本条比任何防火墙都更像防火墙（pf/ALF 全关也拦）。
3.  GUI 正品（签名 bundle）不受影响：首跑系统弹「本地网络」授权框，用户授权后即入 TCC。本条只咬**无签名裸二进制 + 孤儿化**的测试/工具进程。macOS 首跑授权提示属于产品验收关注点（UC-03）。
4. TCC 授权面向「责任进程」：长期无人值守场景（CI agent/launchd daemon）需要在 GUI 侧对相应宿主（如 Terminal、Runner）授予本地网络权限，或接受前台会话模式。

## 关联陷阱（同批定案，附记）

- **代理 TUN/假 IP 会伪造引擎的「自身 LAN 地址」**：mihomo TUN（utun，dns-hijack any:53 + 0/1、/2 分段路由）开启时，SSLip 类域名解析到 fake-ip（198.18.x），路由选路探针（UDP connect 取 local_addr）落在 utun 接口 → 引擎上报的 lan 候选 = 隧道地址（不可路由）。测试前审计项：`route get <stun 地址>`、`netstat -rn | grep utun`、DNS 解析值三件套；处置 = hosts 钉真实 IP + `PATCH /configs {"tun":{"enable":false}}`（unix socket，记录-恢复）。
- **MSYS（Git Bash）fifo 语义**：`open-for-read` 不阻塞、无写端即 EOF——receiver 类「stdin 等注入」卡具在 Win 侧用 `tail -n +1 -f 持久文件 | <程序>`，注入 = 追加写文件；mac/Linux 侧 keeper+fifo 形态不受影响。
- **e2e 实际格式**（runbook 示值漂移订正）：`SESSION_ID` = `sess_`+22 字符 NanoID（非 UUID-36）；`RECEIVE_KEY` = 8 字符 Crockford 无横线（非 XXXX-XXXX）。
