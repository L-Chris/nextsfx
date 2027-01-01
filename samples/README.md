# 测试音效来源

两段实录使用 Freesound 公开的高质量 MP3 预览解码为 16 位 PCM WAV，保留 48 kHz 预览采样率。以下链接可查录音说明和 [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) 授权。测试基准是裁剪后的 WAV，压缩倍数包含 WAV 头，和网站提供的 MP3 码率无关。

| 文件 | 录音者与原始条目 | 片段 |
| --- | --- | --- |
| metal.wav | Anthousai 的 [metal bowl - hit - with wooden spoon 01.wav](https://freesound.org/people/Anthousai/sounds/405665/)，Tascam DR-40 实录 | [预览](https://cdn.freesound.org/previews/405/405665_5923045-hq.mp3) 0 起 650 ms，双声道 |
| glass.wav | BogumilaMerc 的 [wine-glasses-clinking](https://freesound.org/people/BogumilaMerc/sounds/835833/)，Zoom H6 与 SGH-6 实录 | [预览](https://cdn.freesound.org/previews/835/835833_18186550-hq.mp3) 460 ms 起 600 ms，单声道 |

其余五段为本项目原创的独立测试信号，随源码以 MIT 许可分发。运行 `python3 samples/generate.py` 可用标准库重建 44.1 kHz 单声道 WAV。脚本没有调用 tinysfx-core。

| 文件 | 主要听辨点 |
| --- | --- |
| button.wav | 880 Hz 按钮提示音的音高、起音和短尾音 |
| laser.wav | 激光射击的连续下扫和低频收尾 |
| explosion.wav | 爆炸的噪声前沿、反射与低频隆隆声 |
| wind.wav | 风声的起伏与亮度变化 |
| magic.wav | 魔法蓄力的上扫、释放瞬间与高频闪烁 |

## 《大魔法师》音效 / Archmage effects

[游戏示例目录](archmage/)收录《大魔法师》Godot 项目 `assets/sfx` 中的 125 个游戏音效，用于 nextsfx 演示和拟合测试。保留原有音效权利归属，代码的 MIT 许可不为这组资源另行授权。没有收录背景音乐、咏唱或玩家录音。

121 个 WAV 原样保留。`flight_dragon`、`flight_free`、`flight_sword`、`flight_vermilion` 原长 6 秒，演示版采用前 5 秒，结尾 10 毫秒淡出。其压缩倍数按试听片段计算。基础测试报告的七段素材维持原样。中文名、英文名及分组见[目录表](catalog.txt)。

The Archmage tab contains 125 game effects for demonstration and evaluation. Rights remain with the original rights holders. The code license does not grant a separate license for these assets. The four flight loops are five-second excerpts with a 10 ms fade-out. All other effects are unchanged. The original seven benchmark clips are separate.
