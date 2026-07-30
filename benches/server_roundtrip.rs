//! End-to-end wall-time benchmark for a real mini-redis TCP round trip.
//!
//! This is deliberately separate from `frame_parse`: the number includes
//! socket I/O, Tokio scheduling, encoding, parsing, and server work. It must not
//! be interpreted as CPU time.

use criterion::{criterion_group, criterion_main, Criterion};
use mini_redis::{clients::Client, server};
use std::hint::black_box;
use std::time::Instant;
use tokio::net::TcpListener;
use tokio::runtime::Builder;
use tokio::sync::oneshot;

fn bench_ping_roundtrip(c: &mut Criterion) {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("benchmark runtime must build");

    let (address, shutdown_tx, server_task, mut client) = runtime.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("benchmark listener must bind");
        let address = listener
            .local_addr()
            .expect("benchmark listener must have an address");
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let server_task = tokio::spawn(server::run(listener, async {
            let _ = shutdown_rx.await;
        }));
        let client = Client::connect(address)
            .await
            .expect("benchmark client must connect");

        (address, shutdown_tx, server_task, client)
    });

    c.bench_function("server_ping_roundtrip", |b| {
        b.iter_custom(|iterations| {
            runtime.block_on(async {
                let started = Instant::now();

                for _ in 0..iterations {
                    let response = client
                        .ping(None)
                        .await
                        .expect("benchmark PING must succeed");
                    black_box(response);
                }

                started.elapsed()
            })
        });
    });

    drop(client);
    shutdown_tx
        .send(())
        .expect("benchmark server must still be running");
    runtime
        .block_on(server_task)
        .expect("benchmark server task must join cleanly");

    black_box(address);
}

criterion_group!(benches, bench_ping_roundtrip);
criterion_main!(benches);
