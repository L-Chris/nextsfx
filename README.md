# resfx

**English** · [简体中文](README.zh-CN.md)　[![LINUX DO](https://img.shields.io/badge/LINUX-DO-FFB003.svg)](https://linux.do)

Turn short game sounds into tiny, editable synth patches. The [sample laser shot](https://l-chris.github.io/resfx/compare.html#laser) goes from a 50.9 KB WAV to a **708-byte** `.sfx` file. Change its pitch or decay to create variations. Playback needs only the patch and a small player.

**[🎛️ Open the editor](https://l-chris.github.io/resfx/)** · **[🎧 Compare sounds](https://l-chris.github.io/resfx/compare.html#laser)**

*Initial version by Qwen 4. Codex developed the SFX fitting algorithm, synthesizer and comparison page.*

## 🔊 What does it sound like?

Simple tones and sweeps work best. Try the [button beep](https://l-chris.github.io/resfx/compare.html#button), then the [glass clink](https://l-chris.github.io/resfx/compare.html#glass). The difference is easier to hear as the glass rings out.

resfx analyzes WAV, MP3 and OGG clips (**0.1–10 seconds**) locally in your browser. It approximates each sound with tones, noise and short bursts. You can export the settings as SFX or JSON, or render a WAV.

## 📦 How small?

The [seven sample WAVs](samples/README.md) total **676.3 KB**. At a 1 KB budget per sound, their [patches](samples/patches) take **6.1 KB** (111× compression). Including the shared [JavaScript player](web/resfx.js), the whole set takes **16.3 KB**.

Choose a limit of **256 B, 1 KB or 4 KB** per patch, including its header.

## 📚 Documentation

[Editor guide](docs/EDITOR.md) · [JavaScript and Rust playback](docs/PLAYBACK.md) · [Development and testing](docs/DEVELOPMENT.md)

[MIT](LICENSE) covers the code and original test signals. See [sample credits](samples/README.md) for recordings and game assets.

Thanks to the [LINUX DO](https://linux.do) community.
