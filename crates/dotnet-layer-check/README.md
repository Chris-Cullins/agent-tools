# dotnet-layer-check

Validate .NET architecture boundaries and layer dependencies.

## Overview

`dotnet-layer-check` analyzes .NET projects and their dependencies to enforce architectural rules. It supports multiple architecture patterns:

- **Horizontal Layers** - Clean Architecture, Onion Architecture, Hexagonal Architecture
- **Vertical Slices** - Feature-based architecture with slice isolation
- **Custom Rules** - Define your own dependency constraints

## Installation

```bash
cargo install --path crates/dotnet-layer-check
```

Or build from workspace root:

```bash
cargo build --release -p dotnet-layer-check
```

## Usage

### Analyze a Solution

```bash
# Using a solution file
dotnet-layer-check --rules clean-arch.json --solution MyApp.sln

# Using a project directory
dotnet-layer-check --rules vertical-slices.yaml --project-dir ./src

# Strict mode (fail on violations)
dotnet-layer-check --rules rules.json --solution MyApp.sln --strict
```

### Configuration Formats

Supports both JSON and YAML configuration files.

#### Clean Architecture (Horizontal Layers)

```json
{
  "mode": "horizontal-layers",
  "layers": [
    {
      "name": "Domain",
      "projects": ["*.Domain", "*.Core"],
      "can_depend_on": []
    },
    {
      "name": "Application",
      "projects": ["*.Application"],
      "can_depend_on": ["Domain"]
    },
    {
      "name": "Infrastructure",
      "projects": ["*.Infrastructure"],
      "can_depend_on": ["Domain", "Application"]
    },
    {
      "name": "Presentation",
      "projects": ["*.Web", "*.Api"],
      "can_depend_on": ["Application", "Infrastructure"]
    }
  ]
}
```

#### Vertical Slices

```yaml
mode: vertical-slices
slices:
  - Users
  - Orders
  - Billing
shared:
  - Common
  - Infrastructure
rules:
  slice_isolation: true
  allow_cross_slice:
    - "*.Contracts"
    - "*.Events"
```

#### Custom Rules

```json
{
  "mode": "custom",
  "rules": [
    {
      "from": "*.Web",
      "to": "*.Data",
      "allowed": false,
      "reason": "Web layer should not directly access data layer"
    }
  ]
}
```

## Output Format

### JSON (NDJSON)

Default output format for tool integration:

```json
{"type":"match","lang":"csharp","path":"Web -> Data","capture":{"from_project":"MyApp.Web","to_project":"MyApp.Data","violation_type":"UnauthorizedDependency",...}}
{"type":"summary","tool":"dotnet-layer-check","message":"Found 3 violations..."}
```

### Text

Human-readable output with `--format text`:

```
Found 2 architecture violations:

1. MyApp.Web -> MyApp.Data
   Layer: Presentation -> Infrastructure
   Type: UnauthorizedDependency
   Reason: Layer 'Presentation' cannot depend on layer 'Infrastructure'

2. Orders.Feature -> Users.Feature
   Layer: Orders -> Users
   Type: SliceIsolationViolation
   Reason: Slice 'Orders' cannot depend on slice 'Users' (slice isolation enabled)
```

## Examples

See the `examples/` directory for:
- `clean-architecture.json` - Classic clean architecture setup
- `vertical-slices.yaml` - Feature-based vertical slices
- `custom-rules.json` - Custom dependency constraints

## Architecture Patterns

### Horizontal Layers

Best for traditional layered applications. Enforces dependency direction (outer layers can depend on inner, but not vice versa).

**Use when:**
- Building traditional enterprise applications
- Need clear separation of concerns
- Following DDD or Clean Architecture principles

### Vertical Slices

Best for feature-based modular architectures. Each slice is independent and self-contained.

**Use when:**
- Building modular monoliths
- Each feature should be isolated
- Want to prevent feature coupling
- Planning future microservices extraction

### Custom Rules

Maximum flexibility for unique architectural constraints.

**Use when:**
- Migration scenarios (blocking dependencies on legacy code)
- Specific organizational standards
- Complex multi-repository setups

## Pattern Matching

Patterns use glob-style wildcards:
- `*` matches any characters
- `?` matches single character
- `*.Domain` matches any project ending with `.Domain`
- `MyApp.*` matches any project starting with `MyApp.`

## Exit Codes

- `0` - Success (no violations, or violations found without `--strict`)
- `1` - Violations found in `--strict` mode
- Other - Configuration or parsing errors
