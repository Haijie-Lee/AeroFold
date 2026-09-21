# PoC 工程（U-M0-04 技术栈 / U-M0-05 P2P 引擎 / U-M0-06 探针标定）

从 `/tmp/u04-poc` 迁入。**已剔除** `rust-poc/target/`、`iroh-poc/target/`（827MB）与 512MB `testfile.bin`，仅保留源码与实测输出。

## 目录

| 路径 | 说明 |
|---|---|
| `rust-poc/` | Rust BLAKE3 流式哈希基准（Cargo.toml + src/main.rs） |
| `iroh-poc/` | iroh 1.2.0 双端直连 PoC（回环 256MB） |
| `py_poc.py` | Python BLAKE3 对照基准 |
| `layer_a_calib.py` | U-M0-06 Layer A 探针标定脚本（接口枚举 / MTU / STUN / UDP 三级） |
| `bench/bench.txt` | Rust vs Python 吞吐与内存（各 3 次） |
| `bench/iroh-bench.txt` | iroh 直连吞吐（3 次） |
| `bench/layer-a-calib.txt` | Layer A 标定原始输出 |

## 复现

```bash
cd rust-poc && cargo run --release          # 需自备 512MB 测试文件（脚本内路径可调）
cd ../iroh-poc && cargo run --release       # iroh 1.2.0；注意 crypto_provider / preset / ALPN 三坑
python py_poc.py                            # 需 venv 内 blake3 + psutil
python layer_a_calib.py                     # 需 venv 内 psutil
```

## 关键结论

- Rust **2043 MB/s / 13.5 MB** vs Python **1372 MB/s / 32.3 MB** → 技术栈决策门① 选 Rust + Tauri 2
- iroh 直连 **225 MB/s**（回环，非真实 NAT 环境）；远程节点 ID = 对端公钥，E2E 加密成立
- Layer A：本机网卡枚举中位数 29ms；公共 STUN 全不可达，UDP 53 可达 → 自建 STUN 为 M1 必做项
