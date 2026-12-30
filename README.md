![Apus 图标](icons/apus-128.png)

# Apus

Rust + wgpu 的 Linux 终端模拟器原型。运行需要支持 Vulkan 的图形环境、Fontconfig（含 `fc-match`）和等宽字体。中文建议安装 Noto Sans CJK，彩色 emoji 建议安装 Noto Color Emoji。

## 安装

从 [GitHub Releases](https://github.com/rownix101/Apus/releases/latest) 下载与系统匹配的安装包。运行 `uname -m` 查看架构，`x86_64` 对应 `amd64`，`aarch64` 对应 `arm64`。在只包含所选安装包的目录中执行对应命令。

| 系统 | 安装命令 |
| --- | --- |
| Debian / Ubuntu | `sudo apt install ./apus_*.deb` |
| Fedora | `sudo dnf install ./apus-*.rpm` |
| Arch Linux / Arch Linux ARM | `sudo pacman -U ./apus-*.pkg.tar.zst` |

可下载同一版本的 `SHA256SUMS`，运行 `sha256sum --ignore-missing -c SHA256SUMS` 校验。安装后从应用菜单或命令行启动 `apus`。

## 从源码运行

需要支持 Rust 2024 的稳定版工具链。

```sh
cargo run --locked
# 或指定程序和参数
cargo run --locked -- /bin/bash --noprofile --norc
```

默认打开用户的 shell。滚轮或 Shift + PageUp / PageDown 浏览历史，键入时回到底部。支持基础键盘输入、输入法提交、ANSI 颜色、真彩色、中文双宽字符和窗口尺寸同步。

按 `Ctrl++`（也可用 `Ctrl+=`）放大正文，`Ctrl+-` 缩小，`Ctrl+0` 恢复默认大小。也可以按住 `Ctrl` 滚动鼠标滚轮或触控板。缩放范围为 60% 到 240%，当前窗口的标签页和分屏共用字号。标签栏、窗格标题和命令面板保持原大小。

鼠标左键拖选文字，按 `Ctrl+Shift+C` 复制到系统剪贴板，按 `Ctrl+Shift+V` 粘贴到当前窗格。程序开启括号粘贴模式时，多行内容作为一次粘贴发送。单击终端正文取消选区。在接管鼠标的程序中，按住 `Shift` 再拖选。`Ctrl+C` 仍发送给终端程序。

启用鼠标模式的 TUI（如设置了 `:set mouse=a` 的 Neovim）可以接收鼠标点击、拖动、滚轮和触控板滚动。触屏轻点模拟左键单击，单指上下滑动模拟滚轮。按住 Shift 滚动可浏览终端历史。未启用鼠标模式时，普通屏幕滚动历史，备用屏幕在启用备用滚动模式时将滚动转换为上下方向键。

滚轮和翻页使用 140 毫秒缓动，触控板的像素滚动直接跟手。光标先加速再减速，单格移动用时 60 毫秒，前 30 毫秒完成约 65% 的位移，跨行和远距离移动最长 110 毫秒。连续按方向键会延续同方向的速度。左右键、Home、End 和翻页键触发内容变化时，新旧画面用 120 毫秒交叉淡化。从历史记录按这些键会平滑回到底部，普通键入仍立即返回。动画结束后停止连续重绘。

## Shell 命令

在 Apus 启动的交互式 Bash、Zsh 或 fish 中输入 `apus` 和空格，按 Tab 补全子命令、主题名或分屏方向。例如输入 `apus theme pa` 后按 Tab 可补全为 `apus theme paper`。补全通过会话临时脚本加载，不修改用户配置。

| 命令 | 用途 |
| --- | --- |
| `apus help` | 查看命令用法和快捷键 |
| `apus theme list` | 列出全部内建主题 |
| `apus theme paper` | 将同一 Apus 进程的所有窗口切换到 paper 并保存设置 |
| `apus split right` | 在发出命令的窗格旁新建 shell，方向支持 `left`、`right`、`top`、`bottom` |
| `apus tab new` | 在发出命令的窗口中新建标签页 |

`apus help` 和 `apus theme list` 也可在外部终端运行。其他子命令通过私有 Unix 套接字联系当前 Apus 进程。单独运行 `apus` 仍会启动新实例。若要启动与子命令同名的程序，请指定程序路径。

## 内建主题

![Apus 内建主题面板，正在预览 midnight](docs/themes.png)

按 `Ctrl+Shift+P` 或点击标签栏右侧的主题名打开命令面板。用 `↑` / `↓` 在当前窗口预览，按 `Enter` 或点击主题行应用到同一进程的所有窗口，按 `Esc` 取消。面板打开时，命令输入不会发送给 shell。

- `theme list` 显示主题列表和色样。
- `theme paper` 切换到浅色主题。也可输入 `theme pa` 后按 `Tab` 补全，再按 `Enter`。
- `theme midnight` 恢复默认的深蓝主题。其他内建主题有紫色的 `iris`、深绿的 `pine` 和暖棕色的 `ember`。

主题控制标签栏、分屏标题、终端默认前景和背景，以及 ANSI 前 16 色。应用指定的 16–255 号色和真彩色保持原样。选择保存在 `$XDG_CONFIG_HOME/apus/theme`，默认路径为 `~/.config/apus/theme`。配置缺失或主题名无效时使用 `midnight`。

## 标签页、分屏与多窗口

点击标签栏的 `+` 或按 `Ctrl+Shift+T` 新建 shell。启动参数指定的程序只在首个标签运行。`Ctrl+Tab` 切换到下一个标签页，`Ctrl+Shift+Tab` 切换到上一个。`Alt+1` 到 `Alt+9` 按从左到右的顺序直达第 1 到第 9 个标签页，编号不存在时保持当前页。点击窗格切换输入焦点，`Ctrl+Shift+W` 关闭当前窗格。

- **关闭标签**　点击标签右侧的 `×` 会结束该标签中的所有终端，包括分屏。关闭后台标签不切换当前页。关闭窗口中的最后一个标签时，窗口自动关闭。
- **分屏**　按住另一个标签直接拖进当前终端，靠近左、右、上、下任一边松开。拖动时标题栏提示分屏方向。可以继续往已有窗格中拖入标签，形成嵌套分屏。
- **还原与排序**　拖住窗格顶部的 `::` 标题栏，放回标签栏即可还原为独立标签。沿标签栏拖动标签可以排序。按 `Esc` 取消拖动。
- **拆窗与合并**　把标签或窗格标题拖到所有 Apus 窗口外，松开后会新建窗口。拖回同一进程的另一个窗口时，放到标签栏会加入为标签，放到内容区会分屏。拖动顶部标签会带走整组分屏，拖动窗格标题只移动该终端。移走最后一个标签后空窗口自动关闭。

移动期间原有 PTY、子进程和滚动历史保留。关闭窗口会结束其所有终端。跨窗口拖放使用 X11 全局坐标，有 `DISPLAY` 时优先使用 X11 或 XWayland。仅有原生 Wayland 时无法通过全局坐标识别另一窗口，可按 `Ctrl+Shift+M` 把当前窗格移到最近使用的另一个 Apus 窗口的标签栏。

## 数据流

1. `main.rs` 用 winit 收集窗口事件，alacritty_terminal 在 PTY 线程中按顺序处理输出。合并同一帧的重复重绘通知，协议应答直接转发。
2. `screen.rs` 按终端报告的受影响范围比对字符、颜色和样式，随后释放终端锁。滚动时旋转环形网格并校验内容，复用未变化的行。光标动画只标记前后两个位置。
3. `font.rs` 共享已解析的字体。大批量新字形由最多 4 个 Rayon 工作线程并行展开轮廓，再按首次出现顺序分配图集槽位。缓存未命中的字形批量上传。
4. `raster.wgsl` 为每条字形扫描线筛选相交边，再用 4×4 子像素采样计算非零环绕填充。覆盖率保存在 GPU 存储缓冲区，0 号槽留空。默认字号下图集从 128 个槽位按需增长至 8192 个 20×22 槽位，覆盖率每像素 1 字节，上限约 3.44 MiB。彩色位图另行分配。
5. `screen.rs` 在支持 AVX2 的 x86-64 或支持 NEON 的 ARM64 CPU 上批量检查重复单元格，每组检查 8 个单元格，相邻多组内容完全相同时只打包一次。字形查找使用 512 项直接映射缓存，命中时可跳过哈希表查询。少于 32 个单元格的更新和不支持对应指令集的平台走标量路径。`gpu.rs` 合并相邻的网格更新。每个 GPU 单元格用 8 字节保存字形编号、两个真彩色值和样式位。更新零散时，`scatter.wgsl` 将一次上传的多个补丁并行写入网格。
6. `display.wgsl` 在持久纹理上只重绘变化区域，再由 GPU 将可见行复制到当前窗口图像。整屏变化或翻页淡化时直接绘制整帧。正常显示无需读回显存。

## CPU 与 GPU 异步流水线

默认 `APUS_PIPELINE=auto`。当任一窗格上传至少 128 字节网格或新增至少 16 个字形时，窗口将命令提交和呈现交给专用线程。主线程可以继续处理事件、采集下一帧和准备字形。小更新直接在主线程提交。设置 `APUS_PIPELINE=0` 禁用提交线程，`APUS_PIPELINE=1` 强制每帧使用。线程创建失败时自动回退。

每个窗口最多有一帧等待工作线程完成提交和呈现调用。下一帧写 GPU 缓冲区、重新配置交换链或关闭窗口之前会收完上一次提交，正常绘制无需等待 GPU 空闲。

## GPU 上传缓冲区复用

默认使用 `APUS_UPLOAD=ring`。每个渲染器按需分配 3 个暂存槽，每槽最多 2 MiB。网格、稀疏补丁、字形任务和轮廓共享当帧的槽位。GPU 完成读取并重新映射成功后才允许复用，忙满或空间不足时直接通过队列上传。字形任务和轮廓的 GPU 目标缓冲区及绑定组也会复用，轮廓空间不足时扩容。

`APUS_UPLOAD=reuse` 只复用字形目标缓冲区和绑定组，`APUS_UPLOAD=legacy` 恢复原上传路径。三个模式都可配合 `APUS_PIPELINE` 使用。`APUS_STATS=1` 中的 `staged_bytes` 包含暂存对齐填充。
## 性能基准

默认使用增量渲染。通过 `APUS_RENDERER=direct` 可以只开启增量网格更新，`APUS_RENDERER=full` 可以切换到全量对照。设置 `APUS_STATS=1` 可在启动终端中查看每帧的唤醒次数、上传字节数、写入次数、新字形数、着色和复制面积。测时请关闭日志。

```sh
mkdir -p target
cargo bench --locked --bench render --features bench-ab > target/render.csv
python3 benches/summarize.py target/render.csv
# 真实窗口 PTY 吞吐，运行时请勿向测试窗口输入
cargo run --release --locked -- python3 benches/pty_throughput.py --output target/pty.csv
# X11 / XWayland 桌面，需 python-xlib 和支持 _NET_CLIENT_LIST 的窗口管理器
cargo build --release --locked
XMODIFIERS=@im=none python3 benches/input_latency.py target/release/apus
```


输入基准只向新建的测试窗口交替发送 F5、F6。PTY 子进程收到对应序列后切换背景色，脚本读取窗口像素，预热两次后统计 50 次成功样本的中位数和 P95，并单独报告超时。测试中请保持窗口可见且不要输入。合成按键可能被输入法或桌面环境过滤，结果不包含物理键盘、合成器最终呈现和显示器扫描延迟。

## 验证

```sh
cargo test --locked
# 包括 Vulkan 显存读回和交互式 shell 编辑测试，需中英文字体、Noto Color Emoji、Bash、Zsh 和 fish 4.x
cargo test --locked -- --include-ignored
cargo clippy --locked --all-targets --all-features -- -D warnings
```

## 文字、输入与恢复

- 默认单元格为 10×22 物理像素。合成字符先做 NFC 规范化，剩余附加符号由 Rustybuzz 在单元格内定位。粗体优先使用 Fontconfig 匹配的粗体字形，缺失时回退到普通字体。
- 仓库中的 `vendor/alacritty_terminal` 基于 0.26.0。终端写入时把同一 emoji 的后续码点保存在首格中，复制时保留原始序列。常见家庭组合、职业、肤色、国旗、键帽和带 VS16 的红心各占两列。例如 `A👨‍👩‍👧‍👦B` 共占四列。升级终端依赖时需保留此改动并复测。
- 以 Bash、Zsh 或 fish 启动时，Apus 为当前会话创建临时脚本，通过 `PROMPT_COMMAND`、`ZDOTDIR` 和 `XDG_DATA_DIRS` 加载，不改写用户配置。默认 Backspace 和 Delete 按整组删除 emoji，支持 fish 的 autopair 标准绑定。Bash 和 Zsh 在编辑非 ASCII 文本时通过管道调用当前 Apus 可执行文件计算字素边界。Zsh 启用 `COMBINING_CHARS`，Bash 对默认退格绑定关闭 Readline 的 `bind-tty-special-chars`，防止每次提示时重置按键。Apus 会话中的 Bash 还会关闭 Readline 的活动区域高亮（`enable-active-region`），避免快速粘贴时移动高亮片段造成短暂的错位。括号粘贴仍然开启。
- 普通屏幕进入括号粘贴模式时，Apus 通过前台进程组识别当前 shell，按其实际计宽方式换算光标位置。编辑时保留 shell 的逻辑行，显示和复制时将跨行组合重新排到可用列宽，光标紧跟组合字符。进入嵌套 fish 也能加载删除绑定。自定义按键、覆盖启动变量、跳过启动脚本或清空环境可能使集成失效。备用屏幕保持原有光标行为。
- 支持 F1–F12、方向键、Home、End、Insert、Delete 和翻页键的常用 xterm 修饰键序列。Apus 自身快捷键优先。
- 收到设备异常丢失通知或渲染表面丢失时，窗口尝试重建 GPU 资源，保留现有 PTY、子进程和历史。初始化失败后延迟重试。

## 当前限制

- 每个单元格最多取前 32 个附加码点用于显示。每进程最多登记 16384 种不同的组合，超过后新组合回退到首码点。尚未支持跨单元格的复杂文字塑形。emoji 依赖字体提供对应的 PNG 位图，外观可能为黑白图案，缺失时回退到轮廓、基础字符或替代符号。部分 shell 和 TUI 自行计算列宽，编辑时可能与终端不同步。超长命令超出 shell 编辑器的可视范围时，终端只能重排 shell 实际回显的内容。向上浏览历史时保留原始行布局。
- 每个渲染器可同时缓存 8191 个非空字形，粗体和常规字形分别计数。容量或设备单次轮廓缓冲区不足时，未能分配的字形显示为空心方框。
- 尚未完整支持 Kitty 键盘协议。GPU 重建已通过模拟丢失通知验证，真实驱动重置仍需验证。桌面输入基准限于 X11 / XWayland，未测量物理按键到屏幕发光的总延迟。

## 发布

GitHub Actions 在 Ubuntu 26.04 的 x86_64 和 ARM64 原生 runner 上运行构建、测试和打包。提交到 main、创建 PR 或手动运行时，可从工作流下载构建产物。推送与 Cargo.toml 版本一致的标签（如 `v0.1.1`）后，两个架构都成功才会发布 GitHub Release。

日常开发和测试使用稳定版 Rust。发行包使用独立的 `dist` 配置，保留 Apus、alacritty_terminal 和 vte 的速度优化，其他依赖和标准库偏向体积优化。发行版启用完整 LTO，移除符号和标准库回溯，panic 时直接终止进程。调试崩溃时建议使用普通开发构建。

本地打包需要 Python 3.11+ 和 nFPM 2.49.2。运行以下命令，当前架构的安装包会写入 `dist/`。

```sh
rustup toolchain install nightly-2026-12-26 --profile minimal --component rust-src
packaging/build.sh
```
