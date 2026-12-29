// Scale in the X server so only thumbnail-sized images cross the connection.
use anyhow::{Context, Result, ensure};
use x11rb::{
    connection::Connection,
    protocol::{
        render::{ConnectionExt as _, CreatePictureAux, PictOp, Transform},
        xfixes::ConnectionExt as _,
        xproto::{ConnectionExt as _, ImageFormat, SubwindowMode},
    },
    rust_connection::RustConnection,
};
pub struct Capture {
    conn: RustConnection,
    root: u32,
    window: u32,
    src: u32,
    dst: u32,
    pixmap: u32,
    width: u16,
    height: u16,
    original: (u16, u16),
    cursor: bool,
}
impl Capture {
    pub fn open(
        id: Option<u32>,
        original: (u16, u16),
        width: u16,
        height: u16,
        hide: bool,
    ) -> Result<Self> {
        let (conn, n) = x11rb::connect(None)?;
        let root = conn.setup().roots[n].root;
        let window = id.unwrap_or(root);
        let attr = conn.get_window_attributes(window)?.reply()?;
        conn.render_query_version(0, 11)?.reply()?;
        let formats = conn.render_query_pict_formats()?.reply()?;
        let format = formats.screens[n]
            .depths
            .iter()
            .flat_map(|d| &d.visuals)
            .find(|v| v.visual == attr.visual)
            .context("visual")?
            .format;
        let target = formats
            .formats
            .iter()
            .find(|f| {
                f.depth == 24
                    && f.direct.red_shift == 16
                    && f.direct.green_shift == 8
                    && f.direct.blue_shift == 0
            })
            .context("RGB24")?;
        ensure!(
            conn.setup()
                .pixmap_formats
                .iter()
                .any(|f| f.depth == 24 && f.bits_per_pixel == 32)
                && conn.setup().image_byte_order == x11rb::protocol::xproto::ImageOrder::LSB_FIRST,
            "X11 packing"
        );
        let src = conn.generate_id()?;
        let dst = conn.generate_id()?;
        let pixmap = conn.generate_id()?;
        conn.create_pixmap(24, pixmap, root, width, height)?
            .check()?;
        conn.render_create_picture(
            src,
            window,
            format,
            &CreatePictureAux::new().subwindowmode(SubwindowMode::INCLUDE_INFERIORS),
        )?
        .check()?;
        conn.render_create_picture(dst, pixmap, target.id, &CreatePictureAux::new())?
            .check()?;
        conn.render_set_picture_transform(
            src,
            Transform {
                matrix11: (65536i64 * original.0 as i64 / width as i64) as i32,
                matrix22: (65536i64 * original.1 as i64 / height as i64) as i32,
                matrix33: 65536,
                ..Default::default()
            },
        )?
        .check()?;
        conn.render_set_picture_filter(src, b"bilinear", &[])?
            .check()?;
        let cursor = !hide && conn.xfixes_query_version(2, 0)?.reply().is_ok();
        Ok(Self {
            conn,
            root,
            window,
            src,
            dst,
            pixmap,
            width,
            height,
            original,
            cursor,
        })
    }
    pub fn frame(&self) -> Result<Vec<u8>> {
        let c = &self.conn;
        let (w, h) = (self.width, self.height);
        let draw = c.render_composite(
            PictOp::SRC,
            self.src,
            0u32,
            self.dst,
            0,
            0,
            0,
            0,
            0,
            0,
            w,
            h,
        )?;
        let image = c.get_image(ImageFormat::Z_PIXMAP, self.pixmap, 0, 0, w, h, u32::MAX)?;
        let cursor = if self.cursor {
            Some((
                c.xfixes_get_cursor_image()?,
                c.translate_coordinates(self.window, self.root, 0, 0)?,
            ))
        } else {
            None
        };
        let mut pixels = image.reply()?.data;
        draw.check()?;
        ensure!(
            pixels.len() == w as usize * h as usize * 4,
            "preview stride"
        );
        for p in pixels.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
            p[3] = 255;
        }
        if let Some((mouse, origin)) = cursor {
            let mouse = mouse.reply()?;
            let origin = origin.reply()?;
            let (sx, sy) = (
                w as f32 / self.original.0 as f32,
                h as f32 / self.original.1 as f32,
            );
            let left =
                ((mouse.x as f32 - origin.dst_x as f32 - mouse.xhot as f32) * sx).round() as i32;
            let top =
                ((mouse.y as f32 - origin.dst_y as f32 - mouse.yhot as f32) * sy).round() as i32;
            for y in 0..(mouse.height as f32 * sy).ceil() as i32 {
                for x in 0..(mouse.width as f32 * sx).ceil() as i32 {
                    let (px, py) = ((left + x) as usize, (top + y) as usize);
                    if px >= w as usize || py >= h as usize {
                        continue;
                    }
                    let i =
                        (y as f32 / sy) as usize * mouse.width as usize + (x as f32 / sx) as usize;
                    let Some(argb) = mouse.cursor_image.get(i) else {
                        continue;
                    };
                    let [a, r, g, b] = argb.to_be_bytes();
                    let offset = (py * w as usize + px) * 4;
                    for (channel, fg) in pixels[offset..offset + 3].iter_mut().zip([r, g, b]) {
                        *channel =
                            fg.saturating_add((*channel as u16 * (255 - a as u16) / 255) as u8);
                    }
                }
            }
        }
        Ok(pixels)
    }
}
