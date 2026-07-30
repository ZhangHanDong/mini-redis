//! CPU-oriented benchmarks for the RESP frame parser.
//!
//! The long inline frame exercises `Frame::check`'s CRLF search. The array
//! benchmark includes allocation and copying in `Frame::parse`, so it answers a
//! different question and intentionally lives in a separate benchmark group.

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use mini_redis::Frame;
use std::hint::black_box;
use std::io::Cursor;

fn inline_frame(payload_len: usize) -> Vec<u8> {
    let mut frame = Vec::with_capacity(payload_len + 3);
    frame.push(b'+');
    frame.extend(std::iter::repeat_n(b'x', payload_len));
    frame.extend_from_slice(b"\r\n");
    frame
}

fn bulk_array(elements: usize, payload_len: usize) -> Vec<u8> {
    let mut frame = format!("*{elements}\r\n").into_bytes();
    let payload = vec![b'x'; payload_len];

    for _ in 0..elements {
        frame.extend_from_slice(format!("${payload_len}\r\n").as_bytes());
        frame.extend_from_slice(&payload);
        frame.extend_from_slice(b"\r\n");
    }

    frame
}

fn bench_check_inline(c: &mut Criterion) {
    let mut group = c.benchmark_group("frame_check_inline");

    for payload_len in [64, 4 * 1024, 64 * 1024] {
        let frame = inline_frame(payload_len);
        group.throughput(Throughput::Bytes(frame.len() as u64));
        group.bench_with_input(
            BenchmarkId::from_parameter(payload_len),
            &frame,
            |b, frame| {
                b.iter(|| {
                    let mut cursor = Cursor::new(black_box(frame.as_slice()));
                    Frame::check(&mut cursor).expect("benchmark input must be valid RESP");
                    black_box(cursor.position())
                });
            },
        );
    }

    group.finish();
}

fn bench_parse_array(c: &mut Criterion) {
    let mut group = c.benchmark_group("frame_parse_array");

    for elements in [1, 16, 128] {
        let frame = bulk_array(elements, 128);
        group.throughput(Throughput::Elements(elements as u64));
        group.bench_with_input(BenchmarkId::from_parameter(elements), &frame, |b, frame| {
            b.iter(|| {
                let mut cursor = Cursor::new(black_box(frame.as_slice()));
                let parsed = Frame::parse(&mut cursor).expect("benchmark input must be valid RESP");
                black_box(parsed)
            });
        });
    }

    group.finish();
}

fn bench_check_parse_array(c: &mut Criterion) {
    let mut group = c.benchmark_group("frame_check_parse_array");

    for elements in [1, 16, 128] {
        let frame = bulk_array(elements, 128);
        group.throughput(Throughput::Elements(elements as u64));
        group.bench_with_input(BenchmarkId::from_parameter(elements), &frame, |b, frame| {
            b.iter(|| {
                let mut cursor = Cursor::new(black_box(frame.as_slice()));
                Frame::check(&mut cursor).expect("benchmark input must be valid RESP");
                cursor.set_position(0);
                let parsed = Frame::parse(&mut cursor).expect("benchmark input must be valid RESP");
                black_box(parsed)
            });
        });
    }

    group.finish();
}

fn bench_pipeline_breakdown(c: &mut Criterion) {
    let mut group = c.benchmark_group("frame_pipeline_breakdown");

    for elements in [1, 16, 128] {
        let frame = bulk_array(elements, 128);
        group.throughput(Throughput::Elements(elements as u64));

        group.bench_with_input(BenchmarkId::new("check", elements), &frame, |b, frame| {
            b.iter(|| {
                let mut cursor = Cursor::new(black_box(frame.as_slice()));
                Frame::check(&mut cursor).expect("benchmark input must be valid RESP");
                black_box(cursor.position())
            });
        });

        group.bench_with_input(BenchmarkId::new("parse", elements), &frame, |b, frame| {
            b.iter(|| {
                let mut cursor = Cursor::new(black_box(frame.as_slice()));
                let parsed = Frame::parse(&mut cursor).expect("benchmark input must be valid RESP");
                black_box(parsed)
            });
        });

        group.bench_with_input(
            BenchmarkId::new("check_parse", elements),
            &frame,
            |b, frame| {
                b.iter(|| {
                    let mut cursor = Cursor::new(black_box(frame.as_slice()));
                    Frame::check(&mut cursor).expect("benchmark input must be valid RESP");
                    cursor.set_position(0);
                    let parsed =
                        Frame::parse(&mut cursor).expect("benchmark input must be valid RESP");
                    black_box(parsed)
                });
            },
        );
    }

    group.finish();
}

criterion_group!(
    benches,
    bench_check_inline,
    bench_parse_array,
    bench_check_parse_array,
    bench_pipeline_breakdown
);
criterion_main!(benches);
