/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

use std::collections::HashMap;
use std::ops::Range;

use egui::epaint::textures::TexturesDelta;
use egui::epaint::{ClippedPrimitive, Primitive, Vertex};
use egui::{ColorImage, ImageData, Rect, TextureId};

type Color = [u8; 4];

/// Rasterizes triangles. It takes the nearest texel instead of blending several,
/// which makes no difference for text because egui aligns that to pixels.
#[derive(Default)]
pub struct Painter {
    textures: HashMap<TextureId, ColorImage>,
    pixels: Vec<Color>,
    width: usize,
}

impl Painter {
    pub fn set_textures(&mut self, delta: &TexturesDelta) {
        for (id, changes) in &delta.set {
            for change in changes {
                let ImageData::Color(image) = &change.image;
                let Some([left, top]) = change.pos else {
                    self.textures.insert(*id, ColorImage::clone(image));
                    continue;
                };
                let Some(texture) = self.textures.get_mut(id) else {
                    continue;
                };
                let [width, height] = image.resolution();
                for y in 0..height {
                    let target = (top + y) * texture.resolution()[0] + left;
                    texture.pixels_mut()[target..target + width]
                        .copy_from_slice(&image.pixels()[y * width..(y + 1) * width]);
                }
            }
        }
    }

    pub fn free_textures(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    /// Returns rows of RGBA pixels.
    pub fn paint(
        &mut self,
        primitives: &[ClippedPrimitive],
        scale: f32,
        width: u32,
        height: u32,
    ) -> &[Color] {
        self.width = width as usize;
        self.pixels.clear();
        self.pixels
            .resize(self.width * height as usize, [0, 0, 0, 255]);
        for ClippedPrimitive {
            clip_rect,
            primitive,
        } in primitives
        {
            let clip = Clip::new(*clip_rect * scale, width, height);
            let mesh = match primitive {
                Primitive::Mesh(mesh) => mesh,
                _ => continue,
            };
            let Some(texture) = self.textures.get(&mesh.texture_id) else {
                continue;
            };
            let mut target = Target {
                pixels: &mut self.pixels,
                width: self.width,
                clip,
                texture,
            };
            for triangle in mesh.indices.as_chunks::<3>().0 {
                let corners =
                    triangle.map(|index| Corner::new(&mesh.vertices[index as usize], scale));
                target.triangle(corners);
            }
        }
        &self.pixels
    }
}

struct Clip {
    columns: Range<usize>,
    rows: Range<usize>,
}

impl Clip {
    fn new(rect: Rect, width: u32, height: u32) -> Self {
        let clamp = |value: f32, max: u32| value.round().clamp(0.0, max as f32) as usize;
        Self {
            columns: clamp(rect.min.x, width)..clamp(rect.max.x, width),
            rows: clamp(rect.min.y, height)..clamp(rect.max.y, height),
        }
    }
}

/// Texture coordinates, then red, green, blue and alpha.
type Values = [f32; 6];

#[derive(Clone, Copy)]
struct Corner {
    x: f32,
    y: f32,
    values: Values,
}

impl Corner {
    fn new(vertex: &Vertex, scale: f32) -> Self {
        let [r, g, b, a] = vertex.color.to_array().map(f32::from);
        Self {
            x: vertex.pos.x * scale,
            y: vertex.pos.y * scale,
            values: [vertex.uv.x, vertex.uv.y, r, g, b, a],
        }
    }
}

struct Target<'a> {
    pixels: &'a mut [Color],
    width: usize,
    clip: Clip,
    texture: &'a ColorImage,
}

impl Target<'_> {
    /// Fills the pixels whose centers are inside. Neighbors compute the same
    /// border from the same two corners, so no pixel is filled twice.
    fn triangle(&mut self, mut corners: [Corner; 3]) {
        corners.sort_by(|a, b| {
            (a.y, a.x)
                .partial_cmp(&(b.y, b.x))
                .unwrap_or(a.y.total_cmp(&b.y))
        });
        let [a, b, c] = corners;
        let area = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
        if area == 0.0 || !area.is_finite() {
            return;
        }
        // How much the values change per pixel to the right and downwards.
        let mut right = [0.0; 6];
        let mut down = [0.0; 6];
        for i in 0..6 {
            let (ab, ac) = (b.values[i] - a.values[i], c.values[i] - a.values[i]);
            right[i] = (ab * (c.y - a.y) - ac * (b.y - a.y)) / area;
            down[i] = (ac * (b.x - a.x) - ab * (c.x - a.x)) / area;
        }

        for y in centers(a.y, c.y, &self.clip.rows) {
            let center = y as f32 + 0.5;
            let long = crossing(&a, &c, center);
            let short = if center < b.y {
                crossing(&a, &b, center)
            } else {
                crossing(&b, &c, center)
            };
            let columns = centers(long.min(short), long.max(short), &self.clip.columns);
            if columns.is_empty() {
                continue;
            }
            let mut values = a.values;
            for i in 0..6 {
                values[i] +=
                    right[i] * (columns.start as f32 + 0.5 - a.x) + down[i] * (center - a.y);
            }
            let row = y * self.width;
            let pixels = &mut self.pixels[row + columns.start..row + columns.end];
            fill(pixels, self.texture, values, &right);
        }
    }
}

/// The pixels in `within` whose centers are between two positions.
fn centers(start: f32, end: f32, within: &Range<usize>) -> Range<usize> {
    // Negative numbers become 0.
    let first = |position: f32| (position - 0.5).ceil() as usize;
    let start = first(start).max(within.start);
    start..first(end).min(within.end).max(start)
}

fn crossing(top: &Corner, bottom: &Corner, y: f32) -> f32 {
    top.x + (bottom.x - top.x) * ((y - top.y) / (bottom.y - top.y))
}

fn fill(pixels: &mut [Color], texture: &ColorImage, mut values: Values, step: &Values) {
    let [width, height] = texture.resolution();
    let sample = |values: &Values| {
        let column = (values[0] * width as f32) as usize;
        let row = (values[1] * height as f32) as usize;
        texture.pixels()[row.min(height - 1) * width + column.min(width - 1)].to_array()
    };
    let color = |values: &Values, texel: Color| {
        std::array::from_fn(|i| {
            let value = (values[i + 2] + 0.5).clamp(0.0, 255.0) as u32;
            multiply(value, u32::from(texel[i])) as u8
        })
    };
    // Most of an interface is plain.
    if step.iter().all(|&step| step == 0.0) {
        let color = color(&values, sample(&values));
        match color[3] {
            255 => pixels.fill(color),
            _ if color == [0; 4] => {}
            _ => pixels.iter_mut().for_each(|pixel| blend(pixel, color)),
        }
        return;
    }
    for pixel in pixels {
        let texel = sample(&values);
        if texel != [0; 4] {
            blend(pixel, color(&values, texel));
        }
        for i in 0..6 {
            values[i] += step[i];
        }
    }
}

/// Colors are premultiplied, and what is already there is opaque.
fn blend(pixel: &mut Color, color: Color) {
    let rest = 255 - u32::from(color[3]);
    for i in 0..3 {
        let sum = u32::from(color[i]) + multiply(u32::from(pixel[i]), rest);
        pixel[i] = sum.min(255) as u8;
    }
}

/// Multiplies fractions of 255.
fn multiply(a: u32, b: u32) -> u32 {
    let product = a * b + 128;
    (product + (product >> 8)) >> 8
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::Mesh;
    use egui::{pos2, Color32};

    fn painter() -> Painter {
        let mut painter = Painter::default();
        let white = ColorImage::filled([1, 1], Color32::WHITE);
        painter.textures.insert(TextureId::default(), white);
        painter
    }

    fn clipped(mesh: Mesh, clip: Rect) -> ClippedPrimitive {
        ClippedPrimitive {
            clip_rect: clip,
            primitive: Primitive::Mesh(mesh),
        }
    }

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
    }

    #[test]
    fn fills_rectangles_exactly_once() {
        let mut mesh = Mesh::default();
        let half = Color32::from_rgba_premultiplied(100, 0, 0, 128);
        mesh.add_colored_rect(rect(1.0, 1.0, 9.0, 7.0), half);
        let everything = rect(0.0, 0.0, 10.0, 8.0);
        let mut painter = painter();
        let pixels = painter.paint(&[clipped(mesh, everything)], 1.0, 10, 8);
        for (i, pixel) in pixels.iter().enumerate() {
            let inside = (1..9).contains(&(i % 10)) && (1..7).contains(&(i / 10));
            assert_eq!(*pixel, [if inside { 100 } else { 0 }, 0, 0, 255], "{i}");
        }
    }

    #[test]
    fn respects_clipping_and_scale() {
        let mut mesh = Mesh::default();
        mesh.add_colored_rect(rect(-50.0, -50.0, 50.0, 50.0), Color32::GREEN);
        let mut painter = painter();
        let pixels = painter.paint(&[clipped(mesh, rect(1.0, 1.0, 2.0, 3.0))], 2.0, 8, 8);
        let green = pixels.iter().filter(|p| **p == [0, 255, 0, 255]).count();
        assert_eq!(green, 2 * 4);
        assert_eq!(pixels[2 * 8 + 2], [0, 255, 0, 255]);
    }

    #[test]
    fn interpolates_colors() {
        let mut mesh = Mesh::default();
        for (x, y, color) in [
            (0.0, 0.0, Color32::BLACK),
            (100.0, 0.0, Color32::WHITE),
            (0.0, 100.0, Color32::BLACK),
        ] {
            mesh.colored_vertex(pos2(x, y), color);
        }
        mesh.add_triangle(0, 1, 2);
        let mut painter = painter();
        let pixels = painter.paint(
            &[clipped(mesh, rect(0.0, 0.0, 100.0, 100.0))],
            1.0,
            100,
            100,
        );
        assert!((127..=130).contains(&pixels[50][0]), "{:?}", pixels[50]);
    }
}
