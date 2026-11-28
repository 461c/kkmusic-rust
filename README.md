# KKMusic Rust

参照 [461c/YesPlayMusic 的 Windows 客户端](https://github.com/461c/YesPlayMusic/tree/7d4f9b61472987455a4b7f4d42d6204e1f4773ee) 用 Rust 重写的桌面客户端。使用 egui 绘制界面，Rodio 解码并输出音频，Reqwest 请求音乐数据。目前为开发版本。

## 构建

Windows x64 需要 Rust stable MSVC 和 Visual Studio C++ Build Tools。运行 `cargo run --locked --release` 启动应用，运行 `cargo test --locked` 执行测试。GitHub Actions 的 Windows x64 工作流构建便携 EXE 与当前用户 NSIS 安装包。

## 使用

发现页可以浏览歌单以及搜索歌曲、歌单、歌手和专辑。点击曲目开始播放，播放器提供队列、进度、音量和时间轴歌词。Ctrl+F 聚焦搜索，空格播放或暂停，Esc 收起歌词。

默认公开接口的可用性受音乐服务和地区限制。扫码、我的歌单、私人 FM、每日推荐和音质选择使用内置 Rust API 客户端。也可在「设置 → 其它」填写自己信任的兼容服务地址。Windows 将扫码登录凭据保存到当前用户的凭据管理器。系统托盘提供播放、切歌和恢复窗口操作；Ctrl+Alt+P 切换播放，Ctrl+Alt+方向键切歌或调节音量。音频缓存按服务、会话、曲目与音质区分。

音乐库支持创建歌单、添加歌曲和喜欢歌曲。本地搜索会按收藏记录和已打开的歌单、专辑查找内容。人物页支持查看公开动态、排行、关注、粉丝和歌单。播放队列、翻译歌词和音译歌词可跨重启保留，输出设备可在播放设置中切换。

Windows 可从搜索或歌曲菜单打开 MV，播放依赖系统的 Media Foundation 和视频解码器。Windows N 版本需要安装媒体功能包。

「设置 → 缓存」支持按我喜欢、创建、收藏和专辑分别标记封面或完整音频，手动开始或取消更新。任务串行执行，跨启动保留请求预算和冷却期。

尚待对齐的范围包括听歌上报、设置云同步、全部桌面集成，以及逐页布局与动画。尚未完成 Windows 实机逐页对照验收。

原作与图标保留项目 MIT 许可证和原作者署名。
