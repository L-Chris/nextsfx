# MP3 import fixture

`button.mp3` is a stereo derivative of the project's own [button sound](../../samples/README.md) under the same MIT license. The right channel has half the amplitude of the left. It decodes to 6240 samples at 24 kHz after removal of encoder padding.

```sh
ffmpeg -i samples/button.wav -af 'pan=stereo|c0=c0|c1=0.5*c0' -c:a libmp3lame -b:a 80k -map_metadata -1 tests/fixtures/button.mp3
```
