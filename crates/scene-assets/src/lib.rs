//! Static scene import shared by the editor and renderer.

mod package;
mod weapon;

use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3};
use gltf::{
    Semantic,
    accessor::{Accessor, DataType, Dimensions},
    mesh::Mode,
};
use std::{io::Cursor, path::Path};

pub use gltf::texture::WrappingMode;
pub use package::import_model;
pub use weapon::{WeaponPose, WeaponVertex, weapon_geometry};

const MAX_DIMENSION: u32 = 4_096;
const MAX_IMAGE_BYTES: usize = 128 * 1024 * 1024;
const MAX_VERTICES: usize = 1_000_000;
const MAX_NODES: usize = 8_192;
const MAX_DEPTH: usize = 128;

#[derive(Debug)]
pub struct ImportedScene {
    pub primitives: Vec<Primitive>,
    pub textures: Vec<Texture>,
}

#[derive(Debug)]
pub struct Primitive {
    /// A triangle list with scene transforms already applied.
    pub vertices: Vec<Vertex>,
    pub texture: Option<usize>,
    pub wrap: [WrappingMode; 2],
}

#[derive(Debug, Clone, Copy)]
pub struct Vertex {
    pub position: [f32; 3],
    /// Linear vertex color multiplied by the material's base color factor.
    pub color: [f32; 4],
    pub uv: [f32; 2],
}

#[derive(Debug)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    /// Row-major RGBA8 with sRGB color channels and linear alpha.
    pub rgba8: Vec<u8>,
}

impl ImportedScene {
    /// Sample the base color once at each vertex. The GPU path can interpolate
    /// the original UVs and sample the full texture instead.
    pub fn colored_vertices(&self) -> impl Iterator<Item = Vertex> + '_ {
        self.primitives.iter().flat_map(|primitive| {
            primitive.vertices.iter().map(|vertex| {
                let mut vertex = *vertex;
                if let Some(texture) = primitive.texture {
                    let sample = self.textures[texture].sample_nearest(vertex.uv, primitive.wrap);
                    for (channel, factor) in vertex.color.iter_mut().zip(sample) {
                        *channel *= factor;
                    }
                }
                vertex
            })
        })
    }
}

impl Texture {
    fn sample_nearest(&self, uv: [f32; 2], wrap: [WrappingMode; 2]) -> [f32; 4] {
        fn coordinate(value: f32, size: u32, mode: WrappingMode) -> usize {
            let fraction = match mode {
                WrappingMode::ClampToEdge => value.clamp(0.0, 1.0),
                WrappingMode::Repeat => value.rem_euclid(1.0),
                WrappingMode::MirroredRepeat => 1.0 - (value.rem_euclid(2.0) - 1.0).abs(),
            };
            ((fraction * size as f32) as usize).min(size as usize - 1)
        }

        let x = coordinate(uv[0], self.width, wrap[0]);
        let y = coordinate(uv[1], self.height, wrap[1]);
        let i = 4 * (y * self.width as usize + x);
        std::array::from_fn(|channel| {
            let value = f32::from(self.rgba8[i + channel]) / 255.0;
            if channel == 3 {
                value
            } else if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        })
    }
}

pub fn load_model(path: impl AsRef<Path>) -> Result<ImportedScene> {
    let path = path.as_ref();
    package::load(path)
        .with_context(|| format!("could not load scene {}", path.display()))
        .map(|(scene, _)| scene)
}

/// Decode a standard PNG or JPEG for use as a standalone sRGB color texture.
pub fn load_texture(path: impl AsRef<Path>) -> Result<Texture> {
    let path = path.as_ref();
    load_texture_bytes(&package::read_file(path, MAX_IMAGE_BYTES)?)
        .with_context(|| format!("could not load texture {}", path.display()))
}

fn load_texture_bytes(bytes: &[u8]) -> Result<Texture> {
    let format = image::guess_format(bytes)?;
    ensure!(
        matches!(format, image::ImageFormat::Jpeg | image::ImageFormat::Png),
        "textures must use PNG or JPEG"
    );
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_IMAGE_BYTES as u64);
    reader.limits(limits);
    let rgba = reader.decode()?.into_rgba8();
    Ok(Texture {
        width: rgba.width(),
        height: rgba.height(),
        rgba8: rgba.into_raw(),
    })
}

fn decode_scene(
    document: &gltf::Document,
    buffers: &[Vec<u8>],
    textures: Vec<Texture>,
) -> Result<ImportedScene> {
    for view in document.views() {
        checked_range(
            view.offset(),
            view.length(),
            buffers[view.buffer().index()].len(),
        )?;
    }
    let scene = document
        .default_scene()
        .or_else(|| document.scenes().next())
        .context("document has no scene")?;
    let mut primitives = Vec::new();
    let mut vertices_left = MAX_VERTICES;
    let mut nodes_seen = 0;
    let mut stack: Vec<_> = scene
        .nodes()
        .map(|node| (node, Mat4::IDENTITY, 0))
        .collect();
    stack.reverse();
    while let Some((node, parent_transform, depth)) = stack.pop() {
        nodes_seen += 1;
        ensure!(
            depth < MAX_DEPTH && nodes_seen <= MAX_NODES,
            "scene exceeds the node or depth limit"
        );
        let transform = parent_transform * Mat4::from_cols_array_2d(&node.transform().matrix());
        ensure!(transform.is_finite(), "node has an invalid transform");
        if let Some(mesh) = node.mesh() {
            for primitive in mesh.primitives() {
                let geometry = decode_primitive(primitive, buffers, transform, vertices_left)?;
                vertices_left -= geometry.vertices.len();
                primitives.push(geometry);
            }
        }
        let children: Vec<_> = node.children().collect();
        stack.extend(
            children
                .into_iter()
                .rev()
                .map(|child| (child, transform, depth + 1)),
        );
    }
    ensure!(!primitives.is_empty(), "scene contains no triangles");
    Ok(ImportedScene {
        primitives,
        textures,
    })
}

fn decode_primitive(
    primitive: gltf::Primitive<'_>,
    buffers: &[Vec<u8>],
    transform: Mat4,
    vertices_left: usize,
) -> Result<Primitive> {
    let mode = primitive.mode();
    ensure!(
        matches!(
            mode,
            Mode::Triangles | Mode::TriangleStrip | Mode::TriangleFan
        ),
        "unsupported mesh mode {mode:?}"
    );
    let position = primitive
        .get(&Semantic::Positions)
        .context("mesh is missing positions")?;
    ensure!(
        position.data_type() == DataType::F32 && position.dimensions() == Dimensions::Vec3,
        "invalid position accessor"
    );
    validate_accessor(&position)?;
    let position_count = position.count();

    let material = primitive.material().pbr_metallic_roughness();
    let texture_info = material.base_color_texture();
    let color_accessor = primitive.get(&Semantic::Colors(0));
    if let Some(accessor) = &color_accessor {
        ensure!(
            accessor.count() == position_count
                && matches!(accessor.dimensions(), Dimensions::Vec3 | Dimensions::Vec4)
                && matches!(
                    accessor.data_type(),
                    DataType::U8 | DataType::U16 | DataType::F32
                ),
            "invalid color accessor"
        );
        validate_accessor(accessor)?;
    }
    let mut wrap = [WrappingMode::Repeat; 2];
    let texture = if let Some(info) = &texture_info {
        let accessor = primitive
            .get(&Semantic::TexCoords(info.tex_coord()))
            .context("textured mesh is missing its UV coordinates")?;
        ensure!(
            accessor.count() == position_count
                && accessor.dimensions() == Dimensions::Vec2
                && matches!(
                    accessor.data_type(),
                    DataType::U8 | DataType::U16 | DataType::F32
                ),
            "invalid UV accessor"
        );
        validate_accessor(&accessor)?;
        let handle = info.texture();
        let sampler = handle.sampler();
        wrap = [sampler.wrap_s(), sampler.wrap_t()];
        Some(handle.source().index())
    } else {
        None
    };
    let indices = primitive.indices();
    if let Some(accessor) = &indices {
        ensure!(
            accessor.dimensions() == Dimensions::Scalar
                && matches!(
                    accessor.data_type(),
                    DataType::U8 | DataType::U16 | DataType::U32
                ),
            "invalid index accessor"
        );
        validate_accessor(accessor)?;
    }

    let index_count = indices.as_ref().map_or(position_count, Accessor::count);
    let triangle_count = match mode {
        Mode::Triangles => {
            ensure!(
                index_count.is_multiple_of(3),
                "triangle list has an incomplete triangle"
            );
            index_count / 3
        }
        Mode::TriangleStrip | Mode::TriangleFan => index_count.saturating_sub(2),
        _ => unreachable!(),
    };
    ensure!(
        triangle_count > 0 && triangle_count * 3 <= vertices_left,
        "primitive has no triangles or exceeds the vertex limit"
    );
    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).map(Vec::as_slice));
    let positions: Vec<_> = reader
        .read_positions()
        .context("could not read positions")?
        .collect();
    let colors: Option<Vec<_>> = match color_accessor {
        Some(_) => Some(
            reader
                .read_colors(0)
                .context("could not read colors")?
                .into_rgba_f32()
                .collect(),
        ),
        None => None,
    };
    let uv: Option<Vec<_>> = match texture_info {
        Some(info) => Some(
            reader
                .read_tex_coords(info.tex_coord())
                .context("could not read UVs")?
                .into_f32()
                .collect(),
        ),
        None => None,
    };
    let indices: Vec<_> = match indices {
        Some(_) => reader
            .read_indices()
            .context("could not read indices")?
            .into_u32()
            .collect(),
        None => (0..position_count as u32).collect(),
    };

    let base_color = material.base_color_factor();
    let mut vertices = Vec::with_capacity(triangle_count * 3);
    for triangle in 0..triangle_count {
        let indices = match mode {
            Mode::Triangles => [
                indices[triangle * 3],
                indices[triangle * 3 + 1],
                indices[triangle * 3 + 2],
            ],
            Mode::TriangleStrip if triangle % 2 == 1 => [
                indices[triangle + 1],
                indices[triangle],
                indices[triangle + 2],
            ],
            Mode::TriangleStrip => [
                indices[triangle],
                indices[triangle + 1],
                indices[triangle + 2],
            ],
            Mode::TriangleFan => [indices[0], indices[triangle + 1], indices[triangle + 2]],
            _ => unreachable!(),
        };
        for index in indices {
            let i = index as usize;
            let position = *positions
                .get(i)
                .context("mesh index is outside the vertex array")?;
            let position = transform.transform_point3(Vec3::from(position)).to_array();
            let vertex_color = colors.as_ref().map_or([1.0; 4], |colors| colors[i]);
            let color = std::array::from_fn(|channel| vertex_color[channel] * base_color[channel]);
            let uv = uv.as_ref().map_or([0.0; 2], |uv| uv[i]);
            ensure!(
                position
                    .iter()
                    .chain(&color)
                    .chain(&uv)
                    .all(|value| value.is_finite()),
                "mesh has a non-finite vertex"
            );
            vertices.push(Vertex {
                position,
                color,
                uv,
            });
        }
    }
    Ok(Primitive {
        vertices,
        texture,
        wrap,
    })
}

fn validate_accessor(accessor: &Accessor<'_>) -> Result<()> {
    let count = accessor.count();
    ensure!(
        (1..=MAX_VERTICES).contains(&count),
        "accessor exceeds the vertex limit"
    );
    let size = accessor.size();
    if let Some(view) = accessor.view() {
        validate_elements(&view, accessor.offset(), count, size)?;
    }
    if let Some(sparse) = accessor.sparse() {
        let sparse_count = sparse.count();
        ensure!(
            (1..=count).contains(&sparse_count),
            "invalid sparse accessor count"
        );
        let indices = sparse.indices();
        validate_elements(
            &indices.view(),
            indices.offset(),
            sparse_count,
            indices.index_type().size(),
        )?;
        let values = sparse.values();
        validate_elements(&values.view(), values.offset(), sparse_count, size)?;
    }
    Ok(())
}

fn validate_elements(
    view: &gltf::buffer::View<'_>,
    offset: usize,
    count: usize,
    size: usize,
) -> Result<()> {
    let stride = view.stride().unwrap_or(size);
    ensure!(stride >= size, "buffer stride is smaller than one element");
    let length = stride
        .checked_mul(count - 1)
        .and_then(|bytes| bytes.checked_add(size))
        .context("accessor extends beyond buffer bounds")?;
    checked_range(offset, length, view.length())?;
    Ok(())
}

fn checked_range(offset: usize, length: usize, available: usize) -> Result<std::ops::Range<usize>> {
    let end = offset
        .checked_add(length)
        .context("buffer range overflows")?;
    ensure!(end <= available, "buffer range exceeds its data");
    Ok(offset..end)
}
