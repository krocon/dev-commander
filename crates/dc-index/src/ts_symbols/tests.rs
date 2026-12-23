use super::extract_symbols_treesitter;
use crate::parser::{detect_language, extract_imports, extract_symbols};

#[test]
fn indexes_python_classes_functions_decorators_assignments_and_imports() {
    let src = r#"import os
import numpy as np
from pathlib import Path
from typing import List as PyList

MAX_RETRIES = 3
default_timeout = 30
type UserId = int

@dataclass
class UserRepo:
    @staticmethod
    def create(name: str) -> "UserRepo":
        return UserRepo()

    async def fetch_user(self, uid: UserId) -> dict:
        return {}

@app.get("/health")
async def health_check() -> bool:
    return True

def _internal_helper() -> None:
    pass
"#;
    let symbols =
        extract_symbols_treesitter("app/users.py", "python", src).expect("python symbols");
    let has = |name: &str, kind: &str, container: Option<&str>| {
        symbols
            .iter()
            .any(|s| s.name == name && s.kind == kind && s.container.as_deref() == container)
    };

    assert!(has("os", "import", None), "missing import os: {symbols:?}");
    assert!(
        has("np", "import", None),
        "missing aliased import np: {symbols:?}"
    );
    assert!(
        has("Path", "import", Some("pathlib")),
        "missing from import Path: {symbols:?}"
    );
    assert!(
        has("PyList", "import", Some("typing")),
        "missing aliased from import: {symbols:?}"
    );
    assert!(
        has("MAX_RETRIES", "const", None),
        "missing MAX_RETRIES const: {symbols:?}"
    );
    assert!(
        has("default_timeout", "variable", None),
        "missing default_timeout var: {symbols:?}"
    );
    assert!(
        has("UserId", "type", None),
        "missing type alias UserId: {symbols:?}"
    );
    assert!(
        has("UserRepo", "class", None),
        "missing class UserRepo: {symbols:?}"
    );
    assert!(
        has("create", "method", Some("UserRepo")),
        "missing decorated method create: {symbols:?}"
    );
    assert!(
        has("fetch_user", "method", Some("UserRepo")),
        "missing async method fetch_user: {symbols:?}"
    );
    assert!(
        has("health_check", "function", None),
        "missing decorated async fn health_check: {symbols:?}"
    );
    let internal = symbols
        .iter()
        .find(|s| s.name == "_internal_helper" && s.kind == "function")
        .expect("_internal_helper");
    assert!(!internal.exported);
}

#[test]
fn indexes_java_packages_types_records_annotations_methods_constructors_fields_and_imports() {
    assert_eq!(detect_language("src/main/java/com/acme/App.java"), "java");

    let src = r#"package com.acme.app;

import java.util.List;
import static java.util.Objects.requireNonNull;

public @interface Audited {
    String owner() default "core";
}

public interface Repository<T> {
    T findById(long id);
}

public enum Role {
    ADMIN,
    USER;
    public boolean isAdmin() { return this == ADMIN; }
}

public record UserDto(long id, String name) {
    public UserDto {
        requireNonNull(name);
    }
}

public class UserService {
    private final List<UserDto> cache;

    public UserService(List<UserDto> cache) {
        this.cache = cache;
    }

    public UserDto lookup(long id) {
        return cache.get((int) id);
    }
}
"#;

    let symbols = extract_symbols_treesitter("src/UserService.java", "java", src)
        .expect("java treesitter symbols");
    let has = |name: &str, kind: &str, container: Option<&str>| {
        symbols
            .iter()
            .any(|s| s.name == name && s.kind == kind && s.container.as_deref() == container)
    };

    assert!(has("com.acme.app", "package", None));
    assert!(has("Audited", "annotation", None));
    assert!(has("Repository", "interface", None));
    assert!(has("findById", "method", Some("Repository")));
    assert!(has("Role", "enum", None));
    assert!(has("isAdmin", "method", Some("Role")));
    assert!(has("UserDto", "record", None));
    assert!(has("UserDto", "constructor", Some("UserDto")));
    assert!(has("UserService", "class", None));
    assert!(has("cache", "field", Some("UserService")));
    assert!(has("UserService", "constructor", Some("UserService")));
    assert!(has("lookup", "method", Some("UserService")));

    let imports = extract_imports("src/UserService.java", "java", src);
    assert_eq!(imports.len(), 2);
    assert_eq!(imports[0].specifier, "java.util.List");
    assert_eq!(imports[0].kind, "import");
    assert_eq!(imports[1].specifier, "java.util.Objects.requireNonNull");
    assert_eq!(imports[1].kind, "import-static");
}

#[test]
fn extracts_symbols_generically_via_outline_scm_for_wasm_language_packs() {
    let cases: &[(&str, &str, &[&str])] = &[
        (
            "cmd/server/main.go",
            "package main\ntype Server struct { Port int }\nfunc StartServer(s Server) {}\n",
            &["Server", "StartServer"],
        ),
        (
            "app/Service.php",
            "<?php\nnamespace App;\nclass PaymentService {\n  public function charge(): void {}\n}\n",
            &["PaymentService", "charge"],
        ),
        (
            "lib/billing.rb",
            "module Billing\n  class Ledger\n    def balance\n      0\n    end\n  end\nend\n",
            &["Billing", "Ledger", "balance"],
        ),
        (
            "src/Engine.kt",
            "package acme\nclass Engine {\n  fun boot() {}\n}\n",
            &["Engine", "boot"],
        ),
        (
            "include/widget.cpp",
            "namespace ui { class Widget { void render() {} }; }\n",
            &["Widget", "render"],
        ),
        (
            "src/Worker.cs",
            "namespace App { public class Worker { public void Execute() {} } }\n",
            &["Worker", "Execute"],
        ),
        (
            "schema/api.proto",
            "syntax = \"proto3\";\npackage acme.v1;\nmessage Order { string id = 1; }\nservice OrderApi { rpc GetOrder (Order) returns (Order); }\n",
            &["Order", "OrderApi", "GetOrder"],
        ),
        (
            "infra/main.tf",
            "resource \"aws_s3_bucket\" \"data\" {\n  bucket = \"acme\"\n}\n",
            &["resource", "bucket"],
        ),
        (
            "src/math.zig",
            "pub fn multiply(a: i32, b: i32) i32 { return a * b; }\n",
            &["multiply"],
        ),
        (
            "scripts/init.lua",
            "local function setup_env()\n  return true\nend\n",
            &["setup_env"],
        ),
    ];

    for &(rel_path, source, expected_names) in cases {
        let lang = detect_language(rel_path);
        let symbols = extract_symbols(rel_path, lang, source);
        for expected in expected_names {
            assert!(
                symbols.iter().any(|s| s.name == *expected),
                "expected symbol '{expected}' in {rel_path} (lang={lang}), got: {:?}",
                symbols.iter().map(|s| &s.name).collect::<Vec<_>>()
            );
        }
    }
}
