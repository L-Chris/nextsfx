//! 字节预算档位：容量、曲线点数与量化精度。

/// 三档字节预算。文件为变长紧凑编码，但总长严守 [`Budget::bytes`] 上限。
///
/// 三档在「正弦/噪声数量上限、每条曲线点数、量化精度」上全部递增。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
pub enum Budget {
    /// 最多 256 字节。
    B256,
    /// 最多 1024 字节。
    K1,
    /// 最多 4096 字节。
    K4,
}

impl Budget {
    /// 该档 `.sfx` 文件的字节上限。
    pub fn bytes(self) -> usize {
        match self {
            Budget::B256 => 256,
            Budget::K1 => 1024,
            Budget::K4 => 4096,
        }
    }

    /// `(正弦最多个数, 噪声最多个数, 每条曲线的固定点数)`。
    ///
    /// 三个值均 >= 2，且随档位严格递增。点数取各档字节上限内可容纳的
    /// 最大值（满配时最坏文件长 243 / 991 / 4079 字节）。
    pub fn limits(self) -> (usize, usize, usize) {
        match self {
            Budget::B256 => (4, 2, 15),
            Budget::K1 => (8, 4, 19),
            Budget::K4 => (16, 8, 41),
        }
    }

    /// 频率/噪声中心/带宽的对数量化位数（16/20/24）。
    ///
    /// 24 bit 已细于常见听阈（约 0.001 音分），且仍粗于 f32 分辨率，
    /// 保证 decode→encode 逐位幂等；更细的量化会被 f32 舍入破坏。
    pub(crate) fn freq_bits(self) -> u32 {
        match self {
            Budget::B256 => 16,
            Budget::K1 => 20,
            Budget::K4 => 24,
        }
    }

    /// 幅度/衰减/相位的线性量化位数（8/12/16）。
    pub(crate) fn amp_bits(self) -> u32 {
        match self {
            Budget::B256 => 8,
            Budget::K1 => 12,
            Budget::K4 => 16,
        }
    }

    /// 频率类字段的存储字节数（2/3/3）。
    pub(crate) fn freq_bytes(self) -> usize {
        match self {
            Budget::B256 => 2,
            Budget::K1 | Budget::K4 => 3,
        }
    }

    /// 幅度类字段的存储字节数（1/2/2）。
    pub(crate) fn amp_bytes(self) -> usize {
        match self {
            Budget::B256 => 1,
            Budget::K1 | Budget::K4 => 2,
        }
    }

    pub(crate) fn to_byte(self) -> u8 {
        match self {
            Budget::B256 => 0,
            Budget::K1 => 1,
            Budget::K4 => 2,
        }
    }

    pub(crate) fn from_byte(b: u8) -> Option<Self> {
        match b {
            0 => Some(Budget::B256),
            1 => Some(Budget::K1),
            2 => Some(Budget::K4),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_and_limits() {
        assert_eq!(Budget::B256.bytes(), 256);
        assert_eq!(Budget::K1.bytes(), 1024);
        assert_eq!(Budget::K4.bytes(), 4096);
        for b in [Budget::B256, Budget::K1, Budget::K4] {
            let (t, n, p) = b.limits();
            assert!(t >= 2 && n >= 2 && p >= 2);
        }
    }

    #[test]
    fn tiers_strictly_increase() {
        let tiers = [Budget::B256, Budget::K1, Budget::K4];
        for w in tiers.windows(2) {
            let (a, b) = (w[0], w[1]);
            assert!(a.bytes() < b.bytes());
            let (ta, na, pa) = a.limits();
            let (tb, nb, pb) = b.limits();
            assert!(ta < tb && na < nb && pa < pb);
            assert!(a.freq_bits() < b.freq_bits());
            assert!(a.amp_bits() < b.amp_bits());
        }
    }

    #[test]
    fn byte_roundtrip() {
        for b in [Budget::B256, Budget::K1, Budget::K4] {
            assert_eq!(Budget::from_byte(b.to_byte()), Some(b));
        }
        assert_eq!(Budget::from_byte(3), None);
        assert_eq!(Budget::from_byte(255), None);
    }
}
