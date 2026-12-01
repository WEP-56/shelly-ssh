//! 构建期将仓库根目录的 `icon.png` 下采样为多尺寸 ICO 并生成原生 Windows `.res` 资源文件，
//! 无需安装外部 `rc.exe` 资源编译器，直接链接进 `shelly.exe`（任务栏、Alt+Tab、资源管理器均显示高清图标）。

use std::env::var;
use std::io::Cursor;
use std::path::Path;

const ICON_GROUP: u16 = 1;
const ICON_PNG_PATH: &str = "../../icon.png";
const SIZES: [u32; 5] = [16, 24, 32, 48, 256];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON_PNG_PATH}");

    let is_windows_msvc = var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows")
        && var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");
    if !is_windows_msvc {
        return;
    }

    let png_bytes = std::fs::read(ICON_PNG_PATH).expect("读取 ../../icon.png 失败");
    let (src_w, src_h, src_rgba) = decode_rgba(&png_bytes);
    let ico = build_multi_size_ico(src_w, src_h, &src_rgba, &SIZES);
    let res = icon_resources(&ico, ICON_GROUP).expect("生成 Windows .res 图标资源失败");

    let out_dir = var("OUT_DIR").expect("OUT_DIR missing");
    let res_path = Path::new(&out_dir).join("shelly.res");
    std::fs::write(&res_path, res).expect("写入 shelly.res 失败");
    println!("cargo:rustc-link-arg-bin=shelly={}", res_path.display());
}

fn decode_rgba(png_bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().expect("解析 icon.png 头失败");
    let mut buf = vec![0u8; reader.output_buffer_size().expect("PNG buffer size")];
    let info = reader.next_frame(&mut buf).expect("解码 icon.png 像素失败");
    let raw = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for px in raw.chunks_exact(3) {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for px in raw.chunks_exact(2) {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for &g in raw {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::Indexed => panic!("Indexed PNG should be expanded"),
    };
    (info.width, info.height, rgba)
}

/// 面积盒滤波（Box Filter）高质量缩放到 `dst_size × dst_size`。
fn downsample_box(src_w: u32, src_h: u32, src: &[u8], dst_size: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dst_size * dst_size * 4) as usize];
    for dy in 0..dst_size {
        let y0 = (dy * src_h / dst_size) as usize;
        let y1 = (((dy + 1) * src_h).div_ceil(dst_size) as usize).min(src_h as usize);
        for dx in 0..dst_size {
            let x0 = (dx * src_w / dst_size) as usize;
            let x1 = (((dx + 1) * src_w).div_ceil(dst_size) as usize).min(src_w as usize);
            let (mut r, mut g, mut b, mut a, mut count) = (0u64, 0u64, 0u64, 0u64, 0u64);
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let idx = (sy * src_w as usize + sx) * 4;
                    let alpha = u64::from(src[idx + 3]);
                    r += u64::from(src[idx]) * alpha;
                    g += u64::from(src[idx + 1]) * alpha;
                    b += u64::from(src[idx + 2]) * alpha;
                    a += alpha;
                    count += 1;
                }
            }
            let out_idx = ((dy * dst_size + dx) * 4) as usize;
            if a > 0 && count > 0 {
                out[out_idx] = (r / a).min(255) as u8;
                out[out_idx + 1] = (g / a).min(255) as u8;
                out[out_idx + 2] = (b / a).min(255) as u8;
                out[out_idx + 3] = (a / count).min(255) as u8;
            }
        }
    }
    out
}

fn encode_png_entry(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, size, size);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("PNG header");
        writer.write_image_data(rgba).expect("PNG data");
    }
    bytes
}

fn build_multi_size_ico(src_w: u32, src_h: u32, src_rgba: &[u8], sizes: &[u32]) -> Vec<u8> {
    let mut payloads = Vec::with_capacity(sizes.len());
    for &sz in sizes {
        let scaled = downsample_box(src_w, src_h, src_rgba, sz);
        payloads.push((sz, encode_png_entry(sz, &scaled)));
    }

    let count = payloads.len() as u16;
    let mut ico = Vec::new();
    ico.extend_from_slice(&0u16.to_le_bytes()); // Reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // Type = 1 (ICO)
    ico.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6 + payloads.len() * 16;
    for (sz, data) in &payloads {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        ico.push(dim); // width
        ico.push(dim); // height
        ico.push(0); // palette colors
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // color planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
        ico.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += data.len();
    }
    for (_, data) in payloads {
        ico.extend_from_slice(&data);
    }
    ico
}

/// 将 ICO 转换为 MSVC 链接器直接识别的 COFF `.res` 格式（移植自 `example/Winc/crates/winc/build_icon.rs`）。
fn icon_resources(ico: &[u8], group: u16) -> Option<Vec<u8>> {
    const RT_ICON: u16 = 3;
    const RT_GROUP_ICON: u16 = 14;
    const MEMORY_FLAGS: u16 = 0x1030;
    const NEUTRAL_LANGUAGE: u16 = 0;

    let word = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
    let long = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?));
    if word(0)? != 0 || word(2)? != 1 {
        return None;
    }
    let count = word(4)?;

    let mut res = Vec::new();
    push_resource(&mut res, 0, 0, 0, 0, &[]);

    let mut directory = vec![0, 0, 1, 0];
    directory.extend(count.to_le_bytes());
    for id in 1..=count {
        let entry = 6 + 16 * usize::from(id - 1);
        let size = long(entry + 8)?;
        let offset = long(entry + 12)? as usize;
        let image = ico.get(offset..offset.checked_add(size as usize)?)?;
        push_resource(&mut res, RT_ICON, id, MEMORY_FLAGS, NEUTRAL_LANGUAGE, image);
        directory.extend(ico.get(entry..entry + 12)?);
        directory.extend(id.to_le_bytes());
    }
    push_resource(
        &mut res,
        RT_GROUP_ICON,
        group,
        MEMORY_FLAGS,
        NEUTRAL_LANGUAGE,
        &directory,
    );
    Some(res)
}

fn push_resource(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, language: u16, data: &[u8]) {
    res.extend((data.len() as u32).to_le_bytes());
    res.extend(32u32.to_le_bytes());
    res.extend([0xff, 0xff]);
    res.extend(kind.to_le_bytes());
    res.extend([0xff, 0xff]);
    res.extend(name.to_le_bytes());
    res.extend(0u32.to_le_bytes());
    res.extend(flags.to_le_bytes());
    res.extend(language.to_le_bytes());
    res.extend([0; 8]);
    res.extend(data);
    res.resize(res.len().next_multiple_of(4), 0);
}
