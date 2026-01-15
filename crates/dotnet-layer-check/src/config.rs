use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

/// Main configuration structure for architecture rules
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "mode")]
pub enum ArchitectureConfig {
    /// Horizontal layered architecture (Clean, Onion, Hexagonal)
    #[serde(rename = "horizontal-layers")]
    HorizontalLayers {
        /// Layer definitions from outer to inner
        layers: Vec<LayerDefinition>,
        /// Custom rules
        #[serde(default)]
        rules: LayerRules,
    },
    /// Vertical slice architecture (feature-based)
    #[serde(rename = "vertical-slices")]
    VerticalSlices {
        /// Feature slice names
        slices: Vec<String>,
        /// Shared modules accessible by all slices
        #[serde(default)]
        shared: Vec<String>,
        /// Rules for slice isolation
        #[serde(default)]
        rules: SliceRules,
    },
    /// Custom rules without predefined patterns
    #[serde(rename = "custom")]
    Custom {
        /// Explicit dependency rules
        rules: Vec<DependencyRule>,
    },
}

/// Definition of a layer in horizontal architecture
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LayerDefinition {
    /// Layer name (e.g., "Domain", "Application", "Infrastructure", "UI")
    pub name: String,
    /// Project name patterns (glob-style)
    pub projects: Vec<String>,
    /// Namespace patterns
    #[serde(default)]
    pub namespaces: Vec<String>,
    /// Layers this layer can depend on (by name)
    #[serde(default)]
    pub can_depend_on: Vec<String>,
}

/// Rules for horizontal layered architecture
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct LayerRules {
    /// Enforce that inner layers cannot depend on outer layers
    #[serde(default = "default_true")]
    pub enforce_direction: bool,
    /// Allow specific exceptions to the layer rules
    #[serde(default)]
    pub exceptions: Vec<DependencyException>,
}

/// Rules for vertical slice architecture
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct SliceRules {
    /// Slices cannot reference each other's internals
    #[serde(default = "default_true")]
    pub slice_isolation: bool,
    /// Namespaces/folders allowed for cross-slice communication
    #[serde(default)]
    pub allow_cross_slice: Vec<String>,
}

/// A custom dependency rule
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DependencyRule {
    /// Source project/namespace pattern
    pub from: String,
    /// Target project/namespace pattern
    pub to: String,
    /// Whether this dependency is allowed or forbidden
    pub allowed: bool,
    /// Optional reason for this rule
    #[serde(default)]
    pub reason: Option<String>,
}

/// An exception to the standard rules
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DependencyException {
    /// Source project/namespace pattern
    pub from: String,
    /// Target project/namespace pattern
    pub to: String,
    /// Reason for the exception
    pub reason: String,
}

fn default_true() -> bool {
    true
}

impl ArchitectureConfig {
    /// Load configuration from a file (JSON or YAML)
    pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        let content = std::fs::read_to_string(&path)
            .with_context(|| format!("Failed to read config file: {}", path.as_ref().display()))?;

        // Try to determine format from extension
        let path_ref = path.as_ref();
        let ext = path_ref.extension().and_then(|e| e.to_str());

        match ext {
            Some("json") => {
                serde_json::from_str(&content)
                    .with_context(|| "Failed to parse JSON config")
            }
            Some("yaml") | Some("yml") => {
                serde_yaml::from_str(&content)
                    .with_context(|| "Failed to parse YAML config")
            }
            _ => {
                // Try JSON first, then YAML
                serde_json::from_str(&content)
                    .or_else(|_| serde_yaml::from_str(&content))
                    .with_context(|| "Failed to parse config as JSON or YAML")
            }
        }
    }

    /// Validate the configuration
    pub fn validate(&self) -> Result<()> {
        match self {
            ArchitectureConfig::HorizontalLayers { layers, .. } => {
                if layers.is_empty() {
                    anyhow::bail!("Horizontal layers configuration must have at least one layer");
                }
                // Check for duplicate layer names
                let mut names = HashSet::new();
                for layer in layers {
                    if !names.insert(&layer.name) {
                        anyhow::bail!("Duplicate layer name: {}", layer.name);
                    }
                }
                // Validate that can_depend_on references existing layers
                let layer_names: HashSet<_> = layers.iter().map(|l| l.name.as_str()).collect();
                for layer in layers {
                    for dep in &layer.can_depend_on {
                        if !layer_names.contains(dep.as_str()) {
                            anyhow::bail!(
                                "Layer '{}' references non-existent layer '{}' in can_depend_on",
                                layer.name,
                                dep
                            );
                        }
                    }
                }
            }
            ArchitectureConfig::VerticalSlices { slices, .. } => {
                if slices.is_empty() {
                    anyhow::bail!("Vertical slices configuration must have at least one slice");
                }
            }
            ArchitectureConfig::Custom { rules } => {
                if rules.is_empty() {
                    anyhow::bail!("Custom configuration must have at least one rule");
                }
            }
        }
        Ok(())
    }

    /// Get a summary description of the configuration
    pub fn summary(&self) -> String {
        match self {
            ArchitectureConfig::HorizontalLayers { layers, .. } => {
                format!("Horizontal layers architecture with {} layers", layers.len())
            }
            ArchitectureConfig::VerticalSlices { slices, shared, .. } => {
                format!(
                    "Vertical slices architecture with {} slices and {} shared modules",
                    slices.len(),
                    shared.len()
                )
            }
            ArchitectureConfig::Custom { rules } => {
                format!("Custom rules with {} dependency rules", rules.len())
            }
        }
    }
}

/// Helper to match project/namespace patterns
pub fn matches_pattern(name: &str, pattern: &str) -> bool {
    // Simple glob-style matching (* and ? wildcards)
    let regex_pattern = pattern
        .replace(".", "\\.")
        .replace("*", ".*")
        .replace("?", ".");
    let regex_pattern = format!("^{}$", regex_pattern);

    regex::Regex::new(&regex_pattern)
        .map(|re| re.is_match(name))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pattern_matching() {
        assert!(matches_pattern("MyApp.Domain", "MyApp.Domain"));
        assert!(matches_pattern("MyApp.Domain", "MyApp.*"));
        assert!(matches_pattern("MyApp.Domain.Services", "MyApp.Domain.*"));
        assert!(matches_pattern("MyApp.Domain", "*.Domain"));
        assert!(!matches_pattern("MyApp.Infrastructure", "MyApp.Domain"));
    }

    #[test]
    fn test_config_validation() {
        let config = ArchitectureConfig::HorizontalLayers {
            layers: vec![
                LayerDefinition {
                    name: "Domain".to_string(),
                    projects: vec!["*.Domain".to_string()],
                    namespaces: vec![],
                    can_depend_on: vec![],
                },
                LayerDefinition {
                    name: "Application".to_string(),
                    projects: vec!["*.Application".to_string()],
                    namespaces: vec![],
                    can_depend_on: vec!["Domain".to_string()],
                },
            ],
            rules: LayerRules::default(),
        };

        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_invalid_config_validation() {
        let config = ArchitectureConfig::HorizontalLayers {
            layers: vec![
                LayerDefinition {
                    name: "Application".to_string(),
                    projects: vec!["*.Application".to_string()],
                    namespaces: vec![],
                    can_depend_on: vec!["NonExistent".to_string()],
                },
            ],
            rules: LayerRules::default(),
        };

        assert!(config.validate().is_err());
    }
}
