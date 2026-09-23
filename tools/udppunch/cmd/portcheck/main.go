// portcheck：NAT 映射维度探测客户端（M2 diag 模块 NAT 分类的原型）。
//
// 原理：同一本地 UDP socket 向服务端两个端口（主端口 + 对照端口）交替发包；
// 服务端侧比对两端口观测到的源 ip:port：
//
//	同 ip:port   = EIM（锥型映射，打洞可行）
//	同 IP 异 port = EDM（端点依赖映射，俗称对称 NAT，基本打洞不可行）
//	异 IP        = IP 级端点依赖（比 EDM 更严，任何打洞不可行）
//
// 判定在服务端侧完成（客户端只负责发包）；服务端主端口记录于 udppunch-server
// 的 unknown 日志行，对照端口由 listen 脚本记录。
package main

import (
	"flag"
	"fmt"
	"net"
	"time"
)

func main() {
	server := flag.String("server", "203.0.113.10:9400", "服务端主端口地址")
	alt := flag.String("alt", "203.0.113.10:9999", "服务端对照端口地址")
	flag.Parse()
	r1, err := net.ResolveUDPAddr("udp", *server)
	if err != nil {
		fmt.Println("bad -server:", err)
		return
	}
	r2, err := net.ResolveUDPAddr("udp", *alt)
	if err != nil {
		fmt.Println("bad -alt:", err)
		return
	}
	conn, err := net.ListenUDP("udp", nil)
	if err != nil {
		fmt.Println("listen:", err)
		return
	}
	fmt.Printf("local=%s\nsending to %s and %s ...\n", conn.LocalAddr(), r1, r2)
	for i := 1; i <= 4; i++ {
		if _, err := conn.WriteToUDP([]byte(fmt.Sprintf("PORTCHECK %d", i)), r1); err != nil {
			fmt.Println("send main:", err)
		}
		time.Sleep(300 * time.Millisecond)
		if _, err := conn.WriteToUDP([]byte(fmt.Sprintf("PORTCHECK %d", i)), r2); err != nil {
			fmt.Println("send alt:", err)
		}
		time.Sleep(300 * time.Millisecond)
	}
	fmt.Println("done — 由服务端侧比对两端口观测源（编排者完成判定）")
}
