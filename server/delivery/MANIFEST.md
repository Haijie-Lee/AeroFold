# AeroFold 服务端交付包 MANIFEST

| 项 | 值 |
|---|---|
| 交付版本 | **v0.3.0**（镜像 `aerofold/server:v0.3.0`、`aerofold/m2relay:v0.3.0`） |
| 源 commit | `02d53261fa037ba7456fac7391c5094e2da1b565`（main 分支，2026-10-16，工作树干净） |
| 构建环境 | 阿里云 ECS，Docker Engine **29.8.1**（containerd 镜像存储，多阶段 Go 构建，GOPROXY=goproxy.cn） |
| 镜像包 | `images/aerofold-images-v0.3.0.tar.gz`，**185,339,263 字节**，sha256 `9410abb60c073d465639153f8f2ea6a6e26c1cae42ce97051058ab68ee525297` |
| 归档格式 | OCI layout（docker save @ Engine 29.x）；`docker load` 实测通过于 Docker Engine 29.6.1；**建议宿主 Docker Engine ≥ 27**（load 兼容 OCI 归档） |
| 版本戳 | server 健康端点 `GET /api/v1/health` 返回 `"version":"v0.3.0-02d5326"`（构建参数注入） |

## 六镜像清单（含 OCI digest，出 self-save index.json）

| 镜像 | digest (sha256) |
|---|---|
| docker.io/aerofold/server:v0.3.0 | `698e1ef24d972d58eb6b46c055cb8a72012fe4cbe14e3a1a262e02146db259bb` |
| docker.io/aerofold/m2relay:v0.3.0 | `b9b55e765adf2ce5ffd98589649d16f98aa6c085f98ea9333bb04ba60a7db743` |
| docker.io/library/postgres:16-alpine | `721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea` |
| docker.io/library/redis:7-alpine | `ff02b58f971e7d7d156a1267e283fcbbeee91773b6aa36c49dac28ecfe28eadf` |
| docker.io/library/caddy:2-alpine | `de23def33b17fb5d1290b0f6c2add1d70780e52341896c00a4c8a2a2fe9d355e` |
| docker.io/n0computer/iroh-relay:v1.2.0 | `063ee0e70f2e59d37dfd076e2a1f8bfebf9810ba79b0282fc799512b17d5fe20` |

> 全部镜像随包离线提供，宿主机**无需访问 Docker Hub**（国内网络尤其如此）。

## 交付 compose 相对仓库 base compose 的差异声明

1. 顶部 `name: aerofold`（项目名固定）。
2. `server` / `m2relay` 由 `build:` 段改为 `image: aerofold/<服务>:v0.3.0`。
3. `server` / `m2relay` 各新增一行 REPORT_TOKEN 环境映射（`.env` 两值同填 = 计量上报鉴权开启；留空 = 端点无鉴权，功能可用）。

其余（端口、healthcheck、profiles、volumes、其余环境变量与默认值）与 base 一致。

## 包内容清单（客户 zip 白名单）

```
aerofold-server/
├── README.md                          ← 部署指南（先读这个）
├── MANIFEST.md                        ← 本文件
├── compose.yaml                       ← 部署编排（交付版）
├── Caddyfile                          ← TLS 终结与反代路由
├── iroh-relay.toml                    ← QUIC 中继配置（部署时需替换其中域名，见 README §2 步骤 3）
├── .env.example                       ← 环境变量模板（复制为 .env 填写）
├── compose.override.yaml.example      ← 可选严格门覆盖模板
└── images/
    └── aerofold-images-v0.3.0.tar.gz  ← 六镜像离线包
```
