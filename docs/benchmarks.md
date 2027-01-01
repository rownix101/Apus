# 运行基准

对比结果见 [Apus 与 kitty 实测](i18n/README.zh-CN.md#apus-与-kitty-实测)。

## 测试环境与方法

使用相同设备环境测试，对比 Apus 0.2.0（release）与 kitty 0.51.1。两者使用独立的临时配置，终端均为 100 列 × 30 行，历史上限均为 10,000 行。除按键测试外均使用原生 Wayland。表中数据为本机中位数，除标明的设置外保留各自默认值。

**PTY 吞吐量**以 MiB/s 计，越高越好。计时到收到最后一次光标位置报告为止，不包含等待画面显示的时间。

- 吞吐和回滚各跑 4 组，逐组交换两个终端的先后顺序。吞吐每组预热后跑 6 轮，每轮每项约 8 MiB，共 24 个样本。回滚分别使用空行和 `--text "a very short line"`，逐行统计每项共 4,004 次往返，批量耗时和 PSS 各取 4 组中位数。逐行往返受终端调度和协议回复策略影响，不能用来推算按键延迟。
- 启动测试直接调用 `benches/startup.py` 的 `launch()`，各预热 1 次后交替测量 10 次。
- 按键测试用 `input_latency.py --poll-us 50` 交替发送 F5 / F6，合并 4 组各 50 个样本，均无超时。两端使用默认字号，Apus 窗口为 1020 × 702 像素，kitty 为 901 × 601 像素。另将 kitty 的字符格调整为与 Apus 相同的 10 × 22 像素后复测，Apus 的 P50 / P95 为 0.80 / 1.06 ms，kitty 为 0.79 / 1.22 ms。各轮中位数有波动，微小差距不足以判断日常打字的快慢。
- F5 / F6 测试隐藏光标并整屏切换背景色。增量渲染器对纯色空白窗格直接填色，省去本次网格上传。需要显示文字或光标时再同步完整网格。普通打字可用 `--cursor` 单独测量空格和退格的回显。

## 复测命令

请在仓库根目录执行以下命令。

默认使用增量渲染。通过 `APUS_RENDERER=direct` 可以只开启增量网格更新，`APUS_RENDERER=full` 可以切换到全量对照。设置 `APUS_STATS=1` 可在启动终端中查看每帧的唤醒次数、上传字节数、写入次数、新字形数、着色和复制面积。测时请关闭日志。

```sh
mkdir -p target
# Wayland 首帧，可追加第二个二进制路径交替对比
cargo build --release --locked
python3 benches/startup.py target/release/apus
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
cargo build --release --locked
XMODIFIERS=@im=none python3 benches/input_latency.py target/release/apus
XMODIFIERS=@im=none python3 benches/input_latency.py target/release/apus --cursor
```

设置 `APUS_BENCH_THEMES` 后，离屏基准使用增量渲染，CSV 的 `mode` 列记录主题名。每组先预热 32 帧，测量终端正文渲染，排除主题加载、标签栏和窗口合成。单独比较配色时，保持字体、字号和动画参数一致。

启动基准使用临时配置，逐组预热后报告从启动进程到 Wayland 主窗口首次提交内容的中位耗时。默认比较内建主题和仅改背景色的自定义主题。追加 `--font "已安装的字体族名"` 可测试 10 个共用该字体的主题。测试会短暂打开多个窗口，使用 `/bin/sleep` 排除交互式 shell 初始化，不包含合成器显示首帧的等待时间。

PTY 基准通过最后一次光标位置报告确认解析完成，单位为 MiB/s。比较时请保持终端行列数和测试数据量相同。这个数值不包含合成器最终呈现的等待时间。

`text_throughput` 在 100 列 × 30 行的备用屏幕上回放文本，测量解析与网格写入吞吐量，排除 PTY、窗口和 GPU。每次输入约 16 KiB，每轮约 4 MiB，预热一轮后取七轮中位数。分别测试中文、中英文混排、纯 ASCII 整行覆盖，以及中文和 ASCII 交替覆盖。另测中文和 ASCII 连续滚动，用于检查追加写入性能。

`scroll_latency` 默认以 23 微秒的间隔触发单行滚动（可用 `APUS_SCROLL_GAP_US` 调整），分别测量空行和直接写入短文本时的网格操作，报告纳秒级 P50、P95、P99、P99.9 和超过 500 纳秒的样本数。计时排除首行分配和行间等待。

`scrollback.py` 测量从写入到收到光标报告的 PTY 往返时间，包含协议回复和线程调度。光标报告和窗口尺寸等回复直接进入对应会话的 PTY 写队列，窗口线程仍负责重绘。该测试不测量屏幕显示延迟。回滚基准默认输出空行，可用 `--text "a very short line"` 改为短文本。它在主屏幕逐行测量前 1,001 行的 PTY 往返时间，随后写满 10,000 行历史，再滚动 50,000 行。CSV 的 `us` 记录本批总微秒数，`count` 记录本批行数。在第 0、40 和 10,000 行采集 Apus 进程的 PSS 和匿名内存，单位为 KiB，需要能读取父进程的 `/proc/<pid>/smaps_rollup`。

输入基准只向新建的测试窗口发送合成按键。默认交替发送 F5、F6，测量 PTY 子进程切换背景色的时间。加上 `--cursor` 后交替发送空格和退格，测量光标到达目标位置的时间（使用默认单窗格布局和字号）。脚本默认在两次像素读取之间休眠 500 µs，可用 `--poll-us 50` 缩短采样间隔。预热两次后统计 50 次成功样本的中位数和 P95，并单独报告超时。测试中请保持窗口可见且不要输入。合成按键可能被输入法或桌面环境过滤，结果不包含物理键盘、合成器最终呈现和显示器扫描延迟。

## Wayland 长时间压力测试

需要 Linux、支持原生拖出标签页的 Mutter、`dbus-run-session`、PyGObject 和 Mesa Vulkan。脚本启动独立的 D-Bus 会话和 1600 × 1000 的 60 Hz 虚拟显示器，核对合成器进程后才发送输入。请指定尚不存在的目录，每轮预留约 4 MiB 日志空间。

```sh
cargo build --release --locked
python3 benches/wayland_soak.py target/release/apus --rounds 32 --out target/soak
```

两个 PTY 持续输出彩色文本、中文和 emoji。每轮约 12 秒，包含 80 次滚轮输入、20 次标签切换、2 次拖动排序和 6 次拖出再合并。脚本根据协议日志核对操作次数。可用 `APUS_PIPELINE=0` 和 `APUS_PIPELINE=1` 分别复测同步和强制异步提交。

`mem.csv` 每 250 毫秒采样 Apus 进程，`settled.csv` 记录每轮合并后约 550 毫秒的样本。驱动未公开的显存字段留空。`summary.json` 汇总主窗口相邻缓冲区提交间隔、输入事件到下一次提交的时间、拖出窗口挂接到首次提交的时间以及资源变化。日志会引入额外开销，下一次提交也可能来自持续输出，这些时间不能直接代表屏幕显示延迟。

## 与 kitty 对比

复测 Wayland 吞吐和回滚时，可将上方命令中的 `target/release/apus` 换成 `kitty -c NONE -o linux_display_server=wayland -o remember_window_size=no -o initial_window_width=100c -o initial_window_height=30c -o scrollback_lines=10000`，为两端指定不同的 CSV 路径。吞吐脚本另加 `--label kitty`，并核对 CSV 中的实际行列数。
