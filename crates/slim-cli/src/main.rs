//! `slim new <dir>`: creates a new app from the embedded Slim-Skeleton port.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

macro_rules! skeleton {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("../skeleton/", $path)))),*]
    };
}

const FILES: &[(&str, &str)] = skeleton![
    ".claude/skills/slim/SKILL.md",
    ".gitignore",
    "AGENTS.md",
    "Cargo.toml.template",
    "src/app.rs",
    "src/app/dependencies.rs",
    "src/app/middleware.rs",
    "src/app/repositories.rs",
    "src/app/routes.rs",
    "src/app/settings.rs",
    "src/application.rs",
    "src/application/actions.rs",
    "src/application/actions/user.rs",
    "src/application/handlers.rs",
    "src/application/middleware.rs",
    "src/domain.rs",
    "src/domain/user.rs",
    "src/infrastructure.rs",
    "src/infrastructure/persistence.rs",
    "src/lib.rs",
    "src/main.rs",
    "tests/app.rs",
];

const USAGE: &str = "Usage: slim new <dir>\n\nCreates a new slim application (a Slim-Skeleton port) in <dir>.";

/// Rewrites a skeleton file for the new project.
fn render(content: &str, package: &str, slim_path: Option<&Path>) -> String {
    let slim_dependency = match slim_path {
        Some(path) => format!(
            r#"slim = {{ package = "slimframework", path = {:?} }}"#,
            path.display().to_string()
        ),
        None => format!(
            r#"slim = {{ package = "slimframework", version = {:?} }}"#,
            env!("CARGO_PKG_VERSION")
        ),
    };
    content
        .replace("slim-skeleton", package)
        .replace("slim_skeleton", &package.replace('-', "_"))
        .replace(
            r#"slim = { package = "slimframework", path = "../crates/slim" }"#,
            &slim_dependency,
        )
}

fn local_slim_path() -> Option<PathBuf> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../slim").canonicalize().ok()?;
    let manifest = std::fs::read_to_string(path.join("Cargo.toml")).ok()?;
    let mut in_package_section = false;

    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package_section = line == "[package]";
        } else if in_package_section && line == r#"name = "slimframework""# {
            return Some(path);
        }
    }

    None
}

fn package_name(dir: &Path) -> Option<String> {
    let name = dir.file_name()?.to_str()?.to_lowercase().replace([' ', '.'], "-");
    let valid = name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    valid.then_some(name)
}

fn create(dir: &Path) -> Result<(), String> {
    if dir.exists() && dir.read_dir().map_err(|e| e.to_string())?.next().is_some() {
        return Err(format!("{} exists and is not empty", dir.display()));
    }
    let package = package_name(dir).ok_or_else(|| format!("cannot derive a crate name from {}", dir.display()))?;
    let slim_path = local_slim_path();
    for (path, content) in FILES {
        let target = dir.join(path);
        std::fs::create_dir_all(target.parent().unwrap()).map_err(|e| e.to_string())?;
        let target = if *path == "Cargo.toml.template" { dir.join("Cargo.toml") } else { target };
        std::fs::write(&target, render(content, &package, slim_path.as_deref()))
            .map_err(|e| format!("{}: {e}", target.display()))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [cmd, dir] = args.as_slice() else {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    };
    if cmd != "new" {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    }
    match create(Path::new(dir)) {
        Ok(()) => {
            println!("Created {dir}. Next:\n\n  cd {dir}\n  cargo run\n\nthen open http://127.0.0.1:8080/users");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_and_names() {
        // SPEC: SK-3
        assert_eq!(package_name(Path::new("/tmp/My App")).as_deref(), Some("my-app"));
        assert_eq!(package_name(Path::new("1bad")), None);
        let cargo = FILES.iter().find(|(p, _)| *p == "Cargo.toml.template").unwrap().1;
        let out = render(cargo, "my-app", None);
        assert!(
            out.contains(r#"name = "my-app""#)
                && out.contains(&format!(
                    r#"slim = {{ package = "slimframework", version = "{}" }}"#,
                    env!("CARGO_PKG_VERSION")
                ))
                && !out.contains("path = "),
            "{out}"
        );
        let local = render(cargo, "my-app", Some(Path::new("/x/slim")));
        assert!(
            local.contains(r#"slim = { package = "slimframework", path = "/x/slim" }"#),
            "{local}"
        );
        let main = FILES.iter().find(|(p, _)| *p == "src/main.rs").unwrap().1;
        assert!(render(main, "my-app", None).contains("use my_app::app"));
    }

    #[test]
    fn embeds_every_skeleton_file() {
        // SPEC: SK-4
        assert!(FILES.iter().any(|(p, _)| *p == "AGENTS.md") && FILES.iter().any(|(p, _)| p.ends_with("skills/slim/SKILL.md")));
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skeleton");
        if !root.is_dir() {
            return;
        }
        let mut on_disk = Vec::new();
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.ends_with("target") {
                    continue;
                }
                if path.is_dir() {
                    stack.push(path);
                } else {
                    on_disk.push(path.strip_prefix(&root).unwrap().to_string_lossy().into_owned());
                }
            }
        }
        on_disk.sort();
        let embedded: Vec<_> = FILES.iter().map(|(p, _)| {
            if *p == "Cargo.toml.template" { "Cargo.toml".to_string() } else { p.to_string() }
        }).collect();
        assert_eq!(on_disk, embedded, "skeleton files and slim-cli's FILES list differ");
        for (path, content) in FILES {
            let source = if *path == "Cargo.toml.template" { "Cargo.toml" } else { path };
            assert_eq!(std::fs::read_to_string(root.join(source)).unwrap(), *content, "{source} differs");
        }
    }
}
