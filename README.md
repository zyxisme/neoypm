# NeoYPM · Rust 全栈重写版

将 [YesPlayMusic](https://github.com/qier222/YesPlayMusic) 的前端体验与
[MFC-Creations/NeteaseCloudMusicApi](https://github.com/MFC-Creations/NeteaseCloudMusicApi)
融合，并以 **NeoYPM** 为名用 Rust 全栈重写：

- **一个 musl 静态二进制**：内嵌 axum 服务端、网易云 API 和 Leptos/WASM 前端，运行时不需要 Node、Python 或任何动态库。
- **同源融合**：API 统一挂载在 `/api/*`，与前端同源，无跨域问题。
- **原版 UI 设计**：前端界面完整保留 YesPlayMusic v0.4.x 网易云版设计（顶部导航、封面网格、底部播放器、全屏歌词、发现/搜索/歌单/专辑/歌手/音乐库/登录/设置等），仅将实现重写为 Rust/Leptos。
- **Chrome 99 目标**：JS 产物经 esbuild `--target=chrome99` 降级，WASM 只启用 Chrome 99 已支持的特性，并在真实 Chromium 99 中做过端到端冒烟测试。

## 特性

- 网易云登录：扫码 / 手机 / 邮箱，退出登录
- 发现音乐、推荐歌单、新歌速递、排行榜、新碟上架
- 搜索歌曲 / 歌单 / 专辑 / 歌手
- 歌单、专辑、歌手详情，歌曲播放队列
- 播放器：播放/暂停、上一首/下一首、进度、音量、静音、顺序/列表循环/单曲循环/随机
- 歌词：LRC 解析与逐行高亮
- 音乐库：我的歌单、喜欢的音乐、收藏专辑、关注歌手、音乐云盘
- 歌曲下载：右键「下载」、播放栏下载按钮或歌单/专辑页「下载全部」，把音频、歌曲信息、歌词、封面与专辑信息存入浏览器 IndexedDB，已下载歌曲优先本地播放、可完全离线使用；「已下载」页支持排序、搜索、多选与中断后重试，删除下载（单曲、多选、清空）均有二次确认；可在设置中单独配置下载默认音质。下载不会过期，也不会因版本更新被清除
- 每日推荐、私人 FM、红心歌曲
- 深色/浅色主题、音质设置、PWA（manifest + service worker）
- 原生 HTTPS：内置 rustls（无需 OpenSSL），支持 ALPN/HTTP/2
- 兼容旧版 YesPlayMusic 的 `settings` localStorage 字段（外观 / 音质迁移）

Electron 专属能力（全局快捷键、MPRIS、Touch Bar、Discord RPC、本地音乐等）未包含在 Web 版本中。

## 快速开始

### 构建

需要 Rust 1.100.1+、musl 交叉编译器、wasm-bindgen、wasm-opt、esbuild：

```bash
rustup target add x86_64-unknown-linux-musl wasm32-unknown-unknown
cargo install --version 0.2.130 wasm-bindgen-cli   # 或下载官方预编译包
# Debian/Ubuntu: apt-get install binaryen esbuild musl-tools
cargo xtask dist
```

产物位于 `target/x86_64-unknown-linux-musl/release/neoypm`，单文件静态链接，可直接运行。版本号在编译时自动写入：优先使用 `NEOYPM_VERSION` 环境变量，否则取最近的 `v*` Git 标签（`git describe`），再退回 `Cargo.toml` 的 workspace 版本；`neoypm --version` 与 `/api/health` 均使用该版本。

```bash
./target/x86_64-unknown-linux-musl/release/neoypm --port 3000
```

然后打开 `http://localhost:3000`。

开发构建细节、测试与架构说明见 [agent.md](agent.md)。

### 常用参数 / 环境变量

| 参数 | 环境变量 | 默认值 | 说明 |
|---|---|---|---|
| `--port` | `NEOYPM_PORT` / `PORT` | `3000` | 监听端口 |
| `--host` | `NEOYPM_HOST` | `0.0.0.0` | 监听地址 |
| `--data-dir` | `NEOYPM_DATA_DIR` | `./data` | `anonymous_token`、`device_id` 存放目录 |
| `--allow-client-overrides` | `NEOYPM_ALLOW_CLIENT_OVERRIDES` | 关闭 | 允许客户端通过 query 指定 `domain`/`proxy`（有 SSRF/开放代理风险，默认禁止） |
| `--dist-dir` | `NEOYPM_DIST_DIR` | 内嵌资源 | 开发时改为从磁盘读取前端产物 |
| `--no-bootstrap` | `NEOYPM_NO_BOOTSTRAP` | 关闭 | 跳过启动时的匿名 token 注册 |
| `--tls-cert` | `NEOYPM_TLS_CERT` | 无 | PEM 证书链文件路径；提供后启用原生 HTTPS |
| `--tls-key` | `NEOYPM_TLS_KEY` | 无 | PEM 私钥文件路径（需与 `--tls-cert` 同时提供） |

原生 HTTPS 示例：

```bash
./neoypm --port 3443 --tls-cert cert.pem --tls-key key.pem
# 启动日志：NeoYPM 已启动: https://0.0.0.0:3443
```

另外支持 `NETEASE_COOKIE` 环境变量作为兜底登录 Cookie；`RUST_LOG` 控制日志级别。

## 文档

- [API 支持情况](docs/api-support.md)
- [部署说明](docs/deployment.md)
- [开发与 Agent 指南](agent.md)

## 许可证与致谢

- 本项目基于 MIT License，保留上游 YesPlayMusic 的版权声明。
- 网易云 API 行为与部分常量来自 MIT 许可的
  [MFC-Creations/NeteaseCloudMusicApi](https://github.com/MFC-Creations/NeteaseCloudMusicApi)（原作者 Binaryify）。
- 字体 Barlow 与图标资源来自原 YesPlayMusic 项目。
