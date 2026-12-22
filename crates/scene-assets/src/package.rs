use crate::{ImportedScene, MAX_IMAGE_BYTES, checked_range, decode_scene, load_texture_bytes};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    ffi::OsStr,
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

const MAX_PACKAGE_BYTES: usize = 128 * 1024 * 1024;
const MAX_RESOURCE_COUNT: usize = 256;

pub(super) struct Package {
    source: PathBuf,
    original: Vec<u8>,
    external: BTreeMap<PathBuf, Vec<u8>>,
}

impl Package {
    fn bytes<'a>(&'a mut self, uri: &str, remaining: &mut usize) -> Result<Cow<'a, [u8]>> {
        if let Some(data) = uri.strip_prefix("data:") {
            let (_, encoded) = data
                .split_once(";base64,")
                .context("data URI must use base64")?;
            ensure!(
                encoded.len() <= MAX_PACKAGE_BYTES,
                "embedded resource is too large"
            );
            return Ok(Cow::Owned(
                STANDARD
                    .decode(encoded)
                    .context("invalid base64 resource")?,
            ));
        }
        let relative = relative_uri(uri)?;
        if !self.external.contains_key(&relative) {
            ensure!(
                self.external.len() < MAX_RESOURCE_COUNT,
                "too many external files"
            );
            let root = self
                .source
                .parent()
                .context("scene has no parent directory")?;
            let resolved = root
                .join(&relative)
                .canonicalize()
                .with_context(|| format!("missing scene resource {uri}"))?;
            ensure!(
                resolved.starts_with(root),
                "scene resource escapes its directory"
            );
            let bytes = read_file(&resolved, *remaining)?;
            *remaining -= bytes.len();
            self.external.insert(relative.clone(), bytes);
        }
        Ok(Cow::Borrowed(&self.external[&relative]))
    }
}

pub(super) fn load(path: &Path) -> Result<(ImportedScene, Package)> {
    let source = path
        .canonicalize()
        .with_context(|| format!("can't open {}", path.display()))?;
    let original = read_file(&source, MAX_PACKAGE_BYTES)?;
    let mut remaining = MAX_PACKAGE_BYTES - original.len();
    let gltf::Gltf { document, mut blob } = gltf::Gltf::from_slice(&original)?;
    ensure!(
        document.buffers().count() <= MAX_RESOURCE_COUNT,
        "too many scene buffers"
    );
    ensure!(
        document.images().count() <= MAX_RESOURCE_COUNT,
        "too many scene images"
    );

    let mut package = Package {
        source,
        original,
        external: BTreeMap::new(),
    };
    let mut buffer_bytes_left = MAX_PACKAGE_BYTES;
    let mut buffers = Vec::new();
    for buffer in document.buffers() {
        ensure!(
            buffer.length() <= buffer_bytes_left,
            "scene buffers exceed the size limit"
        );
        let bytes = match buffer.source() {
            gltf::buffer::Source::Uri(uri) => package.bytes(uri, &mut remaining)?,
            gltf::buffer::Source::Bin => {
                Cow::Owned(blob.take().context("missing GLB data section")?)
            }
        };
        let declared = bytes
            .get(..buffer.length())
            .context("scene buffer is shorter than declared")?;
        buffers.push(declared.to_vec());
        buffer_bytes_left -= buffer.length();
    }

    let mut textures = Vec::new();
    let mut image_bytes_left = MAX_IMAGE_BYTES;
    for image in document.images() {
        let bytes = match image.source() {
            gltf::image::Source::Uri { uri, .. } => package.bytes(uri, &mut remaining)?,
            gltf::image::Source::View { view, .. } => {
                let buffer = &buffers[view.buffer().index()];
                Cow::Borrowed(&buffer[checked_range(view.offset(), view.length(), buffer.len())?])
            }
        };
        let texture = load_texture_bytes(&bytes)
            .with_context(|| format!("could not decode scene image {}", image.index()))?;
        ensure!(
            texture.rgba8.len() <= image_bytes_left,
            "decoded textures exceed the size limit"
        );
        image_bytes_left -= texture.rgba8.len();
        textures.push(texture);
    }
    let scene = decode_scene(&document, &buffers, textures)?;
    Ok((scene, package))
}

/// Validate a glTF/GLB and all its resources, then copy the files into a new
/// project asset directory without overwriting an earlier import.
pub fn import_model(
    source: impl AsRef<Path>,
    destination_parent: impl AsRef<Path>,
) -> Result<PathBuf> {
    let source = source.as_ref();
    let (_, package) =
        load(source).with_context(|| format!("could not import {}", source.display()))?;
    let destination_parent = destination_parent.as_ref();
    fs::create_dir_all(destination_parent)?;
    let filename = source
        .file_name()
        .and_then(OsStr::to_str)
        .context("scene filename must be UTF-8")?;
    validate_segment(filename)?;
    let stem = source
        .file_stem()
        .and_then(OsStr::to_str)
        .context("scene has no file stem")?;
    let stem: String = stem
        .chars()
        .take(48)
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' {
                character
            } else {
                '_'
            }
        })
        .collect();
    let destination = create_import_directory(destination_parent, &format!("model-{stem}"))?;
    match write_package(package, &destination, filename) {
        Ok(path) => Ok(path),
        Err(error) => {
            let _ = fs::remove_dir_all(&destination);
            Err(error)
                .with_context(|| format!("could not write scene to {}", destination.display()))
        }
    }
}

fn create_import_directory(parent: &Path, name: &str) -> Result<PathBuf> {
    for attempt in 0..1_000 {
        let directory = if attempt == 0 {
            parent.join(name)
        } else {
            parent.join(format!("{name}-{attempt}"))
        };
        match fs::create_dir(&directory) {
            Ok(()) => return Ok(directory),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    anyhow::bail!("too many existing imports named {name}");
}

fn write_package(package: Package, destination: &Path, filename: &str) -> Result<PathBuf> {
    let path = destination.join(filename);
    File::create_new(&path)?.write_all(&package.original)?;
    for (relative, bytes) in package.external {
        let file = destination.join(relative);
        fs::create_dir_all(file.parent().context("resource has no parent directory")?)?;
        File::create_new(file)?.write_all(&bytes)?;
    }
    Ok(path)
}

fn relative_uri(uri: &str) -> Result<PathBuf> {
    let decoded = urlencoding::decode(uri).context("scene resource URI is not valid UTF-8")?;
    let mut path = PathBuf::new();
    for segment in decoded.split('/') {
        if segment != "." {
            validate_segment(segment)?;
            path.push(segment);
        }
    }
    ensure!(!path.as_os_str().is_empty(), "empty scene resource URI");
    Ok(path)
}

// Allow only filenames that have the same path meaning on Linux and Windows.
fn validate_segment(segment: &str) -> Result<()> {
    ensure!(
        !segment.is_empty()
            && segment != ".."
            && !segment.ends_with(['.', ' '])
            && !segment
                .chars()
                .any(|c| c.is_control() || r#"\:*?"<>|#"#.contains(c)),
        "invalid or non-relative scene resource path"
    );
    let device = segment
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    ensure!(
        !matches!(
            device.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) && !["COM", "LPT"].iter().any(|prefix| {
            let suffix = device.strip_prefix(prefix);
            suffix.is_some_and(|suffix| {
                matches!(
                    suffix,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        }),
        "invalid Windows device name in scene resource path"
    );
    Ok(())
}

pub(super) fn read_file(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let metadata = fs::metadata(path).with_context(|| format!("cannot read {}", path.display()))?;
    ensure!(
        metadata.is_file() && metadata.len() <= limit as u64,
        "invalid or oversized scene file {}",
        path.display()
    );
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= limit,
        "scene resource exceeds its size limit"
    );
    Ok(bytes)
}
