# API 支持矩阵

服务端把 API 挂载在 `/api` 前缀下，路由与 NeteaseCloudMusicApi 保持一致（例如
`/api/login/qr/key` 对应 Node 版 `/login/qr/key`）。未知端点返回 HTTP 501：

```json
{"code":501,"msg":"该接口暂未实现: /xxx","supported":false,"route":"/xxx"}
```

当前共实现 **81** 个端点（`/api/health` 之外的业务端点），其中覆盖前端旧版 `src/api/*.js`
用到的除上传外的全部 55 个接口。

## 前端核心接口（旧 YesPlayMusic 使用）

| 分组 | 端点 |
|---|---|
| 登录/账号 | `/login`、`/login/cellphone`、`/login/qr/key`、`/login/qr/create`、`/login/qr/check`、`/login/refresh`、`/logout`、`/user/account`、`/user/detail`、`/user/playlist`、`/user/record`、`/user/cloud`、`/user/cloud/detail`、`/user/cloud/del` |
| 发现/推荐 | `/personalized`、`/personal_fm`、`/recommend/songs`、`/recommend/resource`、`/toplist`、`/toplist/artist`、`/top/playlist`、`/top/playlist/highquality`、`/top/song`、`/scrobble`、`/daily_signin` |
| 搜索 | `/search`、`/cloudsearch`、`/search/hot`、`/search/suggest` |
| 歌曲 | `/song/detail`、`/song/url`、`/lyric`、`/like`、`/likelist`、`/fm_trash`、`/check/music` |
| 歌单 | `/playlist/detail`、`/playlist/create`、`/playlist/delete`、`/playlist/subscribe`、`/playlist/tracks`、`/playlist/catlist`、`/playlist/track/all` |
| 专辑 | `/album`、`/album/detail/dynamic`、`/album/new`、`/album/sub`、`/album/sublist`、`/top/album` |
| 歌手 | `/artists`、`/artist/album`、`/artist/mv`、`/artist/sub`、`/artist/sublist`、`/artist/detail`、`/simi/artist`、`/top/artists` |
| MV | `/mv/detail`、`/mv/sub`、`/mv/sublist`、`/mv/url`、`/simi/mv`、`/mv/first`、`/mv/exclusive/rcmd`、`/top/mv` |
| 播放模式 | `/playmode/intelligence/list` |
| 评论 | `/comment/music`、`/comment/album`、`/comment/playlist`、`/comment/hot`、`/comment/like` |
| 用户扩展 | `/user/subcount`、`/user/level`、`/user/follows`、`/user/followeds` |
| 其他 | `/banner`、`/personalized/newsong`、`/toplist/detail`、`/simi/song`、`/simi/playlist`、`/song/url/v1` |

## 已知限制

- **`/cloud`（上传音乐到云盘）**：前端调用该接口需要 multipart 上传、音频元数据解析与 NOS 上传流程，未移植；当前返回 501。
- **`/song/url/v1`**：Node 新版使用 `xeapi` 通道，本实现暂用 `eapi` 通道，可能被网易云风控拒绝（`code: -460`）；前端播放器使用稳定的 `/song/url`。
- **`/playlist/subscribe`**：新版 Node 版会附带 `checkToken` 反作弊参数；本实现未接入反作弊 token，收藏歌单可能失败（取消收藏通常可用）。
- **xeapi / neapi / 反作弊 token**：未实现。依赖 `xeapi`（X25519 动态公钥、响应解密）、`neapi`（动态配置与 Lua 字节码解密）或 `register/checktoken_v2/v3` 的端点不在支持列表内。
- **代理**：支持 HTTP/SOCKS 代理（需开启 `--allow-client-overrides`），PAC 代理明确返回 502。
- **客户端 `domain`/`proxy` 覆盖**：默认禁用，避免 SSRF 与开放代理风险。

## 未移植的 Node 模块

NeteaseCloudMusicApi 4.42.1 的 `module/` 下约有 459 个脚本，本实现按需移植了前端闭环与常用公共端点；其余端点（电台、播客、直播、听书、动态、视频、云盘上传、部分登录/风控增强接口等）尚未实现，均会稳定返回 501，不会落入 SPA。

## 加密与兼容性说明

- 已实现 `weapi`（AES-128-CBC 双层 + 裸 RSA 模幂）、`eapi`（MD5 + AES-128-ECB，支持 `e_r` 响应解密与 `x-aeapi` gzip 形式）、`linuxapi`、`api` 明文。
- 响应业务码语义与 Node 版一致：`code` 决定 HTTP 状态；`201/302/400/502/800/801/802/803` 归并为 200；`301` 时 `msg` 置为“需要登录”。
- `login/qr/check` 会把 Set-Cookie 拼进 `body.cookie`；`login`/`login/cellphone` 成功时同样返回 `body.cookie` 并下发 `Set-Cookie`（已去除 `Domain`）。
