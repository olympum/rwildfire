mod support;
use std::{
    fs,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

#[test]
fn flame_becomes_new_png_without_clobbering() {
    let dir = std::env::temp_dir().join(format!(
        "rwildfire-cpu-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("original.flame");
    let output = dir.join("preview.png");
    fs::write(&input, support::flame(false)).unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_rwildfire-cpu"))
            .arg(&input)
            .arg(&output)
            .arg("1")
            .output()
            .unwrap()
    };
    assert!(run().status.success());
    let png = fs::read(&output).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(&png))
        .read_info()
        .unwrap();
    assert_eq!((reader.info().width, reader.info().height), (80, 60));
    let mut rgb = vec![0; reader.output_buffer_size()];
    reader.next_frame(&mut rgb).unwrap();
    assert!(rgb.iter().any(|&v| v > 24));
    assert!(!run().status.success());
    assert_eq!(fs::read(&output).unwrap(), png);
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn solid_corpus_png_is_opt_in_and_rejects_active_dof() {
    let dir = std::env::temp_dir().join(format!("rwildfire-solid-cli-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/solid-waves22.flame");
    let output = dir.join("solid.png");
    let run = |input: &std::path::Path, out: &std::path::Path, solid: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rwildfire-cpu"));
        if solid {
            cmd.arg("--solid-corpus");
        }
        cmd.arg(input).arg(out).output().unwrap()
    };
    assert!(!run(&fixture, &output, false).status.success());
    assert!(!output.exists());
    let result = run(&fixture, &output, true);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let image = fs::read(&output).unwrap();
    let reader = png::Decoder::new(std::io::Cursor::new(&image))
        .read_info()
        .unwrap();
    assert_eq!(
        (
            reader.info().width,
            reader.info().height,
            reader.info().color_type
        ),
        (160, 120, png::ColorType::Rgb)
    );
    assert!(!run(&fixture, &output, true).status.success());
    assert_eq!(fs::read(&output).unwrap(), image);
    let active = dir.join("active-dof.flame");
    let xml = fs::read_to_string(&fixture).unwrap();
    assert!(!xml.contains(" cam_dof="));
    fs::write(
        &active,
        xml.replacen("<flame ", r#"<flame cam_dof="0.1" "#, 1),
    )
    .unwrap();
    let rejected = dir.join("rejected.png");
    let result = run(&active, &rejected, true);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("active camera depth of field"));
    assert!(!rejected.exists());
    fs::remove_dir_all(&dir).unwrap();
}
