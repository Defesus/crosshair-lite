use std::path::Path;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct ImageData {
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA8 pixels.
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Config {
    /// Overall width of the crosshair in screen pixels.
    pub size: f32,
    /// Thickness of each arm in pixels.
    pub thickness: f32,
    /// Empty space between the centre and each arm.
    pub gap: f32,
    /// Overall opacity, 0.1 ..= 1.0.
    pub opacity: f32,
    pub color: [u8; 3],
    pub dot: bool,
    pub dot_size: f32,
    pub outline: bool,
    pub outline_width: f32,
    pub outline_color: [u8; 3],
    pub use_image: bool,
    pub image: Option<Arc<ImageData>>,
    pub image_name: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            size: 64.0,
            thickness: 4.0,
            gap: 12.0,
            opacity: 1.0,
            color: [57, 255, 136],
            dot: true,
            dot_size: 4.0,
            outline: true,
            outline_width: 2.0,
            outline_color: [6, 10, 8],
            use_image: false,
            image: None,
            image_name: String::new(),
        }
    }
}

impl Config {
    pub fn color_hex(&self) -> String {
        format!(
            "#{:02X}{:02X}{:02X}",
            self.color[0], self.color[1], self.color[2]
        )
    }

    pub fn outline_hex(&self) -> String {
        format!(
            "#{:02X}{:02X}{:02X}",
            self.outline_color[0], self.outline_color[1], self.outline_color[2]
        )
    }

    pub fn image_dimensions(&self) -> Option<(u32, u32)> {
        self.image.as_ref().map(|i| (i.width, i.height))
    }

    pub fn image_file_name(&self) -> &str {
        if self.image_name.is_empty() {
            "Custom crosshair"
        } else {
            Path::new(&self.image_name)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Custom crosshair")
        }
    }

    pub fn set_image(&mut self, path: &Path, image: ImageData) {
        self.image = Some(Arc::new(image));
        self.image_name = path.to_string_lossy().into_owned();
        self.use_image = true;
    }

    pub fn clear_image(&mut self) {
        self.image = None;
        self.image_name.clear();
        self.use_image = false;
    }

    /// Values that keep the vector crosshair usable while the user drags sliders.
    pub fn normalize(&mut self) {
        self.size = self.size.clamp(24.0, 240.0);
        self.thickness = self.thickness.clamp(1.0, 16.0);
        self.gap = self.gap.clamp(0.0, 60.0);
        self.opacity = self.opacity.clamp(0.1, 1.0);
        self.dot_size = self.dot_size.clamp(2.0, 16.0);
        self.outline_width = self.outline_width.clamp(0.0, 8.0);
        if self.image.is_none() {
            self.use_image = false;
            self.image_name.clear();
        }
    }
}

pub fn load_png(path: &Path) -> Result<ImageData, String> {
    let img = image::open(path).map_err(|e| format!("Could not open the image:\n{e}"))?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return Err("The image has no pixels.".into());
    }
    if width > 8192 || height > 8192 {
        return Err("The image is too large (maximum 8192 x 8192).".into());
    }
    Ok(ImageData {
        width,
        height,
        pixels: rgba.into_raw(),
    })
}

pub const PRESET_COLORS: [[u8; 3]; 8] = [
    [57, 255, 136],
    [0, 229, 255],
    [255, 59, 92],
    [255, 209, 102],
    [192, 132, 252],
    [255, 255, 255],
    [255, 122, 26],
    [77, 124, 254],
];
