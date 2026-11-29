# ADR-0010 — 仓库公开化与历史机密清洗

## 状态

已定案 2026-11-29（用户裁定：公开 + MIT 许可 + 先清洗历史再公开；本 ADR 为该裁定的权威记录）

## 背景

AeroFold 仓库自 2026-09-21 建仓起一直是 GitHub **private**。该姿态不是随手默认，而是**已被显式裁定**并写进文档的：

- `docs/plans/2026-10-03-general-docs-plan.md` §道层条款 3：「**写给不存在的读者**——私人自用、GitHub private、不分发；无 badge/contributing/license 赘肉。真实读者=六个月后的本人+拿到安装包的少数朋友。」
- 同 plan §前提清单 ②：「用户不追求公共 OSS 门面观感」；⑤：「仓库 private，self-host 篇仅以 sslip.io 泛指提及（§1 域名注记），不出现具体 IP 地址——当前默认服务器的具体地址唯一真源 = bundle-ops.md §5 / 源码常量 `TAURI_DEFAULT_SERVER`」。
- 同 plan §挂起项：「docs-as-tests 漂移校验脚本（否决理由：单人私有仓文档低频变更……**触发重审=仓库对外分发或文档面扩大时**）」。

2026-11-29 用户裁定改为**公开发布（MIT 许可）**。这推翻了上述「不写给公共读者」的前提，故立本 ADR 承载新裁定，并把被推翻的旧前提显式登记，避免后来者读到旧 plan 仍按「私有自用」行事。

公开发布前必须先解决一个**不可逆**问题：仓库 751 个提交的历史里写入了大量**可定位到具体活体机器**的标识。公开 = 全部历史一次性公开，无「只开分支」这种局部选项。

### 泄露面盘点（清洗前实测，2026-11-29）

| 类别 | 实测结果 | 处置 |
|---|---|---|
| 云厂商 AK / SK、GitHub token、SSH 私钥、PEM 私钥、JWT | **零命中**（gitleaks 全历史 + 2468 blob 自建规则双扫） | — |
| `server/.env`、ECS `compose.override.yaml` | **从未入库**（SEC-03 红线 + `.gitignore`） | — |
| `.gotmp/` scratch（已知明文临时钥风险，G4 纪律） | **从未入库**（0 文件） | — |
| 生产 ECS 公网 IP / 实例 ID / Tailscale IP | 入库，分布在 docs/ runbook、plans、源码常量 | **清洗** |
| 他项目 ECS 公网 IP / 实例 ID | 入库（同上） | **清洗** |
| 自建 LAN 地址、宽带出口 IP | 入库（plans / learnings / 测试夹具） | **清洗** |
| 提交者个人邮箱（QQ 邮箱） | 751/751 提交均为该邮箱 | **改 noreply** |
| dev 默认机密（`devDefaultAuthPrivkey` / `devDefaultKeyPepper`） | 入库 | **保留**（见裁定 4） |

两台 ECS 的公网 IP 经连通性实测确认**对公网开放 SSH（22）**，主实例另开 443；副实例运行的是**另一个项目**（含 authentik 身份服务）。即「IP + 实例 ID + 部署路径 + root SSH 命令形态」一旦公开，等于把随机扫描变成定向攻击路径——这是清洗的直接动因。

## 裁定

1. **公开姿态**：仓库转 public，许可 **MIT**（`LICENSE` 落盘根目录，版权人 `Haijie-Lee`）。README 页脚「私人项目，未开源」改为开源声明；`docs/plans/2026-10-03-general-docs-plan.md` 的旧前提**不改写**（plan 是史实层），由本 ADR 承载翻案。

2. **先清洗历史，再公开**（用户明确选择的次序，非事后补救）。用 `git filter-repo` 对**全部 751 个提交、46 个分支、1 个 tag** 做整体替换（`--prune-empty=never` 保拓扑），替换项覆盖：
   - 生产/副实例公网 IP（含 `sslip.io` 连字符形态）、Tailscale IP、阿里云实例 ID；
   - SSH 别名、私钥名、远端用户名；
   - 自建 LAN 地址与宽带出口 IP；
   - 提交者身份：署名保留 `hardy_li`，邮箱改 `hardy_li@users.noreply.github.com`（**归属不丢，个人邮箱不外发**）。

   占位符一律用 **RFC 5737 文档保留段**（`203.0.113.0/24` 等），语义自明「不可路由」。

   **mailmap 的覆盖边界**：mailmap 只改写**改写当时已存在**的提交身份。改写完成**之后**新建的提交沿用本机 `git config user.email`——本次「公开化前置」提交即因此重新带上了个人邮箱（匿名克隆实测发现），已用 `git config --local user.email` 设为 noreply 后 `--amend` 重推修正。**该仓库级 local 配置须长期保留**，否则后续任何提交都会重新带上个人邮箱。

3. **刻意保留**：通用测试夹具（`192.168.1.x` / `10.x` / `172.16.x` / `203.0.113.x` / `198.51.100.x`）、公共 DNS、公共 STUN 服务器、云厂商通用段（阿里云 IMDS `100.100.100.200`、Tailscale 段界 `100.64.0.0/10`）、公共镜像源与代理域名。判据：**能否定位到具体机器**——能则清洗，不能则留。

4. **dev 默认机密保留在库**：`devDefaultAuthPrivkey` / `devDefaultKeyPepper` 是**故意**入库的。SEC-03（2026-10-02）已为其加了运行时闸——`secretGuard()` 命中默认值即**拒绝启动**（除非显式 `AEROFOLD_ALLOW_INSECURE_DEFAULTS=1`），且实测确认生产 `.env` 双机密均为 `OVERRIDDEN`。库内默认值的唯一作用是「让漏覆盖的部署**起不来**而非静默起服」。清洗它们反而会让闸失去比较基准。代价（任何人可伪造该 dev 环境签发的 token）由「生产必覆盖 + 启动即拒」承担，属已裁定的可接受面。

5. **可操作性不让渡**：清洗后运维文档中的地址不可路由，故——(a) 客户端内置默认服务器基址 `TAURI_DEFAULT_SERVER` 亦为占位符，自建部署走 `AEROFOLD_SERVER_URL` / 应用内设置 / `server-self-host.md` 换绑；(b) `ssh` 别名 `ecs-prod` 须在本地 `~/.ssh/config` 配好；(c) 真实值对照表落在**不入 git** 的本地路径 `.caliber/exec/2026-11-29-public-repo-publish/mapping.md`，并由 `ecs-environment.md` / `server-deploy.md` 的占位符横幅指向它。

6. **回滚锚**：清洗前全量镜像备份于仓外 `F:/workspaces/AeroFold-private-backup.git`（77 refs / 751 commits 全覆盖，含 remote-only 分支）。**该备份含未清洗的原始标识，处置权在用户**——它同时是「误删后恢复」的唯一来源。

7. **残留：不可达旧对象仍可按 SHA 取回**（2026-11-29 实测）。force-push 只改引用，**不清 GitHub 对象库**——改写前的 blob/commit 仍在服务端，公开后**匿名凭 SHA 即可取回**（实测：旧 `docs/runbooks/ecs-environment.md` 的 blob `61e05bde…` 经匿名 API 返回真实 IP）。**可达内容已 100% 干净**（匿名克隆 2475 blob 全扫 + gitleaks 复跑无新增），残留仅存在于不可达对象层。处置二择一（用户裁定）：
   - **走 GitHub Support 清扫不可达对象**（官方路径，零副作用；需用户本人提工单，通常数小时至数日）；
   - **删除并重建同名仓库**（新对象库彻底无旧对象；本仓无 Actions 密钥 / deploy key / webhook / 分支保护 / fork / star / watcher，重建几乎无损失，仅仓库 ID 与创建时间变、URL 短暂 404）。

   风险评估：利用残留需攻击者**先知道旧 SHA**。旧 SHA 从未公开（原为私仓，0 fork / 0 watcher / 0 star），且不可达对象不被 GitHub 代码搜索索引——故现实利用概率低；但内容含**他项目**（含 authentik 身份服务）活体基础设施，值得按上列二择一收口。

## 被否方案与理由

1. **直接转 public，不动历史**。
   否决理由：公开覆盖全部历史，`docs/runbooks/ecs-environment.md` 与 `docs/plans/**` 里的生产 IP、实例 ID、root SSH 形态会一并公开，且不可撤回（爬虫与证书透明日志可能即时抓取）。
   复活条件：无——清洗成本远低于不可逆泄露。

2. **另开净化快照仓（压缩历史后新建 public 仓），当前私有仓继续开发**。
   否决理由：两仓并行维护、CI/发布需另配、溯源粒度下降（丢 751 提交的分叉史）。
   复活条件：若后续要求「私有仓继续演进且不得因发布而重写历史」，可改为双仓模式——届时历史重写已不可撤回，须另建干净仓。

3. **只清洗 dev 默认机密，基础设施标识保留**。
   否决理由：dev 默认机密有 `secretGuard()` 运行时闸兜底，泄露面可控；而 IP + 实例 ID + 部署路径组合无任何闸，且副实例属**另一个项目**，其风险不落在 AeroFold 一家的边界内。
   复活条件：无。

4. **把 `devDefaultAuthPrivkey` / `devDefaultKeyPepper` 一并替换为随机值**。
   否决理由：`secretGuard()` 靠「与库内字面量比对」识别默认值；字面量一换，闸的基准与仓库/compose 三处同源纪律（G5）同时失配，闸形同虚设。
   复活条件：无。

## 重审条件

1. **任一真实标识再次入库**（新提交写回真实 IP / 实例 ID / 私钥名）→ 立即重开清洗流程（`filter-repo` 再跑一次 + force-push），并复查 `.gitignore` 是否需加守门规则。触发证据：任何含真实值的提交进入 main。
2. **`secretGuard()` 语义变更**（默认值检测被移除或绕过）→ 裁定 4 的保留前提消失，须同步评估是否把 dev 默认机密也移出仓库。
3. **他项目（副实例）在本仓被提及的边界变化**（如该实例对外公开、或本仓开始托管其运维细节）→ 重审裁定 2 的替换项范围。
4. **仓库定位再次反转**（转回 private，或拆分为公开仓 + 私有仓双轨）→ 本 ADR 的清洗结论仍有效（历史已重写，回滚需用裁定 6 的备份重建仓），但发布流程需重写。
5. **任何人请求取用真实标识对照** → 一律走本地 `mapping.md` 人工查表，**禁止**把真实值写回公开仓任何提交。

## 相关

- 清洗执行轨迹与踩坑：`docs/learnings/2026-11-29-public-repo-secret-sanitization-lessons.md`
- 本地产物（不入 git）：`.caliber/exec/2026-11-29-public-repo-publish/`（replace-text 规则、mailmap、mapping 对照表）
- 被本 ADR 翻案的前提：`docs/plans/2026-10-03-general-docs-plan.md` §道层条款 3 / §前提清单 ②⑤ / §挂起项
