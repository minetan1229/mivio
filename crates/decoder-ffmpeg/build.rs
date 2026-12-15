use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=c/mivio_ffmpeg.c");
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");

    let mut build = cc::Build::new();
    build.file("c/mivio_ffmpeg.c");

    if let Ok(ffmpeg_dir) = env::var("FFMPEG_DIR") {
        let base = PathBuf::from(ffmpeg_dir);
        let include = base.join("include");
        let lib = base.join("lib");
        build.include(&include);
        build.compile("mivio_ffmpeg_shim");
        println!("cargo:rustc-link-search=native={}", lib.display());
        for lib_name in ["avformat", "avcodec", "avutil", "swscale"] {
            println!("cargo:rustc-link-lib={lib_name}");
        }
    } else {
        let mut include_paths = Vec::new();
        for lib_name in ["libavformat", "libavcodec", "libavutil", "libswscale"] {
            let library = pkg_config::Config::new()
                .cargo_metadata(false)
                .probe(lib_name)
                .unwrap_or_else(|e| panic!("Failed to locate {lib_name} via pkg-config: {e}"));
            include_paths.extend(library.include_paths);
        }
        for inc in include_paths {
            build.include(inc);
        }
        build.compile("mivio_ffmpeg_shim");
        for lib_name in ["libavformat", "libavcodec", "libavutil", "libswscale"] {
            pkg_config::Config::new()
                .probe(lib_name)
                .unwrap_or_else(|e| panic!("Failed to link {lib_name} via pkg-config: {e}"));
        }
    }
}
