// Source labels are Chinese. Capture the static shell once, before any file
// names or user-generated content are added to the document.
const english = {
  'resfx · 音效逆向合成': 'resfx · Inverse synthesis',
  音效逆向合成: 'Inverse synthesis',
  语言: 'Language',
  '音效对比 ↗': 'Compare ↗',
  'resfx · 音效对比': 'resfx · Sound comparison',
  音效对比: 'Sound comparison',
  返回编辑器: 'Back to studio',
  选择音效: 'Select sound',
  '1 KB 预算 · 500 轮': '1 KB budget · 500 iterations',
  位置与进度: 'Playback position',
  停止: 'Stop',
  '点击切换原声和合成，播放位置和增益保持一致。':
    'Switch between original and synth at the same position and gain.',
  比较样本加载失败: 'Could not load comparison.',
  'GitHub 源码': 'Source on GitHub',
  导出: 'Export',
  合成参数: 'Synth parameters',
  可编辑参数: 'Editable patch',
  合成音频: 'Rendered audio',
  音效库: 'Sound library',
  导入文件: 'Import',
  示例: 'Examples',
  大魔法师: 'Archmage',
  音效分类: 'Category',
  全部分类: 'All groups',
  搜索音效: 'Search',
  音效列表: 'Sounds',
  没有匹配的音效: 'No matches',
  '支持 0.1 – 10 秒音效': 'Audio clips from 0.1 to 10 s',
  '自动转换为 24 kHz 单声道': 'Converted to 24 kHz mono',
  '载入音效…': 'Loading…',
  原声: 'Original',
  合成: 'Synth',
  原始音频波形: 'Source waveform',
  合成音频波形: 'Synthesized waveform',
  '播放原声 (A)': 'Play original (A)',
  '播放合成 (B)': 'Play synth (B)',
  播放原声: 'Play original',
  播放合成: 'Play synth',
  暂停原声: 'Pause original',
  暂停合成: 'Pause synth',
  '同位置切换试听 (S)': 'Switch at current position (S)',
  切换原声与合成: 'Switch original and synth',
  循环播放: 'Loop',
  '循环播放 (L)': 'Loop (L)',
  频谱对比: 'Spectrum',
  拟合损失: 'Loss',
  '横轴为迭代轮次，纵轴为历史最佳损失': 'Best loss by iteration',
  '横轴为频率 (Hz)，纵轴为幅度 (dBFS)': 'Frequency (Hz) vs magnitude (dBFS)',
  频谱或损失曲线: 'Spectrum or fit history',
  开始拟合后显示误差变化: 'Run a fit to see loss history',
  逆向拟合: 'Inverse synthesis',
  参数预算: 'Patch budget',
  迭代次数: 'Iterations',
  开始拟合: 'Start fitting',
  停止优化: 'Stop fitting',
  正在加载引擎: 'Loading engine',
  分析中: 'Analyzing',
  优化中: 'Optimizing',
  拟合完成: 'Fit complete',
  已编辑: 'Edited',
  拟合失败: 'Fit failed',
  已停止: 'Stopped',
  '已停止 · 保留最佳参数': 'Best fit retained',
  已恢复参数: 'Patch restored',
  已导入独立参数: 'Patch loaded',
  恢复本次拟合或导入的参数: 'Restore last fit or imported patch',
  恢复参数: 'Reset',
  声音分量: 'Component',
  等待合成参数: 'Waiting for patch',
  无声音分量: 'No components',
  控制曲线: 'Curve',
  振幅包络: 'Amplitude',
  频率曲线: 'Frequency',
  '控制点按实际时间分布，拖动可编辑': 'Drag to edit. Points follow the actual time grid.',
  拖动控制点: 'Drag points',
  拖动编辑包络控制点: 'Drag to edit the envelope',
  节点: 'Point',
  节点值: 'Value',
  正弦波: 'Sine',
  带通噪声: 'Band noise',
  白噪声: 'White noise',
  调制: 'Modulation',
  纹理噪声: 'Texture noise',
  瞬态: 'Transient',
  位置: 'Start',
  增益: 'Gain',
  '起音 ms': 'Atk ms',
  '释放 ms': 'Rel ms',
  '调制 Hz': 'Mod Hz',
  深度: 'Depth',
  调制相位: 'Mod φ',
  陡峭带通: 'Steep bandpass',
  平缓带通: 'Gentle bandpass',
  滑块: ' slider',
  数值: ' value',
  '频率 Hz': 'Freq Hz',
  起始频率滑块: 'Start frequency slider',
  起始频率: 'Start frequency',
  相位: 'Phase',
  '中心 Hz': 'Ctr Hz',
  '带宽 Hz': 'BW Hz',
  种子: 'Seed',
  衰减: 'Decay',
  '% 时间点': '% time',
  原始大小: 'Source size',
  参数大小: 'Patch size',
  压缩倍数: 'Ratio',
  拟合误差: 'Fit loss',
  合成耗时: 'Render time',
  '无法加载音频引擎，请刷新重试': 'Engine unavailable. Reload to retry.',
  '无法运行拟合，请刷新重试': 'Fitting failed. Reload to retry.',
  '请选择 WAV、MP3、OGG、.sfx 或 JSON 文件': 'Choose a WAV, MP3, OGG, .sfx or JSON file.',
  '文件过大，请检查时长或参数预算': 'File too large. Check the duration or patch size.',
  无法加载音效: 'Unable to load sound',
  重试: 'Retry',
  请重试或导入文件: 'Retry or import a file',
  无法读取参数文件: 'Invalid or incomplete patch',
  '无法解码 MP3，请检查文件或尝试其他浏览器':
    'Cannot decode MP3. Check the file or try another browser.',
  '无法解码 OGG，请检查文件是否为 Vorbis 或 Opus，或尝试其他浏览器':
    'Cannot decode OGG. Check that the file uses Vorbis or Opus, or try another browser.',
  '音频解码后的时长需在 0.1 到 10 秒之间': 'Decoded audio must be between 0.1 and 10 seconds.',
  音频包含无效采样值: 'Audio contains invalid samples.',
  无法读取音频: 'Cannot read this WAV. Use 0.1–10 seconds of PCM audio.',
  松开以导入音效或参数: 'Drop to import audio or a patch',
}

const picker = document.getElementById('language')
const storage = 'resfx.language'
const supported = ['zh', 'en']
export function detect(languages) {
  return (
    languages
      .map((tag) => tag.toLowerCase().split('-')[0])
      .find((key) => supported.includes(key)) ?? 'en'
  )
}
export let language
export function t(source) {
  return language === 'en' ? (english[source] ?? source) : source
}
const shell = []
const walker = document.createTreeWalker(document.documentElement, NodeFilter.SHOW_TEXT)
while (walker.nextNode()) {
  const node = walker.currentNode
  const original = node.nodeValue,
    key = original.trim()
  if (Object.hasOwn(english, key))
    shell.push(() => (node.nodeValue = original.replace(key, t(key))))
}
for (const attr of ['title', 'aria-label', 'placeholder']) {
  for (const el of document.querySelectorAll('[' + attr + ']')) {
    const key = el.getAttribute(attr)
    if (Object.hasOwn(english, key)) shell.push(() => el.setAttribute(attr, t(key)))
  }
}
// Only a manual selection overrides the browser's language preferences.
let preference
function apply() {
  language =
    preference ??
    detect(navigator.languages?.length ? navigator.languages : [navigator.language || 'en'])
  picker.value = language
  document.documentElement.lang = language === 'zh' ? 'zh-CN' : 'en'
  shell.forEach((fn) => fn())
  document.body.dataset.drop = t('松开以导入音效或参数')
  window.dispatchEvent(new Event('resfx-language'))
}
try {
  const pref = localStorage.getItem(storage)
  if (supported.includes(pref)) preference = pref
} catch {
  /* Storage may be disabled. */
}
picker.onchange = () => {
  preference = picker.value
  try {
    localStorage.setItem(storage, preference)
  } catch {
    /* Use this session only. */
  }
  apply()
}
window.addEventListener('languagechange', () => {
  if (!preference) apply()
})
apply()
