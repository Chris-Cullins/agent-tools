#[cfg(test)]
mod integration_tests {
    use crate::analyzer::{Analyzer, ViolationType};
    use crate::config::{ArchitectureConfig, LayerDefinition, LayerRules, SliceRules};
    use crate::csproj::CsProject;
    use std::path::PathBuf;

    fn create_test_project(name: &str, references: Vec<&str>) -> CsProject {
        CsProject {
            path: PathBuf::from(format!("{}.csproj", name)),
            name: name.to_string(),
            root_namespace: Some(format!("MyApp.{}", name)),
            project_references: references.iter().map(|s| format!("{}.csproj", s)).collect(),
            package_references: vec![],
            assembly_references: vec![],
        }
    }

    #[test]
    fn test_horizontal_layers_valid() {
        let config = ArchitectureConfig::HorizontalLayers {
            layers: vec![
                LayerDefinition {
                    name: "Domain".to_string(),
                    projects: vec!["*Domain*".to_string()],
                    namespaces: vec![],
                    can_depend_on: vec![],
                },
                LayerDefinition {
                    name: "Application".to_string(),
                    projects: vec!["*Application*".to_string()],
                    namespaces: vec![],
                    can_depend_on: vec!["Domain".to_string()],
                },
            ],
            rules: LayerRules::default(),
        };

        let projects = vec![
            create_test_project("Domain", vec![]),
            create_test_project("Application", vec!["Domain"]),
        ];

        let analyzer = Analyzer::new(config, projects);
        let violations = analyzer.analyze().unwrap();

        assert_eq!(violations.len(), 0, "Should have no violations");
    }

    #[test]
    fn test_horizontal_layers_violation() {
        let config = ArchitectureConfig::HorizontalLayers {
            layers: vec![
                LayerDefinition {
                    name: "Domain".to_string(),
                    projects: vec!["*Domain*".to_string()],
                    namespaces: vec![],
                    can_depend_on: vec![],
                },
                LayerDefinition {
                    name: "Application".to_string(),
                    projects: vec!["*Application*".to_string()],
                    namespaces: vec![],
                    can_depend_on: vec![],
                },
            ],
            rules: LayerRules::default(),
        };

        let projects = vec![
            create_test_project("Domain", vec![]),
            create_test_project("Application", vec!["Domain"]),
        ];

        let analyzer = Analyzer::new(config, projects);
        let violations = analyzer.analyze().unwrap();

        assert_eq!(violations.len(), 1, "Should have one violation");
        assert!(matches!(
            violations[0].violation_type,
            ViolationType::UnauthorizedDependency
        ));
    }

    #[test]
    fn test_vertical_slices_isolation() {
        let config = ArchitectureConfig::VerticalSlices {
            slices: vec!["Users".to_string(), "Orders".to_string()],
            shared: vec!["Common".to_string()],
            rules: SliceRules {
                slice_isolation: true,
                allow_cross_slice: vec![],
            },
        };

        let projects = vec![
            create_test_project("Users", vec!["Common"]),
            create_test_project("Orders", vec!["Users", "Common"]),
            create_test_project("Common", vec![]),
        ];

        let analyzer = Analyzer::new(config, projects);
        let violations = analyzer.analyze().unwrap();

        assert_eq!(violations.len(), 1, "Should have one slice isolation violation");
        assert!(matches!(
            violations[0].violation_type,
            ViolationType::SliceIsolationViolation
        ));
        assert_eq!(violations[0].from_project, "Orders");
        assert_eq!(violations[0].to_project, "Users");
    }

    #[test]
    fn test_vertical_slices_allowed_cross_slice() {
        let config = ArchitectureConfig::VerticalSlices {
            slices: vec!["Users".to_string(), "Orders".to_string()],
            shared: vec!["Common".to_string()],
            rules: SliceRules {
                slice_isolation: true,
                allow_cross_slice: vec!["*.Contracts".to_string()],
            },
        };

        let projects = vec![
            create_test_project("Users.Contracts", vec![]),
            create_test_project("Orders", vec!["Users.Contracts"]),
        ];

        let analyzer = Analyzer::new(config, projects);
        let violations = analyzer.analyze().unwrap();

        assert_eq!(violations.len(), 0, "Cross-slice contracts should be allowed");
    }
}
