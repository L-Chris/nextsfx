# Compressed audio import fixtures

The three clips come from the project's own [button sound](../../samples/README.md) under the same MIT license. The MP3 and Opus clips last 260 ms (6240 samples at 24 kHz). The Vorbis clip covers the 100 ms lower limit (2400 samples), which some browsers decode a few milliseconds short. The MP3 and Ogg Vorbis clips have a right channel at half the amplitude of the left. The Ogg Opus clip is mono.

Run from the repository root with FFmpeg, NumPy and Python SoundFile installed.

```sh
ffmpeg -i samples/button.wav -af 'pan=stereo|c0=c0|c1=0.5*c0' -c:a libmp3lame -b:a 80k -map_metadata -1 tests/fixtures/button.mp3
ffmpeg -i samples/button.wav -c:a libopus -b:a 64k -map_metadata -1 tests/fixtures/button.opus
python3 - <<'PY'
import numpy as np
import soundfile as sf
x, rate = sf.read('samples/button.wav')
x = x[:rate // 10]
sf.write('tests/fixtures/button.ogg', np.column_stack([x, x/2]), rate, subtype='VORBIS')
PY
```
