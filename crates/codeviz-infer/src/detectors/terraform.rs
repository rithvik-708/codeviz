//! Terraform: managed datastores, caches and queues declared as resources.
//!
//! Line-based, not a full HCL parser: a `resource "<type>" "<name>" {` line
//! and, for engines, the `engine` or `database_version` attribute inside the
//! block. Terraform is never run. A resource names a component of the system;
//! the profile merges it with the same technology found elsewhere (a driver
//! package, a compose image) instead of drawing it twice.

use codeviz_core::facts::Span;
use codeviz_core::repo::RepoIndex;
use codeviz_core::stack::{Signal, SignalKind};

use super::Detector;

pub struct TerraformDetector;

/// Scope of Terraform signals: no unit owns them.
pub const TF_SCOPE: &str = "terraform";

/// What a resource type declares; `None` tech means "read the engine".
const RESOURCES: &[(&str, SignalKind, Option<&str>)] = &[
    // AWS
    ("aws_db_instance", SignalKind::Datastore, None),
    ("aws_rds_cluster", SignalKind::Datastore, None),
    (
        "aws_dynamodb_table",
        SignalKind::Datastore,
        Some("DynamoDB"),
    ),
    (
        "aws_docdb_cluster",
        SignalKind::Datastore,
        Some("DocumentDB"),
    ),
    ("aws_elasticache_cluster", SignalKind::Cache, None),
    (
        "aws_elasticache_replication_group",
        SignalKind::Cache,
        Some("Redis"),
    ),
    ("aws_sqs_queue", SignalKind::Queue, Some("SQS")),
    ("aws_sns_topic", SignalKind::Queue, Some("SNS")),
    ("aws_msk_cluster", SignalKind::Queue, Some("Kafka")),
    ("aws_kinesis_stream", SignalKind::Queue, Some("Kinesis")),
    ("aws_mq_broker", SignalKind::Queue, None),
    (
        "aws_opensearch_domain",
        SignalKind::Datastore,
        Some("OpenSearch"),
    ),
    // Google Cloud
    ("google_sql_database_instance", SignalKind::Datastore, None),
    ("google_redis_instance", SignalKind::Cache, Some("Redis")),
    ("google_pubsub_topic", SignalKind::Queue, Some("Pub/Sub")),
    (
        "google_firestore_database",
        SignalKind::Datastore,
        Some("Firestore"),
    ),
    (
        "google_bigtable_instance",
        SignalKind::Datastore,
        Some("Bigtable"),
    ),
    (
        "google_spanner_instance",
        SignalKind::Datastore,
        Some("Spanner"),
    ),
    // Azure
    (
        "azurerm_postgresql_flexible_server",
        SignalKind::Datastore,
        Some("PostgreSQL"),
    ),
    (
        "azurerm_postgresql_server",
        SignalKind::Datastore,
        Some("PostgreSQL"),
    ),
    (
        "azurerm_mysql_flexible_server",
        SignalKind::Datastore,
        Some("MySQL"),
    ),
    (
        "azurerm_mssql_server",
        SignalKind::Datastore,
        Some("SQL Server"),
    ),
    (
        "azurerm_cosmosdb_account",
        SignalKind::Datastore,
        Some("Cosmos DB"),
    ),
    ("azurerm_redis_cache", SignalKind::Cache, Some("Redis")),
    (
        "azurerm_servicebus_namespace",
        SignalKind::Queue,
        Some("Service Bus"),
    ),
    (
        "azurerm_eventhub_namespace",
        SignalKind::Queue,
        Some("Event Hubs"),
    ),
];

/// Technology from an `engine = "..."` or `database_version = "..."` value.
fn engine_tech(engine: &str) -> Option<&'static str> {
    let e = engine.to_ascii_lowercase();
    Some(if e.contains("postgres") {
        "PostgreSQL"
    } else if e.contains("mysql") || e.contains("aurora") {
        "MySQL"
    } else if e.contains("mariadb") {
        "MariaDB"
    } else if e.contains("sqlserver") {
        "SQL Server"
    } else if e.contains("oracle") {
        "Oracle"
    } else if e.contains("redis") || e.contains("valkey") {
        "Redis"
    } else if e.contains("memcached") {
        "Memcached"
    } else if e.contains("rabbitmq") {
        "RabbitMQ"
    } else if e.contains("activemq") {
        "ActiveMQ"
    } else {
        return None;
    })
}

/// `resource "aws_db_instance" "main" {` → (`aws_db_instance`, `main`).
fn resource_header(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim_start().strip_prefix("resource")?;
    let mut parts = rest.split('"').filter(|p| !p.trim().is_empty());
    let ty = parts.next()?.trim();
    let name = parts.next()?.trim();
    (!ty.contains(' ') && !name.contains(' ') && !name.contains('{')).then_some((ty, name))
}

/// The value of `key = "value"` on a line, if it is that key.
fn attr<'l>(line: &'l str, key: &str) -> Option<&'l str> {
    let rest = line.trim_start().strip_prefix(key)?;
    let v = rest.trim_start().strip_prefix('=')?.trim();
    Some(v.trim_matches('"'))
}

impl Detector for TerraformDetector {
    fn name(&self) -> &'static str {
        "terraform"
    }

    fn detect(&self, index: &RepoIndex) -> Vec<Signal> {
        let mut out = Vec::new();
        for f in index.files_where(|f| f.name().ends_with(".tf")) {
            let Ok(text) = index.read_to_string(&f.path) else {
                continue;
            };
            let lines: Vec<&str> = text.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                let Some((ty, name)) = resource_header(line) else {
                    continue;
                };
                let Some((_, kind, fixed)) = RESOURCES.iter().find(|(t, _, _)| *t == ty) else {
                    continue;
                };
                // The block runs to the next top-level line.
                let block = lines[i + 1..]
                    .iter()
                    .take_while(|l| !l.starts_with('}') && !l.starts_with("resource"));
                let engine = block
                    .clone()
                    .find_map(|l| attr(l, "engine").or_else(|| attr(l, "database_version")))
                    .and_then(engine_tech);
                let tech = match (fixed, engine) {
                    (Some(t), _) => *t,
                    (None, Some(t)) => t,
                    // An instance without a recognizable engine.
                    (None, None) => match kind {
                        SignalKind::Cache => "Redis",
                        SignalKind::Queue => "Message broker",
                        _ => "SQL",
                    },
                };
                out.push(
                    Signal::new(*kind, tech, Span::line(&f.path, i as u32 + 1))
                        .detail(format!("{ty}.{name}"))
                        .scope(TF_SCOPE),
                );
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::testutil::{brief, repo};

    #[test]
    fn managed_stores_and_queues() {
        let tf = r#"provider "aws" {
  region = "eu-west-1"
}

resource "aws_db_instance" "orders" {
  identifier = "orders"
  engine     = "postgres"
  engine_version = "16.3"
}

resource "aws_elasticache_cluster" "sessions" {
  engine = "memcached"
}

resource "aws_sqs_queue" "emails" {
  name = "emails"
}

resource "aws_s3_bucket" "assets" {}

module "vpc" {
  source = "terraform-aws-modules/vpc/aws"
}

resource "google_sql_database_instance" "main" {
  database_version = "MYSQL_8_0"
}
"#;
        let (_d, idx) = repo(&[("infra/main.tf", tf)]);
        assert_eq!(
            brief(&TerraformDetector.detect(&idx)),
            vec![
                "datastore PostgreSQL [aws_db_instance.orders] @infra/main.tf:5",
                "cache Memcached [aws_elasticache_cluster.sessions] @infra/main.tf:11",
                "queue SQS [aws_sqs_queue.emails] @infra/main.tf:15",
                "datastore MySQL [google_sql_database_instance.main] @infra/main.tf:25",
            ]
        );
    }
}
