#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemDependency {
    pub name: &'static str,
    pub capability: &'static str,
    pub installed: bool,
    pub install_command: &'static str,
}

fn executable_available(command: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .any(|directory| directory.join(command).is_file())
}

pub fn dependency_rows() -> Vec<SystemDependency> {
    vec![
        SystemDependency {
            name: "FFmpeg",
            capability: "video/audio metadata, thumbnails and frame decoding",
            installed: executable_available("ffmpeg") && executable_available("ffprobe"),
            install_command: "sudo apt install ffmpeg",
        },
        SystemDependency {
            name: "Poppler",
            capability: "PDF page rendering and multi-page quick preview",
            installed: executable_available("pdftoppm"),
            install_command: "sudo apt install poppler-utils",
        },
        SystemDependency {
            name: "LibreOffice",
            capability: "DOC/DOCX/XLS/XLSX/PPT/PPTX layout previews (Writer, Calc, Impress)",
            installed: executable_available("soffice"),
            install_command: "sudo apt install libreoffice",
        },
        SystemDependency {
            name: "ImageMagick",
            capability: "SVG/PSD/design/RAW conversion and text/Office fallback thumbnails",
            installed: (executable_available("magick") || executable_available("convert"))
                && executable_available("identify"),
            install_command: "sudo apt install imagemagick",
        },
        SystemDependency {
            name: "catdoc",
            capability: "legacy DOC text preview fallback",
            installed: executable_available("catdoc"),
            install_command: "sudo apt install catdoc",
        },
        SystemDependency {
            name: "xls2csv",
            capability: "legacy XLS text preview fallback",
            installed: executable_available("xls2csv"),
            install_command: "sudo apt install catdoc",
        },
        SystemDependency {
            name: "catppt",
            capability: "legacy PPT text preview fallback",
            installed: executable_available("catppt"),
            install_command: "sudo apt install catdoc",
        },
        SystemDependency {
            name: "Chromium/Chrome",
            capability: "webpage screenshot capture for HTML URL bookmarks (scripts disabled)",
            installed: executable_available("google-chrome")
                || executable_available("chromium")
                || executable_available("chromium-browser"),
            install_command: "sudo apt install chromium",
        },
        SystemDependency {
            name: "Node.js",
            capability: "Eagle-style plugin thumbnail hooks",
            installed: executable_available("node"),
            install_command: "sudo apt install nodejs",
        },
        SystemDependency {
            name: "bubblewrap",
            capability: "sandboxed plugin thumbnail execution",
            installed: executable_available("bwrap"),
            install_command: "sudo apt install bubblewrap",
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dependency_rows_are_actionable() {
        let rows = dependency_rows();
        assert!(rows.len() >= 9);
        assert!(rows.iter().all(|row| {
            !row.capability.is_empty() && row.install_command.starts_with("sudo apt install ")
        }));
        for name in [
            "FFmpeg",
            "Poppler",
            "LibreOffice",
            "ImageMagick",
            "catdoc",
            "xls2csv",
            "catppt",
            "Chromium/Chrome",
        ] {
            assert!(rows.iter().any(|row| row.name == name), "missing {name}");
        }
    }
}
