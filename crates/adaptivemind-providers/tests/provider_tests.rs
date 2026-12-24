use adaptivemind_core::retrieval::cosine_similarity;
use adaptivemind_providers::{
    EmbeddingProvider, LlmProvider, LocalHashEmbeddingProvider, NoOpLlmProvider, OllamaProvider,
    OpenAiCompatibleProvider,
};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

fn spawn_mock_http(response_body: String) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let handle = thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            // Read request headers and Content-Length body before responding to avoid Windows RST (10054).
            let mut req = Vec::new();
            let mut tmp = [0u8; 1024];
            let mut header_end = None;
            let mut content_len = 0usize;
            loop {
                match stream.read(&mut tmp) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        req.extend_from_slice(&tmp[..n]);
                        if header_end.is_none() {
                            if let Some(pos) = req.windows(4).position(|w| w == b"\r\n\r\n") {
                                header_end = Some(pos + 4);
                                let hdrs = String::from_utf8_lossy(&req[..pos]);
                                for line in hdrs.lines() {
                                    if let Some(rest) =
                                        line.to_ascii_lowercase().strip_prefix("content-length:")
                                    {
                                        content_len = rest.trim().parse().unwrap_or(0);
                                    }
                                }
                            }
                        }
                        if let Some(he) = header_end {
                            if req.len() >= he + content_len {
                                break;
                            }
                        }
                    }
                }
            }
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response_body.len(),
                response_body
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
            let _ = stream.shutdown(std::net::Shutdown::Write);
        }
    });
    (format!("http://127.0.0.1:{}", addr.port()), handle)
}

#[test]
fn local_hash_embedding_is_deterministic_and_semantic_ish() {
    let emb = LocalHashEmbeddingProvider::default();
    let v1 = emb.embed("rust sqlite fts5 memory retrieval").unwrap();
    let v1_again = emb.embed("rust sqlite fts5 memory retrieval").unwrap();
    let v_rel = emb.embed("rust sqlite wal fts5 indexing").unwrap();
    let v_unrel = emb.embed("banana recipe chocolate cake oven").unwrap();

    assert_eq!(v1, v1_again);
    let sim_rel = cosine_similarity(&v1, &v_rel);
    let sim_unrel = cosine_similarity(&v1, &v_unrel);
    assert!(
        sim_rel > sim_unrel,
        "expected related similarity ({sim_rel}) > unrelated ({sim_unrel})"
    );
}

#[test]
fn noop_provider_is_disabled() {
    let p = NoOpLlmProvider;
    assert!(!p.is_enabled());
    assert!(p.complete("sys", "usr", 32).is_err());
}

#[test]
fn ollama_provider_parses_mock_http_response() {
    let body = serde_json::json!({
        "response": "Use semicolon in PowerShell 5.1",
        "prompt_eval_count": 42,
        "eval_count": 11
    })
    .to_string();
    let (url, handle) = spawn_mock_http(body);
    let p = OllamaProvider::new(url, "mock-model".into(), 5);
    let res = p.complete("sys", "usr", 64).unwrap();
    handle.join().unwrap();
    assert_eq!(res.text, "Use semicolon in PowerShell 5.1");
    assert_eq!(res.input_tokens, 42);
    assert_eq!(res.output_tokens, 11);
}

#[test]
fn openai_compatible_provider_parses_mock_http_response() {
    let body = serde_json::json!({
        "choices": [{"message": {"content": "Verified workflow extracted"}}],
        "usage": {"prompt_tokens": 100, "completion_tokens": 25}
    })
    .to_string();
    let (url, handle) = spawn_mock_http(body);
    let p = OpenAiCompatibleProvider::new(url, "mock-model".into(), Some("test-key".into()), 5);
    let res = p.complete("sys", "usr", 64).unwrap();
    handle.join().unwrap();
    assert_eq!(res.text, "Verified workflow extracted");
    assert_eq!(res.input_tokens, 100);
    assert_eq!(res.output_tokens, 25);
}
