//! RenderWare texture dictionary (`.txd`) read/write for PC GTA builds.
//!
//! Direct3D 8 (GTA III / Vice City) and Direct3D 9 (San Andreas) native
//! textures are decoded for preview and can be replaced with 32-bit pixels.
//! Other platforms stay as raw chunks so a save does not rewrite them.

use std::path::Path;

const CHUNK_STRUCT: u32 = 0x01;
const CHUNK_EXTENSION: u32 = 0x03;
const CHUNK_TEXTURE_NATIVE: u32 = 0x15;
const CHUNK_TEX_DICTIONARY: u32 = 0x16;

/// RenderWare 3.6.0.3, the stamp used by GTA San Andreas.
pub const SA_VERSION_STAMP: u32 = 0x1803FFFF;

const D3DFMT_A8R8G8B8: u32 = 21;
const D3DFMT_X8R8G8B8: u32 = 22;
const D3DFMT_R5G6B5: u32 = 23;
const D3DFMT_X1R5G5B5: u32 = 24;
const D3DFMT_A1R5G5B5: u32 = 25;
const D3DFMT_A4R4G4B4: u32 = 26;
const D3DFMT_A8B8G8R8: u32 = 32;
const D3DFMT_P8: u32 = 41;
const D3DFMT_L8: u32 = 50;
const D3DFMT_A8L8: u32 = 51;
const D3DFMT_DXT1: u32 = u32::from_le_bytes(*b"DXT1");
const D3DFMT_DXT2: u32 = u32::from_le_bytes(*b"DXT2");
const D3DFMT_DXT3: u32 = u32::from_le_bytes(*b"DXT3");
const D3DFMT_DXT4: u32 = u32::from_le_bytes(*b"DXT4");
const D3DFMT_DXT5: u32 = u32::from_le_bytes(*b"DXT5");

#[derive(Clone, Debug)]
pub struct Txd {
    pub version: u32,
    pub device_id: u16,
    pub textures: Vec<Texture>,
    pub extension: Vec<u8>,
    pub path: Option<std::path::PathBuf>,
    pub dirty: bool,
}

#[derive(Clone, Debug)]
pub struct Texture {
    pub name: String,
    pub mask_name: String,
    pub name_dirty: bool,
    pub mask_dirty: bool,
    pub pixels_dirty: bool,
    pub version: u32,
    pub platform: u32,
    pub extension: Vec<u8>,
    /// Original texture-native payload. Used on save until pixels change.
    pub raw_body: Option<Vec<u8>>,
    pub parsed: Option<ParsedTexture>,
}

#[derive(Clone, Debug)]
pub struct ParsedTexture {
    pub width: u32,
    pub height: u32,
    pub depth: u8,
    pub raster_format: u32,
    pub d3d_format: u32,
    pub dxt_type: u8,
    pub has_alpha: bool,
    pub is_cube: bool,
    pub auto_mipmaps: bool,
    pub compressed_flag: bool,
    pub filter_flags: u32,
    pub raster_type: u8,
    pub palette: Vec<u8>,
    pub mips: Vec<Vec<u8>>,
    pub codec: Codec,
    pub warning: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Bgra32 { ignore_alpha: bool },
    Rgba32,
    Rgb565,
    Argb1555,
    Argb4444,
    Lum8,
    LumAlpha,
    Pal8,
    Pal4,
    Dxt1,
    Dxt3,
    Dxt5,
    Rgb555,
    Unknown,
}

/// Pixel layout used when a texture is resized or converted inside the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    Bgra8888,
    Bgr888,
    Rgb565,
    Argb1555,
    Rgb555,
    Argb4444,
    Lum8,
    LumAlpha,
    Pal8,
    Pal4,
    Dxt1,
    Dxt3,
    Dxt5,
}

impl PixelFormat {
    pub const ALL: [PixelFormat; 13] = [
        PixelFormat::Bgra8888,
        PixelFormat::Bgr888,
        PixelFormat::Rgb565,
        PixelFormat::Argb1555,
        PixelFormat::Rgb555,
        PixelFormat::Argb4444,
        PixelFormat::Lum8,
        PixelFormat::LumAlpha,
        PixelFormat::Pal8,
        PixelFormat::Pal4,
        PixelFormat::Dxt1,
        PixelFormat::Dxt3,
        PixelFormat::Dxt5,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PixelFormat::Bgra8888 => "8888",
            PixelFormat::Bgr888 => "888",
            PixelFormat::Rgb565 => "565",
            PixelFormat::Argb1555 => "1555",
            PixelFormat::Rgb555 => "555",
            PixelFormat::Argb4444 => "4444",
            PixelFormat::Lum8 => "LUM8",
            PixelFormat::LumAlpha => "LUM+A",
            PixelFormat::Pal8 => "PAL8",
            PixelFormat::Pal4 => "PAL4",
            PixelFormat::Dxt1 => "DXT1",
            PixelFormat::Dxt3 => "DXT3",
            PixelFormat::Dxt5 => "DXT5",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ImageRgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Txd {
    pub fn empty() -> Self {
        Self {
            version: SA_VERSION_STAMP,
            device_id: 0,
            textures: Vec::new(),
            extension: Vec::new(),
            path: None,
            dirty: true,
        }
    }

    pub fn load(bytes: &[u8]) -> Result<Self, String> {
        let mut pos = 0;
        let root = read_chunk(bytes, &mut pos)?;
        if root.id != CHUNK_TEX_DICTIONARY {
            return Err(format!(
                "not a TXD (root chunk is 0x{:02X}, expected 0x16)",
                root.id
            ));
        }
        parse_dictionary(&root.payload, root.version)
    }

    pub fn save(&self) -> Result<Vec<u8>, String> {
        let mut payload = Vec::new();
        let mut header = Vec::new();
        if uses_extended_dict_header(self.version) {
            let count: u16 = u16::try_from(self.textures.len())
                .map_err(|_| "too many textures for one TXD".to_string())?;
            header.extend_from_slice(&count.to_le_bytes());
            header.extend_from_slice(&self.device_id.to_le_bytes());
        } else {
            let count = u32::try_from(self.textures.len())
                .map_err(|_| "too many textures for one TXD".to_string())?;
            header.extend_from_slice(&count.to_le_bytes());
        }
        write_chunk(&mut payload, CHUNK_STRUCT, self.version, &header);
        for texture in &self.textures {
            let body = texture_payload(texture)?;
            write_chunk(&mut payload, CHUNK_TEXTURE_NATIVE, texture.version, &body);
        }
        write_chunk(&mut payload, CHUNK_EXTENSION, self.version, &self.extension);
        let mut file = Vec::new();
        write_chunk(&mut file, CHUNK_TEX_DICTIONARY, self.version, &payload);
        Ok(file)
    }
}

impl Texture {
    pub fn format_label(&self) -> String {
        let Some(parsed) = &self.parsed else {
            return "raw".to_string();
        };
        match parsed.codec {
            Codec::Bgra32 { ignore_alpha: true } => "X8R8G8B8".to_string(),
            Codec::Bgra32 { ignore_alpha: false } => "A8R8G8B8".to_string(),
            Codec::Rgba32 => "A8B8G8R8".to_string(),
            Codec::Rgb565 => "R5G6B5".to_string(),
            Codec::Argb1555 => "A1R5G5B5".to_string(),
            Codec::Argb4444 => "A4R4G4B4".to_string(),
            Codec::Lum8 => "L8".to_string(),
            Codec::LumAlpha => "A8L8".to_string(),
            Codec::Pal8 => "PAL8".to_string(),
            Codec::Pal4 => "PAL4".to_string(),
            Codec::Dxt1 => "DXT1".to_string(),
            Codec::Dxt3 => {
                if parsed.dxt_type == 2 || parsed.d3d_format == D3DFMT_DXT2 {
                    "DXT2".to_string()
                } else {
                    "DXT3".to_string()
                }
            }
            Codec::Dxt5 => {
                if parsed.dxt_type == 4 || parsed.d3d_format == D3DFMT_DXT4 {
                    "DXT4".to_string()
                } else {
                    "DXT5".to_string()
                }
            }
            Codec::Rgb555 => "X1R5G5B5".to_string(),
            Codec::Unknown => {
                if parsed.d3d_format == 0 {
                    format!("raster 0x{:04X}", parsed.raster_format)
                } else {
                    format!("D3D 0x{:08X}", parsed.d3d_format)
                }
            }
        }
    }

    pub fn decode_mip(&self, level: usize) -> Result<ImageRgba, String> {
        let parsed = self
            .parsed
            .as_ref()
            .ok_or_else(|| "texture has no readable pixels".to_string())?;
        decode_mip(parsed, level)
    }

    pub fn pixel_format(&self) -> PixelFormat {
        match self.parsed.as_ref().map(|parsed| parsed.codec) {
            Some(Codec::Bgra32 { ignore_alpha: true }) => PixelFormat::Bgr888,
            Some(Codec::Rgb565) => PixelFormat::Rgb565,
            Some(Codec::Argb1555) => PixelFormat::Argb1555,
            Some(Codec::Rgb555) => PixelFormat::Rgb555,
            Some(Codec::Argb4444) => PixelFormat::Argb4444,
            Some(Codec::Lum8) => PixelFormat::Lum8,
            Some(Codec::LumAlpha) => PixelFormat::LumAlpha,
            Some(Codec::Pal8) => PixelFormat::Pal8,
            Some(Codec::Pal4) => PixelFormat::Pal4,
            Some(Codec::Dxt1) => PixelFormat::Dxt1,
            Some(Codec::Dxt3) => PixelFormat::Dxt3,
            Some(Codec::Dxt5) => PixelFormat::Dxt5,
            _ => PixelFormat::Bgra8888,
        }
    }

    pub fn replace_rgba(&mut self, image: ImageRgba) -> Result<(), String> {
        self.reencode(image, PixelFormat::Bgra8888, true)
    }

    pub fn reencode(&mut self, image: ImageRgba, format: PixelFormat, mipmaps: bool) -> Result<(), String> {
        validate_image(&image)?;
        if self.platform != 8 && self.platform != 9 {
            self.platform = 9;
        }
        let filter_flags = adjust_filter(
            self.parsed
                .as_ref()
                .map(|parsed| parsed.filter_flags)
                .unwrap_or(0x1102),
            mipmaps,
        );
        let raster_type = self
            .parsed
            .as_ref()
            .map(|parsed| parsed.raster_type)
            .filter(|value| *value != 0)
            .unwrap_or(4);
        let levels = mip_chain(&image, mipmaps);
        let has_alpha = levels[0].pixels.chunks_exact(4).any(|px| px[3] != 255);
        let palette_colors = match format {
            PixelFormat::Pal8 => quantize(&levels[0].pixels, 256),
            PixelFormat::Pal4 => quantize(&levels[0].pixels, 16),
            _ => Vec::new(),
        };
        let encoded: Vec<Vec<u8>> = levels
            .iter()
            .map(|level| encode_level(level, format, &palette_colors))
            .collect();
        let (codec, depth, format_num, pal_type, d3d_format, dxt_type, compressed) =
            format_header(format, self.platform);
        let palette = match format {
            PixelFormat::Pal8 => palette_storage(&palette_colors, 256),
            PixelFormat::Pal4 => palette_storage(&palette_colors, 32),
            _ => Vec::new(),
        };
        self.parsed = Some(ParsedTexture {
            width: image.width,
            height: image.height,
            depth,
            raster_format: raster_flags(format_num, pal_type, encoded.len() > 1, false),
            d3d_format,
            dxt_type,
            has_alpha: has_alpha && format_keeps_alpha(format),
            is_cube: false,
            auto_mipmaps: false,
            compressed_flag: compressed,
            filter_flags,
            raster_type,
            palette,
            mips: encoded,
            codec,
            warning: None,
        });
        self.pixels_dirty = true;
        Ok(())
    }

    pub fn resize(&mut self, width: u32, height: u32, bilinear: bool) -> Result<(), String> {
        let source = self.decode_mip(0)?;
        let scaled = source.scaled(width, height, bilinear);
        let format = self.pixel_format();
        let mipmaps = self.parsed.as_ref().is_some_and(|parsed| parsed.mips.len() > 1);
        self.reencode(scaled, format, mipmaps)
    }

    pub fn generate_mipmaps(&mut self) -> Result<(), String> {
        let source = self.decode_mip(0)?;
        self.reencode(source, self.pixel_format(), true)
    }

    pub fn clear_mipmaps(&mut self) -> Result<(), String> {
        let source = self.decode_mip(0)?;
        self.reencode(source, self.pixel_format(), false)
    }

    pub fn set_platform(&mut self, platform: u32) -> Result<(), String> {
        if platform != 8 && platform != 9 {
            return Err("only Direct3D 8 and Direct3D 9 can be written".to_string());
        }
        if self.platform == platform && self.parsed.is_some() {
            return Ok(());
        }
        let source = self.decode_mip(0)?;
        let format = self.pixel_format();
        let mipmaps = self.parsed.as_ref().is_some_and(|parsed| parsed.mips.len() > 1);
        self.platform = platform;
        self.reencode(source, format, mipmaps)
    }

    pub fn render_modes(&self) -> (u8, u8, u8) {
        unpack_filter(
            self.parsed
                .as_ref()
                .map(|parsed| parsed.filter_flags)
                .unwrap_or(0x1102),
        )
    }

    pub fn set_render(&mut self, filter: u8, u_addr: u8, v_addr: u8) {
        let flags = pack_filter(filter, u_addr, v_addr);
        if let Some(parsed) = &mut self.parsed {
            parsed.filter_flags = flags;
        }
        if !self.pixels_dirty {
            if let Some(raw) = &mut self.raw_body {
                let _ = patch_struct_u32(raw, 4, flags);
            }
        }
    }
}

impl ImageRgba {
    pub fn from_path(path: &Path) -> Result<Self, String> {
        let image = image::ImageReader::open(path)
            .map_err(|err| err.to_string())?
            .decode()
            .map_err(|err| err.to_string())?
            .to_rgba8();
        Ok(Self {
            width: image.width(),
            height: image.height(),
            pixels: image.into_raw(),
        })
    }

    pub fn save_png(&self, path: &Path) -> Result<(), String> {
        image::save_buffer_with_format(
            path,
            &self.pixels,
            self.width,
            self.height,
            image::ExtendedColorType::Rgba8,
            image::ImageFormat::Png,
        )
        .map_err(|err| err.to_string())
    }

    pub fn scaled(&self, width: u32, height: u32, bilinear: bool) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        if width == self.width && height == self.height {
            return self.clone();
        }
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        if !bilinear || self.width == 0 || self.height == 0 {
            for y in 0..height {
                let sy = ((y as u64 * self.height as u64) / height as u64).min(self.height as u64 - 1) as u32;
                for x in 0..width {
                    let sx = ((x as u64 * self.width as u64) / width as u64).min(self.width as u64 - 1) as u32;
                    let src = ((sy * self.width + sx) * 4) as usize;
                    let dst = ((y * width + x) * 4) as usize;
                    pixels[dst..dst + 4].copy_from_slice(&self.pixels[src..src + 4]);
                }
            }
        } else {
            for y in 0..height {
                let fy = (y as f32 + 0.5) * self.height as f32 / height as f32 - 0.5;
                let y0 = fy.floor().max(0.0) as u32;
                let y1 = (y0 + 1).min(self.height - 1);
                let ty = (fy - y0 as f32).clamp(0.0, 1.0);
                for x in 0..width {
                    let fx = (x as f32 + 0.5) * self.width as f32 / width as f32 - 0.5;
                    let x0 = fx.floor().max(0.0) as u32;
                    let x1 = (x0 + 1).min(self.width - 1);
                    let tx = (fx - x0 as f32).clamp(0.0, 1.0);
                    let p00 = sample(self, x0, y0);
                    let p10 = sample(self, x1, y0);
                    let p01 = sample(self, x0, y1);
                    let p11 = sample(self, x1, y1);
                    let dst = ((y * width + x) * 4) as usize;
                    for channel in 0..4 {
                        let top = p00[channel] as f32 * (1.0 - tx) + p10[channel] as f32 * tx;
                        let bottom = p01[channel] as f32 * (1.0 - tx) + p11[channel] as f32 * tx;
                        pixels[dst + channel] = (top * (1.0 - ty) + bottom * ty).round() as u8;
                    }
                }
            }
        }
        Self { width, height, pixels }
    }

    pub fn fit_inside(&self, max_side: u32) -> Self {
        let longest = self.width.max(self.height);
        if longest <= max_side || max_side == 0 {
            return self.clone();
        }
        let scale = longest as f32 / max_side as f32;
        let tw = ((self.width as f32 / scale).round() as u32).max(1);
        let th = ((self.height as f32 / scale).round() as u32).max(1);
        let mut pixels = vec![0u8; (tw * th * 4) as usize];
        for y in 0..th {
            let sy = ((y as u64 * self.height as u64) / th as u64) as u32;
            for x in 0..tw {
                let sx = ((x as u64 * self.width as u64) / tw as u64) as u32;
                let src = ((sy * self.width + sx) * 4) as usize;
                let dst = ((y * tw + x) * 4) as usize;
                pixels[dst..dst + 4].copy_from_slice(&self.pixels[src..src + 4]);
            }
        }
        Self {
            width: tw,
            height: th,
            pixels,
        }
    }
}

pub fn platform_name(id: u32) -> String {
    match id {
        6 => "GameCube".to_string(),
        8 => "Direct3D 8".to_string(),
        9 => "Direct3D 9".to_string(),
        10 => "PowerVR".to_string(),
        11 => "ATC".to_string(),
        12 => "Mobile".to_string(),
        _ => format!("platform {id}"),
    }
}

pub fn is_power_of_two(value: u32) -> bool {
    value != 0 && value.is_power_of_two()
}

fn parse_dictionary(payload: &[u8], version: u32) -> Result<Txd, String> {
    let mut pos = 0;
    let header = read_chunk(payload, &mut pos)?;
    if header.id != CHUNK_STRUCT {
        return Err("TXD is missing its header struct".to_string());
    }
    let (count, device_id) = if uses_extended_dict_header(version) {
        if header.payload.len() < 4 {
            return Err("TXD header is too short".to_string());
        }
        let count = u16::from_le_bytes(header.payload[0..2].try_into().unwrap()) as u32;
        let device = u16::from_le_bytes(header.payload[2..4].try_into().unwrap());
        (count, device)
    } else {
        if header.payload.len() < 4 {
            return Err("TXD header is too short".to_string());
        }
        (
            u32::from_le_bytes(header.payload[0..4].try_into().unwrap()),
            0u16,
        )
    };

    let mut textures = Vec::with_capacity(count as usize);
    for index in 0..count {
        if pos >= payload.len() {
            return Err(format!(
                "TXD ended after {} of {count} textures",
                textures.len()
            ));
        }
        let chunk = read_chunk(payload, &mut pos)?;
        if chunk.id != CHUNK_TEXTURE_NATIVE {
            return Err(format!(
                "expected a texture at index {index}, found chunk 0x{:02X}",
                chunk.id
            ));
        }
        let mut texture = parse_texture(&chunk.payload, chunk.version);
        if texture.name.is_empty() {
            texture.name = format!("texture_{index}");
        }
        textures.push(texture);
    }

    let mut extension = Vec::new();
    if pos + 12 <= payload.len() {
        let chunk = read_chunk(payload, &mut pos)?;
        if chunk.id == CHUNK_EXTENSION {
            extension = chunk.payload;
        }
    }

    Ok(Txd {
        version,
        device_id,
        textures,
        extension,
        path: None,
        dirty: false,
    })
}

fn parse_texture(payload: &[u8], version: u32) -> Texture {
    let mut pos = 0;
    let mut struct_payload = None;
    let mut extension = Vec::new();
    while pos + 12 <= payload.len() {
        let Ok(chunk) = read_chunk(payload, &mut pos) else {
            break;
        };
        match chunk.id {
            CHUNK_STRUCT => struct_payload = Some(chunk.payload),
            CHUNK_EXTENSION => extension = chunk.payload,
            _ => {}
        }
    }

    let mut texture = Texture {
        name: String::new(),
        mask_name: String::new(),
        name_dirty: false,
        mask_dirty: false,
        pixels_dirty: false,
        version,
        platform: 0,
        extension,
        raw_body: Some(payload.to_vec()),
        parsed: None,
    };

    if let Some(data) = struct_payload {
        if data.len() >= 4 {
            texture.platform = u32::from_le_bytes(data[0..4].try_into().unwrap());
        }
        if data.len() >= 72 {
            texture.name = read_name(&data[8..40]);
            texture.mask_name = read_name(&data[40..72]);
        }
        if texture.platform == 8 || texture.platform == 9 {
            texture.parsed = parse_pc_struct(&data, texture.platform);
        }
    }
    texture
}

fn parse_pc_struct(data: &[u8], platform: u32) -> Option<ParsedTexture> {
    if data.len() < 88 {
        return None;
    }
    let filter_flags = u32::from_le_bytes(data[4..8].try_into().unwrap());
    let raster_format = u32::from_le_bytes(data[72..76].try_into().unwrap());
    let (d3d_format, dxt_type, has_alpha, is_cube, auto_mipmaps, compressed_flag, width, height, depth, mip_count, raster_type) =
        if platform == 9 {
            let d3d_format = u32::from_le_bytes(data[76..80].try_into().unwrap());
            let width = u16::from_le_bytes(data[80..82].try_into().unwrap()) as u32;
            let height = u16::from_le_bytes(data[82..84].try_into().unwrap()) as u32;
            let depth = data[84];
            let mip_count = data[85];
            let raster_type = data[86] & 0x07;
            let flags = data[87];
            (
                d3d_format,
                dxt_type_from_d3d(d3d_format),
                flags & 0x01 != 0,
                flags & 0x02 != 0,
                flags & 0x04 != 0,
                flags & 0x08 != 0,
                width,
                height,
                depth,
                mip_count,
                raster_type,
            )
        } else {
            let has_alpha = u32::from_le_bytes(data[76..80].try_into().unwrap()) != 0;
            let width = u16::from_le_bytes(data[80..82].try_into().unwrap()) as u32;
            let height = u16::from_le_bytes(data[82..84].try_into().unwrap()) as u32;
            let depth = data[84];
            let mip_count = data[85];
            let raster_type = data[86] & 0x07;
            let dxt_type = data[87];
            (
                0,
                dxt_type,
                has_alpha,
                false,
                raster_format & (1 << 12) != 0,
                dxt_type != 0,
                width,
                height,
                depth,
                mip_count,
                raster_type,
            )
        };

    if width == 0 || height == 0 || mip_count == 0 {
        return None;
    }

    let pal = palette_kind(raster_format);
    let mut cursor = 88usize;
    let mut palette = Vec::new();
    if pal != PaletteKind::None {
        let depth_bits = palette_entry_depth(raster_format);
        let preferred = if pal == PaletteKind::Pal4 { 32 } else { 256 };
        let fallback = if pal == PaletteKind::Pal4 { 16 } else { 256 };
        let mut count = preferred;
        let mut bytes = palette_bytes(count, depth_bits);
        if cursor + bytes > data.len() && count != fallback {
            count = fallback;
            bytes = palette_bytes(count, depth_bits);
        }
        if cursor + bytes > data.len() {
            return None;
        }
        palette = data[cursor..cursor + bytes].to_vec();
        cursor += bytes;
    }

    let codec = resolve_codec(platform, raster_format, d3d_format, dxt_type, pal, depth);
    let mut warning = None;
    let mut mips = Vec::new();
    let mut mip_w = width;
    let mut mip_h = height;
    for level in 0..mip_count {
        if cursor + 4 > data.len() {
            warning = Some("mip chain was cut short".to_string());
            break;
        }
        let size = u32::from_le_bytes(data[cursor..cursor + 4].try_into().unwrap()) as usize;
        cursor += 4;
        if size == 0 {
            if warning.is_none() {
                warning = Some("texture contains an empty mip level".to_string());
            }
            break;
        }
        if cursor + size > data.len() {
            warning = Some("mip data runs past the end of the texture".to_string());
            break;
        }
        let bytes = data[cursor..cursor + size].to_vec();
        cursor += size;
        if let Some(expected) = expected_mip_size(codec, mip_w, mip_h, depth, pal) {
            if expected != size && warning.is_none() {
                warning = Some(format!(
                    "mip {level} is {size} bytes, expected {expected}"
                ));
            }
        }
        mips.push(bytes);
        if mip_w == 1 && mip_h == 1 {
            break;
        }
        mip_w = (mip_w / 2).max(1);
        mip_h = (mip_h / 2).max(1);
    }
    if mips.is_empty() {
        warning = Some("no readable mip data".to_string());
    }

    Some(ParsedTexture {
        width,
        height,
        depth,
        raster_format,
        d3d_format,
        dxt_type,
        has_alpha,
        is_cube,
        auto_mipmaps,
        compressed_flag,
        filter_flags,
        raster_type,
        palette,
        mips,
        codec,
        warning,
    })
}

fn texture_payload(texture: &Texture) -> Result<Vec<u8>, String> {
    if texture.pixels_dirty {
        return build_native_body(texture);
    }
    if let Some(raw) = &texture.raw_body {
        if texture.name_dirty || texture.mask_dirty {
            if texture.platform != 8 && texture.platform != 9 {
                return Err(format!(
                    "“{}” is not a PC texture, so its name cannot be changed safely",
                    texture.name
                ));
            }
            let mut body = raw.clone();
            patch_names(&mut body, &texture.name, &texture.mask_name)?;
            return Ok(body);
        }
        return Ok(raw.clone());
    }
    build_native_body(texture)
}

fn build_native_body(texture: &Texture) -> Result<Vec<u8>, String> {
    let parsed = texture
        .parsed
        .as_ref()
        .ok_or_else(|| format!("“{}” has no pixel data to write", texture.name))?;
    let mut struct_data = vec![0u8; 88];
    struct_data[0..4].copy_from_slice(&texture.platform.to_le_bytes());
    struct_data[4..8].copy_from_slice(&parsed.filter_flags.to_le_bytes());
    write_name_at(&mut struct_data[8..40], &texture.name);
    write_name_at(&mut struct_data[40..72], &texture.mask_name);
    struct_data[72..76].copy_from_slice(&parsed.raster_format.to_le_bytes());
    if texture.platform == 8 {
        let alpha = u32::from(parsed.has_alpha);
        struct_data[76..80].copy_from_slice(&alpha.to_le_bytes());
    } else {
        struct_data[76..80].copy_from_slice(&parsed.d3d_format.to_le_bytes());
    }
    let width = u16::try_from(parsed.width).map_err(|_| "width does not fit in a TXD".to_string())?;
    let height = u16::try_from(parsed.height).map_err(|_| "height does not fit in a TXD".to_string())?;
    struct_data[80..82].copy_from_slice(&width.to_le_bytes());
    struct_data[82..84].copy_from_slice(&height.to_le_bytes());
    struct_data[84] = parsed.depth;
    struct_data[85] = u8::try_from(parsed.mips.len()).unwrap_or(255);
    struct_data[86] = parsed.raster_type & 0x07;
    if texture.platform == 9 {
        let mut flags = 0u8;
        if parsed.has_alpha {
            flags |= 0x01;
        }
        if parsed.auto_mipmaps {
            flags |= 0x04;
        }
        if parsed.compressed_flag {
            flags |= 0x08;
        }
        struct_data[87] = flags;
    } else {
        struct_data[87] = parsed.dxt_type;
    }
    struct_data.extend_from_slice(&parsed.palette);
    for mip in &parsed.mips {
        let size = u32::try_from(mip.len()).map_err(|_| "mip level is too large".to_string())?;
        struct_data.extend_from_slice(&size.to_le_bytes());
        struct_data.extend_from_slice(mip);
    }

    let mut body = Vec::new();
    write_chunk(&mut body, CHUNK_STRUCT, texture.version, &struct_data);
    write_chunk(
        &mut body,
        CHUNK_EXTENSION,
        texture.version,
        &texture.extension,
    );
    Ok(body)
}

fn patch_names(body: &mut [u8], name: &str, mask: &str) -> Result<(), String> {
    if body.len() < 12 {
        return Err("texture chunk is too small to rename".to_string());
    }
    let id = u32::from_le_bytes(body[0..4].try_into().unwrap());
    let size = u32::from_le_bytes(body[4..8].try_into().unwrap()) as usize;
    if id != CHUNK_STRUCT || size < 72 || body.len() < 12 + 72 {
        return Err("texture header is not a PC native texture".to_string());
    }
    write_name_at(&mut body[12 + 8..12 + 40], name);
    write_name_at(&mut body[12 + 40..12 + 72], mask);
    Ok(())
}

fn decode_mip(parsed: &ParsedTexture, level: usize) -> Result<ImageRgba, String> {
    if parsed.is_cube {
        return Err("cube textures are kept, but not previewed".to_string());
    }
    let data = parsed
        .mips
        .get(level)
        .ok_or_else(|| "that mip level does not exist".to_string())?;
    let (width, height) = mip_size(parsed.width, parsed.height, level);
    if let Some(expected) = expected_mip_size(parsed.codec, width, height, parsed.depth, palette_kind(parsed.raster_format))
    {
        if data.len() < expected {
            return Err("mip data is shorter than this format needs".to_string());
        }
    }
    let pixels = match parsed.codec {
        Codec::Bgra32 { ignore_alpha } => decode_8888(data, width, height, false, ignore_alpha)?,
        Codec::Rgba32 => decode_8888(data, width, height, true, false)?,
        Codec::Rgb565 => decode_565(data, width, height)?,
        Codec::Argb1555 => decode_1555(data, width, height)?,
        Codec::Argb4444 => decode_4444(data, width, height)?,
        Codec::Lum8 => decode_lum(data, width, height, false)?,
        Codec::LumAlpha => decode_lum(data, width, height, true)?,
        Codec::Pal8 => decode_palette(data, width, height, &parsed.palette, parsed.raster_format, 8)?,
        Codec::Pal4 => decode_palette(data, width, height, &parsed.palette, parsed.raster_format, 4)?,
        Codec::Dxt1 => decode_dxt(data, width, height, 1)?,
        Codec::Dxt3 => decode_dxt(data, width, height, 3)?,
        Codec::Dxt5 => decode_dxt(data, width, height, 5)?,
        Codec::Rgb555 => {
            let mut pixels = decode_1555(data, width, height)?;
            for pixel in pixels.chunks_exact_mut(4) {
                pixel[3] = 255;
            }
            pixels
        }
        Codec::Unknown => return Err("this pixel format is not decoded yet".to_string()),
    };
    Ok(ImageRgba {
        width,
        height,
        pixels,
    })
}

fn decode_8888(data: &[u8], width: u32, height: u32, rgba: bool, ignore_alpha: bool) -> Result<Vec<u8>, String> {
    let row = row_stride(width, 32);
    need(data, row as usize * height as usize)?;
    let mut out = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let src = (y * row + x * 4) as usize;
            let dst = ((y * width + x) * 4) as usize;
            if rgba {
                out[dst] = data[src];
                out[dst + 1] = data[src + 1];
                out[dst + 2] = data[src + 2];
                out[dst + 3] = if ignore_alpha { 255 } else { data[src + 3] };
            } else {
                out[dst] = data[src + 2];
                out[dst + 1] = data[src + 1];
                out[dst + 2] = data[src];
                out[dst + 3] = if ignore_alpha { 255 } else { data[src + 3] };
            }
        }
    }
    Ok(out)
}

fn decode_565(data: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let row = row_stride(width, 16);
    need(data, row as usize * height as usize)?;
    let mut out = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let src = (y * row + x * 2) as usize;
            let pixel = u16::from_le_bytes([data[src], data[src + 1]]);
            let (r, g, b) = unpack_565(pixel);
            let dst = ((y * width + x) * 4) as usize;
            out[dst] = r;
            out[dst + 1] = g;
            out[dst + 2] = b;
            out[dst + 3] = 255;
        }
    }
    Ok(out)
}

fn decode_1555(data: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let row = row_stride(width, 16);
    need(data, row as usize * height as usize)?;
    let mut out = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let src = (y * row + x * 2) as usize;
            let pixel = u16::from_le_bytes([data[src], data[src + 1]]);
            let b = expand_5(pixel & 0x1F);
            let g = expand_5((pixel >> 5) & 0x1F);
            let r = expand_5((pixel >> 10) & 0x1F);
            let a = if pixel & 0x8000 != 0 { 255 } else { 0 };
            let dst = ((y * width + x) * 4) as usize;
            out[dst] = r;
            out[dst + 1] = g;
            out[dst + 2] = b;
            out[dst + 3] = a;
        }
    }
    Ok(out)
}

fn decode_4444(data: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let row = row_stride(width, 16);
    need(data, row as usize * height as usize)?;
    let mut out = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let src = (y * row + x * 2) as usize;
            let pixel = u16::from_le_bytes([data[src], data[src + 1]]);
            let b = expand_4(pixel & 0x0F);
            let g = expand_4((pixel >> 4) & 0x0F);
            let r = expand_4((pixel >> 8) & 0x0F);
            let a = expand_4((pixel >> 12) & 0x0F);
            let dst = ((y * width + x) * 4) as usize;
            out[dst] = r;
            out[dst + 1] = g;
            out[dst + 2] = b;
            out[dst + 3] = a;
        }
    }
    Ok(out)
}

fn decode_lum(data: &[u8], width: u32, height: u32, with_alpha: bool) -> Result<Vec<u8>, String> {
    let depth = if with_alpha { 16 } else { 8 };
    let row = row_stride(width, depth);
    need(data, row as usize * height as usize)?;
    let mut out = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let dst = ((y * width + x) * 4) as usize;
            if with_alpha {
                let src = (y * row + x * 2) as usize;
                let lum = data[src];
                out[dst] = lum;
                out[dst + 1] = lum;
                out[dst + 2] = lum;
                out[dst + 3] = data[src + 1];
            } else {
                let lum = data[(y * row + x) as usize];
                out[dst] = lum;
                out[dst + 1] = lum;
                out[dst + 2] = lum;
                out[dst + 3] = 255;
            }
        }
    }
    Ok(out)
}

fn decode_palette(
    data: &[u8],
    width: u32,
    height: u32,
    palette: &[u8],
    raster_format: u32,
    index_depth: u32,
) -> Result<Vec<u8>, String> {
    let row = row_stride(width, index_depth);
    need(data, row as usize * height as usize)?;
    let entry_depth = palette_entry_depth(raster_format);
    let mut out = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let index = if index_depth == 4 {
                let byte = data[(y * row + x / 2) as usize];
                if x % 2 == 0 { byte & 0x0F } else { byte >> 4 }
            } else {
                data[(y * row + x) as usize]
            } as usize;
            let (r, g, b, a) = palette_color(palette, index, entry_depth);
            let dst = ((y * width + x) * 4) as usize;
            out[dst] = r;
            out[dst + 1] = g;
            out[dst + 2] = b;
            out[dst + 3] = a;
        }
    }
    Ok(out)
}

fn palette_color(palette: &[u8], index: usize, depth: u32) -> (u8, u8, u8, u8) {
    let stride = (depth / 8).max(1) as usize;
    let at = index * stride;
    if at + stride > palette.len() {
        return (255, 0, 255, 255);
    }
    match depth {
        32 => (palette[at], palette[at + 1], palette[at + 2], palette[at + 3]),
        16 => {
            let pixel = u16::from_le_bytes([palette[at], palette[at + 1]]);
            let b = expand_5(pixel & 0x1F);
            let g = expand_5((pixel >> 5) & 0x1F);
            let r = expand_5((pixel >> 10) & 0x1F);
            let a = if pixel & 0x8000 != 0 { 255 } else { 0 };
            (r, g, b, a)
        }
        8 => {
            let lum = palette[at];
            (lum, lum, lum, 255)
        }
        _ => (255, 0, 255, 255),
    }
}

fn decode_dxt(data: &[u8], width: u32, height: u32, kind: u8) -> Result<Vec<u8>, String> {
    let blocks_x = width.div_ceil(4);
    let blocks_y = height.div_ceil(4);
    let block_size: usize = if kind == 1 { 8 } else { 16 };
    need(data, blocks_x as usize * blocks_y as usize * block_size)?;
    let mut out = vec![0u8; (width * height * 4) as usize];
    let mut offset = 0;
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let block = &data[offset..offset + block_size];
            offset += block_size;
            let (alpha, color) = if kind == 1 {
                ([255u8; 16], &block[0..8])
            } else {
                let alpha = if kind == 3 {
                    decode_dxt3_alpha(&block[0..8])
                } else {
                    decode_dxt5_alpha(&block[0..8])
                };
                (alpha, &block[8..16])
            };
            let colors = dxt_colors(color, kind != 1);
            let bits = u32::from_le_bytes(color[4..8].try_into().unwrap());
            for py in 0..4 {
                for px in 0..4 {
                    let x = bx * 4 + px;
                    let y = by * 4 + py;
                    if x >= width || y >= height {
                        continue;
                    }
                    let code = ((bits >> (2 * (py * 4 + px))) & 0x03) as usize;
                    let dst = ((y * width + x) * 4) as usize;
                    out[dst] = colors[code][0];
                    out[dst + 1] = colors[code][1];
                    out[dst + 2] = colors[code][2];
                    let alpha_index = (py * 4 + px) as usize;
                    out[dst + 3] = if kind == 1 {
                        colors[code][3]
                    } else {
                        alpha[alpha_index]
                    };
                }
            }
        }
    }
    Ok(out)
}

fn dxt_colors(block: &[u8], always_four: bool) -> [[u8; 4]; 4] {
    let c0 = u16::from_le_bytes([block[0], block[1]]);
    let c1 = u16::from_le_bytes([block[2], block[3]]);
    let (r0, g0, b0) = unpack_565(c0);
    let (r1, g1, b1) = unpack_565(c1);
    let mut colors = [[0u8; 4]; 4];
    colors[0] = [r0, g0, b0, 255];
    colors[1] = [r1, g1, b1, 255];
    if always_four || c0 > c1 {
        colors[2] = [
            ((2 * r0 as u16 + r1 as u16) / 3) as u8,
            ((2 * g0 as u16 + g1 as u16) / 3) as u8,
            ((2 * b0 as u16 + b1 as u16) / 3) as u8,
            255,
        ];
        colors[3] = [
            ((r0 as u16 + 2 * r1 as u16) / 3) as u8,
            ((g0 as u16 + 2 * g1 as u16) / 3) as u8,
            ((b0 as u16 + 2 * b1 as u16) / 3) as u8,
            255,
        ];
    } else {
        colors[2] = [
            ((r0 as u16 + r1 as u16) / 2) as u8,
            ((g0 as u16 + g1 as u16) / 2) as u8,
            ((b0 as u16 + b1 as u16) / 2) as u8,
            255,
        ];
        colors[3] = [0, 0, 0, 0];
    }
    colors
}

fn decode_dxt3_alpha(block: &[u8]) -> [u8; 16] {
    let mut alpha = [0u8; 16];
    for i in 0..16 {
        let byte = block[i / 2];
        let nibble = if i % 2 == 0 { byte & 0x0F } else { byte >> 4 };
        alpha[i] = nibble * 17;
    }
    alpha
}

fn decode_dxt5_alpha(block: &[u8]) -> [u8; 16] {
    let a0 = block[0];
    let a1 = block[1];
    let mut table = [0u8; 8];
    table[0] = a0;
    table[1] = a1;
    if a0 > a1 {
        for i in 1..7 {
            table[i + 1] = (((7 - i) as u16 * a0 as u16 + i as u16 * a1 as u16) / 7) as u8;
        }
    } else {
        for i in 1..5 {
            table[i + 1] = (((5 - i) as u16 * a0 as u16 + i as u16 * a1 as u16) / 5) as u8;
        }
        table[6] = 0;
        table[7] = 255;
    }
    let mut bits = 0u64;
    for i in 0..6 {
        bits |= (block[2 + i] as u64) << (8 * i);
    }
    let mut alpha = [0u8; 16];
    for i in 0..16 {
        let index = ((bits >> (3 * i)) & 0x07) as usize;
        alpha[i] = table[index];
    }
    alpha
}

fn encode_bgra(rgba: &[u8], width: u32) -> Vec<u8> {
    let height = (rgba.len() / 4) as u32 / width;
    let row = row_stride(width, 32);
    let mut out = vec![0u8; row as usize * height as usize];
    for y in 0..height {
        for x in 0..width {
            let src = ((y * width + x) * 4) as usize;
            let dst = (y * row + x * 4) as usize;
            out[dst] = rgba[src + 2];
            out[dst + 1] = rgba[src + 1];
            out[dst + 2] = rgba[src];
            out[dst + 3] = rgba[src + 3];
        }
    }
    out
}

fn downsample(src: &[u8], width: u32, height: u32) -> (Vec<u8>, u32, u32) {
    let dw = (width / 2).max(1);
    let dh = (height / 2).max(1);
    let mut dst = vec![0u8; (dw * dh * 4) as usize];
    for y in 0..dh {
        for x in 0..dw {
            let mut acc = [0u32; 4];
            let mut count = 0u32;
            for oy in 0..2 {
                for ox in 0..2 {
                    let sx = (x * 2 + ox).min(width - 1);
                    let sy = (y * 2 + oy).min(height - 1);
                    if width == 1 && ox == 1 {
                        continue;
                    }
                    if height == 1 && oy == 1 {
                        continue;
                    }
                    let index = ((sy * width + sx) * 4) as usize;
                    for channel in 0..4 {
                        acc[channel] += src[index + channel] as u32;
                    }
                    count += 1;
                }
            }
            let index = ((y * dw + x) * 4) as usize;
            for channel in 0..4 {
                dst[index + channel] = (acc[channel] / count) as u8;
            }
        }
    }
    (dst, dw, dh)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PaletteKind {
    None,
    Pal8,
    Pal4,
}

fn palette_kind(raster_format: u32) -> PaletteKind {
    match (raster_format >> 13) & 0x03 {
        1 => PaletteKind::Pal8,
        2 => PaletteKind::Pal4,
        _ => PaletteKind::None,
    }
}

fn palette_entry_depth(raster_format: u32) -> u32 {
    match (raster_format >> 8) & 0x0F {
        1 | 2 | 3 | 7 | 10 => 16,
        4 => 8,
        _ => 32,
    }
}

fn palette_bytes(count: u32, depth: u32) -> usize {
    ((count as u64 * depth as u64 + 7) / 8) as usize
}

fn resolve_codec(platform: u32, raster_format: u32, d3d_format: u32, dxt_type: u8, pal: PaletteKind, depth: u8) -> Codec {
    match pal {
        PaletteKind::Pal8 => return Codec::Pal8,
        PaletteKind::Pal4 => return Codec::Pal4,
        PaletteKind::None => {}
    }
    if platform == 8 {
        return match dxt_type {
            1 => Codec::Dxt1,
            2 | 3 => Codec::Dxt3,
            4 | 5 => Codec::Dxt5,
            _ if (raster_format >> 8) & 0x0F == 4 && depth >= 16 => Codec::LumAlpha,
            _ => codec_from_raster(raster_format),
        };
    }
    match d3d_format {
        D3DFMT_A8R8G8B8 => Codec::Bgra32 { ignore_alpha: false },
        D3DFMT_X8R8G8B8 => Codec::Bgra32 { ignore_alpha: true },
        D3DFMT_R5G6B5 => Codec::Rgb565,
        D3DFMT_X1R5G5B5 => Codec::Rgb555,
        D3DFMT_A1R5G5B5 => Codec::Argb1555,
        D3DFMT_A4R4G4B4 => Codec::Argb4444,
        D3DFMT_A8B8G8R8 => Codec::Rgba32,
        D3DFMT_L8 => Codec::Lum8,
        D3DFMT_A8L8 => Codec::LumAlpha,
        D3DFMT_P8 => Codec::Pal8,
        D3DFMT_DXT1 => Codec::Dxt1,
        D3DFMT_DXT2 | D3DFMT_DXT3 => Codec::Dxt3,
        D3DFMT_DXT4 | D3DFMT_DXT5 => Codec::Dxt5,
        _ => codec_from_raster(raster_format),
    }
}

fn codec_from_raster(raster_format: u32) -> Codec {
    match (raster_format >> 8) & 0x0F {
        1 => Codec::Argb1555,
        2 => Codec::Rgb565,
        3 => Codec::Argb4444,
        4 => Codec::Lum8,
        5 | 9 => Codec::Bgra32 { ignore_alpha: false },
        6 => Codec::Bgra32 { ignore_alpha: true },
        10 => Codec::Rgb555,
        _ => Codec::Unknown,
    }
}

fn dxt_type_from_d3d(format: u32) -> u8 {
    match format {
        D3DFMT_DXT1 => 1,
        D3DFMT_DXT2 => 2,
        D3DFMT_DXT3 => 3,
        D3DFMT_DXT4 => 4,
        D3DFMT_DXT5 => 5,
        _ => 0,
    }
}

fn expected_mip_size(codec: Codec, width: u32, height: u32, depth: u8, pal: PaletteKind) -> Option<usize> {
    let size = match codec {
        Codec::Dxt1 => dxt_bytes(1, width, height)?,
        Codec::Dxt3 | Codec::Dxt5 => dxt_bytes(3, width, height)?,
        Codec::Pal4 => row_stride(width, 4) as usize * height as usize,
        Codec::Pal8 => row_stride(width, 8) as usize * height as usize,
        Codec::Unknown => return None,
        _ => {
            let depth = if pal == PaletteKind::None {
                match codec {
                    Codec::Rgb565 | Codec::Argb1555 | Codec::Argb4444 | Codec::Rgb555 | Codec::LumAlpha => 16,
                    Codec::Lum8 => 8,
                    _ => 32,
                }
            } else {
                u32::from(depth)
            };
            row_stride(width, depth) as usize * height as usize
        }
    };
    Some(size)
}

fn dxt_bytes(kind: u8, width: u32, height: u32) -> Option<usize> {
    let block = if kind == 1 { 8usize } else { 16 };
    let blocks = width.div_ceil(4) as usize * height.div_ceil(4) as usize;
    Some(blocks * block)
}

fn row_stride(width: u32, depth: u32) -> u32 {
    let raw = (width as u64 * depth as u64 + 7) / 8;
    ((raw + 3) & !3) as u32
}

fn mip_size(width: u32, height: u32, level: usize) -> (u32, u32) {
    let mut w = width;
    let mut h = height;
    for _ in 0..level {
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    (w, h)
}

fn raster_flags(format_num: u32, palette: u32, mipmaps: bool, auto_mipmaps: bool) -> u32 {
    let mut flags = (format_num & 0x0F) << 8;
    flags |= (palette & 0x03) << 13;
    if auto_mipmaps {
        flags |= 1 << 12;
    }
    if mipmaps {
        flags |= 1 << 15;
    }
    flags
}

fn unpack_565(pixel: u16) -> (u8, u8, u8) {
    let b = expand_5(pixel & 0x1F);
    let g = expand_6((pixel >> 5) & 0x3F);
    let r = expand_5((pixel >> 11) & 0x1F);
    (r, g, b)
}

fn expand_5(value: u16) -> u8 {
    ((value * 255) / 31) as u8
}

fn expand_6(value: u16) -> u8 {
    ((value * 255) / 63) as u8
}

fn expand_4(value: u16) -> u8 {
    (value * 17) as u8
}

fn need(data: &[u8], size: usize) -> Result<(), String> {
    if data.len() < size {
        Err("pixel buffer is shorter than the header claims".to_string())
    } else {
        Ok(())
    }
}

fn read_name(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

fn write_name_at(slot: &mut [u8], name: &str) {
    slot.fill(0);
    let bytes = name.as_bytes();
    let len = bytes.len().min(slot.len().saturating_sub(1));
    slot[..len].copy_from_slice(&bytes[..len]);
}

struct Chunk {
    id: u32,
    version: u32,
    payload: Vec<u8>,
}

fn read_chunk(data: &[u8], pos: &mut usize) -> Result<Chunk, String> {
    if data.len().saturating_sub(*pos) < 12 {
        return Err("file ended in the middle of a chunk header".to_string());
    }
    let id = u32::from_le_bytes(data[*pos..*pos + 4].try_into().unwrap());
    let size = u32::from_le_bytes(data[*pos + 4..*pos + 8].try_into().unwrap()) as usize;
    let version = u32::from_le_bytes(data[*pos + 8..*pos + 12].try_into().unwrap());
    *pos += 12;
    if data.len().saturating_sub(*pos) < size {
        return Err(format!("chunk 0x{id:02X} is truncated"));
    }
    let payload = data[*pos..*pos + size].to_vec();
    *pos += size;
    Ok(Chunk { id, version, payload })
}

fn write_chunk(out: &mut Vec<u8>, id: u32, version: u32, payload: &[u8]) {
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(payload);
}

fn version_number(stamp: u32) -> u32 {
    if stamp & 0xFFFF_0000 == 0 {
        stamp << 8
    } else {
        (((stamp >> 14) & 0x3FF00) + 0x30000) | ((stamp >> 16) & 0x3F)
    }
}

fn uses_extended_dict_header(stamp: u32) -> bool {
    version_number(stamp) > 0x35000
}

fn sample(image: &ImageRgba, x: u32, y: u32) -> [u8; 4] {
    let index = ((y * image.width + x) * 4) as usize;
    image.pixels[index..index + 4].try_into().unwrap_or([0, 0, 0, 255])
}

fn validate_image(image: &ImageRgba) -> Result<(), String> {
    if image.width == 0 || image.height == 0 || image.width > u16::MAX as u32 || image.height > u16::MAX as u32 {
        return Err("image size must be between 1 and 65535".to_string());
    }
    let expected = (image.width as usize)
        .checked_mul(image.height as usize)
        .and_then(|count| count.checked_mul(4))
        .ok_or_else(|| "image is too large".to_string())?;
    if image.pixels.len() != expected {
        return Err("RGBA buffer size does not match the image".to_string());
    }
    Ok(())
}

fn mip_chain(image: &ImageRgba, mipmaps: bool) -> Vec<ImageRgba> {
    let mut levels = vec![image.clone()];
    if !mipmaps {
        return levels;
    }
    let mut width = image.width;
    let mut height = image.height;
    let mut pixels = image.pixels.clone();
    while (width > 1 || height > 1) && levels.len() < 16 {
        let (next, next_w, next_h) = downsample(&pixels, width, height);
        levels.push(ImageRgba {
            width: next_w,
            height: next_h,
            pixels: next.clone(),
        });
        pixels = next;
        width = next_w;
        height = next_h;
    }
    levels
}

fn format_keeps_alpha(format: PixelFormat) -> bool {
    matches!(
        format,
        PixelFormat::Bgra8888
            | PixelFormat::Argb1555
            | PixelFormat::Argb4444
            | PixelFormat::LumAlpha
            | PixelFormat::Pal8
            | PixelFormat::Pal4
            | PixelFormat::Dxt1
            | PixelFormat::Dxt3
            | PixelFormat::Dxt5
    )
}

fn format_header(format: PixelFormat, platform: u32) -> (Codec, u8, u32, u32, u32, u8, bool) {
    let d3d = |value: u32| if platform == 9 { value } else { 0 };
    match format {
        PixelFormat::Bgra8888 => (Codec::Bgra32 { ignore_alpha: false }, 32, 5, 0, d3d(D3DFMT_A8R8G8B8), 0, false),
        PixelFormat::Bgr888 => (Codec::Bgra32 { ignore_alpha: true }, 32, 6, 0, d3d(D3DFMT_X8R8G8B8), 0, false),
        PixelFormat::Rgb565 => (Codec::Rgb565, 16, 2, 0, d3d(D3DFMT_R5G6B5), 0, false),
        PixelFormat::Argb1555 => (Codec::Argb1555, 16, 1, 0, d3d(D3DFMT_A1R5G5B5), 0, false),
        PixelFormat::Rgb555 => (Codec::Rgb555, 16, 10, 0, d3d(D3DFMT_X1R5G5B5), 0, false),
        PixelFormat::Argb4444 => (Codec::Argb4444, 16, 3, 0, d3d(D3DFMT_A4R4G4B4), 0, false),
        PixelFormat::Lum8 => (Codec::Lum8, 8, 4, 0, d3d(D3DFMT_L8), 0, false),
        PixelFormat::LumAlpha => (Codec::LumAlpha, 16, 4, 0, d3d(D3DFMT_A8L8), 0, false),
        PixelFormat::Pal8 => (Codec::Pal8, 8, 5, 1, d3d(D3DFMT_P8), 0, false),
        PixelFormat::Pal4 => (Codec::Pal4, 4, 5, 2, d3d(D3DFMT_P8), 0, false),
        PixelFormat::Dxt1 => (Codec::Dxt1, 16, 2, 0, d3d(D3DFMT_DXT1), 1, true),
        PixelFormat::Dxt3 => (Codec::Dxt3, 32, 3, 0, d3d(D3DFMT_DXT3), 3, true),
        PixelFormat::Dxt5 => (Codec::Dxt5, 32, 5, 0, d3d(D3DFMT_DXT5), 5, true),
    }
}

fn encode_level(image: &ImageRgba, format: PixelFormat, palette: &[[u8; 4]]) -> Vec<u8> {
    match format {
        PixelFormat::Bgra8888 | PixelFormat::Bgr888 => encode_bgra(&image.pixels, image.width),
        PixelFormat::Rgb565 => encode_packed(image, 16, |px| pack_565(px[0], px[1], px[2]).to_le_bytes().to_vec()),
        PixelFormat::Argb1555 => encode_packed(image, 16, |px| pack_1555(px).to_le_bytes().to_vec()),
        PixelFormat::Rgb555 => encode_packed(image, 16, |px| {
            let mut pixel = pack_1555(&[px[0], px[1], px[2], 255]);
            pixel &= 0x7FFF;
            pixel.to_le_bytes().to_vec()
        }),
        PixelFormat::Argb4444 => encode_packed(image, 16, |px| pack_4444(px).to_le_bytes().to_vec()),
        PixelFormat::Lum8 => encode_bytes(image, 8, |px| vec![luma(px)]),
        PixelFormat::LumAlpha => encode_bytes(image, 16, |px| vec![luma(px), px[3]]),
        PixelFormat::Pal8 => encode_indexed(image, palette, 8),
        PixelFormat::Pal4 => encode_indexed(image, palette, 4),
        PixelFormat::Dxt1 => encode_dxt_image(image, 1),
        PixelFormat::Dxt3 => encode_dxt_image(image, 3),
        PixelFormat::Dxt5 => encode_dxt_image(image, 5),
    }
}

fn encode_packed(image: &ImageRgba, depth: u32, pack: impl Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    encode_bytes(image, depth, pack)
}

fn encode_bytes(image: &ImageRgba, depth: u32, pack: impl Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let row = row_stride(image.width, depth) as usize;
    let mut out = vec![0u8; row * image.height as usize];
    let pixel_bytes = ((depth + 7) / 8) as usize;
    for y in 0..image.height {
        for x in 0..image.width {
            let src = ((y * image.width + x) * 4) as usize;
            let packed = pack(&image.pixels[src..src + 4]);
            let dst = y as usize * row + x as usize * pixel_bytes;
            let count = packed.len().min(pixel_bytes);
            out[dst..dst + count].copy_from_slice(&packed[..count]);
        }
    }
    out
}

fn encode_indexed(image: &ImageRgba, palette: &[[u8; 4]], depth: u32) -> Vec<u8> {
    let row = row_stride(image.width, depth) as usize;
    let mut out = vec![0u8; row * image.height as usize];
    for y in 0..image.height {
        for x in 0..image.width {
            let src = ((y * image.width + x) * 4) as usize;
            let index = nearest_color(&image.pixels[src..src + 4], palette) as u8;
            if depth == 4 {
                let at = y as usize * row + (x as usize) / 2;
                if x % 2 == 0 {
                    out[at] = index & 0x0F;
                } else {
                    out[at] |= (index & 0x0F) << 4;
                }
            } else {
                out[y as usize * row + x as usize] = index;
            }
        }
    }
    out
}

fn nearest_color(pixel: &[u8], palette: &[[u8; 4]]) -> usize {
    let mut best = 0usize;
    let mut best_dist = u32::MAX;
    for (index, color) in palette.iter().enumerate() {
        let dist = color_distance(pixel, color);
        if dist < best_dist {
            best_dist = dist;
            best = index;
            if dist == 0 {
                break;
            }
        }
    }
    best
}

fn color_distance(a: &[u8], b: &[u8; 4]) -> u32 {
    let dr = a[0] as i32 - b[0] as i32;
    let dg = a[1] as i32 - b[1] as i32;
    let db = a[2] as i32 - b[2] as i32;
    let da = a[3] as i32 - b[3] as i32;
    (dr * dr + dg * dg + db * db + da * da) as u32
}

fn quantize(pixels: &[u8], count: usize) -> Vec<[u8; 4]> {
    let mut buckets = vec![(0u32, [0u32; 4]); 32 * 32 * 32];
    for pixel in pixels.chunks_exact(4) {
        let key = ((pixel[0] as usize) >> 3 << 10) | ((pixel[1] as usize) >> 3 << 5) | ((pixel[2] as usize) >> 3);
        let bucket = &mut buckets[key];
        bucket.0 += 1;
        for channel in 0..4 {
            bucket.1[channel] += pixel[channel] as u32;
        }
    }
    let mut used: Vec<(u32, [u8; 4])> = buckets
        .iter()
        .filter(|bucket| bucket.0 > 0)
        .map(|bucket| {
            let hits = bucket.0.max(1);
            (
                bucket.0,
                [
                    (bucket.1[0] / hits) as u8,
                    (bucket.1[1] / hits) as u8,
                    (bucket.1[2] / hits) as u8,
                    (bucket.1[3] / hits) as u8,
                ],
            )
        })
        .collect();
    used.sort_by(|left, right| right.0.cmp(&left.0));
    used.truncate(count.max(1));
    if used.is_empty() {
        used.push((1, [0, 0, 0, 255]));
    }
    used.into_iter().map(|(_, color)| color).collect()
}

fn palette_storage(colors: &[[u8; 4]], slots: usize) -> Vec<u8> {
    let mut out = vec![0u8; slots * 4];
    for (index, color) in colors.iter().enumerate().take(slots) {
        out[index * 4..index * 4 + 4].copy_from_slice(color);
    }
    out
}

fn encode_dxt_image(image: &ImageRgba, kind: u8) -> Vec<u8> {
    let blocks_x = image.width.div_ceil(4);
    let blocks_y = image.height.div_ceil(4);
    let block_size = if kind == 1 { 8 } else { 16 };
    let mut out = vec![0u8; blocks_x as usize * blocks_y as usize * block_size];
    let mut offset = 0;
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let mut texels = [[0u8; 4]; 16];
            for py in 0..4 {
                for px in 0..4 {
                    let x = (bx * 4 + px).min(image.width - 1);
                    let y = (by * 4 + py).min(image.height - 1);
                    texels[(py * 4 + px) as usize] = sample(image, x, y);
                }
            }
            let block = encode_dxt_block(&texels, kind);
            out[offset..offset + block.len()].copy_from_slice(&block);
            offset += block_size;
        }
    }
    out
}

fn encode_dxt_block(texels: &[[u8; 4]; 16], kind: u8) -> Vec<u8> {
    let punch_through = kind == 1 && texels.iter().any(|pixel| pixel[3] < 128);
    let mut min = [255u8; 3];
    let mut max = [0u8; 3];
    let mut any = false;
    for pixel in texels {
        if punch_through && pixel[3] < 128 {
            continue;
        }
        any = true;
        for channel in 0..3 {
            min[channel] = min[channel].min(pixel[channel]);
            max[channel] = max[channel].max(pixel[channel]);
        }
    }
    if !any {
        min = [0, 0, 0];
        max = [0, 0, 0];
    }
    let mut c0 = pack_565(max[0], max[1], max[2]);
    let mut c1 = pack_565(min[0], min[1], min[2]);
    if punch_through {
        if c0 > c1 {
            std::mem::swap(&mut c0, &mut c1);
        }
        if c0 == c1 {
            if c1 < 0xFFFF {
                c1 += 1;
            } else {
                c0 -= 1;
            }
        }
    } else if c0 < c1 {
        std::mem::swap(&mut c0, &mut c1);
    } else if c0 == c1 {
        if c0 < 0xFFFF {
            c0 += 1;
        } else {
            c1 -= 1;
        }
    }
    let colors = dxt_colors(&{
        let mut block = [0u8; 8];
        block[0..2].copy_from_slice(&c0.to_le_bytes());
        block[2..4].copy_from_slice(&c1.to_le_bytes());
        block
    }, !punch_through);
    let mut indices = 0u32;
    for (index, pixel) in texels.iter().enumerate() {
        let code = if punch_through && pixel[3] < 128 {
            3
        } else {
            closest_color(pixel, &colors)
        };
        indices |= (code as u32) << (2 * index);
    }
    let mut color = [0u8; 8];
    color[0..2].copy_from_slice(&c0.to_le_bytes());
    color[2..4].copy_from_slice(&c1.to_le_bytes());
    color[4..8].copy_from_slice(&indices.to_le_bytes());
    if kind == 1 {
        return color.to_vec();
    }
    let mut block = vec![0u8; 16];
    if kind == 3 {
        for (index, pixel) in texels.iter().enumerate() {
            let nibble = ((pixel[3] as u16 * 15 + 8) / 255) as u8;
            if index % 2 == 0 {
                block[index / 2] = nibble;
            } else {
                block[index / 2] |= nibble << 4;
            }
        }
    } else {
        block[..8].copy_from_slice(&encode_dxt5_alpha(texels));
    }
    block[8..16].copy_from_slice(&color);
    block
}

fn closest_color(pixel: &[u8; 4], colors: &[[u8; 4]; 4]) -> u8 {
    let mut best = 0u8;
    let mut best_dist = u32::MAX;
    for (index, color) in colors.iter().enumerate() {
        if color[3] == 0 {
            continue;
        }
        let dist = color_distance(pixel, color);
        if dist < best_dist {
            best_dist = dist;
            best = index as u8;
        }
    }
    best
}

fn alpha_table(a0: u8, a1: u8) -> [u8; 8] {
    let mut table = [0u8; 8];
    table[0] = a0;
    table[1] = a1;
    if a0 > a1 {
        for step in 1..7 {
            table[step + 1] = (((7 - step) as u16 * a0 as u16 + step as u16 * a1 as u16) / 7) as u8;
        }
    } else {
        for step in 1..5 {
            table[step + 1] = (((5 - step) as u16 * a0 as u16 + step as u16 * a1 as u16) / 5) as u8;
        }
        table[6] = 0;
        table[7] = 255;
    }
    table
}

fn encode_dxt5_alpha(texels: &[[u8; 4]; 16]) -> [u8; 8] {
    let mut low = 255u8;
    let mut high = 0u8;
    for pixel in texels {
        low = low.min(pixel[3]);
        high = high.max(pixel[3]);
    }
    let mut out = [0u8; 8];
    if low == high {
        out[0] = high;
        out[1] = low;
        return out;
    }
    out[0] = high;
    out[1] = low;
    let table = alpha_table(high, low);
    let mut bits = 0u64;
    for (index, pixel) in texels.iter().enumerate() {
        let mut best = 0u64;
        let mut best_delta = 255u8;
        for (code, alpha) in table.iter().enumerate() {
            let delta = pixel[3].abs_diff(*alpha);
            if delta < best_delta {
                best_delta = delta;
                best = code as u64;
            }
        }
        bits |= best << (3 * index);
    }
    for byte in 0..6 {
        out[2 + byte] = ((bits >> (8 * byte)) & 0xFF) as u8;
    }
    out
}

fn pack_565(r: u8, g: u8, b: u8) -> u16 {
    let r = (r as u16 * 31 + 127) / 255;
    let g = (g as u16 * 63 + 127) / 255;
    let b = (b as u16 * 31 + 127) / 255;
    (r << 11) | (g << 5) | b
}

fn pack_1555(pixel: &[u8]) -> u16 {
    let r = (pixel[0] as u16 * 31 + 127) / 255;
    let g = (pixel[1] as u16 * 31 + 127) / 255;
    let b = (pixel[2] as u16 * 31 + 127) / 255;
    let a = if pixel[3] >= 128 { 1 } else { 0 };
    (a << 15) | (r << 10) | (g << 5) | b
}

fn pack_4444(pixel: &[u8]) -> u16 {
    let r = (pixel[0] as u16 * 15 + 8) / 255;
    let g = (pixel[1] as u16 * 15 + 8) / 255;
    let b = (pixel[2] as u16 * 15 + 8) / 255;
    let a = (pixel[3] as u16 * 15 + 8) / 255;
    (a << 12) | (r << 8) | (g << 4) | b
}

fn luma(pixel: &[u8]) -> u8 {
    ((pixel[0] as u16 + pixel[1] as u16 + pixel[2] as u16) / 3) as u8
}

pub fn pack_filter(filter: u8, u_addr: u8, v_addr: u8) -> u32 {
    u32::from(filter) | (u32::from(u_addr) << 8) | (u32::from(v_addr) << 12)
}

pub fn unpack_filter(flags: u32) -> (u8, u8, u8) {
    let filter = (flags & 0xFF) as u8;
    let u_addr = ((flags >> 8) & 0x0F) as u8;
    let v_addr = ((flags >> 12) & 0x0F) as u8;
    (
        if filter == 0 { 2 } else { filter },
        if u_addr == 0 { 1 } else { u_addr },
        if v_addr == 0 { 1 } else { v_addr },
    )
}

fn adjust_filter(flags: u32, mipmaps: bool) -> u32 {
    let (filter, u_addr, v_addr) = unpack_filter(flags);
    let filter = if mipmaps {
        match filter {
            1 => 3,
            2 => 6,
            other => other,
        }
    } else {
        match filter {
            3 | 5 => 1,
            4 | 6 => 2,
            other => other,
        }
    };
    pack_filter(filter, u_addr, v_addr)
}

fn patch_struct_u32(body: &mut [u8], offset: usize, value: u32) -> Result<(), String> {
    if body.len() < 12 + offset + 4 {
        return Err("texture header is too small".to_string());
    }
    let id = u32::from_le_bytes(body[0..4].try_into().unwrap());
    if id != CHUNK_STRUCT {
        return Err("texture header is not a PC native texture".to_string());
    }
    body[12 + offset..12 + offset + 4].copy_from_slice(&value.to_le_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, rgba: [u8; 4]) -> ImageRgba {
        ImageRgba {
            width,
            height,
            pixels: rgba.to_vec().repeat((width * height) as usize),
        }
    }

    #[test]
    fn roundtrip_d3d9_texture() {
        let mut txd = Txd::empty();
        let mut texture = Texture {
            name: "crate".into(),
            mask_name: "crate_a".into(),
            name_dirty: false,
            mask_dirty: false,
            pixels_dirty: true,
            version: SA_VERSION_STAMP,
            platform: 9,
            extension: Vec::new(),
            raw_body: None,
            parsed: None,
        };
        texture
            .replace_rgba(solid(4, 2, [10, 20, 30, 255]))
            .unwrap();
        txd.textures.push(texture);
        let bytes = txd.save().unwrap();
        let loaded = Txd::load(&bytes).unwrap();
        assert_eq!(loaded.textures.len(), 1);
        assert_eq!(loaded.textures[0].name, "crate");
        assert_eq!(loaded.textures[0].mask_name, "crate_a");
        assert_eq!(loaded.textures[0].platform, 9);
        let image = loaded.textures[0].decode_mip(0).unwrap();
        assert_eq!((image.width, image.height), (4, 2));
        assert_eq!(&image.pixels[0..4], &[10, 20, 30, 255]);
        assert!(loaded.textures[0].parsed.as_ref().unwrap().mips.len() > 1);
    }

    #[test]
    fn rename_keeps_original_pixels() {
        let mut txd = Txd::empty();
        let mut texture = Texture {
            name: "sign".into(),
            mask_name: String::new(),
            name_dirty: false,
            mask_dirty: false,
            pixels_dirty: true,
            version: SA_VERSION_STAMP,
            platform: 9,
            extension: vec![1, 2, 3, 4],
            raw_body: None,
            parsed: None,
        };
        texture.replace_rgba(solid(2, 2, [1, 2, 3, 4])).unwrap();
        txd.textures.push(texture);
        let bytes = txd.save().unwrap();
        let mut loaded = Txd::load(&bytes).unwrap();
        assert_eq!(loaded.textures[0].extension, vec![1, 2, 3, 4]);
        loaded.textures[0].name = "board".into();
        loaded.textures[0].name_dirty = true;
        let again = Txd::load(&loaded.save().unwrap()).unwrap();
        assert_eq!(again.textures[0].name, "board");
        assert_eq!(&again.textures[0].decode_mip(0).unwrap().pixels[0..4], &[1, 2, 3, 4]);
    }

    #[test]
    fn d3d8_roundtrip() {
        let mut txd = Txd::empty();
        let mut texture = Texture {
            name: "vc".into(),
            mask_name: String::new(),
            name_dirty: false,
            mask_dirty: false,
            pixels_dirty: true,
            version: SA_VERSION_STAMP,
            platform: 8,
            extension: Vec::new(),
            raw_body: None,
            parsed: None,
        };
        texture.replace_rgba(solid(2, 2, [255, 0, 0, 128])).unwrap();
        txd.textures.push(texture);
        let loaded = Txd::load(&txd.save().unwrap()).unwrap();
        assert_eq!(loaded.textures[0].platform, 8);
        let image = loaded.textures[0].decode_mip(0).unwrap();
        assert_eq!(&image.pixels[0..4], &[255, 0, 0, 128]);
        assert!(loaded.textures[0].parsed.as_ref().unwrap().has_alpha);
    }

    #[test]
    fn dxt1_block_decodes_white_and_transparent() {
        let mut block = [0u8; 8];
        block[0..2].copy_from_slice(&0x0000u16.to_le_bytes());
        block[2..4].copy_from_slice(&0xFFFFu16.to_le_bytes());
        let mut indices = 0u32;
        indices |= 3 << 2;
        block[4..8].copy_from_slice(&indices.to_le_bytes());
        let pixels = decode_dxt(&block, 4, 4, 1).unwrap();
        assert_eq!(&pixels[0..4], &[0, 0, 0, 255]);
        assert_eq!(&pixels[4..8], &[0, 0, 0, 0]);
    }

    #[test]
    fn version_stamp_is_san_andreas() {
        assert!(uses_extended_dict_header(SA_VERSION_STAMP));
        assert_eq!(version_number(SA_VERSION_STAMP), 0x36003);
    }

    fn fresh(platform: u32) -> Texture {
        Texture {
            name: "tex".into(),
            mask_name: String::new(),
            name_dirty: false,
            mask_dirty: false,
            pixels_dirty: false,
            version: SA_VERSION_STAMP,
            platform,
            extension: Vec::new(),
            raw_body: None,
            parsed: None,
        }
    }

    #[test]
    fn resize_and_565_roundtrip() {
        let mut texture = fresh(9);
        texture
            .reencode(solid(8, 4, [255, 0, 0, 255]), PixelFormat::Rgb565, false)
            .unwrap();
        texture.resize(4, 2, true).unwrap();
        let loaded = Txd::load(&{
            let mut txd = Txd::empty();
            txd.textures.push(texture);
            txd.save().unwrap()
        })
        .unwrap();
        let image = loaded.textures[0].decode_mip(0).unwrap();
        assert_eq!((image.width, image.height), (4, 2));
        assert_eq!(&image.pixels[0..3], &[255, 0, 0]);
        assert_eq!(loaded.textures[0].format_label(), "R5G6B5");
        assert_eq!(loaded.textures[0].parsed.as_ref().unwrap().mips.len(), 1);
    }

    #[test]
    fn dxt5_solid_alpha_roundtrip() {
        let mut texture = fresh(9);
        texture
            .reencode(solid(4, 4, [0, 0, 255, 128]), PixelFormat::Dxt5, false)
            .unwrap();
        let loaded = Txd::load(&{
            let mut txd = Txd::empty();
            txd.textures.push(texture);
            txd.save().unwrap()
        })
        .unwrap();
        let image = loaded.textures[0].decode_mip(0).unwrap();
        assert!(image.pixels[2] > 240, "blue {}", image.pixels[2]);
        assert!((image.pixels[3] as i16 - 128).abs() <= 8, "alpha {}", image.pixels[3]);
        assert!(loaded.textures[0].parsed.as_ref().unwrap().compressed_flag);
    }
}
