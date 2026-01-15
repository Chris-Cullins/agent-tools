mod analyzer;
mod config;
mod csproj;

#[cfg(test)]
mod tests;

use agent_tools_common::{write_ndjson, Event};
use anyhow::{Context, Result};
use clap::Parser;
use serde_json::json;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "dotnet-layer-check",
    about = "Validate .NET architecture boundaries and layer dependencies"
)]
struct Opt {
    /// Path to architecture rules configuration file (JSON or YAML)
    #[arg(long, short = 'r')]
    rules: PathBuf,

    /// Path to solution file (.sln) to analyze
    #[arg(long, short = 's', conflicts_with = "project_dir")]
    solution: Option<PathBuf>,

    /// Path to directory containing .csproj files (alternative to --solution)
    #[arg(long, short = 'p', conflicts_with = "solution")]
    project_dir: Option<PathBuf>,

    /// Strictness mode: fail on any violation
    #[arg(long, default_value_t = false)]
    strict: bool,

    /// Show only violations (hide summary and stats)
    #[arg(long, default_value_t = false)]
    quiet: bool,

    /// Output format: json (ndjson) or text
    #[arg(long, default_value = "json")]
    format: String,
}

fn main() -> Result<()> {
    // Deterministic environment
    std::env::set_var("NO_COLOR", "1");
    std::env::set_var("TZ", "UTC");

    let opt = Opt::parse();

    // Load configuration
    let config = config::ArchitectureConfig::from_file(&opt.rules)
        .context("Failed to load architecture rules")?;

    // Validate configuration
    config.validate()?;

    if !opt.quiet {
        eprintln!("Configuration: {}", config.summary());
    }

    // Find projects
    let project_paths = if let Some(solution) = &opt.solution {
        csproj::parse_solution(solution).context("Failed to parse solution file")?
    } else if let Some(project_dir) = &opt.project_dir {
        csproj::find_csproj_files(project_dir).context("Failed to find .csproj files")?
    } else {
        // Default: search current directory
        csproj::find_csproj_files(".")?
    };

    if project_paths.is_empty() {
        anyhow::bail!("No .csproj files found");
    }

    if !opt.quiet {
        eprintln!("Found {} projects", project_paths.len());
    }

    // Parse all projects
    let mut projects = Vec::new();
    let mut parse_errors = 0;

    for path in &project_paths {
        match csproj::CsProject::from_file(path) {
            Ok(project) => {
                projects.push(project);
            }
            Err(e) => {
                parse_errors += 1;
                if opt.format == "json" {
                    write_ndjson(&Event::Error {
                        code: "E_PARSE_CSPROJ".to_string(),
                        message: format!("Failed to parse {}: {}", path.display(), e),
                        path_or_url: Some(path.to_string_lossy().to_string()),
                    })?;
                } else {
                    eprintln!("Warning: Failed to parse {}: {}", path.display(), e);
                }
            }
        }
    }

    if projects.is_empty() {
        anyhow::bail!("No projects could be parsed successfully");
    }

    // Analyze dependencies
    let analyzer = analyzer::Analyzer::new(config.clone(), projects);
    let violations = analyzer.analyze()?;
    let stats = analyzer.get_stats();

    // Output results
    if opt.format == "json" {
        // Output violations as NDJSON
        for violation in &violations {
            let capture = json!({
                "from_project": violation.from_project,
                "to_project": violation.to_project,
                "from_layer": violation.from_layer,
                "to_layer": violation.to_layer,
                "violation_type": format!("{:?}", violation.violation_type),
                "reason": violation.reason,
            });

            write_ndjson(&Event::Match {
                lang: Some("csharp".to_string()),
                path: format!("{} -> {}", violation.from_project, violation.to_project),
                start_line: 0,
                end_line: 0,
                chunk_id: format!("{}_{}", violation.from_project, violation.to_project),
                score: 1.0,
                excerpt: None,
                capture,
            })?;
        }

        // Output summary
        if !opt.quiet {
            write_ndjson(&Event::Summary {
                tool: "dotnet-layer-check".to_string(),
                message: format!(
                    "Found {} violations across {} projects with {} dependencies (parse errors: {})",
                    violations.len(),
                    stats.total_projects,
                    stats.total_dependencies,
                    parse_errors
                ),
            })?;
        }
    } else {
        // Text output
        if violations.is_empty() {
            println!("✓ No architecture violations found!");
        } else {
            println!("Found {} architecture violations:\n", violations.len());

            for (i, violation) in violations.iter().enumerate() {
                println!("{}. {} -> {}", i + 1, violation.from_project, violation.to_project);
                if let Some(from_layer) = &violation.from_layer {
                    println!("   Layer: {} -> {}", from_layer, violation.to_layer.as_ref().unwrap_or(&"?".to_string()));
                }
                println!("   Type: {:?}", violation.violation_type);
                println!("   Reason: {}", violation.reason);
                println!();
            }
        }

        if !opt.quiet {
            println!("\nStatistics:");
            println!("  Projects analyzed: {}", stats.total_projects);
            println!("  Total dependencies: {}", stats.total_dependencies);
            if parse_errors > 0 {
                println!("  Parse errors: {}", parse_errors);
            }
        }
    }

    // Exit with error code if violations found in strict mode
    if opt.strict && !violations.is_empty() {
        std::process::exit(1);
    }

    Ok(())
}
