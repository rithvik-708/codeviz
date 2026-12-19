//! `pom.xml` and `build.gradle(.kts)`.

use codeviz_core::facts::Span;
use codeviz_core::repo::RepoIndex;
use codeviz_core::stack::{Signal, SignalKind};
use quick_xml::Reader;
use quick_xml::events::Event;

use super::node::{dir_name, join};
use super::{Detector, dir_scope, language_signal, package_signals, unit_detail};
use crate::catalog::Eco;
use crate::lines::line_of_offset;

pub struct JvmDetector;

#[derive(Debug, Default, PartialEq)]
pub struct Pom {
    pub artifact_id: Option<(String, u32)>,
    pub packaging: Option<String>,
    pub has_modules: bool,
    /// `(artifactId, line)` of each dependency.
    pub dependencies: Vec<(String, u32)>,
}

/// Pull the artifact id, packaging, modules and dependencies out of a POM.
pub fn parse_pom(text: &str) -> Option<Pom> {
    let mut reader = Reader::from_str(text);
    let mut path: Vec<String> = Vec::new();
    let mut pom = Pom::default();
    loop {
        let pos = reader.buffer_position() as usize;
        match reader.read_event().ok()? {
            Event::Start(e) => {
                path.push(e.local_name().as_ref().to_string());
                if path.last().map(String::as_str) == Some("module") {
                    pom.has_modules = true;
                }
            }
            Event::End(_) => {
                path.pop();
            }
            Event::Text(t) => {
                let value = t
                    .xml_content(quick_xml::XmlVersion::Implicit1_0)
                    .trim()
                    .to_string();
                if value.is_empty() {
                    continue;
                }
                let p: Vec<&str> = path.iter().map(String::as_str).collect();
                let line = line_of_offset(text, pos);
                match p.as_slice() {
                    ["project", "artifactId"] => pom.artifact_id = Some((value, line)),
                    ["project", "packaging"] => pom.packaging = Some(value),
                    ["project", "dependencies", "dependency", "artifactId"] => {
                        pom.dependencies.push((value, line));
                    }
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Some(pom)
}

/// `(artifact, line)` pairs from Gradle dependency declarations, plus whether
/// the Spring Boot plugin is applied (and on which line).
pub fn parse_gradle(text: &str) -> (Vec<(String, u32)>, Option<u32>) {
    const CONFIGS: &[&str] = &[
        "implementation",
        "api",
        "compileOnly",
        "runtimeOnly",
        "kapt",
        "annotationProcessor",
    ];
    let mut deps = Vec::new();
    let mut spring_plugin = None;
    for (i, raw) in text.lines().enumerate() {
        let line_no = i as u32 + 1;
        let l = raw.trim();
        if l.contains("org.springframework.boot") && (l.starts_with("id") || l.contains("plugin")) {
            spring_plugin.get_or_insert(line_no);
        }
        if !CONFIGS.iter().any(|c| l.starts_with(c)) {
            continue;
        }
        // The first quoted string holds `group:artifact[:version]`.
        let Some(start) = l.find(['"', '\'']) else {
            continue;
        };
        let rest = &l[start + 1..];
        let Some(end) = rest.find(['"', '\'']) else {
            continue;
        };
        let coord = &rest[..end];
        let mut parts = coord.split(':');
        if let (Some(_group), Some(artifact)) = (parts.next(), parts.next()) {
            deps.push((artifact.to_string(), line_no));
        }
    }
    (deps, spring_plugin)
}

/// `rootProject.name = "billing"` in a Gradle settings file.
fn root_project_name(settings: &str) -> Option<String> {
    settings.lines().find_map(|l| {
        let rest = l.trim().strip_prefix("rootProject.name")?;
        let v = rest.trim_start().strip_prefix('=')?.trim();
        let v = v.trim_matches(|c| c == '"' || c == '\'');
        (!v.is_empty()).then(|| v.to_string())
    })
}

fn kotlin_dir(index: &RepoIndex, dir: &str) -> bool {
    let prefix = join(dir, "src/main/kotlin/");
    index.files.iter().any(|f| f.path.starts_with(&prefix))
}

fn has_main(index: &RepoIndex, dir: &str) -> bool {
    let prefix = join(dir, "src/main/");
    index.files.iter().any(|f| {
        f.path.starts_with(&prefix)
            && (f.name().ends_with("Application.java")
                || f.name().ends_with("Application.kt")
                || f.name() == "Main.kt"
                || f.name() == "Main.java")
    })
}

impl Detector for JvmDetector {
    fn name(&self) -> &'static str {
        "jvm"
    }

    fn detect(&self, index: &RepoIndex) -> Vec<Signal> {
        let mut out = Vec::new();
        for f in index
            .files_where(|f| matches!(f.name(), "pom.xml" | "build.gradle" | "build.gradle.kts"))
        {
            let Ok(text) = index.read_to_string(&f.path) else {
                continue;
            };
            let dir = f.dir();
            let scope = dir_scope(dir);
            let lang = if f.name().ends_with(".kts") || kotlin_dir(index, dir) {
                "Kotlin"
            } else {
                "Java"
            };
            let entry = if has_main(index, dir) {
                unit_detail::APP
            } else {
                unit_detail::PACKAGE
            };

            if f.name() == "pom.xml" {
                let Some(pom) = parse_pom(&text) else {
                    continue;
                };
                let (name, line) = pom
                    .artifact_id
                    .clone()
                    .unwrap_or_else(|| (dir_name(dir, &index.name), 1));
                let detail = if pom.has_modules || pom.packaging.as_deref() == Some("pom") {
                    unit_detail::WORKSPACE
                } else {
                    entry
                };
                out.push(
                    Signal::new(SignalKind::Unit, name, Span::line(&f.path, line))
                        .detail(detail)
                        .scope(&scope),
                );
                out.push(language_signal(lang, &f.path, &scope));
                for (dep, line) in &pom.dependencies {
                    out.extend(package_signals(Eco::Maven, dep, &f.path, *line, &scope));
                }
            } else {
                let (deps, spring) = parse_gradle(&text);
                let settings = ["settings.gradle", "settings.gradle.kts"]
                    .iter()
                    .filter_map(|s| index.read_to_string(&join(dir, s)).ok())
                    .next();
                let multi =
                    settings.as_deref().is_some_and(|s| s.contains("include")) && deps.is_empty();
                let name = settings
                    .as_deref()
                    .and_then(root_project_name)
                    .unwrap_or_else(|| dir_name(dir, &index.name));
                out.push(
                    Signal::new(SignalKind::Unit, name, Span::line(&f.path, 1))
                        .detail(if multi { unit_detail::WORKSPACE } else { entry })
                        .scope(&scope),
                );
                out.push(language_signal(lang, &f.path, &scope));
                let mut has_boot_web = false;
                for (dep, line) in &deps {
                    let sigs = package_signals(Eco::Maven, dep, &f.path, *line, &scope);
                    has_boot_web |= sigs.iter().any(|s| s.kind == SignalKind::Framework);
                    out.extend(sigs);
                }
                if let (Some(line), false) = (spring, has_boot_web) {
                    out.push(
                        Signal::new(
                            SignalKind::Framework,
                            "Spring Boot",
                            Span::line(&f.path, line),
                        )
                        .detail("org.springframework.boot")
                        .scope(&scope)
                        .confidence(0.7),
                    );
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::testutil::{brief, repo};

    const POM: &str = r#"<?xml version="1.0"?>
<project>
  <modelVersion>4.0.0</modelVersion>
  <artifactId>orders</artifactId>
  <dependencies>
    <dependency>
      <groupId>org.springframework.boot</groupId>
      <artifactId>spring-boot-starter-web</artifactId>
    </dependency>
    <dependency>
      <groupId>org.postgresql</groupId>
      <artifactId>postgresql</artifactId>
    </dependency>
  </dependencies>
  <build><plugins><plugin><artifactId>spring-boot-maven-plugin</artifactId></plugin></plugins></build>
</project>
"#;

    #[test]
    fn maven_spring() {
        let (_d, idx) = repo(&[
            ("pom.xml", POM),
            (
                "src/main/java/acme/OrdersApplication.java",
                "class OrdersApplication {}\n",
            ),
        ]);
        let s = JvmDetector.detect(&idx);
        assert_eq!(
            brief(&s),
            vec![
                "unit orders [app] @pom.xml:4",
                "language Java @pom.xml:1",
                "framework Spring Boot [spring-boot-starter-web] @pom.xml:8",
                "datastore PostgreSQL [postgresql] @pom.xml:12",
            ]
        );
    }

    #[test]
    fn gradle_kotlin() {
        let (_d, idx) = repo(&[(
            "billing/build.gradle.kts",
            "plugins {\n    id(\"org.springframework.boot\") version \"3.3.0\"\n}\ndependencies {\n    implementation(\"org.springframework.kafka:spring-kafka\")\n    implementation(\"org.springframework.boot:spring-boot-starter-data-redis\")\n}\n",
        )]);
        let s = JvmDetector.detect(&idx);
        assert_eq!(
            brief(&s),
            vec![
                "unit billing [package] @billing/build.gradle.kts:1",
                "language Kotlin @billing/build.gradle.kts:1",
                "queue Kafka [spring-kafka] @billing/build.gradle.kts:5",
                "cache Redis [spring-boot-starter-data-redis] @billing/build.gradle.kts:6",
                "framework Spring Boot [org.springframework.boot] @billing/build.gradle.kts:2",
            ]
        );
    }

    #[test]
    fn malformed_pom_is_skipped() {
        assert!(parse_pom("<project><artifactId>x</project>").is_none());
    }
}
