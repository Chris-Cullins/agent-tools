use crate::config::{matches_pattern, ArchitectureConfig, LayerDefinition};
use crate::csproj::CsProject;
use anyhow::Result;
use std::collections::{HashMap, HashSet};

/// Represents a dependency violation
#[derive(Debug, Clone)]
pub struct Violation {
    /// Source project name
    pub from_project: String,
    /// Target project name
    pub to_project: String,
    /// Source layer/slice (if applicable)
    pub from_layer: Option<String>,
    /// Target layer/slice (if applicable)
    pub to_layer: Option<String>,
    /// Violation type
    pub violation_type: ViolationType,
    /// Human-readable reason
    pub reason: String,
}

#[derive(Debug, Clone)]
pub enum ViolationType {
    /// Dependency goes against layer direction (outer depends on inner)
    WrongDirection,
    /// Layer depends on a layer it shouldn't
    UnauthorizedDependency,
    /// Slice depends on another slice's internals
    SliceIsolationViolation,
    /// Custom rule violation
    CustomRuleViolation,
}

/// Main analyzer that checks projects against architecture rules
pub struct Analyzer {
    config: ArchitectureConfig,
    projects: HashMap<String, CsProject>,
    project_dependencies: HashMap<String, HashSet<String>>,
}

impl Analyzer {
    pub fn new(config: ArchitectureConfig, projects: Vec<CsProject>) -> Self {
        let mut project_map = HashMap::new();
        let mut dependencies = HashMap::new();

        // Build project map and dependency graph
        for project in projects {
            let name = project.name.clone();

            // Extract dependency names from references
            let deps: HashSet<String> = project
                .project_references
                .iter()
                .filter_map(|ref_path| {
                    // Extract project name from path (e.g., "../Domain/Domain.csproj" -> "Domain")
                    std::path::Path::new(ref_path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_string())
                })
                .collect();

            dependencies.insert(name.clone(), deps);
            project_map.insert(name, project);
        }

        Self {
            config,
            projects: project_map,
            project_dependencies: dependencies,
        }
    }

    /// Analyze all projects and return violations
    pub fn analyze(&self) -> Result<Vec<Violation>> {
        match &self.config {
            ArchitectureConfig::HorizontalLayers { layers, rules } => {
                self.analyze_horizontal_layers(layers, rules)
            }
            ArchitectureConfig::VerticalSlices {
                slices,
                shared,
                rules,
            } => self.analyze_vertical_slices(slices, shared, rules),
            ArchitectureConfig::Custom { rules } => self.analyze_custom_rules(rules),
        }
    }

    /// Analyze horizontal layered architecture
    fn analyze_horizontal_layers(
        &self,
        layers: &[LayerDefinition],
        rules: &crate::config::LayerRules,
    ) -> Result<Vec<Violation>> {
        let mut violations = Vec::new();

        // Build layer membership map
        let layer_map = self.build_layer_map(layers);

        // Check each project's dependencies
        for (project_name, deps) in &self.project_dependencies {
            let from_layer = layer_map.get(project_name);

            for dep_name in deps {
                let to_layer = layer_map.get(dep_name);

                // Skip if either project is not in a defined layer
                if from_layer.is_none() || to_layer.is_none() {
                    continue;
                }

                let from_layer_name = from_layer.unwrap();
                let to_layer_name = to_layer.unwrap();

                // Skip if referencing the same layer
                if from_layer_name == to_layer_name {
                    continue;
                }

                // Check if this dependency is allowed
                let from_layer_def = layers.iter().find(|l| &l.name == from_layer_name);

                if let Some(layer_def) = from_layer_def {
                    // Check if dependency is in allowed list
                    if !layer_def.can_depend_on.contains(to_layer_name) {
                        // Check for exceptions
                        let has_exception = rules.exceptions.iter().any(|ex| {
                            matches_pattern(project_name, &ex.from)
                                && matches_pattern(dep_name, &ex.to)
                        });

                        if !has_exception {
                            violations.push(Violation {
                                from_project: project_name.clone(),
                                to_project: dep_name.clone(),
                                from_layer: Some(from_layer_name.clone()),
                                to_layer: Some(to_layer_name.clone()),
                                violation_type: ViolationType::UnauthorizedDependency,
                                reason: format!(
                                    "Layer '{}' cannot depend on layer '{}'",
                                    from_layer_name, to_layer_name
                                ),
                            });
                        }
                    }
                }
            }
        }

        Ok(violations)
    }

    /// Analyze vertical slice architecture
    fn analyze_vertical_slices(
        &self,
        slices: &[String],
        shared: &[String],
        rules: &crate::config::SliceRules,
    ) -> Result<Vec<Violation>> {
        let mut violations = Vec::new();

        if !rules.slice_isolation {
            return Ok(violations);
        }

        // Build slice membership map
        let slice_map = self.build_slice_map(slices, shared);

        // Check each project's dependencies
        for (project_name, deps) in &self.project_dependencies {
            let from_slice = slice_map.get(project_name);

            for dep_name in deps {
                let to_slice = slice_map.get(dep_name);

                // Skip if either is shared or not in a slice
                if from_slice.is_none() || to_slice.is_none() {
                    continue;
                }

                let from_slice_name = from_slice.unwrap();
                let to_slice_name = to_slice.unwrap();

                // Check if both are in slices (not shared)
                if from_slice_name != "shared" && to_slice_name != "shared" {
                    // Different slices cannot reference each other
                    if from_slice_name != to_slice_name {
                        // Check if the dependency is through an allowed cross-slice namespace
                        let is_allowed_cross_slice = rules.allow_cross_slice.iter().any(|pattern| {
                            // Check if the dependency project matches the allowed pattern
                            matches_pattern(dep_name, pattern)
                        });

                        if !is_allowed_cross_slice {
                            violations.push(Violation {
                                from_project: project_name.clone(),
                                to_project: dep_name.clone(),
                                from_layer: Some(from_slice_name.clone()),
                                to_layer: Some(to_slice_name.clone()),
                                violation_type: ViolationType::SliceIsolationViolation,
                                reason: format!(
                                    "Slice '{}' cannot depend on slice '{}' (slice isolation enabled)",
                                    from_slice_name, to_slice_name
                                ),
                            });
                        }
                    }
                }
            }
        }

        Ok(violations)
    }

    /// Analyze custom rules
    fn analyze_custom_rules(
        &self,
        rules: &[crate::config::DependencyRule],
    ) -> Result<Vec<Violation>> {
        let mut violations = Vec::new();

        for (project_name, deps) in &self.project_dependencies {
            for dep_name in deps {
                // Check each rule
                for rule in rules {
                    let from_matches = matches_pattern(project_name, &rule.from);
                    let to_matches = matches_pattern(dep_name, &rule.to);

                    if from_matches && to_matches {
                        if !rule.allowed {
                            let reason = rule
                                .reason
                                .clone()
                                .unwrap_or_else(|| {
                                    format!(
                                        "Dependency from '{}' to '{}' is forbidden by custom rule",
                                        rule.from, rule.to
                                    )
                                });

                            violations.push(Violation {
                                from_project: project_name.clone(),
                                to_project: dep_name.clone(),
                                from_layer: None,
                                to_layer: None,
                                violation_type: ViolationType::CustomRuleViolation,
                                reason,
                            });
                        }
                        break; // Only apply first matching rule
                    }
                }
            }
        }

        Ok(violations)
    }

    /// Build a map of project name to layer name
    fn build_layer_map(&self, layers: &[LayerDefinition]) -> HashMap<String, String> {
        let mut map = HashMap::new();

        for layer in layers {
            for (project_name, project) in &self.projects {
                // Check if project matches any pattern in this layer
                let matches_project_pattern = layer
                    .projects
                    .iter()
                    .any(|pattern| matches_pattern(project_name, pattern));

                let matches_namespace_pattern = layer.namespaces.iter().any(|pattern| {
                    project
                        .root_namespace
                        .as_ref()
                        .map(|ns| matches_pattern(ns, pattern))
                        .unwrap_or(false)
                });

                if matches_project_pattern || matches_namespace_pattern {
                    map.insert(project_name.clone(), layer.name.clone());
                }
            }
        }

        map
    }

    /// Build a map of project name to slice name (or "shared")
    fn build_slice_map(&self, slices: &[String], shared: &[String]) -> HashMap<String, String> {
        let mut map = HashMap::new();

        for (project_name, _) in &self.projects {
            // Check if it's a shared module
            let is_shared = shared
                .iter()
                .any(|pattern| matches_pattern(project_name, pattern));

            if is_shared {
                map.insert(project_name.clone(), "shared".to_string());
                continue;
            }

            // Check which slice it belongs to
            for slice_name in slices {
                // Match by project name prefix or pattern
                if project_name.contains(slice_name) || matches_pattern(project_name, slice_name) {
                    map.insert(project_name.clone(), slice_name.clone());
                    break;
                }
            }
        }

        map
    }

    /// Get statistics about the analysis
    pub fn get_stats(&self) -> AnalysisStats {
        AnalysisStats {
            total_projects: self.projects.len(),
            total_dependencies: self.project_dependencies.values().map(|s| s.len()).sum(),
        }
    }
}

#[derive(Debug)]
pub struct AnalysisStats {
    pub total_projects: usize,
    pub total_dependencies: usize,
}
