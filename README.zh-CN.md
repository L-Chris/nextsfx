# resfx

[English](README.md) · **简体中文**　[![LINUX DO](https://img.shields.io/badge/LINUX-DO-FFB003.svg)](https://linux.do)

把一段游戏音效变成小巧、可编辑的合成参数。一段 50.9 KB 的[激光射击声](https://l-chris.github.io/resfx/compare.html#laser)，拟合后的 `.sfx` 文件只有 **708 字节**。调整音高或衰减就能做出不同的射击声，播放时只需参数文件和一个小型播放器。

**[🎛️ 在线编辑](https://l-chris.github.io/resfx/)** · **[🎧 对比试听](https://l-chris.github.io/resfx/compare.html#laser)**

*初版由 Qwen 4 开发。SFX 逆向算法、合成器和对比页由 Codex 开发。*

## 🔊 听起来怎么样？

简单的提示音和连续扫频通常更接近原声。先听[按钮提示音](https://l-chris.github.io/resfx/compare.html#button)，再听[玻璃碰撞](https://l-chris.github.io/resfx/compare.html#glass)，后者的余音更容易听出差别。

resfx 在浏览器本地分析 **0.1～10 秒的 WAV、MP3 或 OGG**，用正弦波、噪声和短促的瞬态近似还原音色。可导出 SFX 或 JSON 参数，也可把合成结果保存为 WAV。

## 📦 能省多少空间？

[7 段示例 WAV](samples/README.md) 共 **676.3 KB**。每段预算设为 1 KB 时，[合成参数](samples/patches)合计 **6.1 KB**，约为原始体积的 **1/111**。加上一份共用的 [JavaScript 播放器](web/resfx.js)，整套共 **16.3 KB**。

每个参数文件的体积上限可选 **256 B、1 KB 或 4 KB**，包含文件头。

## 📚 文档

[编辑器指南](docs/EDITOR.zh-CN.md) · [JavaScript 与 Rust 播放接入](docs/PLAYBACK.zh-CN.md) · [开发与测试](docs/DEVELOPMENT.zh-CN.md)

代码和原创测试信号采用 [MIT](LICENSE) 许可。实录音效和游戏素材的授权见[样本说明](samples/README.md)。

感谢 [LINUX DO](https://linux.do) 社区。
