//! What known packages, images, env vars and hosts mean.

use codeviz_core::stack::{ComponentKind, SignalKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eco {
    Npm,
    PyPi,
    Cargo,
    Go,
    Maven,
}

/// One meaning of a package: a signal kind, a technology name and a confidence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TechHit {
    pub kind: SignalKind,
    pub name: &'static str,
    pub confidence: f32,
}

use SignalKind::{Cache, Datastore, ExternalService, Framework, Orm, Queue};

const HIGH: f32 = 0.9;
const LOW: f32 = 0.5;

/// (ecosystem, package or prefix ending in `*`, kind, tech, confidence)
const PACKAGES: &[(Eco, &str, SignalKind, &str, f32)] = &[
    // npm
    (Eco::Npm, "express", Framework, "Express", HIGH),
    (Eco::Npm, "@nestjs/core", Framework, "NestJS", HIGH),
    (Eco::Npm, "fastify", Framework, "Fastify", HIGH),
    (Eco::Npm, "koa", Framework, "Koa", HIGH),
    (Eco::Npm, "hono", Framework, "Hono", HIGH),
    (Eco::Npm, "next", Framework, "Next.js", HIGH),
    (Eco::Npm, "nuxt", Framework, "Nuxt", HIGH),
    (Eco::Npm, "@remix-run/react", Framework, "Remix", HIGH),
    (Eco::Npm, "@sveltejs/kit", Framework, "SvelteKit", HIGH),
    (Eco::Npm, "@angular/core", Framework, "Angular", HIGH),
    (Eco::Npm, "react", Framework, "React", HIGH),
    (Eco::Npm, "vue", Framework, "Vue", HIGH),
    (Eco::Npm, "svelte", Framework, "Svelte", HIGH),
    (Eco::Npm, "prisma", Orm, "Prisma", HIGH),
    (Eco::Npm, "@prisma/client", Orm, "Prisma", HIGH),
    (Eco::Npm, "typeorm", Orm, "TypeORM", HIGH),
    (Eco::Npm, "drizzle-orm", Orm, "Drizzle", HIGH),
    (Eco::Npm, "sequelize", Orm, "Sequelize", HIGH),
    (Eco::Npm, "mongoose", Orm, "Mongoose", HIGH),
    (Eco::Npm, "mongoose", Datastore, "MongoDB", HIGH),
    (Eco::Npm, "mongodb", Datastore, "MongoDB", HIGH),
    (Eco::Npm, "pg", Datastore, "PostgreSQL", HIGH),
    (Eco::Npm, "postgres", Datastore, "PostgreSQL", HIGH),
    (Eco::Npm, "mysql2", Datastore, "MySQL", HIGH),
    (Eco::Npm, "mysql", Datastore, "MySQL", HIGH),
    (Eco::Npm, "better-sqlite3", Datastore, "SQLite", HIGH),
    (Eco::Npm, "sqlite3", Datastore, "SQLite", HIGH),
    (Eco::Npm, "redis", Cache, "Redis", HIGH),
    (Eco::Npm, "ioredis", Cache, "Redis", HIGH),
    (Eco::Npm, "kafkajs", Queue, "Kafka", HIGH),
    (Eco::Npm, "amqplib", Queue, "RabbitMQ", HIGH),
    (Eco::Npm, "bullmq", Queue, "BullMQ", HIGH),
    (Eco::Npm, "bull", Queue, "BullMQ", HIGH),
    (Eco::Npm, "nats", Queue, "NATS", HIGH),
    (Eco::Npm, "@aws-sdk/client-sqs", Queue, "AWS SQS", HIGH),
    (
        Eco::Npm,
        "@aws-sdk/client-s3",
        ExternalService,
        "AWS S3",
        HIGH,
    ),
    (Eco::Npm, "aws-sdk", ExternalService, "AWS", LOW),
    (Eco::Npm, "stripe", ExternalService, "Stripe", HIGH),
    (Eco::Npm, "openai", ExternalService, "OpenAI", HIGH),
    (
        Eco::Npm,
        "@anthropic-ai/sdk",
        ExternalService,
        "Anthropic",
        HIGH,
    ),
    (Eco::Npm, "twilio", ExternalService, "Twilio", HIGH),
    (
        Eco::Npm,
        "@sendgrid/mail",
        ExternalService,
        "SendGrid",
        HIGH,
    ),
    (Eco::Npm, "resend", ExternalService, "Resend", HIGH),
    (
        Eco::Npm,
        "@supabase/supabase-js",
        ExternalService,
        "Supabase",
        HIGH,
    ),
    (
        Eco::Npm,
        "firebase-admin",
        ExternalService,
        "Firebase",
        HIGH,
    ),
    (Eco::Npm, "firebase", ExternalService, "Firebase", HIGH),
    // PyPI
    (Eco::PyPi, "fastapi", Framework, "FastAPI", HIGH),
    (Eco::PyPi, "django", Framework, "Django", HIGH),
    (Eco::PyPi, "flask", Framework, "Flask", HIGH),
    (Eco::PyPi, "celery", Framework, "Celery", HIGH),
    (Eco::PyPi, "sqlalchemy", Orm, "SQLAlchemy", HIGH),
    (Eco::PyPi, "sqlmodel", Orm, "SQLModel", HIGH),
    (Eco::PyPi, "tortoise-orm", Orm, "Tortoise ORM", HIGH),
    (Eco::PyPi, "peewee", Orm, "Peewee", HIGH),
    (Eco::PyPi, "psycopg", Datastore, "PostgreSQL", HIGH),
    (Eco::PyPi, "psycopg2", Datastore, "PostgreSQL", HIGH),
    (Eco::PyPi, "psycopg2-binary", Datastore, "PostgreSQL", HIGH),
    (Eco::PyPi, "asyncpg", Datastore, "PostgreSQL", HIGH),
    (Eco::PyPi, "pymysql", Datastore, "MySQL", HIGH),
    (Eco::PyPi, "mysqlclient", Datastore, "MySQL", HIGH),
    (Eco::PyPi, "aiomysql", Datastore, "MySQL", HIGH),
    (Eco::PyPi, "pymongo", Datastore, "MongoDB", HIGH),
    (Eco::PyPi, "motor", Datastore, "MongoDB", HIGH),
    (Eco::PyPi, "elasticsearch", Datastore, "Elasticsearch", HIGH),
    (Eco::PyPi, "redis", Cache, "Redis", HIGH),
    (Eco::PyPi, "kafka-python", Queue, "Kafka", HIGH),
    (Eco::PyPi, "confluent-kafka", Queue, "Kafka", HIGH),
    (Eco::PyPi, "aiokafka", Queue, "Kafka", HIGH),
    (Eco::PyPi, "pika", Queue, "RabbitMQ", HIGH),
    (Eco::PyPi, "aio-pika", Queue, "RabbitMQ", HIGH),
    (Eco::PyPi, "nats-py", Queue, "NATS", HIGH),
    (
        Eco::PyPi,
        "google-cloud-pubsub",
        Queue,
        "Google Pub/Sub",
        HIGH,
    ),
    (Eco::PyPi, "boto3", ExternalService, "AWS", LOW),
    (Eco::PyPi, "stripe", ExternalService, "Stripe", HIGH),
    (Eco::PyPi, "openai", ExternalService, "OpenAI", HIGH),
    (Eco::PyPi, "anthropic", ExternalService, "Anthropic", HIGH),
    (Eco::PyPi, "twilio", ExternalService, "Twilio", HIGH),
    (Eco::PyPi, "sendgrid", ExternalService, "SendGrid", HIGH),
    // Cargo
    (Eco::Cargo, "axum", Framework, "Axum", HIGH),
    (Eco::Cargo, "actix-web", Framework, "Actix Web", HIGH),
    (Eco::Cargo, "rocket", Framework, "Rocket", HIGH),
    (Eco::Cargo, "warp", Framework, "Warp", HIGH),
    (Eco::Cargo, "tonic", Framework, "Tonic (gRPC)", HIGH),
    (Eco::Cargo, "sqlx", Orm, "SQLx", HIGH),
    (Eco::Cargo, "diesel", Orm, "Diesel", HIGH),
    (Eco::Cargo, "sea-orm", Orm, "SeaORM", HIGH),
    (Eco::Cargo, "tokio-postgres", Datastore, "PostgreSQL", HIGH),
    (Eco::Cargo, "postgres", Datastore, "PostgreSQL", HIGH),
    (Eco::Cargo, "mysql_async", Datastore, "MySQL", HIGH),
    (Eco::Cargo, "rusqlite", Datastore, "SQLite", HIGH),
    (Eco::Cargo, "mongodb", Datastore, "MongoDB", HIGH),
    (Eco::Cargo, "redis", Cache, "Redis", HIGH),
    (Eco::Cargo, "deadpool-redis", Cache, "Redis", HIGH),
    (Eco::Cargo, "rdkafka", Queue, "Kafka", HIGH),
    (Eco::Cargo, "async-nats", Queue, "NATS", HIGH),
    (Eco::Cargo, "lapin", Queue, "RabbitMQ", HIGH),
    (Eco::Cargo, "aws-sdk-sqs", Queue, "AWS SQS", HIGH),
    (Eco::Cargo, "aws-sdk-s3", ExternalService, "AWS S3", HIGH),
    (Eco::Cargo, "async-stripe", ExternalService, "Stripe", HIGH),
    (Eco::Cargo, "async-openai", ExternalService, "OpenAI", HIGH),
    // Go modules (prefix match)
    (Eco::Go, "github.com/gin-gonic/gin*", Framework, "Gin", HIGH),
    (
        Eco::Go,
        "github.com/labstack/echo*",
        Framework,
        "Echo",
        HIGH,
    ),
    (Eco::Go, "github.com/go-chi/chi*", Framework, "Chi", HIGH),
    (
        Eco::Go,
        "github.com/gofiber/fiber*",
        Framework,
        "Fiber",
        HIGH,
    ),
    (Eco::Go, "google.golang.org/grpc*", Framework, "gRPC", HIGH),
    (Eco::Go, "gorm.io/gorm*", Orm, "GORM", HIGH),
    (
        Eco::Go,
        "gorm.io/driver/postgres*",
        Datastore,
        "PostgreSQL",
        HIGH,
    ),
    (Eco::Go, "gorm.io/driver/mysql*", Datastore, "MySQL", HIGH),
    (Eco::Go, "gorm.io/driver/sqlite*", Datastore, "SQLite", HIGH),
    (
        Eco::Go,
        "github.com/jackc/pgx*",
        Datastore,
        "PostgreSQL",
        HIGH,
    ),
    (Eco::Go, "github.com/lib/pq*", Datastore, "PostgreSQL", HIGH),
    (
        Eco::Go,
        "github.com/go-sql-driver/mysql*",
        Datastore,
        "MySQL",
        HIGH,
    ),
    (
        Eco::Go,
        "go.mongodb.org/mongo-driver*",
        Datastore,
        "MongoDB",
        HIGH,
    ),
    (Eco::Go, "github.com/redis/go-redis*", Cache, "Redis", HIGH),
    (Eco::Go, "github.com/go-redis/redis*", Cache, "Redis", HIGH),
    (Eco::Go, "github.com/IBM/sarama*", Queue, "Kafka", HIGH),
    (Eco::Go, "github.com/Shopify/sarama*", Queue, "Kafka", HIGH),
    (
        Eco::Go,
        "github.com/segmentio/kafka-go*",
        Queue,
        "Kafka",
        HIGH,
    ),
    (
        Eco::Go,
        "github.com/confluentinc/confluent-kafka-go*",
        Queue,
        "Kafka",
        HIGH,
    ),
    (Eco::Go, "github.com/nats-io/nats.go*", Queue, "NATS", HIGH),
    (
        Eco::Go,
        "github.com/rabbitmq/amqp091-go*",
        Queue,
        "RabbitMQ",
        HIGH,
    ),
    (
        Eco::Go,
        "github.com/streadway/amqp*",
        Queue,
        "RabbitMQ",
        HIGH,
    ),
    (
        Eco::Go,
        "github.com/aws/aws-sdk-go-v2/service/sqs*",
        Queue,
        "AWS SQS",
        HIGH,
    ),
    (
        Eco::Go,
        "github.com/aws/aws-sdk-go-v2/service/s3*",
        ExternalService,
        "AWS S3",
        HIGH,
    ),
    (
        Eco::Go,
        "github.com/stripe/stripe-go*",
        ExternalService,
        "Stripe",
        HIGH,
    ),
    // Maven / Gradle artifact ids
    (
        Eco::Maven,
        "spring-boot-starter-web",
        Framework,
        "Spring Boot",
        HIGH,
    ),
    (
        Eco::Maven,
        "spring-boot-starter-webflux",
        Framework,
        "Spring WebFlux",
        HIGH,
    ),
    (Eco::Maven, "ktor-server-core*", Framework, "Ktor", HIGH),
    (
        Eco::Maven,
        "spring-boot-starter-data-jpa",
        Orm,
        "Spring Data JPA",
        HIGH,
    ),
    (Eco::Maven, "hibernate-core", Orm, "Hibernate", HIGH),
    (Eco::Maven, "exposed-core", Orm, "Exposed", HIGH),
    (Eco::Maven, "postgresql", Datastore, "PostgreSQL", HIGH),
    (Eco::Maven, "mysql-connector-j", Datastore, "MySQL", HIGH),
    (Eco::Maven, "mysql-connector-java", Datastore, "MySQL", HIGH),
    (
        Eco::Maven,
        "spring-boot-starter-data-mongodb",
        Datastore,
        "MongoDB",
        HIGH,
    ),
    (
        Eco::Maven,
        "spring-boot-starter-data-redis",
        Cache,
        "Redis",
        HIGH,
    ),
    (Eco::Maven, "jedis", Cache, "Redis", HIGH),
    (Eco::Maven, "lettuce-core", Cache, "Redis", HIGH),
    (Eco::Maven, "spring-kafka", Queue, "Kafka", HIGH),
    (Eco::Maven, "kafka-clients", Queue, "Kafka", HIGH),
    (
        Eco::Maven,
        "spring-boot-starter-amqp",
        Queue,
        "RabbitMQ",
        HIGH,
    ),
    (Eco::Maven, "stripe-java", ExternalService, "Stripe", HIGH),
    (Eco::Maven, "s3", ExternalService, "AWS S3", HIGH),
];

/// Frameworks that make a unit a frontend.
pub const FRONTEND_FRAMEWORKS: &[&str] = &[
    "Next.js",
    "Nuxt",
    "Remix",
    "SvelteKit",
    "Angular",
    "React",
    "Vue",
    "Svelte",
];

/// Frameworks that make a unit a background worker.
pub const WORKER_FRAMEWORKS: &[&str] = &["Celery"];

/// Look up what a package means in an ecosystem.
pub fn lookup(eco: Eco, package: &str) -> Vec<TechHit> {
    let pkg = if eco == Eco::PyPi {
        normalize_pypi(package)
    } else {
        package.to_string()
    };
    PACKAGES
        .iter()
        .filter(|(e, p, ..)| {
            *e == eco
                && match p.strip_suffix('*') {
                    Some(prefix) => pkg.starts_with(prefix),
                    None => pkg == *p,
                }
        })
        .map(|(_, _, kind, name, confidence)| TechHit {
            kind: *kind,
            name,
            confidence: *confidence,
        })
        .collect()
}

/// PEP 503 normalization: lowercase, runs of `-_.` become `-`.
pub fn normalize_pypi(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in name.chars() {
        if matches!(c, '-' | '_' | '.') {
            if !dash {
                out.push('-');
                dash = true;
            }
        } else {
            out.push(c.to_ascii_lowercase());
            dash = false;
        }
    }
    out
}

/// How a container image should be drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageClass {
    Component(ComponentKind, &'static str),
    Gateway(&'static str),
    /// Dev or ops helper (admin UIs, observability, emulators): left off the diagram.
    Helper,
    /// Unknown image: drawn as a service.
    Other,
}

/// Image name without registry, path and tag, e.g. `postgres` from
/// `docker.io/library/postgres:16-alpine`; plus the tag.
pub fn split_image(image: &str) -> (String, Option<String>) {
    let no_digest = image.split('@').next().unwrap_or(image);
    let last = no_digest.rsplit('/').next().unwrap_or(no_digest);
    match last.split_once(':') {
        Some((name, tag)) => (name.to_lowercase(), Some(tag.to_string())),
        None => (last.to_lowercase(), None),
    }
}

/// Leading version number of a tag, e.g. `16` from `16-alpine`. `latest` gives `None`.
pub fn tag_version(tag: &str) -> Option<String> {
    let v: String = tag
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let v = v.trim_end_matches('.');
    if v.is_empty() {
        None
    } else {
        Some(v.to_string())
    }
}

const IMAGES: &[(&str, ImageClass)] = &[
    (
        "pgvector",
        ImageClass::Component(ComponentKind::Database, "PostgreSQL"),
    ),
    (
        "postgis",
        ImageClass::Component(ComponentKind::Database, "PostgreSQL"),
    ),
    (
        "timescaledb",
        ImageClass::Component(ComponentKind::Database, "PostgreSQL"),
    ),
    (
        "postgres",
        ImageClass::Component(ComponentKind::Database, "PostgreSQL"),
    ),
    (
        "mariadb",
        ImageClass::Component(ComponentKind::Database, "MariaDB"),
    ),
    (
        "mysql",
        ImageClass::Component(ComponentKind::Database, "MySQL"),
    ),
    (
        "mongo",
        ImageClass::Component(ComponentKind::Database, "MongoDB"),
    ),
    (
        "elasticsearch",
        ImageClass::Component(ComponentKind::Database, "Elasticsearch"),
    ),
    (
        "opensearch",
        ImageClass::Component(ComponentKind::Database, "OpenSearch"),
    ),
    (
        "clickhouse",
        ImageClass::Component(ComponentKind::Database, "ClickHouse"),
    ),
    (
        "cassandra",
        ImageClass::Component(ComponentKind::Database, "Cassandra"),
    ),
    (
        "cockroach",
        ImageClass::Component(ComponentKind::Database, "CockroachDB"),
    ),
    (
        "minio",
        ImageClass::Component(ComponentKind::Database, "MinIO (S3)"),
    ),
    ("redis-commander", ImageClass::Helper),
    (
        "redis",
        ImageClass::Component(ComponentKind::Cache, "Redis"),
    ),
    (
        "valkey",
        ImageClass::Component(ComponentKind::Cache, "Redis"),
    ),
    (
        "keydb",
        ImageClass::Component(ComponentKind::Cache, "Redis"),
    ),
    (
        "memcached",
        ImageClass::Component(ComponentKind::Cache, "Memcached"),
    ),
    (
        "rabbitmq",
        ImageClass::Component(ComponentKind::Queue, "RabbitMQ"),
    ),
    ("kafka-ui", ImageClass::Helper),
    (
        "kafka",
        ImageClass::Component(ComponentKind::Queue, "Kafka"),
    ),
    (
        "redpanda",
        ImageClass::Component(ComponentKind::Queue, "Kafka"),
    ),
    ("nats", ImageClass::Component(ComponentKind::Queue, "NATS")),
    ("nginx", ImageClass::Gateway("nginx")),
    ("traefik", ImageClass::Gateway("Traefik")),
    ("caddy", ImageClass::Gateway("Caddy")),
    ("envoy", ImageClass::Gateway("Envoy")),
    ("haproxy", ImageClass::Gateway("HAProxy")),
    ("kong", ImageClass::Gateway("Kong")),
    ("zookeeper", ImageClass::Helper),
    ("localstack", ImageClass::Helper),
    ("mailhog", ImageClass::Helper),
    ("mailpit", ImageClass::Helper),
    ("adminer", ImageClass::Helper),
    ("pgadmin", ImageClass::Helper),
    ("prometheus", ImageClass::Helper),
    ("grafana", ImageClass::Helper),
    ("jaeger", ImageClass::Helper),
    ("otel", ImageClass::Helper),
    ("opentelemetry", ImageClass::Helper),
];

pub fn classify_image(image: &str) -> ImageClass {
    let (name, _) = split_image(image);
    IMAGES
        .iter()
        .find(|(needle, _)| name.contains(needle))
        .map(|(_, c)| *c)
        .unwrap_or(ImageClass::Other)
}

/// Technology behind a connection-string scheme.
pub fn scheme_tech(scheme: &str) -> Option<(ComponentKind, &'static str)> {
    let s = scheme.to_lowercase();
    let s = s.split('+').next().unwrap_or(&s).to_string();
    Some(match s.as_str() {
        "postgres" | "postgresql" => (ComponentKind::Database, "PostgreSQL"),
        "mysql" => (ComponentKind::Database, "MySQL"),
        "mariadb" => (ComponentKind::Database, "MariaDB"),
        "mongodb" => (ComponentKind::Database, "MongoDB"),
        "redis" | "rediss" => (ComponentKind::Cache, "Redis"),
        "amqp" | "amqps" => (ComponentKind::Queue, "RabbitMQ"),
        "nats" => (ComponentKind::Queue, "NATS"),
        "kafka" => (ComponentKind::Queue, "Kafka"),
        _ => return None,
    })
}

/// Technology suggested by an env var name with a bare `host:port` value.
pub fn var_tech(var: &str) -> Option<(ComponentKind, &'static str)> {
    let v = var.to_uppercase();
    let has = |s: &str| v.contains(s);
    Some(if has("KAFKA") {
        (ComponentKind::Queue, "Kafka")
    } else if has("RABBIT") || has("AMQP") {
        (ComponentKind::Queue, "RabbitMQ")
    } else if has("NATS") {
        (ComponentKind::Queue, "NATS")
    } else if has("REDIS") {
        (ComponentKind::Cache, "Redis")
    } else if has("POSTGRES") || has("PG_") || v.starts_with("PG") {
        (ComponentKind::Database, "PostgreSQL")
    } else if has("MYSQL") {
        (ComponentKind::Database, "MySQL")
    } else if has("MONGO") {
        (ComponentKind::Database, "MongoDB")
    } else {
        return None;
    })
}

/// Well-known API hosts.
pub fn host_service(host: &str) -> Option<&'static str> {
    let h = host.to_lowercase();
    const HOSTS: &[(&str, &str)] = &[
        ("stripe.com", "Stripe"),
        ("openai.com", "OpenAI"),
        ("anthropic.com", "Anthropic"),
        ("twilio.com", "Twilio"),
        ("sendgrid.com", "SendGrid"),
        ("resend.com", "Resend"),
        ("slack.com", "Slack"),
        ("github.com", "GitHub"),
        ("googleapis.com", "Google APIs"),
        ("amazonaws.com", "AWS"),
        ("supabase.co", "Supabase"),
        ("sentry.io", "Sentry"),
    ];
    HOSTS
        .iter()
        .find(|(suffix, _)| h == *suffix || h.ends_with(&format!(".{suffix}")))
        .map(|(_, n)| *n)
}

/// Known API-key prefixes (`STRIPE_SECRET_KEY` -> Stripe).
pub fn key_prefix_service(prefix: &str) -> Option<&'static str> {
    Some(match prefix {
        "STRIPE" => "Stripe",
        "OPENAI" => "OpenAI",
        "ANTHROPIC" => "Anthropic",
        "TWILIO" => "Twilio",
        "SENDGRID" => "SendGrid",
        "RESEND" => "Resend",
        "SLACK" => "Slack",
        "GITHUB" => "GitHub",
        "MAPBOX" => "Mapbox",
        "ALGOLIA" => "Algolia",
        "SENTRY" => "Sentry",
        "MAILGUN" => "Mailgun",
        "POSTMARK" => "Postmark",
        "SUPABASE" => "Supabase",
        "PUSHER" => "Pusher",
        "CLERK" => "Clerk",
        "AUTH0" => "Auth0",
        "GOOGLE" | "GEMINI" => "Google APIs",
        _ => return None,
    })
}

/// Prefixes of secrets that are not external services.
pub const GENERIC_KEY_PREFIXES: &[&str] = &[
    "",
    "JWT",
    "SESSION",
    "APP",
    "SECRET",
    "AUTH",
    "ENCRYPTION",
    "NEXTAUTH",
    "DJANGO",
    "FLASK",
    "API",
    "COOKIE",
    "CSRF",
    "SIGNING",
    "ADMIN",
    "MASTER",
    "PRIVATE",
    "PUBLIC",
    "ACCESS",
    "REFRESH",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_lookup() {
        let hits = lookup(Eco::Npm, "mongoose");
        assert_eq!(hits.len(), 2);
        assert!(lookup(Eco::Npm, "express-session").is_empty());
        assert_eq!(lookup(Eco::PyPi, "Psycopg2_Binary")[0].name, "PostgreSQL");
        assert_eq!(
            lookup(Eco::Go, "github.com/labstack/echo/v4")[0].name,
            "Echo"
        );
        assert_eq!(lookup(Eco::PyPi, "boto3")[0].confidence, LOW);
    }

    #[test]
    fn images() {
        assert_eq!(
            split_image("docker.io/library/postgres:16-alpine"),
            ("postgres".into(), Some("16-alpine".into()))
        );
        assert_eq!(tag_version("16-alpine").as_deref(), Some("16"));
        assert_eq!(tag_version("7.2.4"), Some("7.2.4".into()));
        assert_eq!(tag_version("latest"), None);
        assert_eq!(
            classify_image("bitnami/kafka:3"),
            ImageClass::Component(ComponentKind::Queue, "Kafka")
        );
        assert_eq!(classify_image("provectuslabs/kafka-ui"), ImageClass::Helper);
        assert_eq!(classify_image("nginx:1.27"), ImageClass::Gateway("nginx"));
        assert_eq!(
            classify_image("pgvector/pgvector:pg16"),
            ImageClass::Component(ComponentKind::Database, "PostgreSQL")
        );
        assert_eq!(classify_image("ghcr.io/acme/thing"), ImageClass::Other);
    }

    #[test]
    fn hosts_and_schemes() {
        assert_eq!(host_service("api.stripe.com"), Some("Stripe"));
        assert_eq!(host_service("notstripe.com"), None);
        assert_eq!(
            scheme_tech("postgresql+asyncpg"),
            Some((ComponentKind::Database, "PostgreSQL"))
        );
        assert_eq!(
            var_tech("KAFKA_BROKERS"),
            Some((ComponentKind::Queue, "Kafka"))
        );
    }
}
