use anyhow::{Result, bail, ensure};

#[derive(Debug, Clone, Copy, Default)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Gb18030,
}
impl Encoding {
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Gb18030 => "GB18030 / GBK",
        }
    }
    pub fn decode(bytes: &[u8]) -> Result<(String, Self)> {
        let (text, encoding) = if let Some(bytes) = bytes.strip_prefix(&[0xff, 0xfe]) {
            ensure!(bytes.len() % 2 == 0, "UTF-16 文件长度不完整");
            (
                String::from_utf16(
                    &bytes
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .collect::<Vec<_>>(),
                )?,
                Self::Utf16Le,
            )
        } else if let Some(bytes) = bytes.strip_prefix(&[0xfe, 0xff]) {
            ensure!(bytes.len() % 2 == 0, "UTF-16 文件长度不完整");
            (
                String::from_utf16(
                    &bytes
                        .chunks_exact(2)
                        .map(|c| u16::from_be_bytes([c[0], c[1]]))
                        .collect::<Vec<_>>(),
                )?,
                Self::Utf16Be,
            )
        } else if let Some(bytes) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
            (std::str::from_utf8(bytes)?.to_owned(), Self::Utf8Bom)
        } else {
            match std::str::from_utf8(bytes) {
                Ok(text) => (text.to_owned(), Self::Utf8),
                Err(_) => {
                    // Winc's detection policy maps GBK to GB18030 so four-byte characters survive saves.
                    let mut detector = chardetng::EncodingDetector::new();
                    let sample = &bytes[..bytes.len().min(64 * 1024)];
                    detector.feed(sample, sample.len() == bytes.len());
                    let guessed = detector.guess(Some(b"cn"), false);
                    ensure!(
                        guessed == encoding_rs::GBK || guessed == encoding_rs::GB18030,
                        "无法可靠识别文本编码，请下载后编辑"
                    );
                    let text = encoding_rs::GB18030
                        .decode_without_bom_handling_and_without_replacement(bytes)
                        .ok_or_else(|| anyhow::anyhow!("文件包含无效编码字节"))?
                        .into_owned();
                    ensure!(
                        Self::Gb18030.encode(&text)? == bytes,
                        "该编码无法逐字节还原，请下载后编辑"
                    );
                    (text, Self::Gb18030)
                }
            }
        };
        ensure!(
            !text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')),
            "二进制文件不能在文本编辑器中打开"
        );
        let without_crlf = text.replace("\r\n", "");
        if without_crlf.contains('\r') || (text.contains("\r\n") && without_crlf.contains('\n')) {
            bail!("文件含混合行尾，请下载后编辑以保留原始格式");
        }
        Ok((text, encoding))
    }
    pub fn encode(self, text: &str) -> Result<Vec<u8>> {
        Ok(match self {
            Self::Gb18030 => {
                let (bytes, _, errors) = encoding_rs::GB18030.encode(text);
                ensure!(!errors, "文件包含原编码无法表示的字符，未保存");
                bytes.into_owned()
            }
            Self::Utf8 => text.as_bytes().to_vec(),
            Self::Utf8Bom => [b"\xef\xbb\xbf".as_slice(), text.as_bytes()].concat(),
            Self::Utf16Le | Self::Utf16Be => {
                let le = matches!(self, Self::Utf16Le);
                let mut bytes = if le {
                    vec![0xff, 0xfe]
                } else {
                    vec![0xfe, 0xff]
                };
                for c in text.encode_utf16() {
                    bytes.extend_from_slice(&if le { c.to_le_bytes() } else { c.to_be_bytes() });
                }
                bytes
            }
        })
    }
}
