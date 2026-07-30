//! mini-redis server.
//!
//! This file is the entry point for the server implemented in the library. It
//! performs command line parsing and passes the arguments on to
//! `mini_redis::server`.
//!
//! The `clap` crate is used for parsing arguments.

use mini_redis::{server, DEFAULT_PORT};

use clap::Parser;
use tokio::net::TcpListener;
use tokio::signal;

#[cfg(feature = "otel")]
use opentelemetry::global;
#[cfg(feature = "otel")]
use opentelemetry::trace::TracerProvider as _;
#[cfg(feature = "otel")]
use opentelemetry_sdk::{trace::SdkTracerProvider, Resource};
use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

#[tokio::main]
pub async fn main() -> mini_redis::Result<()> {
    // Keep the provider alive until after the server has drained. Its Drop
    // implementation flushes any remaining OTLP spans when `otel` is enabled.
    let _logging = set_up_logging()?;

    let cli = Cli::parse();
    let port = cli.port.unwrap_or(DEFAULT_PORT);

    // Bind a TCP listener
    let listener = TcpListener::bind(&format!("127.0.0.1:{port}")).await?;

    server::run(listener, signal::ctrl_c()).await;

    Ok(())
}

#[derive(Parser, Debug)]
#[command(name = "mini-redis-server", version, author, about = "A Redis server")]
struct Cli {
    #[arg(long)]
    port: Option<u16>,
}

struct LoggingGuard {
    #[cfg(feature = "otel")]
    provider: SdkTracerProvider,
}

#[cfg(feature = "otel")]
impl Drop for LoggingGuard {
    fn drop(&mut self) {
        if let Err(error) = self.provider.shutdown() {
            eprintln!("failed to flush OpenTelemetry spans: {error}");
        }
    }
}

fn set_up_logging() -> mini_redis::Result<LoggingGuard> {
    let registry = tracing_subscriber::registry();

    // `spawn` returns a Layer instead of installing an exclusive global
    // subscriber. This is what allows tokio-console, fmt, and OpenTelemetry to
    // observe the same process at the same time.
    #[cfg(feature = "console")]
    let registry = registry.with(console_subscriber::spawn());

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,mini_redis=debug"));

    #[cfg(feature = "otel")]
    {
        let exporter = opentelemetry_otlp::SpanExporter::builder()
            .with_tonic()
            .build()?;
        let provider = SdkTracerProvider::builder()
            .with_batch_exporter(exporter)
            .with_resource(Resource::builder().with_service_name("mini-redis").build())
            .build();
        global::set_tracer_provider(provider.clone());

        let tracer = provider.tracer("mini-redis");
        let otel_layer = tracing_opentelemetry::layer().with_tracer(tracer);

        registry
            .with(otel_layer)
            .with(filter)
            .with(fmt::layer())
            .try_init()?;

        return Ok(LoggingGuard { provider });
    }

    #[cfg(not(feature = "otel"))]
    {
        registry.with(filter).with(fmt::layer()).try_init()?;
        Ok(LoggingGuard {})
    }
}
