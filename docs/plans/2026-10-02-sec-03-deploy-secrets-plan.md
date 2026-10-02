# SEC-03 部署机密收口 plan（2026-10-02）

> campaign 程序 sec-ui-hardening 单元 SEC-03 ｜ caliber ML 级 ｜ 引擎路径 = coding-forge
> 发现档案 = docs/reports/2026-10-01-deep-audit-findings.md §一 SEC-S1（High）/S8 后半/S9
> ECS 核实授权 = 2026-10-01 用户裁定（只读，不改任何配置；命中默认再报轮换裁定）

## 对齐快照

### 目标重推
compose 内置 JWT 签名种子（AEROFOLD_AUTH_PRIVKEY）与 pepper（AEROFOLD_KEY_PEPPER）默认值随仓公开，启动只对空值 fail-fast、不检测默认值——新部署/漏覆盖 .env 时用公开默认值静默起服，token 可被任何读仓者伪造。**2026-10-02 ECS 只读核实实录（已执行）**：生产 `.env` 双秘密 OVERRIDDEN、M2RELAY_TICKET_KEY SET、8080 经 override 绑 127.0.0.1、六容器 running——现产无恙，缺口纯在「下个部署环境漏覆盖时无闸」。修复 = 运行时默认值检测拒启（显式 ALLOW 才放行）+ compose 拓扑分层（base 不带机密默认/显式 dev 覆盖层）+ override 形态入库 + 8080 仓库侧默认收 loopback + S9 根 .env 风险登记。

### 道层条款
- 价值排序：漏覆盖部署必拒启 > CI 冒烟零破坏 > 生产现网零扰动（本单元不改 ECS 任何配置）。
- 不可妥协项：CI compose-smoke 与 integration 两 job 照常绿；ECS 现网六容器零触碰；默认值字面量仅存在于「已公开面」（compose.dev.yaml + Go 常量注释同源），不新增泄密。
- 失败的形状：CI 冒烟因缺秘密红；integration job（仅起 postgres/redis）因插值失败红；ECS 下次部署因 base 改动起不来（.env 已覆盖——不受影响，核实实录为证）。

### 开放决策点（阶段 1 折叠：自主授权 + 方案唯一 + 零不可逆）
- D1 闸形态 = **运行时常量比对 + 显式放行 env**：`secretGuard(priv, pepper)` 两常量**任一**命中且 `AEROFOLD_ALLOW_INSECURE_DEFAULTS != "1"` → 拒启（单边默认亦拒——测试用例 2/3 钉此语义）。不用 compose `:?` 必填插值（integration job 仅起 postgres/redis 也会整文件插值失败——实测风险）。
- D2 compose 分层 = base `compose.yaml` 秘密默认清空（`${VAR:-}`→ 空 → 既有空值 fail-fast 兜底）+ 新 `compose.dev.yaml`（dev 默认 + ALLOW=1，本地/CI 显式 `-f` 叠加）。
- D3 8080 收口 = base `ports` 改 `"127.0.0.1:8080:8080"`（ECS override 已同值——核实实录；Caddyfile :3 注释宣称的形态自此仓库侧成立；CI healthcheck 在容器内 wget 127.0.0.1 不受宿主绑定影响）。
- D4 override 入库 = `compose.override.yaml.example`（形态模板，值全 `.env` 引用，永不部署——runbook 红线维持）。
- D5 S9 根 .env = 尊重 2026-09-23 用户不轮换裁定，KI 登记「移出仓根」可选路径与重访触发，本单元零改动。

### 挂起项（带触发器）
- CI compose-smoke 改造后的**真跑实证**随 push 通道（docs/TODO.md 行 41）恢复——本地无 docker，`-f` 叠加形态未实跑。触发器：CI 首跑。
- `!override` compose 语法未用（example 仅 env 引用不涉 ports 合并语义）——若未来 example 升级为可部署件需复核 ports 合并行为。触发器：example 被实际引用时。

### 前提清单（选材出处，全部亲核 2026-10-02）
- 审计 S1 锚：compose.yaml:22-24（两默认字面量）+ main.go:221-238（仅空值 fail-fast）。
- CI：server-ci.yml:33-55 compose-smoke（`-f server/compose.yaml up -d --wait` + down）、:66-74 integration（`up -d --wait postgres redis`——base 插值安全性关键约束）。
- ECS 核实实录（2026-10-02，ssh ecs-prod 只读，布尔化输出零明文）：override.yaml 结构键 services.{postgres,server}；.env 键含 AEROFOLD_AUTH_PRIVKEY/AEROFOLD_KEY_PEPPER/ACME_DOMAIN/AEROFOLD_PUBLIC_ORIGIN/M2RELAY_*；privkey/pepper 对拍默认=OVERRIDDEN；ticket key=SET；8080=127.0.0.1:8080；六容器 running。
- runbook server-deploy.md:18 红线（ECS compose.override.yaml 永不同步）；:34 部署命令（build+up server——base 改动后 ECS 起服依赖 .env 供值，核实已证覆盖）。
- main_test.go 存在（cmd/server/，main 包可测先例）；main.go :221-238 插锚区实文已读：标识符 `privB64`（:222 读）、`pepper`（:236 读）、`keySvc := &keys.Service{...}`（:239）、logger.Error+os.Exit 形态全文件先例——接线代码标识符与实文一致已核。
- server/.env.example 存在（569B，本地 dev 值参考——T2 同步其头注一句）。
- m2relay 秘密面：M2RELAY_TOKEN/M2RELAY_TICKET_KEY 默认空=fail-safe（空即功能关闭/503），无默认字面量——不设闸（plan 记录裁定）。
- learnings：u-m2-08（括注须实测锚——本 plan ECS 实录即锚）、bundle-first（不扫 relay 面）。

## Global Constraints

- G1 触碰面白名单：`server/cmd/server/main.go`、`server/cmd/server/main_test.go`、`server/compose.yaml`、`server/compose.dev.yaml`（新建）、`server/compose.override.yaml.example`（新建）、`.github/workflows/server-ci.yml`、`server/.env.example`、`docs/runbooks/server-deploy.md`、`docs/known-issues.md`（S9 登记）、`docs/plans/本plan`。**ECS 零写入**（只读核实已完成，无远程动作）。
- G2 TDD：T1 闸函数 RED→GREEN 本地可跑（main 包测试）；T2 配置面验证=compose config 插值产物检查（`docker compose config` 本地无 docker → CI-deferred，静态 YAML 核对 + CI 首跑触发器，如实分层）。
- G3 每任务恰一 commit，显式路径暂存，禁 `git add -A`。
- G4 零新增依赖（Go stdlib errors/fmt 既有）。
- G5 两个默认字面量在 Go 源与 compose.dev.yaml 逐字一致（同源纪律，注释互指）。
- G6 CI workflow 编辑只加 `-f server/compose.dev.yaml`（smoke up/down 两行），不动其他 job。
- G7 gofmt 即时；YAML 缩进与既有文件一致（2 空格）。

## Review Focus（≤5）

1. **integration job 不破坏**：base 插值全部 `${VAR:-}` 形态（无 `:?`/无默认秘密）——`up postgres redis` 只起两库，server 不启动故空秘密不触发；YAML 语法零错（本地无 docker，静态核对）。
2. **闸与放行语义**：命中默认+ALLOW=1 → 放行（CI 冒烟路径）；命中默认+无 ALLOW → 拒启（Error 消息含指引）；非默认 → 静默通过（生产路径零噪）。
3. **字面量同源**：Go 常量 = compose.dev.yaml 默认 = 原 compose.yaml 旧值（三处逐字节同——防闸形同虚设）。
4. **8080 收口不破 CI**：healthcheck 在容器内（compose.yaml test 行不变）；宿主绑 loopback 只影响外部直连。
5. **ECS 下次部署不受阻**：核实实录证明 .env 双覆盖——base 清空默认后 `docker compose up server` 走 .env 值（runbook :34 命令不变）。

## 契约矩阵

| 契约 | 定义点 | 消费点 | 形态 |
|---|---|---|---|
| `func secretGuard(privB64, pepper string) error` + 两常量 | cmd/server/main.go（插锚 :238 pepper 检查后） | main() 启动序 | 新增私有 fn |
| `AEROFOLD_ALLOW_INSECURE_DEFAULTS=1` 放行 env | compose.dev.yaml 设 1；base 透传 `${VAR:-}` | secretGuard 内读取 | 新 env（免契约——部署面非 API 面） |
| compose base 秘密默认清空 + 8080 loopback | server/compose.yaml:22-24/:46 | 部署拓扑 | 既有文件改体 |
| compose.dev.yaml（默认+ALLOW） | 新文件 | CI smoke `-f` 叠加 + 本地冒烟 | 新建 |
| compose.override.yaml.example | 新文件（形态模板） | 文档 | 新建 |
| CI smoke 双 `-f` | server-ci.yml:38/:55 | compose-smoke job | 两行改 |
| KI-028 根 .env AK 登记 | docs/known-issues.md | S9 处置 | 新行 |

## 任务块

### T1：secretGuard 运行时闸（默认值检测拒启）

画像: 性质=新增; 难度=集成; 领域词=[secretGuard, fail-fast, 默认值检测]
技能消费: test-driven-development + flash-model-code-discipline

**步骤**

1. **RED 测试**（cmd/server/main_test.go 追加；先 Read 既有测试形态对齐）：

```go
// TestSecretGuard SEC-03：compose dev 内置默认机密（随仓公开）命中即拒启——
// 显式 AEROFOLD_ALLOW_INSECURE_DEFAULTS=1 才放行（CI 冒烟/本地 dev）；
// 非默认值静默通过（生产零噪）。
func TestSecretGuard(t *testing.T) {
	cases := []struct {
		name              string
		priv, pepper      string
		allow             string
		wantErr           bool
	}{
		{"both default no allow", devDefaultAuthPrivkey, devDefaultKeyPepper, "", true},
		{"priv default only", devDefaultAuthPrivkey, "real-pepper-32-bytes-xxxxxxxxx", "", true},
		{"pepper default only", "realprivkeynotdefaultvalue", devDefaultKeyPepper, "", true},
		{"both default with allow", devDefaultAuthPrivkey, devDefaultKeyPepper, "1", false},
		{"real secrets", "realprivkeynotdefaultvalue", "real-pepper-32-bytes-xxxxxxxxx", "", false},
		{"empty priv still guarded by empty-check upstream", "", "real-pepper-32-bytes-xxxxxxxxx", "", false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			t.Setenv("AEROFOLD_ALLOW_INSECURE_DEFAULTS", tc.allow)
			err := secretGuard(tc.priv, tc.pepper)
			if tc.wantErr && err == nil {
				t.Fatalf("want error, got nil")
			}
			if !tc.wantErr && err != nil {
				t.Fatalf("want nil, got %v", err)
			}
		})
	}
}
```

   `cd server && go test ./cmd/server/ -run TestSecretGuard -count=1 2>&1 | tail -6` 期望 RED（两段式：先见编译错 secretGuard undefined；随后**两常量+fn 占位同步落地**——`const devDefaultAuthPrivkey/devDefaultKeyPepper` 按步骤 2 逐字 + `func secretGuard(privB64, pepper string) error { return nil }`——重跑见 3 例 want error 断言失败（非编译错）= 真 RED，TDD「Fails because feature missing」口径）。**摘录进 ledger**。
2. **实现**（main.go：常量+函数放 main_test.go 可见的主文件区；插锚 = pepper 长度检查块之后、`keySvc := ...` 之前；import 核对 errors 已在/缺则补）：

```go
// devDefaultAuthPrivkey/devDefaultKeyPepper = compose.dev.yaml 内置 dev 默认值
// （随仓公开——SEC-S1：仅本地/CI 冒烟可用，命中即拒启；字面量三处同源：
// 本文件 / server/compose.dev.yaml / 历史 compose.yaml 旧值，改须三处同窗）。
const (
	devDefaultAuthPrivkey = "LS8+/OhaqHvpoRSpUhRzTRDwappYF15RGibnSd1isqQ="
	devDefaultKeyPepper   = "AZ9x23RhQGUdFSnl2p+MfeOr+oGdlnoH2M+g1m5Miys="
)

// secretGuard SEC-03 默认机密闸：两秘密任一命中公开 dev 默认且未显式
// AEROFOLD_ALLOW_INSECURE_DEFAULTS=1 = 拒启（返回错误）。空值不放行——空值
// fail-fast 由既有空检查承担（本闸只管「有值但是公开默认值」的漏覆盖面）。
func secretGuard(privB64, pepper string) error {
	if os.Getenv("AEROFOLD_ALLOW_INSECURE_DEFAULTS") == "1" {
		return nil
	}
	if privB64 == devDefaultAuthPrivkey {
		return errors.New("AEROFOLD_AUTH_PRIVKEY is the public dev default; set a real secret, or AEROFOLD_ALLOW_INSECURE_DEFAULTS=1 for local/CI smoke only")
	}
	if pepper == devDefaultKeyPepper {
		return errors.New("AEROFOLD_KEY_PEPPER is the public dev default; set a real secret, or AEROFOLD_ALLOW_INSECURE_DEFAULTS=1 for local/CI smoke only")
	}
	return nil
}
```

   main() 接线（插锚处）：

```go
	// SEC-03 默认机密闸：公开默认值漏覆盖即拒启（显式 ALLOW 才放行——dev/CI）
	if err := secretGuard(privB64, pepper); err != nil {
		logger.Error("insecure default secret refused", "err", err)
		os.Exit(1)
	}
```

3. **GREEN + 回归**：`go test ./cmd/server/ -count=1` 全绿；`go test ./... -count=1 2>&1 | grep -c FAIL` = 0；`gofmt -l cmd/server/` 空。
4. **提交 c1**：`git add server/cmd/server/main.go server/cmd/server/main_test.go && git commit -m "fix(SEC-03): secretGuard 运行时默认机密闸——命中 compose dev 公开默认即拒启（ALLOW=1 显式放行，字面量三处同源）"`。

**验证期望**
- `go test ./cmd/server/ -count=1` 全绿；
- T1 当期：`grep -c "LS8+/Ohaq" server/cmd/server/main.go server/compose.yaml` = 1 / 1（main 新增 + compose 旧值未动；compose.dev.yaml 此时尚不存在）；T2 后终值复核 = 1 / 0 / 1。

### T2：compose 分层 + override 入库 + CI/runbook 同步

画像: 性质=重构; 难度=集成; 领域词=[compose overlay, 端口收口, workflow]
技能消费: flash-model-code-discipline + verification-before-completion

**步骤**

1. **base compose.yaml 五编辑**（先 Read 全文）：
   - 头注 `# dev 默认 AEROFOLD_AUTH_PRIVKEY / AEROFOLD_KEY_PEPPER 仅限本地与 CI 冒烟，生产必须覆盖（挂起④）。` → `# SEC-03：本文件不带机密默认值——生产 .env 供值；本地/CI 冒烟叠加 compose.dev.yaml（显式 ALLOW=1）。8080 宿主绑定收 loopback（生产仅经 Caddy 对外；CI healthcheck 在容器内不受影响）。`
   - `AEROFOLD_AUTH_PRIVKEY: ${AEROFOLD_AUTH_PRIVKEY:-LS8+/OhaqHvpoRSpUhRzTRDwappYF15RGibnSd1isqQ=}` → `AEROFOLD_AUTH_PRIVKEY: ${AEROFOLD_AUTH_PRIVKEY:-}`（注释行改 `# base64std(32B ed25519 seed)，运行时 ed25519.NewKeyFromSeed（GC2）；空=拒启（SEC-03）`）
   - `AEROFOLD_KEY_PEPPER: ${AEROFOLD_KEY_PEPPER:-AZ9x23RhQGUdFSnl2p+MfeOr+oGdlnoH2M+g1m5Miys=}` → `AEROFOLD_KEY_PEPPER: ${AEROFOLD_KEY_PEPPER:-}`（注释改 `# ≥32 字节随机串（GC2）；空/过短=拒启（SEC-03）`）
   - M2RELAY_TICKET_KEY 注释块后加一行 `      AEROFOLD_ALLOW_INSECURE_DEFAULTS: ${AEROFOLD_ALLOW_INSECURE_DEFAULTS:-}`（server.environment 组内）
   - server 服务 `ports:` 组的 `- "8080:8080"` → `- "127.0.0.1:8080:8080"`（行尾注释改 `# 开发/冒烟直连端口（宿主仅 loopback——SEC-03 收口，ECS override 已同值核实）；生产仅经 Caddy`）
2. **新建 server/compose.dev.yaml**：

```yaml
# SEC-03 dev/CI 冒烟覆盖层：base compose.yaml 不带机密默认值（生产漏覆盖 = 
# server 空值/默认值双重拒启）。本文件显式恢复 dev 默认并放行不安全默认检测
# （AEROFOLD_ALLOW_INSECURE_DEFAULTS=1——secretGuard 的显式放行面）。
# 用法：docker compose -f compose.yaml -f compose.dev.yaml up -d --wait
# 字面量与 cmd/server/main.go devDefault* 常量同源（改须三处同窗）。
services:
  server:
    environment:
      AEROFOLD_AUTH_PRIVKEY: ${AEROFOLD_AUTH_PRIVKEY:-LS8+/OhaqHvpoRSpUhRzTRDwappYF15RGibnSd1isqQ=}
      AEROFOLD_KEY_PEPPER: ${AEROFOLD_KEY_PEPPER:-AZ9x23RhQGUdFSnl2p+MfeOr+oGdlnoH2M+g1m5Miys=}
      AEROFOLD_ALLOW_INSECURE_DEFAULTS: "1"
```

3. **新建 server/compose.override.yaml.example**：

```yaml
# SEC-03 override 入库模板——生产 compose.override.yaml 的仓库侧形态快照。
# 真实秘密永不入库：值全部经 .env 供（ECS /opt/aerofold/server/.env——2026-10-02
# 只读核实：privkey/pepper 已覆盖非默认、M2RELAY_TICKET_KEY 已设、8080 已绑
# 127.0.0.1）。本文件是文档不是部署件：runbook 红线——ECS 实件永不同步。
# 形态基准：base 已将 8080 收 loopback，实件若需差异在此覆写 ports。
services:
  server:
    environment:
      AEROFOLD_AUTH_PRIVKEY: ${AEROFOLD_AUTH_PRIVKEY:?set in .env}
      AEROFOLD_KEY_PEPPER: ${AEROFOLD_KEY_PEPPER:?set in .env}
```

4. **CI workflow 两行**（先 Read server-ci.yml 核现行位；:38/:55 为侦察锚）：up 行 `docker compose -f server/compose.yaml up -d --wait --wait-timeout 120` → `docker compose -f server/compose.yaml -f server/compose.dev.yaml up -d --wait --wait-timeout 120`；down 行 `docker compose -f server/compose.yaml down -v` → `docker compose -f server/compose.yaml -f server/compose.dev.yaml down -v`。integration job（:66-74）**不动**（base `${VAR:-}` 插值对仅起库无害）。
5. **runbook + env.example 同步**：server-deploy.md（Read 定位部署命令区块——首个 ssh 命令块之前的正文区）加一行 `> SEC-03 起 base compose 不带机密默认：本地冒烟 = \`docker compose -f compose.yaml -f compose.dev.yaml up -d --wait\`；ECS 部署流不变（.env 供值，核实实录 2026-10-02）。`；server/.env.example（Read 后定位头注 # 行块）块末追加一行 `# SEC-03：本文件值=dev 默认（与 compose.dev.yaml 同源）——生产 .env 必须全量覆盖`。
6. **验证（静态——本地无 docker，CI-deferred 分层）**：`python -c "import yaml,io; [yaml.safe_load(io.open(f,encoding='utf-8')) for f in ['server/compose.yaml','server/compose.dev.yaml','server/compose.override.yaml.example','.github/workflows/server-ci.yml']]"`（或等价 YAML 语法核对）；`grep -c "LS8+/Ohaq" server/compose.yaml` = 0、`server/compose.dev.yaml` = 1；T1 验证期望第三式复核 = 1/0/1。
7. **提交 c2**：`git add server/compose.yaml server/compose.dev.yaml server/compose.override.yaml.example .github/workflows/server-ci.yml server/.env.example docs/runbooks/server-deploy.md && git commit -m "fix(SEC-03): compose 机密分层——base 清空默认+8080 收 loopback，dev 默认移 compose.dev.yaml（ALLOW=1 显式放行），override 形态入库，CI smoke 叠加 dev 层"`。

**验证期望**
- YAML 四文件语法零错；`grep -c "LS8+/Ohaq"` = main.go 1 / compose.yaml 0 / compose.dev.yaml 1；
- `grep -n "127.0.0.1:8080:8080" server/compose.yaml` 恰 1 行；
- `grep -c "compose.dev.yaml" .github/workflows/server-ci.yml` = 2。

### T3：ECS 核实证据落盘 + S9 KI 登记（零代码）

画像: 性质=登记; 难度=机械; 领域词=[evidence, known-issues, AK]
技能消费: verification-before-completion

**步骤**

1. gate 证据 `.campaign/evidence/sec-ui-hardening/s03-deploy-secrets.md`（先 `mkdir -p .campaign/evidence/sec-ui-hardening/`）。核实实录六行逐字：
```
privkey 对拍 compose 默认 = OVERRIDDEN（生产 .env 已覆盖）
pepper 对拍 compose 默认 = OVERRIDDEN
M2RELAY_TICKET_KEY = SET（relay 票据激活）
8080 宿主监听面 = 127.0.0.1:8080（ECS override 已收 loopback）
compose.override.yaml 存在（结构键 services.{postgres,server}）
六容器 running（server/caddy/iroh-relay/m2relay/postgres/redis）
```
附：双闸设计说明（空值 fail-fast 既有 + 默认值拒启新增）+ 字面量三处同源声明 + CI 实跑 deferred 声明（触发器=CI 首跑，挂起项①）。核实时间 2026-10-02，方式=ssh ecs-prod 只读布尔化输出（授权=2026-10-01 用户裁定；零配置写入、零秘密明文过终端）。
2. KI-028 登记（Read docs/known-issues.md 核表头七列与既有最大编号 KI-027 无冲突后追加）：

```
| KI-028 | 2026-10-02 | SEC-03/S9（既有裁定尊重） | 仓根 .env 含活跃阿里云 AK/SK 明文（gitignored :9，值非空）——git 不泄但同机进程/误提交面存在；2026-09-23 用户裁定「工程环境，不轮换」。可选加固=移出仓根（如 ~/.aerofold/env）+ 工具链改读路径，本单元不动 | 部署机密 | .env 误入 git 事件（gitignore 失效/强制添加）、或 AK 出现异常调用记录、或仓外共享该工作区时——任一触发重议移出/轮换 | open |
```

3. **提交 c3**：`git add docs/known-issues.md && git commit -m "chore(SEC-03): KI-028 根 .env AK 风险登记（尊重 2026-09-23 不轮换裁定，移出仓根为可选路径）"`。

**验证期望**
- `.campaign/evidence/sec-ui-hardening/s03-deploy-secrets.md` 存在且含核实实录六行；
- `grep -c "KI-028" docs/known-issues.md` = 1。

## 单元收口验证

0. 开工前置：`git rev-parse HEAD` 实跑记 BASE 进 ledger（=.caliber/exec/2026-10-02-sec-03-deploy-secrets-plan/progress.md）；`git branch --show-current` 确认 main；工作流 = 直提 main（SEC-01/02 同款 Ruling：程序 charter + 用户 DAG 批准 + 自主决策授权）；基线绿预检 `cd server && go test ./... -count=1`。
1. `cd server && go vet ./...`（零输出）`&& go test ./... -count=1`：`grep -cE "^FAIL|FAIL$"` 输出 0 且 `grep -c "^ok "` = 25（偏差即停查因；注：grep 零匹配退出码 1 属预期——看输出数字非退出码）。
2. YAML 四文件语法核对零错（静态；compose 实跑 CI-deferred 触发器=CI 首跑）。
3. `gofmt -l server/cmd/` 空。
4. `git diff --stat "$BASE"..HEAD` ⊆ G1（本 plan 文档 = bookkeeping 面 Ruling 同前）。
5. gate 证据落盘（T3 产物）+ 程序层结转。

## 风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 | CI compose-smoke 叠加层形态错（缩进/键位） | smoke job 红 | 可逆 | 防：YAML 静态核对 + example 与 dev 层最小面；CI 首跑触发器已挂 |
| R2 | integration job 意外受 base 改动影响 | CI 红 | 可逆 | 防：base 全 `${VAR:-}` 无 `:?`——仅起 postgres/redis 零插值失败面 |
| R3 | ECS 下次部署 base 清默认后起服失败 | 现网更新窗口受阻 | 可逆 | 防：核实实录 .env 双覆盖在案；runbook 注明部署流不变 |
| R4 | 字面量三处漂移（改一处漏两处） | 闸形同虚设 | 可逆 | 防：G5 同源纪律 + T1/T2 验证期望 grep 计数式（1/0/1） |
| R5 | 本地无 docker 未实跑 compose 叠加 | 配置面缺陷逃逸到 CI | 可逆 | 挂起项①：CI 首跑实证，触发器已登记 |

## 技能消费裁定（工序 4 彩排后编排者回写，2026-10-02）

彩排回收检查：Phase 1 零组件名泄漏 ✓；建议表覆盖 T1-T3+收口 ✓；description 摘录 ✓；弃用席零（既有候选全成立）✓；席位在场 ✓。12 项发现全处置（见 ledger）。

| 组件 | 裁定 | 适用面 | 理由 |
|---|---|---|---|
| test-driven-development | 采用 | T1 两段式 RED（compile err→占位+常量→3 例断言失败）→GREEN | Iron Law + "Fails because feature missing" 口径钉 RED 形态 |
| flash-model-code-discipline | 采用 | T1 插锚三段编辑 / T2 五编辑+两新建 YAML+CI 文档 | 纪律 1/3/5/6（嵌套读±20/标识符先读实文/整行两层锚/失败重读禁覆盖） |
| verification-before-completion | 采用 | T1 全量回归 / T2 静态验证与 CI-deferred 诚实表述 / T3 证据落盘 | evidence before assertions；「不可宣称 compose 叠加可用」划界 R5 |
| executing-plans | 采用（部分） | 全任务执行协议 | worktree/branch 子步被直提 main Ruling 显式取代 |
| code-review | 采用（收口） | BASE..HEAD 双轴（Spec 轴=Review Focus 五条预制清单） | fixed point=BASE |
| security-review | 不消费 | — | 关键词零命中；§1 Secrets 要求已被 D1-D4 覆盖并超越；路由锚过期（SEC-02 域） |
