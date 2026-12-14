use std::env;
use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::null_mut;

const COMPRESS_ALGORITHM_XPRESS_HUFF: u32 = 4;

#[link(name = "cabinet")]
unsafe extern "system" {
    fn CreateCompressor(algorithm: u32, routines: *mut c_void, compressor: *mut *mut c_void)
    -> i32;
    fn Compress(
        compressor: *mut c_void,
        source: *const c_void,
        source_size: usize,
        destination: *mut c_void,
        destination_capacity: usize,
        destination_size: *mut usize,
    ) -> i32;
    fn CloseCompressor(compressor: *mut c_void) -> i32;
}

fn compress_notices(manifest_dir: &Path, out_dir: &Path) -> Result<PathBuf, String> {
    let source = fs::read(manifest_dir.join("resources/NOTICES.txt"))
        .map_err(|error| format!("failed to read notices: {error}"))?;
    let mut compressor = null_mut();
    if unsafe { CreateCompressor(COMPRESS_ALGORITHM_XPRESS_HUFF, null_mut(), &mut compressor) } == 0
    {
        return Err(format!(
            "CreateCompressor failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let mut compressed_size = 0usize;
    unsafe {
        Compress(
            compressor,
            source.as_ptr().cast(),
            source.len(),
            null_mut(),
            0,
            &mut compressed_size,
        );
    }
    if compressed_size == 0 {
        unsafe { CloseCompressor(compressor) };
        return Err("Compress did not return a notices buffer size".to_string());
    }
    let mut compressed = vec![0u8; compressed_size];
    let result = unsafe {
        Compress(
            compressor,
            source.as_ptr().cast(),
            source.len(),
            compressed.as_mut_ptr().cast(),
            compressed.len(),
            &mut compressed_size,
        )
    };
    unsafe { CloseCompressor(compressor) };
    if result == 0 || compressed_size > compressed.len() {
        return Err(format!(
            "Compress failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let original_size =
        u64::try_from(source.len()).map_err(|_| "notices size exceeds u64".to_string())?;
    let mut resource = Vec::with_capacity(8 + compressed_size);
    resource.extend_from_slice(&original_size.to_le_bytes());
    resource.extend_from_slice(&compressed[..compressed_size]);
    let path = out_dir.join("NOTICES.xpress");
    fs::write(&path, resource)
        .map_err(|error| format!("failed to write compressed notices: {error}"))?;
    Ok(path)
}

fn main() {
    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let resource_file = out_dir.join("PartsPrice.res");
    let compressed =
        compress_notices(&manifest_dir, &out_dir).unwrap_or_else(|error| panic!("{error}"));
    let script = fs::read_to_string(manifest_dir.join("resources/PartsPrice.rc"))
        .expect("failed to read PartsPrice.rc");
    let compressed_path = compressed.to_string_lossy().replace('\\', "/");
    let script = script.replace("resources/NOTICES.txt", &compressed_path);
    let resource_script = out_dir.join("PartsPrice.rc");
    fs::write(&resource_script, script).expect("failed to write generated PartsPrice.rc");

    for file in [
        "resources/PartsPrice.rc",
        "resources/PartsPrice.manifest",
        "resources/NOTICES.txt",
    ] {
        println!("cargo:rerun-if-changed={file}");
    }
    println!("cargo:rerun-if-changed=resources/NotoSans-PartsPrice.ttf");
    println!("cargo:rerun-if-changed=resources/licenses/Noto-Sans-OFL.txt");
    println!("cargo:rerun-if-env-changed=RC");

    let resource_compiler = env::var_os("RC").unwrap_or_else(|| "rc.exe".into());
    let output = Command::new(resource_compiler)
        .current_dir(&manifest_dir)
        .arg("/nologo")
        .arg(format!("/fo{}", resource_file.display()))
        .arg(&resource_script)
        .output()
        .unwrap_or_else(|error| panic!("failed to run Windows resource compiler: {error}"));

    if !output.status.success() {
        panic!(
            "Windows resource compiler failed:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    println!("cargo:rustc-link-arg-bins={}", resource_file.display());

    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let version = Command::new(rustc)
        .arg("--version")
        .output()
        .expect("failed to query rustc version");
    assert!(version.status.success(), "rustc --version failed");
    println!(
        "cargo:rustc-env=PARTSPRICE_RUSTC={}",
        String::from_utf8_lossy(&version.stdout).trim()
    );
}
