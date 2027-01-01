# 运行基准

结果概览见[四款终端的性能基准](i18n/README.zh-CN.md#性能基准)。[汇总 CSV](benchmarks.csv) 列出常规测试、按键分段计时和持续滚动测试的单位、有效样本数和分位数。

## 测试环境与方法

2027-01-01 在同一台 AMD Ryzen 5 5500、Radeon RX 580 2048SP、Mesa 26.3.3 机器上对比 Apus 0.2.1 工作区（release）、Kitty 0.51.1、Alacritty 0.17.0（94e7c887）和 Ghostty 1.4.0-arch2.1。四端依次运行，使用独立的无头 Mutter 51.2 会话、1600 × 1000 的 60 Hz 虚拟显示器和 XWayland 26.1.0。测试合成器使用硬件渲染。用临时配置目录隔离桌面设置，关闭 GTK 辅助功能服务连接。独立会话没有用户 systemd 和通知服务，Kitty 启动日志提示无法创建 scope 和获取通知能力。

四端均设为 100 列 × 30 行、10,000 行历史。按本机字体将 Kitty 字符格宽高分别增加 1 和 2 像素，Alacritty 宽度增加 1 像素，Ghostty 高度增加 1 像素并关闭 GTK 标题栏和单实例模式。预检会等待网格达到指定行列数，核对两种后端的正文实际为 1000 × 660 像素，且 PTY 子进程的父进程就是当前终端。除上述设置，保留各端的默认字体和渲染策略。

每组轮换终端顺序。四组中每个终端各占一次第一、第二、第三和第四位，每种有先后顺序的相邻组合各出现一次。图片计时跳过未确认支持的终端。除另有说明外，取全部有效样本的中位数（P50），至少 20 个样本才报告 P95，使用 Python `statistics.quantiles` 的默认排位法。差距小且跨组换位的结果不能视为稳定领先。

## 启动、滚动和内存

以下项目使用原生 Wayland。各端先预热一次，再分别计时启动 12 次。计时从创建进程到主窗口首次附加缓冲区并提交，使用 `/bin/sleep` 避开交互式 shell 初始化。逐行滚动分别使用空行和 `a very short line`，每端每种内容测 4 × 1,001 次写入与光标位置回复。累计写入 10,000 行后再批量写入 50,000 行。批量和进程 PSS 均取 4 组中位数，PSS 取自终端进程的 `/proc/<pid>/smaps_rollup`。逐行耗时受协议回复与调度影响，不能用来估算按键延迟。

| 耗时与内存占用 (P50 ↓) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| 启动至主窗口首次提交内容 | 54.13 ms | 130.34 ms | 82.61 ms | 197.38 ms |
| 空行逐行滚动，PTY 往返 | 14.7 µs | 818.7 µs | 26.3 µs | 23.1 µs |
| 短文本逐行滚动，PTY 往返 | 14.7 µs | 803.5 µs | 28.9 µs | 23.6 µs |
| 历史满后批量滚动 50,000 行空行 | 1.52 ms | 14.30 ms | 1.58 ms | 1.75 ms |
| 历史满后批量滚动 50,000 行短文本 | 3.38 ms | 15.66 ms | 14.52 ms | 30.95 ms |
| 终端进程 PSS（写入短文本前 / 写入 10,000 行后） | 25.3 / 49.7 MiB | 67.2 / 98.7 MiB | 40.6 / 64.0 MiB | 74.1 / 82.7 MiB |

## 原生 Wayland 吞吐量

每组按负载预热后测量 6 轮，每轮每项写入约 8 MiB，每端每项共 24 个样本。计时从写入 PTY 开始，到收到最后一次光标位置报告为止。图像数据量包含 Base64 和控制序列。吞吐量只反映终端接收和处理输入流的速度，不含等待画面显示的时间。

| PTY 吞吐量 (P50, MiB/s ↑) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| ASCII | 403.2 | 231.6 | 104.2 | 393.3 |
| 中英文日志 | 397.7 | 138.2 | 121.3 | 303.7 |
| CSI 控制序列 | 194.7 | 83.0 | 109.2 | 124.2 |
| 连续中文自动换行 | 411.3 | 146.5 | 123.6 | 400.1 |
| 多语言混排 | 407.7 | 141.5 | 129.3 | 380.6 |
| 组合 emoji | 186.9 | 101.7 | 125.3 | 65.9 |
| RGB 图片 | 412.4 | 305.5 | — | 400.3 |
| RGBA 图片 | 416.8 | 338.4 | — | 403.7 |
| PNG 图片 | 409.0 | 312.1 | — | 401.5 |

本次四端对照中，Apus 的九项中位吞吐量均最高。与 Ghostty 相比，ASCII、连续中文、多语言混排和 PNG 分别快 2.5%、2.8%、7.1% 和 1.9%。其他类别沿用同机上一版数据。

另将优化前的 Apus、当前 Apus 和 Ghostty 按全部六种次序各运行一组，每组每项取 6 个样本，共 36 个。下表单独汇总这六组，增幅使用未舍入的中位数计算。末列统计当前 Apus 单组中位数高于 Ghostty 的组数。

| 六组对照 (MiB/s ↑) | Apus 优化前 | Apus 当前 | Ghostty | 相对旧版 | 相对 Ghostty | 领先组数 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ASCII | 390.1 | 410.1 | 398.4 | +5.1% | +2.9% | 6 / 6 |
| 中英文日志 | 325.7 | 402.1 | 306.1 | +23.5% | +31.4% | 6 / 6 |
| CSI 控制序列 | 181.9 | 194.9 | 124.2 | +7.1% | +56.9% | 6 / 6 |
| 连续中文自动换行 | 319.7 | 397.9 | 387.3 | +24.5% | +2.7% | 4 / 6 |
| 多语言混排 | 299.1 | 394.5 | 365.7 | +31.9% | +7.9% | 5 / 6 |
| 组合 emoji | 172.6 | 180.3 | 64.5 | +4.4% | +179.4% | 6 / 6 |
| RGB 图片 | 398.7 | 402.4 | 398.8 | +0.9% | +0.9% | 5 / 6 |
| RGBA 图片 | 408.2 | 410.5 | 397.4 | +0.6% | +3.3% | 6 / 6 |
| PNG 图片 | 367.8 | 402.1 | 394.0 | +9.3% | +2.0% | 6 / 6 |

两组实验中，四项的整体排序一致。六组对照中，连续中文有两组低于 Ghostty，多语言混排有一组低于 Ghostty。小幅领先不宜解读为稳定的显著优势。

新版本在默认样式的空白行尾成批写入字符，按段更新行的占用范围。U+4E00～U+9FFF 的连续汉字按每字 3 个 UTF-8 字节、2 个字符格处理。遇到组合标记、行尾空间不足或其他字符时，继续按原规则处理。图片传输仍包含 Base64、解码和协议处理，未跳过重复图片。

Linux 下，单次读取循环累计处理 8 KiB 后，后续大批输出可以交给独立解析线程。五个 80 KiB 缓冲区共占 400 KiB，比旧版增加 304 KiB。每块以 64 KiB 为目标，额外 16 KiB 允许末次读取跨过目标。持续输出期间遇到暂时无数据时每块最多重试两次。读取约 2 MiB 或用时达到 5 ms 后停止派发，等待已排队的解析完成再返回事件循环，5 ms 不代表延迟上限。短输入仍直接解析。

### 增大读取批次后的按键复查

在独立 XWayland 会话中，用 `emoji_scroll.py` 每批写 128 行，目标频率 120 Hz，约 15,360 行/秒。两个版本正序、逆序各跑一次，每次预热 1 秒再测 3 秒，每版每项共 136 次按键。按键至窗口标记变化的 P50 / P95 如下。组合 emoji 回显略慢，只有两轮数据，尚不能判断这一差异是否稳定。下文的常规回显使用每批 8 行的负载。

| 滚动时回显 (ms ↓) | Apus 优化前 | Apus 当前 |
| --- | ---: | ---: |
| ASCII | 1.606 / 2.006 | 1.506 / 1.837 |
| 组合 emoji | 1.558 / 2.161 | 1.594 / 2.244 |

## 按键与缓存图片移动

按键、缓存图片移动和图片重传共 13 项常规延迟测试。按每轮的中位数比较，Apus 在四轮的每一项中都最低。XWayland 逐列移动的 P95 则是 Kitty 略低。持续滚动时的回显另行统计。

每个后端、每端每个支持的项目均为 4 组，每组预热后测量 50 次，共 200 个样本。按键预热 2 次，图片预热 6 次。按键只发给通过进程号校验的私有 Mutter 会话。两种后端的计时起止点不同，均未测量从物理按键到显示器发光的全过程。

### XWayland 按键回显

四端都从调用 Mutter 虚拟键盘接口发出按键开始计时，经过 PTY 子进程回显，到 `XGetImage` 确认目标像素变化为止。每两次读回之间休眠 50 µs。不同终端在同一组使用相同的随机种子，样本间的休眠时间在 16.67～33.33 ms 内均匀取值，降低固定间隔与 60 Hz 刷新周期同步的影响。三项合计 2,400 次正式按键均未超时。

字母测试输入并擦除英文单词，同时核对字形和光标。空格和退格测试核对光标的新旧位置。背景测试交替发送 F5、F6，在光标隐藏时整屏切换黑白背景。先前两端对照使用桌面 `XSendEvent` 直发事件，本轮使用统一的合成器输入路径，包含请求开销，跨轮绝对值不能直接比较。

| 按键至窗口读回 (P50 / P95, ms ↓) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| 按键至字母出现或擦除 | 0.948 / 2.144 | 1.266 / 2.804 | 1.222 / 2.879 | 18.602 / 26.206 |
| 按键至光标移动 | 0.923 / 2.037 | 1.218 / 2.858 | 1.217 / 2.386 | 18.760 / 26.151 |
| 按键至背景变色 | 0.953 / 2.359 | 1.228 / 2.616 | 1.243 / 3.015 | 18.498 / 25.639 |

### XWayland 图片更新延迟

四端均在两种后端发送 Kitty 图片协议 `a=q` 查询和光标位置查询。Alacritty 能回复光标位置，但没有返回图片查询的成功应答，后续窗口读回也未显示图片。相关项目用「—」标明，防止将跳过图片处理的速度计为有效结果。

同一组固定种子的 384 × 256 图片显示为 48 列 × 12 行（480 × 264 像素）。`move` 在第 1 和第 51 列间跳转，`glide` 每次移动一列，旧图和新图大面积重叠。两项只发送放置指令。重传则每次写入完整图片。数据预先生成，从子进程写入 PTY 计时，直到一次读回同时确认新位置有图、移出区域恢复黑色。轮换每组的起始项目，休眠间隔与 XWayland 按键测试相同。三端五项共 3,000 个正式样本。

| PTY 写入至窗口读回 (P50 / P95, ms ↓) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| 缓存 RGB 图片移动 50 列 | 0.484 / 1.771 | 0.824 / 1.813 | — | 0.965 / 2.639 |
| 缓存 RGB 图片逐列移动 | 0.496 / 1.850 | 0.815 / 1.808 | — | 1.021 / 2.859 |
| RGB 重传 | 1.882 / 3.542 | 4.095 / 5.469 | — | 10.950 / 18.461 |
| RGBA 重传 | 2.113 / 3.041 | 4.255 / 4.734 | — | 10.077 / 18.861 |
| PNG 重传 | 1.982 / 2.695 | 4.178 / 5.616 | — | 10.051 / 18.296 |

Apus 两种缓存移动的中位延迟均最低。逐列移动时，Apus 的 P95 比 Kitty 高 0.042 ms。

### 原生 Wayland 提交延迟

使用客户端协议跟踪。按键以收到 `wl_keyboard.key` 为起点，图片以子进程开始向 PTY 写入放置命令为起点。终点为主表面提交新缓冲区或同步子表面变更，包括仅改变子表面位置的提交。每次触发后休眠 42 ms。脚本按序核对按键、PTY 输入和提交，发现丢失或乱序则报错。跟踪含日志开销，不含合成器绘制与显示器扫描。

| 至内容提交 (P50 / P95, ms ↓) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| 按键至字母出现或擦除 | 0.163 / 0.199 | 0.334 / 0.436 | 0.541 / 0.625 | 17.193 / 24.811 |
| 按键至光标移动 | 0.161 / 0.194 | 0.324 / 0.382 | 0.525 / 0.618 | 17.214 / 24.767 |
| 按键至背景变色 | 0.178 / 0.221 | 0.358 / 0.422 | 0.524 / 0.639 | 16.906 / 24.689 |
| 缓存 RGB 图片移动 50 列 | 0.084 / 0.101 | 0.234 / 0.281 | — | 16.902 / 24.773 |
| 缓存 RGB 图片逐列移动 | 0.084 / 0.102 | 0.249 / 0.303 | — | 16.746 / 24.758 |

下表将同一批按键分成两段，以子进程读到按键、即将写回的时间为界。两段的分位数独立计算，不能直接相加。Ghostty 在本机的主要等待时间出现在回写后，其提交耗时中位数接近 60 Hz 的一个刷新周期。不同桌面、刷新率或应用配置可能改变排序。

| 原生 Wayland 分段 (P50 / P95, µs ↓) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| 字母输入与擦除，按键到 PTY | 65.0 / 79.9 | 102.0 / 128.0 | 101.0 / 122.0 | 152.0 / 197.0 |
| 字母输入与擦除，PTY 到提交 | 96.0 / 125.0 | 225.0 / 324.4 | 439.0 / 514.7 | 17009.0 / 24661.8 |
| 光标移动，按键到 PTY | 65.0 / 77.0 | 106.5 / 130.8 | 97.0 / 120.0 | 151.0 / 200.0 |
| 光标移动，PTY 到提交 | 94.0 / 121.9 | 215.0 / 262.0 | 424.5 / 505.9 | 17080.5 / 24551.6 |
| 背景变色，按键到 PTY | 64.0 / 82.0 | 106.0 / 131.0 | 99.0 / 121.0 | 143.0 / 169.0 |
| 背景变色，PTY 到提交 | 114.0 / 144.0 | 251.0 / 300.0 | 420.0 / 495.8 | 16777.5 / 24539.2 |

### 持续滚动时的回显

在相同配置的独立 XWayland 会话中，`emoji_scroll.py` 在正文第一行保留两个独立的颜色标记，分别指示按键回显和滚动进度。预热 1 秒后，每组持续测量 6 秒。子进程以 120 Hz 的目标频率每次写入 8 行，按固定随机种子每隔 32～58 ms 触发一次 F5 或 F6，上一次回显完成后才发送下一次。窗口读回之间休眠 500 µs。这里的行数指子进程写入的逻辑行，组合字符在各终端可能占用不同的列数。

每端每项合并 4 组，共 527～535 次按键。四端各项的写入速率中位数均为 960 行/秒。此测试的负载、读回间隔和回显内容与空闲按键测试不同。

| 按键至标记变化 (P50 / P95, ms ↓) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| ASCII 滚动 | 1.512 / 2.800 | 26.032 / 34.270 | 12.764 / 30.243 | 9.901 / 18.423 |
| 单个 emoji 滚动 | 1.505 / 2.971 | 26.471 / 34.363 | 12.368 / 31.517 | 10.320 / 18.089 |
| 组合 emoji 滚动 | 1.501 / 2.421 | 24.836 / 33.282 | 9.507 / 24.920 | 32.679 / 45.248 |

| 窗口滚动标记变化频率 (P50, 次/秒) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| ASCII 滚动 | 120.1 | 60.1 | 60.1 | 60.1 |
| 单个 emoji 滚动 | 120.1 | 60.0 | 60.1 | 60.1 |
| 组合 emoji 滚动 | 120.1 | 60.1 | 60.0 | 60.0 |

每秒窗口标记变化次数取四组速率的中位数。即使虚拟显示器是 60 Hz，也能在两次合成之间读回多次窗口变化。此项不能换算成肉眼看到的帧率。

另在全新窗口里，用一次 F5 触发 8 行共 392 个互不相同的宽符号及颜色标记。每端取 4 个新窗口的中位数。字体回退和实际可用的字形可能不同，结果包含字体查找、字形准备和回显。

| 首批宽符号 (P50, ms ↓) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| 按键至标记变化 | 11.256 | 172.047 | 71.553 | 173.877 |

### 实现与回退

Linux 下，队列空闲时可直接向非阻塞 PTY 写入不超过 64 字节的输入。遇到部分写入、粘贴积压或未处理的窗口尺寸变化时，后续输入按顺序排队。增量渲染可在提示符绘制后异步缓存当前样式的 94 个可打印 ASCII 字形。缓存未就绪时，按键无需等待 GPU 读回。

局部更新会核对窗格、装饰和已显示的内容。缓存图片平移要求源图及采样区域不变，且能正确恢复原位置的背景。XWayland 通过 Present 完成事件避开在途帧，使用临时像素图处理重叠移动。原生 Wayland 使用同步且不接收输入的子表面，复用图片时只需改变位置。后者要求 `wl_subcompositor`、`wp_viewporter` 和可对齐的整数缩放。动画、遮挡、裁剪、资源忙或其他不满足条件的场景回退到 Vulkan。可用 `APUS_X11_BLIT=0` 和 `APUS_WAYLAND_LAYERS=0` 分别关闭两种局部更新。

## 历史 PTY 吞吐量对照

下表记录上一轮 PTY 吞吐量优化，优化前版本取自同一工作区，包含已有图片支持。三端交替运行同一脚本，每项取 24 个样本的中位数，单位为 MiB/s。增幅和倍率用未取整的中位数计算。

| 负载 | Apus 优化前 | Apus 优化后 | kitty | Apus 增幅 | 优化后 / kitty |
|---|---:|---:|---:|---:|---:|
| ASCII | 311.1 | 383.1 | 236.0 | +23.1% | 1.62× |
| 中英文日志 | 218.8 | 311.5 | 139.0 | +42.4% | 2.24× |
| CSI 控制序列 | 145.9 | 160.6 | 83.3 | +10.1% | 1.93× |
| 连续中文自动换行 | 234.3 | 329.4 | 146.1 | +40.6% | 2.25× |
| 多语言混排 | 223.6 | 314.1 | 141.5 | +40.5% | 2.22× |
| 组合 emoji | 136.3 | 172.3 | 102.7 | +26.4% | 1.68× |
| RGB 图片 | 374.5 | 399.1 | 303.5 | +6.6% | 1.32× |
| RGBA 图片 | 399.1 | 405.4 | 334.6 | +1.6% | 1.21× |
| PNG 图片 | 338.5 | 369.7 | 309.0 | +9.2% | 1.20× |

该历史版本在 Linux 下，一次 PTY 读取循环累计达到 8 KiB 后，下一次持续输出可由独立线程解析。读取和解析共用三个 32 KiB 缓冲区，每批约 256 KiB 后回到事件循环。短输入直接解析。每个触发并行处理的会话会增加一个线程和 96 KiB 数据缓冲，空闲时线程阻塞等待。吞吐结果没有衡量 CPU 总用量或功耗。

屏幕采集会批量处理行尾相同的空白单元格。图片重传可复用上一帧已释放的同尺寸纹理和绑定，位置不变时还会复用顶点缓冲。按下文离屏参数复测，增量模式整帧 P50 从 140.4 降至 130.8 µs（静态图）、327.5 降至 306.3 µs（RGB 重传）、364.7 降至 342.8 µs（随机 PNG 重传）。此前离屏移动图片从 143.7 变为 145.1 µs。离屏基准不经过窗口系统，无法反映本次窗口局部更新的收益。

## 复测命令

### 四端同机对照

请在仓库根目录运行。需要 Linux、硬件图形驱动、Mutter、XWayland、`dbus-run-session`、带微秒时间戳的 libwayland、Python 3.11 或更高版本、PyGObject、python-xlib，以及上方三个对照终端。下面假定系统 Python 可导入 `gi`，虚拟环境继承系统包。请为每次运行指定不存在的输出目录。

```sh
cargo build --release --locked
/usr/bin/python3 -m venv --system-site-packages target/terminal-venv
target/terminal-venv/bin/python -m pip install python-xlib
target/terminal-venv/bin/python -B benches/compare_terminals.py --out target/terminals
target/terminal-venv/bin/python -B benches/compare_terminals.py --out target/terminals-load --groups load
```

本次吞吐量复测仅需下列命令。第二条使用改动前保存的 release 二进制文件，将路径替换为实际位置。它按六种顺序轮换当前 Apus、Ghostty 和旧版 Apus。

```sh
target/terminal-venv/bin/python -B benches/compare_terminals.py --out target/throughput --groups pty
target/terminal-venv/bin/python -B benches/compare_terminals.py --out target/throughput-ab --before /path/to/previous/apus
```

完整测试的第一条命令运行 `startup scroll pty native keys images pixels`，第二条追加持续滚动与冷字形测试。用 `--groups` 选择其中一项或多项，用 `--rounds 1` 快速检查环境。默认 4 组。若网格校验失败，按本机字体调整 `benches/compare_terminals.py` 的 `commands()` 字符格偏移。

`summary.csv` 汇总分位数，`samples.csv` 记录正式样本。`keys.csv` 和 `native.csv` 另含预热数据，后者含按键到 PTY、PTY 到提交和总耗时。`probe-*.json` 记录网格尺寸、父进程和协议应答，`versions.txt` 记录版本，`pixels.csv` 和 `pixel-check-*.csv` 记录像素校验。`load-*.json` 保留每组滚动负载统计。重复汇总时剔除标记为 `warmup` 的行。详情见[四端窗口像素检查](#四端窗口像素检查)。

### 单项与历史基准

以下保留独立脚本和早期两端对照的运行方法。它们可单独排查问题，复现上方四端数据请使用统一脚本。

默认使用增量渲染。通过 `APUS_RENDERER=direct` 可以只开启增量网格更新，`APUS_RENDERER=full` 可以切换到全量对照。设置 `APUS_STATS=1` 可在启动终端中查看每帧的唤醒次数、上传字节数、写入次数、新字形数、着色和复制面积。测时请关闭日志。

```sh
mkdir -p target
# Wayland 首帧，可追加第二个二进制路径交替对比
cargo build --release --locked
python3 benches/startup.py target/release/apus
# Wayland 下自动对比九项吞吐，追加 --before 旧二进制路径可做三方对照
python3 benches/compare_pty.py
cargo bench --locked --bench render --features bench-ab > target/render.csv
python3 benches/summarize.py target/render.csv
# 按轮次交替测试主题，名称可替换为已安装、cell_width 相同的自定义主题
APUS_BENCH_THEMES=midnight,iris APUS_CASES=typing,scroll,cjk,emoji_mixed APUS_ROUNDS=6 cargo bench --locked --bench render > target/themes.csv
python3 benches/summarize.py target/themes.csv
# 真实窗口 PTY 吞吐，运行时请勿向测试窗口输入
cargo run --release --locked -- python3 benches/pty_throughput.py --output target/pty.csv
# 单独测量文本解析与网格写入
cargo test --release --locked --test text_throughput -- --ignored --nocapture
# 单独测量网格滚动，不经过 PTY 和窗口
cargo test --release --locked --test scroll_latency -- --ignored --nocapture
# 主屏幕回滚延迟与内存，须作为 Apus 的直接子进程运行
target/release/apus python3 benches/scrollback.py --output target/scrollback.csv
# 仅测试原生 Wayland，排除 XWayland 回退
env -u DISPLAY -u APUS_BACKEND target/release/apus python3 benches/pty_throughput.py --output target/pty-wayland.csv
# 分别测试连续中文自动换行、多语言混排和组合 emoji
env -u DISPLAY -u APUS_BACKEND target/release/apus python3 benches/pty_throughput.py --unicode-detail --output target/pty-unicode.csv
# X11 / XWayland 桌面，需 python-xlib 和支持 _NET_CLIENT_LIST 的窗口管理器
XMODIFIERS=@im=none python3 benches/input_latency.py target/release/apus --compare-kitty --poll-us 50 --output target/background.csv
XMODIFIERS=@im=none python3 benches/input_latency.py target/release/apus --compare-kitty --poll-us 50 --text --output target/text.csv
XMODIFIERS=@im=none python3 benches/input_latency.py target/release/apus --compare-kitty --poll-us 50 --cursor --output target/cursor.csv
# 对比 XWayland 局部更新与 Vulkan 渲染的正文像素
XMODIFIERS=@im=none python3 benches/check_x11.py target/release/apus
# 原生 Wayland，需 Mutter、dbus-run-session、PyGObject 和提供微秒时间戳的 libwayland
# --out 指向尚不存在的目录。本机将 kitty 的 9 × 20 字符格调到 10 × 22
/usr/bin/python3 -B benches/wayland_latency.py target/release/apus --compare-kitty --kitty-cell-adjust 1px 2px --rounds 2 --samples 25 --out target/wayland-latency
```

设置 `APUS_BENCH_THEMES` 后，离屏基准使用增量渲染，CSV 的 `mode` 列记录主题名。每组先预热 32 帧，测量终端正文渲染，排除主题加载、标签栏和窗口合成。单独比较配色时，保持字体、字号和动画参数一致。

启动基准使用临时配置，逐组预热后报告从启动进程到 Wayland 主窗口首次提交内容的中位耗时。默认比较内建主题和仅改背景色的自定义主题。追加 `--font "已安装的字体族名"` 可测试 10 个共用该字体的主题。测试会短暂打开多个窗口，使用 `/bin/sleep` 排除交互式 shell 初始化，不包含合成器显示首帧的等待时间。

PTY 基准通过最后一次光标位置报告确认解析完成，单位为 MiB/s。比较时请保持终端行列数和测试数据量相同。这个数值不包含合成器最终呈现的等待时间。

`text_throughput` 在 100 列 × 30 行的备用屏幕上回放文本，测量解析与网格写入吞吐量，排除 PTY、窗口和 GPU。每次输入约 16 KiB，每轮约 4 MiB，预热一轮后取七轮中位数。分别测试中文、中英文混排、纯 ASCII 整行覆盖，以及中文和 ASCII 交替覆盖。另测中文和 ASCII 连续滚动，用于检查追加写入性能。

`scroll_latency` 默认以 23 微秒的间隔触发单行滚动（可用 `APUS_SCROLL_GAP_US` 调整），分别测量空行和直接写入短文本时的网格操作，报告纳秒级 P50、P95、P99、P99.9 和超过 500 纳秒的样本数。计时排除首行分配和行间等待。

`scrollback.py` 测量从写入到收到光标报告的 PTY 往返时间，包含协议回复和线程调度。光标报告和窗口尺寸等回复直接进入对应会话的 PTY 写队列，窗口线程仍负责重绘。该测试不测量屏幕显示延迟。回滚基准默认输出空行，可用 `--text "a very short line"` 改为短文本。它在主屏幕逐行测量前 1,001 行的 PTY 往返时间，随后写满 10,000 行历史，再滚动 50,000 行。CSV 的 `us` 记录本批总微秒数，`count` 记录本批行数。在第 0、40 和 10,000 行采集 Apus 进程的 PSS 和匿名内存，单位为 KiB，需要能读取父进程的 `/proc/<pid>/smaps_rollup`。

在 XWayland 下单独运行 `input_latency.py` 时，只向新建的测试窗口发送合成按键。默认交替发送 F5、F6，测量隐藏光标时的整屏背景切换。`--cursor` 交替发送空格和退格，核对光标的新旧位置。`--text` 输入和擦除英文单词，同时核对字形和光标。两次像素读取之间默认休眠 500 µs，本轮使用 `--poll-us 50`。`--output` 保存每个样本并标记预热阶段。任一变化超时都会中止测试。请保持窗口可见并避免输入，输入法或桌面环境可能过滤合成按键。

按键和原生 Wayland 延迟脚本均可追加 `--before 旧二进制路径` 做三方对照，或用 `--kitty-cell-adjust 1px 2px` 调整 kitty 的字符格。`check_x11.py` 默认在当前构建中关闭局部更新生成对照帧，也可用 `--before` 指定旧版。

## Apus 专项 Wayland 长时间压力测试

需要 Linux、支持原生拖出标签页的 Mutter、`dbus-run-session`、PyGObject 和 Mesa Vulkan。脚本启动独立的 D-Bus 会话和 1600 × 1000 的 60 Hz 虚拟显示器，核对合成器进程后才发送输入。请指定尚不存在的目录，每轮预留约 4 MiB 日志空间。

```sh
cargo build --release --locked
python3 benches/wayland_soak.py target/release/apus --rounds 32 --out target/soak
```

两个 PTY 持续输出彩色文本、中文和 emoji。每轮约 12 秒，包含 80 次滚轮输入、20 次标签切换、2 次拖动排序和 6 次拖出再合并。脚本根据协议日志核对操作次数。可用 `APUS_PIPELINE=0` 和 `APUS_PIPELINE=1` 分别复测同步和强制异步提交。

`mem.csv` 每 250 毫秒采样 Apus 进程，`settled.csv` 记录每轮合并后约 550 毫秒的样本。驱动未公开的显存字段留空。`summary.json` 汇总主窗口相邻缓冲区提交间隔、输入事件到下一次提交的时间、拖出窗口挂接到首次提交的时间以及资源变化。日志会引入额外开销，下一次提交也可能来自持续输出，这些时间不能直接代表屏幕显示延迟。

## 单独与 Kitty 对比

复测 Wayland 吞吐和回滚时，可将上方命令中的 `target/release/apus` 换成 `kitty -c NONE -o linux_display_server=wayland -o remember_window_size=no -o initial_window_width=100c -o initial_window_height=30c -o scrollback_lines=10000`，为两端指定不同的 CSV 路径。吞吐脚本另加 `--label kitty`，并核对 CSV 中的实际行列数。

## Kitty 图片协议与像素对照

### 四端窗口像素检查

在黑色背景上显示固定种子 42 的 384 × 256 RGB 和 RGBA PNG，分别按原尺寸和 480 × 264 像素绘制。通过红色字符格校准正文原点，放置在第 3 行第 2 列，避开窗口圆角。每次在图片下方写入一个不同的颜色标记，读到新标记后再截图，避免读到上一帧。每端四张图共检查 450,048 个像素。Alacritty 的四幅图均未显示。下表以 Kitty 读回的 RGB8 为参照，列出每通道最大绝对差值，以及任一通道差值超过 1 的像素数。不同缩放和透明度处理可以造成差异。

| 图像 | 像素数 | Apus 最大差 / 像素数 | Ghostty 最大差 / 像素数 |
| --- | ---: | ---: | ---: |
| 原尺寸 RGB PNG | 98304 | 0 / 0 | 0 / 0 |
| 缩放 RGB PNG | 126720 | 1 / 0 | 24 / 1460 |
| 原尺寸 RGBA PNG | 98304 | 1 / 0 | 1 / 0 |
| 缩放 RGBA PNG | 126720 | 1 / 0 | 22 / 1291 |

三次独立运行读回的像素逐字节一致。Ghostty 两张缩放图中，通道差值超过 1 的像素都位于最外侧一圈。

另将各端自己渲染的 RGB 图片向右平移 50 列，再向左平移一列。每步校验完整的 1000 × 264 像素条带，包括原位置露出的黑色背景。以下为移动后与原图按对应位移复制的参考结果之间的最大 8 位通道差值。

| 移动复查 | Apus | Kitty | Ghostty |
| --- | ---: | ---: | ---: |
| 跨 50 列 / 逐列 | 0 / 0 | 0 / 0 | 0 / 0 |

### 小图参考数据

参考终端为 Kitty 0.51.1。X11 窗口使用 10 × 22 像素字符格、黑色背景和隐藏光标。向两端发送 `tests/render.rs` 中图片回读测试的前四个图形命令，给带 ID 的命令加上 `q=2`，避免协议回复回显。截取正文左上角 20 × 110 像素，按行保存为 RGB8。参考数据在 `tests/fixtures/kitty-0.51.1.rgb`。

样本覆盖双轴指定尺寸的红绿双色图、半透明红色、裁剪后单轴缩放与偏移、PNG 横向缩小和纵向放大。实测 2,200 个像素的最大通道差为 1（满值 255）。GPU 测试允许 2 级舍入误差，另外逐字节比较全量、直接与增量三条渲染路径。样本未覆盖负 z 值在文字下方合成，Apus 目前将图片绘制在文字上方。

### 离屏渲染（PNG 优化前的历史基线）

Apus 0.2.1 工作区，AMD Radeon RX 580 2048SP，Mesa 26.3.3 RADV，Vulkan，1000 × 660，增量模式。每轮预热 32 帧、测量 96 帧，取 3 轮各分位数的中位数。每帧等待 GPU 完成。图片为 384 × 256 RGB，分为 96 个 4096 字节的 Base64 数据块，放置在 48 列 × 12 行内。移动复用同一纹理，重传每帧替换同一图片 ID。

| 场景 | 修改前整帧 P50 (µs) | 修改后整帧 P50 (µs) | 修改后整帧 P95 (µs) | 修改后 GPU P50 (µs) |
|---|---:|---:|---:|---:|
| 无图重绘 | 90.8 | 88.7 | 94.4 | 22.6 |
| 静态图片重绘 | 139.9 | 139.5 | 156.4 | 35.8 |
| 移动图片 | 151.4 | 143.5 | 157.7 | 35.8 |
| 重传图片 | 1859.8 | 555.3 | 581.0 | 40.0 |

整帧包含解析、准备、提交和等待。GPU 列只覆盖编码器时间戳区间。重传的解析 P50 从 1616.5 µs 降到 332.5 µs。静态图片的 GPU 耗时略有增加，整帧中位数接近原值。

### PNG 优化与像素复查（历史基线）

在同一台机器上，用相同离屏参数对比本次修改前后的 release 构建。将 Kitty 图形数据改用 SIMD Base64 解码，复用 PNG 传输缓冲区，跳过渲染器未使用的文本和 ICC 元数据，按固定像素步长展开 RGB 和灰度通道。保留 PNG 解码器、透明度、尺寸限制和 GPU 渲染路径。以下为增量模式下各轮 P50 的中位数，单位为 µs。解析列包含 Kitty 分块拼接、Base64 解码、PNG 解压和像素转换。整帧还包含渲染提交与等待 GPU 完成。

| 384 × 256 输入 | 优化前解析 | 优化后解析 | 优化前整帧 | 优化后整帧 |
|---|---:|---:|---:|---:|
| 随机像素 PNG | 343.9 | 145.5 | 571.4 | 363.7 |
| 渐变 PNG | 404.4 | 327.5 | 633.6 | 551.2 |
| 原始 RGB | 303.1 | 106.1 | 521.6 | 319.5 |

两种 PNG 在计时前生成。随机像素使用无过滤模式，渐变图使用 Sub 过滤。它们的整帧耗时分别降低 36.4% 和 13.0%。收益随压缩率和过滤方式变化。

另用 XWayland 分别读回新旧 Apus 与 Kitty 的窗口。黑色背景上显示固定随机种子 42 的 RGB 和 RGBA PNG，各按原尺寸 384 × 256 及缩放尺寸 480 × 264 绘制。合计 450,048 个像素，Apus 两版读回结果逐字节一致。与 Kitty 对比，原尺寸 RGB 完全相同，其余三组的 RGB 通道最大差值为 1/255。协议测试另覆盖灰度、灰度透明、索引色透明、16 位 RGB、分块传输及损坏数据。

### 单独复测图片传输与延迟

本轮结果见[原生 Wayland 吞吐量](#原生-wayland-吞吐量)和[XWayland 图片更新延迟](#xwayland-图片更新延迟)。历史数据见[历史 PTY 吞吐量对照](#历史-pty-吞吐量对照)。下方的 Apus 与 Kitty 双端脚本可追加 `--x11-only` 只测图片更新，`--moves-only` 仅测两种移动，或用 `--before 旧二进制路径` 加入旧版。

双端脚本需要 Wayland、XWayland、Kitty 和 python-xlib。脚本在 target 下创建独立的 CSV 目录，结束时输出统计结果。请在测试期间保持窗口可见并避免输入。

```sh
python3 -m venv target/image-venv
target/image-venv/bin/python -m pip install python-xlib
PATH="$PWD/target/image-venv/bin:$PATH" bash benches/compare_images.sh
```

单独复测像素、离屏渲染或一组 Wayland 吞吐量可用以下命令。

```sh
cargo test --locked --test graphics
cargo test --locked --test render kitty_and_sixel -- --ignored
APUS_SIZES=1000x660 APUS_CASES=expose,image_static,image_move,image_upload,image_png,image_png_gradient \
  APUS_ROUNDS=3 APUS_FRAMES=96 cargo bench --locked --bench render > target/images.csv
cargo build --release --locked
export XDG_CONFIG_HOME="$(mktemp -d)"
env -u DISPLAY target/release/apus python3 benches/pty_throughput.py --images --output target/images-apus.csv
env -u DISPLAY kitty -c NONE -o linux_display_server=wayland -o remember_window_size=no \
  -o initial_window_width=100c -o initial_window_height=30c \
  -o 'modify_font=cell_width 1px' -o 'modify_font=cell_height 2px' \
  python3 benches/pty_throughput.py --images --label kitty --output target/images-kitty.csv
```

Kitty 的字体调整值基于本机默认 9 × 20 像素字符格。复测时按本机字体调整，第二组交换终端顺序并更换输出文件名。
