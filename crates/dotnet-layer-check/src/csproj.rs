use anyhow::{Context, Result};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::path::{Path, PathBuf};

/// Represents a parsed .csproj file
#[derive(Debug, Clone)]
pub struct CsProject {
    /// Path to the .csproj file
    pub path: PathBuf,
    /// Project name (derived from file name)
    pub name: String,
    /// Root namespace (if specified)
    pub root_namespace: Option<String>,
    /// Project references (relative paths to other .csproj files)
    pub project_references: Vec<String>,
    /// Package references (NuGet packages)
    pub package_references: Vec<PackageReference>,
    /// Assembly references
    pub assembly_references: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PackageReference {
    pub name: String,
    pub version: Option<String>,
}

impl CsProject {
    /// Parse a .csproj file
    pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path = path.as_ref();
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read .csproj file: {}", path.display()))?;

        Self::from_xml(&content, path)
    }

    /// Parse from XML content
    fn from_xml(xml: &str, path: &Path) -> Result<Self> {
        let mut reader = Reader::from_str(xml);
        reader.trim_text(true);

        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown")
            .to_string();

        let mut root_namespace = None;
        let mut project_references = Vec::new();
        let mut package_references = Vec::new();
        let mut assembly_references = Vec::new();

        let mut buf = Vec::new();
        let mut in_root_namespace = false;
        let mut current_project_ref = String::new();
        let mut current_package_name = String::new();
        let mut current_package_version = None;
        let mut current_assembly_ref = String::new();

        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(e)) => {
                    let tag_name = String::from_utf8_lossy(e.name().as_ref()).to_string();

                    match tag_name.as_str() {
                        "RootNamespace" => in_root_namespace = true,
                        _ => {}
                    }
                }
                Ok(Event::Empty(e)) => {
                    // Handle self-closing tags
                    let tag_name = String::from_utf8_lossy(e.name().as_ref()).to_string();

                    match tag_name.as_str() {
                        "ProjectReference" => {
                            // Get Include attribute
                            for attr in e.attributes() {
                                if let Ok(attr) = attr {
                                    if String::from_utf8_lossy(attr.key.as_ref()) == "Include" {
                                        current_project_ref = String::from_utf8_lossy(&attr.value)
                                            .to_string()
                                            .replace('\\', "/");
                                    }
                                }
                            }
                            if !current_project_ref.is_empty() {
                                project_references.push(current_project_ref.clone());
                                current_project_ref.clear();
                            }
                        }
                        "PackageReference" => {
                            current_package_name.clear();
                            current_package_version = None;
                            // Get Include and Version attributes
                            for attr in e.attributes() {
                                if let Ok(attr) = attr {
                                    let key = String::from_utf8_lossy(attr.key.as_ref());
                                    let value = String::from_utf8_lossy(&attr.value).to_string();
                                    match key.as_ref() {
                                        "Include" => current_package_name = value,
                                        "Version" => current_package_version = Some(value),
                                        _ => {}
                                    }
                                }
                            }
                            if !current_package_name.is_empty() {
                                package_references.push(PackageReference {
                                    name: current_package_name.clone(),
                                    version: current_package_version.clone(),
                                });
                            }
                        }
                        "Reference" => {
                            // Get Include attribute
                            for attr in e.attributes() {
                                if let Ok(attr) = attr {
                                    if String::from_utf8_lossy(attr.key.as_ref()) == "Include" {
                                        current_assembly_ref =
                                            String::from_utf8_lossy(&attr.value).to_string();
                                    }
                                }
                            }
                            if !current_assembly_ref.is_empty() {
                                // Extract just the assembly name (before comma if present)
                                let asm_name = current_assembly_ref
                                    .split(',')
                                    .next()
                                    .unwrap_or(&current_assembly_ref)
                                    .trim()
                                    .to_string();
                                assembly_references.push(asm_name);
                                current_assembly_ref.clear();
                            }
                        }
                        _ => {}
                    }
                }
                Ok(Event::Text(e)) => {
                    let text = e.unescape().unwrap_or_default().to_string();
                    if in_root_namespace {
                        root_namespace = Some(text.trim().to_string());
                    }
                }
                Ok(Event::End(e)) => {
                    let tag_name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                    match tag_name.as_str() {
                        "RootNamespace" => in_root_namespace = false,
                        _ => {}
                    }
                }
                Ok(Event::Eof) => break,
                Err(e) => {
                    return Err(anyhow::anyhow!(
                        "Error parsing XML at position {}: {}",
                        reader.buffer_position(),
                        e
                    ))
                }
                _ => {}
            }
            buf.clear();
        }

        Ok(CsProject {
            path: path.to_path_buf(),
            name,
            root_namespace,
            project_references,
            package_references,
            assembly_references,
        })
    }

    /// Resolve project reference paths relative to this project
    pub fn resolve_reference_paths(&self) -> Vec<PathBuf> {
        self.project_references
            .iter()
            .filter_map(|ref_path| {
                self.path
                    .parent()
                    .map(|parent| parent.join(ref_path).canonicalize().ok())
                    .flatten()
            })
            .collect()
    }
}

/// Parse a .sln file to find all project references
pub fn parse_solution<P: AsRef<Path>>(path: P) -> Result<Vec<PathBuf>> {
    let content = std::fs::read_to_string(&path)
        .with_context(|| format!("Failed to read .sln file: {}", path.as_ref().display()))?;

    let mut projects = Vec::new();
    let solution_dir = path
        .as_ref()
        .parent()
        .context("Solution file has no parent directory")?;

    // Parse Project lines in the format:
    // Project("{GUID}") = "ProjectName", "Path\To\Project.csproj", "{GUID}"
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with("Project(") {
            // Extract the path (second quoted string)
            let parts: Vec<&str> = line.split('"').collect();
            if parts.len() >= 4 {
                let project_path = parts[3].replace('\\', "/");
                if project_path.ends_with(".csproj") {
                    let full_path = solution_dir.join(&project_path);
                    if let Ok(canonical) = full_path.canonicalize() {
                        projects.push(canonical);
                    }
                }
            }
        }
    }

    Ok(projects)
}

/// Find all .csproj files in a directory tree
pub fn find_csproj_files<P: AsRef<Path>>(root: P) -> Result<Vec<PathBuf>> {
    let mut projects = Vec::new();
    let walker = ignore::WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .build();

    for entry in walker {
        let entry = entry?;
        if entry.file_type().map(|ft| ft.is_file()).unwrap_or(false) {
            if let Some(ext) = entry.path().extension() {
                if ext == "csproj" {
                    if let Ok(canonical) = entry.path().canonicalize() {
                        projects.push(canonical);
                    }
                }
            }
        }
    }

    // Sort for deterministic output
    projects.sort();
    Ok(projects)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple_csproj() {
        let xml = r#"
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net8.0</TargetFramework>
    <RootNamespace>MyApp.Domain</RootNamespace>
  </PropertyGroup>
  <ItemGroup>
    <ProjectReference Include="..\Common\Common.csproj" />
  </ItemGroup>
  <ItemGroup>
    <PackageReference Include="Newtonsoft.Json" Version="13.0.1" />
  </ItemGroup>
</Project>
"#;

        let path = PathBuf::from("test.csproj");
        let project = CsProject::from_xml(xml, &path).unwrap();

        assert_eq!(project.name, "test");
        assert_eq!(project.root_namespace, Some("MyApp.Domain".to_string()));
        assert_eq!(project.project_references.len(), 1);
        assert_eq!(project.package_references.len(), 1);
        assert_eq!(project.package_references[0].name, "Newtonsoft.Json");
    }
}
