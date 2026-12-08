use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Parses Valve KeyValues `libraryfolders.vdf` text and extracts all unique Steam library root paths.
pub fn parse_steam_library_folders_vdf(vdf_content: &str) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut seen = HashSet::new();

    for line in vdf_content.lines() {
        let trimmed = line.trim();
        let tokens = extract_vdf_quoted_strings(trimmed);
        if tokens.len() >= 2 && tokens[0].eq_ignore_ascii_case("path") {
            let unescaped = tokens[1].replace("\\\\", "\\");
            if !unescaped.trim().is_empty() {
                let norm = unescaped.trim().to_string();
                let key = norm.to_ascii_lowercase();
                if seen.insert(key) {
                    roots.push(PathBuf::from(norm));
                }
            }
        }
    }

    roots
}

fn extract_vdf_quoted_strings(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_quote = false;
    let mut current = String::new();
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '"' {
            if in_quote {
                out.push(std::mem::take(&mut current));
                in_quote = false;
            } else {
                in_quote = true;
            }
        } else if in_quote {
            if c == '\\' {
                if let Some(&next_c) = chars.peek() {
                    if next_c == '\\' || next_c == '"' {
                        current.push(c);
                        current.push(chars.next().unwrap());
                        continue;
                    }
                }
            }
            current.push(c);
        }
    }

    out
}

/// Auto-detects Path of Exile 2's `Client.txt` across standalone GGG installs and Steam
/// `libraryfolders.vdf` libraries across all Windows drives (`C:`..`Z:`).
pub fn detect_client_txt_path() -> Option<String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut seen_lower: HashSet<String> = HashSet::new();

    let mut push_unique = |path: PathBuf| {
        let key = path.to_string_lossy().to_ascii_lowercase();
        if seen_lower.insert(key) {
            candidates.push(path);
        }
    };

    // 1. Discover Steam libraries from `libraryfolders.vdf` on every available drive
    let steam_vdf_relatives = [
        r"Program Files (x86)\Steam\steamapps\libraryfolders.vdf",
        r"Program Files (x86)\Steam\config\libraryfolders.vdf",
        r"Program Files\Steam\steamapps\libraryfolders.vdf",
        r"Steam\steamapps\libraryfolders.vdf",
        r"Games\Steam\steamapps\libraryfolders.vdf",
    ];

    for drive in 'C'..='Z' {
        let root = format!("{drive}:\\");
        if !Path::new(&root).exists() {
            continue;
        }
        for rel in &steam_vdf_relatives {
            let vdf_path = PathBuf::from(&root).join(rel);
            if vdf_path.is_file() {
                if let Ok(content) = std::fs::read_to_string(&vdf_path) {
                    for lib_root in parse_steam_library_folders_vdf(&content) {
                        push_unique(
                            lib_root
                                .join("steamapps")
                                .join("common")
                                .join("Path of Exile 2")
                                .join("logs")
                                .join("Client.txt"),
                        );
                    }
                }
            }
        }
    }

    // 2. Scan standard Steam & Standalone GGG installation paths across all drives
    let standard_relatives = [
        r"Program Files (x86)\Steam\steamapps\common\Path of Exile 2\logs\Client.txt",
        r"Program Files\Steam\steamapps\common\Path of Exile 2\logs\Client.txt",
        r"SteamLibrary\steamapps\common\Path of Exile 2\logs\Client.txt",
        r"Steam\steamapps\common\Path of Exile 2\logs\Client.txt",
        r"Games\SteamLibrary\steamapps\common\Path of Exile 2\logs\Client.txt",
        r"Program Files (x86)\Grinding Gear Games\Path of Exile 2\logs\Client.txt",
        r"Program Files\Grinding Gear Games\Path of Exile 2\logs\Client.txt",
        r"Grinding Gear Games\Path of Exile 2\logs\Client.txt",
        r"Games\Grinding Gear Games\Path of Exile 2\logs\Client.txt",
        r"Games\Path of Exile 2\logs\Client.txt",
        r"Path of Exile 2\logs\Client.txt",
    ];

    for drive in 'C'..='Z' {
        let root = format!("{drive}:\\");
        if !Path::new(&root).exists() {
            continue;
        }
        for rel in &standard_relatives {
            push_unique(PathBuf::from(&root).join(rel));
        }
    }

    for candidate in candidates {
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multi_drive_steam_libraryfolders_vdf() {
        let sample = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
		"apps"
		{
			"2694490"		"104857600"
		}
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
		"label"		"Games SSD"
	}
	"2"
	{
		"path"		"E:\\Games\\Steam"
	}
}
"#;
        let paths = parse_steam_library_folders_vdf(sample);
        assert_eq!(paths.len(), 3);
        assert_eq!(paths[0], PathBuf::from(r"C:\Program Files (x86)\Steam"));
        assert_eq!(paths[1], PathBuf::from(r"D:\SteamLibrary"));
        assert_eq!(paths[2], PathBuf::from(r"E:\Games\Steam"));
    }
}
