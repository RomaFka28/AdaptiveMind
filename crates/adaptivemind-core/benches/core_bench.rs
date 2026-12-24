use adaptivemind_core::memory::{MemoryEngine, NewMemory};
use adaptivemind_core::retrieval::{RetrievalEngine, RetrievalQuery};
use adaptivemind_core::storage::Storage;
use adaptivemind_core::types::{KnowledgeStatus, MemoryType};
use criterion::{criterion_group, criterion_main, Criterion};
use std::path::Path;

fn bench_memory_and_retrieval(c: &mut Criterion) {
    let storage = Storage::open_in_memory().expect("open in-memory db");
    let proj = storage
        .ensure_project("bench", Path::new("."))
        .expect("ensure project");
    let mem = MemoryEngine::new(storage.clone());
    let ret = RetrievalEngine::new(storage);

    for i in 0..200 {
        mem.record(
            NewMemory {
                project_id: Some(proj.id.clone()),
                memory_type: if i % 5 == 0 {
                    MemoryType::Negative
                } else {
                    MemoryType::Semantic
                },
                title: format!("Fact #{i}: sqlite rust module"),
                content: format!(
                    "Verified detail {i} about rusqlite WAL FTS5 indexing, BLAKE3 hashes, and cargo clippy checks."
                ),
                provenance_json: serde_json::json!({"source": "criterion"}),
                confidence: 0.85,
                status: KnowledgeStatus::Verified,
                expires_at: None,
            },
            None,
        )
        .expect("record memory");
    }

    c.bench_function("hybrid_retrieval_200_records", |b| {
        b.iter(|| {
            ret.search(&RetrievalQuery {
                query: "rusqlite WAL FTS5 clippy".to_string(),
                project_id: Some(proj.id.clone()),
                include_global: true,
                memory_types: None,
                limit: 8,
                max_tokens: 600,
                min_confidence: 0.25,
                frame_untrusted: true,
                query_embedding: None,
            })
            .expect("search")
        })
    });

    // Scale test: 1,000 records.
    for i in 200..1000 {
        mem.record(
            NewMemory {
                project_id: Some(proj.id.clone()),
                memory_type: if i % 5 == 0 {
                    MemoryType::Negative
                } else {
                    MemoryType::Semantic
                },
                title: format!("Fact #{i}: sqlite rust module"),
                content: format!(
                    "Verified detail {i} about rusqlite WAL FTS5 indexing, BLAKE3 hashes, and cargo clippy checks."
                ),
                provenance_json: serde_json::json!({"source": "criterion"}),
                confidence: 0.85,
                status: KnowledgeStatus::Verified,
                expires_at: None,
            },
            None,
        )
        .expect("record memory");
    }

    c.bench_function("hybrid_retrieval_1000_records", |b| {
        b.iter(|| {
            ret.search(&RetrievalQuery {
                query: "rusqlite WAL FTS5 clippy".to_string(),
                project_id: Some(proj.id.clone()),
                include_global: true,
                memory_types: None,
                limit: 8,
                max_tokens: 600,
                min_confidence: 0.25,
                frame_untrusted: true,
                query_embedding: None,
            })
            .expect("search")
        })
    });

    // Scale test: 10,000 records (including 5 operator/symbol hits for "&&").
    for i in 1000..10_000 {
        let content = if i < 1005 {
            format!("Shell pitfall {i}: `cargo fmt && cargo test` fails in PowerShell 5.1.")
        } else {
            format!(
                "Verified detail {i} about rusqlite WAL FTS5 indexing, BLAKE3 hashes, and cargo clippy checks."
            )
        };
        mem.record(
            NewMemory {
                project_id: Some(proj.id.clone()),
                memory_type: if i % 5 == 0 {
                    MemoryType::Negative
                } else {
                    MemoryType::Semantic
                },
                title: format!("Fact #{i}: sqlite rust module"),
                content,
                provenance_json: serde_json::json!({"source": "criterion"}),
                confidence: 0.85,
                status: KnowledgeStatus::Verified,
                expires_at: None,
            },
            None,
        )
        .expect("record memory");
    }

    let mut group_10k = c.benchmark_group("retrieval_10000_records");
    group_10k.sample_size(30);
    group_10k.bench_function("hybrid_retrieval_10000_records", |b| {
        b.iter(|| {
            ret.search(&RetrievalQuery {
                query: "rusqlite WAL FTS5 clippy".to_string(),
                project_id: Some(proj.id.clone()),
                include_global: true,
                memory_types: None,
                limit: 8,
                max_tokens: 600,
                min_confidence: 0.25,
                frame_untrusted: true,
                query_embedding: None,
            })
            .expect("search")
        })
    });
    group_10k.bench_function("symbol_retrieval_10000_records", |b| {
        b.iter(|| {
            ret.search(&RetrievalQuery {
                query: "&&".to_string(),
                project_id: Some(proj.id.clone()),
                include_global: true,
                memory_types: None,
                limit: 8,
                max_tokens: 600,
                min_confidence: 0.25,
                frame_untrusted: true,
                query_embedding: None,
            })
            .expect("search")
        })
    });
    group_10k.finish();
}

criterion_group!(benches, bench_memory_and_retrieval);
criterion_main!(benches);
