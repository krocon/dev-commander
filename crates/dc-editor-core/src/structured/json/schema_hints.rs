use super::*;

pub(super) fn hint(
    key: &str,
    value_type: &str,
    description: &str,
    insert_snippet: &str,
) -> JsonSchemaHint {
    JsonSchemaHint {
        key: key.to_string(),
        value_type: value_type.to_string(),
        description: description.to_string(),
        insert_snippet: insert_snippet.to_string(),
    }
}

/// Returns built-in JSON Schema completion hints for `package.json`, `tsconfig.json`, and `tauri.conf.json`.
pub fn json_schema_hints(file_name: &str, path_prefix: &str) -> Vec<JsonSchemaHint> {
    let base = file_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(file_name)
        .to_ascii_lowercase();
    let prefix = path_prefix.trim();

    if base == "package.json" {
        if prefix == "$.scripts" || prefix == "scripts" {
            return vec![
                hint(
                    "dev",
                    "string",
                    "Start local development server",
                    "\"dev\": \"vite\"",
                ),
                hint(
                    "build",
                    "string",
                    "Build production bundle",
                    "\"build\": \"tsc && vite build\"",
                ),
                hint(
                    "test",
                    "string",
                    "Run test suite",
                    "\"test\": \"vitest run\"",
                ),
                hint("lint", "string", "Run linter", "\"lint\": \"eslint .\""),
            ];
        }
        return vec![
            hint(
                "name",
                "string",
                "Package name in npm registry",
                "\"name\": \"my-app\"",
            ),
            hint(
                "version",
                "string",
                "Semantic version (semver)",
                "\"version\": \"0.1.0\"",
            ),
            hint(
                "private",
                "boolean",
                "Prevent accidental npm publish",
                "\"private\": true",
            ),
            hint(
                "type",
                "\"module\" | \"commonjs\"",
                "Module resolution format",
                "\"type\": \"module\"",
            ),
            hint(
                "scripts",
                "object",
                "Lifecycle & custom pnpm/npm scripts",
                "\"scripts\": {\n  \"build\": \"\"\n}",
            ),
            hint(
                "dependencies",
                "object",
                "Production runtime dependencies",
                "\"dependencies\": {}",
            ),
            hint(
                "devDependencies",
                "object",
                "Development & build dependencies",
                "\"devDependencies\": {}",
            ),
            hint(
                "exports",
                "object",
                "Package subpath exports map",
                "\"exports\": {\n  \".\": \"./src/index.ts\"\n}",
            ),
            hint(
                "engines",
                "object",
                "Supported Node/pnpm version ranges",
                "\"engines\": {\n  \"node\": \">=22.0.0\"\n}",
            ),
        ];
    }

    if base == "tsconfig.json" || base.starts_with("tsconfig.") && base.ends_with(".json") {
        if prefix == "$.compilerOptions" || prefix == "compilerOptions" {
            return vec![
                hint(
                    "strict",
                    "boolean",
                    "Enable all strict type-checking options",
                    "\"strict\": true",
                ),
                hint(
                    "target",
                    "string",
                    "ECMAScript target version",
                    "\"target\": \"ES2022\"",
                ),
                hint(
                    "module",
                    "string",
                    "Module code generation strategy",
                    "\"module\": \"preserve\"",
                ),
                hint(
                    "moduleResolution",
                    "string",
                    "Module resolution strategy",
                    "\"moduleResolution\": \"bundler\"",
                ),
                hint(
                    "noImplicitReturns",
                    "boolean",
                    "Report error when not all code paths return a value",
                    "\"noImplicitReturns\": true",
                ),
                hint(
                    "skipLibCheck",
                    "boolean",
                    "Skip type checking of declaration files",
                    "\"skipLibCheck\": true",
                ),
                hint(
                    "paths",
                    "object",
                    "Path mapping entries for module imports",
                    "\"paths\": {}",
                ),
            ];
        }
        return vec![
            hint(
                "extends",
                "string",
                "Base tsconfig path to inherit",
                "\"extends\": \"./tsconfig.base.json\"",
            ),
            hint(
                "compilerOptions",
                "object",
                "TypeScript compiler flags",
                "\"compilerOptions\": {\n  \"strict\": true\n}",
            ),
            hint(
                "include",
                "string[]",
                "Glob patterns of files to include",
                "\"include\": [\"src/**/*.ts\"]",
            ),
            hint(
                "exclude",
                "string[]",
                "Glob patterns of files to exclude",
                "\"exclude\": [\"dist\", \"node_modules\"]",
            ),
            hint(
                "references",
                "object[]",
                "Project references for composite builds",
                "\"references\": []",
            ),
        ];
    }

    if base == "tauri.conf.json" {
        if prefix == "$.app" || prefix == "app" {
            return vec![
                hint(
                    "windows",
                    "object[]",
                    "Window definitions created at startup",
                    "\"windows\": [\n  {\n    \"title\": \"App\",\n    \"width\": 1280,\n    \"height\": 800\n  }\n]",
                ),
                hint(
                    "security",
                    "object",
                    "CSP and asset protocol security settings",
                    "\"security\": {\n  \"csp\": null\n}",
                ),
                hint(
                    "withGlobalTauri",
                    "boolean",
                    "Expose window.__TAURI__ global",
                    "\"withGlobalTauri\": false",
                ),
            ];
        }
        if prefix == "$.build" || prefix == "build" {
            return vec![
                hint(
                    "beforeDevCommand",
                    "string",
                    "Command run before tauri dev",
                    "\"beforeDevCommand\": \"pnpm start\"",
                ),
                hint(
                    "beforeBuildCommand",
                    "string",
                    "Command run before tauri build",
                    "\"beforeBuildCommand\": \"pnpm build\"",
                ),
                hint(
                    "devUrl",
                    "string",
                    "Frontend dev server URL",
                    "\"devUrl\": \"http://localhost:1460\"",
                ),
                hint(
                    "frontendDist",
                    "string",
                    "Relative path to compiled frontend assets",
                    "\"frontendDist\": \"../dist/ide/browser\"",
                ),
            ];
        }
        return vec![
            hint(
                "$schema",
                "string",
                "Tauri 2 JSON schema URL",
                "\"$schema\": \"https://schema.tauri.app/config/2\"",
            ),
            hint(
                "productName",
                "string",
                "Application display name",
                "\"productName\": \"Dev Commander\"",
            ),
            hint(
                "version",
                "string",
                "Application version",
                "\"version\": \"0.1.0\"",
            ),
            hint(
                "identifier",
                "string",
                "Reverse-DNS bundle identifier",
                "\"identifier\": \"com.krocon.dev-commander\"",
            ),
            hint(
                "build",
                "object",
                "Frontend build & dev server configuration",
                "\"build\": {}",
            ),
            hint(
                "app",
                "object",
                "Desktop windows & security settings",
                "\"app\": {}",
            ),
            hint(
                "bundle",
                "object",
                "Installer packaging options (DMG, MSI, AppImage)",
                "\"bundle\": {\n  \"active\": true\n}",
            ),
        ];
    }

    Vec::new()
}
