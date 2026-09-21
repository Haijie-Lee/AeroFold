#!/usr/bin/env python
# U-M0-06 Layer A 本机网络画像时间窗标定（FR-9.4「< 1 s」假设验证）
# 实测项：①网卡/地址枚举 ②MTU 读取 ③UDP 出站+STUN 绑定探测（国内公共 STUN）④CGNAT/NAT 初判
# 挂起项：信令 RTT（无服务端）、RFC 5780 完整 NAT 分型（需双 STUN 服务器）
import socket, struct, time, statistics, subprocess, re, sys, os
sys.path.insert(0, os.path.dirname(__file__))
import psutil

REP = 30
out = []
def rec(line):
    print(line); out.append(line)

# ① 网卡/地址枚举耗时 ×30
ts = []
for _ in range(REP):
    t0 = time.perf_counter()
    addrs = psutil.net_if_addrs()
    stats = psutil.net_if_stats()
    _ = [(n, [a.address for a in v], stats[n].mtu) for n, v in addrs.items() if n in stats]
    ts.append((time.perf_counter() - t0) * 1000)
rec("enum_ifaddrs_ms: n=%d median=%.2f p95=%.2f max=%.2f" % (REP, statistics.median(ts), sorted(ts)[int(REP*0.95)-1], max(ts)))

# ② MTU 读取（含于枚举，单独计时验证）×30
ts = []
ifs = list(psutil.net_if_stats().items())
for _ in range(REP):
    t0 = time.perf_counter()
    _ = [(n, s.mtu) for n, s in ifs]
    ts.append((time.perf_counter() - t0) * 1000)
rec("mtu_read_ms: n=%d median=%.2f max=%.2f" % (REP, statistics.median(ts), max(ts)))

# ③ UDP 出站 + STUN 绑定探测（STUN Binding Request, RFC 5389 最小实现）
def stun_binding(server, port=3478, timeout=2.0):
    txn = struct.pack("!12s", os.urandom(12))
    req = struct.pack("!HH12s", 0x0001, 0, txn)  # Binding Request
    t0 = time.perf_counter()
    try:
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.settimeout(timeout)
        s.sendto(req, (server, port))
        data, _ = s.recvfrom(2048)
        rtt = (time.perf_counter() - t0) * 1000
        # 解析 XOR-MAPPED-ADDRESS (0x0020) 或 MAPPED-ADDRESS (0x0001)
        cookie = struct.pack("!I", data[4:8])[0]
        pos = 20
        mapped = None
        while pos + 4 <= len(data):
            at, al = struct.unpack("!HH", data[pos:pos+4]); pos += 4
            body = data[pos:pos+al]
            if at in (0x0020, 0x0001) and len(body) >= 8:
                port_raw, ip_raw = struct.unpack("!H4s", body[2:8])
                if at == 0x0020:
                    port_raw ^= (cookie >> 16)
                    ip_raw = struct.pack("!I", struct.unpack("!I", ip_raw)[0] ^ cookie)
                mapped = "%s:%d" % (socket.inet_ntoa(ip_raw), port_raw)
            pos += al + (-al % 4)
        s.close()
        return rtt, mapped
    except Exception as e:
        return None, "err:%s" % type(e).__name__

STUNS = [("stun.miwifi.com", 3478), ("stun.chat.bilibili.com", 3478)]
local_v4 = sorted({a.address for v in psutil.net_if_addrs().values() for a in v if a.family == socket.AF_INET})
rec("local_ipv4_addrs: %s" % ",".join(local_v4))
for host, port in STUNS:
    try:
        ip = socket.gethostbyname(host)
    except Exception:
        rec("stun %s: DNS_FAIL" % host); continue
    rtts, mapped = [], None
    for _ in range(10):
        r, m = stun_binding(ip, port)
        if r is not None:
            rtts.append(r); mapped = m
    if rtts:
        rec("stun %s(%s): ok=%d/10 rtt_median=%.1fms rtt_max=%.1fms mapped=%s" % (
            host, ip, len(rtts), statistics.median(rtts), max(rtts), mapped))
    else:
        rec("stun %s(%s): UNREACHABLE (udp outbound blocked or host down)" % (host, ip))

rec("done")
