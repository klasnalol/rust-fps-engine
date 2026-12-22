use std::{fs, path::Path};

fn fixture() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/art/arena-panel/panel.gltf"
    ))
}

#[test]
fn decodes_scene_positions_indices_uvs_and_texture() {
    let scene = scene_assets::load_model(fixture()).unwrap();
    assert_eq!(scene.primitives.len(), 1);
    let primitive = &scene.primitives[0];
    assert_eq!(primitive.vertices.len(), 6);
    assert_eq!(primitive.texture, Some(0));
    assert_eq!(primitive.vertices[0].position, [-1.35, -0.65, 0.05]);
    assert_eq!(primitive.vertices[0].uv, [0.0, 1.0]);
    let texture = &scene.textures[0];
    assert_eq!((texture.width, texture.height), (64, 32));
    assert_eq!(&texture.rgba8[..4], &[70, 94, 113, 255]);
    let vertex = scene.colored_vertices().next().unwrap();
    assert!(vertex.color[0] < vertex.color[2]);
    assert_eq!(vertex.color[3], 1.0);
}

#[test]
fn copies_scene_with_external_dependencies_to_distinct_project_paths() {
    let temporary = tempfile::tempdir().unwrap();
    let destination = temporary.path().join("assets");
    let path = scene_assets::import_model(fixture(), &destination).unwrap();
    let duplicate = scene_assets::import_model(fixture(), &destination).unwrap();
    assert_ne!(path, duplicate);
    assert!(path.starts_with(destination));
    let model = scene_assets::load_model(&path).unwrap();
    assert_eq!(model.primitives[0].vertices.len(), 6);
    assert_eq!(model.textures[0].width, 64);
    assert!(path.with_file_name("panel.bin").is_file());
    assert!(path.with_file_name("textures").join("hazard.png").is_file());
}

#[test]
fn rejects_external_files_outside_the_model_directory() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::copy(
        fixture().with_file_name("panel.bin"),
        temporary.path().join("outside.bin"),
    )
    .unwrap();
    let path = source.join("panel.gltf");
    let content = fs::read_to_string(fixture()).unwrap();
    fs::write(&path, content.replace("panel.bin", "%2e%2e/outside.bin")).unwrap();
    let output = temporary.path().join("destination");
    let error = scene_assets::import_model(&path, &output).unwrap_err();
    assert!(format!("{error:#}").contains("non-relative scene resource path"));
    assert!(!output.exists());
}

#[cfg(unix)]
#[test]
fn rejects_external_symlinks_outside_the_model_directory() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("source");
    fs::create_dir(&source).unwrap();
    let external = temporary.path().join("outside.bin");
    fs::copy(fixture().with_file_name("panel.bin"), &external).unwrap();
    std::os::unix::fs::symlink(external, source.join("panel.bin")).unwrap();
    let path = source.join("panel.gltf");
    fs::copy(fixture(), &path).unwrap();
    let error = scene_assets::load_model(path).unwrap_err();
    assert!(format!("{error:#}").contains("escapes its directory"));
}
